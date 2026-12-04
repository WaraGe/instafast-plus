//! App Lock and per-chat lock runtime state machine:
//! - PBKDF2-HMAC-SHA256 PIN / Password / 3x3 Pattern verification
//! - Exponential lockout backoff and inactivity auto-lock timer
//! - Per-chat unlock tracking for `AppConfig::locked_chats`
//! - Linux biometric unlock helper (`fprintd-verify` / `pkexec`) with safe
//!   fallback to PIN/password when unavailable.

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::core::config::{AppConfig, LockMethod};
use crate::core::crypto::{
    self, CryptoError, PBKDF2_ROUNDS, hash_lock_secret_with_rounds, verify_lock_secret,
};

/// Offered inactivity auto-lock intervals in minutes (`0` = manual lock only).
pub const AUTO_LOCK_PRESETS_MINUTES: &[u32] = &[0, 1, 5, 15, 30, 60];

/// Consecutive failed unlock attempts allowed before exponential backoff begins.
pub const FREE_TRIES: u32 = 3;

/// Maximum cooldown wait between failed attempts.
pub const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Computes cooldown duration after `failures` consecutive wrong attempts:
/// 0s for tries 1..=3, then 1s, 2s, 4s, 8s, 16s, 30s.
pub fn backoff_after_failures(failures: u32) -> Duration {
    match failures.checked_sub(FREE_TRIES) {
        None => Duration::ZERO,
        Some(extra) => Duration::from_secs(1u64 << extra.min(5)).min(MAX_BACKOFF),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnlockOutcome {
    /// Credential matched (or lock was already disabled); app is now unlocked.
    Unlocked,
    /// Credential did not match.
    WrongSecret { failures: u32, wait: Duration },
    /// Too many consecutive failures; caller must wait `remaining` before retrying.
    LockedOut { remaining: Duration },
}

/// Available Linux biometric / system auth backend detected on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiometricBackend {
    /// `fprintd-verify` fingerprint reader.
    Fprintd,
    /// `pkexec` polkit agent fallback (supports fingerprint/PAM auth dialogs).
    Pkexec,
    /// Neither biometric helper is available; fall back to PIN/password.
    Unavailable,
}

/// Result of attempting biometric unlock on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BiometricOutcome {
    /// User authenticated via biometric/polkit backend.
    Authenticated,
    /// Biometric check was rejected or cancelled by the user.
    Rejected(String),
    /// Biometric hardware/daemon is unavailable; caller should fall back to PIN/password.
    Unavailable(String),
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AppLockError {
    #[error("confirmation does not match the new credential")]
    ConfirmationMismatch,
    #[error("current credential is incorrect")]
    WrongCurrentSecret,
    #[error("app lock is not enabled")]
    NotEnabled,
    #[error("chat lock credential is not configured")]
    ChatLockNotConfigured,
    #[error("{0}")]
    Validation(String),
}

impl From<CryptoError> for AppLockError {
    fn from(value: CryptoError) -> Self {
        Self::Validation(value.to_string())
    }
}

/// Detects whether `fprintd-verify` or `pkexec` is available in `PATH`.
pub fn detect_biometric_backend() -> BiometricBackend {
    if find_in_path("fprintd-verify").is_some() {
        BiometricBackend::Fprintd
    } else if find_in_path("pkexec").is_some() {
        BiometricBackend::Pkexec
    } else {
        BiometricBackend::Unavailable
    }
}

/// Returns `true` when at least one Linux biometric/polkit helper is installed.
pub fn is_biometric_available() -> bool {
    detect_biometric_backend() != BiometricBackend::Unavailable
}

/// Attempts Linux biometric unlock via `fprintd-verify` (preferred) or `pkexec true`.
///
/// Always run this off the GTK main thread (e.g. `tokio::task::spawn_blocking`).
/// If the helper is missing, fails to spawn, or no fingerprint is enrolled,
/// returns [`BiometricOutcome::Unavailable`] so the UI cleanly falls back to
/// PIN/password entry.
pub fn attempt_biometric_unlock() -> BiometricOutcome {
    match detect_biometric_backend() {
        BiometricBackend::Fprintd => run_fprintd_verify(),
        BiometricBackend::Pkexec => run_pkexec_verify(),
        BiometricBackend::Unavailable => BiometricOutcome::Unavailable(
            "no biometric backend (fprintd-verify / pkexec) found in PATH".to_owned(),
        ),
    }
}

fn run_fprintd_verify() -> BiometricOutcome {
    let output = match Command::new("fprintd-verify").output() {
        Ok(out) => out,
        Err(err) => {
            return BiometricOutcome::Unavailable(format!("could not run fprintd-verify: {err}"));
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let combined = format!("{stdout}\n{stderr}").to_ascii_lowercase();

    if output.status.success() && combined.contains("verify-match") {
        return BiometricOutcome::Authenticated;
    }
    if combined.contains("no devices")
        || combined.contains("list_enrolled_fingers")
        || combined.contains("no enrolled")
        || combined.contains("not found")
        || combined.contains("serviceunknown")
        || combined.contains("could not connect")
    {
        return BiometricOutcome::Unavailable(
            "fingerprint reader not available or no fingers enrolled".to_owned(),
        );
    }
    if output.status.success() {
        return BiometricOutcome::Authenticated;
    }
    BiometricOutcome::Rejected("fingerprint did not match".to_owned())
}

fn run_pkexec_verify() -> BiometricOutcome {
    let output = match Command::new("pkexec").arg("true").output() {
        Ok(out) => out,
        Err(err) => {
            return BiometricOutcome::Unavailable(format!("could not run pkexec: {err}"));
        }
    };
    if output.status.success() {
        return BiometricOutcome::Authenticated;
    }
    let stderr = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
    if stderr.contains("no authentication agent") || stderr.contains("not authorized") {
        return BiometricOutcome::Unavailable("no polkit authentication agent active".to_owned());
    }
    BiometricOutcome::Rejected("authentication cancelled or failed".to_owned())
}

fn find_in_path(binary: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Process-lifetime App Lock and per-chat lock state machine.
#[derive(Debug, Clone)]
pub struct AppLockState {
    enabled: bool,
    locked: bool,
    method: LockMethod,
    verifier: Option<String>,
    chat_lock_method: LockMethod,
    chat_lock_verifier: Option<String>,
    biometric_enabled: bool,
    auto_lock_minutes: u32,
    last_activity: Instant,
    failures: u32,
    retry_at: Option<Instant>,
    unlocked_chats: HashSet<String>,
    pbkdf2_rounds: u32,
}

impl AppLockState {
    /// Initializes lock state from `config`. Starts locked whenever App Lock is
    /// enabled and a verifier is stored.
    pub fn from_config(config: &AppConfig) -> Self {
        Self::from_config_at(config, Instant::now())
    }

    /// Deterministic constructor taking an explicit `now` timestamp (ideal for tests).
    pub fn from_config_at(config: &AppConfig, now: Instant) -> Self {
        let has_verifier = config
            .app_lock_verifier
            .as_deref()
            .is_some_and(|v| !v.is_empty());
        let enabled = config.app_lock_enabled && has_verifier;
        let chat_lock_verifier = config
            .chat_lock_verifier
            .clone()
            .filter(|v| !v.is_empty());

        Self {
            enabled,
            locked: enabled,
            method: config.app_lock_method,
            verifier: if enabled {
                config.app_lock_verifier.clone()
            } else {
                None
            },
            chat_lock_method: config.chat_lock_method,
            chat_lock_verifier,
            biometric_enabled: config.biometric_unlock_enabled,
            auto_lock_minutes: config.auto_lock_minutes,
            last_activity: now,
            failures: 0,
            retry_at: None,
            unlocked_chats: HashSet::new(),
            pbkdf2_rounds: PBKDF2_ROUNDS,
        }
    }

    /// Overrides the PBKDF2 round count for fast unit tests. Production always
    /// uses [`PBKDF2_ROUNDS`] (`600_000`).
    pub fn with_rounds(mut self, rounds: u32) -> Self {
        self.pbkdf2_rounds = rounds.max(1);
        self
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn method(&self) -> LockMethod {
        self.method
    }

    pub fn chat_lock_method(&self) -> LockMethod {
        self.chat_lock_method
    }

    pub fn biometric_enabled(&self) -> bool {
        self.biometric_enabled
    }

    pub fn auto_lock_minutes(&self) -> u32 {
        self.auto_lock_minutes
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn verifier(&self) -> Option<&str> {
        self.verifier.as_deref()
    }

    pub fn chat_lock_verifier(&self) -> Option<&str> {
        self.chat_lock_verifier.as_deref()
    }

    /// Records user interaction (from GTK4 input or WebView activity),
    /// resetting the inactivity auto-lock countdown.
    pub fn note_activity(&mut self) {
        self.note_activity_at(Instant::now());
    }

    pub fn note_activity_at(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// Returns remaining lockout wait time if an exponential backoff is active.
    pub fn wait_remaining(&self) -> Option<Duration> {
        self.wait_remaining_at(Instant::now())
    }

    pub fn wait_remaining_at(&self, now: Instant) -> Option<Duration> {
        let retry_at = self.retry_at?;
        let left = retry_at.saturating_duration_since(now);
        (!left.is_zero()).then_some(left)
    }

    /// Returns remaining time before auto-lock engages, or `None` if disabled,
    /// already locked, or set to `0` (manual only).
    pub fn idle_remaining(&self) -> Option<Duration> {
        self.idle_remaining_at(Instant::now())
    }

    pub fn idle_remaining_at(&self, now: Instant) -> Option<Duration> {
        if !self.enabled || self.locked || self.auto_lock_minutes == 0 {
            return None;
        }
        let limit = Duration::from_secs(u64::from(self.auto_lock_minutes) * 60);
        let elapsed = now.saturating_duration_since(self.last_activity);
        Some(limit.saturating_sub(elapsed))
    }

    /// Evaluates inactivity and transitions into locked state if the timeout elapsed.
    /// Also re-locks all temporarily unlocked per-chat sessions.
    pub fn check_inactivity(&mut self) -> bool {
        self.check_inactivity_at(Instant::now())
    }

    pub fn check_inactivity_at(&mut self, now: Instant) -> bool {
        if let Some(remaining) = self.idle_remaining_at(now)
            && remaining.is_zero()
        {
            self.locked = true;
            self.unlocked_chats.clear();
            return true;
        }
        false
    }

    /// Locks the application immediately when App Lock is enabled.
    pub fn lock_now(&mut self) -> bool {
        self.unlocked_chats.clear();
        if !self.enabled {
            return false;
        }
        self.locked = true;
        true
    }

    /// Attempts to unlock synchronously (prefer [`Self::apply_unlock_result_at`]
    /// paired with `tokio::task::spawn_blocking` on the GTK main thread).
    pub fn try_unlock(&mut self, attempt: &str) -> UnlockOutcome {
        self.try_unlock_at(attempt, Instant::now())
    }

    pub fn try_unlock_at(&mut self, attempt: &str, now: Instant) -> UnlockOutcome {
        if !self.enabled || !self.locked {
            self.locked = false;
            return UnlockOutcome::Unlocked;
        }
        if let Some(remaining) = self.wait_remaining_at(now) {
            return UnlockOutcome::LockedOut { remaining };
        }
        let matched = self
            .verifier
            .as_deref()
            .is_some_and(|stored| verify_lock_secret(self.method, stored, attempt));
        self.apply_unlock_result_at(matched, now)
    }

    /// Applies the outcome of an off-thread PBKDF2 or biometric verification back onto state.
    pub fn apply_unlock_result(&mut self, matched: bool) -> UnlockOutcome {
        self.apply_unlock_result_at(matched, Instant::now())
    }

    pub fn apply_unlock_result_at(&mut self, matched: bool, now: Instant) -> UnlockOutcome {
        if matched {
            self.locked = false;
            self.failures = 0;
            self.retry_at = None;
            self.last_activity = now;
            return UnlockOutcome::Unlocked;
        }
        self.failures = self.failures.saturating_add(1);
        let wait = backoff_after_failures(self.failures);
        self.retry_at = (!wait.is_zero()).then(|| now + wait);
        UnlockOutcome::WrongSecret {
            failures: self.failures,
            wait,
        }
    }

    /// Enables App Lock for the first time with a new credential and updates `config`.
    pub fn setup_lock(
        &mut self,
        config: &mut AppConfig,
        method: LockMethod,
        new_secret: &str,
        confirm_secret: &str,
        auto_lock_minutes: u32,
    ) -> Result<(), AppLockError> {
        let new_canon = crypto::canonical_lock_payload(method, new_secret, true)?;
        let confirm_canon = crypto::canonical_lock_payload(method, confirm_secret, true)
            .map_err(|_| AppLockError::ConfirmationMismatch)?;
        if *new_canon != *confirm_canon {
            return Err(AppLockError::ConfirmationMismatch);
        }
        let verifier = hash_lock_secret_with_rounds(method, new_secret, self.pbkdf2_rounds)?;

        self.enabled = true;
        self.locked = false;
        self.method = method;
        self.verifier = Some(verifier.clone());
        self.auto_lock_minutes = auto_lock_minutes.min(1440);
        self.failures = 0;
        self.retry_at = None;
        self.last_activity = Instant::now();

        config.app_lock_enabled = true;
        config.app_lock_method = method;
        config.app_lock_verifier = Some(verifier);
        config.auto_lock_minutes = self.auto_lock_minutes;
        Ok(())
    }

    /// Replaces an existing lock credential after verifying `current_secret`.
    pub fn change_lock(
        &mut self,
        config: &mut AppConfig,
        current_secret: &str,
        new_method: LockMethod,
        new_secret: &str,
        confirm_secret: &str,
        auto_lock_minutes: u32,
    ) -> Result<(), AppLockError> {
        if !self.enabled {
            return Err(AppLockError::NotEnabled);
        }
        let Some(stored) = self.verifier.as_deref() else {
            return Err(AppLockError::NotEnabled);
        };
        if !verify_lock_secret(self.method, stored, current_secret) {
            return Err(AppLockError::WrongCurrentSecret);
        }
        self.setup_lock(
            config,
            new_method,
            new_secret,
            confirm_secret,
            auto_lock_minutes,
        )
    }

    /// Turns off App Lock after verifying `current_secret`.
    pub fn disable_lock(
        &mut self,
        config: &mut AppConfig,
        current_secret: &str,
    ) -> Result<(), AppLockError> {
        if !self.enabled {
            return Err(AppLockError::NotEnabled);
        }
        let Some(stored) = self.verifier.as_deref() else {
            return Err(AppLockError::NotEnabled);
        };
        if !verify_lock_secret(self.method, stored, current_secret) {
            return Err(AppLockError::WrongCurrentSecret);
        }
        self.force_reset(config);
        Ok(())
    }

    /// Disables App Lock without verifying the old secret (for confirmed "Forgot lock"
    /// flows after wiping local session/vault state).
    pub fn force_reset(&mut self, config: &mut AppConfig) {
        self.enabled = false;
        self.locked = false;
        self.verifier = None;
        self.failures = 0;
        self.retry_at = None;
        self.last_activity = Instant::now();

        config.app_lock_enabled = false;
        config.app_lock_verifier = None;
    }

    /// Updates the inactivity timeout without changing the stored credential.
    pub fn set_auto_lock_minutes(&mut self, config: &mut AppConfig, minutes: u32) {
        let clamped = minutes.min(1440);
        self.auto_lock_minutes = clamped;
        config.auto_lock_minutes = clamped;
    }

    /// Toggles Linux biometric unlock support in runtime state and config.
    pub fn set_biometric_enabled(&mut self, config: &mut AppConfig, enabled: bool) {
        self.biometric_enabled = enabled;
        config.biometric_unlock_enabled = enabled;
    }

    // -----------------------------------------------------------------------
    // Per-chat lock (uses dedicated chat_lock_verifier or falls back to App Lock verifier)
    // -----------------------------------------------------------------------

    /// Sets a dedicated PIN/password/pattern for per-chat lock.
    pub fn setup_chat_lock(
        &mut self,
        config: &mut AppConfig,
        method: LockMethod,
        new_secret: &str,
        confirm_secret: &str,
    ) -> Result<(), AppLockError> {
        let new_canon = crypto::canonical_lock_payload(method, new_secret, true)?;
        let confirm_canon = crypto::canonical_lock_payload(method, confirm_secret, true)
            .map_err(|_| AppLockError::ConfirmationMismatch)?;
        if *new_canon != *confirm_canon {
            return Err(AppLockError::ConfirmationMismatch);
        }
        let verifier = hash_lock_secret_with_rounds(method, new_secret, self.pbkdf2_rounds)?;
        self.chat_lock_method = method;
        self.chat_lock_verifier = Some(verifier.clone());
        config.chat_lock_method = method;
        config.chat_lock_verifier = Some(verifier);
        Ok(())
    }

    /// Returns whether `chat_id` is currently blocked (listed in `config.locked_chats`
    /// and not yet unlocked in this session).
    pub fn is_chat_currently_locked(&self, config: &AppConfig, chat_id: &str) -> bool {
        config.is_chat_locked(chat_id) && !self.unlocked_chats.contains(chat_id)
    }

    /// Verifies `attempt` against the chat lock verifier (or the App Lock verifier
    /// if no separate chat lock credential was set) and unlocks `chat_id` for the
    /// current session on success.
    pub fn try_unlock_chat(
        &mut self,
        chat_id: &str,
        attempt: &str,
    ) -> Result<bool, AppLockError> {
        let (method, stored) = match self.chat_lock_verifier.as_deref() {
            Some(v) => (self.chat_lock_method, v),
            None => match self.verifier.as_deref() {
                Some(v) => (self.method, v),
                None => return Err(AppLockError::ChatLockNotConfigured),
            },
        };
        if verify_lock_secret(method, stored, attempt) {
            self.unlocked_chats.insert(chat_id.to_owned());
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Marks `chat_id` unlocked after an external/biometric verification succeeded.
    pub fn mark_chat_unlocked(&mut self, chat_id: &str) {
        self.unlocked_chats.insert(chat_id.to_owned());
    }

    /// Re-locks a previously unlocked chat (or all chats if `chat_id` is `None`).
    pub fn relock_chat(&mut self, chat_id: Option<&str>) {
        match chat_id {
            Some(id) => {
                self.unlocked_chats.remove(id);
            }
            None => self.unlocked_chats.clear(),
        }
    }
}
