//! Native GTK4 modal overlay viewer for Instagram Direct "View Once" media.
//!
//! Mounted on the top-level `gtk4::Overlay` in `window.rs` so rendering local
//! archived photos and videos is completely immune to Instagram Web CSP and CORS.
//! Supports carousel navigation, native `gtk4::Picture` with `image`/`resvg`
//! decode fallbacks, native `gtk4::Video` (`MediaFile`) playback with automatic
//! stop-on-hide/switch and external player fallback, loading state, withheld
//! state with explicit on-demand mobile API fallback, and clear error notices.

use crate::core::config::Language;
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use chrono::{DateTime, Local, Utc};
use gdk4::MemoryFormat;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, ContentFit, EventControllerKey, GestureClick, Label, MediaFile,
    MediaStream, Orientation, Picture, Separator, Spinner, Stack, ToggleButton, Video,
};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A locally archived View-Once photo or video ready for display in [`ViewOnceViewer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewOnceDisplayItem {
    pub capture_id: String,
    pub thread_id: String,
    pub sender: String,
    pub media_type: String,
    pub view_mode: String,
    pub local_path: PathBuf,
    pub captured_at: i64,
}

impl ViewOnceDisplayItem {
    pub fn is_video(&self) -> bool {
        is_video_media(&self.media_type, &self.local_path)
    }
}

/// Context carried when the user may trigger an explicit on-demand mobile API fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileFallbackContext {
    pub thread_id: String,
    pub thread_aliases: Vec<String>,
    pub peer_hints: Vec<String>,
    pub message_id: Option<String>,
    pub sender: Option<String>,
}

type MobileFallbackCallback = Rc<RefCell<Option<Box<dyn Fn(MobileFallbackContext)>>>>;

#[derive(Clone)]
pub struct ViewOnceViewer {
    backdrop: GtkBox,
    card: GtkBox,
    body_stack: Stack,
    sender_label: Label,
    media_badge: Label,
    mode_badge: Label,
    time_label: Label,
    open_folder_btn: Button,
    open_external_btn: Button,
    picture: Picture,
    video_widget: Video,
    video_error_banner: GtkBox,
    video_error_label: Label,
    spinner: Spinner,
    loading_label: Label,
    empty_title: Label,
    empty_message: Label,
    empty_mobile_btn: Button,
    error_title: Label,
    error_message: Label,
    error_mobile_btn: Button,
    footer_bar: GtkBox,
    prev_btn: Button,
    counter_label: Label,
    next_btn: Button,
    loop_toggle: ToggleButton,
    footer_mobile_btn: Button,
    items: Rc<RefCell<Vec<ViewOnceDisplayItem>>>,
    current_index: Rc<Cell<usize>>,
    active_media_file: Rc<RefCell<Option<MediaFile>>>,
    mobile_ctx: Rc<RefCell<Option<MobileFallbackContext>>>,
    on_mobile_fallback: MobileFallbackCallback,
    action_tx: async_channel::Sender<UiAction>,
    request_gen: Rc<Cell<u64>>,
    lang: Language,
}

impl ViewOnceViewer {
    pub fn build(action_tx: async_channel::Sender<UiAction>, lang: Language) -> Self {
        let backdrop = GtkBox::new(Orientation::Vertical, 0);
        backdrop.add_css_class("if-modal-backdrop");
        backdrop.add_css_class("if-vo-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        backdrop.set_halign(Align::Fill);
        backdrop.set_valign(Align::Fill);
        backdrop.set_visible(false);
        backdrop.set_focusable(true);

        let card = GtkBox::new(Orientation::Vertical, 12);
        card.add_css_class("if-palette-card");
        card.add_css_class("if-vo-card");
        card.set_halign(Align::Center);
        card.set_valign(Align::Center);
        card.set_hexpand(true);
        card.set_vexpand(true);
        card.set_margin_top(28);
        card.set_margin_bottom(28);
        card.set_margin_start(36);
        card.set_margin_end(36);
        card.set_size_request(620, 460);

        // ── Header Bar ──────────────────────────────────────────────────────
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.set_valign(Align::Center);

        let meta_box = GtkBox::new(Orientation::Horizontal, 8);
        meta_box.set_hexpand(true);
        meta_box.set_halign(Align::Start);
        meta_box.set_valign(Align::Center);

        let sender_label = Label::new(Some(tr(lang, "Visualização Única", "View Once")));
        sender_label.add_css_class("if-drawer-title");
        sender_label.set_halign(Align::Start);
        sender_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        meta_box.append(&sender_label);

        let media_badge = Label::new(Some(tr(lang, "View Once", "View Once")));
        media_badge.add_css_class("if-pill-accent");
        media_badge.set_visible(false);
        meta_box.append(&media_badge);

        let mode_badge = Label::new(None);
        mode_badge.add_css_class("if-kbd-hint");
        mode_badge.set_visible(false);
        meta_box.append(&mode_badge);

        let time_label = Label::new(None);
        time_label.add_css_class("if-muted-label");
        time_label.set_visible(false);
        meta_box.append(&time_label);

        header.append(&meta_box);

        let open_folder_btn = Button::with_label(tr(lang, "Abrir pasta", "Open folder"));
        open_folder_btn.add_css_class("if-secondary-btn");
        open_folder_btn.set_visible(false);
        header.append(&open_folder_btn);

        let open_external_btn = Button::with_label(tr(lang, "Abrir externo", "Open externally"));
        open_external_btn.add_css_class("if-secondary-btn");
        open_external_btn.set_visible(false);
        header.append(&open_external_btn);

        let close_btn = Button::with_label(tr(lang, "Fechar", "Close"));
        close_btn.add_css_class("if-secondary-btn");
        close_btn.set_tooltip_text(Some(tr(
            lang,
            "Fechar visualizador (Esc)",
            "Close viewer (Esc)",
        )));
        header.append(&close_btn);

        card.append(&header);
        card.append(&Separator::new(Orientation::Horizontal));

        // ── Body Stack (loading | image | video | empty | error) ───────────
        let body_stack = Stack::new();
        body_stack.set_hexpand(true);
        body_stack.set_vexpand(true);
        body_stack.set_size_request(560, 340);

        // 1) Loading page
        let loading_box = GtkBox::new(Orientation::Vertical, 14);
        loading_box.set_halign(Align::Center);
        loading_box.set_valign(Align::Center);
        loading_box.set_hexpand(true);
        loading_box.set_vexpand(true);
        let spinner = Spinner::new();
        spinner.set_size_request(36, 36);
        let loading_label = Label::new(Some(tr(
            lang,
            "Carregando mídia temporária...",
            "Loading temporary media...",
        )));
        loading_label.add_css_class("if-section-title");
        loading_label.set_wrap(true);
        loading_label.set_justify(gtk4::Justification::Center);
        loading_box.append(&spinner);
        loading_box.append(&loading_label);
        body_stack.add_named(&loading_box, Some("loading"));

        // 2) Image page
        let image_box = GtkBox::new(Orientation::Vertical, 0);
        image_box.add_css_class("if-vo-stage");
        image_box.set_hexpand(true);
        image_box.set_vexpand(true);
        let picture = Picture::new();
        picture.set_content_fit(ContentFit::Contain);
        picture.set_can_shrink(true);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        image_box.append(&picture);
        body_stack.add_named(&image_box, Some("image"));

        // 3) Video page
        let video_box = GtkBox::new(Orientation::Vertical, 8);
        video_box.add_css_class("if-vo-stage");
        video_box.set_hexpand(true);
        video_box.set_vexpand(true);

        let video_widget = Video::new();
        video_widget.set_autoplay(true);
        video_widget.set_loop(false);
        video_widget.set_hexpand(true);
        video_widget.set_vexpand(true);
        video_box.append(&video_widget);

        let video_error_banner = GtkBox::new(Orientation::Horizontal, 10);
        video_error_banner.add_css_class("if-card");
        video_error_banner.set_valign(Align::Center);
        video_error_banner.set_visible(false);

        let video_error_label = Label::new(Some(tr(
            lang,
            "Não foi possível reproduzir este vídeo internamente. Abra no player do sistema.",
            "Could not play this video internally. Open it in the system player.",
        )));
        video_error_label.add_css_class("if-error-label");
        video_error_label.set_wrap(true);
        video_error_label.set_hexpand(true);
        video_error_label.set_halign(Align::Start);
        video_error_banner.append(&video_error_label);

        let video_ext_btn = Button::with_label(tr(
            lang,
            "Abrir no player do sistema",
            "Open in system player",
        ));
        video_ext_btn.add_css_class("if-primary-btn");
        video_error_banner.append(&video_ext_btn);

        video_box.append(&video_error_banner);
        body_stack.add_named(&video_box, Some("video"));

        // 4) Empty / Withheld page
        let empty_box = GtkBox::new(Orientation::Vertical, 12);
        empty_box.set_halign(Align::Center);
        empty_box.set_valign(Align::Center);
        empty_box.set_hexpand(true);
        empty_box.set_vexpand(true);
        empty_box.set_margin_start(32);
        empty_box.set_margin_end(32);

        let empty_title = Label::new(Some(tr(
            lang,
            "Mídia indisponível na sessão web",
            "Media unavailable in the web session",
        )));
        empty_title.add_css_class("if-drawer-title");
        empty_title.set_wrap(true);
        empty_title.set_justify(gtk4::Justification::Center);

        let empty_message = Label::new(None);
        empty_message.add_css_class("if-muted-label");
        empty_message.set_wrap(true);
        empty_message.set_max_width_chars(62);
        empty_message.set_justify(gtk4::Justification::Center);

        let empty_actions = GtkBox::new(Orientation::Horizontal, 8);
        empty_actions.set_halign(Align::Center);
        let empty_mobile_btn = Button::with_label(tr(
            lang,
            "Buscar via API móvel",
            "Fetch via mobile API",
        ));
        empty_mobile_btn.add_css_class("if-primary-btn");
        empty_mobile_btn.set_visible(false);
        let empty_close_btn = Button::with_label(tr(lang, "Fechar", "Close"));
        empty_close_btn.add_css_class("if-secondary-btn");
        empty_actions.append(&empty_mobile_btn);
        empty_actions.append(&empty_close_btn);

        empty_box.append(&empty_title);
        empty_box.append(&empty_message);
        empty_box.append(&empty_actions);
        body_stack.add_named(&empty_box, Some("empty"));

        // 5) Error page
        let error_box = GtkBox::new(Orientation::Vertical, 12);
        error_box.set_halign(Align::Center);
        error_box.set_valign(Align::Center);
        error_box.set_hexpand(true);
        error_box.set_vexpand(true);
        error_box.set_margin_start(32);
        error_box.set_margin_end(32);

        let error_title = Label::new(Some(tr(
            lang,
            "Não foi possível abrir esta mídia",
            "Could not open this media",
        )));
        error_title.add_css_class("if-error-label");
        error_title.set_wrap(true);
        error_title.set_justify(gtk4::Justification::Center);

        let error_message = Label::new(None);
        error_message.add_css_class("if-muted-label");
        error_message.set_wrap(true);
        error_message.set_max_width_chars(62);
        error_message.set_justify(gtk4::Justification::Center);

        let error_actions = GtkBox::new(Orientation::Horizontal, 8);
        error_actions.set_halign(Align::Center);
        let error_mobile_btn = Button::with_label(tr(
            lang,
            "Buscar via API móvel",
            "Fetch via mobile API",
        ));
        error_mobile_btn.add_css_class("if-primary-btn");
        error_mobile_btn.set_visible(false);
        let error_close_btn = Button::with_label(tr(lang, "Fechar", "Close"));
        error_close_btn.add_css_class("if-secondary-btn");
        error_actions.append(&error_mobile_btn);
        error_actions.append(&error_close_btn);

        error_box.append(&error_title);
        error_box.append(&error_message);
        error_box.append(&error_actions);
        body_stack.add_named(&error_box, Some("error"));

        card.append(&body_stack);

        // ── Footer / Carousel & Playback Controls ───────────────────────────
        let footer_bar = GtkBox::new(Orientation::Horizontal, 8);
        footer_bar.set_valign(Align::Center);
        footer_bar.set_visible(false);

        let prev_btn = Button::with_label(tr(lang, "← Anterior", "← Previous"));
        prev_btn.add_css_class("if-secondary-btn");
        footer_bar.append(&prev_btn);

        let counter_label = Label::new(Some("1 / 1"));
        counter_label.add_css_class("if-muted-label");
        footer_bar.append(&counter_label);

        let next_btn = Button::with_label(tr(lang, "Próxima →", "Next →"));
        next_btn.add_css_class("if-secondary-btn");
        footer_bar.append(&next_btn);

        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        footer_bar.append(&spacer);

        let loop_toggle = ToggleButton::with_label(tr(lang, "Repetir vídeo", "Loop video"));
        loop_toggle.add_css_class("if-secondary-btn");
        loop_toggle.set_visible(false);
        footer_bar.append(&loop_toggle);

        let footer_mobile_btn = Button::with_label(tr(
            lang,
            "Buscar via API móvel",
            "Fetch via mobile API",
        ));
        footer_mobile_btn.add_css_class("if-secondary-btn");
        footer_mobile_btn.set_tooltip_text(Some(tr(
            lang,
            "Buscar mídias temporárias ainda não visualizadas via API móvel (sob demanda)",
            "Fetch view-once media not yet seen through the mobile API (on demand)",
        )));
        footer_mobile_btn.set_visible(false);
        footer_bar.append(&footer_mobile_btn);

        card.append(&footer_bar);
        backdrop.append(&card);

        let viewer = Self {
            backdrop: backdrop.clone(),
            card: card.clone(),
            body_stack,
            sender_label,
            media_badge,
            mode_badge,
            time_label,
            open_folder_btn: open_folder_btn.clone(),
            open_external_btn: open_external_btn.clone(),
            picture,
            video_widget: video_widget.clone(),
            video_error_banner,
            video_error_label,
            spinner,
            loading_label,
            empty_title,
            empty_message,
            empty_mobile_btn: empty_mobile_btn.clone(),
            error_title,
            error_message,
            error_mobile_btn: error_mobile_btn.clone(),
            footer_bar,
            prev_btn: prev_btn.clone(),
            counter_label,
            next_btn: next_btn.clone(),
            loop_toggle: loop_toggle.clone(),
            footer_mobile_btn: footer_mobile_btn.clone(),
            items: Rc::new(RefCell::new(Vec::new())),
            current_index: Rc::new(Cell::new(0)),
            active_media_file: Rc::new(RefCell::new(None)),
            mobile_ctx: Rc::new(RefCell::new(None)),
            on_mobile_fallback: Rc::new(RefCell::new(None)),
            action_tx,
            request_gen: Rc::new(Cell::new(0)),
            lang,
        };

        // Close buttons
        {
            let v = viewer.clone();
            close_btn.connect_clicked(move |_| v.hide());
        }
        {
            let v = viewer.clone();
            empty_close_btn.connect_clicked(move |_| v.hide());
        }
        {
            let v = viewer.clone();
            error_close_btn.connect_clicked(move |_| v.hide());
        }

        // Carousel navigation
        {
            let v = viewer.clone();
            prev_btn.connect_clicked(move |_| v.step(-1));
        }
        {
            let v = viewer.clone();
            next_btn.connect_clicked(move |_| v.step(1));
        }

        // Loop toggle for video playback
        {
            let v = viewer.clone();
            loop_toggle.connect_toggled(move |btn| {
                let looping = btn.is_active();
                v.video_widget.set_loop(looping);
                if let Some(mf) = v.active_media_file.borrow().as_ref() {
                    mf.set_loop(looping);
                }
            });
        }

        // Open folder / Open external / Video system player fallback
        {
            let v = viewer.clone();
            open_folder_btn.connect_clicked(move |_| {
                if let Some(item) = v.current_item() {
                    let folder = item
                        .local_path
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or(item.local_path);
                    let _ = v.action_tx.try_send(UiAction::OpenFolder(folder));
                }
            });
        }
        {
            let v = viewer.clone();
            open_external_btn.connect_clicked(move |_| {
                if let Some(item) = v.current_item() {
                    let _ = v.action_tx.try_send(UiAction::OpenFile(item.local_path));
                }
            });
        }
        {
            let v = viewer.clone();
            video_ext_btn.connect_clicked(move |_| {
                if let Some(item) = v.current_item() {
                    v.stop_video();
                    let _ = v.action_tx.try_send(UiAction::OpenFile(item.local_path));
                }
            });
        }

        // On-demand Mobile API fallback buttons
        let wire_mobile_btn = |btn: &Button| {
            let v = viewer.clone();
            btn.connect_clicked(move |_| v.trigger_mobile_fallback());
        };
        wire_mobile_btn(&empty_mobile_btn);
        wire_mobile_btn(&error_mobile_btn);
        wire_mobile_btn(&footer_mobile_btn);

        // Keyboard controller: Esc closes, Left/Right navigates carousel
        let key_ctrl = EventControllerKey::new();
        {
            let v = viewer.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| match key {
                gdk4::Key::Escape => {
                    v.hide();
                    glib::Propagation::Stop
                }
                gdk4::Key::Left => {
                    v.step(-1);
                    glib::Propagation::Stop
                }
                gdk4::Key::Right => {
                    v.step(1);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            });
        }
        backdrop.add_controller(key_ctrl);

        // Backdrop click outside card closes modal
        let click_ctrl = GestureClick::new();
        {
            let v = viewer.clone();
            click_ctrl.connect_released(move |_, _, x, y| {
                if let Some(bounds) = v.card.compute_bounds(&v.backdrop) {
                    let pt = gtk4::graphene::Point::new(x as f32, y as f32);
                    if !bounds.contains_point(&pt) {
                        v.hide();
                    }
                }
            });
        }
        backdrop.add_controller(click_ctrl);

        viewer
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.backdrop.clone().upcast()
    }

    pub fn is_visible(&self) -> bool {
        self.backdrop.is_visible()
    }

    /// Registers the handler invoked when the user clicks "Buscar via API móvel".
    pub fn set_on_mobile_fallback<F: Fn(MobileFallbackContext) + 'static>(&self, cb: F) {
        *self.on_mobile_fallback.borrow_mut() = Some(Box::new(cb));
    }

    /// Starts a new async viewer request, showing the loading spinner and returning
    /// a monotonic generation token to guard against stale async completions.
    pub fn begin_request(&self, status: &str) -> u64 {
        let next = self.request_gen.get().wrapping_add(1);
        self.request_gen.set(next);
        self.show_loading(status);
        next
    }

    /// Returns `true` when `token` matches the latest active request and the viewer is open.
    pub fn is_request_current(&self, token: u64) -> bool {
        self.request_gen.get() == token && self.is_visible()
    }

    /// Displays the loading spinner state.
    pub fn show_loading(&self, status: &str) {
        self.stop_video();
        self.picture.set_paintable(None::<&gdk4::Paintable>);
        self.items.borrow_mut().clear();
        self.current_index.set(0);
        *self.mobile_ctx.borrow_mut() = None;

        self.sender_label
            .set_text(tr(self.lang, "Visualização Única", "View Once"));
        self.media_badge.set_visible(false);
        self.mode_badge.set_visible(false);
        self.time_label.set_visible(false);
        self.open_folder_btn.set_visible(false);
        self.open_external_btn.set_visible(false);
        self.footer_bar.set_visible(false);
        self.empty_mobile_btn.set_visible(false);
        self.error_mobile_btn.set_visible(false);

        self.loading_label.set_text(status);
        self.spinner.set_spinning(true);
        self.body_stack.set_visible_child_name("loading");
        self.backdrop.set_visible(true);
        self.backdrop.grab_focus();
    }

    /// Displays one or more archived View-Once items in carousel mode.
    pub fn show_items(
        &self,
        items: Vec<ViewOnceDisplayItem>,
        initial_index: usize,
        fallback_ctx: Option<MobileFallbackContext>,
    ) {
        if items.is_empty() {
            self.show_withheld(
                tr(
                    self.lang,
                    "Nenhuma mídia temporária encontrada",
                    "No temporary media found",
                ),
                tr(
                    self.lang,
                    "Nenhuma mídia de visualização única disponível para esta conversa.",
                    "No view-once media available for this conversation.",
                ),
                fallback_ctx,
            );
            return;
        }

        self.spinner.set_spinning(false);
        let idx = initial_index.min(items.len() - 1);
        *self.items.borrow_mut() = items;
        self.current_index.set(idx);
        *self.mobile_ctx.borrow_mut() = fallback_ctx;

        self.render_current_item();
        self.backdrop.set_visible(true);
        self.backdrop.grab_focus();
    }

    /// Displays the withheld / empty state with an optional on-demand mobile API button.
    pub fn show_withheld(
        &self,
        title: &str,
        message: &str,
        fallback_ctx: Option<MobileFallbackContext>,
    ) {
        self.stop_video();
        self.spinner.set_spinning(false);
        self.picture.set_paintable(None::<&gdk4::Paintable>);
        self.items.borrow_mut().clear();
        self.current_index.set(0);

        let has_mobile = fallback_ctx.is_some();
        *self.mobile_ctx.borrow_mut() = fallback_ctx;

        self.sender_label
            .set_text(tr(self.lang, "Visualização Única", "View Once"));
        self.media_badge.set_visible(false);
        self.mode_badge.set_visible(false);
        self.time_label.set_visible(false);
        self.open_folder_btn.set_visible(false);
        self.open_external_btn.set_visible(false);
        self.footer_bar.set_visible(false);

        self.empty_title.set_text(title);
        self.empty_message.set_text(message);
        self.empty_mobile_btn.set_visible(has_mobile);

        self.body_stack.set_visible_child_name("empty");
        self.backdrop.set_visible(true);
        self.backdrop.grab_focus();
    }

    /// Displays an error notice (expired, circuit breaker, or decode failure).
    pub fn show_error(
        &self,
        title: &str,
        message: &str,
        fallback_ctx: Option<MobileFallbackContext>,
    ) {
        self.stop_video();
        self.spinner.set_spinning(false);
        self.picture.set_paintable(None::<&gdk4::Paintable>);
        self.items.borrow_mut().clear();
        self.current_index.set(0);

        let has_mobile = fallback_ctx.is_some();
        *self.mobile_ctx.borrow_mut() = fallback_ctx;

        self.sender_label
            .set_text(tr(self.lang, "Visualização Única", "View Once"));
        self.media_badge.set_visible(false);
        self.mode_badge.set_visible(false);
        self.time_label.set_visible(false);
        self.open_folder_btn.set_visible(false);
        self.open_external_btn.set_visible(false);
        self.footer_bar.set_visible(false);

        self.error_title.set_text(title);
        self.error_message.set_text(message);
        self.error_mobile_btn.set_visible(has_mobile);

        self.body_stack.set_visible_child_name("error");
        self.backdrop.set_visible(true);
        self.backdrop.grab_focus();
    }

    /// Immediately stops playback, invalidates pending async loads, and hides the viewer.
    pub fn hide(&self) {
        self.request_gen
            .set(self.request_gen.get().wrapping_add(1));
        self.stop_video();
        self.spinner.set_spinning(false);
        self.picture.set_paintable(None::<&gdk4::Paintable>);
        self.backdrop.set_visible(false);
    }

    fn current_item(&self) -> Option<ViewOnceDisplayItem> {
        let items = self.items.borrow();
        items.get(self.current_index.get()).cloned()
    }

    fn step(&self, delta: isize) {
        let len = self.items.borrow().len();
        if len <= 1 {
            return;
        }
        let cur = self.current_index.get() as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.current_index.set(next);
        self.render_current_item();
    }

    fn trigger_mobile_fallback(&self) {
        let ctx = self.mobile_ctx.borrow().clone();
        let Some(ctx) = ctx else {
            return;
        };
        let cb_slot = self.on_mobile_fallback.borrow();
        if let Some(cb) = cb_slot.as_ref() {
            cb(ctx);
        }
    }

    fn stop_video(&self) {
        if let Some(mf) = self.active_media_file.borrow_mut().take() {
            mf.set_playing(false);
            mf.clear();
        }
        self.video_widget.set_media_stream(None::<&MediaStream>);
        self.video_error_banner.set_visible(false);
    }

    fn render_current_item(&self) {
        self.stop_video();
        self.picture.set_paintable(None::<&gdk4::Paintable>);

        let (item_opt, total, idx) = {
            let items = self.items.borrow();
            let total = items.len();
            let idx = self.current_index.get().min(total.saturating_sub(1));
            (items.get(idx).cloned(), total, idx)
        };

        let Some(item) = item_opt else {
            return;
        };

        let is_video = item.is_video();
        self.sender_label
            .set_text(&format_sender_handle(self.lang, &item.sender));

        self.media_badge.set_text(if is_video {
            tr(self.lang, "View Once · Vídeo", "View Once · Video")
        } else {
            tr(self.lang, "View Once · Foto", "View Once · Photo")
        });
        self.media_badge.set_visible(true);

        let mode_label = format_view_mode_badge(self.lang, &item.view_mode);
        self.mode_badge.set_text(mode_label);
        self.mode_badge.set_visible(true);

        if item.captured_at > 0 {
            self.time_label
                .set_text(&format_timestamp(self.lang, item.captured_at));
            self.time_label.set_visible(true);
        } else {
            self.time_label.set_visible(false);
        }

        let exists = item.local_path.is_file();
        self.open_folder_btn.set_visible(exists);
        self.open_external_btn.set_visible(exists);

        // Footer bar: carousel + loop toggle + optional mobile fetch
        let has_mobile = self.mobile_ctx.borrow().is_some();
        let multi = total > 1;
        self.prev_btn.set_visible(multi);
        self.next_btn.set_visible(multi);
        self.counter_label.set_visible(multi);
        if multi {
            self.counter_label
                .set_text(&format!("{} / {}", idx + 1, total));
        }
        self.loop_toggle.set_visible(is_video);
        self.footer_mobile_btn.set_visible(has_mobile);
        self.footer_bar
            .set_visible(multi || is_video || has_mobile);

        if !exists {
            self.error_title.set_text(tr(
                self.lang,
                "Arquivo local não encontrado no Cofre",
                "Local file not found in the Vault",
            ));
            self.error_message.set_text(&format!(
                "{} {}",
                tr(
                    self.lang,
                    "O arquivo foi removido ou movido do disco:",
                    "The file was removed or moved from disk:",
                ),
                item.local_path.display()
            ));
            self.error_mobile_btn.set_visible(has_mobile);
            self.body_stack.set_visible_child_name("error");
            return;
        }

        if is_video {
            let gfile = gio::File::for_path(&item.local_path);
            let media_file = MediaFile::for_file(&gfile);
            let looping = self.loop_toggle.is_active();
            media_file.set_loop(looping);
            self.video_widget.set_loop(looping);
            self.video_widget.set_autoplay(true);
            self.video_widget.set_media_stream(Some(&media_file));

            let banner = self.video_error_banner.clone();
            let err_lbl = self.video_error_label.clone();
            let active_ref = self.active_media_file.clone();
            let lang = self.lang;
            media_file.connect_error_notify(move |mf| {
                let is_current = active_ref.borrow().as_ref().is_some_and(|cur| cur == mf);
                if !is_current {
                    return;
                }
                if let Some(err) = mf.error() {
                    err_lbl.set_text(&format!(
                        "{} ({err})",
                        tr(
                            lang,
                            "Falha na reprodução interna. Use o player do sistema.",
                            "Internal playback failed. Use the system player.",
                        )
                    ));
                    banner.set_visible(true);
                }
            });

            *self.active_media_file.borrow_mut() = Some(media_file.clone());

            if let Some(err) = media_file.error() {
                self.video_error_label.set_text(&format!(
                    "{} ({err})",
                    tr(
                        self.lang,
                        "Falha na reprodução interna. Use o player do sistema.",
                        "Internal playback failed. Use the system player.",
                    )
                ));
                self.video_error_banner.set_visible(true);
            } else {
                self.video_error_banner.set_visible(false);
                media_file.play();
            }

            self.body_stack.set_visible_child_name("video");
        } else {
            let lang = self.lang;
            match load_image_texture(&item.local_path, lang) {
                Ok(tex) => {
                    self.picture.set_paintable(Some(&tex));
                    self.body_stack.set_visible_child_name("image");
                }
                Err(err) => {
                    self.error_title.set_text(tr(
                        self.lang,
                        "Falha ao decodificar imagem",
                        "Failed to decode image",
                    ));
                    self.error_message.set_text(&format!(
                        "{} ({err})",
                        tr(
                            self.lang,
                            "Não foi possível exibir a imagem internamente. Use \"Abrir externo\".",
                            "Could not display the image internally. Use \"Open externally\".",
                        )
                    ));
                    self.error_mobile_btn.set_visible(false);
                    self.body_stack.set_visible_child_name("error");
                }
            }
        }
    }
}

/// Loads an image file into a `gdk4::Texture` with `image` crate and `resvg` fallbacks.
fn load_image_texture(path: &Path, lang: Language) -> Result<gdk4::Texture, String> {
    let gfile = gio::File::for_path(path);
    if let Ok(tex) = gdk4::Texture::from_file(&gfile) {
        return Ok(tex);
    }

    // Fallback 1: `image` crate (handles WebP/JPEG/PNG even if GdkPixbuf lacks a loader)
    if let Ok(reader) = image::ImageReader::open(path)
        && let Ok(guessed) = reader.with_guessed_format()
        && let Ok(decoded) = guessed.decode()
    {
        let rgba = decoded.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w > 0 && h > 0 {
            let bytes = glib::Bytes::from_owned(rgba.into_raw());
            let stride = (w as usize) * 4;
            let mem = gdk4::MemoryTexture::new(
                w as i32,
                h as i32,
                MemoryFormat::R8g8b8a8,
                &bytes,
                stride,
            );
            return Ok(mem.upcast());
        }
    }

    // Fallback 2: SVG rasterization via `resvg` (ensures `--demo` SVG items render cleanly)
    if let Ok(raw) = std::fs::read(path)
        && is_likely_svg(path, &raw)
    {
        return render_svg_texture(&raw, lang);
    }

    Err(tr(
        lang,
        "formato de imagem não suportado",
        "unsupported image format",
    )
    .to_owned())
}

fn render_svg_texture(raw: &[u8], lang: Language) -> Result<gdk4::Texture, String> {
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(raw, &opts).map_err(|e| {
        format!(
            "{} {e}",
            tr(lang, "SVG inválido:", "Invalid SVG:")
        )
    })?;
    let src = tree.size();
    let max_dim = 1080.0_f32;
    let scale = if src.width().max(src.height()) > max_dim {
        max_dim / src.width().max(src.height())
    } else if src.width().max(src.height()) < 240.0 {
        (480.0 / src.width().max(src.height()).max(1.0)).min(4.0)
    } else {
        1.0
    };
    let w = (src.width() * scale).round().clamp(1.0, 2048.0) as u32;
    let h = (src.height() * scale).round().clamp(1.0, 2048.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)
        .ok_or_else(|| format!("falha ao alocar pixmap {w}x{h}"))?;
    let transform =
        resvg::tiny_skia::Transform::from_scale(w as f32 / src.width(), h as f32 / src.height());
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let bytes = glib::Bytes::from_owned(pixmap.take());
    let stride = (w as usize) * 4;
    let mem = gdk4::MemoryTexture::new(
        w as i32,
        h as i32,
        MemoryFormat::R8g8b8a8Premultiplied,
        &bytes,
        stride,
    );
    Ok(mem.upcast())
}

pub fn is_video_media(media_type: &str, path: &Path) -> bool {
    let mt = media_type.trim().to_ascii_lowercase();
    if mt == "video" || mt == "feed_video" || mt == "reel" || mt == "igtv" {
        return true;
    }
    if mt == "image" || mt == "photo" {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mov" | "m4v" | "webm" | "mkv"
            )
        })
}

pub fn format_sender_handle(lang: Language, sender: &str) -> String {
    let trimmed = sender.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        tr(lang, "Visualização Única", "View Once").to_owned()
    } else if trimmed.starts_with('@') || trimmed.chars().all(|c| c.is_ascii_digit()) {
        trimmed.to_owned()
    } else {
        format!("@{trimmed}")
    }
}

pub fn format_view_mode_badge(lang: Language, view_mode: &str) -> &'static str {
    match view_mode.trim().to_ascii_lowercase().as_str() {
        "replayable" | "1" => tr(lang, "Permitir replay", "Allow replay"),
        "permanent" | "keep_in_chat" | "2" => tr(lang, "Manter no chat", "Keep in chat"),
        _ => tr(lang, "Ver uma vez", "View once"),
    }
}

fn is_likely_svg(path: &Path, raw: &[u8]) -> bool {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        return true;
    }
    let head_len = raw.len().min(256);
    std::str::from_utf8(&raw[..head_len])
        .is_ok_and(|s| s.contains("<svg") || s.contains("<SVG"))
}

fn format_timestamp(lang: Language, unix_secs: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix_secs, 0)
        .map(|dt| dt.with_timezone(&Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|| tr(lang, "agora", "now").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_type_and_badge_helpers_behave_consistently() {
        assert!(is_video_media("video", Path::new("/tmp/x.jpg")));
        assert!(!is_video_media("image", Path::new("/tmp/x.mp4")));
        assert!(is_video_media("view_once", Path::new("/tmp/clip.mp4")));
        assert!(!is_video_media("view_once", Path::new("/tmp/photo.jpg")));

        assert_eq!(format_sender_handle(Language::PtBr, "ana.foto"), "@ana.foto");
        assert_eq!(format_sender_handle(Language::PtBr, "@ana.foto"), "@ana.foto");
        assert_eq!(format_sender_handle(Language::PtBr, "123456789"), "123456789");
        assert_eq!(
            format_sender_handle(Language::PtBr, ""),
            "Visualização Única"
        );
        assert_eq!(format_sender_handle(Language::En, ""), "View Once");

        assert_eq!(format_view_mode_badge(Language::PtBr, "once"), "Ver uma vez");
        assert_eq!(
            format_view_mode_badge(Language::PtBr, "replayable"),
            "Permitir replay"
        );
        assert_eq!(
            format_view_mode_badge(Language::PtBr, "permanent"),
            "Manter no chat"
        );
        assert_eq!(format_view_mode_badge(Language::En, "once"), "View once");
        assert_eq!(
            format_view_mode_badge(Language::En, "replayable"),
            "Allow replay"
        );
        assert_eq!(
            format_view_mode_badge(Language::En, "permanent"),
            "Keep in chat"
        );
    }

    #[test]
    fn svg_detection_works_by_extension_and_header() {
        assert!(is_likely_svg(Path::new("demo.svg"), b""));
        assert!(is_likely_svg(
            Path::new("demo.bin"),
            b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"
        ));
        assert!(!is_likely_svg(Path::new("photo.jpg"), b"\xFF\xD8\xFF\xE0"));
    }
}
