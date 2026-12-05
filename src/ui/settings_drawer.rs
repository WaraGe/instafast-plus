//! Categorized Settings Drawer covering all 8 InstaFast Plus feature groups:
//! 1. Privacidade e Modo Fantasma
//! 2. Download de Mídias
//! 3. Perfis e Seguidores
//! 4. Bloqueio de Anúncios
//! 5. Qualidade de Mídia
//! 6. Personalização da Interface
//! 7. Reprodução de Mídias
//! 8. Textos e Comunicação

use crate::core::config::{AppConfig, BUILTIN_THEME_IDS, Language, LockMethod};
use crate::core::crypto::hash_lock_secret;
use crate::core::i18n::tr;
use crate::ipc::UiAction;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, DropDown, Entry, FileDialog, Label, Orientation, PasswordEntry,
    ScrolledWindow, Separator, SpinButton, Stack, Switch,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
pub struct SettingsDrawer {
    root: GtkBox,
    stack: Stack,
    config: Rc<RefCell<AppConfig>>,
}

impl SettingsDrawer {
    pub fn build(
        parent_window: &gtk4::ApplicationWindow,
        config: Rc<RefCell<AppConfig>>,
        action_tx: async_channel::Sender<UiAction>,
    ) -> Self {
        let lang = config.borrow().language;
        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("if-drawer");
        root.set_width_request(520);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some(tr(lang, "Configurações", "Settings")));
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

        // Category selector chips (2 clean Instagram-style rows of 4)
        let stack = Stack::new();
        stack.set_vexpand(true);

        let categories = [
            ("privacy", tr(lang, "Privacidade", "Privacy")),
            ("downloads", tr(lang, "Downloads", "Downloads")),
            ("profiles", tr(lang, "Perfis", "Profiles")),
            ("ads", tr(lang, "Anúncios", "Ads")),
            ("quality", tr(lang, "Qualidade", "Quality")),
            ("ui", tr(lang, "Interface", "Interface")),
            ("playback", tr(lang, "Reprodução", "Playback")),
            ("text", tr(lang, "Chat & Texto", "Chat & Text")),
        ];

        let tabs_box = GtkBox::new(Orientation::Vertical, 6);
        let row1 = GtkBox::new(Orientation::Horizontal, 6);
        let row2 = GtkBox::new(Orientation::Horizontal, 6);
        let tab_buttons: Rc<RefCell<Vec<(String, Button)>>> = Rc::new(RefCell::new(Vec::new()));

        for (idx, (id, label)) in categories.iter().enumerate() {
            let btn = Button::with_label(label);
            btn.add_css_class("if-chip-btn");
            btn.set_hexpand(true);
            if idx == 0 {
                btn.add_css_class("active");
            }
            if idx < 4 {
                row1.append(&btn);
            } else {
                row2.append(&btn);
            }
            tab_buttons.borrow_mut().push(((*id).to_owned(), btn));
        }

        for (id, btn) in tab_buttons.borrow().iter() {
            let s = stack.clone();
            let id_owned = id.clone();
            let all_btns = tab_buttons.clone();
            btn.connect_clicked(move |_| {
                s.set_visible_child_name(&id_owned);
                for (bid, b) in all_btns.borrow().iter() {
                    if bid == &id_owned {
                        b.add_css_class("active");
                    } else {
                        b.remove_css_class("active");
                    }
                }
            });
        }

        tabs_box.append(&row1);
        tabs_box.append(&row2);
        root.append(&tabs_box);
        root.append(&Separator::new(Orientation::Horizontal));

        // Build all 8 pages
        stack.add_named(
            &wrap_scroll(build_privacy_page(&config, &action_tx)),
            Some("privacy"),
        );
        stack.add_named(
            &wrap_scroll(build_downloads_page(parent_window, &config, &action_tx)),
            Some("downloads"),
        );
        stack.add_named(
            &wrap_scroll(build_profiles_page(&config, &action_tx)),
            Some("profiles"),
        );
        stack.add_named(
            &wrap_scroll(build_ads_page(&config, &action_tx)),
            Some("ads"),
        );
        stack.add_named(
            &wrap_scroll(build_quality_page(&config, &action_tx)),
            Some("quality"),
        );
        stack.add_named(
            &wrap_scroll(build_ui_page(parent_window, &config, &action_tx)),
            Some("ui"),
        );
        stack.add_named(
            &wrap_scroll(build_playback_page(&config, &action_tx)),
            Some("playback"),
        );
        stack.add_named(
            &wrap_scroll(build_text_page(&config, &action_tx)),
            Some("text"),
        );

        stack.set_visible_child_name("privacy");
        root.append(&stack);

        Self {
            root,
            stack,
            config,
        }
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.root.clone().upcast()
    }

    pub fn select_tab(&self, tab: &str) {
        self.stack.set_visible_child_name(tab);
    }

    pub fn refresh(&self) {
        let _ = self.config.borrow();
    }
}

fn wrap_scroll(content: GtkBox) -> ScrolledWindow {
    content.set_margin_top(6);
    content.set_margin_bottom(14);
    content.set_margin_start(4);
    content.set_margin_end(8);
    ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .child(&content)
        .build()
}

fn section_heading(text: &str) -> Label {
    let lbl = Label::new(Some(text));
    lbl.add_css_class("if-section-title");
    lbl.set_halign(Align::Start);
    lbl.set_margin_top(6);
    lbl
}

fn emit_config(config: &Rc<RefCell<AppConfig>>, action_tx: &async_channel::Sender<UiAction>) {
    let snapshot = config.borrow().clone();
    let _ = action_tx.try_send(UiAction::ApplyConfig(Box::new(snapshot)));
}

fn add_toggle<F>(
    parent: &GtkBox,
    title: &str,
    subtitle: &str,
    initial: bool,
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
    setter: F,
) where
    F: Fn(&mut AppConfig, bool) + 'static,
{
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.add_css_class("if-setting-row");

    let texts = GtkBox::new(Orientation::Vertical, 2);
    texts.set_hexpand(true);

    let title_lbl = Label::new(Some(title));
    title_lbl.add_css_class("if-setting-title");
    title_lbl.set_halign(Align::Start);
    title_lbl.set_wrap(true);

    let sub_lbl = Label::new(Some(subtitle));
    sub_lbl.add_css_class("if-muted-label");
    sub_lbl.set_halign(Align::Start);
    sub_lbl.set_wrap(true);

    texts.append(&title_lbl);
    texts.append(&sub_lbl);

    let sw = Switch::new();
    sw.set_active(initial);
    sw.set_valign(Align::Center);

    let cfg = config.clone();
    let tx = action_tx.clone();
    sw.connect_state_set(move |_, active| {
        setter(&mut cfg.borrow_mut(), active);
        emit_config(&cfg, &tx);
        glib::Propagation::Proceed
    });

    row.append(&texts);
    row.append(&sw);
    parent.append(&row);
}

// ---------------------------------------------------------------------------
// 1. Privacidade e Modo Fantasma
// ---------------------------------------------------------------------------

fn build_privacy_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(lang, "Modo Fantasma", "Ghost Mode")));
    add_toggle(
        &page,
        tr(
            lang,
            "Visualizar Stories sem aparecer na lista (Ghost Story)",
            "View Stories without appearing in the viewer list (Ghost Story)",
        ),
        tr(
            lang,
            "Bloqueia recibos de visualização ao assistir Stories.",
            "Blocks read receipts when watching Stories.",
        ),
        c.ghost_story,
        config,
        action_tx,
        |cfg, v| cfg.ghost_story = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Entrar em Lives anonimamente (Ghost Live)",
            "Join Lives anonymously (Ghost Live)",
        ),
        tr(
            lang,
            "Oculta sua entrada e presença em transmissões ao vivo.",
            "Hides your join and presence in live broadcasts.",
        ),
        c.ghost_live,
        config,
        action_tx,
        |cfg, v| cfg.ghost_live = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Ler mensagens do Direct sem marcar como visto (Ghost Direct)",
            "Read Direct messages without marking them as seen (Ghost Direct)",
        ),
        tr(
            lang,
            "Impede envio automático de confirmação de leitura no Direct.",
            "Prevents automatic read-receipt sending in Direct.",
        ),
        c.ghost_direct,
        config,
        action_tx,
        |cfg, v| cfg.ghost_direct = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Ocultar status 'digitando...' (Anti-Typing)",
            "Hide 'typing...' status (Anti-Typing)",
        ),
        tr(
            lang,
            "Bloqueia envio do indicador de digitação no Direct.",
            "Blocks the typing indicator from being sent in Direct.",
        ),
        c.anti_typing,
        config,
        action_tx,
        |cfg, v| cfg.anti_typing = v,
    );
    add_toggle(
        &page,
        tr(lang, "Ocultar status online", "Hide online status"),
        tr(
            lang,
            "Não envia sinais de atividade/presença online.",
            "Stops sending online activity/presence signals.",
        ),
        c.hide_online_status,
        config,
        action_tx,
        |cfg, v| cfg.hide_online_status = v,
    );
    add_toggle(
        &page,
        tr(lang, "Ocultar última atividade", "Hide last activity"),
        tr(
            lang,
            "Esconde o horário da última atividade para outros usuários.",
            "Hides your last activity time from other users.",
        ),
        c.hide_last_activity,
        config,
        action_tx,
        |cfg, v| cfg.hide_last_activity = v,
    );
    add_toggle(
        &page,
        tr(lang, "Marcar como lido manualmente", "Manual mark as read"),
        tr(
            lang,
            "Adiciona botão manual para marcar uma conversa do Direct como lida.",
            "Adds a manual button to mark a Direct conversation as read.",
        ),
        c.manual_mark_read,
        config,
        action_tx,
        |cfg, v| cfg.manual_mark_read = v,
    );
    add_toggle(
        &page,
        tr(lang, "Anti-Delete no Direct", "Anti-Delete in Direct"),
        tr(
            lang,
            "Preserva mensagens apagadas no Cofre criptografado local.",
            "Preserves deleted messages in the local encrypted Vault.",
        ),
        c.anti_delete,
        config,
        action_tx,
        |cfg, v| cfg.anti_delete = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading(tr(
        lang,
        "Bloqueio do Aplicativo e Conversas",
        "App Lock & Chats",
    )));

    add_toggle(
        &page,
        tr(
            lang,
            "Ativar bloqueio do aplicativo (App Lock)",
            "Enable App Lock",
        ),
        tr(
            lang,
            "Exige PIN ou senha ao abrir ou após inatividade.",
            "Requires a PIN or password on launch or after inactivity.",
        ),
        c.app_lock_enabled,
        config,
        action_tx,
        |cfg, v| cfg.app_lock_enabled = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Desbloqueio biométrico (fprintd / polkit)",
            "Biometric unlock (fprintd / polkit)",
        ),
        tr(
            lang,
            "Permite desbloquear com impressão digital quando disponível no sistema.",
            "Allows fingerprint unlock when available on the system.",
        ),
        c.biometric_unlock_enabled,
        config,
        action_tx,
        |cfg, v| cfg.biometric_unlock_enabled = v,
    );

    // Auto-lock minutes
    let auto_row = GtkBox::new(Orientation::Horizontal, 10);
    auto_row.add_css_class("if-setting-row");
    let auto_lbl = Label::new(Some(tr(
        lang,
        "Bloqueio automático (minutos, 0 = desativado)",
        "Auto-lock (minutes, 0 = off)",
    )));
    auto_lbl.set_hexpand(true);
    auto_lbl.set_halign(Align::Start);
    let spin = SpinButton::with_range(0.0, 240.0, 1.0);
    spin.set_value(c.auto_lock_minutes as f64);
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        spin.connect_value_changed(move |s| {
            cfg.borrow_mut().auto_lock_minutes = s.value() as u32;
            emit_config(&cfg, &tx);
        });
    }
    auto_row.append(&auto_lbl);
    auto_row.append(&spin);
    page.append(&auto_row);

    // Set App Lock PIN / Password
    let pin_box = GtkBox::new(Orientation::Horizontal, 6);
    let pin_entry = PasswordEntry::new();
    pin_entry.set_placeholder_text(Some(tr(
        lang,
        "Novo PIN ou senha do App Lock...",
        "New App Lock PIN or password...",
    )));
    pin_entry.set_hexpand(true);
    pin_entry.set_show_peek_icon(true);

    let save_pin_btn = Button::with_label(tr(lang, "Definir PIN", "Set PIN"));
    save_pin_btn.add_css_class("if-secondary-btn");
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        let entry = pin_entry.clone();
        save_pin_btn.connect_clicked(move |_| {
            let lang = cfg.borrow().language;
            let secret = entry.text().to_string();
            if secret.len() < 4 {
                let _ = tx.try_send(UiAction::ShowToast {
                    message: tr(
                        lang,
                        "Use pelo menos 4 caracteres para o PIN/senha.",
                        "Use at least 4 characters for the PIN/password.",
                    )
                    .to_owned(),
                    level: "warn".to_owned(),
                });
                return;
            }
            let method = if secret.chars().all(|ch| ch.is_ascii_digit()) {
                LockMethod::Pin
            } else {
                LockMethod::Password
            };
            match hash_lock_secret(method, &secret) {
                Ok(verifier) => {
                    {
                        let mut guard = cfg.borrow_mut();
                        guard.app_lock_verifier = Some(verifier.clone());
                        guard.chat_lock_verifier = Some(verifier);
                        guard.app_lock_method = method;
                        guard.chat_lock_method = method;
                        guard.app_lock_enabled = true;
                    }
                    entry.set_text("");
                    emit_config(&cfg, &tx);
                    let _ = tx.try_send(UiAction::ShowToast {
                        message: tr(
                            lang,
                            "PIN/senha de bloqueio configurado com sucesso.",
                            "Lock PIN/password configured successfully.",
                        )
                        .to_owned(),
                        level: "success".to_owned(),
                    });
                }
                Err(err) => {
                    let _ = tx.try_send(UiAction::ShowToast {
                        message: if lang == Language::En {
                            format!("Error saving PIN: {err}")
                        } else {
                            format!("Erro ao salvar PIN: {err}")
                        },
                        level: "error".to_owned(),
                    });
                }
            }
        });
    }
    pin_box.append(&pin_entry);
    pin_box.append(&save_pin_btn);
    page.append(&pin_box);

    page
}

// ---------------------------------------------------------------------------
// 2. Download de Mídias
// ---------------------------------------------------------------------------

fn build_downloads_page(
    parent_window: &gtk4::ApplicationWindow,
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(lang, "Tipos de Mídia", "Media Types")));
    add_toggle(
        &page,
        tr(lang, "Baixar fotos do Feed", "Download Feed photos"),
        tr(
            lang,
            "Botão de download em imagens do Feed.",
            "Download button on Feed images.",
        ),
        c.download_feed_photos,
        config,
        action_tx,
        |cfg, v| cfg.download_feed_photos = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar vídeos do Feed", "Download Feed videos"),
        tr(
            lang,
            "Botão de download em vídeos do Feed.",
            "Download button on Feed videos.",
        ),
        c.download_feed_videos,
        config,
        action_tx,
        |cfg, v| cfg.download_feed_videos = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar Reels", "Download Reels"),
        tr(
            lang,
            "Permite salvar Reels em resolução máxima.",
            "Lets you save Reels at maximum resolution.",
        ),
        c.download_reels,
        config,
        action_tx,
        |cfg, v| cfg.download_reels = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar Stories", "Download Stories"),
        tr(
            lang,
            "Baixa fotos e vídeos de Stories.",
            "Downloads Story photos and videos.",
        ),
        c.download_stories,
        config,
        action_tx,
        |cfg, v| cfg.download_stories = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Baixar Stories com música (mux FFmpeg)",
            "Download Stories with music (FFmpeg mux)",
        ),
        tr(
            lang,
            "Combina faixas separadas de vídeo e áudio quando disponíveis.",
            "Combines separate video and audio tracks when available.",
        ),
        c.download_stories_with_music,
        config,
        action_tx,
        |cfg, v| cfg.download_stories_with_music = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Baixar Destaques (Highlights)",
            "Download Highlights",
        ),
        tr(
            lang,
            "Salva itens dos Destaques de perfis.",
            "Saves items from profile Highlights.",
        ),
        c.download_highlights,
        config,
        action_tx,
        |cfg, v| cfg.download_highlights = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar vídeos IGTV", "Download IGTV videos"),
        tr(
            lang,
            "Permite download de vídeos longos / IGTV.",
            "Enables downloads of long videos / IGTV.",
        ),
        c.download_igtv,
        config,
        action_tx,
        |cfg, v| cfg.download_igtv = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar fotos de perfil", "Download profile pictures"),
        tr(
            lang,
            "Baixa avatares em alta resolução.",
            "Downloads high-resolution avatars.",
        ),
        c.download_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.download_profile_pics = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Baixar carrosséis completos",
            "Download full carousels",
        ),
        tr(
            lang,
            "Permite baixar todas as mídias de uma publicação em carrossel.",
            "Lets you download every media item in a carousel post.",
        ),
        c.download_carousels,
        config,
        action_tx,
        |cfg, v| cfg.download_carousels = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Baixar fotos e vídeos do Direct",
            "Download Direct photos and videos",
        ),
        tr(
            lang,
            "Adiciona botão de download nas mídias recebidas no Direct.",
            "Adds a download button to media received in Direct.",
        ),
        c.download_direct_media,
        config,
        action_tx,
        |cfg, v| cfg.download_direct_media = v,
    );
    add_toggle(
        &page,
        tr(lang, "Baixar mensagens de áudio", "Download audio messages"),
        tr(
            lang,
            "Salva notas de voz do Direct localmente.",
            "Saves Direct voice notes locally.",
        ),
        c.download_audio_messages,
        config,
        action_tx,
        |cfg, v| cfg.download_audio_messages = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Capturar mídia de visualização única (Anti-View Once)",
            "Capture view-once media (Anti-View Once)",
        ),
        tr(
            lang,
            "Salva fotos/vídeos efêmeros do Direct no Cofre.",
            "Saves ephemeral Direct photos/videos to the Vault.",
        ),
        c.anti_view_once_download,
        config,
        action_tx,
        |cfg, v| cfg.anti_view_once_download = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Fallback via API móvel para View Once (sob demanda)",
            "Mobile API fallback for View Once (on demand)",
        ),
        tr(
            lang,
            "Só executa ao clicar manualmente quando a captura passiva na web não liberar a mídia, com intervalo mínimo (15s) e proteção contra checkpoint.",
            "Runs only on manual click when passive web capture cannot retrieve the media, with a 15s cooldown and checkpoint protection.",
        ),
        c.view_once_mobile_fallback,
        config,
        action_tx,
        |cfg, v| cfg.view_once_mobile_fallback = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading(tr(
        lang,
        "Atalhos e Pasta de Destino",
        "Shortcuts & Destination Folder",
    )));

    add_toggle(
        &page,
        tr(lang, "Download com toque triplo", "Triple-tap download"),
        tr(
            lang,
            "Dê três cliques rápidos em qualquer foto, vídeo ou Reel para baixar.",
            "Quickly click three times on any photo, video, or Reel to download it.",
        ),
        c.triple_tap_download,
        config,
        action_tx,
        |cfg, v| cfg.triple_tap_download = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Sempre baixar em resolução máxima",
            "Always download at maximum resolution",
        ),
        tr(
            lang,
            "Seleciona a maior variante disponível no srcset/streams.",
            "Picks the largest variant available in srcset/streams.",
        ),
        c.download_max_resolution,
        config,
        action_tx,
        |cfg, v| cfg.download_max_resolution = v,
    );

    // Download folder picker
    let dir_row = GtkBox::new(Orientation::Horizontal, 8);
    dir_row.add_css_class("if-setting-row");
    let dir_label = Label::new(Some(&c.download_dir.display().to_string()));
    dir_label.set_hexpand(true);
    dir_label.set_halign(Align::Start);
    dir_label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);

    let pick_btn = Button::with_label(tr(lang, "Escolher pasta...", "Choose folder..."));
    pick_btn.add_css_class("if-secondary-btn");
    {
        let win = parent_window.clone();
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = dir_label.clone();
        pick_btn.connect_clicked(move |_| {
            let lang = cfg.borrow().language;
            let dialog = FileDialog::builder()
                .title(tr(
                    lang,
                    "Selecionar pasta de downloads",
                    "Select downloads folder",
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
                    cfg_c.borrow_mut().download_dir = path;
                    emit_config(&cfg_c, &tx_c);
                }
            });
        });
    }
    dir_row.append(&dir_label);
    dir_row.append(&pick_btn);
    page.append(&dir_row);

    page
}

// ---------------------------------------------------------------------------
// 3. Perfis e Seguidores
// ---------------------------------------------------------------------------

fn build_profiles_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(
        lang,
        "Seguidores & Análise",
        "Followers & Analytics",
    )));
    add_toggle(
        &page,
        tr(
            lang,
            "Unfollow Tracker (quem deixou de seguir)",
            "Unfollow Tracker (who unfollowed you)",
        ),
        tr(
            lang,
            "Compara snapshots locais e registra quem deixou de seguir você.",
            "Compares local snapshots and records who unfollowed you.",
        ),
        c.unfollow_tracker_enabled,
        config,
        action_tx,
        |cfg, v| cfg.unfollow_tracker_enabled = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Indicador 'Segue você' nos perfis",
            "'Follows you' indicator on profiles",
        ),
        tr(
            lang,
            "Exibe selo indicando se o perfil visitado segue sua conta.",
            "Shows a badge indicating whether the visited profile follows you.",
        ),
        c.follows_you_indicator,
        config,
        action_tx,
        |cfg, v| cfg.follows_you_indicator = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Detector de seguidores não recíprocos",
            "Non-reciprocal follower detector",
        ),
        tr(
            lang,
            "Lista perfis que você segue e não seguem de volta.",
            "Lists profiles you follow that don't follow you back.",
        ),
        c.non_reciprocal_detector,
        config,
        action_tx,
        |cfg, v| cfg.non_reciprocal_detector = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading(tr(
        lang,
        "Ferramentas de Perfil",
        "Profile Tools",
    )));
    add_toggle(
        &page,
        tr(lang, "Zoom em fotos de perfil", "Zoom profile pictures"),
        tr(
            lang,
            "Abre a foto de perfil em modal ampliado ao clicar/segurar.",
            "Opens an enlarged profile picture modal on click/press-and-hold.",
        ),
        c.zoom_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.zoom_profile_pics = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Foto de perfil em resolução máxima",
            "Max-resolution profile picture",
        ),
        tr(
            lang,
            "Carrega a versão HD da foto de perfil ao ampliar ou baixar.",
            "Loads the HD version of profile pictures when zooming or downloading.",
        ),
        c.max_res_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.max_res_profile_pics = v,
    );
    add_toggle(
        &page,
        tr(lang, "Copiar biografia", "Copy bio"),
        tr(
            lang,
            "Adiciona botão rápido para copiar a bio de qualquer perfil.",
            "Adds a quick button to copy any profile's bio.",
        ),
        c.copy_bio,
        config,
        action_tx,
        |cfg, v| cfg.copy_bio = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Copiar nome de usuário (@username)",
            "Copy username (@username)",
        ),
        tr(
            lang,
            "Adiciona botão para copiar o @username do perfil.",
            "Adds a button to copy the profile's @username.",
        ),
        c.copy_username,
        config,
        action_tx,
        |cfg, v| cfg.copy_username = v,
    );

    page
}

// ---------------------------------------------------------------------------
// 4. Bloqueio de Anúncios
// ---------------------------------------------------------------------------

fn build_ads_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(
        lang,
        "Bloqueio de Anúncios e Patrocinados",
        "Ad & Sponsored Content Blocking",
    )));
    add_toggle(
        &page,
        tr(lang, "Bloquear anúncios no Feed", "Block Feed ads"),
        tr(
            lang,
            "Remove cards publicitários no Feed principal.",
            "Removes ad cards from the main Feed.",
        ),
        c.block_feed_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_feed_ads = v,
    );
    add_toggle(
        &page,
        tr(lang, "Bloquear anúncios nos Stories", "Block Story ads"),
        tr(
            lang,
            "Filtra anúncios inseridos entre Stories.",
            "Filters ads inserted between Stories.",
        ),
        c.block_story_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_story_ads = v,
    );
    add_toggle(
        &page,
        tr(lang, "Bloquear anúncios nos Reels", "Block Reels ads"),
        tr(
            lang,
            "Oculta Reels patrocinados durante a rolagem.",
            "Hides sponsored Reels while scrolling.",
        ),
        c.block_reels_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_reels_ads = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Bloquear anúncios de compras (Shopping)",
            "Block Shopping ads",
        ),
        tr(
            lang,
            "Remove blocos promocionais de loja e tags de produto.",
            "Removes shopping promo blocks and product tags.",
        ),
        c.block_shopping_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_shopping_ads = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Ocultar publicações patrocinadas",
            "Hide sponsored posts",
        ),
        tr(
            lang,
            "Remove posts marcados como Patrocinado / Sponsored.",
            "Removes posts marked as Sponsored.",
        ),
        c.hide_sponsored_posts,
        config,
        action_tx,
        |cfg, v| cfg.hide_sponsored_posts = v,
    );

    page
}

// ---------------------------------------------------------------------------
// 5. Qualidade de Mídia
// ---------------------------------------------------------------------------

fn build_quality_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(
        lang,
        "Upload e Qualidade Visual",
        "Upload & Visual Quality",
    )));
    add_toggle(
        &page,
        tr(
            lang,
            "Upload de fotos em qualidade máxima",
            "Maximum-quality photo upload",
        ),
        tr(
            lang,
            "Evita compressão agressiva ao enviar imagens.",
            "Avoids aggressive compression when uploading images.",
        ),
        c.hq_photo_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_photo_upload = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Upload de Stories em alta qualidade",
            "High-quality Story upload",
        ),
        tr(
            lang,
            "Preserva nitidez e bitrate ao publicar Stories.",
            "Preserves sharpness and bitrate when posting Stories.",
        ),
        c.hq_story_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_story_upload = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Upload de Reels em alta qualidade",
            "High-quality Reels upload",
        ),
        tr(
            lang,
            "Mantém maior taxa de bits e resolução nos Reels.",
            "Keeps higher bitrate and resolution in Reels.",
        ),
        c.hq_reels_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_reels_upload = v,
    );
    add_toggle(
        &page,
        tr(lang, "Melhorar qualidade da câmera", "Improve camera quality"),
        tr(
            lang,
            "Solicita resolução máxima de captura de vídeo/foto.",
            "Requests maximum photo/video capture resolution.",
        ),
        c.enhanced_camera_quality,
        config,
        action_tx,
        |cfg, v| cfg.enhanced_camera_quality = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Desativar recorte automático de imagens",
            "Disable automatic image cropping",
        ),
        tr(
            lang,
            "Mantém proporção original sem corte forçado.",
            "Keeps the original aspect ratio without forced cropping.",
        ),
        c.disable_auto_crop,
        config,
        action_tx,
        |cfg, v| cfg.disable_auto_crop = v,
    );
    add_toggle(
        &page,
        tr(lang, "Stories em tela cheia", "Fullscreen Stories"),
        tr(
            lang,
            "Expande o player de Stories para ocupar toda a altura disponível.",
            "Expands the Stories player to fill the available height.",
        ),
        c.fullscreen_stories,
        config,
        action_tx,
        |cfg, v| cfg.fullscreen_stories = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Estender limite de duração de Stories",
            "Extend Story duration limit",
        ),
        tr(
            lang,
            "Remove restrição artificial de duração de segmento no cliente web.",
            "Removes the artificial segment-duration limit in the web client.",
        ),
        c.extend_story_duration,
        config,
        action_tx,
        |cfg, v| cfg.extend_story_duration = v,
    );

    page
}

// ---------------------------------------------------------------------------
// 6. Personalização da Interface
// ---------------------------------------------------------------------------

fn build_ui_page(
    parent_window: &gtk4::ApplicationWindow,
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    // Interface language (takes effect after the automatic restart)
    page.append(&section_heading(tr(lang, "Idioma", "Language")));
    let language_row = GtkBox::new(Orientation::Horizontal, 10);
    language_row.add_css_class("if-setting-row");
    let language_texts = GtkBox::new(Orientation::Vertical, 2);
    language_texts.set_hexpand(true);
    let language_lbl = Label::new(Some(tr(
        lang,
        "Idioma da interface",
        "Interface language",
    )));
    language_lbl.add_css_class("if-setting-title");
    language_lbl.set_halign(Align::Start);
    let language_hint = Label::new(Some(tr(
        lang,
        "O aplicativo reinicia automaticamente para aplicar o novo idioma.",
        "The app restarts automatically to apply the new language.",
    )));
    language_hint.add_css_class("if-muted-label");
    language_hint.set_halign(Align::Start);
    language_hint.set_wrap(true);
    language_texts.append(&language_lbl);
    language_texts.append(&language_hint);
    let language_labels = ["Português (Brasil)", "English"];
    let language_dd = DropDown::from_strings(&language_labels);
    language_dd.set_selected(match c.language {
        Language::PtBr => 0,
        Language::En => 1,
    });
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        language_dd.connect_selected_notify(move |dd| {
            let language = match dd.selected() {
                1 => Language::En,
                _ => Language::PtBr,
            };
            let changed = {
                let mut guard = cfg.borrow_mut();
                if guard.language == language {
                    false
                } else {
                    guard.language = language;
                    true
                }
            };
            if changed {
                emit_config(&cfg, &tx);
            }
        });
    }
    language_dd.set_valign(Align::Center);
    language_row.append(&language_texts);
    language_row.append(&language_dd);
    page.append(&language_row);
    page.append(&Separator::new(Orientation::Horizontal));

    page.append(&section_heading(tr(lang, "Tema e Cores", "Theme & Colors")));

    // Theme selector
    let theme_row = GtkBox::new(Orientation::Horizontal, 10);
    theme_row.add_css_class("if-setting-row");
    let theme_lbl = Label::new(Some(tr(lang, "Tema da interface", "Interface theme")));
    theme_lbl.set_hexpand(true);
    theme_lbl.set_halign(Align::Start);

    let theme_labels = [
        tr(lang, "Instagram Escuro (Padrão)", "Instagram Dark (Default)"),
        tr(lang, "Instagram Claro", "Instagram Light"),
        tr(lang, "AMOLED Preto Puro", "Pure Black AMOLED"),
        tr(lang, "AMOLED Crimson (ZapFast)", "AMOLED Crimson (ZapFast)"),
        tr(lang, "Sunset Gradiente", "Sunset Gradient"),
        tr(lang, "Ocean Azul", "Ocean Blue"),
        tr(lang, "Nord", "Nord"),
        tr(lang, "Personalizado", "Custom"),
    ];
    let theme_dropdown = DropDown::from_strings(&theme_labels);
    let current_idx = BUILTIN_THEME_IDS
        .iter()
        .position(|id| *id == c.theme_id)
        .unwrap_or(0) as u32;
    theme_dropdown.set_selected(current_idx);
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        theme_dropdown.connect_selected_notify(move |dd| {
            let idx = dd.selected() as usize;
            if let Some(theme_id) = BUILTIN_THEME_IDS.get(idx) {
                cfg.borrow_mut().theme_id = (*theme_id).to_owned();
                emit_config(&cfg, &tx);
            }
        });
    }
    theme_row.append(&theme_lbl);
    theme_row.append(&theme_dropdown);
    page.append(&theme_row);

    // Custom font family
    let font_row = GtkBox::new(Orientation::Horizontal, 8);
    font_row.add_css_class("if-setting-row");
    let font_entry = Entry::new();
    font_entry.set_placeholder_text(Some(tr(
        lang,
        "Fonte personalizada (ex.: Inter, JetBrains Mono)",
        "Custom font (e.g. Inter, JetBrains Mono)",
    )));
    font_entry.set_text(&c.custom_font_family);
    font_entry.set_hexpand(true);
    let apply_font_btn = Button::with_label(tr(lang, "Aplicar", "Apply"));
    apply_font_btn.add_css_class("if-secondary-btn");
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        let entry = font_entry.clone();
        apply_font_btn.connect_clicked(move |_| {
            cfg.borrow_mut().custom_font_family = entry.text().trim().to_owned();
            emit_config(&cfg, &tx);
        });
    }
    font_row.append(&font_entry);
    font_row.append(&apply_font_btn);
    page.append(&font_row);

    // Direct wallpaper picker
    let wp_row = GtkBox::new(Orientation::Horizontal, 8);
    wp_row.add_css_class("if-setting-row");
    let wp_empty = tr(lang, "Nenhum papel de parede no Direct", "No Direct wallpaper");
    let wp_text = c
        .direct_wallpaper_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| wp_empty.to_owned());
    let wp_lbl = Label::new(Some(&wp_text));
    wp_lbl.set_hexpand(true);
    wp_lbl.set_halign(Align::Start);
    wp_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);

    let wp_pick = Button::with_label(tr(lang, "Papel de parede...", "Wallpaper..."));
    wp_pick.add_css_class("if-secondary-btn");
    {
        let win = parent_window.clone();
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = wp_lbl.clone();
        wp_pick.connect_clicked(move |_| {
            let lang = cfg.borrow().language;
            let dialog = FileDialog::builder()
                .title(tr(
                    lang,
                    "Escolher papel de parede para o Direct",
                    "Choose a Direct wallpaper",
                ))
                .build();
            let cfg_c = cfg.clone();
            let tx_c = tx.clone();
            let lbl_c = lbl.clone();
            dialog.open(Some(&win), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    lbl_c.set_text(&path.display().to_string());
                    cfg_c.borrow_mut().direct_wallpaper_path = Some(path);
                    emit_config(&cfg_c, &tx_c);
                }
            });
        });
    }
    let wp_clear = Button::with_label(tr(lang, "Limpar", "Clear"));
    wp_clear.add_css_class("if-icon-btn");
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = wp_lbl.clone();
        wp_clear.connect_clicked(move |_| {
            let lang = cfg.borrow().language;
            lbl.set_text(tr(
                lang,
                "Nenhum papel de parede no Direct",
                "No Direct wallpaper",
            ));
            cfg.borrow_mut().direct_wallpaper_path = None;
            emit_config(&cfg, &tx);
        });
    }
    wp_row.append(&wp_lbl);
    wp_row.append(&wp_pick);
    wp_row.append(&wp_clear);
    page.append(&wp_row);

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading(tr(lang, "Barras e Gestos", "Bars & Gestures")));

    add_toggle(
        &page,
        tr(
            lang,
            "Personalizar barra superior (modo compacto)",
            "Customize top bar (compact mode)",
        ),
        tr(
            lang,
            "Compacta a barra superior da janela.",
            "Makes the window top bar compact.",
        ),
        c.customize_top_bar,
        config,
        action_tx,
        |cfg, v| cfg.customize_top_bar = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Personalizar barra de navegação (rail compacto)",
            "Customize navigation bar (compact rail)",
        ),
        tr(
            lang,
            "Reduz a largura da barra lateral de navegação.",
            "Reduces the navigation sidebar width.",
        ),
        c.customize_nav_bar,
        config,
        action_tx,
        |cfg, v| cfg.customize_nav_bar = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Ocultar botão de tema na barra lateral",
            "Hide theme button in the sidebar",
        ),
        tr(
            lang,
            "Remove o atalho rápido de troca de tema.",
            "Removes the quick theme toggle shortcut.",
        ),
        c.hide_theme_button,
        config,
        action_tx,
        |cfg, v| cfg.hide_theme_button = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Desativar curtida com toque duplo",
            "Disable double-tap like",
        ),
        tr(
            lang,
            "Evita curtir posts acidentalmente ao dar duplo clique.",
            "Prevents accidentally liking posts on double-click.",
        ),
        c.disable_double_tap_like,
        config,
        action_tx,
        |cfg, v| cfg.disable_double_tap_like = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Desativar gesto de deslizar para câmera",
            "Disable swipe-to-camera gesture",
        ),
        tr(
            lang,
            "Bloqueia gestos laterais que abrem a câmera.",
            "Blocks sideways gestures that open the camera.",
        ),
        c.disable_camera_swipe,
        config,
        action_tx,
        |cfg, v| cfg.disable_camera_swipe = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Desativar gesto de deslizar para Direct",
            "Disable swipe-to-Direct gesture",
        ),
        tr(
            lang,
            "Evita abrir o Direct acidentalmente por gesto lateral.",
            "Prevents accidentally opening Direct with a side gesture.",
        ),
        c.disable_direct_swipe,
        config,
        action_tx,
        |cfg, v| cfg.disable_direct_swipe = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Zoom em imagens ao pressionar e segurar",
            "Press-and-hold to zoom images",
        ),
        tr(
            lang,
            "Pressione e segure em qualquer foto do Feed para ampliar.",
            "Press and hold any Feed photo to zoom.",
        ),
        c.long_press_zoom_images,
        config,
        action_tx,
        |cfg, v| cfg.long_press_zoom_images = v,
    );

    page
}

// ---------------------------------------------------------------------------
// 7. Reprodução de Mídias
// ---------------------------------------------------------------------------

fn build_playback_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(
        lang,
        "Controles de Vídeo, Reels e Stories",
        "Video, Reels & Stories Controls",
    )));
    add_toggle(
        &page,
        tr(lang, "Barra de progresso em vídeos", "Video progress bar"),
        tr(
            lang,
            "Mostra linha do tempo e duração nos vídeos do Feed e Reels.",
            "Shows timeline and duration on Feed and Reels videos.",
        ),
        c.video_progress_bar,
        config,
        action_tx,
        |cfg, v| cfg.video_progress_bar = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Avançar e retroceder manualmente",
            "Manual seek forward and back",
        ),
        tr(
            lang,
            "Permite arrastar a barra ou usar setas para buscar no vídeo.",
            "Lets you drag the bar or use arrow keys to seek.",
        ),
        c.video_manual_seek,
        config,
        action_tx,
        |cfg, v| cfg.video_manual_seek = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Reels sempre com som ativado",
            "Always start Reels with sound",
        ),
        tr(
            lang,
            "Inicia a reprodução de Reels sem mudo automático.",
            "Starts Reels playback without automatic muting.",
        ),
        c.reels_start_with_audio,
        config,
        action_tx,
        |cfg, v| cfg.reels_start_with_audio = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Reprodução automática de Stories",
            "Stories autoplay",
        ),
        tr(
            lang,
            "Inicia vídeos de Stories automaticamente ao abrir.",
            "Starts Story videos automatically when opened.",
        ),
        c.stories_autoplay,
        config,
        action_tx,
        |cfg, v| cfg.stories_autoplay = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Impedir avanço automático de Stories",
            "Prevent automatic Story advance",
        ),
        tr(
            lang,
            "Mantém o Story atual pausado/em loop até você avançar.",
            "Keeps the current Story paused/looping until you advance.",
        ),
        c.disable_stories_auto_advance,
        config,
        action_tx,
        |cfg, v| cfg.disable_stories_auto_advance = v,
    );
    add_toggle(
        &page,
        tr(lang, "Pré-visualização de mídia", "Media preview"),
        tr(
            lang,
            "Permite pré-visualizar fotos e vídeos em overlay rápido.",
            "Lets you preview photos and videos in a quick overlay.",
        ),
        c.media_preview_enabled,
        config,
        action_tx,
        |cfg, v| cfg.media_preview_enabled = v,
    );

    page
}

// ---------------------------------------------------------------------------
// 8. Textos e Comunicação
// ---------------------------------------------------------------------------

fn build_text_page(
    config: &Rc<RefCell<AppConfig>>,
    action_tx: &async_channel::Sender<UiAction>,
) -> GtkBox {
    let page = GtkBox::new(Orientation::Vertical, 8);
    let c = config.borrow().clone();
    let lang = c.language;

    page.append(&section_heading(tr(
        lang,
        "Texto, Tradução e Links",
        "Text, Translation & Links",
    )));
    add_toggle(
        &page,
        tr(lang, "Copiar comentários", "Copy comments"),
        tr(
            lang,
            "Adiciona ação para copiar qualquer comentário.",
            "Adds an action to copy any comment.",
        ),
        c.copy_comments,
        config,
        action_tx,
        |cfg, v| cfg.copy_comments = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Copiar legendas de publicações",
            "Copy post captions",
        ),
        tr(
            lang,
            "Adiciona botão para copiar a legenda completa do post.",
            "Adds a button to copy the post's full caption.",
        ),
        c.copy_captions,
        config,
        action_tx,
        |cfg, v| cfg.copy_captions = v,
    );
    add_toggle(
        &page,
        tr(lang, "Selecionar texto da biografia", "Selectable bio text"),
        tr(
            lang,
            "Libera seleção nativa de texto em bios e legendas.",
            "Enables native text selection in bios and captions.",
        ),
        c.selectable_bio,
        config,
        action_tx,
        |cfg, v| cfg.selectable_bio = v,
    );
    add_toggle(
        &page,
        tr(lang, "Traduzir comentários", "Translate comments"),
        tr(
            lang,
            "Botão de tradução integrada em comentários.",
            "Built-in translation button on comments.",
        ),
        c.translate_comments,
        config,
        action_tx,
        |cfg, v| cfg.translate_comments = v,
    );
    add_toggle(
        &page,
        tr(lang, "Traduzir publicações", "Translate posts"),
        tr(
            lang,
            "Botão de tradução integrada nas legendas de posts.",
            "Built-in translation button on post captions.",
        ),
        c.translate_posts,
        config,
        action_tx,
        |cfg, v| cfg.translate_posts = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Traduzir mensagens do Direct",
            "Translate Direct messages",
        ),
        tr(
            lang,
            "Permite traduzir mensagens diretamente no chat.",
            "Lets you translate messages directly in chat.",
        ),
        c.translate_direct,
        config,
        action_tx,
        |cfg, v| cfg.translate_direct = v,
    );

    // Target language selector
    let lang_row = GtkBox::new(Orientation::Horizontal, 10);
    lang_row.add_css_class("if-setting-row");
    let lang_lbl = Label::new(Some(tr(
        lang,
        "Idioma de destino da tradução",
        "Translation target language",
    )));
    lang_lbl.set_hexpand(true);
    lang_lbl.set_halign(Align::Start);
    let langs = ["pt", "en", "es", "fr", "de", "it", "ja"];
    let lang_dd = DropDown::from_strings(&langs);
    let lang_idx = langs
        .iter()
        .position(|l| *l == c.translate_target_lang)
        .unwrap_or(0) as u32;
    lang_dd.set_selected(lang_idx);
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        lang_dd.connect_selected_notify(move |dd| {
            if let Some(code) = langs.get(dd.selected() as usize) {
                cfg.borrow_mut().translate_target_lang = (*code).to_owned();
                emit_config(&cfg, &tx);
            }
        });
    }
    lang_row.append(&lang_lbl);
    lang_row.append(&lang_dd);
    page.append(&lang_row);

    add_toggle(
        &page,
        tr(
            lang,
            "Links clicáveis em comentários",
            "Clickable links in comments",
        ),
        tr(
            lang,
            "Converte URLs em texto simples nos comentários em links clicáveis.",
            "Turns plain-text URLs in comments into clickable links.",
        ),
        c.clickable_comment_links,
        config,
        action_tx,
        |cfg, v| cfg.clickable_comment_links = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Abrir links no navegador externo",
            "Open links in external browser",
        ),
        tr(
            lang,
            "Abre links externos no navegador padrão do sistema.",
            "Opens external links in the system default browser.",
        ),
        c.open_links_external,
        config,
        action_tx,
        |cfg, v| cfg.open_links_external = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Encaminhar mensagens do Direct",
            "Forward Direct messages",
        ),
        tr(
            lang,
            "Adiciona ação rápida de encaminhamento de mensagens.",
            "Adds a quick message-forwarding action.",
        ),
        c.forward_messages_enabled,
        config,
        action_tx,
        |cfg, v| cfg.forward_messages_enabled = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Suporte a múltiplas contas",
            "Multi-account support",
        ),
        tr(
            lang,
            "Exibe o gerenciador de contas isoladas na barra lateral.",
            "Shows the isolated account manager in the sidebar.",
        ),
        c.multi_account_enabled,
        config,
        action_tx,
        |cfg, v| cfg.multi_account_enabled = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading(tr(lang, "Sistema e Bandeja", "System & Tray")));

    add_toggle(
        &page,
        tr(
            lang,
            "Minimizar para bandeja ao fechar",
            "Minimize to tray on close",
        ),
        tr(
            lang,
            "Mantém o InstaFast Plus rodando em segundo plano no tray.",
            "Keeps InstaFast Plus running in the background in the tray.",
        ),
        c.close_to_tray,
        config,
        action_tx,
        |cfg, v| cfg.close_to_tray = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Notificações nativas do desktop",
            "Native desktop notifications",
        ),
        tr(
            lang,
            "Exibe alertas para downloads concluídos, Anti-Delete e Unfollows.",
            "Shows alerts for completed downloads, Anti-Delete, and Unfollows.",
        ),
        c.notifications_enabled,
        config,
        action_tx,
        |cfg, v| cfg.notifications_enabled = v,
    );
    add_toggle(
        &page,
        tr(
            lang,
            "Limpar parâmetros de rastreamento em URLs",
            "Strip tracking parameters from URLs",
        ),
        tr(
            lang,
            "Remove utm_*, igsh, fbclid ao abrir links externos.",
            "Removes utm_*, igsh, and fbclid when opening external links.",
        ),
        c.clean_outbound_urls,
        config,
        action_tx,
        |cfg, v| cfg.clean_outbound_urls = v,
    );

    let _ = PathBuf::new();
    page
}
