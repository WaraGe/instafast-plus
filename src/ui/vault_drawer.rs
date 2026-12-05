//! Encrypted Vault Drawer: displays preserved deleted Direct messages (Anti-Delete)
//! and captured Anti-View-Once ephemeral media with search and open/copy actions.

use crate::core::config::{AppConfig, Language};
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use crate::ui::view_once_viewer::{format_sender_handle, format_view_mode_badge};
use crate::vault::{AntiDeleteFilter, VaultService};
use chrono::{DateTime, Local, Utc};
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, ScrolledWindow, Separator, Stack,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
pub struct VaultDrawer {
    root: GtkBox,
    search_entry: Entry,
    deleted_list: GtkBox,
    view_once_list: GtkBox,
    config: Rc<RefCell<AppConfig>>,
    vault: VaultService,
    action_tx: async_channel::Sender<UiAction>,
}

impl VaultDrawer {
    pub fn build(
        config: Rc<RefCell<AppConfig>>,
        vault: VaultService,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("if-drawer");
        root.set_width_request(480);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some(tr(lang, "Cofre Criptografado", "Encrypted Vault")));
        title.add_css_class("if-drawer-title");
        title.set_hexpand(true);
        title.set_halign(Align::Start);
        header.append(&title);

        let refresh_btn = Button::with_label("↻");
        refresh_btn.add_css_class("if-icon-btn");
        refresh_btn.set_tooltip_text(Some(tr(lang, "Atualizar cofre", "Refresh vault")));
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

        // Tabs: Anti-Delete | Anti-View Once
        let stack = Stack::new();
        stack.set_vexpand(true);

        let tab_bar = GtkBox::new(Orientation::Horizontal, 0);
        tab_bar.add_css_class("if-tab-bar");
        let tab_deleted = Button::with_label(tr(
            lang,
            "Mensagens Apagadas (Anti-Delete)",
            "Deleted Messages (Anti-Delete)",
        ));
        tab_deleted.add_css_class("if-tab-btn");
        tab_deleted.add_css_class("active");
        tab_deleted.set_hexpand(true);

        let tab_view_once = Button::with_label(tr(
            lang,
            "Visualização Única (View Once)",
            "View Once",
        ));
        tab_view_once.add_css_class("if-tab-btn");
        tab_view_once.set_hexpand(true);

        {
            let s = stack.clone();
            let b1 = tab_deleted.clone();
            let b2 = tab_view_once.clone();
            tab_deleted.connect_clicked(move |_| {
                s.set_visible_child_name("deleted");
                b1.add_css_class("active");
                b2.remove_css_class("active");
            });
        }
        {
            let s = stack.clone();
            let b1 = tab_deleted.clone();
            let b2 = tab_view_once.clone();
            tab_view_once.connect_clicked(move |_| {
                s.set_visible_child_name("view_once");
                b2.add_css_class("active");
                b1.remove_css_class("active");
            });
        }

        tab_bar.append(&tab_deleted);
        tab_bar.append(&tab_view_once);
        root.append(&tab_bar);

        // Search filter
        let search_entry = Entry::new();
        search_entry.set_placeholder_text(Some(tr(
            lang,
            "Buscar por remetente ou conteúdo...",
            "Search by sender or content...",
        )));
        search_entry.add_css_class("if-search-entry");
        root.append(&search_entry);
        root.append(&Separator::new(Orientation::Horizontal));

        let deleted_list = GtkBox::new(Orientation::Vertical, 8);
        let deleted_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&deleted_list)
            .build();
        stack.add_named(&deleted_scroll, Some("deleted"));

        let view_once_list = GtkBox::new(Orientation::Vertical, 8);
        let view_once_scroll = ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .child(&view_once_list)
            .build();
        stack.add_named(&view_once_scroll, Some("view_once"));

        stack.set_visible_child_name("deleted");
        root.append(&stack);

        let drawer = Self {
            root,
            search_entry: search_entry.clone(),
            deleted_list,
            view_once_list,
            config,
            vault,
            action_tx,
        };

        {
            let d = drawer.clone();
            refresh_btn.connect_clicked(move |_| d.refresh());
        }
        {
            let d = drawer.clone();
            search_entry.connect_changed(move |_| d.refresh());
        }

        drawer.refresh();
        drawer
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn refresh(&self) {
        let lang = self.config.borrow().language;
        let account_id = self.config.borrow().active_account_id.clone();
        let query = self.search_entry.text().trim().to_owned();

        // 1) Deleted messages (Anti-Delete)
        while let Some(child) = self.deleted_list.first_child() {
            self.deleted_list.remove(&child);
        }

        let filter = AntiDeleteFilter {
            account_id: Some(account_id.clone()),
            thread_id: None,
            search: (!query.is_empty()).then_some(query.clone()),
            limit: 100,
            offset: 0,
        };

        let deleted = self.vault.list_deleted_messages(&filter).unwrap_or_default();
        if deleted.is_empty() {
            let empty = Label::new(Some(tr(
                lang,
                "Nenhuma mensagem apagada capturada ainda.\nQuando alguém apagar uma mensagem no Direct, ela aparecerá aqui automaticamente.",
                "No deleted messages captured yet.\nWhen someone deletes a message in Direct, it will show up here automatically.",
            )));
            empty.add_css_class("if-muted-label");
            empty.set_wrap(true);
            empty.set_margin_top(20);
            self.deleted_list.append(&empty);
        } else {
            for msg in deleted {
                let card = GtkBox::new(Orientation::Vertical, 6);
                card.add_css_class("if-card");

                let top = GtkBox::new(Orientation::Horizontal, 6);
                let sender = Label::new(Some(&msg.sender));
                sender.add_css_class("if-card-title");
                sender.set_hexpand(true);
                sender.set_halign(Align::Start);
                top.append(&sender);

                let ts = Label::new(Some(&format_timestamp(lang, msg.deleted_at)));
                ts.add_css_class("if-muted-label");
                top.append(&ts);
                card.append(&top);

                if !msg.content.is_empty() {
                    let body = Label::new(Some(&msg.content));
                    body.set_halign(Align::Start);
                    body.set_wrap(true);
                    body.set_selectable(true);
                    card.append(&body);
                }

                let actions = GtkBox::new(Orientation::Horizontal, 6);
                if !msg.content.is_empty() {
                    let copy_btn = Button::with_label(tr(lang, "Copiar texto", "Copy text"));
                    copy_btn.add_css_class("if-secondary-btn");
                    let tx = self.action_tx.clone();
                    let text = msg.content.clone();
                    copy_btn.connect_clicked(move |_| {
                        let _ = tx.try_send(UiAction::CopyToClipboard {
                            kind: "anti_delete".to_owned(),
                            text: text.clone(),
                        });
                    });
                    actions.append(&copy_btn);
                }

                let remove_btn = Button::with_label(tr(lang, "Remover", "Remove"));
                remove_btn.add_css_class("if-danger-btn");
                {
                    let vault = self.vault.clone();
                    let tx = self.action_tx.clone();
                    let acc = account_id.clone();
                    let mid = msg.message_id.clone();
                    remove_btn.connect_clicked(move |_| {
                        let _ = vault.delete_preserved_message(&acc, &mid);
                        let _ = tx.try_send(UiAction::RefreshVault);
                    });
                }
                actions.append(&remove_btn);
                card.append(&actions);

                self.deleted_list.append(&card);
            }
        }

        // 2) Anti-View-Once captures
        while let Some(child) = self.view_once_list.first_child() {
            self.view_once_list.remove(&child);
        }

        let captures = self
            .vault
            .list_view_once_captures(Some(&account_id), 100)
            .unwrap_or_default();
        let query_lower = query.to_ascii_lowercase();
        let filtered_captures: Vec<_> = captures
            .into_iter()
            .filter(|c| {
                query_lower.is_empty()
                    || c.sender.to_ascii_lowercase().contains(&query_lower)
                    || c.caption.to_ascii_lowercase().contains(&query_lower)
            })
            .collect();

        if filtered_captures.is_empty() {
            let empty = Label::new(Some(tr(
                lang,
                "Nenhuma mídia de visualização única capturada ainda.",
                "No view-once media captured yet.",
            )));
            empty.add_css_class("if-muted-label");
            empty.set_wrap(true);
            empty.set_margin_top(20);
            self.view_once_list.append(&empty);
        } else {
            for cap in filtered_captures {
                let card = GtkBox::new(Orientation::Vertical, 6);
                card.add_css_class("if-card");

                let top = GtkBox::new(Orientation::Horizontal, 6);
                let media_kind = if cap.normalized_media_type() == "video" {
                    tr(lang, "VÍDEO", "VIDEO")
                } else {
                    tr(lang, "FOTO", "PHOTO")
                };
                let badge = Label::new(Some(media_kind));
                badge.add_css_class("if-pill-accent");
                top.append(&badge);

                let mode_lbl = Label::new(Some(format_view_mode_badge(lang, &cap.view_mode)));
                mode_lbl.add_css_class("if-kbd-hint");
                top.append(&mode_lbl);

                let sender = Label::new(Some(&format_sender_handle(lang, &cap.sender)));
                sender.add_css_class("if-card-title");
                sender.set_hexpand(true);
                sender.set_halign(Align::Start);
                top.append(&sender);

                let ts = Label::new(Some(&format_timestamp(lang, cap.captured_at)));
                ts.add_css_class("if-muted-label");
                top.append(&ts);
                card.append(&top);

                if !cap.local_path.is_empty() {
                    let path_lbl = Label::new(Some(&cap.local_path));
                    path_lbl.add_css_class("if-muted-label");
                    path_lbl.set_halign(Align::Start);
                    path_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
                    card.append(&path_lbl);
                }

                let actions = GtkBox::new(Orientation::Horizontal, 6);

                let view_btn = Button::with_label(tr(lang, "Visualizar", "View"));
                view_btn.add_css_class("if-primary-btn");
                {
                    let tx = self.action_tx.clone();
                    let capture_id = cap.capture_id.clone();
                    view_btn.connect_clicked(move |_| {
                        let _ = tx.try_send(UiAction::OpenViewOnceCapture {
                            capture_id: capture_id.clone(),
                        });
                    });
                }
                actions.append(&view_btn);

                if !cap.local_path.is_empty() {
                    let local_path = PathBuf::from(&cap.local_path);
                    let folder_btn = Button::with_label(tr(lang, "Abrir pasta", "Open folder"));
                    folder_btn.add_css_class("if-secondary-btn");
                    {
                        let tx = self.action_tx.clone();
                        let folder = local_path
                            .parent()
                            .map(std::path::Path::to_path_buf)
                            .unwrap_or_else(|| local_path.clone());
                        folder_btn.connect_clicked(move |_| {
                            let _ = tx.try_send(UiAction::OpenFolder(folder.clone()));
                        });
                    }
                    actions.append(&folder_btn);

                    let open_btn = Button::with_label(tr(lang, "Abrir externo", "Open externally"));
                    open_btn.add_css_class("if-secondary-btn");
                    {
                        let tx = self.action_tx.clone();
                        open_btn.connect_clicked(move |_| {
                            let _ = tx.try_send(UiAction::OpenFile(local_path.clone()));
                        });
                    }
                    actions.append(&open_btn);
                }

                card.append(&actions);
                self.view_once_list.append(&card);
            }
        }
    }
}

fn format_timestamp(lang: Language, unix_secs: i64) -> String {
    DateTime::<Utc>::from_timestamp(unix_secs, 0)
        .map(|dt| dt.with_timezone(&Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|| tr(lang, "agora", "now").to_owned())
}
