//! Categorized Settings Drawer covering all 8 InstaFast Plus feature groups:
//! 1. Privacidade e Modo Fantasma
//! 2. Download de Mídias
//! 3. Perfis e Seguidores
//! 4. Bloqueio de Anúncios
//! 5. Qualidade de Mídia
//! 6. Personalização da Interface
//! 7. Reprodução de Mídias
//! 8. Textos e Comunicação

use crate::core::config::{AppConfig, BUILTIN_THEME_IDS, LockMethod};
use crate::core::crypto::hash_lock_secret;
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
        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("if-drawer");
        root.set_width_request(520);
        root.set_vexpand(true);

        // Header
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("if-drawer-header");
        let title = Label::new(Some("Configurações"));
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
            ("privacy", "Privacidade"),
            ("downloads", "Downloads"),
            ("profiles", "Perfis"),
            ("ads", "Anúncios"),
            ("quality", "Qualidade"),
            ("ui", "Interface"),
            ("playback", "Reprodução"),
            ("text", "Chat & Texto"),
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

    page.append(&section_heading("Modo Fantasma"));
    add_toggle(
        &page,
        "Visualizar Stories sem aparecer na lista (Ghost Story)",
        "Bloqueia recibos de visualização ao assistir Stories.",
        c.ghost_story,
        config,
        action_tx,
        |cfg, v| cfg.ghost_story = v,
    );
    add_toggle(
        &page,
        "Entrar em Lives anonimamente (Ghost Live)",
        "Oculta sua entrada e presença em transmissões ao vivo.",
        c.ghost_live,
        config,
        action_tx,
        |cfg, v| cfg.ghost_live = v,
    );
    add_toggle(
        &page,
        "Ler mensagens do Direct sem marcar como visto (Ghost Direct)",
        "Impede envio automático de confirmação de leitura no Direct.",
        c.ghost_direct,
        config,
        action_tx,
        |cfg, v| cfg.ghost_direct = v,
    );
    add_toggle(
        &page,
        "Ocultar status 'digitando...' (Anti-Typing)",
        "Bloqueia envio do indicador de digitação no Direct.",
        c.anti_typing,
        config,
        action_tx,
        |cfg, v| cfg.anti_typing = v,
    );
    add_toggle(
        &page,
        "Ocultar status online",
        "Não envia sinais de atividade/presença online.",
        c.hide_online_status,
        config,
        action_tx,
        |cfg, v| cfg.hide_online_status = v,
    );
    add_toggle(
        &page,
        "Ocultar última atividade",
        "Esconde o horário da última atividade para outros usuários.",
        c.hide_last_activity,
        config,
        action_tx,
        |cfg, v| cfg.hide_last_activity = v,
    );
    add_toggle(
        &page,
        "Marcar como lido manualmente",
        "Adiciona botão manual para marcar uma conversa do Direct como lida.",
        c.manual_mark_read,
        config,
        action_tx,
        |cfg, v| cfg.manual_mark_read = v,
    );
    add_toggle(
        &page,
        "Anti-Delete no Direct",
        "Preserva mensagens apagadas no Cofre criptografado local.",
        c.anti_delete,
        config,
        action_tx,
        |cfg, v| cfg.anti_delete = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading("Bloqueio do Aplicativo e Conversas"));

    add_toggle(
        &page,
        "Ativar bloqueio do aplicativo (App Lock)",
        "Exige PIN ou senha ao abrir ou após inatividade.",
        c.app_lock_enabled,
        config,
        action_tx,
        |cfg, v| cfg.app_lock_enabled = v,
    );
    add_toggle(
        &page,
        "Desbloqueio biométrico (fprintd / polkit)",
        "Permite desbloquear com impressão digital quando disponível no sistema.",
        c.biometric_unlock_enabled,
        config,
        action_tx,
        |cfg, v| cfg.biometric_unlock_enabled = v,
    );

    // Auto-lock minutes
    let auto_row = GtkBox::new(Orientation::Horizontal, 10);
    auto_row.add_css_class("if-setting-row");
    let auto_lbl = Label::new(Some("Bloqueio automático (minutos, 0 = desativado)"));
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
    pin_entry.set_placeholder_text(Some("Novo PIN ou senha do App Lock..."));
    pin_entry.set_hexpand(true);
    pin_entry.set_show_peek_icon(true);

    let save_pin_btn = Button::with_label("Definir PIN");
    save_pin_btn.add_css_class("if-secondary-btn");
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        let entry = pin_entry.clone();
        save_pin_btn.connect_clicked(move |_| {
            let secret = entry.text().to_string();
            if secret.len() < 4 {
                let _ = tx.try_send(UiAction::ShowToast {
                    message: "Use pelo menos 4 caracteres para o PIN/senha.".to_owned(),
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
                        message: "PIN/senha de bloqueio configurado com sucesso.".to_owned(),
                        level: "success".to_owned(),
                    });
                }
                Err(err) => {
                    let _ = tx.try_send(UiAction::ShowToast {
                        message: format!("Erro ao salvar PIN: {err}"),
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

    page.append(&section_heading("Tipos de Mídia"));
    add_toggle(
        &page,
        "Baixar fotos do Feed",
        "Botão de download em imagens do Feed.",
        c.download_feed_photos,
        config,
        action_tx,
        |cfg, v| cfg.download_feed_photos = v,
    );
    add_toggle(
        &page,
        "Baixar vídeos do Feed",
        "Botão de download em vídeos do Feed.",
        c.download_feed_videos,
        config,
        action_tx,
        |cfg, v| cfg.download_feed_videos = v,
    );
    add_toggle(
        &page,
        "Baixar Reels",
        "Permite salvar Reels em resolução máxima.",
        c.download_reels,
        config,
        action_tx,
        |cfg, v| cfg.download_reels = v,
    );
    add_toggle(
        &page,
        "Baixar Stories",
        "Baixa fotos e vídeos de Stories.",
        c.download_stories,
        config,
        action_tx,
        |cfg, v| cfg.download_stories = v,
    );
    add_toggle(
        &page,
        "Baixar Stories com música (mux FFmpeg)",
        "Combina faixas separadas de vídeo e áudio quando disponíveis.",
        c.download_stories_with_music,
        config,
        action_tx,
        |cfg, v| cfg.download_stories_with_music = v,
    );
    add_toggle(
        &page,
        "Baixar Destaques (Highlights)",
        "Salva itens dos Destaques de perfis.",
        c.download_highlights,
        config,
        action_tx,
        |cfg, v| cfg.download_highlights = v,
    );
    add_toggle(
        &page,
        "Baixar vídeos IGTV",
        "Permite download de vídeos longos / IGTV.",
        c.download_igtv,
        config,
        action_tx,
        |cfg, v| cfg.download_igtv = v,
    );
    add_toggle(
        &page,
        "Baixar fotos de perfil",
        "Baixa avatares em alta resolução.",
        c.download_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.download_profile_pics = v,
    );
    add_toggle(
        &page,
        "Baixar carrosséis completos",
        "Permite baixar todas as mídias de uma publicação em carrossel.",
        c.download_carousels,
        config,
        action_tx,
        |cfg, v| cfg.download_carousels = v,
    );
    add_toggle(
        &page,
        "Baixar fotos e vídeos do Direct",
        "Adiciona botão de download nas mídias recebidas no Direct.",
        c.download_direct_media,
        config,
        action_tx,
        |cfg, v| cfg.download_direct_media = v,
    );
    add_toggle(
        &page,
        "Baixar mensagens de áudio",
        "Salva notas de voz do Direct localmente.",
        c.download_audio_messages,
        config,
        action_tx,
        |cfg, v| cfg.download_audio_messages = v,
    );
    add_toggle(
        &page,
        "Capturar mídia de visualização única (Anti-View Once)",
        "Salva fotos/vídeos efêmeros do Direct no Cofre.",
        c.anti_view_once_download,
        config,
        action_tx,
        |cfg, v| cfg.anti_view_once_download = v,
    );
    add_toggle(
        &page,
        "Fallback via API móvel para View Once (sob demanda)",
        "Só executa ao clicar manualmente quando a captura passiva na web não liberar a mídia, com intervalo mínimo (15s) e proteção contra checkpoint.",
        c.view_once_mobile_fallback,
        config,
        action_tx,
        |cfg, v| cfg.view_once_mobile_fallback = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading("Atalhos e Pasta de Destino"));

    add_toggle(
        &page,
        "Download com toque triplo",
        "Dê três cliques rápidos em qualquer foto, vídeo ou Reel para baixar.",
        c.triple_tap_download,
        config,
        action_tx,
        |cfg, v| cfg.triple_tap_download = v,
    );
    add_toggle(
        &page,
        "Sempre baixar em resolução máxima",
        "Seleciona a maior variante disponível no srcset/streams.",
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

    let pick_btn = Button::with_label("Escolher pasta...");
    pick_btn.add_css_class("if-secondary-btn");
    {
        let win = parent_window.clone();
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = dir_label.clone();
        pick_btn.connect_clicked(move |_| {
            let dialog = FileDialog::builder()
                .title("Selecionar pasta de downloads")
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

    page.append(&section_heading("Seguidores & Análise"));
    add_toggle(
        &page,
        "Unfollow Tracker (quem deixou de seguir)",
        "Compara snapshots locais e registra quem deixou de seguir você.",
        c.unfollow_tracker_enabled,
        config,
        action_tx,
        |cfg, v| cfg.unfollow_tracker_enabled = v,
    );
    add_toggle(
        &page,
        "Indicador 'Segue você' nos perfis",
        "Exibe selo indicando se o perfil visitado segue sua conta.",
        c.follows_you_indicator,
        config,
        action_tx,
        |cfg, v| cfg.follows_you_indicator = v,
    );
    add_toggle(
        &page,
        "Detector de seguidores não recíprocos",
        "Lista perfis que você segue e não seguem de volta.",
        c.non_reciprocal_detector,
        config,
        action_tx,
        |cfg, v| cfg.non_reciprocal_detector = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading("Ferramentas de Perfil"));
    add_toggle(
        &page,
        "Zoom em fotos de perfil",
        "Abre a foto de perfil em modal ampliado ao clicar/segurar.",
        c.zoom_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.zoom_profile_pics = v,
    );
    add_toggle(
        &page,
        "Foto de perfil em resolução máxima",
        "Carrega a versão HD da foto de perfil ao ampliar ou baixar.",
        c.max_res_profile_pics,
        config,
        action_tx,
        |cfg, v| cfg.max_res_profile_pics = v,
    );
    add_toggle(
        &page,
        "Copiar biografia",
        "Adiciona botão rápido para copiar a bio de qualquer perfil.",
        c.copy_bio,
        config,
        action_tx,
        |cfg, v| cfg.copy_bio = v,
    );
    add_toggle(
        &page,
        "Copiar nome de usuário (@username)",
        "Adiciona botão para copiar o @username do perfil.",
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

    page.append(&section_heading("Bloqueio de Anúncios e Patrocinados"));
    add_toggle(
        &page,
        "Bloquear anúncios no Feed",
        "Remove cards publicitários no Feed principal.",
        c.block_feed_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_feed_ads = v,
    );
    add_toggle(
        &page,
        "Bloquear anúncios nos Stories",
        "Filtra anúncios inseridos entre Stories.",
        c.block_story_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_story_ads = v,
    );
    add_toggle(
        &page,
        "Bloquear anúncios nos Reels",
        "Oculta Reels patrocinados durante a rolagem.",
        c.block_reels_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_reels_ads = v,
    );
    add_toggle(
        &page,
        "Bloquear anúncios de compras (Shopping)",
        "Remove blocos promocionais de loja e tags de produto.",
        c.block_shopping_ads,
        config,
        action_tx,
        |cfg, v| cfg.block_shopping_ads = v,
    );
    add_toggle(
        &page,
        "Ocultar publicações patrocinadas",
        "Remove posts marcados como Patrocinado / Sponsored.",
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

    page.append(&section_heading("Upload e Qualidade Visual"));
    add_toggle(
        &page,
        "Upload de fotos em qualidade máxima",
        "Evita compressão agressiva ao enviar imagens.",
        c.hq_photo_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_photo_upload = v,
    );
    add_toggle(
        &page,
        "Upload de Stories em alta qualidade",
        "Preserva nitidez e bitrate ao publicar Stories.",
        c.hq_story_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_story_upload = v,
    );
    add_toggle(
        &page,
        "Upload de Reels em alta qualidade",
        "Mantém maior taxa de bits e resolução nos Reels.",
        c.hq_reels_upload,
        config,
        action_tx,
        |cfg, v| cfg.hq_reels_upload = v,
    );
    add_toggle(
        &page,
        "Melhorar qualidade da câmera",
        "Solicita resolução máxima de captura de vídeo/foto.",
        c.enhanced_camera_quality,
        config,
        action_tx,
        |cfg, v| cfg.enhanced_camera_quality = v,
    );
    add_toggle(
        &page,
        "Desativar recorte automático de imagens",
        "Mantém proporção original sem corte forçado.",
        c.disable_auto_crop,
        config,
        action_tx,
        |cfg, v| cfg.disable_auto_crop = v,
    );
    add_toggle(
        &page,
        "Stories em tela cheia",
        "Expande o player de Stories para ocupar toda a altura disponível.",
        c.fullscreen_stories,
        config,
        action_tx,
        |cfg, v| cfg.fullscreen_stories = v,
    );
    add_toggle(
        &page,
        "Estender limite de duração de Stories",
        "Remove restrição artificial de duração de segmento no cliente web.",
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

    page.append(&section_heading("Tema e Cores"));

    // Theme selector
    let theme_row = GtkBox::new(Orientation::Horizontal, 10);
    theme_row.add_css_class("if-setting-row");
    let theme_lbl = Label::new(Some("Tema da interface"));
    theme_lbl.set_hexpand(true);
    theme_lbl.set_halign(Align::Start);

    let theme_labels = [
        "Instagram Escuro (Padrão)",
        "Instagram Claro",
        "AMOLED Preto Puro",
        "AMOLED Crimson (ZapFast)",
        "Sunset Gradiente",
        "Ocean Azul",
        "Nord",
        "Personalizado",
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
    font_entry.set_placeholder_text(Some("Fonte personalizada (ex.: Inter, JetBrains Mono)"));
    font_entry.set_text(&c.custom_font_family);
    font_entry.set_hexpand(true);
    let apply_font_btn = Button::with_label("Aplicar");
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
    let wp_text = c
        .direct_wallpaper_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Nenhum papel de parede no Direct".to_owned());
    let wp_lbl = Label::new(Some(&wp_text));
    wp_lbl.set_hexpand(true);
    wp_lbl.set_halign(Align::Start);
    wp_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);

    let wp_pick = Button::with_label("Papel de parede...");
    wp_pick.add_css_class("if-secondary-btn");
    {
        let win = parent_window.clone();
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = wp_lbl.clone();
        wp_pick.connect_clicked(move |_| {
            let dialog = FileDialog::builder()
                .title("Escolher papel de parede para o Direct")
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
    let wp_clear = Button::with_label("Limpar");
    wp_clear.add_css_class("if-icon-btn");
    {
        let cfg = config.clone();
        let tx = action_tx.clone();
        let lbl = wp_lbl.clone();
        wp_clear.connect_clicked(move |_| {
            lbl.set_text("Nenhum papel de parede no Direct");
            cfg.borrow_mut().direct_wallpaper_path = None;
            emit_config(&cfg, &tx);
        });
    }
    wp_row.append(&wp_lbl);
    wp_row.append(&wp_pick);
    wp_row.append(&wp_clear);
    page.append(&wp_row);

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading("Barras e Gestos"));

    add_toggle(
        &page,
        "Personalizar barra superior (modo compacto)",
        "Compacta a barra superior da janela.",
        c.customize_top_bar,
        config,
        action_tx,
        |cfg, v| cfg.customize_top_bar = v,
    );
    add_toggle(
        &page,
        "Personalizar barra de navegação (rail compacto)",
        "Reduz a largura da barra lateral de navegação.",
        c.customize_nav_bar,
        config,
        action_tx,
        |cfg, v| cfg.customize_nav_bar = v,
    );
    add_toggle(
        &page,
        "Ocultar botão de tema na barra lateral",
        "Remove o atalho rápido de troca de tema.",
        c.hide_theme_button,
        config,
        action_tx,
        |cfg, v| cfg.hide_theme_button = v,
    );
    add_toggle(
        &page,
        "Desativar curtida com toque duplo",
        "Evita curtir posts acidentalmente ao dar duplo clique.",
        c.disable_double_tap_like,
        config,
        action_tx,
        |cfg, v| cfg.disable_double_tap_like = v,
    );
    add_toggle(
        &page,
        "Desativar gesto de deslizar para câmera",
        "Bloqueia gestos laterais que abrem a câmera.",
        c.disable_camera_swipe,
        config,
        action_tx,
        |cfg, v| cfg.disable_camera_swipe = v,
    );
    add_toggle(
        &page,
        "Desativar gesto de deslizar para Direct",
        "Evita abrir o Direct acidentalmente por gesto lateral.",
        c.disable_direct_swipe,
        config,
        action_tx,
        |cfg, v| cfg.disable_direct_swipe = v,
    );
    add_toggle(
        &page,
        "Zoom em imagens ao pressionar e segurar",
        "Pressione e segure em qualquer foto do Feed para ampliar.",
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

    page.append(&section_heading("Controles de Vídeo, Reels e Stories"));
    add_toggle(
        &page,
        "Barra de progresso em vídeos",
        "Mostra linha do tempo e duração nos vídeos do Feed e Reels.",
        c.video_progress_bar,
        config,
        action_tx,
        |cfg, v| cfg.video_progress_bar = v,
    );
    add_toggle(
        &page,
        "Avançar e retroceder manualmente",
        "Permite arrastar a barra ou usar setas para buscar no vídeo.",
        c.video_manual_seek,
        config,
        action_tx,
        |cfg, v| cfg.video_manual_seek = v,
    );
    add_toggle(
        &page,
        "Reels sempre com som ativado",
        "Inicia a reprodução de Reels sem mudo automático.",
        c.reels_start_with_audio,
        config,
        action_tx,
        |cfg, v| cfg.reels_start_with_audio = v,
    );
    add_toggle(
        &page,
        "Reprodução automática de Stories",
        "Inicia vídeos de Stories automaticamente ao abrir.",
        c.stories_autoplay,
        config,
        action_tx,
        |cfg, v| cfg.stories_autoplay = v,
    );
    add_toggle(
        &page,
        "Impedir avanço automático de Stories",
        "Mantém o Story atual pausado/em loop até você avançar.",
        c.disable_stories_auto_advance,
        config,
        action_tx,
        |cfg, v| cfg.disable_stories_auto_advance = v,
    );
    add_toggle(
        &page,
        "Pré-visualização de mídia",
        "Permite pré-visualizar fotos e vídeos em overlay rápido.",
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

    page.append(&section_heading("Texto, Tradução e Links"));
    add_toggle(
        &page,
        "Copiar comentários",
        "Adiciona ação para copiar qualquer comentário.",
        c.copy_comments,
        config,
        action_tx,
        |cfg, v| cfg.copy_comments = v,
    );
    add_toggle(
        &page,
        "Copiar legendas de publicações",
        "Adiciona botão para copiar a legenda completa do post.",
        c.copy_captions,
        config,
        action_tx,
        |cfg, v| cfg.copy_captions = v,
    );
    add_toggle(
        &page,
        "Selecionar texto da biografia",
        "Libera seleção nativa de texto em bios e legendas.",
        c.selectable_bio,
        config,
        action_tx,
        |cfg, v| cfg.selectable_bio = v,
    );
    add_toggle(
        &page,
        "Traduzir comentários",
        "Botão de tradução integrada em comentários.",
        c.translate_comments,
        config,
        action_tx,
        |cfg, v| cfg.translate_comments = v,
    );
    add_toggle(
        &page,
        "Traduzir publicações",
        "Botão de tradução integrada nas legendas de posts.",
        c.translate_posts,
        config,
        action_tx,
        |cfg, v| cfg.translate_posts = v,
    );
    add_toggle(
        &page,
        "Traduzir mensagens do Direct",
        "Permite traduzir mensagens diretamente no chat.",
        c.translate_direct,
        config,
        action_tx,
        |cfg, v| cfg.translate_direct = v,
    );

    // Target language selector
    let lang_row = GtkBox::new(Orientation::Horizontal, 10);
    lang_row.add_css_class("if-setting-row");
    let lang_lbl = Label::new(Some("Idioma de destino da tradução"));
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
        "Links clicáveis em comentários",
        "Converte URLs em texto simples nos comentários em links clicáveis.",
        c.clickable_comment_links,
        config,
        action_tx,
        |cfg, v| cfg.clickable_comment_links = v,
    );
    add_toggle(
        &page,
        "Abrir links no navegador externo",
        "Abre links externos no navegador padrão do sistema.",
        c.open_links_external,
        config,
        action_tx,
        |cfg, v| cfg.open_links_external = v,
    );
    add_toggle(
        &page,
        "Encaminhar mensagens do Direct",
        "Adiciona ação rápida de encaminhamento de mensagens.",
        c.forward_messages_enabled,
        config,
        action_tx,
        |cfg, v| cfg.forward_messages_enabled = v,
    );
    add_toggle(
        &page,
        "Suporte a múltiplas contas",
        "Exibe o gerenciador de contas isoladas na barra lateral.",
        c.multi_account_enabled,
        config,
        action_tx,
        |cfg, v| cfg.multi_account_enabled = v,
    );

    page.append(&Separator::new(Orientation::Horizontal));
    page.append(&section_heading("Sistema e Bandeja"));

    add_toggle(
        &page,
        "Minimizar para bandeja ao fechar",
        "Mantém o InstaFast Plus rodando em segundo plano no tray.",
        c.close_to_tray,
        config,
        action_tx,
        |cfg, v| cfg.close_to_tray = v,
    );
    add_toggle(
        &page,
        "Notificações nativas do desktop",
        "Exibe alertas para downloads concluídos, Anti-Delete e Unfollows.",
        c.notifications_enabled,
        config,
        action_tx,
        |cfg, v| cfg.notifications_enabled = v,
    );
    add_toggle(
        &page,
        "Limpar parâmetros de rastreamento em URLs",
        "Remove utm_*, igsh, fbclid ao abrir links externos.",
        c.clean_outbound_urls,
        config,
        action_tx,
        |cfg, v| cfg.clean_outbound_urls = v,
    );

    let _ = PathBuf::new();
    page
}
