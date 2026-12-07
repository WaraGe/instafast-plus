//! Full App Lock overlay (PIN/password + Linux biometric unlock button)
//! and per-chat password unlock modal for locked Direct threads.

use crate::core::app_lock::{
    AppLockState, BiometricOutcome, UnlockOutcome, attempt_biometric_unlock, is_biometric_available,
};
use crate::core::config::{AppConfig, Language};
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, PasswordEntry};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub struct LockScreen {
    backdrop: GtkBox,
    entry: PasswordEntry,
    status_label: Label,
    bio_btn: Button,
    config: Rc<RefCell<AppConfig>>,
    lock_state: Rc<RefCell<AppLockState>>,
    lang: Language,
}

impl LockScreen {
    pub fn build(
        config: Rc<RefCell<AppConfig>>,
        lock_state: Rc<RefCell<AppLockState>>,
        tokio_rt: Arc<tokio::runtime::Runtime>,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let backdrop = GtkBox::new(Orientation::Vertical, 0);
        backdrop.add_css_class("if-lock-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        backdrop.set_halign(Align::Fill);
        backdrop.set_valign(Align::Fill);
        backdrop.set_visible(false);

        let card = GtkBox::new(Orientation::Vertical, 12);
        card.add_css_class("if-lock-card");
        card.set_halign(Align::Center);
        card.set_valign(Align::Center);
        card.set_vexpand(true);
        card.set_width_request(360);

        let icon = Label::new(Some("🔒"));
        icon.add_css_class("if-lock-icon");
        card.append(&icon);

        let title = Label::new(Some(tr(
            lang,
            "InstaFast Plus Bloqueado",
            "InstaFast Plus Locked",
        )));
        title.add_css_class("if-drawer-title");
        card.append(&title);

        let subtitle = Label::new(Some(tr(
            lang,
            "Digite seu PIN ou senha para continuar.",
            "Enter your PIN or password to continue.",
        )));
        subtitle.add_css_class("if-muted-label");
        card.append(&subtitle);

        let entry = PasswordEntry::new();
        entry.set_placeholder_text(Some(tr(lang, "PIN ou senha...", "PIN or password...")));
        entry.set_show_peek_icon(true);
        card.append(&entry);

        let status_label = Label::new(None);
        status_label.add_css_class("if-error-label");
        status_label.set_wrap(true);
        card.append(&status_label);

        let unlock_btn = Button::with_label(tr(lang, "Desbloquear", "Unlock"));
        unlock_btn.add_css_class("if-primary-btn");
        card.append(&unlock_btn);

        let bio_btn = Button::with_label(tr(
            lang,
            "Desbloquear com Biometria",
            "Unlock with Biometrics",
        ));
        bio_btn.add_css_class("if-secondary-btn");
        card.append(&bio_btn);

        backdrop.append(&card);

        let screen = Self {
            backdrop: backdrop.clone(),
            entry: entry.clone(),
            status_label: status_label.clone(),
            bio_btn: bio_btn.clone(),
            config: config.clone(),
            lock_state: lock_state.clone(),
            lang,
        };

        let try_unlock = {
            let s = screen.clone();
            let tx = action_tx.clone();
            move || {
                let secret = s.entry.text().to_string();
                let outcome = s.lock_state.borrow_mut().try_unlock(&secret);
                match outcome {
                    UnlockOutcome::Unlocked => {
                        s.entry.set_text("");
                        s.status_label.set_text("");
                        s.backdrop.set_visible(false);
                        let _ = tx.try_send(UiAction::UnlockApp);
                    }
                    UnlockOutcome::WrongSecret { failures, wait } => {
                        s.entry.set_text("");
                        if wait.as_secs() > 0 {
                            s.status_label.set_text(&format!(
                                "{} ({failures} {}). {} {}s.",
                                tr(s.lang, "PIN/senha incorreto", "Incorrect PIN or password"),
                                tr(s.lang, "tentativas", "attempts"),
                                tr(s.lang, "Aguarde", "Wait"),
                                wait.as_secs()
                            ));
                        } else {
                            s.status_label.set_text(&format!(
                                "{} ({failures} {}).",
                                tr(s.lang, "PIN/senha incorreto", "Incorrect PIN or password"),
                                tr(s.lang, "tentativas", "attempts"),
                            ));
                        }
                    }
                    UnlockOutcome::LockedOut { remaining } => {
                        s.status_label.set_text(&format!(
                            "{}{}s.",
                            tr(
                                s.lang,
                                "Muitas tentativas. Tente novamente em ",
                                "Too many attempts. Try again in "
                            ),
                            remaining.as_secs().max(1)
                        ));
                    }
                }
            }
        };

        {
            let f = try_unlock.clone();
            unlock_btn.connect_clicked(move |_| f());
        }
        {
            let f = try_unlock.clone();
            entry.connect_activate(move |_| f());
        }

        // Biometric button (runs off GTK thread via tokio::task::spawn_blocking)
        {
            let s = screen.clone();
            let rt = tokio_rt.clone();
            let tx = action_tx.clone();
            let bio_b = bio_btn.clone();
            bio_btn.connect_clicked(move |_| {
                bio_b.set_sensitive(false);
                s.status_label.set_text(tr(
                    s.lang,
                    "Aguardando autenticação biométrica...",
                    "Waiting for biometric authentication...",
                ));
                let (res_tx, res_rx) = async_channel::bounded::<BiometricOutcome>(1);
                rt.spawn_blocking(move || {
                    let outcome = attempt_biometric_unlock();
                    let _ = res_tx.send_blocking(outcome);
                });
                let s_ui = s.clone();
                let bio_ui = bio_b.clone();
                let tx_ui = tx.clone();
                glib::MainContext::default().spawn_local(async move {
                    if let Ok(outcome) = res_rx.recv().await {
                        bio_ui.set_sensitive(true);
                        match outcome {
                            BiometricOutcome::Authenticated => {
                                s_ui.lock_state.borrow_mut().apply_unlock_result(true);
                                s_ui.entry.set_text("");
                                s_ui.status_label.set_text("");
                                s_ui.backdrop.set_visible(false);
                                let _ = tx_ui.try_send(UiAction::UnlockApp);
                            }
                            BiometricOutcome::Rejected(msg) => {
                                s_ui.status_label.set_text(&format!(
                                    "{} {msg}. {}",
                                    tr(
                                        s_ui.lang,
                                        "Biometria recusada:",
                                        "Biometrics rejected:"
                                    ),
                                    tr(s_ui.lang, "Use seu PIN.", "Use your PIN.")
                                ));
                            }
                            BiometricOutcome::Unavailable(msg) => {
                                s_ui.status_label.set_text(&format!(
                                    "{} ({msg}). {}",
                                    tr(
                                        s_ui.lang,
                                        "Biometria indisponível",
                                        "Biometrics unavailable"
                                    ),
                                    tr(s_ui.lang, "Use seu PIN.", "Use your PIN.")
                                ));
                            }
                        }
                    }
                });
            });
        }

        screen.sync_biometric_visibility();
        screen
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.backdrop.clone().upcast()
    }

    pub fn sync_biometric_visibility(&self) {
        let cfg = self.config.borrow();
        self.bio_btn
            .set_visible(cfg.biometric_unlock_enabled && is_biometric_available());
    }

    pub fn show(&self) {
        self.sync_biometric_visibility();
        self.entry.set_text("");
        self.status_label.set_text("");
        self.backdrop.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn hide(&self) {
        self.backdrop.set_visible(false);
    }

    pub fn is_visible(&self) -> bool {
        self.backdrop.is_visible()
    }
}

/// Per-chat password unlock modal for locked Direct conversations.
#[derive(Clone)]
pub struct ChatUnlockModal {
    backdrop: GtkBox,
    title_label: Label,
    entry: PasswordEntry,
    status_label: Label,
    pending_thread: Rc<RefCell<Option<String>>>,
    lock_state: Rc<RefCell<AppLockState>>,
    lang: Language,
}

impl ChatUnlockModal {
    pub fn build(
        config: Rc<RefCell<AppConfig>>,
        lock_state: Rc<RefCell<AppLockState>>,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let backdrop = GtkBox::new(Orientation::Vertical, 0);
        backdrop.add_css_class("if-modal-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        backdrop.set_visible(false);

        let card = GtkBox::new(Orientation::Vertical, 10);
        card.add_css_class("if-lock-card");
        card.set_halign(Align::Center);
        card.set_valign(Align::Center);
        card.set_vexpand(true);
        card.set_width_request(360);

        let title_label = Label::new(Some(tr(lang, "Desbloquear conversa", "Unlock conversation")));
        title_label.add_css_class("if-drawer-title");
        card.append(&title_label);

        let entry = PasswordEntry::new();
        entry.set_placeholder_text(Some(tr(
            lang,
            "Senha ou PIN da conversa...",
            "Conversation password or PIN...",
        )));
        entry.set_show_peek_icon(true);
        card.append(&entry);

        let status_label = Label::new(None);
        status_label.add_css_class("if-error-label");
        status_label.set_wrap(true);
        card.append(&status_label);

        let btn_row = GtkBox::new(Orientation::Horizontal, 8);
        let cancel_btn = Button::with_label(tr(lang, "Cancelar", "Cancel"));
        cancel_btn.add_css_class("if-secondary-btn");
        cancel_btn.set_hexpand(true);

        let unlock_btn = Button::with_label(tr(lang, "Desbloquear", "Unlock"));
        unlock_btn.add_css_class("if-primary-btn");
        unlock_btn.set_hexpand(true);

        btn_row.append(&cancel_btn);
        btn_row.append(&unlock_btn);
        card.append(&btn_row);
        backdrop.append(&card);

        let pending_thread: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

        let modal = Self {
            backdrop: backdrop.clone(),
            title_label,
            entry: entry.clone(),
            status_label,
            pending_thread,
            lock_state,
            lang,
        };

        {
            let m = modal.clone();
            cancel_btn.connect_clicked(move |_| m.hide());
        }

        let try_unlock = {
            let m = modal.clone();
            let tx = action_tx.clone();
            move || {
                let Some(thread_id) = m.pending_thread.borrow().clone() else {
                    m.hide();
                    return;
                };
                let secret = m.entry.text().to_string();
                let outcome = m
                    .lock_state
                    .borrow_mut()
                    .try_unlock_chat(&thread_id, &secret);
                match outcome {
                    Ok(true) => {
                        m.hide();
                        let _ = tx.try_send(UiAction::ChatUnlocked { thread_id });
                    }
                    Ok(false) => {
                        m.entry.set_text("");
                        m.status_label.set_text(tr(
                            m.lang,
                            "Senha da conversa incorreta.",
                            "Incorrect conversation password.",
                        ));
                    }
                    Err(err) => {
                        m.status_label.set_text(&format!(
                            "{} {err}",
                            tr(m.lang, "Erro ao desbloquear:", "Error unlocking:")
                        ));
                    }
                }
            }
        };

        {
            let f = try_unlock.clone();
            unlock_btn.connect_clicked(move |_| f());
        }
        {
            let f = try_unlock.clone();
            entry.connect_activate(move |_| f());
        }

        modal
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.backdrop.clone().upcast()
    }

    pub fn show(&self, thread_id: String, thread_name: Option<String>) {
        *self.pending_thread.borrow_mut() = Some(thread_id.clone());
        let label = thread_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(thread_id);
        self.title_label.set_text(&format!(
            "{}: {label}",
            tr(self.lang, "Desbloquear conversa", "Unlock conversation")
        ));
        self.entry.set_text("");
        self.status_label.set_text("");
        self.backdrop.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn hide(&self) {
        *self.pending_thread.borrow_mut() = None;
        self.backdrop.set_visible(false);
    }
}
