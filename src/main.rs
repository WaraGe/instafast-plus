//! CLI, single-instance handoff, vault initialization, and platform UI startup.

use clap::Parser;
#[cfg(target_os = "linux")]
use gtk4::prelude::*;
use instafast_plus::core::accounts::switch_account;
use instafast_plus::core::config::{AppConfig, ConfigStore};
use instafast_plus::core::crypto::load_or_create_vault_key;
use instafast_plus::core::i18n::detect_system_language;
use instafast_plus::core::instance::{self, AcquireOutcome, InstanceCommand};
use instafast_plus::core::paths::AppPaths;
use instafast_plus::ui::LaunchOptions;
#[cfg(target_os = "linux")]
use instafast_plus::ui::window::build_window;
use instafast_plus::vault::{DownloadProgress, VaultConfig, VaultService};
#[cfg(target_os = "linux")]
use std::cell::RefCell;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Parser)]
#[command(
    name = "instafast-plus",
    version,
    about = "Cliente desktop nativo em Rust para Instagram com recursos GB Instagram / InstaPro"
)]
struct Cli {
    /// Inicia o sandbox offline interativo do Instagram em diretório temporário
    #[arg(long)]
    demo: bool,

    /// Ativa um perfil de conta isolado específico ao iniciar
    #[arg(long, value_name = "ID")]
    account: Option<String>,

    /// Remove/desativa o bloqueio do aplicativo (App Lock) e senhas de conversas
    #[arg(long)]
    reset_lock: bool,

    /// Desativa injeção de CSS/JS/Content Filters customizados
    #[arg(long)]
    safe_mode: bool,

    /// Define WEBKIT_DISABLE_DMABUF_RENDERER=1 antes de iniciar GTK/WebKit
    #[cfg(target_os = "linux")]
    #[arg(long)]
    disable_dmabuf: bool,

    /// Solicita o encerramento de uma instância já em execução
    #[arg(long)]
    quit: bool,

    /// URL opcional do Instagram para abrir
    url: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let result = launch();
    #[cfg(any(windows, target_os = "macos"))]
    if let Err(err) = &result {
        rfd::MessageDialog::new()
            .set_title("InstaFast Plus")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("{err:#}"))
            .show();
    }
    result
}

fn launch() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();

    if cli.quit {
        let paths = AppPaths::discover();
        match instance::send_command(&paths, &InstanceCommand::Quit) {
            Ok(()) => log::info!("comando --quit enviado para a instância em execução"),
            Err(err) => log::warn!("nenhuma instância ativa respondeu a --quit: {err}"),
        }
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    apply_nvidia_wayland_guards();

    #[cfg(target_os = "linux")]
    if cli.disable_dmabuf && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: chamado uma única vez em `main` antes de criar threads Tokio ou inicializar GTK.
        unsafe {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        log::info!("WEBKIT_DISABLE_DMABUF_RENDERER=1 ativado");
    }

    // Diretório temporário isolado para `--demo` ou os diretórios da plataforma.
    let _demo_tempdir = if cli.demo {
        Some(
            tempfile::Builder::new()
                .prefix("instafast-demo-")
                .tempdir()?,
        )
    } else {
        None
    };

    let paths = match &_demo_tempdir {
        Some(tmp) => AppPaths::under(tmp.path()),
        None => AppPaths::discover(),
    };
    paths.ensure()?;

    // Lock de instância única (desabilitado no modo `--demo`)
    let instance_guard = if cli.demo {
        None
    } else {
        let initial_cmd = cli
            .url
            .as_ref()
            .map(|u| InstanceCommand::Open(u.clone()))
            .unwrap_or(InstanceCommand::Show);
        match instance::acquire(&paths, &initial_cmd) {
            AcquireOutcome::Primary(guard) => Some(guard),
            AcquireOutcome::Delegated => {
                log::info!("ativação delegada para a instância já aberta do InstaFast Plus");
                return Ok(());
            }
            AcquireOutcome::Failed(err) => {
                anyhow::bail!("não foi possível garantir instância única: {err}");
            }
        }
    };

    let config_store = ConfigStore::from_paths(&paths);
    let config_existed = paths.config_path().is_file();
    let mut config = if config_existed {
        config_store.load()
    } else {
        AppConfig {
            language: detect_system_language(),
            download_dir: paths.default_download_dir(),
            ..Default::default()
        }
    };

    if cli.reset_lock {
        config.app_lock_enabled = false;
        config.app_lock_verifier = None;
        config.chat_lock_verifier = None;
        config.locked_chats.clear();
        config_store.save(&config)?;
        log::info!("App Lock e senhas de conversas redefinidos via --reset-lock");
    }

    if let Some(ref account_id) = cli.account
        && let Err(err) = switch_account(&mut config, account_id)
    {
        log::warn!("--account {account_id:?} não encontrada: {err}");
    }

    if !config_existed {
        let _ = config_store.save(&config);
    }

    // Runtime compartilhado pelo cofre e pela interface.
    let tokio_rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("instafast-tokio")
            .build()?,
    );

    let vault_key = load_or_create_vault_key(&paths)?;
    let (progress_tx, progress_rx) = async_channel::unbounded::<DownloadProgress>();
    let vault_cfg = VaultConfig::from_app(
        &paths,
        &config,
        *vault_key,
        cli.demo,
        Some(progress_tx),
        Some(tokio_rt.handle().clone()),
    );
    let vault = VaultService::open(vault_cfg)?;
    vault.set_notification_language(config.language);

    run(LaunchOptions {
        paths,
        config,
        vault,
        tokio_rt,
        instance_guard,
        download_progress_rx: progress_rx,
        initial_url: cli.url,
        is_demo: cli.demo,
        safe_mode: cli.safe_mode,
    })
}

#[cfg(any(windows, target_os = "macos"))]
fn run(options: LaunchOptions) -> anyhow::Result<()> {
    instafast_plus::ui::desktop::run(options)
}

#[cfg(target_os = "linux")]
fn run(options: LaunchOptions) -> anyhow::Result<()> {
    let app = gtk4::Application::builder()
        .application_id("rocks.instafast.InstaFastPlus")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let launch_slot = RefCell::new(Some(options));

    app.connect_activate(move |gtk_app| {
        if let Some(opts) = launch_slot.borrow_mut().take() {
            let _win = build_window(gtk_app, opts);
        } else if let Some(win) = gtk_app.active_window() {
            win.present();
        }
    });

    app.run_with_args::<&str>(&[]);
    Ok(())
}

/// Applies NVIDIA + Wayland graphics guards before Tokio/GTK/WebKit initialization:
/// - `GSK_RENDERER=gl` avoids GTK4 Vulkan + DMABUF explicit-sync stalls on NVIDIA Wayland.
/// - `WEBKIT_GST_DMABUF_SINK_DISABLED=1` and `WEBKIT_GST_DISABLE_GL_SINK=1` prevent solid-green
///   YUV video frames in Stories/Reels while keeping GPU-accelerated WebKit scrolling active.
/// - `WEBKIT_SKIA_GPU_PAINTING_THREADS=4` enables multi-threaded GPU Skia painting.
#[cfg(target_os = "linux")]
fn apply_nvidia_wayland_guards() {
    let mut applied = Vec::new();
    // Prioritize FFmpeg multi-threaded H.264/VP9/H.265 over Baseline-only OpenH264, while keeping
    // `av1dec` available at MARGINAL rank so AV1-only Instagram videos still play instead of erroring.
    if std::env::var_os("GST_PLUGIN_FEATURE_RANK").is_none() {
        // SAFETY: called once at process startup before any threads or GTK/WebKit init.
        unsafe {
            std::env::set_var(
                "GST_PLUGIN_FEATURE_RANK",
                "av1dec:MARGINAL,openh264dec:NONE,avdec_h264:MAX,avdec_vp9:PRIMARY,avdec_h265:PRIMARY",
            );
        }
        applied.push("GST_PLUGIN_FEATURE_RANK=av1dec:MARGINAL,openh264dec:NONE,avdec_h264:MAX,avdec_vp9:PRIMARY,avdec_h265:PRIMARY");
    }

    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let is_nvidia = Path::new("/proc/driver/nvidia/version").exists()
        || Path::new("/sys/module/nvidia").exists();
    if is_wayland && is_nvidia {
        if std::env::var_os("GSK_RENDERER").is_none() {
            // SAFETY: called once at process startup before any threads or GTK/WebKit init.
            unsafe {
                std::env::set_var("GSK_RENDERER", "gl");
            }
            applied.push("GSK_RENDERER=gl");
        }
        if std::env::var_os("WEBKIT_GST_DMABUF_SINK_DISABLED").is_none() {
            // SAFETY: called once at process startup before any threads or GTK/WebKit init.
            unsafe {
                std::env::set_var("WEBKIT_GST_DMABUF_SINK_DISABLED", "1");
            }
            applied.push("WEBKIT_GST_DMABUF_SINK_DISABLED=1");
        }
        if std::env::var_os("WEBKIT_GST_DISABLE_GL_SINK").is_none() {
            // SAFETY: called once at process startup before any threads or GTK/WebKit init.
            unsafe {
                std::env::set_var("WEBKIT_GST_DISABLE_GL_SINK", "1");
            }
            applied.push("WEBKIT_GST_DISABLE_GL_SINK=1");
        }
        if std::env::var_os("WEBKIT_SKIA_GPU_PAINTING_THREADS").is_none() {
            // SAFETY: called once at process startup before any threads or GTK/WebKit init.
            unsafe {
                std::env::set_var("WEBKIT_SKIA_GPU_PAINTING_THREADS", "4");
            }
            applied.push("WEBKIT_SKIA_GPU_PAINTING_THREADS=4");
        }
    }

    if !applied.is_empty() {
        log::info!("Guards de vídeo/gráficos aplicados: {}", applied.join(", "));
    }
}
