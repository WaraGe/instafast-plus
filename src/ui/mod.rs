//! Native GTK4 shell, Instagram-themed navigation rail, WebKitGTK 6.0 webview host,
//! App Lock / per-chat unlock overlays, StatusNotifierItem tray, Command Palette,
//! and slide-over drawers for Settings, Downloads, Vault, Followers, and Accounts.

pub mod block_checker;

#[cfg(target_os = "linux")]
pub mod accounts_drawer;
#[cfg(target_os = "linux")]
pub mod command_palette;
#[cfg(target_os = "linux")]
pub mod downloads_drawer;
#[cfg(target_os = "linux")]
pub mod followers_drawer;
#[cfg(target_os = "linux")]
pub mod icons;
#[cfg(target_os = "linux")]
pub mod lock_screen;
#[cfg(target_os = "linux")]
pub mod rail;
#[cfg(target_os = "linux")]
pub mod settings_drawer;
#[cfg(target_os = "linux")]
pub mod state;
#[cfg(target_os = "linux")]
pub mod tray;
#[cfg(target_os = "linux")]
pub mod vault_drawer;
#[cfg(target_os = "linux")]
pub mod view_once_viewer;
#[cfg(target_os = "linux")]
pub mod webview;
#[cfg(target_os = "linux")]
pub mod window;

#[cfg(any(windows, target_os = "macos"))]
pub mod desktop;
#[cfg(any(test, windows, target_os = "macos"))]
mod desktop_features;

use std::sync::Arc;

use crate::core::config::AppConfig;
use crate::core::instance::InstanceGuard;
use crate::core::paths::AppPaths;
use crate::vault::{DownloadProgress, VaultService};

/// Parameters passed from `main.rs` when constructing the primary window.
pub struct LaunchOptions {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub vault: VaultService,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,
    pub instance_guard: Option<InstanceGuard>,
    pub download_progress_rx: async_channel::Receiver<DownloadProgress>,
    pub initial_url: Option<String>,
    pub is_demo: bool,
    pub safe_mode: bool,
}
