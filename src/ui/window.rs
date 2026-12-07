//! Main GTK4 application window for InstaFast Plus.
//!
//! Assembles the Instagram-themed shell: top bar, left `NavRail`, center `WebViewHost`,
//! right slide-over drawers (`Settings`, `Downloads`, `Vault`, `Followers`, `Accounts`),
//! `CommandPalette` (Ctrl+K), `LockScreen`, `ChatUnlockModal`, toast overlay,
//! `ksni` system tray, single-instance listener, and full `JsEvent` / `UiAction` loops.

use crate::core::accounts::{add_account, remove_account, switch_account};
use crate::core::app_lock::AppLockState;
use crate::core::config::{AppConfig, ConfigStore, ProxyConfig};
use crate::core::i18n;
use crate::core::instance::InstanceCommand;
pub use crate::ui::LaunchOptions;
use crate::core::url_cleaner::clean_url;
use crate::ipc::{
    DrawerKind, HudCounters, JsEvent, NavSection, RustCommand, SyncUserEntry, UiAction,
    UnfollowSpeedProfile, UnfollowTarget, ViewOnceResolvedItem, copy_text_to_clipboard,
    open_external_url,
};
use crate::mods::themes;
use crate::ui::accounts_drawer::AccountsDrawer;
use crate::ui::block_checker::{
    AuthProfileProbe, PublicProfilePreview, PublicProfileProbe, check_public_instagram_profile,
    evaluate_block_verdict, fetch_public_profile_preview,
};
use crate::ui::command_palette::CommandPalette;
use crate::ui::downloads_drawer::DownloadsDrawer;
use crate::ui::followers_drawer::{FollowersDrawer, UnfollowProgressDetail};
use crate::ui::icons::{IconName, make_icon_image, update_icon_image};
use crate::ui::lock_screen::{ChatUnlockModal, LockScreen};
use crate::ui::rail::NavRail;
use crate::ui::settings_drawer::SettingsDrawer;
use crate::ui::tray::{TrayController, TrayState, TrayWindowEvent};
use crate::ui::vault_drawer::VaultDrawer;
use crate::ui::view_once_viewer::{MobileFallbackContext, ViewOnceDisplayItem, ViewOnceViewer};
use crate::ui::webview::WebViewHost;
use crate::vault::{
    ArchiveViewOnceInput, DownloadMediaType, DownloadRequest, DownloadStatus,
    InstagramSessionCookies, MobileFetchError, MobileFetchReport, MobileFetchRequest,
    NotificationKind, RecordDeletedMessageInput, RecordViewOnceInput, TranslationContext,
    TranslationRequest, VaultService, ViewOnceCapture, ViewOnceMobileClient,
};
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CenterBox, CssProvider,
    EventControllerKey, Image, Label, Orientation, Overlay, Stack,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SHELL_BASE_CSS: &str = r#"
.if-rail-brand-btn {
    min-width: 48px;
    min-height: 44px;
    border-radius: 12px;
    padding: 0;
    background: transparent;
    border: none;
    box-shadow: none;
}
.if-rail-btn {
    min-width: 48px;
    min-height: 44px;
    border-radius: 12px;
    padding: 0;
    background: transparent;
    border: none;
    box-shadow: none;
}
.if-rail-btn.active-accent {
    background-color: rgba(0, 149, 246, 0.16);
}
.if-rail-badge {
    font-size: 10px;
    font-weight: 700;
    min-width: 16px;
    min-height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background-color: #FF3040;
    color: #ffffff;
}
.if-rail-counter {
    font-size: 10px;
    opacity: 0.72;
}
.if-topbar {
    min-height: 52px;
    padding: 0 18px;
}
.if-topbar.compact {
    min-height: 44px;
    padding: 0 14px;
}
.if-top-nav-btn {
    min-width: 34px;
    min-height: 34px;
    padding: 4px;
    border-radius: 10px;
    background: transparent;
    border: none;
    box-shadow: none;
}
.if-search-pill {
    min-width: 280px;
    min-height: 36px;
    padding: 0 14px;
    border-radius: 10px;
    border: none;
    box-shadow: none;
}
.if-search-placeholder {
    font-size: 13px;
    opacity: 0.65;
}
.if-kbd-hint {
    font-size: 10px;
    font-weight: 600;
    padding: 2px 6px;
    border-radius: 6px;
    opacity: 0.72;
}
.if-top-pill {
    min-height: 34px;
    padding: 0 14px;
    border-radius: 8px;
    border: 1px solid transparent;
    box-shadow: none;
    font-size: 12px;
    font-weight: 600;
}
.if-top-pill.ghost-on {
    border-color: rgba(0, 149, 246, 0.45);
    background-color: rgba(0, 149, 246, 0.14);
}
.if-ghost-dot {
    min-width: 6px;
    min-height: 6px;
    border-radius: 999px;
    background-color: #0095F6;
}
.if-demo-pill {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.05em;
    padding: 3px 8px;
    border-radius: 999px;
    opacity: 0.8;
}
.if-error-label {
    font-size: 12px;
    color: #ED4956;
    font-weight: 600;
}
.if-modal-backdrop {
    background-color: rgba(0, 0, 0, 0.65);
}
.if-vo-backdrop {
    background-color: rgba(0, 0, 0, 0.85);
}
.if-vo-card {
    padding: 18px 20px;
}
.if-vo-stage {
    background-color: #000000;
    border-radius: 12px;
    border: 1px solid #262626;
    padding: 6px;
}
.if-lock-backdrop {
    background-color: rgba(0, 0, 0, 0.92);
}
.if-lock-card, .if-palette-card {
    padding: 24px;
}
.if-lock-icon {
    font-size: 36px;
}
.if-uf-progress text {
    font-size: 11px;
    font-weight: 600;
    margin-bottom: 3px;
}
.if-uf-log-entry {
    font-size: 11px;
}
.if-uf-log-entry.is-error {
    color: #ED4956;
    font-weight: 600;
}
.if-uf-log-entry.is-warn {
    color: #FCAF45;
    font-weight: 600;
}
.if-uf-load-more {
    font-weight: 600;
}
"#;

#[derive(Debug, Default)]
struct UnfollowRunState {
    next_run_seq: u64,
    active_run_id: Option<String>,
    active_account_id: Option<String>,
    active_profile: Option<UnfollowSpeedProfile>,
    is_single_user: bool,
    is_active: bool,
    last_persisted_cooldown_until: Option<i64>,
    last_persisted_cooldown_error: Option<String>,
}

impl UnfollowRunState {
    fn begin_run(
        &mut self,
        account_id: String,
        profile: UnfollowSpeedProfile,
        is_single_user: bool,
    ) -> String {
        self.next_run_seq = self.next_run_seq.wrapping_add(1).max(1);
        let prefix = if is_single_user {
            "uf_single"
        } else {
            "uf_batch"
        };
        let run_id = format!("{prefix}_{}", self.next_run_seq);
        self.active_run_id = Some(run_id.clone());
        self.active_account_id = Some(account_id);
        self.active_profile = Some(profile);
        self.is_single_user = is_single_user;
        self.is_active = true;
        self.last_persisted_cooldown_until = None;
        self.last_persisted_cooldown_error = None;
        run_id
    }

    fn clear_active(&mut self) {
        self.active_run_id = None;
        self.active_account_id = None;
        self.active_profile = None;
        self.is_single_user = false;
        self.is_active = false;
        self.last_persisted_cooldown_until = None;
        self.last_persisted_cooldown_error = None;
    }

    /// Returns `true` only when entering cooldown, when `error` changes, or when `until` shifts
    /// by more than 5 seconds, avoiding synchronous SQLCipher writes on every 1s countdown tick.
    fn should_persist_cooldown(&mut self, until: i64, error: Option<&str>) -> bool {
        let norm_err = error
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let shifted = self
            .last_persisted_cooldown_until
            .is_none_or(|prev| (until - prev).abs() > 5);
        let err_changed = self.last_persisted_cooldown_error != norm_err;
        if shifted || err_changed {
            self.last_persisted_cooldown_until = Some(until);
            self.last_persisted_cooldown_error = norm_err;
            true
        } else {
            false
        }
    }

    /// Resets the cached cooldown state and returns `true` if a cooldown had been persisted.
    fn clear_persisted_cooldown_cache(&mut self) -> bool {
        let had_until = self.last_persisted_cooldown_until.take().is_some();
        let had_err = self.last_persisted_cooldown_error.take().is_some();
        had_until || had_err
    }
}

/// Relaunches the app after the current process exits so the new interface
/// language (written to the config file) is applied to every GTK widget.
fn spawn_relaunch(language: crate::core::config::Language) -> bool {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            log::warn!("could not resolve current executable for language restart: {err}");
            return false;
        }
    };
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let script = "parent=$1; shift; while kill -0 \"$parent\" 2>/dev/null; do sleep 0.2; done; exec \"$@\"";
    let mut command = std::process::Command::new("sh");
    command
        .arg("-c")
        .arg(script)
        .arg("instafast-relaunch")
        .arg(std::process::id().to_string())
        .arg(&exe)
        .args(&args)
        .env("INSTAFAST_LANGUAGE", language.code())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    match command.spawn() {
        Ok(_) => true,
        Err(err) => {
            log::warn!("could not spawn language restart helper: {err}");
            false
        }
    }
}

pub fn build_window(app: &Application, opts: LaunchOptions) -> ApplicationWindow {
    let LaunchOptions {
        paths,
        config: initial_config,
        vault,
        tokio_rt,
        instance_guard,
        download_progress_rx,
        initial_url,
        is_demo,
        safe_mode,
    } = opts;

    let window = ApplicationWindow::builder()
        .application(app)
        .title(if is_demo {
            "InstaFast Plus (Demo)"
        } else {
            "InstaFast Plus"
        })
        .default_width(initial_config.window_width.max(900))
        .default_height(initial_config.window_height.max(600))
        .build();

    if initial_config.window_maximized {
        window.maximize();
    }

    // Apply GTK4 CSS provider (Instagram theme + shell styles) and application icon
    let css_provider = CssProvider::new();
    apply_gtk_css(&css_provider, &initial_config);
    if let Some(display) = gdk4::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let icon_theme = gtk4::IconTheme::for_display(&display);
        if let Some(icons_dir) = crate::ui::tray::ensure_desktop_icon_and_entry(is_demo) {
            icon_theme.add_search_path(&icons_dir);
        }
    }
    gtk4::Window::set_default_icon_name(crate::ui::tray::APP_ICON_ID);
    window.set_icon_name(Some(crate::ui::tray::APP_ICON_ID));

    let config = Rc::new(RefCell::new(initial_config.clone()));
    let config_store = Rc::new(ConfigStore::from_paths(&paths));
    let counters = Rc::new(RefCell::new(HudCounters::default()));
    let lock_state = Rc::new(RefCell::new(AppLockState::from_config(&initial_config)));
    let unfollow_run = Rc::new(RefCell::new(UnfollowRunState::default()));

    let (action_tx, action_rx) = async_channel::unbounded::<UiAction>();
    let (js_tx, js_rx) = async_channel::unbounded::<JsEvent>();
    let (tray_win_tx, tray_win_rx) = async_channel::unbounded::<TrayWindowEvent>();

    // Build flat, Instagram-native top bar (sits above the right column only)
    let initial_palette = themes::resolve_palette(&initial_config);
    let topbar = CenterBox::new();
    topbar.add_css_class("if-topbar");
    topbar.set_hexpand(true);
    if initial_config.customize_top_bar {
        topbar.add_css_class("compact");
    }

    // Left: compact borderless navigation icons (Back, Forward, Reload)
    let nav_group = GtkBox::new(Orientation::Horizontal, 6);
    nav_group.set_valign(Align::Center);
    nav_group.set_margin_end(14);

    let back_img = make_icon_image(IconName::ArrowBack, 18, &initial_palette.text);
    let back_btn = Button::new();
    back_btn.set_child(Some(&back_img));
    back_btn.add_css_class("if-top-nav-btn");
    back_btn.set_tooltip_text(Some(
        i18n::tr(initial_config.language, "Voltar", "Back")
    ));
    {
        let tx = action_tx.clone();
        back_btn.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::GoBack);
        });
    }

    let fwd_img = make_icon_image(IconName::ArrowForward, 18, &initial_palette.text);
    let fwd_btn = Button::new();
    fwd_btn.set_child(Some(&fwd_img));
    fwd_btn.add_css_class("if-top-nav-btn");
    fwd_btn.set_tooltip_text(Some(
        i18n::tr(initial_config.language, "Avançar", "Forward")
    ));
    {
        let tx = action_tx.clone();
        fwd_btn.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::GoForward);
        });
    }

    let reload_img = make_icon_image(IconName::Reload, 18, &initial_palette.text);
    let reload_btn = Button::new();
    reload_btn.set_child(Some(&reload_img));
    reload_btn.add_css_class("if-top-nav-btn");
    reload_btn.set_tooltip_text(Some(
        i18n::tr(initial_config.language, "Recarregar", "Reload")
    ));
    {
        let tx = action_tx.clone();
        reload_btn.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::ReloadWebView);
        });
    }

    nav_group.append(&back_btn);
    nav_group.append(&fwd_btn);
    nav_group.append(&reload_btn);
    topbar.set_start_widget(Some(&nav_group));

    // Center: sleek Instagram-style search pill opening the Command Palette
    let search_pill = Button::new();
    search_pill.add_css_class("if-search-pill");
    search_pill.set_valign(Align::Center);
    search_pill.set_margin_start(22);
    search_pill.set_margin_end(22);
    search_pill.set_tooltip_text(Some(
        i18n::tr(
            initial_config.language,
            "Abrir busca e comandos rápidos (Ctrl+K)",
            "Open search & quick commands (Ctrl+K)"
        )
    ));

    let search_inner = GtkBox::new(Orientation::Horizontal, 10);
    search_inner.set_valign(Align::Center);
    let search_img = make_icon_image(IconName::Search, 16, &initial_palette.text_secondary);
    let search_lbl = Label::new(Some(
        i18n::tr(
            initial_config.language,
            "Buscar perfis ou comandos...",
            "Search profiles or commands...",
        )
    ));
    search_lbl.add_css_class("if-search-placeholder");
    search_lbl.set_hexpand(true);
    search_lbl.set_halign(Align::Start);
    let kbd_hint = Label::new(Some("Ctrl+K"));
    kbd_hint.add_css_class("if-kbd-hint");
    search_inner.append(&search_img);
    search_inner.append(&search_lbl);
    search_inner.append(&kbd_hint);
    search_pill.set_child(Some(&search_inner));
    {
        let tx = action_tx.clone();
        search_pill.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::OpenCommandPalette);
        });
    }
    topbar.set_center_widget(Some(&search_pill));

    // Right: optional DEMO micro-pill + Ghost status pill + Account pill
    let right_group = GtkBox::new(Orientation::Horizontal, 14);
    right_group.set_valign(Align::Center);
    right_group.set_margin_start(14);

    if is_demo {
        let demo_pill = Label::new(Some("DEMO"));
        demo_pill.add_css_class("if-demo-pill");
        demo_pill.set_valign(Align::Center);
        right_group.append(&demo_pill);
    }

    let ghost_pill_btn = Button::new();
    ghost_pill_btn.add_css_class("if-top-pill");
    ghost_pill_btn.set_valign(Align::Center);
    ghost_pill_btn.set_tooltip_text(Some(
        i18n::tr(
            initial_config.language,
            "Alternar Modo Fantasma (Stories/Direct/Live)",
            "Toggle Ghost Mode (Stories/Direct/Live)",
        )
    ));
    let ghost_inner = GtkBox::new(Orientation::Horizontal, 8);
    ghost_inner.set_valign(Align::Center);
    let ghost_dot = GtkBox::new(Orientation::Horizontal, 0);
    ghost_dot.add_css_class("if-ghost-dot");
    ghost_dot.set_valign(Align::Center);
    let ghost_top_img = make_icon_image(IconName::Ghost, 15, &initial_palette.text);
    let ghost_top_lbl = Label::new(Some(
        i18n::tr(initial_config.language, "Normal", "Normal")
    ));
    ghost_inner.append(&ghost_dot);
    ghost_inner.append(&ghost_top_img);
    ghost_inner.append(&ghost_top_lbl);
    ghost_pill_btn.set_child(Some(&ghost_inner));
    {
        let tx = action_tx.clone();
        ghost_pill_btn.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::ToggleGhostAll);
        });
    }
    right_group.append(&ghost_pill_btn);

    let account_btn = Button::new();
    account_btn.add_css_class("if-top-pill");
    account_btn.set_valign(Align::Center);
    account_btn.set_tooltip_text(Some(
        i18n::tr(
            initial_config.language,
            "Gerenciar contas isoladas",
            "Manage isolated accounts",
        )
    ));
    let account_inner = GtkBox::new(Orientation::Horizontal, 8);
    account_inner.set_valign(Align::Center);
    let account_top_img = make_icon_image(IconName::ProfileOutline, 16, &initial_palette.text);
    let account_pill = Label::new(Some(&active_account_label(&initial_config)));
    account_inner.append(&account_top_img);
    account_inner.append(&account_pill);
    account_btn.set_child(Some(&account_inner));
    {
        let tx = action_tx.clone();
        account_btn.connect_clicked(move |_| {
            let _ = tx.try_send(UiAction::OpenDrawer(DrawerKind::Accounts));
        });
    }
    right_group.append(&account_btn);

    topbar.set_end_widget(Some(&right_group));

    sync_topbar_visuals(
        &initial_config,
        &back_img,
        &fwd_img,
        &reload_img,
        &search_img,
        &ghost_pill_btn,
        &ghost_dot,
        &ghost_top_img,
        &ghost_top_lbl,
        &account_top_img,
    );

    // Core UI components
    let rail = NavRail::build(&initial_config, action_tx.clone());
    let webview = WebViewHost::build(&paths, &initial_config, is_demo, safe_mode, js_tx.clone());

    let settings_drawer = SettingsDrawer::build(&window, config.clone(), action_tx.clone());
    let downloads_drawer =
        DownloadsDrawer::build(&window, config.clone(), vault.clone(), action_tx.clone());
    let vault_drawer = VaultDrawer::build(config.clone(), vault.clone(), action_tx.clone());
    let followers_drawer = FollowersDrawer::build(config.clone(), vault.clone(), action_tx.clone());
    let accounts_drawer = AccountsDrawer::build(config.clone(), action_tx.clone());

    let drawer_stack = Stack::new();
    drawer_stack.add_named(&settings_drawer.widget(), Some("settings"));
    drawer_stack.add_named(&downloads_drawer.widget(), Some("downloads"));
    drawer_stack.add_named(&vault_drawer.widget(), Some("vault"));
    drawer_stack.add_named(&followers_drawer.widget(), Some("followers"));
    drawer_stack.add_named(&accounts_drawer.widget(), Some("accounts"));
    drawer_stack.set_visible(false);

    // Full-height left rail + right column [ topbar | (webview + drawer_stack) ]
    let content_box = GtkBox::new(Orientation::Horizontal, 0);
    content_box.set_hexpand(true);
    content_box.set_vexpand(true);
    content_box.append(&webview.widget());
    content_box.append(&drawer_stack);

    let right_col = GtkBox::new(Orientation::Vertical, 0);
    right_col.set_hexpand(true);
    right_col.set_vexpand(true);
    right_col.append(&topbar);
    right_col.append(&content_box);

    let rail_spacer = GtkBox::new(Orientation::Vertical, 0);
    rail_spacer.set_width_request(69);
    rail_spacer.set_vexpand(true);

    let shell = GtkBox::new(Orientation::Horizontal, 0);
    shell.set_hexpand(true);
    shell.set_vexpand(true);
    shell.append(&rail_spacer);
    shell.append(&right_col);

    // Overlays: Floating hover-expanding Rail, Toast, Command Palette, View Once, Chat Unlock, App Lock
    let overlay = Overlay::new();
    overlay.set_child(Some(&shell));
    overlay.add_overlay(&rail.widget());

    let viewer_username: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let viewer_avatar_url: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let toast_label = Label::new(None);
    toast_label.add_css_class("if-toast");
    toast_label.set_halign(Align::Center);
    toast_label.set_valign(Align::End);
    toast_label.set_margin_bottom(22);
    toast_label.set_visible(false);
    overlay.add_overlay(&toast_label);

    let dl_toast_box = GtkBox::new(Orientation::Horizontal, 8);
    dl_toast_box.add_css_class("if-download-toast");
    dl_toast_box.set_halign(Align::Center);
    dl_toast_box.set_valign(Align::End);
    dl_toast_box.set_margin_bottom(22);
    dl_toast_box.set_visible(false);

    let dl_toast_label = Label::new(None);
    dl_toast_label.add_css_class("if-download-toast-label");
    dl_toast_label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    dl_toast_label.set_max_width_chars(38);
    dl_toast_box.append(&dl_toast_label);

    let dl_open_file_btn = Button::with_label(
        i18n::tr(initial_config.language, "Abrir conteúdo", "Open file")
    );
    dl_open_file_btn.add_css_class("if-toast-action-btn");
    dl_open_file_btn.add_css_class("if-toast-action-primary");
    dl_toast_box.append(&dl_open_file_btn);

    let dl_open_folder_btn = Button::with_label(
        i18n::tr(initial_config.language, "Abrir local", "Open folder")
    );
    dl_open_folder_btn.add_css_class("if-toast-action-btn");
    dl_toast_box.append(&dl_open_folder_btn);

    overlay.add_overlay(&dl_toast_box);

    let command_palette = CommandPalette::build(action_tx.clone(), initial_config.language);
    overlay.add_overlay(&command_palette.widget());

    let mobile_client = ViewOnceMobileClient::new();
    let view_once_viewer = ViewOnceViewer::build(action_tx.clone(), initial_config.language);
    overlay.add_overlay(&view_once_viewer.widget());

    let chat_unlock_modal =
        ChatUnlockModal::build(config.clone(), lock_state.clone(), action_tx.clone());
    overlay.add_overlay(&chat_unlock_modal.widget());

    let lock_screen = LockScreen::build(
        config.clone(),
        lock_state.clone(),
        tokio_rt.clone(),
        action_tx.clone(),
    );
    overlay.add_overlay(&lock_screen.widget());

    if lock_state.borrow().is_locked() {
        lock_screen.show();
    }

    if !is_demo {
        setup_gtk_update_modal(
            app,
            &overlay,
            config.clone(),
            tokio_rt.clone(),
        );
    }

    window.set_child(Some(&overlay));

    // Global keyboard shortcuts (Ctrl+K = Command Palette, F12 = DevTools, Esc = Close Viewer/Drawer)
    let key_ctrl = EventControllerKey::new();
    {
        let tx = action_tx.clone();
        let ls = lock_state.clone();
        let vo_viewer = view_once_viewer.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            ls.borrow_mut().note_activity();
            if mods.contains(gdk4::ModifierType::CONTROL_MASK)
                && matches!(key, gdk4::Key::k | gdk4::Key::K)
            {
                let _ = tx.try_send(UiAction::OpenCommandPalette);
                return glib::Propagation::Stop;
            }
            if key == gdk4::Key::F12 {
                let _ = tx.try_send(UiAction::OpenDevTools);
                return glib::Propagation::Stop;
            }
            if key == gdk4::Key::Escape {
                if vo_viewer.is_visible() {
                    vo_viewer.hide();
                    return glib::Propagation::Stop;
                }
                let _ = tx.try_send(UiAction::CloseDrawer);
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    // System Tray (`ksni`)
    let tray = TrayController::spawn(
        tokio_rt.clone(),
        tray_state_from(&initial_config, true, 0),
        action_tx.clone(),
        tray_win_tx,
    );

    // Close-to-tray + window size persistence
    {
        let cfg = config.clone();
        let store = config_store.clone();
        let tray_c = tray.clone();
        let counters_c = counters.clone();
        let vo_viewer = view_once_viewer.clone();
        window.connect_close_request(move |win| {
            vo_viewer.hide();
            let (w, h) = (win.width(), win.height());
            let max = win.is_maximized();
            {
                let mut c = cfg.borrow_mut();
                if w >= 600 && h >= 400 {
                    c.window_width = w;
                    c.window_height = h;
                }
                c.window_maximized = max;
                let _ = store.save(&c);
                if c.close_to_tray {
                    win.set_visible(false);
                    tray_c.update(tray_state_from(
                        &c,
                        false,
                        counters_c.borrow().active_downloads,
                    ));
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
    }

    // Load initial URL if passed via CLI (non-demo)
    if !is_demo
        && let Some(ref url) = initial_url
        && !url.trim().is_empty()
    {
        webview.load_uri(url);
    }

    // Helper to display transient toast
    let toast_gen = Rc::new(RefCell::new(0u64));
    let dl_toast_gen = Rc::new(RefCell::new(0u64));
    let dl_toast_target: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));

    {
        let target_rc = dl_toast_target.clone();
        let tx = action_tx.clone();
        let box_c = dl_toast_box.clone();
        dl_open_file_btn.connect_clicked(move |_| {
            if let Some(path) = target_rc.borrow().clone() {
                let _ = tx.try_send(UiAction::OpenFile(path));
            }
            box_c.set_visible(false);
        });
    }
    {
        let target_rc = dl_toast_target.clone();
        let tx = action_tx.clone();
        let box_c = dl_toast_box.clone();
        dl_open_folder_btn.connect_clicked(move |_| {
            if let Some(path) = target_rc.borrow().clone() {
                let folder = path.parent().map(PathBuf::from).unwrap_or(path);
                let _ = tx.try_send(UiAction::OpenFolder(folder));
            }
            box_c.set_visible(false);
        });
    }

    let show_toast = {
        let lbl = toast_label.clone();
        let gen_rc = toast_gen.clone();
        let dl_box = dl_toast_box.clone();
        move |msg: String| {
            let next = {
                let mut g = gen_rc.borrow_mut();
                *g = g.wrapping_add(1);
                *g
            };
            dl_box.set_visible(false);
            lbl.set_text(&msg);
            lbl.set_visible(true);
            let lbl_c = lbl.clone();
            let gen_c = gen_rc.clone();
            glib::timeout_add_local_once(Duration::from_secs(3), move || {
                if *gen_c.borrow() == next {
                    lbl_c.set_visible(false);
                }
            });
        }
    };

    let show_download_toast = {
        let dl_box = dl_toast_box.clone();
        let dl_lbl = dl_toast_label.clone();
        let dl_gen_rc = dl_toast_gen.clone();
        let target_rc = dl_toast_target.clone();
        let plain_lbl = toast_label.clone();
        move |local_path: &str| {
            let path = PathBuf::from(local_path);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(local_path);
            *target_rc.borrow_mut() = Some(path.clone());
            let next = {
                let mut g = dl_gen_rc.borrow_mut();
                *g = g.wrapping_add(1);
                *g
            };
            plain_lbl.set_visible(false);
            dl_lbl.set_text(&format!("Baixado: {name}"));
            dl_box.set_tooltip_text(Some(local_path));
            dl_box.set_visible(true);
            let box_c = dl_box.clone();
            let gen_c = dl_gen_rc.clone();
            glib::timeout_add_local_once(Duration::from_secs(3), move || {
                if *gen_c.borrow() == next {
                    box_c.set_visible(false);
                }
            });
        }
    };

    // Shared View-Once orchestration context (Vault archival + optional on-demand mobile API + native viewer)
    let vo_ctx = ViewOnceCtx {
        config: config.clone(),
        config_store: config_store.clone(),
        vault: vault.clone(),
        webview: webview.clone(),
        mobile_client: mobile_client.clone(),
        viewer: view_once_viewer.clone(),
        counters: counters.clone(),
        rail: rail.clone(),
        dl_drawer: downloads_drawer.clone(),
        v_drawer: vault_drawer.clone(),
        action_tx: action_tx.clone(),
        tokio_rt: tokio_rt.clone(),
        is_demo,
    };
    {
        let ctx = vo_ctx.clone();
        view_once_viewer.set_on_mobile_fallback(move |fb_ctx| {
            ctx.trigger_mobile_fetch_for_viewer(fb_ctx);
        });
    }

    // 1) Auto-lock inactivity check every 30s
    {
        let ls = lock_state.clone();
        let lock_ui = lock_screen.clone();
        let vo_viewer = view_once_viewer.clone();
        glib::timeout_add_local(Duration::from_secs(30), move || {
            if ls.borrow_mut().check_inactivity() && !lock_ui.is_visible() {
                vo_viewer.hide();
                lock_ui.show();
            }
            glib::ControlFlow::Continue
        });
    }

    // 2) Tray window visibility events
    {
        let win = window.clone();
        let cfg = config.clone();
        let tray_c = tray.clone();
        let counters_c = counters.clone();
        let vo_viewer = view_once_viewer.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Ok(ev) = tray_win_rx.recv().await {
                match ev {
                    TrayWindowEvent::ToggleVisible { .. } => {
                        if win.is_visible() {
                            vo_viewer.hide();
                            win.set_visible(false);
                        } else {
                            win.set_visible(true);
                            win.present();
                        }
                    }
                    TrayWindowEvent::Show { .. } => {
                        win.set_visible(true);
                        win.present();
                    }
                    TrayWindowEvent::Hide => {
                        vo_viewer.hide();
                        win.set_visible(false);
                    }
                }
                tray_c.update(tray_state_from(
                    &cfg.borrow(),
                    win.is_visible(),
                    counters_c.borrow().active_downloads,
                ));
            }
        });
    }

    // 3) Single-instance Unix socket commands
    if let Some(guard) = instance_guard {
        let win = window.clone();
        let wv = webview.clone();
        let tx = action_tx.clone();
        let vo_viewer = view_once_viewer.clone();
        let inst_rx = guard.receiver().clone();
        glib::MainContext::default().spawn_local(async move {
            let _keep_guard = guard;
            while let Ok(cmd) = inst_rx.recv().await {
                match cmd {
                    InstanceCommand::Show => {
                        win.set_visible(true);
                        win.present();
                    }
                    InstanceCommand::Open(url) => {
                        win.set_visible(true);
                        win.present();
                        wv.load_uri(&url);
                    }
                    InstanceCommand::Quit => {
                        let _ = tx.try_send(UiAction::Quit);
                    }
                    InstanceCommand::Panic => {
                        vo_viewer.hide();
                        win.set_visible(false);
                        let _ = tx.try_send(UiAction::LockApp);
                    }
                }
            }
        });
    }

    // 4) Download progress channel -> update DownloadsDrawer, Rail, WebView, Tray
    {
        let dl_drawer = downloads_drawer.clone();
        let wv = webview.clone();
        let counters_c = counters.clone();
        let rail_c = rail.clone();
        let vault_c = vault.clone();
        let cfg_c = config.clone();
        let toast_fn = show_toast.clone();
        let dl_toast_fn = show_download_toast.clone();
        glib::MainContext::default().spawn_local(async move {
            // Rebuilding the downloads drawer is expensive (SQL query + full widget
            // rebuild); during active downloads progress ticks arrive many times per
            // second, so coalesce InProgress refreshes and always refresh on terminal
            // status changes. Keeps the GTK main loop responsive (WebKit's IPC
            // watchdog aborts the web process when the UI thread stalls >10s).
            let mut last_refresh = Instant::now().checked_sub(Duration::from_secs(10))
                .unwrap_or_else(Instant::now);
            while let Ok(prog) = download_progress_rx.recv().await {
                let is_terminal = !matches!(prog.status, DownloadStatus::InProgress);
                if is_terminal || last_refresh.elapsed() >= Duration::from_millis(500) {
                    last_refresh = Instant::now();
                    dl_drawer.refresh();
                }
                // ViewOnce archival owns its own toasts, notifications, and counters in ViewOnceCtx.
                if prog.media_type == DownloadMediaType::ViewOnce {
                    continue;
                }
                match prog.status {
                    DownloadStatus::Completed => {
                        {
                            let mut cnt = counters_c.borrow_mut();
                            cnt.active_downloads = cnt.active_downloads.saturating_sub(1);
                            rail_c.sync_counters(&cnt);
                        }
                        dl_toast_fn(&prog.local_path);
                        if cfg_c.borrow().notifications_enabled {
                            let lang = cfg_c.borrow().language;
                            let _ = vault_c.notify(
                                NotificationKind::DownloadComplete,
                                i18n::tr(lang, "Download concluído", "Download completed"),
                                &prog.local_path,
                            );
                        }
                        wv.dispatch(&RustCommand::DownloadStatus {
                            url: String::new(),
                            status: "completed".to_owned(),
                            path: Some(prog.local_path),
                            error: None,
                        });
                    }
                    DownloadStatus::Failed => {
                        {
                            let mut cnt = counters_c.borrow_mut();
                            cnt.active_downloads = cnt.active_downloads.saturating_sub(1);
                            rail_c.sync_counters(&cnt);
                        }
                        if let Some(err) = prog.error.clone() {
                            let lang = cfg_c.borrow().language;
                            toast_fn(format!(
                                "{}: {err}",
                                i18n::tr(lang, "Falha no download", "Download failed")
                            ));
                        }
                        wv.dispatch(&RustCommand::DownloadStatus {
                            url: String::new(),
                            status: "failed".to_owned(),
                            path: None,
                            error: prog.error,
                        });
                    }
                    _ => {}
                }
            }
        });
    }

    // 5) JS -> Rust IPC event loop
    {
        let cfg = config.clone();
        let vault_c = vault.clone();
        let wv = webview.clone();
        let counters_c = counters.clone();
        let rail_c = rail.clone();
        let dl_drawer = downloads_drawer.clone();
        let v_drawer = vault_drawer.clone();
        let f_drawer = followers_drawer.clone();
        let uf_run = unfollow_run.clone();
        let vo_c = vo_ctx.clone();
        let palette_c = command_palette.clone();
        let viewer_user_c = viewer_username.clone();
        let viewer_avatar_c = viewer_avatar_url.clone();
        let tx = action_tx.clone();
        let rt = tokio_rt.clone();
        let toast_fn = show_toast.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Ok(event) = js_rx.recv().await {
                let c = cfg.borrow().clone();
                let account_id = c.active_account_id.clone();
                match event {
                    JsEvent::DownloadMedia {
                        url,
                        media_type,
                        filename_hint,
                        audio_url,
                        username,
                        max_resolution,
                    } => {
                        let req = DownloadRequest {
                            account_id,
                            media_type: DownloadMediaType::from_str_lossy(&media_type),
                            source_url: url.clone(),
                            audio_url,
                            username,
                            filename_hint,
                            max_resolution: max_resolution || c.download_max_resolution,
                            custom_dir: Some(c.download_dir.clone()),
                            proxy: active_account_proxy(&c),
                            ..Default::default()
                        };
                        match vault_c.enqueue_download(req) {
                            Ok(_id) => {
                                {
                                    let mut cnt = counters_c.borrow_mut();
                                    cnt.active_downloads = cnt.active_downloads.saturating_add(1);
                                    rail_c.sync_counters(&cnt);
                                }
                                dl_drawer.refresh();
                                toast_fn(
                                    i18n::tr(c.language, "Download iniciado...", "Download started...")
                                        .to_owned(),
                                );
                                wv.dispatch(&RustCommand::DownloadStatus {
                                    url,
                                    status: "queued".to_owned(),
                                    path: None,
                                    error: None,
                                });
                            }
                            Err(err) => {
                                toast_fn(format!(
                                    "{}: {err}",
                                    i18n::tr(
                                        c.language,
                                        "Erro ao baixar mídia",
                                        "Error downloading media"
                                    )
                                ));
                            }
                        }
                    }
                    JsEvent::AntiDeleteCapture {
                        thread_id,
                        message_id,
                        sender,
                        text,
                        media_url,
                        media_type,
                        deleted_at,
                    } => {
                        let stored_media_url = media_url.map(|u| {
                            let is_vid = media_type
                                .as_deref()
                                .is_some_and(|t| t.eq_ignore_ascii_case("video"));
                            if is_vid && !u.contains("#if-video") {
                                format!("{u}#if-video")
                            } else {
                                u
                            }
                        });
                        let input = RecordDeletedMessageInput {
                            account_id,
                            message_id,
                            thread_id,
                            sender: sender.clone(),
                            content: text,
                            media_url: stored_media_url,
                            deleted_at,
                        };
                        if vault_c.record_deleted_message(&input).is_ok() {
                            {
                                let mut cnt = counters_c.borrow_mut();
                                cnt.vault_items = cnt.vault_items.saturating_add(1);
                                rail_c.sync_counters(&cnt);
                            }
                            v_drawer.refresh();
                            toast_fn(format!(
                                "{} {sender} {}",
                                i18n::tr(
                                    c.language,
                                    "Anti-Delete: mensagem de",
                                    "Anti-Delete: message from"
                                ),
                                i18n::tr(c.language, "preservada.", "preserved.")
                            ));
                            if c.notifications_enabled {
                                let _ = vault_c.notify(
                                    NotificationKind::AntiDelete,
                                    i18n::tr(
                                        c.language,
                                        "Mensagem apagada preservada",
                                        "Deleted message preserved",
                                    ),
                                    &format!(
                                        "{} {sender}",
                                        i18n::tr(c.language, "De", "From")
                                    ),
                                );
                            }
                        }
                    }
                    JsEvent::AntiViewOnceCapture {
                        thread_id,
                        message_id,
                        sender,
                        media_url,
                        media_type,
                        thread_aliases,
                        fallback_url,
                        dash_manifest,
                        view_mode,
                        timestamp_ms,
                    } => {
                        vo_c.handle_passive_capture(
                            thread_id,
                            message_id,
                            sender,
                            media_url,
                            media_type,
                            thread_aliases,
                            fallback_url,
                            dash_manifest,
                            view_mode,
                            timestamp_ms,
                        );
                    }
                    JsEvent::ViewOnceOpenRequest {
                        thread_id,
                        thread_aliases,
                        message_id,
                        media_url,
                        fallback_url,
                        dash_manifest,
                        media_type,
                        sender,
                        view_mode,
                        peer_hints,
                        allow_mobile_fallback,
                        download_only,
                    } => {
                        vo_c.handle_open_request(
                            thread_id,
                            thread_aliases,
                            message_id,
                            media_url,
                            fallback_url,
                            dash_manifest,
                            media_type,
                            sender,
                            view_mode,
                            peer_hints,
                            allow_mobile_fallback,
                            download_only,
                        );
                    }
                    JsEvent::ViewOnceResolveRequest {
                        request_id,
                        thread_id,
                        thread_aliases,
                        peer_hints,
                        allow_mobile_fallback,
                    } => {
                        vo_c.handle_resolve_request(
                            request_id,
                            thread_id,
                            thread_aliases,
                            peer_hints,
                            allow_mobile_fallback,
                        );
                    }
                    JsEvent::ManualMarkRead { .. } => {
                        // Already executed in JS (`markThreadRead`); do not bounce TriggerMarkRead back.
                    }
                    JsEvent::TranslateRequest {
                        request_id,
                        context,
                        text,
                        target_lang,
                    } => {
                        let req = TranslationRequest {
                            request_id: request_id.clone(),
                            text,
                            source_lang: None,
                            target_lang: if target_lang.trim().is_empty() {
                                c.translate_target_lang.clone()
                            } else {
                                target_lang
                            },
                            context: TranslationContext::from_str_lossy(&context),
                        };
                        let v = vault_c.clone();
                        let wv_c = wv.clone();
                        let (res_tx, res_rx) = async_channel::bounded(1);
                        rt.spawn(async move {
                            let res = v.translate(&req).await;
                            let _ = res_tx.send(res).await;
                        });
                        glib::MainContext::default().spawn_local(async move {
                            if let Ok(tr) = res_rx.recv().await {
                                wv_c.dispatch(&RustCommand::TranslationResult {
                                    request_id: tr.request_id,
                                    translated_text: tr.translated_text,
                                    detected_lang: None,
                                    error: tr.error,
                                });
                            }
                        });
                    }
                    JsEvent::OpenExternalUrl { url } => {
                        let _ = tx.try_send(UiAction::OpenExternalUrl(url));
                    }
                    JsEvent::CopyText { kind, text } => {
                        let _ = tx.try_send(UiAction::CopyToClipboard { kind, text });
                    }
                    JsEvent::RequestChatUnlock {
                        thread_id,
                        thread_name,
                    } => {
                        let _ = tx.try_send(UiAction::RequestChatUnlock {
                            thread_id,
                            thread_name,
                        });
                    }
                    JsEvent::FollowersSync {
                        followers,
                        following,
                        reported_followers,
                        reported_following,
                        follower_entries,
                        following_entries,
                        complete,
                    } => {
                        f_drawer.set_syncing(false);
                        if !complete {
                            let warn = i18n::t(c.language, "uf.sync_incomplete_warn");
                            f_drawer.set_sync_status(warn);
                            f_drawer.append_error_log("warn", warn);
                            toast_fn(warn.to_owned());
                            continue;
                        }
                        f_drawer.set_reported_counts(reported_followers, reported_following);

                        let resolved_followers: Vec<SyncUserEntry> = if !follower_entries.is_empty()
                        {
                            follower_entries
                        } else {
                            followers
                                .iter()
                                .map(|u| SyncUserEntry {
                                    username: u.clone(),
                                    user_id: None,
                                })
                                .collect()
                        };
                        let resolved_following: Vec<SyncUserEntry> = if !following_entries.is_empty()
                        {
                            following_entries
                        } else {
                            following
                                .iter()
                                .map(|u| SyncUserEntry {
                                    username: u.clone(),
                                    user_id: None,
                                })
                                .collect()
                        };
                        let f_len = resolved_followers.len();
                        let g_len = resolved_following.len();

                        if let Ok(sync) = vault_c.record_snapshot_with_ids(
                            &account_id,
                            &resolved_followers,
                            &resolved_following,
                        ) {
                            let new_unfollows = sync.unfollowed_me.len();
                            if let Ok(ov) = vault_c.followers_overview(&account_id) {
                                let mut cnt = counters_c.borrow_mut();
                                cnt.unfollowers_count = ov.unfollow_events_count as u64;
                                rail_c.sync_counters(&cnt);
                            }
                            f_drawer.refresh();
                            f_drawer.set_sync_status(&format!(
                                "{}: {f_len} {} · {g_len} {} · {new_unfollows} {}",
                                i18n::tr(c.language, "Sincronizado", "Synced"),
                                i18n::tr(c.language, "seguidores", "followers"),
                                i18n::tr(c.language, "seguindo", "following"),
                                i18n::tr(c.language, "novos unfollows", "new unfollows")
                            ));
                            if new_unfollows > 0 {
                                toast_fn(format!(
                                    "Unfollow Tracker: {new_unfollows} {}",
                                    i18n::tr(
                                        c.language,
                                        "conta(s) deixaram de seguir você.",
                                        "account(s) unfollowed you."
                                    )
                                ));
                                if c.notifications_enabled {
                                    let _ = vault_c.notify(
                                        NotificationKind::UnfollowDetected,
                                        i18n::tr(
                                            c.language,
                                            "Unfollow detectado",
                                            "Unfollow detected",
                                        ),
                                        &format!(
                                            "{new_unfollows} {}",
                                            i18n::tr(
                                                c.language,
                                                "conta(s) deixaram de seguir.",
                                                "account(s) unfollowed."
                                            )
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    JsEvent::FollowersSyncProgress {
                        message,
                        finished,
                        error,
                    } => {
                        f_drawer.set_sync_status(&message);
                        if error && !message.trim().is_empty() {
                            f_drawer.append_error_log("error", &message);
                        }
                        let lower = message.to_ascii_lowercase();
                        if finished
                            || error
                            || lower.contains("cancel")
                            || lower.contains("faça login")
                        {
                            f_drawer.set_syncing(false);
                        }
                    }
                    JsEvent::TargetFollowersSync {
                        target_username,
                        target_user_id,
                        followers,
                        following,
                    } => {
                        f_drawer.set_target_syncing(false);
                        let f_len = followers.len();
                        let g_len = following.len();
                        match vault_c.record_target_snapshot(
                            &account_id,
                            &target_username,
                            target_user_id.as_deref(),
                            &followers,
                            &following,
                        ) {
                            Ok(diff) => {
                                f_drawer.select_target(Some(target_username.clone()));
                                f_drawer.refresh_targets();
                                let status = if diff.is_baseline {
                                    format!(
                                        "@{} — {}: {f_len} {} · {g_len} {}",
                                        target_username,
                                        i18n::tr(c.language, "Baseline salva", "Baseline saved"),
                                        i18n::tr(c.language, "seguidores", "followers"),
                                        i18n::tr(c.language, "seguindo", "following")
                                    )
                                } else {
                                    format!(
                                        "@{} — {f_len} {} · {g_len} {} · -{} {} · +{} {} · -{} {}",
                                        target_username,
                                        i18n::tr(c.language, "seg.", "followers"),
                                        i18n::tr(c.language, "seguindo", "following"),
                                        diff.unfollowed_target.len(),
                                        i18n::tr(c.language, "deixaram", "unfollowed"),
                                        diff.new_followers.len(),
                                        i18n::tr(c.language, "novos", "new"),
                                        diff.target_unfollowed.len(),
                                        i18n::tr(c.language, "deixou de seguir", "they unfollowed")
                                    )
                                };
                                f_drawer.set_target_sync_status(&status);
                                toast_fn(status);
                            }
                            Err(err) => {
                                let msg = format!("@{target_username}: {err}");
                                f_drawer.set_target_sync_status(&msg);
                                f_drawer.append_error_log("error", &msg);
                            }
                        }
                    }
                    JsEvent::TargetFollowersSyncProgress {
                        target_username,
                        message,
                        finished,
                        error,
                    } => {
                        let status = if target_username.is_empty() {
                            message.clone()
                        } else {
                            format!("@{target_username}: {message}")
                        };
                        f_drawer.set_target_sync_status(&status);
                        if error && !message.trim().is_empty() {
                            f_drawer.append_error_log("error", &status);
                        }
                        let lower = message.to_ascii_lowercase();
                        if finished
                            || error
                            || lower.contains("cancel")
                            || lower.contains("faça login")
                        {
                            f_drawer.set_target_syncing(false);
                        }
                    }
                    JsEvent::UnfollowResult {
                        username,
                        success,
                        remaining: _,
                        error,
                        rate_limited,
                        user_id,
                        outcome,
                        retry_after_secs,
                        endpoint_used,
                        run_id,
                    } => {
                        let (matches_run, target_account, is_single_user) = {
                            let st = uf_run.borrow();
                            let acc_ok = st
                                .active_account_id
                                .as_deref()
                                .is_some_and(|a| a == account_id);
                            let rid_ok = match run_id
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                Some(ev_rid) => st.active_run_id.as_deref() == Some(ev_rid),
                                None => st.is_active || st.active_run_id.is_some(),
                            };
                            (acc_ok && rid_ok, st.active_account_id.clone(), st.is_single_user)
                        };
                        if !matches_run {
                            continue;
                        }
                        let target_acc = target_account.unwrap_or_else(|| account_id.clone());

                        let eff_outcome = if !outcome.trim().is_empty() {
                            outcome.trim().to_ascii_lowercase()
                        } else if success {
                            "unfollowed".to_owned()
                        } else if rate_limited {
                            "soft_rate_limit".to_owned()
                        } else {
                            "error".to_owned()
                        };

                        let _ = vault_c.record_unfollow_outcome(
                            &target_acc,
                            &username,
                            user_id.as_deref(),
                            &eff_outcome,
                            error.as_deref(),
                        );

                        match eff_outcome.as_str() {
                            "unfollowed" => {
                                f_drawer.remove_non_reciprocal_user(&username, true);
                            }
                            "already_unfollowed" | "not_found" => {
                                f_drawer.remove_non_reciprocal_user(&username, true);
                                let reason = if eff_outcome == "not_found" {
                                    i18n::tr(
                                        c.language,
                                        "conta inexistente/desativada (pulada)",
                                        "non-existent/deactivated account (skipped)",
                                    )
                                } else {
                                    i18n::tr(
                                        c.language,
                                        "já não seguida (pulada)",
                                        "already not followed (skipped)",
                                    )
                                };
                                f_drawer.append_error_log("info", &format!("@{username}: {reason}"));
                            }
                            "mutual" => {
                                f_drawer.remove_non_reciprocal_user(&username, false);
                                f_drawer.append_error_log(
                                    "info",
                                    &format!(
                                        "@{username}: {}",
                                        i18n::tr(
                                            c.language,
                                            "segue você de volta (pulada)",
                                            "follows you back (skipped)"
                                        )
                                    ),
                                );
                            }
                            "soft_rate_limit" => {
                                let detail = error
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(i18n::tr(
                                        c.language,
                                        "HTTP 429 / limite temporário",
                                        "HTTP 429 / temporary rate limit",
                                    ));
                                let suffix = retry_after_secs
                                    .filter(|&s| s > 0)
                                    .map(|s| {
                                        format!(
                                            " ({} {s}s)",
                                            i18n::tr(c.language, "aguardando", "waiting")
                                        )
                                    })
                                    .unwrap_or_default();
                                f_drawer.append_error_log(
                                    "warn",
                                    &format!("@{username}: {detail}{suffix}"),
                                );
                                f_drawer.update_counts_only();
                            }
                            "hard_block" => {
                                let raw = error
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("feedback_required / action block");
                                f_drawer.append_error_log(
                                    "error",
                                    &format!("@{username}: {raw}"),
                                );
                                f_drawer.update_counts_only();
                                toast_fn(i18n::t(c.language, "uf.halt_hard_block").to_owned());
                            }
                            "checkpoint" => {
                                let raw = error
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("checkpoint_required");
                                f_drawer.append_error_log(
                                    "error",
                                    &format!("@{username}: {raw}"),
                                );
                                f_drawer.update_counts_only();
                                toast_fn(i18n::t(c.language, "uf.halt_checkpoint").to_owned());
                            }
                            "auth_required" => {
                                let raw = error
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("login_required / HTTP 401/403");
                                f_drawer.append_error_log(
                                    "error",
                                    &format!("@{username}: {raw}"),
                                );
                                f_drawer.update_counts_only();
                                toast_fn(i18n::t(c.language, "uf.halt_auth").to_owned());
                            }
                            _ => {
                                let raw = error
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(i18n::tr(
                                        c.language,
                                        "falha ao deixar de seguir",
                                        "failed to unfollow",
                                    ));
                                let ep = endpoint_used
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| format!(" [{s}]"))
                                    .unwrap_or_default();
                                let line = format!("@{username}: {raw}{ep}");
                                f_drawer.append_error_log("error", &line);
                                f_drawer.update_counts_only();
                                if is_single_user {
                                    toast_fn(format!(
                                        "{} @{username}: {raw}",
                                        i18n::tr(
                                            c.language,
                                            "Erro ao deixar de seguir",
                                            "Error unfollowing"
                                        )
                                    ));
                                }
                            }
                        }
                    }
                    JsEvent::UnfollowProgress {
                        message,
                        done,
                        total,
                        running,
                        state,
                        succeeded,
                        skipped,
                        failed,
                        cooldown_secs_remaining,
                        rate_per_min,
                        eta_secs,
                        error_detail,
                        run_id,
                    } => {
                        let (matches_run, target_account, active_profile) = {
                            let st = uf_run.borrow();
                            let acc_ok = st
                                .active_account_id
                                .as_deref()
                                .is_some_and(|a| a == account_id);
                            let rid_ok = match run_id
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            {
                                Some(ev_rid) => st.active_run_id.as_deref() == Some(ev_rid),
                                None => st.is_active || st.active_run_id.is_some(),
                            };
                            (acc_ok && rid_ok, st.active_account_id.clone(), st.active_profile)
                        };
                        if !matches_run {
                            continue;
                        }
                        let target_acc = target_account.unwrap_or_else(|| account_id.clone());

                        let eff_state = if !state.trim().is_empty() {
                            state.trim().to_ascii_lowercase()
                        } else if running {
                            "running".to_owned()
                        } else {
                            "completed".to_owned()
                        };

                        let is_terminal = matches!(
                            eff_state.as_str(),
                            "stopped"
                                | "completed"
                                | "halted_limit"
                                | "halted_auth"
                                | "halted_error"
                        ) || (!running
                            && !matches!(eff_state.as_str(), "paused" | "cooldown"));

                        let profile_str = active_profile.map(UnfollowSpeedProfile::as_str);
                        if eff_state == "cooldown" && cooldown_secs_remaining > 0 {
                            let until = chrono::Utc::now().timestamp()
                                + i64::from(cooldown_secs_remaining);
                            let norm_err = error_detail
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty());
                            if uf_run
                                .borrow_mut()
                                .should_persist_cooldown(until, norm_err)
                            {
                                let _ = vault_c.set_unfollow_cooldown(
                                    &target_acc,
                                    Some(until),
                                    profile_str,
                                    norm_err,
                                );
                            }
                        } else if matches!(
                            eff_state.as_str(),
                            "running" | "completed" | "stopped"
                        ) {
                            let had_cached =
                                uf_run.borrow_mut().clear_persisted_cooldown_cache();
                            if had_cached
                                || matches!(eff_state.as_str(), "completed" | "stopped")
                            {
                                let _ = vault_c.set_unfollow_cooldown(
                                    &target_acc,
                                    None,
                                    profile_str,
                                    None,
                                );
                            }
                        } else if matches!(
                            eff_state.as_str(),
                            "halted_limit" | "halted_auth" | "halted_error"
                        ) {
                            uf_run.borrow_mut().clear_persisted_cooldown_cache();
                            let err_msg = error_detail
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .or_else(|| (!message.trim().is_empty()).then_some(message.as_str()));
                            let _ = vault_c.set_unfollow_cooldown(
                                &target_acc,
                                None,
                                profile_str,
                                err_msg,
                            );
                            if let Some(detail_txt) = err_msg {
                                f_drawer.append_error_log("error", detail_txt);
                            }
                        }

                        if is_terminal {
                            uf_run.borrow_mut().is_active = false;
                        }

                        f_drawer.set_unfollow_progress_detail(&UnfollowProgressDetail {
                            message,
                            done,
                            total,
                            running: !is_terminal && running,
                            state: eff_state,
                            succeeded,
                            skipped,
                            failed,
                            cooldown_secs_remaining,
                            rate_per_min,
                            eta_secs,
                            error_detail,
                        });

                        if is_terminal {
                            f_drawer.update_counts_only();
                        }
                    }
                    JsEvent::ForwardMessage {
                        source_thread_id,
                        message_id,
                        text,
                        media_url,
                    } => {
                        let _ = tx.try_send(UiAction::ForwardMessage {
                            source_thread_id,
                            message_id,
                            text,
                            media_url,
                        });
                    }
                    JsEvent::StatsIncrement {
                        ads_blocked,
                        trackers_blocked,
                        ghost_blocks,
                    } => {
                        let mut cnt = counters_c.borrow_mut();
                        cnt.ads_blocked += ads_blocked as u64;
                        cnt.trackers_blocked += trackers_blocked as u64;
                        cnt.ghost_blocks += ghost_blocks as u64;
                        rail_c.sync_counters(&cnt);
                    }
                    JsEvent::Toast { message, .. } => {
                        toast_fn(message);
                    }
                    JsEvent::ViewerProfileUpdate {
                        username,
                        avatar_url,
                    } => {
                        let clean_user = username.trim().trim_start_matches('@').to_owned();
                        if clean_user.is_empty() {
                            continue;
                        }
                        let first_viewer_seen = viewer_user_c.borrow().is_none();
                        let viewer_changed = viewer_user_c.borrow().as_deref() != Some(&clean_user);
                        *viewer_user_c.borrow_mut() = Some(clean_user.clone());
                        if first_viewer_seen {
                            hydrate_anti_delete_into_webview(&vault_c, &wv, &account_id);
                        }
                        let url = avatar_url
                            .as_deref()
                            .map(str::trim)
                            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                            .map(str::to_owned);
                        let avatar_changed = *viewer_avatar_c.borrow() != url;
                        if viewer_changed || avatar_changed {
                            *viewer_avatar_c.borrow_mut() = url.clone();
                            rail_c.set_profile_avatar(None);
                            if let Some(url) = url {
                                let proxy = active_account_proxy(&c);
                                let (av_tx, av_rx) = async_channel::bounded::<Vec<u8>>(1);
                                let requested_url = url.clone();
                                rt.spawn(async move {
                                    if let Ok(bytes) = fetch_avatar_bytes(&requested_url, proxy.as_ref()).await {
                                        let _ = av_tx.send(bytes).await;
                                    }
                                });
                                let rail_av = rail_c.clone();
                                let current_user = viewer_user_c.clone();
                                let current_avatar = viewer_avatar_c.clone();
                                glib::MainContext::default().spawn_local(async move {
                                    if let Ok(bytes) = av_rx.recv().await
                                        && current_user.borrow().as_deref() == Some(clean_user.as_str())
                                        && current_avatar.borrow().as_deref() == Some(url.as_str())
                                        && let Some(tex) = build_circular_avatar_texture(&bytes, 52)
                                    {
                                        rail_av.set_profile_avatar(Some(&tex));
                                    }
                                });
                            }
                        }
                    }
                    JsEvent::NavBadgesUpdate {
                        direct_unread,
                        notifications_unread,
                        notifications_dot,
                    } => {
                        rail_c.set_direct_unread(direct_unread);
                        rail_c.set_notifications_badge(notifications_unread, notifications_dot);
                    }
                    JsEvent::IgProfileSearchResult {
                        request_id,
                        query,
                        profiles,
                        error,
                    } => {
                        palette_c.set_profile_results(
                            &request_id,
                            &query,
                            &profiles,
                            error.as_deref(),
                        );
                    }
                    JsEvent::BlockStatusCheckResult {
                        request_id: _,
                        username,
                        auth_found,
                        auth_status,
                        has_blocked_viewer,
                        blocked_by_viewer,
                        is_private,
                        full_name,
                        followers_count,
                        posts_count,
                        auth_error,
                    } => {
                        let auth_probe = AuthProfileProbe {
                            username: username.clone(),
                            found: auth_found,
                            status: auth_status,
                            has_blocked_viewer,
                            blocked_by_viewer,
                            is_private,
                            full_name,
                            followers_count,
                            posts_count,
                            error: auth_error,
                        };
                        if is_demo {
                            let lower = username.to_ascii_lowercase();
                            let pub_probe = if lower.contains("bloq") || lower.contains("block") {
                                PublicProfileProbe::Exists {
                                    og_title: format!("Demo (@{username})"),
                                    og_description: Some(
                                        i18n::tr(
                                            c.language,
                                            "1,2K seguidores · 42 publicações",
                                            "1.2K followers · 42 posts",
                                        )
                                        .to_owned(),
                                    ),
                                }
                            } else if lower.contains("apag") || lower.contains("delet") {
                                PublicProfileProbe::NotFound
                            } else {
                                PublicProfileProbe::Exists {
                                    og_title: format!("Demo (@{username})"),
                                    og_description: None,
                                }
                            };
                            let (title, detail, is_alert) =
                                evaluate_block_verdict(&auth_probe, &pub_probe, c.language);
                            f_drawer.set_block_check_result(&title, &detail, is_alert);
                        } else if auth_probe.found {
                            // Authenticated check already gave a definitive answer
                            let (title, detail, is_alert) = evaluate_block_verdict(
                                &auth_probe,
                                &PublicProfileProbe::Skipped,
                                c.language,
                            );
                            f_drawer.set_block_check_result(&title, &detail, is_alert);
                        } else {
                            // Profile was not found / 404 in authenticated session: run anonymous public check
                            // (zero cookies) to distinguish "Blocked you" vs "Deactivated / Deleted / Suspended".
                            let proxy = active_account_proxy(&c);
                            let lang = c.language;
                            let (probe_tx, probe_rx) = async_channel::bounded::<PublicProfileProbe>(1);
                            let uname = username.clone();
                            rt.spawn(async move {
                                let res =
                                    check_public_instagram_profile(&uname, proxy.as_ref(), lang)
                                        .await;
                                let _ = probe_tx.send(res).await;
                            });
                            let fd = f_drawer.clone();
                            glib::MainContext::default().spawn_local(async move {
                                let pub_probe = probe_rx.recv().await.unwrap_or_else(|e| {
                                    PublicProfileProbe::Inconclusive(e.to_string())
                                });
                                let (title, detail, is_alert) =
                                    evaluate_block_verdict(&auth_probe, &pub_probe, lang);
                                fd.set_block_check_result(&title, &detail, is_alert);
                            });
                        }
                    }
                }
            }
        });
    }

    // 6) Internal UI Action event loop
    {
        let app_c = app.clone();
        let win_c = window.clone();
        let paths_c = paths.clone();
        let cfg = config.clone();
        let store = config_store.clone();
        let vault_c = vault.clone();
        let wv = webview.clone();
        let rail_c = rail.clone();
        let topbar_c = topbar.clone();
        let account_pill_c = account_pill.clone();
        let d_stack = drawer_stack.clone();
        let s_drawer = settings_drawer.clone();
        let dl_drawer = downloads_drawer.clone();
        let v_drawer = vault_drawer.clone();
        let f_drawer = followers_drawer.clone();
        let uf_run = unfollow_run.clone();
        let a_drawer = accounts_drawer.clone();
        let palette_c = command_palette.clone();
        let viewer_user_c = viewer_username.clone();
        let viewer_avatar_c = viewer_avatar_url.clone();
        let vo_c = vo_ctx.clone();
        let vo_viewer = view_once_viewer.clone();
        let lock_ui = lock_screen.clone();
        let chat_modal = chat_unlock_modal.clone();
        let ls = lock_state.clone();
        let css_p = css_provider.clone();
        let tray_c = tray.clone();
        let counters_c = counters.clone();
        let toast_fn = show_toast.clone();
        let rt_act = tokio_rt.clone();

        glib::MainContext::default().spawn_local(async move {
            while let Ok(action) = action_rx.recv().await {
                match action {
                    UiAction::Navigate(section) => {
                        rail_c.set_active(section);
                        if let Some(drawer) = section.drawer() {
                            toggle_drawer(
                                &d_stack,
                                drawer,
                                &s_drawer,
                                &dl_drawer,
                                &v_drawer,
                                &f_drawer,
                                &a_drawer,
                            );
                        } else if section == NavSection::Profile {
                            d_stack.set_visible(false);
                            if is_demo {
                                wv.navigate_section(NavSection::Profile);
                            } else if let Some(uname) = viewer_user_c.borrow().clone() {
                                wv.load_uri(&format!("https://www.instagram.com/{uname}/"));
                            } else {
                                wv.dispatch(&RustCommand::OpenViewerProfile);
                            }
                        } else if section == NavSection::Stories {
                            d_stack.set_visible(false);
                            wv.dispatch(&RustCommand::OpenStories);
                        } else if section == NavSection::Notifications {
                            d_stack.set_visible(false);
                            wv.dispatch(&RustCommand::ToggleIgNotifications);
                        } else if section == NavSection::Search {
                            d_stack.set_visible(false);
                            wv.dispatch(&RustCommand::ToggleIgSearch);
                        } else {
                            d_stack.set_visible(false);
                            wv.navigate_section(section);
                            if section == NavSection::Direct {
                                let acc = cfg.borrow().active_account_id.clone();
                                hydrate_anti_delete_into_webview(&vault_c, &wv, &acc);
                            }
                        }
                    }
                    UiAction::OpenStories => {
                        d_stack.set_visible(false);
                        rail_c.set_active(NavSection::Stories);
                        wv.dispatch(&RustCommand::OpenStories);
                    }
                    UiAction::ToggleIgSearch => {
                        d_stack.set_visible(false);
                        wv.dispatch(&RustCommand::ToggleIgSearch);
                    }
                    UiAction::ToggleIgNotifications => {
                        d_stack.set_visible(false);
                        rail_c.set_active(NavSection::Notifications);
                        wv.dispatch(&RustCommand::ToggleIgNotifications);
                    }
                    UiAction::SearchIgProfiles { request_id, query } => {
                        wv.dispatch(&RustCommand::SearchIgProfiles { request_id, query });
                    }
                    UiAction::OpenBlockChecker => {
                        open_drawer(
                            &d_stack,
                            DrawerKind::Followers,
                            &s_drawer,
                            &dl_drawer,
                            &v_drawer,
                            &f_drawer,
                            &a_drawer,
                        );
                        f_drawer.focus_block_checker();
                    }
                    UiAction::CheckUserBlockStatus { username } => {
                        let clean = username.trim().trim_start_matches('@').to_owned();
                        if !clean.is_empty() {
                            f_drawer.set_block_check_loading(&clean);
                            let req_id = format!(
                                "blk-{}",
                                chrono::Utc::now().timestamp_millis()
                            );
                            wv.dispatch(&RustCommand::CheckUserBlockStatus {
                                request_id: req_id,
                                username: clean,
                            });
                        }
                    }
                    UiAction::NavigateUrl(url) => {
                        d_stack.set_visible(false);
                        wv.load_uri(&url);
                    }
                    UiAction::OpenDrawer(drawer) => {
                        open_drawer(
                            &d_stack,
                            drawer,
                            &s_drawer,
                            &dl_drawer,
                            &v_drawer,
                            &f_drawer,
                            &a_drawer,
                        );
                    }
                    UiAction::CloseDrawer => {
                        d_stack.set_visible(false);
                        palette_c.hide();
                    }
                    UiAction::ToggleTheme => {
                        let next = {
                            let mut c = cfg.borrow_mut();
                            c.theme_id = if c.theme_id == "instagram_light" {
                                "instagram_dark".to_owned()
                            } else {
                                "instagram_light".to_owned()
                            };
                            c.clone()
                        };
                        let _ = store.save(&next);
                        apply_gtk_css(&css_p, &next);
                        wv.apply_config(&next);
                        rail_c.sync_config(&next);
                        sync_topbar_visuals(
                            &next,
                            &back_img,
                            &fwd_img,
                            &reload_img,
                            &search_img,
                            &ghost_pill_btn,
                            &ghost_dot,
                            &ghost_top_img,
                            &ghost_top_lbl,
                            &account_top_img,
                        );
                        toast_fn(format!(
                            "{} {}",
                            i18n::tr(next.language, "Tema alterado para", "Theme changed to"),
                            next.theme_id
                        ));
                    }
                    UiAction::ApplyConfig(next) => {
                        let next = *next;
                        let language_changed = cfg.borrow().language != next.language;
                        *cfg.borrow_mut() = next.clone();
                        let _ = store.save(&next);
                        vault_c.update_download_dir(next.download_dir.clone());
                        apply_gtk_css(&css_p, &next);
                        wv.apply_config(&next);
                        rail_c.sync_config(&next);
                        sync_topbar_visuals(
                            &next,
                            &back_img,
                            &fwd_img,
                            &reload_img,
                            &search_img,
                            &ghost_pill_btn,
                            &ghost_dot,
                            &ghost_top_img,
                            &ghost_top_lbl,
                            &account_top_img,
                        );
                        if next.customize_top_bar {
                            topbar_c.add_css_class("compact");
                        } else {
                            topbar_c.remove_css_class("compact");
                        }
                        tray_c.update(tray_state_from(
                            &next,
                            win_c.is_visible(),
                            counters_c.borrow().active_downloads,
                        ));
                        if language_changed {
                            let language = next.language;
                            let app = app_c.clone();
                            let win = win_c.clone();
                            glib::timeout_add_local_once(
                                Duration::from_millis(250),
                                move || {
                                    if spawn_relaunch(language) {
                                        win.close();
                                        app.quit();
                                    }
                                },
                            );
                        }
                    }
                    UiAction::ToggleGhostAll => {
                        let next = {
                            let mut c = cfg.borrow_mut();
                            let enable = !(c.ghost_story || c.ghost_direct || c.ghost_live);
                            c.ghost_story = enable;
                            c.ghost_live = enable;
                            c.ghost_direct = enable;
                            c.anti_typing = enable;
                            c.hide_online_status = enable;
                            c.clone()
                        };
                        let _ = store.save(&next);
                        wv.apply_config(&next);
                        rail_c.sync_config(&next);
                        sync_topbar_visuals(
                            &next,
                            &back_img,
                            &fwd_img,
                            &reload_img,
                            &search_img,
                            &ghost_pill_btn,
                            &ghost_dot,
                            &ghost_top_img,
                            &ghost_top_lbl,
                            &account_top_img,
                        );
                        tray_c.update(tray_state_from(
                            &next,
                            win_c.is_visible(),
                            counters_c.borrow().active_downloads,
                        ));
                        toast_fn(if next.ghost_story {
                            i18n::tr(
                                next.language,
                                "Modo Fantasma ATIVADO.",
                                "Ghost Mode ENABLED.",
                            )
                            .to_owned()
                        } else {
                            i18n::tr(
                                next.language,
                                "Modo Fantasma DESATIVADO.",
                                "Ghost Mode DISABLED.",
                            )
                            .to_owned()
                        });
                    }
                    UiAction::ReloadWebView => {
                        uf_run.borrow_mut().clear_active();
                        f_drawer.reset_transient_state();
                        wv.reload();
                    }
                    UiAction::GoBack => wv.go_back(),
                    UiAction::GoForward => wv.go_forward(),
                    UiAction::OpenDevTools => wv.open_dev_tools(),
                    UiAction::OpenCommandPalette => palette_c.toggle(),
                    UiAction::LockApp => {
                        let c = cfg.borrow().clone();
                        if c.app_lock_verifier.is_some() {
                            vo_viewer.hide();
                            ls.borrow_mut().lock_now();
                            lock_ui.show();
                        } else {
                            toast_fn(
                                i18n::tr(
                                    c.language,
                                    "Configure um PIN em Configurações → Privacidade antes de bloquear.",
                                    "Set a PIN in Settings → Privacy before locking.",
                                )
                                .to_owned(),
                            );
                        }
                    }
                    UiAction::UnlockApp => {
                        lock_ui.hide();
                    }
                    UiAction::RequestChatUnlock {
                        thread_id,
                        thread_name,
                    } => {
                        chat_modal.show(thread_id, thread_name);
                    }
                    UiAction::ChatUnlocked { thread_id } => {
                        wv.dispatch(&RustCommand::ChatUnlocked { thread_id });
                        toast_fn(
                            i18n::tr(
                                cfg.borrow().language,
                                "Conversa desbloqueada.",
                                "Conversation unlocked.",
                            )
                            .to_owned(),
                        );
                    }
                    UiAction::SwitchAccount(account_id) => {
                        let switched = {
                            let mut c = cfg.borrow_mut();
                            switch_account(&mut c, &account_id).ok().map(|()| c.clone())
                        };
                        if let Some(next) = switched {
                            uf_run.borrow_mut().clear_active();
                            f_drawer.reset_transient_state();
                            vo_viewer.hide();
                            *viewer_user_c.borrow_mut() = None;
                            *viewer_avatar_c.borrow_mut() = None;
                            rail_c.set_profile_avatar(None);
                            rail_c.set_direct_unread(0);
                            rail_c.set_notifications_badge(0, false);
                            let _ = store.save(&next);
                            if let Some(acc) = next.active_account() {
                                wv.switch_account(acc, &next);
                                account_pill_c.set_text(&active_account_label(&next));
                                toast_fn(format!(
                                    "{}: {}",
                                    i18n::tr(next.language, "Conta ativa", "Active account"),
                                    acc.display_name
                                ));
                            }
                            a_drawer.refresh();
                            dl_drawer.refresh();
                            v_drawer.refresh();
                            f_drawer.refresh();
                        }
                    }
                    UiAction::AddAccount {
                        display_name,
                        username_hint,
                    } => {
                        let created = {
                            let mut c = cfg.borrow_mut();
                            add_account(&mut c, &display_name, ProxyConfig::default())
                                .ok()
                                .map(|mut acc| {
                                    if !username_hint.is_empty() {
                                        acc.username_hint = username_hint.clone();
                                        if let Some(slot) =
                                            c.accounts.iter_mut().find(|a| a.id == acc.id)
                                        {
                                            slot.username_hint = username_hint;
                                        }
                                    }
                                    (acc, c.clone())
                                })
                        };
                        if let Some((acc, next)) = created {
                            let _ = paths_c.ensure_account(&acc.id);
                            let _ = store.save(&next);
                            a_drawer.refresh();
                            toast_fn(format!(
                                "{} '{}' {}",
                                i18n::tr(next.language, "Perfil", "Profile"),
                                acc.display_name,
                                i18n::tr(next.language, "criado.", "created.")
                            ));
                        }
                    }
                    UiAction::RemoveAccount(account_id) => {
                        let removed = {
                            let mut c = cfg.borrow_mut();
                            remove_account(&mut c, &account_id).ok().map(|_| c.clone())
                        };
                        if let Some(next) = removed {
                            uf_run.borrow_mut().clear_active();
                            f_drawer.reset_transient_state();
                            vo_viewer.hide();
                            let _ = store.save(&next);
                            if let Some(acc) = next.active_account() {
                                wv.switch_account(acc, &next);
                                account_pill_c.set_text(&active_account_label(&next));
                            }
                            a_drawer.refresh();
                            dl_drawer.refresh();
                            v_drawer.refresh();
                            f_drawer.refresh();
                            toast_fn(
                                i18n::tr(next.language, "Perfil removido.", "Profile removed.")
                                    .to_owned(),
                            );
                        }
                    }
                    UiAction::LogoutActiveAccount => {
                        uf_run.borrow_mut().clear_active();
                        f_drawer.reset_transient_state();
                        vo_viewer.hide();
                        *viewer_user_c.borrow_mut() = None;
                        *viewer_avatar_c.borrow_mut() = None;
                        rail_c.set_profile_avatar(None);
                        rail_c.set_direct_unread(0);
                        rail_c.set_notifications_badge(0, false);
                        d_stack.set_visible(false);
                        palette_c.hide();
                        wv.logout_active_account();
                        toast_fn(
                            i18n::tr(
                                cfg.borrow().language,
                                "Sessão encerrada. Faça login novamente no Instagram.",
                                "Session ended. Log in to Instagram again.",
                            )
                            .to_owned(),
                        );
                    }
                    UiAction::TriggerDownload {
                        url,
                        media_type,
                        filename_hint,
                        audio_url,
                        username,
                        max_resolution,
                    } => {
                        let c = cfg.borrow().clone();
                        let req = DownloadRequest {
                            account_id: c.active_account_id.clone(),
                            media_type: DownloadMediaType::from_str_lossy(&media_type),
                            source_url: url,
                            audio_url,
                            username,
                            filename_hint,
                            max_resolution,
                            custom_dir: Some(c.download_dir.clone()),
                            proxy: active_account_proxy(&c),
                            ..Default::default()
                        };
                        if vault_c.enqueue_download(req).is_ok() {
                            dl_drawer.refresh();
                        }
                    }
                    UiAction::OpenFile(path) | UiAction::OpenFolder(path) => {
                        if let Err(err) = open::that(&path) {
                            toast_fn(format!(
                                "{} {}: {err}",
                                i18n::tr(
                                    cfg.borrow().language,
                                    "Não foi possível abrir",
                                    "Could not open"
                                ),
                                path.display()
                            ));
                        }
                    }
                    UiAction::RefreshDownloads => dl_drawer.refresh(),
                    UiAction::RefreshVault => v_drawer.refresh(),
                    UiAction::OpenViewOnceCapture { capture_id } => {
                        vo_c.handle_open_vault_capture(capture_id);
                    }
                    UiAction::RefreshFollowers => f_drawer.refresh(),
                    UiAction::TriggerFollowersSync => {
                        let lang = cfg.borrow().language;
                        let msg = i18n::t(lang, "uf.sync_in_progress");
                        f_drawer.set_syncing(true);
                        f_drawer.set_sync_status(msg);
                        toast_fn(msg.to_owned());
                        wv.dispatch(&RustCommand::SyncFollowersNow);
                    }
                    UiAction::CancelFollowersSync => {
                        let lang = cfg.borrow().language;
                        f_drawer.set_syncing(false);
                        f_drawer.set_sync_status(i18n::t(lang, "uf.sync_cancelled"));
                        wv.dispatch(&RustCommand::CancelFollowersSync);
                    }
                    UiAction::TriggerTargetFollowersSync { target_username } => {
                        let clean = target_username.trim().trim_start_matches('@').to_ascii_lowercase();
                        if !clean.is_empty() {
                            let lang = cfg.borrow().language;
                            let msg = format!(
                                "@{clean}: {}",
                                i18n::tr(lang, "sincronizando...", "syncing...")
                            );
                            f_drawer.select_target(Some(clean.clone()));
                            f_drawer.set_target_syncing(true);
                            f_drawer.set_target_sync_status(&msg);
                            toast_fn(msg);
                            wv.dispatch(&RustCommand::SyncTargetFollowers {
                                target_username: clean,
                            });
                        }
                    }
                    UiAction::CancelTargetFollowersSync => {
                        let lang = cfg.borrow().language;
                        f_drawer.set_target_syncing(false);
                        f_drawer.set_target_sync_status(i18n::t(lang, "uf.sync_cancelled"));
                        wv.dispatch(&RustCommand::CancelTargetFollowersSync);
                    }
                    UiAction::RemoveTrackedTarget { target_username } => {
                        let account_id = cfg.borrow().active_account_id.clone();
                        if let Err(err) = vault.remove_tracked_target(&account_id, &target_username) {
                            f_drawer.set_target_sync_status(&err.to_string());
                        } else {
                            f_drawer.refresh_targets();
                        }
                    }
                    UiAction::ViewProfileAnonymously { username } => {
                        let clean = username.trim().trim_start_matches('@').to_ascii_lowercase();
                        if !clean.is_empty() {
                            let c = cfg.borrow().clone();
                            let proxy = active_account_proxy(&c);
                            open_anonymous_profile_window(&clean, c.language, proxy, &rt_act);
                        }
                    }
                    UiAction::StartAutoUnfollow {
                        delay_min_secs,
                        delay_max_secs,
                        max_batch,
                        profile,
                        resume_existing,
                    } => {
                        let c = cfg.borrow().clone();
                        if uf_run.borrow().is_active || f_drawer.is_unfollow_active() {
                            toast_fn(i18n::t(c.language, "uf.batch_busy").to_owned());
                            continue;
                        }
                        let acc = c.active_account_id.clone();
                        let targets: Vec<UnfollowTarget> = if resume_existing {
                            let mut pending: Vec<UnfollowTarget> = vault_c
                                .list_pending_unfollow_targets(&acc, None)
                                .unwrap_or_default()
                                .into_iter()
                                .filter(|t| !c.is_unfollow_whitelisted(&t.username))
                                .collect();
                            if let Some(limit) = max_batch {
                                pending.truncate(limit);
                            }
                            if pending.is_empty() {
                                let mut fresh = vault_c
                                    .non_reciprocal_targets(&acc, &c.unfollow_whitelist)
                                    .unwrap_or_default();
                                if let Some(limit) = max_batch {
                                    fresh.truncate(limit);
                                }
                                // Always replace pending (purges stale whitelisted rows when fresh is empty)
                                let _ = vault_c.enqueue_unfollow_targets(&acc, &fresh, true);
                                fresh
                            } else {
                                pending
                            }
                        } else {
                            let mut fresh = vault_c
                                .non_reciprocal_targets(&acc, &c.unfollow_whitelist)
                                .unwrap_or_default();
                            if let Some(limit) = max_batch {
                                fresh.truncate(limit);
                            }
                            let _ = vault_c.enqueue_unfollow_targets(&acc, &fresh, true);
                            fresh
                        };

                        if targets.is_empty() {
                            toast_fn(i18n::t(c.language, "uf.no_eligible").to_owned());
                            f_drawer.update_counts_only();
                        } else {
                            let total = targets.len();
                            let usernames: Vec<String> =
                                targets.iter().map(|t| t.username.clone()).collect();
                            let (already_done_hour, already_done_day) =
                                vault_c.recent_unfollow_counts(&acc).unwrap_or((0, 0));
                            let (
                                delay_min_ms,
                                delay_max_ms,
                                burst_size,
                                burst_pause_min_secs,
                                burst_pause_max_secs,
                                hourly_cap,
                                daily_cap,
                            ) = profile.pacing_params();
                            let run_id =
                                uf_run.borrow_mut().begin_run(acc.clone(), profile, false);
                            let _ = vault_c.set_unfollow_cooldown(
                                &acc,
                                None,
                                Some(profile.as_str()),
                                None,
                            );
                            f_drawer.set_unfollow_progress_detail(&UnfollowProgressDetail {
                                message: format!(
                                    "{} ({}) {} {total} {}",
                                    i18n::tr(c.language, "Iniciando lote", "Starting batch"),
                                    profile.as_str(),
                                    i18n::tr(c.language, "para", "for"),
                                    i18n::tr(c.language, "conta(s)...", "account(s)...")
                                ),
                                done: 0,
                                total: total as u32,
                                running: true,
                                state: "running".to_owned(),
                                ..UnfollowProgressDetail::default()
                            });
                            wv.dispatch(&RustCommand::UnfollowUsers {
                                usernames,
                                delay_min_secs,
                                delay_max_secs,
                                targets,
                                delay_min_ms,
                                delay_max_ms,
                                burst_size,
                                burst_pause_min_secs,
                                burst_pause_max_secs,
                                profile: profile.as_str().to_owned(),
                                precheck_show_many: true,
                                hourly_cap,
                                daily_cap,
                                already_done_hour,
                                already_done_day,
                                run_id,
                            });
                        }
                    }
                    UiAction::PauseAutoUnfollow => {
                        if uf_run.borrow().is_active {
                            wv.dispatch(&RustCommand::PauseAutoUnfollow);
                        }
                    }
                    UiAction::ResumeAutoUnfollow => {
                        if uf_run.borrow().is_active {
                            wv.dispatch(&RustCommand::ResumeAutoUnfollow);
                        }
                    }
                    UiAction::StopAutoUnfollow => {
                        if uf_run.borrow().is_active || f_drawer.is_unfollow_active() {
                            f_drawer.mark_stopping();
                            wv.dispatch(&RustCommand::StopAutoUnfollow);
                        }
                    }
                    UiAction::ClearUnfollowQueue => {
                        let c = cfg.borrow().clone();
                        if uf_run.borrow().is_active || f_drawer.is_unfollow_active() {
                            toast_fn(i18n::t(c.language, "uf.batch_busy").to_owned());
                            continue;
                        }
                        let acc = c.active_account_id;
                        let _ = vault_c.clear_unfollow_queue(&acc);
                        let _ = vault_c.set_unfollow_cooldown(&acc, None, None, None);
                        f_drawer.update_counts_only();
                        toast_fn(i18n::t(c.language, "uf.queue_cleared").to_owned());
                    }
                    UiAction::RetryFailedUnfollows => {
                        let c = cfg.borrow().clone();
                        if uf_run.borrow().is_active || f_drawer.is_unfollow_active() {
                            toast_fn(i18n::t(c.language, "uf.batch_busy").to_owned());
                            continue;
                        }
                        let acc = c.active_account_id;
                        let retried = vault_c.retry_failed_unfollow_queue(&acc).unwrap_or(0);
                        f_drawer.update_counts_only();
                        if retried > 0 {
                            toast_fn(format!(
                                "{} ({retried})",
                                i18n::t(c.language, "uf.queue_retried")
                            ));
                        }
                    }
                    UiAction::UnfollowSingleUser(username) => {
                        let c = cfg.borrow().clone();
                        if uf_run.borrow().is_active || f_drawer.is_unfollow_active() {
                            toast_fn(i18n::t(c.language, "uf.batch_busy").to_owned());
                            continue;
                        }
                        let acc = c.active_account_id.clone();
                        let user_id = vault_c
                            .lookup_follower_user_id(&acc, &username)
                            .ok()
                            .flatten();
                        let (already_done_hour, already_done_day) =
                            vault_c.recent_unfollow_counts(&acc).unwrap_or((0, 0));
                        let run_id = uf_run.borrow_mut().begin_run(
                            acc,
                            UnfollowSpeedProfile::Balanced,
                            true,
                        );
                        f_drawer.set_unfollow_progress_detail(&UnfollowProgressDetail {
                            message: format!(
                                "{} @{username}...",
                                i18n::tr(c.language, "Deixando de seguir", "Unfollowing")
                            ),
                            done: 0,
                            total: 1,
                            running: true,
                            state: "running".to_owned(),
                            ..UnfollowProgressDetail::default()
                        });
                        wv.dispatch(&RustCommand::UnfollowUsers {
                            usernames: vec![username.clone()],
                            delay_min_secs: 0,
                            delay_max_secs: 0,
                            targets: vec![UnfollowTarget { username, user_id }],
                            delay_min_ms: 0,
                            delay_max_ms: 0,
                            burst_size: 1,
                            burst_pause_min_secs: 0,
                            burst_pause_max_secs: 0,
                            profile: UnfollowSpeedProfile::Balanced.as_str().to_owned(),
                            precheck_show_many: false,
                            hourly_cap: 0,
                            daily_cap: 0,
                            already_done_hour,
                            already_done_day,
                            run_id,
                        });
                    }
                    UiAction::ToggleUnfollowWhitelist(username) => {
                        let norm = username.trim().trim_start_matches('@').to_ascii_lowercase();
                        let protected = {
                            let mut c = cfg.borrow_mut();
                            if let Some(pos) =
                                c.unfollow_whitelist.iter().position(|u| u == &norm)
                            {
                                c.unfollow_whitelist.remove(pos);
                                false
                            } else {
                                c.unfollow_whitelist.push(norm.clone());
                                true
                            }
                        };
                        let _ = store.save(&cfg.borrow());
                        let lang = cfg.borrow().language;
                        f_drawer.refresh();
                        toast_fn(if protected {
                            format!(
                                "@{norm} {}",
                                i18n::tr(
                                    lang,
                                    "protegido contra Auto-Unfollow.",
                                    "protected from Auto-Unfollow."
                                )
                            )
                        } else {
                            format!(
                                "@{norm} {}",
                                i18n::tr(
                                    lang,
                                    "removido da lista de protegidos.",
                                    "removed from the protected list."
                                )
                            )
                        });
                    }
                    UiAction::SyncFollowersSnapshot {
                        followers,
                        following,
                    } => {
                        let acc = cfg.borrow().active_account_id.clone();
                        let _ = vault_c.sync_follower_usernames(&acc, &followers, &following);
                        f_drawer.refresh();
                    }
                    UiAction::ManualMarkRead { thread_id } => {
                        wv.dispatch(&RustCommand::TriggerMarkRead { thread_id });
                    }
                    UiAction::ForwardMessage {
                        text, media_url, ..
                    } => {
                        let payload = match (text, media_url) {
                            (Some(t), Some(u)) if !t.is_empty() => format!("{t}\n{u}"),
                            (Some(t), _) if !t.is_empty() => t,
                            (_, Some(u)) => u,
                            _ => String::new(),
                        };
                        if !payload.is_empty() {
                            let _ = copy_text_to_clipboard(&payload);
                        }
                        wv.navigate_section(NavSection::Direct);
                        toast_fn(
                            i18n::tr(
                                cfg.borrow().language,
                                "Mensagem copiada para encaminhar — selecione o destinatário no Direct.",
                                "Message copied for forwarding — select the recipient in Direct.",
                            )
                            .to_owned(),
                        );
                    }
                    UiAction::CopyToClipboard { kind, text } => {
                        match copy_text_to_clipboard(&text) {
                            Ok(()) => toast_fn(format!(
                                "{} ({kind}).",
                                i18n::tr(cfg.borrow().language, "Copiado", "Copied")
                            )),
                            Err(err) => toast_fn(format!(
                                "{}: {err}",
                                i18n::tr(cfg.borrow().language, "Erro ao copiar", "Copy error")
                            )),
                        }
                    }
                    UiAction::OpenExternalUrl(url) => {
                        let final_url = if cfg.borrow().clean_outbound_urls {
                            clean_url(&url)
                        } else {
                            url
                        };
                        if let Err(err) = open_external_url(&final_url) {
                            toast_fn(format!(
                                "{}: {err}",
                                i18n::tr(
                                    cfg.borrow().language,
                                    "Erro ao abrir link",
                                    "Error opening link"
                                )
                            ));
                        }
                    }
                    UiAction::ShowToast { message, .. } => toast_fn(message),
                    UiAction::ClearCache => {
                        wv.clear_active_cache();
                        toast_fn(
                            i18n::tr(
                                cfg.borrow().language,
                                "Cache do WebView limpo.",
                                "WebView cache cleared.",
                            )
                            .to_owned(),
                        );
                    }
                    UiAction::Quit => {
                        let _ = store.save(&cfg.borrow());
                        app_c.quit();
                    }
                }
            }
        });
    }

    if !initial_config.start_minimized_to_tray {
        window.present();
    }

    window
}

fn apply_gtk_css(provider: &CssProvider, config: &AppConfig) {
    let palette = themes::resolve_palette(config);
    let hover_bg = if palette.is_dark {
        "rgba(255, 255, 255, 0.08)"
    } else {
        "rgba(0, 0, 0, 0.06)"
    };
    let active_bg = if palette.is_dark {
        "rgba(255, 255, 255, 0.11)"
    } else {
        "rgba(0, 0, 0, 0.08)"
    };
    let pill_bg = if palette.is_dark { "#262626" } else { "#EFEFEF" };
    let pill_hover = if palette.is_dark { "#363636" } else { "#DBDBDB" };
    let kbd_bg = if palette.is_dark { "#363636" } else { "#DBDBDB" };

    let dynamic_css = format!(
        r#"
.if-rail {{
    background-color: {window};
    border-right: 1px solid {border};
}}
.if-rail-brand-btn:hover,
.if-rail-btn:hover,
.if-top-nav-btn:hover {{
    background-color: {hover_bg};
}}
.if-rail-btn.active {{
    background-color: {active_bg};
}}
.if-topbar {{
    background-color: {window};
    border-bottom: 1px solid {border};
    color: {text};
}}
.if-search-pill {{
    background-color: {pill_bg};
    color: {text};
}}
.if-search-pill:hover {{
    background-color: {pill_hover};
}}
.if-kbd-hint {{
    background-color: {kbd_bg};
    color: {text_sec};
}}
.if-top-pill {{
    background-color: {pill_bg};
    color: {text};
}}
.if-top-pill:hover {{
    background-color: {pill_hover};
}}
.if-demo-pill {{
    background-color: {pill_bg};
    color: {text_sec};
    border: 1px solid {border};
}}
"#,
        window = palette.window,
        border = palette.border,
        text = palette.text,
        text_sec = palette.text_secondary,
        hover_bg = hover_bg,
        active_bg = active_bg,
        pill_bg = pill_bg,
        pill_hover = pill_hover,
        kbd_bg = kbd_bg,
    );

    let combined = format!("{}\n{}\n{}", themes::gtk_css(config), SHELL_BASE_CSS, dynamic_css);
    provider.load_from_string(&combined);
}

#[allow(clippy::too_many_arguments)]
fn sync_topbar_visuals(
    config: &AppConfig,
    back_img: &Image,
    fwd_img: &Image,
    reload_img: &Image,
    search_img: &Image,
    ghost_pill_btn: &Button,
    ghost_dot: &GtkBox,
    ghost_top_img: &Image,
    ghost_top_lbl: &Label,
    account_top_img: &Image,
) {
    let p = themes::resolve_palette(config);
    update_icon_image(back_img, IconName::ArrowBack, 18, &p.text);
    update_icon_image(fwd_img, IconName::ArrowForward, 18, &p.text);
    update_icon_image(reload_img, IconName::Reload, 18, &p.text);
    update_icon_image(search_img, IconName::Search, 16, &p.text_secondary);
    update_icon_image(account_top_img, IconName::ProfileOutline, 16, &p.text);

    let any_ghost = config.ghost_story
        || config.ghost_live
        || config.ghost_direct
        || config.anti_typing
        || config.hide_online_status;
    if any_ghost {
        ghost_pill_btn.add_css_class("ghost-on");
        ghost_dot.set_visible(true);
        ghost_top_lbl.set_text(i18n::tr(config.language, "Fantasma", "Ghost"));
        update_icon_image(ghost_top_img, IconName::Ghost, 15, &p.accent);
    } else {
        ghost_pill_btn.remove_css_class("ghost-on");
        ghost_dot.set_visible(false);
        ghost_top_lbl.set_text(i18n::tr(config.language, "Normal", "Normal"));
        update_icon_image(ghost_top_img, IconName::Ghost, 15, &p.text_secondary);
    }
}

fn active_account_label(config: &AppConfig) -> String {
    let is_en = config.language == crate::core::config::Language::En;
    config
        .active_account()
        .map(|a| {
            if a.username_hint.trim().is_empty() {
                if is_en && a.display_name == "Principal" {
                    "Primary".to_owned()
                } else {
                    a.display_name.clone()
                }
            } else {
                format!("@{}", a.username_hint)
            }
        })
        .unwrap_or_else(|| {
            if is_en {
                "Primary".to_owned()
            } else {
                "Principal".to_owned()
            }
        })
}

fn tray_state_from(config: &AppConfig, visible: bool, active_downloads: u32) -> TrayState {
    TrayState {
        window_visible: visible,
        ghost_mode: config.ghost_story || config.ghost_direct || config.ghost_live,
        app_lock_enabled: config.app_lock_enabled,
        active_downloads,
        tooltip_detail: format!(
            "{}: {}",
            if config.language == crate::core::config::Language::En {
                "Account"
            } else {
                "Conta"
            },
            active_account_label(config)
        ),
        language: config.language,
    }
}

fn drawer_name(kind: DrawerKind) -> &'static str {
    match kind {
        DrawerKind::Settings => "settings",
        DrawerKind::Downloads => "downloads",
        DrawerKind::Vault => "vault",
        DrawerKind::Followers => "followers",
        DrawerKind::Accounts => "accounts",
    }
}

fn open_drawer(
    stack: &Stack,
    kind: DrawerKind,
    settings: &SettingsDrawer,
    downloads: &DownloadsDrawer,
    vault: &VaultDrawer,
    followers: &FollowersDrawer,
    accounts: &AccountsDrawer,
) {
    match kind {
        DrawerKind::Settings => settings.refresh(),
        DrawerKind::Downloads => downloads.refresh(),
        DrawerKind::Vault => vault.refresh(),
        DrawerKind::Followers => followers.refresh(),
        DrawerKind::Accounts => accounts.refresh(),
    }
    stack.set_visible_child_name(drawer_name(kind));
    stack.set_visible(true);
}

fn toggle_drawer(
    stack: &Stack,
    kind: DrawerKind,
    settings: &SettingsDrawer,
    downloads: &DownloadsDrawer,
    vault: &VaultDrawer,
    followers: &FollowersDrawer,
    accounts: &AccountsDrawer,
) {
    let target = drawer_name(kind);
    if stack.is_visible() && stack.visible_child_name().as_deref() == Some(target) {
        stack.set_visible(false);
    } else {
        open_drawer(stack, kind, settings, downloads, vault, followers, accounts);
    }
}

#[derive(Clone)]
struct ViewOnceCtx {
    config: Rc<RefCell<AppConfig>>,
    config_store: Rc<ConfigStore>,
    vault: VaultService,
    webview: WebViewHost,
    mobile_client: ViewOnceMobileClient,
    viewer: ViewOnceViewer,
    counters: Rc<RefCell<HudCounters>>,
    rail: NavRail,
    dl_drawer: DownloadsDrawer,
    v_drawer: VaultDrawer,
    action_tx: async_channel::Sender<UiAction>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
    is_demo: bool,
}

enum MobileArchiveOutcome {
    Archived(Vec<ViewOnceCapture>),
    Empty {
        report: MobileFetchReport,
    },
}

impl ViewOnceCtx {
    fn emit_toast(&self, message: impl Into<String>) {
        let _ = self.action_tx.try_send(UiAction::ShowToast {
            message: message.into(),
            level: "info".to_owned(),
        });
    }

    fn bump_vault_counter_and_refresh(&self) {
        {
            let mut cnt = self.counters.borrow_mut();
            cnt.vault_items = cnt.vault_items.saturating_add(1);
            self.rail.sync_counters(&cnt);
        }
        self.v_drawer.refresh();
        self.dl_drawer.refresh();
    }

    fn dispatch_thread_status(&self, account_id: &str, thread_id: &str, aliases: &[String]) {
        let all_ids = collect_thread_ids(thread_id, aliases);
        if all_ids.is_empty() {
            return;
        }
        let captures = self
            .vault
            .list_view_once_for_threads(account_id, &all_ids, 60)
            .unwrap_or_default();
        let latest_local_ready = captures.first().is_some_and(ViewOnceCapture::has_local_file);
        self.webview.dispatch(&RustCommand::ViewOnceStatus {
            thread_id: thread_id.to_owned(),
            thread_aliases: all_ids,
            count: captures.len(),
            latest_local_ready,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_passive_capture(
        &self,
        thread_id: String,
        message_id: String,
        sender: String,
        media_url: String,
        media_type: String,
        thread_aliases: Vec<String>,
        fallback_url: Option<String>,
        dash_manifest: Option<String>,
        view_mode: Option<String>,
        timestamp_ms: Option<i64>,
    ) {
        let has_url = !media_url.trim().is_empty()
            || dash_manifest
                .as_deref()
                .is_some_and(|m| !m.trim().is_empty());
        if !has_url {
            return;
        }

        let c = self.config.borrow().clone();
        let account_id = c.active_account_id.clone();
        let all_aliases = collect_thread_ids(&thread_id, &thread_aliases);
        let capture_id = if message_id.trim().is_empty() {
            format!("vo_{}", chrono::Utc::now().timestamp_millis())
        } else {
            message_id
        };

        let input = ArchiveViewOnceInput {
            account_id: account_id.clone(),
            capture_id: capture_id.clone(),
            thread_id: thread_id.clone(),
            thread_aliases: all_aliases.clone(),
            sender: sender.clone(),
            media_type: media_type.clone(),
            view_mode: view_mode.clone(),
            source_url: media_url.clone(),
            fallback_url,
            dash_manifest,
            caption: String::new(),
            custom_dir: Some(c.download_dir.clone()),
            proxy: active_account_proxy(&c),
        };

        let ctx = self.clone();
        let vault_bg = self.vault.clone();
        let (res_tx, res_rx) = async_channel::bounded(1);
        self.tokio_rt.spawn(async move {
            let res = vault_bg.archive_view_once(input).await;
            let _ = res_tx.send(res).await;
        });

        glib::MainContext::default().spawn_local(async move {
            match res_rx.recv().await {
                Ok(Ok(archived)) => {
                    if !archived.reused_existing {
                        ctx.bump_vault_counter_and_refresh();
                        if c.anti_view_once_download {
                            ctx.emit_toast(format!(
                                "{} {sender} {}",
                                i18n::tr(
                                    c.language,
                                    "Anti-View Once: mídia de",
                                    "Anti-View Once: media from"
                                ),
                                i18n::tr(
                                    c.language,
                                    "arquivada no Cofre.",
                                    "archived in the Vault."
                                )
                            ));
                            if c.notifications_enabled {
                                let _ = ctx.vault.notify(
                                    NotificationKind::ViewOnceCaptured,
                                    i18n::tr(
                                        c.language,
                                        "Mídia temporária salva",
                                        "Temporary media saved",
                                    ),
                                    &format!(
                                        "{} {sender}",
                                        i18n::tr(c.language, "De", "From")
                                    ),
                                );
                            }
                        }
                    } else {
                        ctx.v_drawer.refresh();
                    }
                    ctx.dispatch_thread_status(&account_id, &thread_id, &all_aliases);
                }
                Ok(Err(err)) => {
                    log::warn!("view-once passive archive failed: {err}");
                    let captured_at = timestamp_ms
                        .map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms })
                        .unwrap_or_else(|| chrono::Utc::now().timestamp());
                    let fallback_rec = RecordViewOnceInput {
                        account_id: account_id.clone(),
                        capture_id,
                        thread_id: thread_id.clone(),
                        sender,
                        media_type,
                        source_url: media_url,
                        local_path: String::new(),
                        caption: String::new(),
                        captured_at,
                    };
                    let _ = ctx.vault.record_view_once_capture_ext(
                        &fallback_rec,
                        view_mode.as_deref(),
                        &all_aliases,
                    );
                    ctx.v_drawer.refresh();
                    ctx.dispatch_thread_status(&account_id, &thread_id, &all_aliases);
                }
                Err(_) => {}
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_open_request(
        &self,
        thread_id: String,
        thread_aliases: Vec<String>,
        message_id: Option<String>,
        media_url: Option<String>,
        fallback_url: Option<String>,
        dash_manifest: Option<String>,
        media_type: Option<String>,
        sender: Option<String>,
        view_mode: Option<String>,
        peer_hints: Vec<String>,
        allow_mobile_fallback: bool,
        download_only: bool,
    ) {
        let c = self.config.borrow().clone();
        let account_id = c.active_account_id.clone();
        let all_ids = collect_thread_ids(&thread_id, &thread_aliases);
        let use_mobile = (allow_mobile_fallback || c.view_once_mobile_fallback) && !self.is_demo;

        let trimmed_url = media_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let trimmed_dash = dash_manifest
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let has_web_source = trimmed_url.is_some() || trimmed_dash.is_some();

        let fallback_ctx = MobileFallbackContext {
            thread_id: thread_id.clone(),
            thread_aliases: all_ids.clone(),
            peer_hints: peer_hints.clone(),
            message_id: message_id.clone(),
            sender: sender.clone(),
        };

        // Load existing Vault captures for this thread (and exact message_id if present).
        let mut vault_captures = self
            .vault
            .list_view_once_for_threads(&account_id, &all_ids, 60)
            .unwrap_or_default();
        if let Some(ref mid) = message_id
            && !vault_captures.iter().any(|x| x.capture_id == *mid)
            && let Ok(Some(exact)) = self.vault.get_view_once_by_capture_id(&account_id, mid)
        {
            vault_captures.insert(0, exact);
        }
        let local_captures: Vec<ViewOnceCapture> = vault_captures
            .into_iter()
            .filter(ViewOnceCapture::has_local_file)
            .collect();

        if download_only {
            let existing = find_matching_capture_index(
                &local_captures,
                message_id.as_deref(),
                trimmed_url.as_deref(),
            )
            .and_then(|idx| local_captures.get(idx))
            .or_else(|| (!has_web_source).then(|| local_captures.first()).flatten());

            if let Some(cap) = existing {
                self.emit_toast(format!(
                    "{} {}",
                    i18n::tr(c.language, "Mídia salva em:", "Media saved to:"),
                    cap.local_path
                ));
                return;
            }

            if has_web_source {
                let capture_id = message_id
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| format!("vo_{}", chrono::Utc::now().timestamp_millis()));
                let input = ArchiveViewOnceInput {
                    account_id: account_id.clone(),
                    capture_id,
                    thread_id: thread_id.clone(),
                    thread_aliases: all_ids.clone(),
                    sender: sender.clone().unwrap_or_else(|| "direct_user".to_owned()),
                    media_type: media_type.clone().unwrap_or_else(|| "image".to_owned()),
                    view_mode: view_mode.clone(),
                    source_url: trimmed_url.unwrap_or_default(),
                    fallback_url,
                    dash_manifest: trimmed_dash,
                    caption: String::new(),
                    custom_dir: Some(c.download_dir.clone()),
                    proxy: active_account_proxy(&c),
                };
                let lang = c.language;
                self.emit_toast(i18n::tr(
                    lang,
                    "Baixando mídia temporária...",
                    "Downloading temporary media...",
                ));
                let ctx = self.clone();
                let vault_bg = self.vault.clone();
                let (res_tx, res_rx) = async_channel::bounded(1);
                self.tokio_rt.spawn(async move {
                    let res = vault_bg.archive_view_once(input).await;
                    let _ = res_tx.send(res).await;
                });
                glib::MainContext::default().spawn_local(async move {
                    match res_rx.recv().await {
                        Ok(Ok(archived)) => {
                            if !archived.reused_existing {
                                ctx.bump_vault_counter_and_refresh();
                            }
                            ctx.dispatch_thread_status(&account_id, &thread_id, &all_ids);
                            ctx.emit_toast(format!(
                                "{} {}",
                                i18n::tr(
                                    lang,
                                    "Mídia temporária salva em:",
                                    "Temporary media saved to:"
                                ),
                                archived.capture.local_path
                            ));
                        }
                        Ok(Err(err)) => {
                            ctx.emit_toast(format!(
                                "{}: {err}",
                                i18n::tr(
                                    lang,
                                    "Erro ao baixar mídia temporária",
                                    "Error downloading temporary media"
                                )
                            ));
                        }
                        Err(_) => {}
                    }
                });
                return;
            }

            if use_mobile {
                let ctx = self.clone();
                let lang = c.language;
                self.emit_toast(i18n::tr(
                    lang,
                    "Buscando mídia temporária via API móvel...",
                    "Fetching temporary media via mobile API...",
                ));
                glib::MainContext::default().spawn_local(async move {
                    match ctx.fetch_mobile_and_archive(&account_id, &fallback_ctx).await {
                        Ok(MobileArchiveOutcome::Archived(captures)) => {
                            if let Some(first) = captures.first() {
                                ctx.emit_toast(format!(
                                    "{} {}",
                                    i18n::tr(
                                        lang,
                                        "Mídia temporária salva em:",
                                        "Temporary media saved to:"
                                    ),
                                    first.local_path
                                ));
                            }
                        }
                        Ok(MobileArchiveOutcome::Empty { report }) => {
                            let (_, msg) = format_empty_mobile_report(lang, &report);
                            ctx.emit_toast(msg);
                        }
                        Err(err) => {
                            let (_, msg) = format_mobile_error(lang, &err);
                            ctx.emit_toast(msg);
                        }
                    }
                });
                return;
            }

            self.viewer.show_withheld(
                i18n::tr(
                    c.language,
                    "URL ocultada pelo Instagram Web",
                    "URL hidden by Instagram Web",
                ),
                i18n::tr(
                    c.language,
                    "O Instagram Web ocultou a URL desta mídia temporária. Clique em \"Buscar via API móvel\" para recuperar e salvar mídias ainda não visualizadas.",
                    "Instagram Web hid the URL for this temporary media. Click \"Fetch via mobile API\" to recover and save media not yet viewed.",
                ),
                (!self.is_demo).then_some(fallback_ctx),
            );
            return;
        }

        // Step 1: Instant local hit from Vault if exact item is archived OR (no new web URL and no explicit mobile fetch requested).
        let exact_idx = find_matching_capture_index(
            &local_captures,
            message_id.as_deref(),
            trimmed_url.as_deref(),
        );
        if exact_idx.is_some() || (!has_web_source && !use_mobile && !local_captures.is_empty()) {
            let initial_idx = exact_idx.unwrap_or(0);
            let display_items: Vec<ViewOnceDisplayItem> = local_captures
                .iter()
                .map(capture_to_display_item)
                .collect();
            self.viewer.show_items(
                display_items,
                initial_idx,
                (!self.is_demo).then_some(fallback_ctx),
            );
            self.dispatch_thread_status(&account_id, &thread_id, &all_ids);
            return;
        }

        // Step 2: JS supplied a web CDN URL or DASH manifest -> archive locally in Rust, then display.
        if has_web_source {
            let token = self.viewer.begin_request(i18n::tr(
                c.language,
                "Baixando mídia temporária...",
                "Downloading temporary media...",
            ));
            let capture_id = message_id
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("vo_{}", chrono::Utc::now().timestamp_millis()));
            let input = ArchiveViewOnceInput {
                account_id: account_id.clone(),
                capture_id: capture_id.clone(),
                thread_id: thread_id.clone(),
                thread_aliases: all_ids.clone(),
                sender: sender.clone().unwrap_or_else(|| "direct_user".to_owned()),
                media_type: media_type.clone().unwrap_or_else(|| "image".to_owned()),
                view_mode: view_mode.clone(),
                source_url: trimmed_url.unwrap_or_default(),
                fallback_url,
                dash_manifest: trimmed_dash,
                caption: String::new(),
                custom_dir: Some(c.download_dir.clone()),
                proxy: active_account_proxy(&c),
            };

            let lang = c.language;
            let ctx = self.clone();
            let vault_bg = self.vault.clone();
            let (res_tx, res_rx) = async_channel::bounded(1);
            self.tokio_rt.spawn(async move {
                let res = vault_bg.archive_view_once(input).await;
                let _ = res_tx.send(res).await;
            });

            glib::MainContext::default().spawn_local(async move {
                match res_rx.recv().await {
                    Ok(Ok(archived)) => {
                        if !archived.reused_existing {
                            ctx.bump_vault_counter_and_refresh();
                        } else {
                            ctx.v_drawer.refresh();
                        }
                        ctx.dispatch_thread_status(&account_id, &thread_id, &all_ids);
                        if !ctx.viewer.is_request_current(token) {
                            return;
                        }
                        let mut thread_local = ctx
                            .vault
                            .list_view_once_for_threads(&account_id, &all_ids, 60)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(ViewOnceCapture::has_local_file)
                            .collect::<Vec<_>>();
                        if !thread_local
                            .iter()
                            .any(|x| x.capture_id == archived.capture.capture_id)
                        {
                            thread_local.insert(0, archived.capture.clone());
                        }
                        let initial_idx = thread_local
                            .iter()
                            .position(|x| x.capture_id == archived.capture.capture_id)
                            .unwrap_or(0);
                        let display: Vec<ViewOnceDisplayItem> =
                            thread_local.iter().map(capture_to_display_item).collect();
                        ctx.viewer.show_items(
                            display,
                            initial_idx,
                            (!ctx.is_demo).then_some(fallback_ctx),
                        );
                    }
                    Ok(Err(err)) => {
                        if !ctx.viewer.is_request_current(token) {
                            return;
                        }
                        if use_mobile {
                            ctx.run_mobile_fetch_for_viewer_token(token, fallback_ctx);
                        } else {
                            ctx.viewer.show_error(
                                i18n::tr(
                                    lang,
                                    "Não foi possível baixar a mídia da sessão web",
                                    "Could not download media from the web session",
                                ),
                                &format!(
                                    "{} ({err}). {}",
                                    i18n::tr(
                                        lang,
                                        "A URL temporária pode ter expirado ou sido bloqueada",
                                        "The temporary URL may have expired or been blocked"
                                    ),
                                    i18n::tr(
                                        lang,
                                        "Tente buscar novamente via API móvel.",
                                        "Try fetching again via the mobile API."
                                    )
                                ),
                                (!ctx.is_demo).then_some(fallback_ctx),
                            );
                        }
                    }
                    Err(_) => {}
                }
            });
            return;
        }

        // Step 3: No web URL available AND mobile fallback explicitly permitted.
        if use_mobile {
            self.trigger_mobile_fetch_for_viewer(fallback_ctx);
            return;
        }

        // Step 4: No web URL available yet -> honest withheld state with explicit one-click mobile button.
        if self.is_demo {
            self.viewer.show_withheld(
                i18n::tr(
                    c.language,
                    "Nenhuma mídia temporária nesta conversa (Demo)",
                    "No temporary media in this conversation (Demo)",
                ),
                i18n::tr(
                    c.language,
                    "Clique em \"Simular View-Once\" ou \"Simular Frame DGW\" no sandbox para testar a captura e visualização.",
                    "Click \"Simulate View-Once\" or \"Simulate DGW Frame\" in the sandbox to test capture and viewing.",
                ),
                None,
            );
        } else {
            self.viewer.show_withheld(
                i18n::tr(
                    c.language,
                    "URL ocultada pelo Instagram Web",
                    "URL hidden by Instagram Web",
                ),
                i18n::tr(
                    c.language,
                    "O Instagram Web não incluiu a URL desta mídia temporária. Clique em \"Buscar via API móvel\" para consultar mídias ainda não visualizadas sob demanda (somente leitura, sem marcar como vista).",
                    "Instagram Web did not include the URL for this temporary media. Click \"Fetch via mobile API\" to query media not yet viewed on demand (read-only, without marking it as seen).",
                ),
                Some(fallback_ctx),
            );
        }
    }

    fn handle_resolve_request(
        &self,
        request_id: String,
        thread_id: String,
        thread_aliases: Vec<String>,
        peer_hints: Vec<String>,
        allow_mobile_fallback: bool,
    ) {
        let (account_id, lang) = {
            let cfg = self.config.borrow();
            (cfg.active_account_id.clone(), cfg.language)
        };
        let all_ids = collect_thread_ids(&thread_id, &thread_aliases);
        let captures = self
            .vault
            .list_view_once_for_threads(&account_id, &all_ids, 60)
            .unwrap_or_default();

        if !captures.is_empty() {
            let items: Vec<ViewOnceResolvedItem> =
                captures.iter().map(ViewOnceCapture::to_resolved_item).collect();
            self.webview.dispatch(&RustCommand::ViewOnceResolveResult {
                request_id,
                thread_id: thread_id.clone(),
                items,
                source: "vault".to_owned(),
                mobile_fallback_available: !self.is_demo,
                error: None,
            });
            self.dispatch_thread_status(&account_id, &thread_id, &all_ids);
            return;
        }

        if allow_mobile_fallback && !self.is_demo {
            let ctx = self.clone();
            let fb = MobileFallbackContext {
                thread_id: thread_id.clone(),
                thread_aliases: all_ids.clone(),
                peer_hints,
                message_id: None,
                sender: None,
            };
            glib::MainContext::default().spawn_local(async move {
                match ctx.fetch_mobile_and_archive(&account_id, &fb).await {
                    Ok(MobileArchiveOutcome::Archived(captures)) => {
                        let items: Vec<ViewOnceResolvedItem> = captures
                            .iter()
                            .map(ViewOnceCapture::to_resolved_item)
                            .collect();
                        ctx.webview.dispatch(&RustCommand::ViewOnceResolveResult {
                            request_id,
                            thread_id,
                            items,
                            source: "mobile_api".to_owned(),
                            mobile_fallback_available: true,
                            error: None,
                        });
                    }
                    Ok(MobileArchiveOutcome::Empty { report }) => {
                        let (_, msg) = format_empty_mobile_report(lang, &report);
                        ctx.webview.dispatch(&RustCommand::ViewOnceResolveResult {
                            request_id,
                            thread_id,
                            items: Vec::new(),
                            source: "mobile_api".to_owned(),
                            mobile_fallback_available: true,
                            error: Some(msg),
                        });
                    }
                    Err(err) => {
                        let (_, msg) = format_mobile_error(lang, &err);
                        let retryable = !matches!(err, MobileFetchError::CircuitBreakerTripped { .. });
                        ctx.webview.dispatch(&RustCommand::ViewOnceResolveResult {
                            request_id,
                            thread_id,
                            items: Vec::new(),
                            source: "mobile_api".to_owned(),
                            mobile_fallback_available: retryable,
                            error: Some(msg),
                        });
                    }
                }
            });
            return;
        }

        self.webview.dispatch(&RustCommand::ViewOnceResolveResult {
            request_id,
            thread_id,
            items: Vec::new(),
            source: "vault".to_owned(),
            mobile_fallback_available: !self.is_demo,
            error: None,
        });
    }

    fn handle_open_vault_capture(&self, capture_id: String) {
        let c = self.config.borrow().clone();
        let account_id = c.active_account_id.clone();
        let lang = c.language;

        let cap = match self
            .vault
            .get_view_once_by_capture_id(&account_id, &capture_id)
        {
            Ok(Some(found)) => found,
            _ => {
                self.emit_toast(i18n::tr(
                    c.language,
                    "Captura não encontrada no Cofre.",
                    "Capture not found in the Vault.",
                ));
                return;
            }
        };

        let fallback_ctx = (!self.is_demo && !cap.thread_id.trim().is_empty()).then(|| {
            MobileFallbackContext {
                thread_id: cap.thread_id.clone(),
                thread_aliases: collect_thread_ids(&cap.thread_id, &cap.thread_aliases),
                peer_hints: if !cap.sender.trim().is_empty() {
                    vec![cap.sender.clone()]
                } else {
                    Vec::new()
                },
                message_id: Some(cap.capture_id.clone()),
                sender: Some(cap.sender.clone()),
            }
        });

        if cap.has_local_file() {
            let mut local_all = self
                .vault
                .list_view_once_captures(Some(&account_id), 100)
                .unwrap_or_default()
                .into_iter()
                .filter(ViewOnceCapture::has_local_file)
                .collect::<Vec<_>>();
            if !local_all.iter().any(|x| x.capture_id == cap.capture_id) {
                local_all.insert(0, cap.clone());
            }
            let initial_idx = local_all
                .iter()
                .position(|x| x.capture_id == cap.capture_id)
                .unwrap_or(0);
            let display: Vec<ViewOnceDisplayItem> =
                local_all.iter().map(capture_to_display_item).collect();
            self.viewer.show_items(display, initial_idx, None);
            return;
        }

        if cap.source_url.trim().is_empty() {
            self.viewer.show_error(
                i18n::tr(c.language, "Arquivo local ausente", "Local file missing"),
                i18n::tr(
                    c.language,
                    "Esta captura foi registrada sem arquivo local salvo em disco e sem URL disponível.",
                    "This capture was recorded without a local file on disk and without an available URL.",
                ),
                fallback_ctx,
            );
            return;
        }

        let token = self.viewer.begin_request(i18n::tr(
            c.language,
            "Baixando mídia salva no Cofre...",
            "Downloading media saved in the Vault...",
        ));
        let input = ArchiveViewOnceInput {
            account_id: account_id.clone(),
            capture_id: cap.capture_id.clone(),
            thread_id: cap.thread_id.clone(),
            thread_aliases: collect_thread_ids(&cap.thread_id, &cap.thread_aliases),
            sender: cap.sender.clone(),
            media_type: cap.media_type.clone(),
            view_mode: Some(cap.view_mode.clone()),
            source_url: cap.source_url.clone(),
            fallback_url: None,
            dash_manifest: None,
            caption: cap.caption.clone(),
            custom_dir: Some(c.download_dir.clone()),
            proxy: active_account_proxy(&c),
        };

        let ctx = self.clone();
        let vault_bg = self.vault.clone();
        let (res_tx, res_rx) = async_channel::bounded(1);
        self.tokio_rt.spawn(async move {
            let res = vault_bg.archive_view_once(input).await;
            let _ = res_tx.send(res).await;
        });

        glib::MainContext::default().spawn_local(async move {
            match res_rx.recv().await {
                Ok(Ok(archived)) => {
                    ctx.v_drawer.refresh();
                    ctx.dl_drawer.refresh();
                    if !ctx.viewer.is_request_current(token) {
                        return;
                    }
                    ctx.viewer.show_items(
                        vec![capture_to_display_item(&archived.capture)],
                        0,
                        None,
                    );
                }
                Ok(Err(err)) => {
                    if !ctx.viewer.is_request_current(token) {
                        return;
                    }
                    ctx.viewer.show_error(
                        i18n::tr(
                            lang,
                            "Mídia não disponível localmente",
                            "Media not available locally",
                        ),
                        &format!(
                            "{} ({err}).",
                            i18n::tr(
                                lang,
                                "O arquivo não estava em disco e a URL original já expirou",
                                "The file was not on disk and the original URL has expired"
                            )
                        ),
                        fallback_ctx,
                    );
                }
                Err(_) => {}
            }
        });
    }

    fn trigger_mobile_fetch_for_viewer(&self, fb_ctx: MobileFallbackContext) {
        let lang = self.config.borrow().language;
        if self.is_demo {
            self.viewer.show_withheld(
                i18n::tr(
                    lang,
                    "API móvel indisponível no modo Demo",
                    "Mobile API unavailable in Demo mode",
                ),
                i18n::tr(
                    lang,
                    "O fallback via API móvel só funciona com uma conta real autenticada no Instagram.",
                    "The mobile API fallback only works with a real authenticated Instagram account.",
                ),
                None,
            );
            return;
        }
        let token = self.viewer.begin_request(i18n::tr(
            lang,
            "Buscando mídia temporária via API móvel...",
            "Fetching temporary media via mobile API...",
        ));
        self.run_mobile_fetch_for_viewer_token(token, fb_ctx);
    }

    fn run_mobile_fetch_for_viewer_token(&self, token: u64, fb_ctx: MobileFallbackContext) {
        let (account_id, lang) = {
            let cfg = self.config.borrow();
            (cfg.active_account_id.clone(), cfg.language)
        };
        let ctx = self.clone();
        glib::MainContext::default().spawn_local(async move {
            match ctx.fetch_mobile_and_archive(&account_id, &fb_ctx).await {
                Ok(MobileArchiveOutcome::Archived(captures)) => {
                    if !ctx.viewer.is_request_current(token) {
                        return;
                    }
                    let all_ids = collect_thread_ids(&fb_ctx.thread_id, &fb_ctx.thread_aliases);
                    let mut thread_local = ctx
                        .vault
                        .list_view_once_for_threads(&account_id, &all_ids, 60)
                        .unwrap_or_default()
                        .into_iter()
                        .filter(ViewOnceCapture::has_local_file)
                        .collect::<Vec<_>>();
                    for cap in &captures {
                        if cap.has_local_file()
                            && !thread_local.iter().any(|x| x.capture_id == cap.capture_id)
                        {
                            thread_local.insert(0, cap.clone());
                        }
                    }
                    let initial_idx = fb_ctx
                        .message_id
                        .as_deref()
                        .and_then(|mid| thread_local.iter().position(|x| x.capture_id == mid))
                        .or_else(|| {
                            captures
                                .first()
                                .and_then(|c0| {
                                    thread_local.iter().position(|x| x.capture_id == c0.capture_id)
                                })
                        })
                        .unwrap_or(0);
                    let display: Vec<ViewOnceDisplayItem> =
                        thread_local.iter().map(capture_to_display_item).collect();
                    ctx.viewer.show_items(display, initial_idx, None);
                }
                Ok(MobileArchiveOutcome::Empty { report }) => {
                    if !ctx.viewer.is_request_current(token) {
                        return;
                    }
                    let (title, msg) = format_empty_mobile_report(lang, &report);
                    let retry = (!report.thread_matched).then_some(fb_ctx);
                    ctx.viewer.show_withheld(title, &msg, retry);
                }
                Err(err) => {
                    if !ctx.viewer.is_request_current(token) {
                        return;
                    }
                    let (title, msg) = format_mobile_error(lang, &err);
                    let retry = match err {
                        MobileFetchError::CircuitBreakerTripped { .. }
                        | MobileFetchError::MissingSession => None,
                        _ => Some(fb_ctx),
                    };
                    ctx.viewer.show_error(title, &msg, retry);
                }
            }
        });
    }

    async fn fetch_mobile_and_archive(
        &self,
        account_id: &str,
        fb_ctx: &MobileFallbackContext,
    ) -> Result<MobileArchiveOutcome, MobileFetchError> {
        // 1) Read WebKit cookies on GTK main context (never logged).
        let cookie_pairs = self.webview.get_instagram_cookies(account_id).await;
        if self.config.borrow().active_account_id != account_id {
            return Err(MobileFetchError::MissingSession);
        }
        let cookies = InstagramSessionCookies::from_pairs(cookie_pairs);
        if !cookies.has_auth_session() {
            return Err(MobileFetchError::MissingSession);
        }

        // 2) Ensure stable persisted per-account Android device IDs for `account_id`.
        let (device_id, android_id) =
            ensure_account_mobile_device_ids(&self.config, &self.config_store, account_id)
                .ok_or(MobileFetchError::MissingSession)?;
        let c = self.config.borrow().clone();
        let proxy = account_proxy_for(&c, account_id);
        let download_dir = c.download_dir.clone();

        let mobile_req = MobileFetchRequest {
            account_id: account_id.to_owned(),
            thread_id: fb_ctx.thread_id.clone(),
            thread_aliases: fb_ctx.thread_aliases.clone(),
            peer_hints: fb_ctx.peer_hints.clone(),
            cookies,
            device_id,
            android_id,
            proxy: proxy.clone(),
        };

        // 3) Run guarded mobile API request on Tokio runtime.
        let client_bg = self.mobile_client.clone();
        let (fetch_tx, fetch_rx) = async_channel::bounded(1);
        self.tokio_rt.spawn(async move {
            let res = client_bg.fetch_unseen_for_thread(&mobile_req).await;
            let _ = fetch_tx.send(res).await;
        });

        let lang = self.config.borrow().language;
        let report = fetch_rx.recv().await.map_err(|_| {
            MobileFetchError::Network(
                i18n::tr(lang, "canal interno encerrado", "internal channel closed").to_owned(),
            )
        })??;

        if report.items.is_empty() {
            return Ok(MobileArchiveOutcome::Empty { report });
        }

        // 4) Archive every returned unseen View-Once item locally on Tokio before signed URLs expire.
        let mut base_aliases = collect_thread_ids(&fb_ctx.thread_id, &fb_ctx.thread_aliases);
        if let Some(ref tid) = report.matched_thread_id
            && !base_aliases.iter().any(|x| x == tid)
        {
            base_aliases.push(tid.clone());
        }
        if let Some(ref tv2) = report.matched_thread_v2_id
            && !base_aliases.iter().any(|x| x == tv2)
        {
            base_aliases.push(tv2.clone());
        }

        let vault_bg = self.vault.clone();
        let account_owned = account_id.to_owned();
        let items_to_archive = report.items.clone();
        let aliases_for_task = base_aliases.clone();
        let (arch_tx, arch_rx) = async_channel::bounded(1);
        self.tokio_rt.spawn(async move {
            let mut archived_caps = Vec::new();
            let mut newly_saved = 0usize;
            for item in items_to_archive {
                let mut item_aliases = aliases_for_task.clone();
                for alias in item.thread_aliases() {
                    if !item_aliases.iter().any(|x| x == &alias) {
                        item_aliases.push(alias);
                    }
                }
                let input = ArchiveViewOnceInput {
                    account_id: account_owned.clone(),
                    capture_id: item.capture_id.clone(),
                    thread_id: item.thread_id.clone(),
                    thread_aliases: item_aliases,
                    sender: item.sender.clone(),
                    media_type: item.media_type.clone(),
                    view_mode: Some(item.view_mode.clone()),
                    source_url: item.media_url.clone(),
                    fallback_url: item.fallback_url.clone(),
                    dash_manifest: item.dash_manifest.clone(),
                    caption: String::new(),
                    custom_dir: Some(download_dir.clone()),
                    proxy: proxy.clone(),
                };
                match vault_bg.archive_view_once(input).await {
                    Ok(res) => {
                        if !res.reused_existing {
                            newly_saved += 1;
                        }
                        archived_caps.push(res.capture);
                    }
                    Err(err) => {
                        log::warn!("failed to archive mobile view-once item: {err}");
                    }
                }
            }
            let _ = arch_tx.send((archived_caps, newly_saved)).await;
        });

        let (captures, newly_saved) = arch_rx.recv().await.map_err(|_| {
            MobileFetchError::Network(
                i18n::tr(lang, "falha ao arquivar mídia", "failed to archive media").to_owned(),
            )
        })?;

        if self.config.borrow().active_account_id == account_id {
            if newly_saved > 0 {
                {
                    let mut cnt = self.counters.borrow_mut();
                    cnt.vault_items = cnt.vault_items.saturating_add(newly_saved as u64);
                    self.rail.sync_counters(&cnt);
                }
                self.v_drawer.refresh();
                self.dl_drawer.refresh();
            }
            self.dispatch_thread_status(account_id, &fb_ctx.thread_id, &base_aliases);
        }

        if captures.is_empty() {
            return Err(MobileFetchError::Network(
                i18n::tr(
                    lang,
                    "o Instagram retornou itens temporários, mas o download da mídia falhou",
                    "Instagram returned temporary items, but the media download failed",
                )
                .to_owned(),
            ));
        }

        Ok(MobileArchiveOutcome::Archived(captures))
    }
}

fn collect_thread_ids(thread_id: &str, aliases: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |raw: &str| {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
            out.push(trimmed.to_owned());
        }
    };
    push(thread_id);
    for alias in aliases {
        push(alias);
    }
    out
}

fn active_account_proxy(config: &AppConfig) -> Option<ProxyConfig> {
    config.active_account().map(|a| a.proxy.clone())
}

fn account_proxy_for(config: &AppConfig, account_id: &str) -> Option<ProxyConfig> {
    config
        .accounts
        .iter()
        .find(|a| a.id == account_id)
        .map(|a| a.proxy.clone())
}

fn ensure_account_mobile_device_ids(
    config: &Rc<RefCell<AppConfig>>,
    store: &ConfigStore,
    account_id: &str,
) -> Option<(String, String)> {
    let (result, save_snapshot) = {
        let mut cfg = config.borrow_mut();
        if let Some(acc) = cfg.accounts.iter_mut().find(|a| a.id == account_id) {
            let (dev, and, mutated) = acc.ensure_mobile_device_ids();
            let snap = mutated.then(|| cfg.clone());
            (Some((dev, and)), snap)
        } else {
            (None, None)
        }
    };
    if let Some(snap) = save_snapshot {
        let _ = store.save(&snap);
    }
    result
}

fn capture_to_display_item(cap: &ViewOnceCapture) -> ViewOnceDisplayItem {
    ViewOnceDisplayItem {
        capture_id: cap.capture_id.clone(),
        thread_id: cap.thread_id.clone(),
        sender: cap.sender.clone(),
        media_type: cap.normalized_media_type().to_owned(),
        view_mode: cap.view_mode.clone(),
        local_path: PathBuf::from(&cap.local_path),
        captured_at: cap.captured_at,
    }
}

fn find_matching_capture_index(
    captures: &[ViewOnceCapture],
    message_id: Option<&str>,
    source_url: Option<&str>,
) -> Option<usize> {
    if let Some(mid) = message_id.map(str::trim).filter(|s| !s.is_empty())
        && let Some(pos) = captures.iter().position(|c| c.capture_id == mid)
    {
        return Some(pos);
    }
    if let Some(url) = source_url.map(str::trim).filter(|s| !s.is_empty())
        && let Some(pos) = captures.iter().position(|c| c.source_url == url)
    {
        return Some(pos);
    }
    None
}

fn format_empty_mobile_report(
    lang: crate::core::config::Language,
    report: &MobileFetchReport,
) -> (&'static str, String) {
    if report.sent_by_viewer_count > 0 && report.expired_or_seen_count == 0 {
        (
            i18n::tr(lang, "Mídia enviada por você", "Media sent by you"),
            i18n::tr(
                lang,
                "O servidor do Instagram não disponibiliza novamente fotos ou vídeos de visualização única enviados pela própria conta.",
                "Instagram does not make view-once photos or videos sent by your own account available again.",
            )
            .to_owned(),
        )
    } else if report.expired_or_seen_count > 0 {
        (
            i18n::tr(
                lang,
                "Mídia já visualizada ou expirada",
                "Media already viewed or expired",
            ),
            i18n::tr(
                lang,
                "O servidor do Instagram informou que esta mídia de visualização única já foi aberta ou expirou e não está mais disponível.",
                "Instagram reported that this view-once media was already opened or has expired and is no longer available.",
            )
            .to_owned(),
        )
    } else if !report.thread_matched {
        (
            i18n::tr(
                lang,
                "Conversa fora da caixa recente",
                "Conversation outside recent inbox",
            ),
            i18n::tr(
                lang,
                "Esta conversa não apareceu entre as 10 conversas mais recentes da API móvel. Se a mídia ainda não foi aberta, recarregue a conversa e tente novamente.",
                "This conversation did not appear among the 10 most recent mobile API conversations. If the media has not been opened yet, reload the conversation and try again.",
            )
            .to_owned(),
        )
    } else {
        (
            i18n::tr(
                lang,
                "Nenhuma mídia temporária pendente",
                "No pending temporary media",
            ),
            i18n::tr(
                lang,
                "Não há fotos ou vídeos de visualização única não abertos nesta conversa. Mídias já visualizadas ou enviadas por você não ficam mais disponíveis nos servidores do Instagram.",
                "There are no unopened view-once photos or videos in this conversation. Media already viewed or sent by you is no longer available on Instagram servers.",
            )
            .to_owned(),
        )
    }
}

fn format_mobile_error(
    lang: crate::core::config::Language,
    err: &MobileFetchError,
) -> (&'static str, String) {
    match err {
        MobileFetchError::MissingSession => (
            i18n::tr(
                lang,
                "Sessão do Instagram não encontrada",
                "Instagram session not found",
            ),
            i18n::tr(
                lang,
                "Faça login na sua conta do Instagram primeiro para disponibilizar os cookies de sessão.",
                "Log in to your Instagram account first so session cookies are available.",
            )
            .to_owned(),
        ),
        MobileFetchError::CooldownActive { retry_after_secs } => (
            i18n::tr(
                lang,
                "Aguarde antes de tentar novamente",
                "Wait before trying again",
            ),
            format!(
                "{} {retry_after_secs}s.",
                i18n::tr(
                    lang,
                    "Proteção anti-limite ativa. Tente buscar via API móvel novamente em",
                    "Rate-limit protection is active. Try the mobile API again in",
                )
            ),
        ),
        MobileFetchError::CircuitBreakerTripped { reason } => (
            i18n::tr(
                lang,
                "Fallback móvel pausado por segurança",
                "Mobile fallback paused for safety",
            ),
            format!(
                "{} ({reason}). {}",
                i18n::tr(
                    lang,
                    "O Instagram retornou um alerta de segurança",
                    "Instagram returned a security alert",
                ),
                i18n::tr(
                    lang,
                    "O fallback via API móvel foi pausado nesta sessão para proteger sua conta.",
                    "The mobile API fallback was paused for this session to protect your account.",
                )
            ),
        ),
        MobileFetchError::HttpStatus { status, detail } => (
            i18n::tr(
                lang,
                "Erro na resposta da API móvel",
                "Mobile API response error",
            ),
            format!(
                "{} HTTP {status}: {detail}.",
                i18n::tr(lang, "O Instagram retornou", "Instagram returned")
            ),
        ),
        MobileFetchError::Network(msg) => (
            i18n::tr(
                lang,
                "Erro de rede ao consultar API móvel",
                "Network error querying mobile API",
            ),
            format!(
                "{} {msg}.",
                i18n::tr(
                    lang,
                    "Não foi possível concluir a requisição:",
                    "Could not complete the request:"
                )
            ),
        ),
        MobileFetchError::Parse(msg) => (
            i18n::tr(
                lang,
                "Resposta inesperada do Instagram",
                "Unexpected response from Instagram",
            ),
            format!(
                "{} {msg}.",
                i18n::tr(
                    lang,
                    "Não foi possível interpretar os dados recebidos:",
                    "Could not parse the received data:"
                )
            ),
        ),
    }
}

fn hydrate_anti_delete_into_webview(vault: &VaultService, webview: &WebViewHost, account_id: &str) {
    let filter = crate::vault::AntiDeleteFilter {
        account_id: Some(account_id.to_owned()),
        thread_id: None,
        search: None,
        limit: 200,
        offset: 0,
    };
    if let Ok(rows) = vault.list_deleted_messages(&filter) {
        let items: Vec<serde_json::Value> = rows
            .into_iter()
            .map(|m| {
                let (clean_url, media_type) = match m.media_url {
                    Some(raw) => {
                        let lower = raw.to_ascii_lowercase();
                        let is_vid = lower.contains("#if-video")
                            || lower.contains(".mp4")
                            || lower.contains(".webm")
                            || lower.contains(".mov")
                            || lower.contains("/o1/v/")
                            || lower.contains("/v/t50")
                            || lower.contains("/v/t42")
                            || lower.contains("video_mp4")
                            || lower.contains("vts_vod")
                            || lower.contains("video-");
                        let stripped = raw.strip_suffix("#if-video").unwrap_or(&raw).to_owned();
                        (
                            Some(stripped),
                            Some(if is_vid { "video" } else { "image" }),
                        )
                    }
                    None => (None, None),
                };
                serde_json::json!({
                    "thread_id": m.thread_id,
                    "message_id": m.message_id,
                    "sender": m.sender,
                    "text": m.content,
                    "media_url": clean_url,
                    "media_type": media_type,
                    "deleted_at": m.deleted_at,
                    "original_timestamp": m.original_timestamp
                })
            })
            .collect();
        webview.dispatch(&RustCommand::HydrateAntiDelete { items });
    }
}

async fn fetch_avatar_bytes(
    url: &str,
    proxy: Option<&crate::core::config::ProxyConfig>,
) -> Result<Vec<u8>, String> {
    let mut builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36");
    if let Some(proxy_cfg) = proxy
        && let Some(uri) = proxy_cfg.to_uri()
        && let Ok(p) = reqwest::Proxy::all(&uri)
    {
        builder = builder.proxy(p);
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .header("Sec-Fetch-Mode", "no-cors")
        .header("Sec-Fetch-Site", "cross-site")
        .header("Sec-Fetch-Dest", "image")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return Err("avatar size out of bounds".to_owned());
    }
    Ok(bytes.to_vec())
}

fn build_circular_avatar_texture(bytes: &[u8], size: u32) -> Option<gdk4::Texture> {
    let img = image::load_from_memory(bytes).ok()?;
    let mut rgba = img
        .resize_to_fill(size, size, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let center = (size as f32 - 1.0) * 0.5;
    let radius = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let px = rgba.get_pixel_mut(x, y);
            if dist >= radius {
                px[3] = 0;
            } else if dist > radius - 1.2 {
                let factor = ((radius - dist) / 1.2).clamp(0.0, 1.0);
                px[3] = (px[3] as f32 * factor).round() as u8;
            }
        }
    }
    let stride = (size * 4) as usize;
    let raw = glib::Bytes::from_owned(rgba.into_raw());
    let mem = gdk4::MemoryTexture::new(
        size as i32,
        size as i32,
        gdk4::MemoryFormat::R8g8b8a8,
        &raw,
        stride,
    );
    Some(mem.upcast())
}

fn setup_gtk_update_modal(
    app: &Application,
    overlay: &Overlay,
    config: Rc<RefCell<AppConfig>>,
    tokio_rt: Arc<tokio::runtime::Runtime>,
) {
    let lang = config.borrow().language;
    let backdrop = GtkBox::new(Orientation::Vertical, 0);
    backdrop.add_css_class("if-modal-backdrop");
    backdrop.set_hexpand(true);
    backdrop.set_vexpand(true);
    backdrop.set_halign(Align::Fill);
    backdrop.set_valign(Align::Fill);
    backdrop.set_visible(false);

    let card = GtkBox::new(Orientation::Vertical, 12);
    card.add_css_class("if-drawer");
    card.set_width_request(440);
    card.set_halign(Align::Center);
    card.set_valign(Align::Center);
    card.set_margin_top(24);
    card.set_margin_bottom(24);

    let title_lbl = Label::new(Some(i18n::tr(
        lang,
        "Atualização disponível",
        "Update available",
    )));
    title_lbl.add_css_class("if-drawer-title");
    title_lbl.set_halign(Align::Start);

    let version_lbl = Label::new(None);
    version_lbl.set_halign(Align::Start);

    let notes_lbl = Label::new(None);
    notes_lbl.set_halign(Align::Start);
    notes_lbl.set_wrap(true);
    notes_lbl.set_max_width_chars(56);
    notes_lbl.add_css_class("if-muted-label");

    let status_lbl = Label::new(None);
    status_lbl.set_halign(Align::Start);
    status_lbl.set_wrap(true);
    status_lbl.set_visible(false);

    let actions_row = GtkBox::new(Orientation::Horizontal, 8);
    actions_row.set_halign(Align::End);
    actions_row.set_margin_top(4);

    let later_btn = Button::with_label(i18n::tr(lang, "Depois", "Later"));
    let install_btn = Button::with_label(i18n::tr(
        lang,
        "Baixar e instalar",
        "Download & Install",
    ));
    install_btn.add_css_class("suggested-action");

    actions_row.append(&later_btn);
    actions_row.append(&install_btn);

    card.append(&title_lbl);
    card.append(&version_lbl);
    card.append(&notes_lbl);
    card.append(&status_lbl);
    card.append(&actions_row);
    backdrop.append(&card);
    overlay.add_overlay(&backdrop);

    let current_info: Rc<RefCell<Option<crate::core::updater::UpdateInfo>>> =
        Rc::new(RefCell::new(None));

    {
        let backdrop_c = backdrop.clone();
        later_btn.connect_clicked(move |_| {
            backdrop_c.set_visible(false);
        });
    }

    {
        let info_c = current_info.clone();
        let cfg_c = config.clone();
        let rt_c = tokio_rt.clone();
        let app_c = app.clone();
        let later_c = later_btn.clone();
        let install_c = install_btn.clone();
        let status_c = status_lbl.clone();

        install_btn.connect_clicked(move |_| {
            let Some(info) = info_c.borrow().clone() else {
                return;
            };
            let cur_lang = cfg_c.borrow().language;
            let proxy = active_account_proxy(&cfg_c.borrow());
            later_c.set_sensitive(false);
            install_c.set_sensitive(false);
            status_c.set_text(i18n::tr(
                cur_lang,
                "Baixando e instalando atualização...",
                "Downloading and installing update...",
            ));
            status_c.set_visible(true);

            let (tx, rx) = async_channel::bounded::<Result<(), String>>(1);
            let info_bg = info.clone();
            rt_c.spawn(async move {
                let res = crate::core::updater::download_and_install_update(
                    &info_bg,
                    proxy.as_ref(),
                )
                .await
                .map_err(|e| e.to_string());
                let _ = tx.send(res).await;
            });

            let app_done = app_c.clone();
            let later_done = later_c.clone();
            let install_done = install_c.clone();
            let status_done = status_c.clone();
            let html_url = info.html_url.clone();
            glib::MainContext::default().spawn_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(()) => {
                            app_done.quit();
                        }
                        Err(err) => {
                            later_done.set_sensitive(true);
                            install_done.set_sensitive(true);
                            status_done.set_text(&format!(
                                "{}: {err}",
                                i18n::tr(cur_lang, "Falha ao atualizar", "Update failed")
                            ));
                            status_done.set_visible(true);
                            let _ = open_external_url(&html_url);
                        }
                    }
                }
            });
        });
    }

    let proxy = active_account_proxy(&config.borrow());
    let (upd_tx, upd_rx) = async_channel::bounded::<Option<crate::core::updater::UpdateInfo>>(1);
    tokio_rt.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let res = crate::core::updater::check_latest_release(proxy.as_ref())
            .await
            .ok()
            .flatten();
        let _ = upd_tx.send(res).await;
    });

    let backdrop_show = backdrop;
    let version_show = version_lbl;
    let notes_show = notes_lbl;
    let info_store = current_info;
    let cfg_show = config;
    glib::MainContext::default().spawn_local(async move {
        if let Ok(Some(info)) = upd_rx.recv().await {
            let cur_lang = cfg_show.borrow().language;
            version_show.set_text(&format!(
                "{} v{} → v{}",
                i18n::tr(cur_lang, "Nova versão:", "New version:"),
                info.current_version,
                info.latest_version
            ));
            let preview: String = info
                .release_notes
                .lines()
                .take(4)
                .collect::<Vec<_>>()
                .join("\n");
            notes_show.set_text(&preview);
            notes_show.set_visible(!preview.is_empty());
            *info_store.borrow_mut() = Some(info);
            backdrop_show.set_visible(true);
        }
    });
}

fn open_anonymous_profile_window(
    username: &str,
    lang: crate::core::config::Language,
    proxy: Option<ProxyConfig>,
    tokio_rt: &Arc<tokio::runtime::Runtime>,
) {
    use webkit6::prelude::*;
    use webkit6::{
        HardwareAccelerationPolicy, NetworkProxyMode, NetworkProxySettings, NetworkSession,
        Settings, UserContentInjectedFrames, UserContentManager, UserScript,
        UserScriptInjectionTime, UserStyleLevel, UserStyleSheet, WebView,
    };

    let clean = username.trim().trim_start_matches('@').to_ascii_lowercase();
    let profile_url = format!("https://www.instagram.com/{clean}/");

    let win = gtk4::Window::builder()
        .title(format!(
            "{} · @{clean}",
            i18n::tr(lang, "Perfil sem login", "Anonymous Profile")
        ))
        .default_width(940)
        .default_height(740)
        .build();
    win.add_css_class("if-window");

    let root = GtkBox::new(Orientation::Vertical, 0);

    // Top bar
    let bar = GtkBox::new(Orientation::Horizontal, 8);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    bar.set_margin_top(10);
    bar.set_margin_bottom(10);

    let badge = Label::new(Some(&format!(
        "{} · @{clean}",
        i18n::tr(
            lang,
            "Sessão anônima (sem cookies)",
            "Anonymous session (zero cookies)"
        )
    )));
    badge.add_css_class("if-card-title");
    badge.set_hexpand(true);
    badge.set_halign(Align::Start);

    let btn_back_profile = Button::with_label(i18n::tr(lang, "← Perfil", "← Profile"));
    btn_back_profile.add_css_class("if-btn-secondary");

    let btn_webview = Button::with_label(i18n::tr(lang, "WebView anônimo", "Anonymous WebView"));
    btn_webview.add_css_class("if-tab-btn");
    btn_webview.add_css_class("active");

    let btn_summary = Button::with_label(i18n::tr(lang, "Resumo público", "Public Summary"));
    btn_summary.add_css_class("if-tab-btn");

    let btn_reload = Button::with_label(i18n::tr(lang, "Recarregar", "Reload"));
    btn_reload.add_css_class("if-btn-secondary");

    let btn_browser = Button::with_label(i18n::tr(lang, "Abrir no navegador", "Open in browser"));
    btn_browser.add_css_class("if-btn-secondary");

    bar.append(&btn_back_profile);
    bar.append(&badge);
    bar.append(&btn_webview);
    bar.append(&btn_summary);
    bar.append(&btn_reload);
    bar.append(&btn_browser);
    root.append(&bar);

    let info_hint = Label::new(Some(i18n::tr(
        lang,
        "Posts e Reels públicos abrem pelo embed oficial sem login. Stories exigem uma conta logada (use o menu Contas para adicionar uma conta secundária).",
        "Public posts and Reels open via Instagram's official public embed without login. Stories require a logged-in account (use the Accounts menu to add a secondary account).",
    )));
    info_hint.add_css_class("if-muted-label");
    info_hint.set_halign(Align::Start);
    info_hint.set_wrap(true);
    info_hint.set_margin_start(12);
    info_hint.set_margin_end(12);
    info_hint.set_margin_bottom(6);
    root.append(&info_hint);

    let stack = Stack::new();
    stack.set_vexpand(true);
    stack.set_hexpand(true);

    // Page 1: Ephemeral zero-cookie WebKitGTK WebView
    let session = NetworkSession::new_ephemeral();
    if let Some(proxy_cfg) = proxy.as_ref()
        && let Some(uri) = proxy_cfg.to_uri()
    {
        let proxy_settings = NetworkProxySettings::new(Some(&uri), &[]);
        session.set_proxy_settings(NetworkProxyMode::Custom, Some(&proxy_settings));
    }
    let ucm = UserContentManager::new();
    let anon_css = UserStyleSheet::new(
        "div[role='dialog'] a[href*='/accounts/login'] { opacity: 0.9; }",
        UserContentInjectedFrames::TopFrame,
        UserStyleLevel::User,
        &[],
        &[],
    );
    ucm.add_style_sheet(&anon_css);

    // Route clicks on public post/reel grid items to Instagram's official public embed
    // endpoint so photos, videos, and captions open without triggering the login modal.
    let anon_embed_script = UserScript::new(
        r#"(function() {
            if (window.__ifAnonEmbedHooked) return;
            window.__ifAnonEmbedHooked = true;
            document.addEventListener('click', function(ev) {
                var a = ev.target && ev.target.closest ? ev.target.closest('a[href]') : null;
                if (!a) return;
                var href = a.getAttribute('href') || '';
                if (href.indexOf('/embed') !== -1) return;
                var m = href.match(/^(?:https?:\/\/(?:www\.)?instagram\.com)?\/(?:[^\/?#]+\/)?(p|reel|tv)\/([A-Za-z0-9_-]+)/);
                if (!m) return;
                ev.preventDefault();
                ev.stopPropagation();
                if (typeof ev.stopImmediatePropagation === 'function') ev.stopImmediatePropagation();
                var kind = m[1];
                var code = m[2];
                var target = kind === 'reel'
                    ? 'https://www.instagram.com/reel/' + code + '/embed/'
                    : 'https://www.instagram.com/p/' + code + '/embed/captioned/';
                window.location.href = target;
            }, true);
        })();"#,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    ucm.add_script(&anon_embed_script);

    let settings = Settings::new();
    settings.set_enable_javascript(true);
    settings.set_enable_smooth_scrolling(true);
    settings.set_enable_media(true);
    settings.set_enable_mediasource(true);
    settings.set_user_agent(Some(
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
    ));
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some() {
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
    }

    let wv = WebView::builder()
        .network_session(&session)
        .user_content_manager(&ucm)
        .settings(&settings)
        .hexpand(true)
        .vexpand(true)
        .build();
    wv.load_uri(&profile_url);
    stack.add_named(&wv, Some("webview"));

    // Page 2: Public Summary card (works even when Instagram shows a login wall in WebView)
    let summary_box = GtkBox::new(Orientation::Vertical, 10);
    summary_box.set_margin_start(20);
    summary_box.set_margin_end(20);
    summary_box.set_margin_top(16);
    summary_box.set_margin_bottom(20);

    let summary_status = Label::new(Some(i18n::tr(
        lang,
        "Carregando dados públicos sem login...",
        "Loading public profile data without login...",
    )));
    summary_status.add_css_class("if-muted-label");
    summary_status.set_halign(Align::Start);
    summary_status.set_wrap(true);
    summary_box.append(&summary_status);

    let summary_content = GtkBox::new(Orientation::Vertical, 8);
    summary_box.append(&summary_content);

    let summary_scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .vexpand(true)
        .child(&summary_box)
        .build();
    stack.add_named(&summary_scroll, Some("summary"));
    stack.set_visible_child_name("webview");
    root.append(&stack);

    {
        let st = stack.clone();
        let b1 = btn_webview.clone();
        let b2 = btn_summary.clone();
        btn_webview.connect_clicked(move |_| {
            st.set_visible_child_name("webview");
            b1.add_css_class("active");
            b2.remove_css_class("active");
        });
    }
    {
        let st = stack.clone();
        let b1 = btn_webview.clone();
        let b2 = btn_summary.clone();
        btn_summary.connect_clicked(move |_| {
            st.set_visible_child_name("summary");
            b2.add_css_class("active");
            b1.remove_css_class("active");
        });
    }
    {
        let wv_b = wv.clone();
        let url_b = profile_url.clone();
        let st = stack.clone();
        let b1 = btn_webview.clone();
        let b2 = btn_summary.clone();
        btn_back_profile.connect_clicked(move |_| {
            st.set_visible_child_name("webview");
            b1.add_css_class("active");
            b2.remove_css_class("active");
            wv_b.load_uri(&url_b);
        });
    }
    {
        let wv_r = wv.clone();
        btn_reload.connect_clicked(move |_| {
            wv_r.reload();
        });
    }
    {
        let url_ext = profile_url.clone();
        btn_browser.connect_clicked(move |_| {
            let _ = open_external_url(&url_ext);
        });
    }

    // Fetch public profile summary in background (zero cookies)
    let (tx, rx) = async_channel::bounded::<Result<PublicProfilePreview, String>>(1);
    let uname = clean.clone();
    tokio_rt.spawn(async move {
        let res = fetch_public_profile_preview(&uname, proxy.as_ref(), lang).await;
        let _ = tx.send(res).await;
    });
    glib::MainContext::default().spawn_local(async move {
        match rx.recv().await {
            Ok(Ok(preview)) => {
                summary_status.set_visible(false);
                let header = if let Some(name) = preview.full_name.as_deref() {
                    format!("{name} (@{})", preview.username)
                } else {
                    format!("@{}", preview.username)
                };
                let title_lbl = Label::new(Some(&header));
                title_lbl.add_css_class("if-drawer-title");
                title_lbl.set_halign(Align::Start);
                title_lbl.set_wrap(true);
                summary_content.append(&title_lbl);

                let mut meta_parts = Vec::new();
                if let Some(f) = preview.followers_text.as_deref() {
                    meta_parts.push(format!(
                        "{f} {}",
                        i18n::tr(lang, "seguidores", "followers")
                    ));
                }
                if let Some(g) = preview.following_text.as_deref() {
                    meta_parts.push(format!(
                        "{g} {}",
                        i18n::tr(lang, "seguindo", "following")
                    ));
                }
                if let Some(p) = preview.posts_text.as_deref() {
                    meta_parts.push(format!(
                        "{p} {}",
                        i18n::tr(lang, "publicações", "posts")
                    ));
                }
                if let Some(priv_flag) = preview.is_private {
                    meta_parts.push(if priv_flag {
                        i18n::tr(lang, "Conta privada", "Private account").to_owned()
                    } else {
                        i18n::tr(lang, "Conta pública", "Public account").to_owned()
                    });
                }
                if !meta_parts.is_empty() {
                    let meta_lbl = Label::new(Some(&meta_parts.join("  ·  ")));
                    meta_lbl.add_css_class("if-card-title");
                    meta_lbl.set_halign(Align::Start);
                    meta_lbl.set_wrap(true);
                    summary_content.append(&meta_lbl);
                }
                if let Some(bio) = preview.biography.as_deref() {
                    let bio_lbl = Label::new(Some(bio));
                    bio_lbl.set_halign(Align::Start);
                    bio_lbl.set_wrap(true);
                    bio_lbl.set_selectable(true);
                    summary_content.append(&bio_lbl);
                }
                if let Some(note) = preview.note.as_deref() {
                    let note_lbl = Label::new(Some(note));
                    note_lbl.add_css_class("if-muted-label");
                    note_lbl.set_halign(Align::Start);
                    note_lbl.set_wrap(true);
                    summary_content.append(&note_lbl);
                }
                if !preview.posts.is_empty() {
                    let posts_hdr = Label::new(Some(i18n::tr(
                        lang,
                        "Publicações públicas recentes:",
                        "Recent public posts:",
                    )));
                    posts_hdr.add_css_class("if-card-title");
                    posts_hdr.set_halign(Align::Start);
                    posts_hdr.set_margin_top(8);
                    summary_content.append(&posts_hdr);

                    for post in preview.posts {
                        let row = GtkBox::new(Orientation::Horizontal, 8);
                        row.add_css_class("if-list-row");
                        let text = post
                            .caption
                            .as_deref()
                            .unwrap_or(&post.shortcode);
                        let prefix = if post.is_video { "[Video] " } else { "[Post] " };
                        let lbl = Label::new(Some(&format!("{prefix}{text}")));
                        lbl.set_hexpand(true);
                        lbl.set_halign(Align::Start);
                        lbl.set_wrap(true);
                        let open_btn = Button::with_label(i18n::tr(lang, "Abrir", "Open"));
                        open_btn.add_css_class("if-btn-secondary");
                        let post_url = post.post_url.clone();
                        open_btn.connect_clicked(move |_| {
                            let _ = open_external_url(&post_url);
                        });
                        row.append(&lbl);
                        row.append(&open_btn);
                        summary_content.append(&row);
                    }
                }
            }
            Ok(Err(err)) => {
                summary_status.set_text(&err);
            }
            Err(_) => {}
        }
    });

    win.set_child(Some(&root));
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::block_checker::parse_public_og_profile;

    #[test]
    fn parse_public_og_profile_distinguishes_existing_from_deleted() {
        let active_html = r#"<html><head><meta property="og:title" content="Instagram (&#064;instagram) &#x2022; Instagram photos and videos" /><meta property="og:description" content="684M Followers, 181 Following, 8,663 Posts" /></head></html>"#;
        let parsed = parse_public_og_profile(
            active_html,
            "instagram",
            crate::core::config::Language::PtBr,
        );
        assert!(matches!(
            parsed,
            PublicProfileProbe::Exists {
                og_title,
                og_description: Some(_),
            } if og_title.contains("(@instagram)")
        ));

        let missing_html = r#"<html><head><title>Instagram</title></head><body></body></html>"#;
        assert_eq!(
            parse_public_og_profile(
                missing_html,
                "ghost_user_999",
                crate::core::config::Language::PtBr
            ),
            PublicProfileProbe::NotFound
        );
    }

    #[test]
    fn evaluate_block_verdict_covers_blocked_deleted_and_active_cases() {
        let missing_auth = AuthProfileProbe {
            username: "fulano".to_owned(),
            found: false,
            status: 404,
            has_blocked_viewer: false,
            blocked_by_viewer: false,
            is_private: false,
            full_name: None,
            followers_count: None,
            posts_count: None,
            error: None,
        };

        let lang = crate::core::config::Language::PtBr;
        let (t1, _, alert1) = evaluate_block_verdict(
            &missing_auth,
            &PublicProfileProbe::Exists {
                og_title: "Fulano (@fulano) • Instagram photos and videos".to_owned(),
                og_description: Some("100 Followers".to_owned()),
            },
            lang,
        );
        assert!(t1.contains("bloqueado"));
        assert!(alert1);

        let (t2, _, alert2) =
            evaluate_block_verdict(&missing_auth, &PublicProfileProbe::NotFound, lang);
        assert!(t2.contains("apagou") || t2.contains("desativou"));
        assert!(!alert2);

        let active_auth = AuthProfileProbe {
            found: true,
            status: 200,
            full_name: Some("Fulano".to_owned()),
            followers_count: Some(500),
            posts_count: Some(12),
            ..missing_auth
        };
        let (t3, d3, alert3) =
            evaluate_block_verdict(&active_auth, &PublicProfileProbe::Skipped, lang);
        assert!(t3.contains("ativo") && t3.contains("não bloqueou"));
        assert!(d3.contains("500 seguidores"));
        assert!(!alert3);
    }

    #[test]
    fn unfollow_run_state_throttles_cooldown_writes_and_resets_cleanly() {
        let mut st = UnfollowRunState::default();
        let rid1 = st.begin_run("primary".to_owned(), UnfollowSpeedProfile::Balanced, false);
        assert_eq!(rid1, "uf_batch_1");
        assert!(st.is_active);

        // First cooldown tick writes
        assert!(st.should_persist_cooldown(1_700_000_300, Some("HTTP 429")));
        // Subsequent 1s jitter ticks within +/- 5s with same error are suppressed
        assert!(!st.should_persist_cooldown(1_700_000_301, Some("HTTP 429")));
        assert!(!st.should_persist_cooldown(1_700_000_296, Some("HTTP 429")));
        // Shift > 5s writes again
        assert!(st.should_persist_cooldown(1_700_000_900, Some("HTTP 429")));
        // Error detail change writes even with same until
        assert!(st.should_persist_cooldown(1_700_000_900, None));
        assert!(!st.should_persist_cooldown(1_700_000_902, None));

        assert!(st.clear_persisted_cooldown_cache());
        assert!(!st.clear_persisted_cooldown_cache());

        // Clearing active resets run metadata and cooldown cache
        assert!(st.should_persist_cooldown(1_700_001_000, Some("429")));
        st.clear_active();
        assert!(!st.is_active);
        assert!(st.active_run_id.is_none());
        assert!(!st.clear_persisted_cooldown_cache());
    }
}
