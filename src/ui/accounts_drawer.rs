//! Multi-account manager drawer: list isolated Instagram profiles, switch active
//! WebKitGTK `NetworkSession` + Vault namespace, and add/remove account profiles.

use crate::core::config::AppConfig;
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, Label, Orientation, ScrolledWindow, Separator,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct AccountsDrawer {
    root: GtkBox,
    list_box: GtkBox,
    config: Rc<RefCell<AppConfig>>,
    action_tx: async_channel::Sender<UiAction>,
}

impl AccountsDrawer {
    pub fn build(
        config: Rc<RefCell<AppConfig>>,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let root = GtkBox::new(Orientation::Vertical, 12);
        root.add_css_class("if-drawer");
        root.set_width_request(420);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some(tr(lang, "Contas Isoladas", "Isolated Accounts")));
        title.add_css_class("if-drawer-title");
        title.set_hexpand(true);
        title.set_halign(Align::Start);
        header.append(&title);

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

        let subtitle = Label::new(Some(tr(
            lang,
            "Cada conta usa cookies, cache e banco de dados separados.",
            "Each account uses separate cookies, cache, and database.",
        )));
        subtitle.add_css_class("if-muted-label");
        subtitle.set_halign(Align::Start);
        subtitle.set_wrap(true);
        root.append(&subtitle);

        let list_box = GtkBox::new(Orientation::Vertical, 8);
        let scroll = ScrolledWindow::builder()
            .vexpand(true)
            .child(&list_box)
            .build();
        root.append(&scroll);

        root.append(&Separator::new(Orientation::Horizontal));

        // Add new account form
        let form_title = Label::new(Some(tr(lang, "Adicionar nova conta", "Add new account")));
        form_title.add_css_class("if-section-title");
        form_title.set_halign(Align::Start);
        root.append(&form_title);

        let name_entry = Entry::new();
        name_entry.set_placeholder_text(Some(tr(
            lang,
            "Nome do perfil (ex.: Trabalho, Loja)",
            "Profile name (e.g. Work, Store)",
        )));
        root.append(&name_entry);

        let user_entry = Entry::new();
        user_entry.set_placeholder_text(Some(tr(
            lang,
            "@usuario (opcional)",
            "@username (optional)",
        )));
        root.append(&user_entry);

        let add_btn = Button::with_label(tr(
            lang,
            "+ Criar perfil isolado",
            "+ Create isolated profile",
        ));
        add_btn.add_css_class("if-primary-btn");
        {
            let tx = action_tx.clone();
            let cfg = config.clone();
            let name_e = name_entry.clone();
            let user_e = user_entry.clone();
            add_btn.connect_clicked(move |_| {
                let display_name = name_e.text().trim().to_owned();
                if display_name.is_empty() {
                    let lang = cfg.borrow().language;
                    let _ = tx.try_send(UiAction::ShowToast {
                        message: tr(
                            lang,
                            "Informe um nome para a nova conta.",
                            "Enter a name for the new account.",
                        )
                        .to_owned(),
                        level: "warn".to_owned(),
                    });
                    return;
                }
                let username_hint = user_e.text().trim().trim_start_matches('@').to_owned();
                name_e.set_text("");
                user_e.set_text("");
                let _ = tx.try_send(UiAction::AddAccount {
                    display_name,
                    username_hint,
                });
            });
        }
        root.append(&add_btn);

        let drawer = Self {
            root,
            list_box,
            config,
            action_tx,
        };
        drawer.refresh();
        drawer
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn refresh(&self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let cfg = self.config.borrow().clone();
        let lang = cfg.language;
        let can_remove = cfg.accounts.len() > 1;

        for account in &cfg.accounts {
            let is_active = account.id == cfg.active_account_id;
            let card = GtkBox::new(Orientation::Horizontal, 10);
            card.add_css_class("if-card");
            if is_active {
                card.add_css_class("if-card-active");
            }

            let info = GtkBox::new(Orientation::Vertical, 2);
            info.set_hexpand(true);

            let name_row = GtkBox::new(Orientation::Horizontal, 6);
            let name_lbl = Label::new(Some(&account.display_name));
            name_lbl.add_css_class("if-card-title");
            name_lbl.set_halign(Align::Start);
            name_row.append(&name_lbl);

            if is_active {
                let badge = Label::new(Some(tr(lang, "ATIVA", "ACTIVE")));
                badge.add_css_class("if-pill-accent");
                name_row.append(&badge);
            }
            info.append(&name_row);

            let sub_text = if account.username_hint.trim().is_empty() {
                format!("ID: {}", account.id)
            } else {
                format!("@{} · ID: {}", account.username_hint, account.id)
            };
            let sub_lbl = Label::new(Some(&sub_text));
            sub_lbl.add_css_class("if-muted-label");
            sub_lbl.set_halign(Align::Start);
            info.append(&sub_lbl);

            card.append(&info);

            if is_active {
                let logout_btn = Button::with_label(tr(lang, "Sair", "Log out"));
                logout_btn.add_css_class("if-danger-btn");
                logout_btn.set_tooltip_text(Some(tr(
                    lang,
                    "Deslogar da sessão atual do Instagram",
                    "Log out of the current Instagram session",
                )));
                let tx = self.action_tx.clone();
                logout_btn.connect_clicked(move |_| {
                    let _ = tx.try_send(UiAction::LogoutActiveAccount);
                });
                card.append(&logout_btn);
            } else {
                let switch_btn = Button::with_label(tr(lang, "Usar", "Use"));
                switch_btn.add_css_class("if-secondary-btn");
                let tx = self.action_tx.clone();
                let id = account.id.clone();
                switch_btn.connect_clicked(move |_| {
                    let _ = tx.try_send(UiAction::SwitchAccount(id.clone()));
                });
                card.append(&switch_btn);
            }

            if can_remove {
                let rm_btn = Button::with_label("🗑");
                rm_btn.add_css_class("if-danger-btn");
                rm_btn.set_tooltip_text(Some(tr(lang, "Remover perfil", "Remove profile")));
                let tx = self.action_tx.clone();
                let id = account.id.clone();
                rm_btn.connect_clicked(move |_| {
                    let _ = tx.try_send(UiAction::RemoveAccount(id.clone()));
                });
                card.append(&rm_btn);
            }

            self.list_box.append(&card);
        }
    }
}
