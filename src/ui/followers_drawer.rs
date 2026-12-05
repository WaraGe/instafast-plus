//! Followers & Unfollow Tracker Drawer:
//! - Full live Instagram sync + Cancel button + profile reported count comparison
//! - Overview KPIs (Seguidores, Seguindo, Mútuos, Não recíprocos, Unfollows) via fast SQL COUNT(*)
//! - Quick "Segue você?" lookup by @username
//! - Unfollow Tracker timeline
//! - Non-Reciprocal Followers list with Automated Resumable Batch Unfollow:
//!   - Speed profiles (Safe, Balanced, Fast/Turbo) + honest Instagram server rate-limit note
//!   - Batch size selector (20, 50, 100, 250, All / persistent queue)
//!   - Live ProgressBar + telemetry strip (Removed, Skipped, Failed, Remaining, Speed, ETA, 1h/24h)
//!   - Live Cooldown / Paused countdown banner
//!   - Start/Resume Queue, Pause/Continue, Stop (busy-locked until JS confirms), Retry Failed, Clear Queue
//!   - Persistent scrollable error & event log inside the drawer
//!   - Incremental O(1) row removal (no 900-widget rebuild per unfollow) + "Load more" pagination (+150)

use crate::core::config::{AppConfig, Language};
use crate::core::i18n;
use crate::ipc::{UiAction, UnfollowSpeedProfile};
use crate::vault::{FollowerCounts, FollowerRecord, FollowerRelationship, VaultService};
use chrono::{DateTime, Local, Utc};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DropDown, Entry, Label, Orientation, PolicyType, ProgressBar,
    ScrolledWindow, Separator, Stack,
};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

const NONREC_PAGE_SIZE: usize = 150;
const MAX_ERROR_LOG_ENTRIES: usize = 100;

/// Live progress and telemetry payload passed from `JsEvent::UnfollowProgress` to [`FollowersDrawer`].
#[derive(Debug, Clone, Default)]
pub struct UnfollowProgressDetail {
    pub message: String,
    pub done: u32,
    pub total: u32,
    pub running: bool,
    pub state: String,
    pub succeeded: u32,
    pub skipped: u32,
    pub failed: u32,
    pub cooldown_secs_remaining: u32,
    pub rate_per_min: f32,
    pub eta_secs: u32,
    pub error_detail: Option<String>,
}

#[derive(Clone)]
struct NonRecRowWidgets {
    card: GtkBox,
    unfollow_btn: Button,
    is_protected: bool,
}

#[derive(Clone, Debug)]
struct LogEntry {
    timestamp: String,
    level: String,
    message: String,
}

#[derive(Default)]
struct DrawerRuntimeState {
    batch_active: bool,
    stopping: bool,
    unfollow_state: String,
    pending_queue_count: usize,
    last_counts: FollowerCounts,
    last_progress: Option<UnfollowProgressDetail>,
    rendered_limit: usize,
    shown_nonrec_count: usize,
    cached_matched: Vec<FollowerRecord>,
    nonrec_rows: HashMap<String, NonRecRowWidgets>,
    error_logs: VecDeque<LogEntry>,
    log_hydrated_for_account: Option<String>,
}

#[derive(Clone)]
pub struct FollowersDrawer {
    root: GtkBox,
    stats_label: Label,
    sync_btn: Button,
    cancel_sync_btn: Button,
    sync_status_label: Label,
    speed_dd: DropDown,
    limit_dd: DropDown,
    start_unfollow_btn: Button,
    pause_resume_btn: Button,
    stop_unfollow_btn: Button,
    queue_actions_row: GtkBox,
    retry_failed_btn: Button,
    clear_queue_btn: Button,
    unfollow_progress_bar: ProgressBar,
    unfollow_status_label: Label,
    unfollow_telemetry_label: Label,
    cooldown_banner: GtkBox,
    cooldown_banner_label: Label,
    log_count_label: Label,
    log_clear_btn: Button,
    log_list: GtkBox,
    nonrec_filter_entry: Entry,
    nonrec_count_label: Label,
    unfollows_list: GtkBox,
    non_reciprocal_list: GtkBox,
    load_more_btn: Button,
    block_check_entry: Entry,
    block_check_btn: Button,
    block_check_box: GtkBox,
    block_check_title: Label,
    block_check_detail: Label,
    reported_counts: Rc<RefCell<(Option<u32>, Option<u32>)>>,
    runtime: Rc<RefCell<DrawerRuntimeState>>,
    config: Rc<RefCell<AppConfig>>,
    vault: VaultService,
    action_tx: async_channel::Sender<UiAction>,
}

impl FollowersDrawer {
    pub fn build(
        config: Rc<RefCell<AppConfig>>,
        vault: VaultService,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;

        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("if-drawer");
        root.set_width_request(500);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some(i18n::t(lang, "uf.drawer_title")));
        title.add_css_class("if-drawer-title");
        title.set_hexpand(true);
        title.set_halign(Align::Start);
        header.append(&title);

        let refresh_btn = Button::with_label("↻");
        refresh_btn.add_css_class("if-icon-btn");
        refresh_btn.set_tooltip_text(Some(i18n::t(lang, "uf.sync_tooltip")));
        header.append(&refresh_btn);

        let close_btn = Button::with_label("✕");
        close_btn.add_css_class("if-icon-btn");
        {
            let tx = action_tx.clone();
            close_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::CloseDrawer);
            });
        }
        header.append(&close_btn);
        root.append(&header);

        // Sync with Instagram row + Cancel button
        let sync_row = GtkBox::new(Orientation::Horizontal, 6);
        let sync_btn = Button::with_label(i18n::t(lang, "uf.sync_btn"));
        sync_btn.add_css_class("if-primary-btn");
        sync_btn.set_hexpand(true);
        {
            let tx = action_tx.clone();
            sync_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::TriggerFollowersSync);
            });
        }
        sync_row.append(&sync_btn);

        let cancel_sync_btn = Button::with_label(i18n::t(lang, "uf.sync_cancel"));
        cancel_sync_btn.add_css_class("if-danger-btn");
        cancel_sync_btn.set_visible(false);
        {
            let tx = action_tx.clone();
            cancel_sync_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::CancelFollowersSync);
            });
        }
        sync_row.append(&cancel_sync_btn);
        root.append(&sync_row);

        let sync_status_label = Label::new(None);
        sync_status_label.add_css_class("if-muted-label");
        sync_status_label.set_halign(Align::Start);
        sync_status_label.set_wrap(true);
        sync_status_label.set_visible(false);
        root.append(&sync_status_label);

        // Overview stats card
        let stats_card = GtkBox::new(Orientation::Vertical, 4);
        stats_card.add_css_class("if-card");
        let stats_label = Label::new(Some(
            i18n::tr(lang, "Carregando resumo...", "Loading summary...")
        ));
        stats_label.set_halign(Align::Start);
        stats_label.set_wrap(true);
        stats_card.append(&stats_label);
        root.append(&stats_card);

        // Quick "Follows You" checker
        let check_row = GtkBox::new(Orientation::Horizontal, 6);
        let check_entry = Entry::new();
        check_entry.set_placeholder_text(Some(i18n::t(lang, "uf.check_placeholder")));
        check_entry.set_hexpand(true);
        let check_btn = Button::with_label(i18n::t(lang, "uf.check_btn"));
        check_btn.add_css_class("if-secondary-btn");
        let check_result = Label::new(None);
        check_result.add_css_class("if-muted-label");
        check_result.set_halign(Align::Start);
        check_result.set_visible(false);

        let run_follows_you_check = {
            let cfg = config.clone();
            let v = vault.clone();
            let entry = check_entry.clone();
            let res_lbl = check_result.clone();
            move || {
                let raw = entry.text().trim().trim_start_matches('@').to_owned();
                if raw.is_empty() {
                    res_lbl.set_text("");
                    res_lbl.set_visible(false);
                    return;
                }
                let (acc, cur_lang) = {
                    let c = cfg.borrow();
                    (c.active_account_id.clone(), c.language)
                };
                let text = match v.is_following_me(&acc, &raw) {
                    Ok(true) => format!(
                        "@{raw} {}",
                        i18n::tr(cur_lang, "segue você.", "follows you.")
                    ),
                    Ok(false) => format!(
                        "@{raw} {}",
                        i18n::tr(
                            cur_lang,
                            "não está na sua lista de seguidores.",
                            "is not in your followers list."
                        )
                    ),
                    Err(err) => format!(
                        "{}: {err}",
                        i18n::tr(cur_lang, "Erro ao consultar", "Lookup error")
                    ),
                };
                res_lbl.set_text(&text);
                res_lbl.set_visible(true);
            }
        };
        {
            let run_check = run_follows_you_check.clone();
            check_btn.connect_clicked(move |_| run_check());
        }
        {
            let run_check = run_follows_you_check;
            check_entry.connect_activate(move |_| run_check());
        }
        check_row.append(&check_entry);
        check_row.append(&check_btn);
        root.append(&check_row);
        root.append(&check_result);

        // Block vs Deleted/Deactivated profile checker (authenticated + anonymous public dual check)
        let block_card = GtkBox::new(Orientation::Vertical, 6);
        block_card.add_css_class("if-card");

        let block_hdr = Label::new(Some(if lang == Language::En {
            "Blocked or Deleted Account Checker"
        } else {
            "Verificar bloqueio ou perfil apagado"
        }));
        block_hdr.add_css_class("if-card-title");
        block_hdr.set_halign(Align::Start);

        let block_row = GtkBox::new(Orientation::Horizontal, 6);
        let block_check_entry = Entry::new();
        block_check_entry.set_hexpand(true);
        block_check_entry.set_placeholder_text(Some(if lang == Language::En {
            "@username to check if blocked or deleted..."
        } else {
            i18n::tr(
                lang,
                "@usuario para saber se bloqueou ou apagou...",
                "@username to check if blocked or deleted..."
            )
        }));
        let block_check_btn = Button::with_label(
            i18n::tr(lang, "Verificar", "Check block")
        );
        block_check_btn.add_css_class("if-btn-primary");

        let block_check_box = GtkBox::new(Orientation::Vertical, 3);
        block_check_box.set_visible(false);
        block_check_box.set_margin_top(4);

        let block_check_title = Label::new(None);
        block_check_title.set_halign(Align::Start);
        block_check_title.set_wrap(true);

        let block_check_detail = Label::new(None);
        block_check_detail.add_css_class("if-muted-label");
        block_check_detail.set_halign(Align::Start);
        block_check_detail.set_wrap(true);

        block_check_box.append(&block_check_title);
        block_check_box.append(&block_check_detail);

        let run_block_check = {
            let entry = block_check_entry.clone();
            let tx = action_tx.clone();
            let title_lbl = block_check_title.clone();
            let detail_lbl = block_check_detail.clone();
            let res_box = block_check_box.clone();
            move || {
                let raw = entry.text().trim().trim_start_matches('@').to_owned();
                if raw.is_empty() {
                    res_box.set_visible(false);
                    return;
                }
                let valid = raw.len() <= 30
                    && raw
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                if !valid {
                    title_lbl.set_text(i18n::tr(
                        lang,
                        "Nome de usuário inválido",
                        "Invalid username",
                    ));
                    detail_lbl.set_text(i18n::tr(
                        lang,
                        "Digite apenas o @usuario (letras, números, ponto ou _).",
                        "Enter only the @username (letters, numbers, dot, or _).",
                    ));
                    res_box.set_visible(true);
                    return;
                }
                let _ = tx.try_send(UiAction::CheckUserBlockStatus { username: raw });
            }
        };
        {
            let run = run_block_check.clone();
            block_check_btn.connect_clicked(move |_| run());
        }
        {
            let run = run_block_check;
            block_check_entry.connect_activate(move |_| run());
        }

        block_row.append(&block_check_entry);
        block_row.append(&block_check_btn);
        block_card.append(&block_hdr);
        block_card.append(&block_row);
        block_card.append(&block_check_box);
        root.append(&block_card);

        // Tabs: Unfollows | Non-Reciprocal
        let stack = Stack::new();
        stack.set_vexpand(true);

        let tabs = GtkBox::new(Orientation::Horizontal, 0);
        tabs.add_css_class("if-tab-bar");
        let tab_unfollows = Button::with_label(i18n::t(lang, "uf.tab_unfollows"));
        tab_unfollows.add_css_class("if-tab-btn");
        tab_unfollows.add_css_class("active");
        tab_unfollows.set_hexpand(true);

        let tab_nonrec = Button::with_label(i18n::t(lang, "uf.tab_nonrec"));
        tab_nonrec.add_css_class("if-tab-btn");
        tab_nonrec.set_hexpand(true);

        {
            let s = stack.clone();
            let b1 = tab_unfollows.clone();
            let b2 = tab_nonrec.clone();
            tab_unfollows.connect_clicked(move |_| {
                s.set_visible_child_name("unfollows");
                b1.add_css_class("active");
                b2.remove_css_class("active");
            });
        }
        {
            let s = stack.clone();
            let b1 = tab_unfollows.clone();
            let b2 = tab_nonrec.clone();
            tab_nonrec.connect_clicked(move |_| {
                s.set_visible_child_name("nonrec");
                b2.add_css_class("active");
                b1.remove_css_class("active");
            });
        }

        tabs.append(&tab_unfollows);
        tabs.append(&tab_nonrec);
        root.append(&tabs);
        root.append(&Separator::new(Orientation::Horizontal));

        // Tab 1: Unfollows timeline
        let unfollows_list = GtkBox::new(Orientation::Vertical, 8);
        let unfollows_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(PolicyType::Never)
            .child(&unfollows_list)
            .build();
        stack.add_named(&unfollows_scroll, Some("unfollows"));

        // Tab 2: Non-Reciprocal + Automated Resumable Batch Unfollow
        let nonrec_page = GtkBox::new(Orientation::Vertical, 8);
        nonrec_page.set_vexpand(true);

        // Auto-Unfollow control card
        let auto_card = GtkBox::new(Orientation::Vertical, 6);
        auto_card.add_css_class("if-card");

        let auto_title = Label::new(Some(i18n::t(lang, "uf.auto_title")));
        auto_title.add_css_class("if-card-title");
        auto_title.set_halign(Align::Start);
        auto_card.append(&auto_title);

        // Speed profile + Batch limit selectors
        let controls_row = GtkBox::new(Orientation::Horizontal, 6);
        let speed_dd = DropDown::from_strings(&[
            i18n::t(lang, "uf.profile_safe"),
            i18n::t(lang, "uf.profile_balanced"),
            i18n::t(lang, "uf.profile_turbo"),
            i18n::t(lang, "uf.profile_risky"),
        ]);
        // Balanced is default (index 1)
        speed_dd.set_selected(1);
        speed_dd.set_hexpand(true);

        let limit_20 = if lang == Language::En {
            "20 per batch"
        } else {
            "20 por lote"
        };
        let limit_250 = if lang == Language::En {
            "250 per batch"
        } else {
            "250 por lote"
        };
        let limit_dd = DropDown::from_strings(&[
            i18n::t(lang, "uf.limit_all"),
            limit_20,
            i18n::t(lang, "uf.limit_50"),
            i18n::t(lang, "uf.limit_100"),
            limit_250,
        ]);
        limit_dd.set_selected(0);
        limit_dd.set_hexpand(true);

        controls_row.append(&speed_dd);
        controls_row.append(&limit_dd);
        auto_card.append(&controls_row);

        // Primary controls row: Start/Resume | Pause/Continue | Stop
        let action_row = GtkBox::new(Orientation::Horizontal, 6);
        let start_unfollow_btn = Button::with_label(i18n::t(lang, "uf.btn_start"));
        start_unfollow_btn.add_css_class("if-primary-btn");
        start_unfollow_btn.set_hexpand(true);
        action_row.append(&start_unfollow_btn);

        let pause_resume_btn = Button::with_label(i18n::t(lang, "uf.btn_pause"));
        pause_resume_btn.add_css_class("if-secondary-btn");
        pause_resume_btn.set_hexpand(true);
        pause_resume_btn.set_visible(false);
        pause_resume_btn.set_sensitive(false);
        action_row.append(&pause_resume_btn);

        let stop_unfollow_btn = Button::with_label(i18n::t(lang, "uf.btn_stop"));
        stop_unfollow_btn.add_css_class("if-danger-btn");
        stop_unfollow_btn.set_visible(false);
        stop_unfollow_btn.set_sensitive(false);
        action_row.append(&stop_unfollow_btn);
        auto_card.append(&action_row);

        // Queue management row (Retry Failed / Clear Queue) — shown when idle and queue has items
        let queue_actions_row = GtkBox::new(Orientation::Horizontal, 6);
        queue_actions_row.set_visible(false);

        let retry_failed_btn = Button::with_label(i18n::t(lang, "uf.btn_retry_failed"));
        retry_failed_btn.add_css_class("if-secondary-btn");
        retry_failed_btn.set_hexpand(true);
        retry_failed_btn.set_visible(false);
        {
            let tx = action_tx.clone();
            retry_failed_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::RetryFailedUnfollows);
            });
        }
        queue_actions_row.append(&retry_failed_btn);

        let clear_queue_btn = Button::with_label(i18n::t(lang, "uf.btn_clear_queue"));
        clear_queue_btn.add_css_class("if-secondary-btn");
        clear_queue_btn.set_hexpand(true);
        clear_queue_btn.set_visible(false);
        {
            let tx = action_tx.clone();
            clear_queue_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::ClearUnfollowQueue);
            });
        }
        queue_actions_row.append(&clear_queue_btn);
        auto_card.append(&queue_actions_row);

        // Live ProgressBar
        let unfollow_progress_bar = ProgressBar::new();
        unfollow_progress_bar.add_css_class("if-uf-progress");
        unfollow_progress_bar.set_show_text(true);
        unfollow_progress_bar.set_visible(false);
        auto_card.append(&unfollow_progress_bar);

        // Cooldown / Paused banner with live countdown
        let cooldown_banner = GtkBox::new(Orientation::Horizontal, 6);
        cooldown_banner.add_css_class("if-uf-banner");
        cooldown_banner.set_visible(false);
        let cooldown_banner_label = Label::new(None);
        cooldown_banner_label.set_halign(Align::Start);
        cooldown_banner_label.set_hexpand(true);
        cooldown_banner_label.set_wrap(true);
        cooldown_banner.append(&cooldown_banner_label);
        auto_card.append(&cooldown_banner);

        // Live status message
        let unfollow_status_label = Label::new(None);
        unfollow_status_label.add_css_class("if-muted-label");
        unfollow_status_label.set_halign(Align::Start);
        unfollow_status_label.set_wrap(true);
        unfollow_status_label.set_visible(false);
        auto_card.append(&unfollow_status_label);

        // Live telemetry strip (Removed / Skipped / Failed / Remaining / Speed / ETA / 1h / 24h)
        let unfollow_telemetry_label = Label::new(None);
        unfollow_telemetry_label.add_css_class("if-uf-telemetry");
        unfollow_telemetry_label.set_halign(Align::Start);
        unfollow_telemetry_label.set_wrap(true);
        auto_card.append(&unfollow_telemetry_label);

        // Honest, concise Instagram server rate-limit guidance
        let safety_note = Label::new(Some(i18n::t(lang, "uf.rate_limit_guidance")));
        safety_note.add_css_class("if-muted-label");
        safety_note.set_halign(Align::Start);
        safety_note.set_wrap(true);
        auto_card.append(&safety_note);

        nonrec_page.append(&auto_card);

        // Filter entry + count summary
        let nonrec_filter_entry = Entry::new();
        nonrec_filter_entry.set_placeholder_text(Some(i18n::t(lang, "uf.filter_placeholder")));
        nonrec_page.append(&nonrec_filter_entry);

        let nonrec_count_label = Label::new(None);
        nonrec_count_label.add_css_class("if-muted-label");
        nonrec_count_label.set_halign(Align::Start);
        nonrec_count_label.set_wrap(true);
        nonrec_page.append(&nonrec_count_label);

        // Non-reciprocal accounts list + "Load more" pagination button
        let non_reciprocal_list = GtkBox::new(Orientation::Vertical, 6);
        let nonrec_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .min_content_height(150)
            .hscrollbar_policy(PolicyType::Never)
            .child(&non_reciprocal_list)
            .build();
        nonrec_page.append(&nonrec_scroll);

        let load_more_btn = Button::with_label(i18n::t(lang, "uf.btn_load_more"));
        load_more_btn.add_css_class("if-secondary-btn");
        load_more_btn.add_css_class("if-uf-load-more");
        load_more_btn.set_hexpand(true);
        load_more_btn.set_margin_top(4);
        load_more_btn.set_margin_bottom(4);

        // Persistent scrollable Error & Event Log inside drawer
        let log_card = GtkBox::new(Orientation::Vertical, 4);
        log_card.add_css_class("if-card");
        log_card.add_css_class("if-uf-log-box");

        let log_header = GtkBox::new(Orientation::Horizontal, 6);
        let log_title = Label::new(Some(i18n::t(lang, "uf.log_title")));
        log_title.add_css_class("if-section-title");
        log_title.set_halign(Align::Start);
        log_title.set_hexpand(true);
        log_header.append(&log_title);

        let log_count_label = Label::new(Some("0"));
        log_count_label.add_css_class("if-badge");
        log_header.append(&log_count_label);

        let log_clear_btn = Button::with_label(i18n::t(lang, "uf.log_clear"));
        log_clear_btn.add_css_class("if-secondary-btn");
        log_clear_btn.set_sensitive(false);
        log_header.append(&log_clear_btn);
        log_card.append(&log_header);

        let log_list = GtkBox::new(Orientation::Vertical, 3);
        let log_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(105)
            .child(&log_list)
            .build();
        log_card.append(&log_scroll);
        nonrec_page.append(&log_card);

        stack.add_named(&nonrec_page, Some("nonrec"));
        stack.set_visible_child_name("unfollows");
        root.append(&stack);

        let runtime = Rc::new(RefCell::new(DrawerRuntimeState {
            rendered_limit: NONREC_PAGE_SIZE,
            ..DrawerRuntimeState::default()
        }));

        let drawer = Self {
            root,
            stats_label,
            sync_btn,
            cancel_sync_btn,
            sync_status_label,
            speed_dd: speed_dd.clone(),
            limit_dd: limit_dd.clone(),
            start_unfollow_btn: start_unfollow_btn.clone(),
            pause_resume_btn: pause_resume_btn.clone(),
            stop_unfollow_btn: stop_unfollow_btn.clone(),
            queue_actions_row,
            retry_failed_btn,
            clear_queue_btn,
            unfollow_progress_bar,
            unfollow_status_label,
            unfollow_telemetry_label,
            cooldown_banner,
            cooldown_banner_label,
            log_count_label,
            log_clear_btn: log_clear_btn.clone(),
            log_list,
            nonrec_filter_entry: nonrec_filter_entry.clone(),
            nonrec_count_label,
            unfollows_list,
            non_reciprocal_list,
            load_more_btn: load_more_btn.clone(),
            block_check_entry,
            block_check_btn,
            block_check_box,
            block_check_title,
            block_check_detail,
            reported_counts: Rc::new(RefCell::new((None, None))),
            runtime: runtime.clone(),
            config,
            vault,
            action_tx: action_tx.clone(),
        };

        // Wire Start / Resume Queue button
        {
            let tx = action_tx.clone();
            let s_dd = speed_dd;
            let l_dd = limit_dd;
            let rt = runtime.clone();
            start_unfollow_btn.connect_clicked(move |_| {
                let profile = match s_dd.selected() {
                    0 => UnfollowSpeedProfile::Safe,
                    2 => UnfollowSpeedProfile::Turbo,
                    3 => UnfollowSpeedProfile::Risky,
                    _ => UnfollowSpeedProfile::Balanced,
                };
                let (delay_min_secs, delay_max_secs) = profile.delay_secs_range();
                let max_batch = match l_dd.selected() {
                    1 => Some(20),
                    2 => Some(50),
                    3 => Some(100),
                    4 => Some(250),
                    _ => None,
                };
                let resume_existing = rt.borrow().pending_queue_count > 0;
                let _ = tx.try_send(UiAction::StartAutoUnfollow {
                    delay_min_secs,
                    delay_max_secs,
                    max_batch,
                    profile,
                    resume_existing,
                });
            });
        }

        // Wire Pause / Continue toggle button
        {
            let tx = action_tx.clone();
            let rt = runtime.clone();
            pause_resume_btn.connect_clicked(move |_| {
                let is_paused = rt.borrow().unfollow_state == "paused";
                let action = if is_paused {
                    UiAction::ResumeAutoUnfollow
                } else {
                    UiAction::PauseAutoUnfollow
                };
                let _ = tx.try_send(action);
            });
        }

        // Wire Stop button
        {
            let tx = action_tx.clone();
            stop_unfollow_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::StopAutoUnfollow);
            });
        }

        // Wire Header refresh button
        {
            let tx = action_tx;
            refresh_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::TriggerFollowersSync);
            });
        }

        // Wire Filter input
        {
            let d = drawer.clone();
            nonrec_filter_entry.connect_changed(move |_| {
                d.runtime.borrow_mut().rendered_limit = NONREC_PAGE_SIZE;
                d.refresh_non_reciprocal();
            });
        }

        // Wire "Load more" pagination button
        {
            let d = drawer.clone();
            load_more_btn.connect_clicked(move |_| {
                d.load_more_non_reciprocal();
            });
        }

        // Wire "Clear log" button
        {
            let d = drawer.clone();
            log_clear_btn.connect_clicked(move |_| {
                d.clear_error_log();
            });
        }

        drawer.render_error_log();
        drawer.refresh();
        drawer
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn focus_block_checker(&self) {
        self.block_check_entry.grab_focus();
    }

    pub fn set_block_check_loading(&self, username: &str) {
        let lang = self.config.borrow().language;
        self.block_check_btn.set_sensitive(false);
        self.block_check_title.remove_css_class("if-error-label");
        self.block_check_title.add_css_class("if-card-title");
        self.block_check_title.set_text(&format!(
            "{} @{username}...",
            i18n::tr(lang, "Verificando", "Checking")
        ));
        self.block_check_detail.set_text(i18n::tr(
            lang,
            "Comparando sua sessão autenticada com a consulta pública anônima.",
            "Comparing your authenticated session with the anonymous public lookup.",
        ));
        self.block_check_box.set_visible(true);
    }

    pub fn set_block_check_result(&self, title: &str, detail: &str, is_alert: bool) {
        self.block_check_btn.set_sensitive(true);
        if is_alert {
            self.block_check_title.remove_css_class("if-card-title");
            self.block_check_title.add_css_class("if-error-label");
        } else {
            self.block_check_title.remove_css_class("if-error-label");
            self.block_check_title.add_css_class("if-card-title");
        }
        self.block_check_title.set_text(title);
        self.block_check_detail.set_text(detail);
        self.block_check_box.set_visible(true);
    }

    pub fn set_sync_status(&self, msg: &str) {
        let trimmed = msg.trim();
        self.sync_status_label.set_text(trimmed);
        self.sync_status_label.set_visible(!trimmed.is_empty());
    }

    pub fn set_syncing(&self, syncing: bool) {
        self.sync_btn.set_sensitive(!syncing);
        self.cancel_sync_btn.set_visible(syncing);
        self.cancel_sync_btn.set_sensitive(syncing);
    }

    pub fn set_reported_counts(
        &self,
        reported_followers: Option<u32>,
        reported_following: Option<u32>,
    ) {
        *self.reported_counts.borrow_mut() = (reported_followers, reported_following);
        self.update_counts_only();
    }

    /// Returns `true` while an unfollow batch or single-user unfollow is running, paused,
    /// cooling down, or waiting for JS stop confirmation.
    pub fn is_unfollow_active(&self) -> bool {
        let rt = self.runtime.borrow();
        rt.batch_active || rt.stopping
    }

    /// Transitions the Stop button into busy `"Parando..."` state until JS confirms stopped
    /// or [`Self::reset_transient_state`] is called.
    pub fn mark_stopping(&self) {
        let lang = self.config.borrow().language;
        {
            let mut rt = self.runtime.borrow_mut();
            rt.stopping = true;
            rt.batch_active = true;
            rt.unfollow_state = "stopping".to_owned();
        }
        self.start_unfollow_btn.set_visible(false);
        self.start_unfollow_btn.set_sensitive(false);
        self.pause_resume_btn.set_visible(true);
        self.pause_resume_btn.set_sensitive(false);
        self.stop_unfollow_btn.set_visible(true);
        self.stop_unfollow_btn
            .set_label(i18n::t(lang, "uf.btn_stopping"));
        self.stop_unfollow_btn.set_sensitive(false);
        self.queue_actions_row.set_visible(false);
        self.unfollow_status_label
            .set_text(i18n::t(lang, "uf.btn_stopping"));
        self.unfollow_status_label.set_visible(true);
    }

    /// Legacy/simple progress helper forwarding to [`Self::set_unfollow_progress_detail`].
    pub fn set_unfollow_progress(&self, msg: &str, running: bool) {
        let state = if running { "running" } else { "stopped" }.to_owned();
        self.set_unfollow_progress_detail(&UnfollowProgressDetail {
            message: msg.to_owned(),
            running,
            state,
            ..UnfollowProgressDetail::default()
        });
    }

    /// Updates progress bar, telemetry strip, cooldown/pause banner, button state machine,
    /// and per-row unfollow button sensitivity cleanly without rebuilding the list.
    pub fn set_unfollow_progress_detail(&self, detail: &UnfollowProgressDetail) {
        let lang = self.config.borrow().language;
        let norm_state = if detail.state.trim().is_empty() {
            if detail.running {
                "running".to_owned()
            } else {
                "completed".to_owned()
            }
        } else {
            detail.state.trim().to_ascii_lowercase()
        };

        let is_terminal = matches!(
            norm_state.as_str(),
            "stopped" | "completed" | "halted_limit" | "halted_auth" | "halted_error" | "idle"
        );
        let new_active = !is_terminal
            && (detail.running || matches!(norm_state.as_str(), "running" | "paused" | "cooldown"));

        let (prev_active, counts) = {
            let mut rt = self.runtime.borrow_mut();
            let prev = rt.batch_active;
            rt.batch_active = new_active;
            if is_terminal || !new_active {
                rt.stopping = false;
            }
            rt.unfollow_state = norm_state.clone();
            rt.last_progress = Some(detail.clone());
            (prev, rt.last_counts.clone())
        };

        // Progress bar
        if detail.total > 0 {
            let frac = (f64::from(detail.done) / f64::from(detail.total)).clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            self.unfollow_progress_bar.set_fraction(frac);
            self.unfollow_progress_bar.set_text(Some(&format!(
                "{}/{} ({pct}%)",
                detail.done, detail.total
            )));
            self.unfollow_progress_bar.set_visible(true);
        } else if !new_active {
            self.unfollow_progress_bar.set_visible(false);
        }

        // Status line
        let trimmed_msg = detail.message.trim();
        let state_label = localized_state_label(lang, &norm_state);
        let status_text = if trimmed_msg.is_empty() {
            state_label.to_owned()
        } else if state_label.is_empty() || trimmed_msg.contains(state_label) {
            trimmed_msg.to_owned()
        } else {
            format!("{state_label} · {trimmed_msg}")
        };
        self.unfollow_status_label.set_text(&status_text);
        self.unfollow_status_label
            .set_visible(!status_text.is_empty());

        // Cooldown / Paused banner
        self.update_banner_for_state(
            lang,
            &norm_state,
            detail.cooldown_secs_remaining,
            (!trimmed_msg.is_empty()).then_some(trimmed_msg),
            detail.error_detail.as_deref(),
            &counts,
        );

        // Telemetry strip
        self.render_telemetry_strip(lang, Some(detail), &counts);

        // Buttons & dropdowns
        self.sync_control_buttons(lang, &norm_state, new_active, &counts);

        // Update per-row "Deixar de seguir" sensitivity only when active state actually changes
        if prev_active != new_active {
            self.set_row_unfollow_buttons_blocked(new_active);
        }
    }

    /// Incrementally removes a single user's row widget from the non-reciprocal list and
    /// refreshes fast SQL `COUNT(*)` header stats without tearing down the rest of the drawer.
    pub fn remove_non_reciprocal_user(&self, username: &str, update_reported_following: bool) {
        let norm = normalize_username(username);
        if norm.is_empty() {
            return;
        }

        if update_reported_following {
            let mut rep = self.reported_counts.borrow_mut();
            if let Some(ref mut rep_following) = rep.1 {
                *rep_following = rep_following.saturating_sub(1);
            }
        }

        let (removed_card, needs_next_page, total_matched, shown) = {
            let mut rt = self.runtime.borrow_mut();
            rt.cached_matched
                .retain(|rec| normalize_username(&rec.username) != norm);
            let card = rt.nonrec_rows.remove(&norm).map(|row| row.card);
            if card.is_some() {
                rt.shown_nonrec_count = rt.shown_nonrec_count.saturating_sub(1);
            }
            let total = rt.cached_matched.len();
            let shown = rt.shown_nonrec_count;
            let refill = shown == 0 && total > 0;
            (card, refill, total, shown)
        };

        if let Some(card) = removed_card {
            self.non_reciprocal_list.remove(&card);
        }

        if needs_next_page {
            self.append_next_nonrec_rows(NONREC_PAGE_SIZE);
        } else if total_matched == 0 {
            if self.load_more_btn.parent().is_some() {
                self.non_reciprocal_list.remove(&self.load_more_btn);
            }
            if self.non_reciprocal_list.first_child().is_none() {
                let lang = self.config.borrow().language;
                let has_query = !self
                    .nonrec_filter_entry
                    .text()
                    .trim()
                    .trim_start_matches('@')
                    .is_empty();
                let empty = Label::new(Some(if has_query {
                    i18n::t(lang, "uf.empty_nonrec_filter")
                } else {
                    i18n::t(lang, "uf.empty_nonrec")
                }));
                empty.add_css_class("if-muted-label");
                empty.set_wrap(true);
                empty.set_margin_top(20);
                self.non_reciprocal_list.append(&empty);
            }
            self.update_nonrec_count_ui(0, 0);
        } else {
            self.update_nonrec_count_ui(shown, total_matched);
        }

        self.update_counts_only();
    }

    /// Refreshes overview KPIs, rolling 1h/24h unfollow counters, and queue button counts
    /// using pure SQL `COUNT(*)` queries (zero full-list widget rebuilds).
    pub fn update_counts_only(&self) {
        let (account_id, lang) = {
            let cfg = self.config.borrow();
            (cfg.active_account_id.clone(), cfg.language)
        };
        let counts = self
            .vault
            .follower_counts(&account_id)
            .unwrap_or_default();

        let (rep_followers, rep_following) = *self.reported_counts.borrow();
        let overview = &counts.overview;

        let followers_part = match rep_followers {
            Some(rep) if rep as usize != overview.followers_count => {
                format!(
                    "{}: {} {} ({} {})",
                    i18n::tr(lang, "Seguidores", "Followers"),
                    overview.followers_count,
                    i18n::tr(lang, "ativos", "active"),
                    rep,
                    i18n::tr(lang, "no perfil", "on profile")
                )
            }
            _ => {
                format!(
                    "{}: {}",
                    i18n::tr(lang, "Seguidores", "Followers"),
                    overview.followers_count
                )
            }
        };
        let following_part = match rep_following {
            Some(rep) if rep as usize != overview.following_count => {
                format!(
                    "{} {} ({} {})",
                    i18n::tr(lang, "Seguindo", "Following"),
                    overview.following_count,
                    rep,
                    i18n::tr(lang, "no perfil", "on profile")
                )
            }
            _ => {
                format!(
                    "{}: {}",
                    i18n::tr(lang, "Seguindo", "Following"),
                    overview.following_count
                )
            }
        };

        let summary_text = format!(
            "{followers_part}  ·  {following_part}  ·  {}: {}  ·  {}: {}  ·  {}: {}",
            i18n::tr(lang, "Mútuos", "Mutual"),
            overview.mutual_count,
            i18n::tr(lang, "Não recíprocos", "Non-reciprocal"),
            overview.non_reciprocal_count,
            i18n::tr(lang, "Unfollows", "Unfollows"),
            overview.unfollow_events_count
        );
        self.stats_label.set_text(&summary_text);

        let (batch_active, state, last_prog) = {
            let mut rt = self.runtime.borrow_mut();
            rt.pending_queue_count = counts.queue.pending;
            rt.last_counts = counts.clone();
            (
                rt.batch_active || rt.stopping,
                rt.unfollow_state.clone(),
                rt.last_progress.clone(),
            )
        };

        self.render_telemetry_strip(lang, last_prog.as_ref(), &counts);
        self.sync_control_buttons(lang, &state, batch_active, &counts);

        if !batch_active {
            self.update_banner_for_state(
                lang,
                "idle",
                0,
                None,
                counts.queue.last_error.as_deref(),
                &counts,
            );
        }
    }

    /// Appends a persistent timestamped entry to the drawer's scrollable error & event log.
    /// `level` is typically `"error"`, `"warn"`, or `"info"`.
    pub fn append_error_log(&self, level: &str, message: &str) {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return;
        }
        let norm_level = level.trim().to_ascii_lowercase();
        let timestamp = Local::now().format("%H:%M:%S").to_string();

        {
            let mut rt = self.runtime.borrow_mut();
            // Avoid flooding duplicate consecutive messages
            if let Some(front) = rt.error_logs.front()
                && front.message == trimmed
                && front.level == norm_level
            {
                return;
            }
            rt.error_logs.push_front(LogEntry {
                timestamp,
                level: norm_level,
                message: trimmed.to_owned(),
            });
            while rt.error_logs.len() > MAX_ERROR_LOG_ENTRIES {
                rt.error_logs.pop_back();
            }
        }
        self.render_error_log();
    }

    /// Clears the session error & event log panel.
    pub fn clear_error_log(&self) {
        self.runtime.borrow_mut().error_logs.clear();
        self.render_error_log();
    }

    /// Resets transient sync/unfollow runtime state (used on account switch, WebView reload,
    /// or account removal so UI controls can never remain locked).
    pub fn reset_transient_state(&self) {
        let lang = self.config.borrow().language;
        self.set_syncing(false);
        self.set_sync_status("");
        *self.reported_counts.borrow_mut() = (None, None);

        {
            let mut rt = self.runtime.borrow_mut();
            rt.batch_active = false;
            rt.stopping = false;
            rt.unfollow_state.clear();
            rt.last_progress = None;
            rt.rendered_limit = NONREC_PAGE_SIZE;
            rt.error_logs.clear();
            rt.log_hydrated_for_account = None;
        }

        self.unfollow_progress_bar.set_fraction(0.0);
        self.unfollow_progress_bar.set_text(None);
        self.unfollow_progress_bar.set_visible(false);
        self.unfollow_status_label.set_text("");
        self.unfollow_status_label.set_visible(false);
        self.cooldown_banner.set_visible(false);
        self.cooldown_banner.remove_css_class("is-cooldown");
        self.cooldown_banner.remove_css_class("is-paused");
        self.speed_dd.set_sensitive(true);
        self.limit_dd.set_sensitive(true);
        self.stop_unfollow_btn
            .set_label(i18n::t(lang, "uf.btn_stop"));
        self.set_row_unfollow_buttons_blocked(false);
        self.render_error_log();
        self.update_counts_only();
    }

    /// Full drawer refresh: fast counts + unfollows timeline + non-reciprocal list.
    /// Call on sync completion, whitelist toggle, drawer open, or account switch — NOT per unfollow.
    pub fn refresh(&self) {
        self.hydrate_failed_logs_if_needed();
        self.update_counts_only();
        self.refresh_unfollows();
        self.refresh_non_reciprocal();
    }

    fn hydrate_failed_logs_if_needed(&self) {
        let (account_id, lang) = {
            let cfg = self.config.borrow();
            (cfg.active_account_id.clone(), cfg.language)
        };
        let should_hydrate = {
            let rt = self.runtime.borrow();
            rt.log_hydrated_for_account.as_deref() != Some(account_id.as_str())
                && rt.error_logs.is_empty()
        };
        if !should_hydrate {
            return;
        }

        let failed_items = self
            .vault
            .list_failed_unfollows(&account_id, 20)
            .unwrap_or_default();
        {
            let mut rt = self.runtime.borrow_mut();
            rt.log_hydrated_for_account = Some(account_id);
            for item in failed_items {
                let ts = DateTime::<Utc>::from_timestamp(item.updated_at, 0)
                    .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S").to_string())
                    .unwrap_or_else(|| "--:--".to_owned());
                let detail = item
                    .last_error
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(i18n::tr(
                        lang,
                        "falha anterior na fila",
                        "previous queue failure",
                    ));
                rt.error_logs.push_back(LogEntry {
                    timestamp: ts,
                    level: "error".to_owned(),
                    message: format!("@{}: {detail}", item.username),
                });
                if rt.error_logs.len() >= MAX_ERROR_LOG_ENTRIES {
                    break;
                }
            }
        }
        self.render_error_log();
    }

    fn render_error_log(&self) {
        let lang = self.config.borrow().language;
        while let Some(child) = self.log_list.first_child() {
            self.log_list.remove(&child);
        }

        let entries: Vec<LogEntry> = self.runtime.borrow().error_logs.iter().cloned().collect();
        self.log_count_label.set_text(&entries.len().to_string());
        self.log_clear_btn.set_sensitive(!entries.is_empty());

        if entries.is_empty() {
            let empty = Label::new(Some(i18n::t(lang, "uf.log_empty")));
            empty.add_css_class("if-muted-label");
            empty.set_halign(Align::Start);
            empty.set_wrap(true);
            self.log_list.append(&empty);
            return;
        }

        for entry in entries {
            let line = Label::new(Some(&format!("[{}] {}", entry.timestamp, entry.message)));
            line.add_css_class("if-uf-log-entry");
            match entry.level.as_str() {
                "error" => line.add_css_class("is-error"),
                "warn" | "warning" => line.add_css_class("is-warn"),
                _ => line.add_css_class("if-muted-label"),
            }
            line.set_halign(Align::Start);
            line.set_wrap(true);
            line.set_selectable(true);
            self.log_list.append(&line);
        }
    }

    fn render_telemetry_strip(
        &self,
        lang: Language,
        detail: Option<&UnfollowProgressDetail>,
        counts: &FollowerCounts,
    ) {
        let lbl_1h = i18n::t(lang, "uf.stat_last_hour");
        let lbl_24h = i18n::t(lang, "uf.stat_last_24h");

        if let Some(d) = detail
            && (d.total > 0 || d.running || d.succeeded > 0 || d.skipped > 0 || d.failed > 0)
        {
            let remaining = d.total.saturating_sub(d.done);
            let lbl_removed = i18n::t(lang, "uf.stat_removed");
            let lbl_skipped = i18n::t(lang, "uf.stat_skipped");
            let lbl_failed = i18n::t(lang, "uf.stat_failed");
            let lbl_remaining = i18n::t(lang, "uf.stat_remaining");
            let lbl_speed = i18n::t(lang, "uf.stat_speed");
            let lbl_eta = i18n::t(lang, "uf.stat_eta");

            let speed_part = if d.rate_per_min > 0.05 {
                format!("{:.1}/min", d.rate_per_min)
            } else {
                "--".to_owned()
            };
            let eta_part = if d.eta_secs > 0 {
                format_duration_compact(d.eta_secs)
            } else {
                "--".to_owned()
            };

            self.unfollow_telemetry_label.set_text(&format!(
                "{lbl_removed}: {}  ·  {lbl_skipped}: {}  ·  {lbl_failed}: {}  ·  {lbl_remaining}: {}\n{lbl_speed}: {speed_part}  ·  {lbl_eta}: {eta_part}  ·  {lbl_1h}: {}  ·  {lbl_24h}: {}",
                d.succeeded,
                d.skipped,
                d.failed,
                remaining,
                counts.queue.done_last_hour,
                counts.queue.done_last_24h,
            ));
        } else {
            let mut parts = vec![format!(
                "{lbl_1h}: {}  ·  {lbl_24h}: {}",
                counts.queue.done_last_hour, counts.queue.done_last_24h
            )];
            if counts.queue.pending > 0 {
                parts.push(format!(
                    "{} {}",
                    counts.queue.pending,
                    i18n::t(lang, "uf.stat_pending")
                ));
            }
            if counts.queue.failed > 0 {
                parts.push(format!(
                    "{}: {}",
                    i18n::t(lang, "uf.stat_failed"),
                    counts.queue.failed
                ));
            }
            self.unfollow_telemetry_label.set_text(&parts.join("  ·  "));
        }
    }

    fn update_banner_for_state(
        &self,
        lang: Language,
        state: &str,
        cooldown_secs_remaining: u32,
        progress_message: Option<&str>,
        error_detail: Option<&str>,
        counts: &FollowerCounts,
    ) {
        self.cooldown_banner.remove_css_class("is-cooldown");
        self.cooldown_banner.remove_css_class("is-paused");

        if state == "cooldown" {
            self.cooldown_banner.add_css_class("is-cooldown");
            let text = format_cooldown_banner_text(
                lang,
                cooldown_secs_remaining,
                progress_message,
                error_detail,
            );
            self.cooldown_banner_label.set_text(&text);
            self.cooldown_banner.set_visible(true);
            return;
        }

        if state == "paused" {
            self.cooldown_banner.add_css_class("is-paused");
            let text = i18n::tr(
                lang,
                "Lote pausado. Clique em \"Continuar\" para retomar ou \"Parar\" para encerrar mantendo a fila.",
                "Batch paused. Click \"Resume\" to continue or \"Stop\" to finish while keeping the queue."
            );
            self.cooldown_banner_label.set_text(text);
            self.cooldown_banner.set_visible(true);
            return;
        }

        let persisted_cd = counts.queue.active_cooldown_remaining_secs();
        if state == "idle" && persisted_cd > 0 {
            self.cooldown_banner.add_css_class("is-cooldown");
            let countdown = format_countdown_mmss(persisted_cd);
            let text = format!("{} ({countdown})", i18n::t(lang, "uf.state_cooldown"));
            self.cooldown_banner_label.set_text(&text);
            self.cooldown_banner.set_visible(true);
            return;
        }

        self.cooldown_banner.set_visible(false);
    }

    fn sync_control_buttons(
        &self,
        lang: Language,
        state: &str,
        batch_active: bool,
        counts: &FollowerCounts,
    ) {
        let stopping = self.runtime.borrow().stopping;
        self.speed_dd.set_sensitive(!batch_active);
        self.limit_dd.set_sensitive(!batch_active);

        if batch_active {
            self.start_unfollow_btn.set_visible(false);
            self.start_unfollow_btn.set_sensitive(false);

            self.pause_resume_btn.set_visible(true);
            if stopping {
                self.pause_resume_btn.set_sensitive(false);
                self.stop_unfollow_btn.set_visible(true);
                self.stop_unfollow_btn
                    .set_label(i18n::t(lang, "uf.btn_stopping"));
                self.stop_unfollow_btn.set_sensitive(false);
            } else {
                let pause_lbl = if state == "paused" {
                    i18n::t(lang, "uf.btn_continue")
                } else {
                    i18n::t(lang, "uf.btn_pause")
                };
                self.pause_resume_btn.set_label(pause_lbl);
                self.pause_resume_btn.set_sensitive(true);

                self.stop_unfollow_btn.set_visible(true);
                self.stop_unfollow_btn
                    .set_label(i18n::t(lang, "uf.btn_stop"));
                self.stop_unfollow_btn.set_sensitive(true);
            }
            self.queue_actions_row.set_visible(false);
        } else {
            self.pause_resume_btn.set_visible(false);
            self.pause_resume_btn.set_sensitive(false);
            self.stop_unfollow_btn.set_visible(false);
            self.stop_unfollow_btn.set_sensitive(false);
            self.stop_unfollow_btn
                .set_label(i18n::t(lang, "uf.btn_stop"));

            let pending = counts.queue.pending;
            let failed = counts.queue.failed;

            if pending > 0 {
                self.start_unfollow_btn.set_label(&format!(
                    "{} ({pending} {})",
                    i18n::t(lang, "uf.btn_resume_queue"),
                    i18n::t(lang, "uf.stat_pending")
                ));
            } else {
                self.start_unfollow_btn
                    .set_label(i18n::t(lang, "uf.btn_start"));
            }
            self.start_unfollow_btn.set_visible(true);
            self.start_unfollow_btn.set_sensitive(true);

            let has_queue_actions = pending > 0 || failed > 0;
            self.queue_actions_row.set_visible(has_queue_actions);
            self.retry_failed_btn.set_visible(failed > 0);
            if failed > 0 {
                self.retry_failed_btn.set_label(&format!(
                    "{} ({failed})",
                    i18n::t(lang, "uf.btn_retry_failed")
                ));
            }
            self.clear_queue_btn.set_visible(has_queue_actions);
        }
    }

    fn set_row_unfollow_buttons_blocked(&self, blocked: bool) {
        let rt = self.runtime.borrow();
        for row in rt.nonrec_rows.values() {
            row.unfollow_btn
                .set_sensitive(!row.is_protected && !blocked);
        }
    }

    fn refresh_unfollows(&self) {
        let (account_id, lang) = {
            let cfg = self.config.borrow();
            (cfg.active_account_id.clone(), cfg.language)
        };

        while let Some(child) = self.unfollows_list.first_child() {
            self.unfollows_list.remove(&child);
        }

        let events = self
            .vault
            .list_unfollow_events(&account_id, Some(FollowerRelationship::Follower), 100)
            .unwrap_or_default();

        if events.is_empty() {
            let empty = Label::new(Some(i18n::t(lang, "uf.empty_unfollows")));
            empty.add_css_class("if-muted-label");
            empty.set_wrap(true);
            empty.set_margin_top(20);
            self.unfollows_list.append(&empty);
        } else {
            for ev in events {
                let card = GtkBox::new(Orientation::Horizontal, 8);
                card.add_css_class("if-card");

                let info = GtkBox::new(Orientation::Vertical, 2);
                info.set_hexpand(true);
                let u_lbl = Label::new(Some(&format!("@{}", ev.username)));
                u_lbl.add_css_class("if-card-title");
                u_lbl.set_halign(Align::Start);
                info.append(&u_lbl);

                let ts = DateTime::<Utc>::from_timestamp(ev.unfollowed_at, 0)
                    .map(|dt| dt.with_timezone(&Local).format("%d/%m/%Y %H:%M").to_string())
                    .unwrap_or_else(|| {
                        if lang == Language::En {
                            "recently".to_owned()
                        } else {
                            "recentemente".to_owned()
                        }
                    });
                let sub_str = if lang == Language::En {
                    format!("Unfollowed on {ts}")
                } else {
                    format!("Deixou de seguir em {ts}")
                };
                let sub = Label::new(Some(&sub_str));
                sub.add_css_class("if-muted-label");
                sub.set_halign(Align::Start);
                info.append(&sub);

                card.append(&info);

                let copy_btn = Button::with_label(if lang == Language::En {
                    "Copy @"
                } else {
                    "Copiar @"
                });
                let lang = self.config.borrow().language;
                copy_btn.set_label(i18n::tr(lang, "Copiar @", "Copy @"));
                copy_btn.add_css_class("if-secondary-btn");
                let tx = self.action_tx.clone();
                let uname = ev.username.clone();
                copy_btn.connect_clicked(move |_| {
                    let _ = tx.try_send(UiAction::CopyToClipboard {
                        kind: "username".to_owned(),
                        text: format!("@{uname}"),
                    });
                });
                card.append(&copy_btn);
                self.unfollows_list.append(&card);
            }
        }
    }

    fn refresh_non_reciprocal(&self) {
        let cfg = self.config.borrow().clone();
        let account_id = cfg.active_account_id.clone();
        let lang = cfg.language;

        while let Some(child) = self.non_reciprocal_list.first_child() {
            self.non_reciprocal_list.remove(&child);
        }

        let all_nonrec = self
            .vault
            .non_reciprocal_followers(&account_id)
            .unwrap_or_default();

        let query = self
            .nonrec_filter_entry
            .text()
            .trim()
            .trim_start_matches('@')
            .to_ascii_lowercase();

        let matched: Vec<FollowerRecord> = if query.is_empty() {
            all_nonrec
        } else {
            all_nonrec
                .into_iter()
                .filter(|rec| rec.username.to_ascii_lowercase().contains(&query))
                .collect()
        };

        let page_limit = {
            let mut rt = self.runtime.borrow_mut();
            rt.nonrec_rows.clear();
            rt.shown_nonrec_count = 0;
            rt.cached_matched = matched;
            rt.rendered_limit.max(NONREC_PAGE_SIZE)
        };

        let total_matched = self.runtime.borrow().cached_matched.len();
        if total_matched == 0 {
            self.nonrec_count_label.set_text("");
            let empty = Label::new(Some(if query.is_empty() {
                i18n::t(lang, "uf.empty_nonrec")
            } else {
                i18n::t(lang, "uf.empty_nonrec_filter")
            }));
            empty.add_css_class("if-muted-label");
            empty.set_wrap(true);
            empty.set_margin_top(20);
            self.non_reciprocal_list.append(&empty);
            return;
        }

        self.append_next_nonrec_rows(page_limit);
    }

    fn load_more_non_reciprocal(&self) {
        {
            let mut rt = self.runtime.borrow_mut();
            rt.rendered_limit = rt.rendered_limit.saturating_add(NONREC_PAGE_SIZE);
        }
        self.append_next_nonrec_rows(NONREC_PAGE_SIZE);
    }

    fn append_next_nonrec_rows(&self, count: usize) {
        let cfg = self.config.borrow().clone();
        let lang = cfg.language;

        if self.load_more_btn.parent().is_some() {
            self.non_reciprocal_list.remove(&self.load_more_btn);
        }

        let (slice, batch_active, total_matched) = {
            let rt = self.runtime.borrow();
            let start = rt.shown_nonrec_count;
            let total = rt.cached_matched.len();
            let end = start.saturating_add(count).min(total);
            let items = if start < end {
                rt.cached_matched[start..end].to_vec()
            } else {
                Vec::new()
            };
            (items, rt.batch_active || rt.stopping, total)
        };

        let mut added = 0usize;
        for rec in slice {
            let norm = normalize_username(&rec.username);
            if self.runtime.borrow().nonrec_rows.contains_key(&norm) {
                continue;
            }
            let row = self.build_nonrec_row(&rec, &cfg, lang, batch_active);
            self.non_reciprocal_list.append(&row.card);
            self.runtime.borrow_mut().nonrec_rows.insert(norm, row);
            added += 1;
        }

        let shown = {
            let mut rt = self.runtime.borrow_mut();
            rt.shown_nonrec_count = rt.shown_nonrec_count.saturating_add(added);
            rt.shown_nonrec_count
        };

        self.update_nonrec_count_ui(shown, total_matched);
    }

    fn build_nonrec_row(
        &self,
        rec: &FollowerRecord,
        cfg: &AppConfig,
        lang: Language,
        batch_active: bool,
    ) -> NonRecRowWidgets {
        let is_protected = cfg.is_unfollow_whitelisted(&rec.username);
        let card = GtkBox::new(Orientation::Horizontal, 6);
        card.add_css_class("if-card");

        let info = GtkBox::new(Orientation::Vertical, 2);
        info.set_hexpand(true);
        let u_lbl = Label::new(Some(&format!("@{}", rec.username)));
        u_lbl.add_css_class("if-card-title");
        u_lbl.set_halign(Align::Start);
        info.append(&u_lbl);

        let sub_text = if is_protected {
            i18n::t(lang, "uf.row_protected")
        } else {
            i18n::t(lang, "uf.row_nonrec")
        };
        let sub = Label::new(Some(sub_text));
        sub.add_css_class("if-muted-label");
        sub.set_halign(Align::Start);
        info.append(&sub);
        card.append(&info);

        let protect_btn = Button::with_label(if is_protected {
            i18n::t(lang, "uf.btn_protected")
        } else {
            i18n::t(lang, "uf.btn_protect")
        });
        protect_btn.add_css_class(if is_protected {
            "if-pill-accent"
        } else {
            "if-secondary-btn"
        });
        {
            let tx = self.action_tx.clone();
            let uname = rec.username.clone();
            protect_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::ToggleUnfollowWhitelist(uname.clone()));
            });
        }
        card.append(&protect_btn);

        let unfollow_btn = Button::with_label(i18n::t(lang, "uf.btn_unfollow"));
        unfollow_btn.add_css_class("if-danger-btn");
        unfollow_btn.set_sensitive(!is_protected && !batch_active);
        {
            let tx = self.action_tx.clone();
            let uname = rec.username.clone();
            unfollow_btn.connect_clicked(move |_| {
                let _ = tx.try_send(UiAction::UnfollowSingleUser(uname.clone()));
            });
        }
        card.append(&unfollow_btn);

        NonRecRowWidgets {
            card,
            unfollow_btn,
            is_protected,
        }
    }

    fn update_nonrec_count_ui(&self, shown: usize, total_matched: usize) {
        let lang = self.config.borrow().language;
        if total_matched == 0 {
            self.nonrec_count_label.set_text("");
            if self.load_more_btn.parent().is_some() {
                self.non_reciprocal_list.remove(&self.load_more_btn);
            }
            return;
        }

        if total_matched > shown {
            let remaining = total_matched - shown;
            let next_chunk = remaining.min(NONREC_PAGE_SIZE);
            if lang == Language::En {
                self.nonrec_count_label.set_text(&format!(
                    "{} {shown} {} {total_matched} {}",
                    i18n::tr(lang, "Mostrando", "Showing"),
                    i18n::tr(lang, "de", "of"),
                    i18n::tr(lang, "não recíprocos", "non-reciprocal accounts")
                ));
                self.load_more_btn.set_label(&format!(
                    "{} (+{next_chunk} · {remaining} {})",
                    i18n::t(lang, "uf.btn_load_more"),
                    i18n::tr(lang, "restantes", "left")
                ));
            } else {
                self.nonrec_count_label.set_text(&format!(
                    "{} {shown} {} {total_matched} {}",
                    i18n::tr(lang, "Mostrando", "Showing"),
                    i18n::tr(lang, "de", "of"),
                    i18n::tr(lang, "não recíprocos", "non-reciprocal")
                ));
                self.load_more_btn.set_label(&format!(
                    "{} (+{next_chunk} · {remaining} {})",
                    i18n::t(lang, "uf.btn_load_more"),
                    i18n::tr(lang, "restantes", "left")
                ));
            }
            if self.load_more_btn.parent().is_none() {
                self.non_reciprocal_list.append(&self.load_more_btn);
            }
        } else {
            self.nonrec_count_label.set_text(&format!(
                "{} {total_matched} {}",
                i18n::tr(lang, "Mostrando", "Showing"),
                i18n::tr(lang, "conta(s) não recíproca(s)", "non-reciprocal account(s)")
            ));
            if self.load_more_btn.parent().is_some() {
                self.non_reciprocal_list.remove(&self.load_more_btn);
            }
        }
    }
}

fn normalize_username(raw: &str) -> String {
    raw.trim().trim_start_matches('@').to_ascii_lowercase()
}

fn localized_state_label(lang: Language, state: &str) -> &'static str {
    match state {
        "running" => i18n::t(lang, "uf.state_running"),
        "paused" => i18n::t(lang, "uf.state_paused"),
        "cooldown" => i18n::t(lang, "uf.state_cooldown"),
        "stopped" => i18n::t(lang, "uf.state_stopped"),
        "completed" => i18n::t(lang, "uf.state_completed"),
        "halted_limit" => i18n::t(lang, "uf.state_halted_limit"),
        "halted_auth" => i18n::t(lang, "uf.state_halted_auth"),
        "halted_error" => i18n::t(lang, "uf.state_halted_error"),
        _ => "",
    }
}

fn format_countdown_mmss(secs: u32) -> String {
    let mins = secs / 60;
    let rem_secs = secs % 60;
    format!("{mins:02}:{rem_secs:02}")
}

fn format_cooldown_banner_text(
    lang: Language,
    cooldown_secs_remaining: u32,
    progress_message: Option<&str>,
    error_detail: Option<&str>,
) -> String {
    let countdown = format_countdown_mmss(cooldown_secs_remaining);
    if let Some(detail) = error_detail.map(str::trim).filter(|s| !s.is_empty()) {
        let base = i18n::t(lang, "uf.cooldown_banner");
        if cooldown_secs_remaining > 0 {
            format!("{base} ({countdown}) · {detail}")
        } else {
            format!("{base} · {detail}")
        }
    } else {
        let base = progress_message
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| i18n::t(lang, "uf.state_cooldown"));
        if cooldown_secs_remaining > 0 && !base.contains(&countdown) {
            format!("{base} ({countdown})")
        } else {
            base.to_owned()
        }
    }
}

fn format_duration_compact(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawer_formatting_and_state_helpers_work() {
        assert_eq!(normalize_username("  @Alice_Test "), "alice_test");
        assert_eq!(format_countdown_mmss(0), "00:00");
        assert_eq!(format_countdown_mmss(65), "01:05");
        assert_eq!(format_countdown_mmss(900), "15:00");
        assert_eq!(format_duration_compact(42), "42s");
        assert_eq!(format_duration_compact(125), "2m 05s");
        assert_eq!(format_duration_compact(3_720), "1h 02m");
        assert!(!localized_state_label(Language::PtBr, "cooldown").is_empty());
        assert!(!localized_state_label(Language::En, "halted_limit").is_empty());
        assert_eq!(localized_state_label(Language::PtBr, "unknown"), "");

        // 429 cooldown with error_detail uses uf.cooldown_banner
        let rl_banner = format_cooldown_banner_text(
            Language::PtBr,
            300,
            Some("Cooldown"),
            Some("HTTP 429 Please wait"),
        );
        assert!(rl_banner.contains("429"));
        assert!(rl_banner.contains("(05:00)"));
        assert!(rl_banner.contains("HTTP 429 Please wait"));

        // Routine burst pause (error_detail == None) does NOT claim 429
        let burst_banner = format_cooldown_banner_text(
            Language::PtBr,
            35,
            Some("Pausa entre rajadas"),
            None,
        );
        assert!(!burst_banner.contains("429"));
        assert!(burst_banner.contains("Pausa entre rajadas"));
        assert!(burst_banner.contains("(00:35)"));

        // Fallback when both progress_message and error_detail are None
        let fallback_banner = format_cooldown_banner_text(Language::En, 90, None, None);
        assert!(!fallback_banner.contains("429"));
        assert!(fallback_banner.contains("(01:30)"));
    }
}
