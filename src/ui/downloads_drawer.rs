//! Downloads Drawer: shows queued/active/completed media downloads, progress bars,
//! media type badges (Feed, Reels, Story, Story+Music, Highlight, IGTV, ProfilePic,
//! Carousel, Direct, Audio, ViewOnce), open file/folder buttons, and custom download
//! folder picker.

use crate::core::config::{AppConfig, Language};
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use crate::vault::{DownloadMediaType, DownloadStatus, VaultService};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, FileDialog, Label, Orientation, ProgressBar, ScrolledWindow,
    Separator,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
pub struct DownloadsDrawer {
    root: GtkBox,
    dir_label: Label,
    list_box: GtkBox,
    config: Rc<RefCell<AppConfig>>,
    vault: VaultService,
    action_tx: async_channel::Sender<UiAction>,
}

impl DownloadsDrawer {
    pub fn build(
        parent_window: &gtk4::ApplicationWindow,
        config: Rc<RefCell<AppConfig>>,
        vault: VaultService,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("if-drawer");
        root.set_width_request(460);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some(tr(lang, "Downloads de Mídia", "Media Downloads")));
        title.add_css_class("if-drawer-title");
        title.set_hexpand(true);
        title.set_halign(Align::Start);
        header.append(&title);

        let open_folder_btn = Button::with_label(tr(lang, "Abrir pasta", "Open folder"));
        open_folder_btn.add_css_class("if-secondary-btn");
        {
            let cfg = config.clone();
            let tx = action_tx.clone();
            open_folder_btn.connect_clicked(move |_| {
                let dir = cfg.borrow().download_dir.clone();
                let _ = tx.try_send(UiAction::OpenFolder(dir));
            });
        }
        header.append(&open_folder_btn);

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

        // Custom folder picker bar
        let folder_bar = GtkBox::new(Orientation::Horizontal, 8);
        folder_bar.add_css_class("if-card");

        let dir_label = Label::new(Some(&config.borrow().download_dir.display().to_string()));
        dir_label.add_css_class("if-muted-label");
        dir_label.set_hexpand(true);
        dir_label.set_halign(Align::Start);
        dir_label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        folder_bar.append(&dir_label);

        let change_dir_btn = Button::with_label(tr(lang, "Alterar pasta...", "Change folder..."));
        change_dir_btn.add_css_class("if-secondary-btn");
        {
            let win = parent_window.clone();
            let cfg = config.clone();
            let tx = action_tx.clone();
            let lbl = dir_label.clone();
            change_dir_btn.connect_clicked(move |_| {
                let lang = cfg.borrow().language;
                let dialog = FileDialog::builder()
                    .title(tr(
                        lang,
                        "Escolher pasta de downloads",
                        "Choose downloads folder",
                    ))
                    .build();
                let cfg_c = cfg.clone();
                let tx_c = tx.clone();
                let lbl_c = lbl.clone();
                dialog.select_folder(Some(&win), gio::Cancellable::NONE, move |res| {
                    if let Ok(file) = res
                        && let Some(path) = file.path()
                    {
                        lbl_c.set_text(&path.display().to_string());
                        {
                            cfg_c.borrow_mut().download_dir = path;
                        }
                        let snapshot = cfg_c.borrow().clone();
                        let _ = tx_c.try_send(UiAction::ApplyConfig(Box::new(snapshot)));
                    }
                });
            });
        }
        folder_bar.append(&change_dir_btn);
        root.append(&folder_bar);
        root.append(&Separator::new(Orientation::Horizontal));

        // Download list
        let list_box = GtkBox::new(Orientation::Vertical, 8);
        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&list_box)
            .build();
        root.append(&scroll);

        let drawer = Self {
            root,
            dir_label,
            list_box,
            config,
            vault,
            action_tx,
        };
        drawer.refresh();
        drawer
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn refresh(&self) {
        let cfg = self.config.borrow().clone();
        let lang = cfg.language;
        self.dir_label
            .set_text(&cfg.download_dir.display().to_string());

        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let records = self
            .vault
            .list_downloads(Some(&cfg.active_account_id), 100)
            .unwrap_or_default();

        if records.is_empty() {
            let empty = Label::new(Some(tr(
                lang,
                "Nenhum download registrado ainda.\nUse o botão de download ou dê toque triplo em qualquer foto, vídeo, Reel ou Story.",
                "No downloads recorded yet.\nUse the download button or triple-tap any photo, video, Reel, or Story.",
            )));
            empty.add_css_class("if-muted-label");
            empty.set_wrap(true);
            empty.set_margin_top(24);
            self.list_box.append(&empty);
            return;
        }

        for rec in records {
            let card = GtkBox::new(Orientation::Vertical, 6);
            card.add_css_class("if-card");

            let top = GtkBox::new(Orientation::Horizontal, 6);
            let badge = Label::new(Some(media_badge_label(lang, rec.media_type)));
            badge.add_css_class("if-pill-accent");
            top.append(&badge);

            let user_lbl = Label::new(Some(if rec.username.is_empty() {
                "Instagram"
            } else {
                &rec.username
            }));
            user_lbl.add_css_class("if-card-title");
            user_lbl.set_hexpand(true);
            user_lbl.set_halign(Align::Start);
            top.append(&user_lbl);

            let status_lbl = Label::new(Some(status_label(lang, rec.status)));
            status_lbl.add_css_class("if-muted-label");
            top.append(&status_lbl);
            card.append(&top);

            if !rec.local_path.is_empty() {
                let path_lbl = Label::new(Some(&rec.local_path));
                path_lbl.add_css_class("if-muted-label");
                path_lbl.set_halign(Align::Start);
                path_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
                card.append(&path_lbl);
            }

            if matches!(rec.status, DownloadStatus::Queued | DownloadStatus::InProgress) {
                let pb = ProgressBar::new();
                if rec.bytes_total > 0 {
                    pb.set_fraction((rec.bytes_done as f64 / rec.bytes_total as f64).clamp(0.0, 1.0));
                } else {
                    pb.pulse();
                }
                card.append(&pb);
            }

            if let Some(err) = &rec.error_message
                && !err.is_empty()
            {
                let err_lbl = Label::new(Some(err));
                err_lbl.add_css_class("if-error-label");
                err_lbl.set_halign(Align::Start);
                err_lbl.set_wrap(true);
                card.append(&err_lbl);
            }

            let actions = GtkBox::new(Orientation::Horizontal, 6);
            if rec.status == DownloadStatus::Completed && !rec.local_path.is_empty() {
                let file_path = PathBuf::from(&rec.local_path);
                let open_file = Button::with_label(tr(lang, "Abrir arquivo", "Open file"));
                open_file.add_css_class("if-secondary-btn");
                {
                    let tx = self.action_tx.clone();
                    let p = file_path.clone();
                    open_file.connect_clicked(move |_| {
                        let _ = tx.try_send(UiAction::OpenFile(p.clone()));
                    });
                }
                actions.append(&open_file);

                if let Some(parent) = file_path.parent() {
                    let open_dir = Button::with_label(tr(lang, "Mostrar pasta", "Show folder"));
                    open_dir.add_css_class("if-secondary-btn");
                    let tx = self.action_tx.clone();
                    let p = parent.to_path_buf();
                    open_dir.connect_clicked(move |_| {
                        let _ = tx.try_send(UiAction::OpenFolder(p.clone()));
                    });
                    actions.append(&open_dir);
                }
            }
            if matches!(rec.status, DownloadStatus::Queued | DownloadStatus::InProgress) {
                let cancel_btn = Button::with_label(tr(lang, "Cancelar", "Cancel"));
                cancel_btn.add_css_class("if-danger-btn");
                let vault = self.vault.clone();
                let tx = self.action_tx.clone();
                let id = rec.id;
                cancel_btn.connect_clicked(move |_| {
                    let _ = vault.cancel_download(id);
                    let _ = tx.try_send(UiAction::RefreshDownloads);
                });
                actions.append(&cancel_btn);
            }

            if actions.first_child().is_some() {
                card.append(&actions);
            }

            self.list_box.append(&card);
        }
    }
}

fn media_badge_label(lang: Language, kind: DownloadMediaType) -> &'static str {
    match kind {
        DownloadMediaType::FeedPhoto => tr(lang, "FOTO", "PHOTO"),
        DownloadMediaType::FeedVideo => tr(lang, "VÍDEO", "VIDEO"),
        DownloadMediaType::Reel => "REEL",
        DownloadMediaType::Story => "STORY",
        DownloadMediaType::StoryMusic => tr(lang, "STORY + MÚSICA", "STORY + MUSIC"),
        DownloadMediaType::Highlight => tr(lang, "DESTAQUE", "HIGHLIGHT"),
        DownloadMediaType::Igtv => "IGTV",
        DownloadMediaType::ProfilePic => tr(lang, "PERFIL HD", "PROFILE HD"),
        DownloadMediaType::Carousel => tr(lang, "CARROSSEL", "CAROUSEL"),
        DownloadMediaType::Direct => "DIRECT",
        DownloadMediaType::Audio => tr(lang, "ÁUDIO", "AUDIO"),
        DownloadMediaType::ViewOnce => "VIEW ONCE",
    }
}

fn status_label(lang: Language, status: DownloadStatus) -> &'static str {
    match status {
        DownloadStatus::Queued => tr(lang, "Na fila", "Queued"),
        DownloadStatus::InProgress => tr(lang, "Baixando...", "Downloading..."),
        DownloadStatus::Completed => tr(lang, "Concluído", "Completed"),
        DownloadStatus::Failed => tr(lang, "Falhou", "Failed"),
        DownloadStatus::Cancelled => tr(lang, "Cancelado", "Cancelled"),
    }
}
