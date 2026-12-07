//! Ctrl+K Command Palette overlay for fast keyboard navigation and quick toggles.

use crate::core::config::Language;
use crate::core::i18n::tr;
use crate::ipc::{DrawerKind, IgSearchProfile, NavSection, UiAction};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, Entry, EventControllerKey, Label, ListBox, ListBoxRow,
    Orientation, ScrolledWindow, SelectionMode,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

struct PaletteCommand {
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
    action: UiAction,
}

fn default_commands(lang: Language) -> Vec<PaletteCommand> {
    vec![
        PaletteCommand {
            title: tr(lang, "Ir para o Feed", "Go to Feed"),
            subtitle: tr(
                lang,
                "Navegação principal do Instagram",
                "Instagram main navigation",
            ),
            keywords: "feed home inicio inicio",
            action: UiAction::Navigate(NavSection::Feed),
        },
        PaletteCommand {
            title: tr(lang, "Ir para Stories", "Go to Stories"),
            subtitle: tr(
                lang,
                "Visualizar Stories (respeita Modo Fantasma)",
                "View Stories (respects Ghost Mode)",
            ),
            keywords: "stories historia story",
            action: UiAction::OpenStories,
        },
        PaletteCommand {
            title: tr(lang, "Ir para Reels", "Go to Reels"),
            subtitle: tr(
                lang,
                "Assistir Reels com controles avançados",
                "Watch Reels with advanced controls",
            ),
            keywords: "reels video videos",
            action: UiAction::Navigate(NavSection::Reels),
        },
        PaletteCommand {
            title: tr(lang, "Ir para Direct", "Go to Direct"),
            subtitle: tr(
                lang,
                "Mensagens diretas e Anti-Delete",
                "Direct messages and Anti-Delete",
            ),
            keywords: "direct dm mensagens chat messages",
            action: UiAction::Navigate(NavSection::Direct),
        },
        PaletteCommand {
            title: tr(lang, "Ir para Perfil", "Go to Profile"),
            subtitle: tr(
                lang,
                "Abrir perfil e ferramentas de bio/avatar",
                "Open profile and bio/avatar tools",
            ),
            keywords: "perfil profile bio avatar",
            action: UiAction::Navigate(NavSection::Profile),
        },
        PaletteCommand {
            title: tr(lang, "Abrir Downloads", "Open Downloads"),
            subtitle: tr(
                lang,
                "Fila de downloads, mídias salvas e pasta de destino",
                "Download queue, saved media, and destination folder",
            ),
            keywords: "downloads baixar midia pasta download media folder",
            action: UiAction::OpenDrawer(DrawerKind::Downloads),
        },
        PaletteCommand {
            title: tr(
                lang,
                "Abrir Cofre (Anti-Delete & View Once)",
                "Open Vault (Anti-Delete & View Once)",
            ),
            subtitle: tr(
                lang,
                "Mensagens apagadas e mídias de visualização única capturadas",
                "Deleted messages and captured view-once media",
            ),
            keywords: "cofre vault anti delete view once apagadas deleted",
            action: UiAction::OpenDrawer(DrawerKind::Vault),
        },
        PaletteCommand {
            title: tr(
                lang,
                "Abrir Seguidores & Unfollow Tracker",
                "Open Followers & Unfollow Tracker",
            ),
            subtitle: tr(
                lang,
                "Quem deixou de seguir, Segue você e Não recíprocos",
                "Who unfollowed you, Follows you, and Non-reciprocal",
            ),
            keywords: "seguidores unfollow tracker nao reciprocos followers",
            action: UiAction::OpenDrawer(DrawerKind::Followers),
        },
        PaletteCommand {
            title: tr(
                lang,
                "Verificar bloqueio ou perfil apagado",
                "Check block or deleted profile",
            ),
            subtitle: tr(
                lang,
                "Descubra se alguém te bloqueou ou desativou/apagou a conta",
                "Find out whether someone blocked you or deactivated/deleted their account",
            ),
            keywords: "bloqueio bloqueou block apagou desativou derrubado banido blocked deactivated deleted banned",
            action: UiAction::OpenBlockChecker,
        },
        PaletteCommand {
            title: tr(lang, "Gerenciar Contas", "Manage Accounts"),
            subtitle: tr(
                lang,
                "Alternar, adicionar ou remover perfis isolados",
                "Switch, add, or remove isolated profiles",
            ),
            keywords: "contas accounts multi login perfil profile",
            action: UiAction::OpenDrawer(DrawerKind::Accounts),
        },
        PaletteCommand {
            title: tr(lang, "Sair da conta (Deslogar)", "Log out of account"),
            subtitle: tr(
                lang,
                "Encerra a sessão atual do Instagram e abre a tela de login",
                "Ends the current Instagram session and opens the login screen",
            ),
            keywords: "sair deslogar logout desconectar sessao login conta account",
            action: UiAction::LogoutActiveAccount,
        },
        PaletteCommand {
            title: tr(lang, "Abrir Configurações", "Open Settings"),
            subtitle: tr(
                lang,
                "Todos os 8 grupos de recursos do InstaFast Plus",
                "All 8 feature groups of InstaFast Plus",
            ),
            keywords: "configuracoes settings ajustes mods",
            action: UiAction::OpenDrawer(DrawerKind::Settings),
        },
        PaletteCommand {
            title: tr(lang, "Alternar Modo Fantasma", "Toggle Ghost Mode"),
            subtitle: tr(
                lang,
                "Ativa/desativa Ghost Story, Direct, Live e Anti-Digitando",
                "Enable/disable Ghost Story, Direct, Live, and Anti-Typing",
            ),
            keywords: "fantasma ghost privacidade invisivel privacy invisible",
            action: UiAction::ToggleGhostAll,
        },
        PaletteCommand {
            title: tr(
                lang,
                "Alternar Tema (Escuro / Claro)",
                "Toggle Theme (Dark / Light)",
            ),
            subtitle: tr(
                lang,
                "Alterna entre Instagram Dark e Instagram Light",
                "Switches between Instagram Dark and Instagram Light",
            ),
            keywords: "tema theme escuro claro dark light",
            action: UiAction::ToggleTheme,
        },
        PaletteCommand {
            title: tr(lang, "Bloquear Aplicativo", "Lock Application"),
            subtitle: tr(
                lang,
                "Ativa a tela de bloqueio imediatamente",
                "Activates the lock screen immediately",
            ),
            keywords: "bloquear lock senha pin password biometria biometrics",
            action: UiAction::LockApp,
        },
        PaletteCommand {
            title: tr(lang, "Recarregar Página", "Reload Page"),
            subtitle: tr(
                lang,
                "Recarrega o WebView do Instagram",
                "Reloads the Instagram WebView",
            ),
            keywords: "recarregar reload refresh",
            action: UiAction::ReloadWebView,
        },
        PaletteCommand {
            title: tr(lang, "Limpar Cache do WebView", "Clear WebView Cache"),
            subtitle: tr(
                lang,
                "Remove cache em disco e memória da conta ativa",
                "Removes disk and memory cache for the active account",
            ),
            keywords: "cache limpar clear",
            action: UiAction::ClearCache,
        },
        PaletteCommand {
            title: tr(
                lang,
                "Abrir DevTools (Inspetor WebKit)",
                "Open DevTools (WebKit Inspector)",
            ),
            subtitle: tr(
                lang,
                "Inspecionar DOM, rede e scripts injetados",
                "Inspect DOM, network, and injected scripts",
            ),
            keywords: "devtools inspector debug",
            action: UiAction::OpenDevTools,
        },
    ]
}

#[derive(Clone, Default)]
struct ProfileSearchState {
    query: String,
    profiles: Vec<IgSearchProfile>,
    error: Option<String>,
    loading: bool,
}

#[derive(Clone)]
pub struct CommandPalette {
    backdrop: GtkBox,
    entry: Entry,
    list: ListBox,
    filtered_actions: Rc<RefCell<Vec<Option<UiAction>>>>,
    action_tx: async_channel::Sender<UiAction>,
    search_seq: Rc<Cell<u64>>,
    active_request_id: Rc<RefCell<String>>,
    last_profiles: Rc<RefCell<ProfileSearchState>>,
    lang: Language,
}

impl CommandPalette {
    pub fn build(action_tx: async_channel::Sender<UiAction>, lang: Language) -> Self {
        let backdrop = GtkBox::new(Orientation::Vertical, 0);
        backdrop.add_css_class("if-modal-backdrop");
        backdrop.set_hexpand(true);
        backdrop.set_vexpand(true);
        backdrop.set_halign(Align::Fill);
        backdrop.set_valign(Align::Fill);
        backdrop.set_visible(false);

        let card = GtkBox::new(Orientation::Vertical, 10);
        card.add_css_class("if-palette-card");
        card.set_halign(Align::Center);
        card.set_valign(Align::Start);
        card.set_margin_top(64);
        card.set_width_request(540);

        let header = GtkBox::new(Orientation::Horizontal, 8);
        let title = Label::new(Some(tr(
            lang,
            "Buscar comandos e perfis (Ctrl+K)",
            "Search commands and profiles (Ctrl+K)",
        )));
        title.add_css_class("if-drawer-title");
        title.set_hexpand(true);
        title.set_halign(Align::Start);
        header.append(&title);

        let close_btn = Button::with_label("✕");
        close_btn.add_css_class("if-icon-btn");
        header.append(&close_btn);
        card.append(&header);

        let entry = Entry::new();
        entry.set_placeholder_text(Some(tr(
            lang,
            "Digite um comando ou @perfil do Instagram...",
            "Type a command or @Instagram profile...",
        )));
        entry.add_css_class("if-search-entry");
        card.append(&entry);

        let list = ListBox::new();
        list.set_selection_mode(SelectionMode::Single);
        list.add_css_class("if-palette-list");

        let scroll = ScrolledWindow::builder()
            .min_content_height(260)
            .max_content_height(380)
            .child(&list)
            .build();
        card.append(&scroll);
        backdrop.append(&card);

        let filtered_actions: Rc<RefCell<Vec<Option<UiAction>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let search_seq = Rc::new(Cell::new(0u64));
        let active_request_id = Rc::new(RefCell::new(String::new()));
        let last_profiles = Rc::new(RefCell::new(ProfileSearchState::default()));

        let palette = Self {
            backdrop: backdrop.clone(),
            entry: entry.clone(),
            list: list.clone(),
            filtered_actions: filtered_actions.clone(),
            action_tx: action_tx.clone(),
            search_seq,
            active_request_id,
            last_profiles,
            lang,
        };

        // Close button
        {
            let p = palette.clone();
            close_btn.connect_clicked(move |_| p.hide());
        }

        // Filter commands & trigger debounced Instagram profile search on text change
        {
            let p = palette.clone();
            entry.connect_changed(move |e| {
                let raw = e.text().to_string();
                p.on_query_changed(&raw);
            });
        }

        // Execute selected match on Enter
        {
            let p = palette.clone();
            let tx = action_tx.clone();
            entry.connect_activate(move |_| {
                let selected_idx = p
                    .list
                    .selected_row()
                    .map(|r| r.index() as usize)
                    .unwrap_or(0);
                let action = p
                    .filtered_actions
                    .borrow()
                    .get(selected_idx)
                    .and_then(|opt| opt.clone())
                    .or_else(|| {
                        p.filtered_actions
                            .borrow()
                            .iter()
                            .find_map(|opt| opt.clone())
                    });
                if let Some(act) = action {
                    p.hide();
                    let _ = tx.try_send(act);
                }
            });
        }

        // Row activation
        {
            let p = palette.clone();
            let tx = action_tx.clone();
            list.connect_row_activated(move |_, row| {
                let idx = row.index() as usize;
                let action = p
                    .filtered_actions
                    .borrow()
                    .get(idx)
                    .and_then(|opt| opt.clone());
                if let Some(act) = action {
                    p.hide();
                    let _ = tx.try_send(act);
                }
            });
        }

        // Escape key closes palette
        let key_ctrl = EventControllerKey::new();
        {
            let p = palette.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, _| {
                if key == gdk4::Key::Escape {
                    p.hide();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        backdrop.add_controller(key_ctrl);

        palette.populate("");
        palette
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.backdrop.clone().upcast()
    }

    pub fn show(&self) {
        self.entry.set_text("");
        *self.last_profiles.borrow_mut() = ProfileSearchState::default();
        self.populate("");
        self.backdrop.set_visible(true);
        self.entry.grab_focus();
    }

    pub fn hide(&self) {
        self.backdrop.set_visible(false);
    }

    pub fn toggle(&self) {
        if self.backdrop.is_visible() {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn set_profile_results(
        &self,
        request_id: &str,
        query: &str,
        profiles: &[IgSearchProfile],
        error: Option<&str>,
    ) {
        if self.active_request_id.borrow().as_str() != request_id {
            return;
        }
        *self.last_profiles.borrow_mut() = ProfileSearchState {
            query: query.to_owned(),
            profiles: profiles.to_vec(),
            error: error.map(str::to_owned),
            loading: false,
        };
        let current = self.entry.text().to_string();
        self.populate(&current);
    }

    fn on_query_changed(&self, raw: &str) {
        let cleaned = raw.trim().trim_start_matches('@').to_owned();
        let next_seq = self.search_seq.get().wrapping_add(1);
        self.search_seq.set(next_seq);

        if cleaned.len() < 2 {
            self.active_request_id.borrow_mut().clear();
            *self.last_profiles.borrow_mut() = ProfileSearchState::default();
            self.populate(raw);
            return;
        }

        let req_id = format!("igsearch-{next_seq}");
        *self.active_request_id.borrow_mut() = req_id.clone();
        *self.last_profiles.borrow_mut() = ProfileSearchState {
            query: cleaned.clone(),
            profiles: Vec::new(),
            error: None,
            loading: true,
        };
        self.populate(raw);

        let seq_c = self.search_seq.clone();
        let tx = self.action_tx.clone();
        let query_c = cleaned;
        glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if seq_c.get() != next_seq {
                return;
            }
            let _ = tx.try_send(UiAction::SearchIgProfiles {
                request_id: req_id,
                query: query_c,
            });
        });
    }

    fn populate(&self, query: &str) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let mut actions = self.filtered_actions.borrow_mut();
        actions.clear();

        let q = query.trim().to_ascii_lowercase();
        let cleaned_handle = q.trim_start_matches('@');
        let mut cmd_matches = 0usize;

        for cmd in default_commands(self.lang) {
            let haystack = format!(
                "{} {} {}",
                cmd.title.to_ascii_lowercase(),
                cmd.subtitle.to_ascii_lowercase(),
                cmd.keywords.to_ascii_lowercase()
            );
            if !q.is_empty() && !haystack.contains(&q) {
                continue;
            }
            let row_box = GtkBox::new(Orientation::Vertical, 2);
            row_box.set_margin_top(6);
            row_box.set_margin_bottom(6);
            row_box.set_margin_start(10);
            row_box.set_margin_end(10);

            let title = Label::new(Some(cmd.title));
            title.add_css_class("if-palette-item-title");
            title.set_halign(Align::Start);

            let sub = Label::new(Some(cmd.subtitle));
            sub.add_css_class("if-muted-label");
            sub.set_halign(Align::Start);

            row_box.append(&title);
            row_box.append(&sub);

            let row = ListBoxRow::new();
            row.set_child(Some(&row_box));
            self.list.append(&row);
            actions.push(Some(cmd.action));
            cmd_matches += 1;
        }

        // Show Instagram profiles when searching (especially when no commands match,
        // or alongside commands for queries >= 2 chars).
        if cleaned_handle.len() >= 2 {
            let ProfileSearchState {
                query: prof_q,
                profiles,
                error: err,
                loading,
            } = self.last_profiles.borrow().clone();
            let same_query = prof_q.eq_ignore_ascii_case(cleaned_handle);

            if same_query && (loading || !profiles.is_empty() || err.is_some() || cmd_matches == 0)
            {
                let sec_lbl = Label::new(Some(tr(
                    self.lang,
                    "Perfis do Instagram",
                    "Instagram profiles",
                )));
                sec_lbl.add_css_class("if-section-title");
                sec_lbl.set_halign(Align::Start);
                sec_lbl.set_margin_top(6);
                sec_lbl.set_margin_bottom(2);
                sec_lbl.set_margin_start(10);
                let sec_row = ListBoxRow::new();
                sec_row.set_selectable(false);
                sec_row.set_activatable(false);
                sec_row.set_child(Some(&sec_lbl));
                self.list.append(&sec_row);
                actions.push(None);

                if loading {
                    let lbl = Label::new(Some(tr(
                        self.lang,
                        "Buscando perfis no Instagram...",
                        "Searching Instagram profiles...",
                    )));
                    lbl.add_css_class("if-muted-label");
                    lbl.set_halign(Align::Start);
                    lbl.set_margin_top(6);
                    lbl.set_margin_bottom(6);
                    lbl.set_margin_start(10);
                    let row = ListBoxRow::new();
                    row.set_selectable(false);
                    row.set_activatable(false);
                    row.set_child(Some(&lbl));
                    self.list.append(&row);
                    actions.push(None);
                } else if !profiles.is_empty() {
                    for prof in profiles {
                        let row_box = GtkBox::new(Orientation::Vertical, 2);
                        row_box.set_margin_top(6);
                        row_box.set_margin_bottom(6);
                        row_box.set_margin_start(10);
                        row_box.set_margin_end(10);

                        let title_text = if prof.is_verified {
                            format!("@{} ✓", prof.username)
                        } else {
                            format!("@{}", prof.username)
                        };
                        let title = Label::new(Some(&title_text));
                        title.add_css_class("if-palette-item-title");
                        title.set_halign(Align::Start);

                        let sub_text = if prof.full_name.trim().is_empty() {
                            format!(
                                "{} instagram.com/{}/",
                                tr(self.lang, "Abrir perfil", "Open profile"),
                                prof.username
                            )
                        } else {
                            prof.full_name.clone()
                        };
                        let sub = Label::new(Some(&sub_text));
                        sub.add_css_class("if-muted-label");
                        sub.set_halign(Align::Start);

                        row_box.append(&title);
                        row_box.append(&sub);

                        let row = ListBoxRow::new();
                        row.set_child(Some(&row_box));
                        self.list.append(&row);
                        actions.push(Some(UiAction::NavigateUrl(format!(
                            "https://www.instagram.com/{}/",
                            prof.username
                        ))));
                    }
                } else {
                    let msg = err.unwrap_or_else(|| {
                        format!(
                            "{} \"@{cleaned_handle}\".",
                            tr(
                                self.lang,
                                "Nenhum perfil encontrado para",
                                "No profile found for",
                            )
                        )
                    });
                    let lbl = Label::new(Some(&msg));
                    lbl.add_css_class("if-muted-label");
                    lbl.set_halign(Align::Start);
                    lbl.set_margin_top(6);
                    lbl.set_margin_bottom(6);
                    lbl.set_margin_start(10);
                    let row = ListBoxRow::new();
                    row.set_selectable(false);
                    row.set_activatable(false);
                    row.set_child(Some(&lbl));
                    self.list.append(&row);
                    actions.push(None);

                    let valid_handle = cleaned_handle.len() <= 30
                        && cleaned_handle
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                    if valid_handle {
                        let direct_box = GtkBox::new(Orientation::Vertical, 2);
                        direct_box.set_margin_top(6);
                        direct_box.set_margin_bottom(6);
                        direct_box.set_margin_start(10);
                        direct_box.set_margin_end(10);

                        let title = Label::new(Some(&format!(
                            "{} @{cleaned_handle}",
                            tr(self.lang, "Ir direto para", "Go directly to")
                        )));
                        title.add_css_class("if-palette-item-title");
                        title.set_halign(Align::Start);

                        let sub = Label::new(Some(&format!(
                            "{} https://www.instagram.com/{cleaned_handle}/",
                            tr(self.lang, "Abrir", "Open")
                        )));
                        sub.add_css_class("if-muted-label");
                        sub.set_halign(Align::Start);

                        direct_box.append(&title);
                        direct_box.append(&sub);

                        let direct_row = ListBoxRow::new();
                        direct_row.set_child(Some(&direct_box));
                        self.list.append(&direct_row);
                        actions.push(Some(UiAction::NavigateUrl(format!(
                            "https://www.instagram.com/{cleaned_handle}/"
                        ))));
                    }
                }
            }
        }

        for (idx, act) in actions.iter().enumerate() {
            if act.is_some()
                && let Some(row) = self.list.row_at_index(idx as i32)
            {
                self.list.select_row(Some(&row));
                break;
            }
        }
    }
}
