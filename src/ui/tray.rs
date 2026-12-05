//! Native Linux StatusNotifierItem (SNI) system tray powered by `ksni` and `resvg`.
//!
//! Rasterizes an embedded Instagram-gradient `IF+` SVG icon into ARGB32 big-endian
//! pixmaps and exposes Show/Hide, Ghost Mode, App Lock, and Quit actions over `async_channel`.

use crate::core::config::Language;
use crate::core::i18n::tr;
use crate::ipc::{DrawerKind, UiAction};
use anyhow::{Context, Result, anyhow};
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};
use ksni::{Category, Icon, Status, ToolTip, Tray, TrayMethods};
use std::sync::{Arc, Mutex};

/// Embedded original SVG icon for InstaFast Plus (fast bolt + plus emblem).
pub const LOGO_SVG: &str = include_str!("../../assets/rocks.instafast.InstaFastPlus.svg");

/// Window visibility events emitted by the system tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayWindowEvent {
    ToggleVisible { activation_token: Option<String> },
    Show { activation_token: Option<String> },
    Hide,
}

/// Runtime state mirrored in the tray tooltip and checkmarks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub window_visible: bool,
    pub ghost_mode: bool,
    pub app_lock_enabled: bool,
    pub active_downloads: u32,
    pub tooltip_detail: String,
    pub language: Language,
}

impl Default for TrayState {
    fn default() -> Self {
        Self {
            window_visible: true,
            ghost_mode: false,
            app_lock_enabled: false,
            active_downloads: 0,
            tooltip_detail: "InstaFast Plus — Cliente nativo do Instagram".to_owned(),
            language: Language::PtBr,
        }
    }
}

/// Rasterizes the embedded SVG logo into straight RGBA8 bytes.
pub fn rasterize_logo_rgba(size: u32) -> Result<Vec<u8>> {
    if size == 0 {
        return Err(anyhow!("icon size must be greater than zero"));
    }
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(LOGO_SVG, &opts).context("parse embedded logo SVG")?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| anyhow!("failed to allocate {size}x{size} pixmap"))?;

    let src_size = tree.size();
    let sx = size as f32 / src_size.width();
    let sy = size as f32 / src_size.height();
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let src = pixmap.data();
    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a == 0 || a == 255 {
            out.extend_from_slice(&[r, g, b, a]);
        } else {
            let unpremul = |c: u8| -> u8 {
                (((c as u16) * 255 + (a as u16 / 2)) / (a as u16)).min(255) as u8
            };
            out.extend_from_slice(&[unpremul(r), unpremul(g), unpremul(b), a]);
        }
    }
    Ok(out)
}

/// Desktop / GTK application icon ID matching `gtk4::Application::application_id`.
pub const APP_ICON_ID: &str = "rocks.instafast.InstaFastPlus";

/// Ensures the SVG and 256x256 PNG application icons (plus `.desktop` entry when
/// running outside `--demo`) exist under XDG `data_local_dir` so GTK4, Wayland/X11
/// docks, and application launchers display the InstaFast Plus icon.
///
/// Returns the base `icons/` directory to register on `gtk4::IconTheme`.
pub fn ensure_desktop_icon_and_entry(is_demo: bool) -> Option<std::path::PathBuf> {
    let base = directories::BaseDirs::new()?;
    let data_dir = base.data_local_dir();
    let icons_dir = data_dir.join("icons");

    let svg_dir = icons_dir.join("hicolor/scalable/apps");
    let mut svg_updated = false;
    if std::fs::create_dir_all(&svg_dir).is_ok() {
        let svg_path = svg_dir.join(format!("{APP_ICON_ID}.svg"));
        let needs_svg = std::fs::read_to_string(&svg_path)
            .map(|cur| cur != LOGO_SVG)
            .unwrap_or(true);
        if needs_svg {
            let _ = std::fs::write(&svg_path, LOGO_SVG);
            svg_updated = true;
        }
    }

    let png_dir = icons_dir.join("hicolor/256x256/apps");
    if std::fs::create_dir_all(&png_dir).is_ok() {
        let png_path = png_dir.join(format!("{APP_ICON_ID}.png"));
        if (svg_updated || !png_path.is_file())
            && let Ok(rgba) = rasterize_logo_rgba(256)
        {
            let _ = image::save_buffer_with_format(
                &png_path,
                &rgba,
                256,
                256,
                image::ColorType::Rgba8,
                image::ImageFormat::Png,
            );
        }
    }

    if !is_demo && let Ok(exe) = std::env::current_exe() {
        let exe_str = exe.display().to_string();
        if !exe_str.contains("/deps/") {
            let apps_dir = data_dir.join("applications");
            if std::fs::create_dir_all(&apps_dir).is_ok() {
                let desktop_path = apps_dir.join(format!("{APP_ICON_ID}.desktop"));
                let desktop_body = format!(
                    "[Desktop Entry]\n\
                     Type=Application\n\
                     Name=InstaFast Plus\n\
                     Comment=Cliente desktop nativo para Instagram\n\
                     Exec=\"{exe_str}\" %U\n\
                     Icon={APP_ICON_ID}\n\
                     Terminal=false\n\
                     Categories=Network;InstantMessaging;\n\
                     StartupNotify=true\n\
                     StartupWMClass={APP_ICON_ID}\n"
                );
                let needs_desktop = std::fs::read_to_string(&desktop_path)
                    .map(|cur| cur != desktop_body)
                    .unwrap_or(true);
                if needs_desktop {
                    let _ = std::fs::write(&desktop_path, desktop_body);
                }
            }
        }
    }

    Some(icons_dir)
}

/// Rasterizes the embedded SVG logo into an ARGB32 big-endian `ksni::Icon`.
pub fn rasterize_logo_argb32(size: u32) -> Result<Icon> {
    let rgba = rasterize_logo_rgba(size)?;
    let mut argb = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        argb.push(px[3]);
        argb.push(px[0]);
        argb.push(px[1]);
        argb.push(px[2]);
    }
    Ok(Icon {
        width: size as i32,
        height: size as i32,
        data: argb,
    })
}

struct InstaFastTray {
    state: TrayState,
    icons: Vec<Icon>,
    action_tx: async_channel::Sender<UiAction>,
    window_tx: async_channel::Sender<TrayWindowEvent>,
}

impl InstaFastTray {
    fn send_action(&self, action: UiAction) {
        let _ = self.action_tx.try_send(action);
    }

    fn send_window(&self, event: TrayWindowEvent) {
        let _ = self.window_tx.try_send(event);
    }
}

impl Tray for InstaFastTray {
    fn id(&self) -> String {
        "instafast-plus".to_owned()
    }

    fn category(&self) -> Category {
        Category::Communications
    }

    fn title(&self) -> String {
        "InstaFast Plus".to_owned()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        let mut flags = Vec::new();
        if self.state.ghost_mode {
            flags.push(tr(self.state.language, "Fantasma", "Ghost"));
        }
        if self.state.active_downloads > 0 {
            flags.push(tr(self.state.language, "Baixando", "Downloading"));
        }
        let description = if flags.is_empty() {
            self.state.tooltip_detail.clone()
        } else {
            format!("{} [{}]", self.state.tooltip_detail, flags.join(" · "))
        };
        ToolTip {
            icon_name: String::new(),
            icon_pixmap: Vec::new(),
            title: "InstaFast Plus".to_owned(),
            description,
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let activation_token = ksni::current_xdg_activation_token();
        self.send_window(TrayWindowEvent::ToggleVisible { activation_token });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let lang = self.state.language;
        let show_hide_label = if self.state.window_visible {
            tr(lang, "Ocultar InstaFast Plus", "Hide InstaFast Plus")
        } else {
            tr(lang, "Mostrar InstaFast Plus", "Show InstaFast Plus")
        };

        let mut items = vec![
            MenuItem::Standard(StandardItem {
                label: show_hide_label.to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let activation_token = ksni::current_xdg_activation_token();
                    this.send_window(TrayWindowEvent::ToggleVisible { activation_token });
                }),
                ..Default::default()
            }),
            MenuItem::Separator,
            MenuItem::Checkmark(CheckmarkItem {
                label: tr(
                    lang,
                    "Modo Fantasma (Stories/Direct/Live)",
                    "Ghost Mode (Stories/Direct/Live)",
                )
                .to_owned(),
                checked: self.state.ghost_mode,
                activate: Box::new(|this: &mut Self| {
                    this.state.ghost_mode = !this.state.ghost_mode;
                    this.send_action(UiAction::ToggleGhostAll);
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: tr(lang, "Downloads", "Downloads").to_owned(),
                activate: Box::new(|this: &mut Self| {
                    this.send_window(TrayWindowEvent::Show {
                        activation_token: ksni::current_xdg_activation_token(),
                    });
                    this.send_action(UiAction::OpenDrawer(DrawerKind::Downloads));
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: tr(
                    lang,
                    "Cofre (Anti-Delete / View Once)",
                    "Vault (Anti-Delete / View Once)",
                )
                .to_owned(),
                activate: Box::new(|this: &mut Self| {
                    this.send_window(TrayWindowEvent::Show {
                        activation_token: ksni::current_xdg_activation_token(),
                    });
                    this.send_action(UiAction::OpenDrawer(DrawerKind::Vault));
                }),
                ..Default::default()
            }),
            MenuItem::Standard(StandardItem {
                label: tr(lang, "Configurações", "Settings").to_owned(),
                activate: Box::new(|this: &mut Self| {
                    this.send_window(TrayWindowEvent::Show {
                        activation_token: ksni::current_xdg_activation_token(),
                    });
                    this.send_action(UiAction::OpenDrawer(DrawerKind::Settings));
                }),
                ..Default::default()
            }),
        ];

        if self.state.app_lock_enabled {
            items.push(MenuItem::Standard(StandardItem {
                label: tr(lang, "Bloquear App", "Lock App").to_owned(),
                activate: Box::new(|this: &mut Self| {
                    this.send_action(UiAction::LockApp);
                }),
                ..Default::default()
            }));
        }

        items.push(MenuItem::Separator);
        items.push(MenuItem::Standard(StandardItem {
            label: tr(lang, "Sair", "Quit").to_owned(),
            activate: Box::new(|this: &mut Self| {
                this.send_action(UiAction::Quit);
            }),
            ..Default::default()
        }));

        items
    }
}

/// Handle to the running system tray service (or a no-op stub when SNI is unavailable).
#[derive(Clone)]
pub struct TrayController {
    handle: Arc<Mutex<Option<ksni::Handle<InstaFastTray>>>>,
    rt: Arc<tokio::runtime::Runtime>,
}

impl TrayController {
    /// Spawns the `ksni` SNI tray on the provided Tokio runtime.
    pub fn spawn(
        rt: Arc<tokio::runtime::Runtime>,
        initial_state: TrayState,
        action_tx: async_channel::Sender<UiAction>,
        window_tx: async_channel::Sender<TrayWindowEvent>,
    ) -> Self {
        let icons = [22u32, 32, 48]
            .into_iter()
            .filter_map(|sz| rasterize_logo_argb32(sz).ok())
            .collect();

        let tray = InstaFastTray {
            state: initial_state,
            icons,
            action_tx,
            window_tx,
        };

        let handle_slot = Arc::new(Mutex::new(None));
        let slot_clone = Arc::clone(&handle_slot);
        rt.spawn(async move {
            match tray.spawn().await {
                Ok(h) => {
                    if let Ok(mut guard) = slot_clone.lock() {
                        *guard = Some(h);
                    }
                    log::info!("StatusNotifierItem system tray registered");
                }
                Err(err) => {
                    log::debug!("system tray unavailable (continuing without SNI): {err}");
                }
            }
        });

        Self {
            handle: handle_slot,
            rt,
        }
    }

    /// Updates tray state asynchronously.
    pub fn update(&self, next: TrayState) {
        let handle = self
            .handle
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        if let Some(h) = handle {
            self.rt.spawn(async move {
                h.update(move |tray| {
                    tray.state = next;
                })
                .await;
            });
        }
    }
}
