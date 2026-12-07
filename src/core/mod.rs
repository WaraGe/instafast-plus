//! Core configuration, multi-account management, cryptography, App Lock,
//! i18n, encrypted backups, URL cleaning, and single-instance services for
//! InstaFast Plus.

pub mod accounts;
pub mod app_lock;
pub mod backup;
pub mod config;
pub mod crypto;
pub mod i18n;
pub mod instance;
pub mod paths;
pub mod updater;
pub mod url_cleaner;

pub use accounts::{
    AccountIsolation, AccountManager, active_account, active_account_mut, add_account,
    remove_account, switch_account,
};
pub use app_lock::{
    AUTO_LOCK_PRESETS_MINUTES, AppLockError, AppLockState, BiometricBackend, BiometricOutcome,
    FREE_TRIES, MAX_BACKOFF, UnlockOutcome, attempt_biometric_unlock, backoff_after_failures,
    detect_biometric_backend, is_biometric_available,
};
pub use backup::{
    BackupError, BackupExportOptions, BackupExportResult, BackupImportResult, BackupManifest,
    DEFAULT_MAX_MEDIA_BYTES, IFBACKUP_AAD, IFBACKUP_FORMAT_VERSION, IFBACKUP_MAGIC, export_backup,
    import_backup, inspect_backup_manifest, is_excluded_session_path,
};
pub use config::{
    AccountProfile, AppConfig, BUILTIN_THEME_IDS, CONFIG_VERSION, ConfigError, ConfigStore,
    Language, LockMethod, ProxyConfig, ProxyKind, format_proxy_redacted, is_valid_hex_color,
    parse_proxy_uri, validate_and_clamp,
};
pub use crypto::{
    BACKUP_KDF_ROUNDS, CryptoError, MAX_PIN_DIGITS, MAX_VERIFY_ROUNDS, MIN_PASSWORD_CHARS,
    MIN_PATTERN_NODES, MIN_PIN_DIGITS, PBKDF2_ROUNDS, SCHEME_PBKDF2_SHA256, canonical_lock_payload,
    decrypt_aes256_gcm, derive_key_pbkdf2, encrypt_aes256_gcm, forget_vault_key, format_pattern,
    generate_session_nonce, hash_lock_secret, hash_lock_secret_with_rounds,
    load_or_create_vault_key, normalize_pattern, parse_pattern, pattern_midpoint, random_bytes,
    sha256_hex, validate_password, validate_pattern, validate_pin, vault_key_identity,
    verify_lock_secret,
};
pub use i18n::{
    detect_language_from_tag, detect_system_language, export_js_strings, t, t_opt, tr,
};
pub use instance::{AcquireOutcome, InstanceCommand, InstanceGuard, acquire, send_command};
pub use paths::{AppPaths, ensure_private_dir, restrict_file_permissions};
pub use url_cleaner::{
    clean_url, is_instagram_internal_url, is_instagram_redirect_host, is_safe_external_url,
    is_tracking_param, unwrap_redirect_once,
};
