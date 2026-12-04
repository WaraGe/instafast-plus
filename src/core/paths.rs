//! XDG-compliant filesystem paths for InstaFast Plus.
//!
//! Configuration, session/vault state, caches, and single-instance runtime
//! sockets live in separate directories created with `0o700` permissions on
//! Unix. [`AppPaths::under`] isolates all paths under a temporary root for
//! unit tests and `--demo` mode.

use std::io;
use std::path::{Path, PathBuf};

use directories::{ProjectDirs, UserDirs};

/// Resolved filesystem roots for an InstaFast Plus process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub config: PathBuf,
    pub state: PathBuf,
    pub cache: PathBuf,
    pub runtime: PathBuf,
    /// True when constructed via [`AppPaths::under`] (tests or `--demo`),
    /// preventing interaction with the user's real OS keyring or `~/Downloads`.
    pub isolated: bool,
}

impl AppPaths {
    /// Discovers standard XDG / platform directories for `rocks.instafast.instafast-plus`.
    pub fn discover() -> Self {
        match ProjectDirs::from("rocks", "instafast", "instafast-plus") {
            Some(project) => {
                let config = project.config_dir().to_path_buf();
                let state = project
                    .state_dir()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| project.data_local_dir().to_path_buf());
                let cache = project.cache_dir().to_path_buf();
                let runtime = project
                    .runtime_dir()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| state.join("run"));
                Self {
                    config,
                    state,
                    cache,
                    runtime,
                    isolated: false,
                }
            }
            None => {
                let fallback = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                Self {
                    config: fallback.join("instafast-config"),
                    state: fallback.join("instafast-state"),
                    cache: fallback.join("instafast-cache"),
                    runtime: fallback.join("instafast-run"),
                    isolated: false,
                }
            }
        }
    }

    /// Places all directories under `root` for isolated tests or `--demo` runs.
    pub fn under(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            config: root.join("config"),
            state: root.join("state"),
            cache: root.join("cache"),
            runtime: root.join("run"),
            isolated: true,
        }
    }

    /// Ensures all top-level directories exist with `0o700` permissions on Unix.
    pub fn ensure(&self) -> io::Result<()> {
        for dir in [&self.config, &self.state, &self.cache, &self.runtime] {
            ensure_private_dir(dir)?;
        }
        Ok(())
    }

    /// Ensures per-account WebKit data and cache directories exist (`0o700` on Unix).
    pub fn ensure_account(&self, account_id: &str) -> io::Result<()> {
        ensure_private_dir(&self.account_session_dir(account_id))?;
        ensure_private_dir(&self.account_cache_dir(account_id))?;
        Ok(())
    }

    /// Returns whether `id` is a safe single-segment directory name.
    pub fn is_safe_account_id(id: &str) -> bool {
        !id.is_empty()
            && id.len() <= 64
            && id != "."
            && id != ".."
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }

    /// Sanitizes an account identifier into a safe folder segment.
    pub fn sanitize_account_id(id: &str) -> String {
        if Self::is_safe_account_id(id) {
            return id.to_owned();
        }
        let cleaned: String = id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(64)
            .collect();
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            "primary".to_owned()
        } else {
            cleaned
        }
    }

    /// Root JSON configuration file (`config/settings.json`).
    pub fn config_path(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    /// Encrypted SQLCipher vault database (`state/vault.db`).
    pub fn vault_db_path(&self) -> PathBuf {
        self.state.join("vault.db")
    }

    /// Per-account vault namespace identifier (matches the sanitized account ID).
    pub fn account_vault_namespace(&self, id: &str) -> String {
        Self::sanitize_account_id(id)
    }

    /// Fallback local key file (`state/vault.key`) used in isolated/headless/CI runs
    /// or when the OS Secret Service keyring is unavailable.
    pub fn vault_key_fallback_path(&self) -> PathBuf {
        self.state.join("vault.key")
    }

    /// Directory storing compiled WebKit `UserContentFilterStore` rules.
    pub fn content_filter_dir(&self) -> PathBuf {
        self.cache.join("content-filters")
    }

    /// Per-account isolated WebKit `NetworkSession` data directory.
    pub fn account_session_dir(&self, id: &str) -> PathBuf {
        let safe = Self::sanitize_account_id(id);
        self.state.join("accounts").join(safe).join("webkit-data")
    }

    /// Per-account isolated WebKit `NetworkSession` cache directory.
    pub fn account_cache_dir(&self, id: &str) -> PathBuf {
        let safe = Self::sanitize_account_id(id);
        self.cache.join("accounts").join(safe).join("webkit-cache")
    }

    /// Per-account SQLite cookie jar path inside the account's session folder.
    pub fn account_cookies_path(&self, id: &str) -> PathBuf {
        self.account_session_dir(id).join("cookies.sqlite")
    }

    /// Per-account parent directory under `state/accounts/<id>`.
    pub fn account_state_root(&self, id: &str) -> PathBuf {
        let safe = Self::sanitize_account_id(id);
        self.state.join("accounts").join(safe)
    }

    /// Per-account parent directory under `cache/accounts/<id>`.
    pub fn account_cache_root(&self, id: &str) -> PathBuf {
        let safe = Self::sanitize_account_id(id);
        self.cache.join("accounts").join(safe)
    }

    /// Default directory for downloaded photos, videos, Reels, Stories, Highlights, and audio.
    pub fn default_download_dir(&self) -> PathBuf {
        if self.isolated {
            return self.state.join("downloads");
        }
        if let Some(dl) = UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf)) {
            return dl.join("InstaFast Plus");
        }
        if let Some(home) = std::env::var_os("HOME") {
            let dl = PathBuf::from(home).join("Downloads");
            if dl.exists() {
                return dl.join("InstaFast Plus");
            }
        }
        self.state.join("downloads")
    }

    /// Managed binary directory (`state/bin`), used for optional managed `ffmpeg`.
    pub fn managed_bin_dir(&self) -> PathBuf {
        self.state.join("bin")
    }

    /// Single-instance advisory lock file (`runtime/instance.lock`).
    pub fn instance_lock_path(&self) -> PathBuf {
        self.runtime.join("instance.lock")
    }

    /// Single-instance Unix control socket (`runtime/instance.sock`).
    pub fn instance_socket_path(&self) -> PathBuf {
        self.runtime.join("instance.sock")
    }

    /// Application log file (`state/instafast-plus.log`).
    pub fn log_path(&self) -> PathBuf {
        self.state.join("instafast-plus.log")
    }
}

/// Creates `dir` recursively and enforces `0o700` permissions on Unix.
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Sets `0o600` permissions on an existing file on Unix.
pub fn restrict_file_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
