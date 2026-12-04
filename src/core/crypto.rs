//! Cryptographic primitives for App Lock, per-chat lock, AES-256-GCM backups,
//! and SQLCipher vault keys.
//!
//! - App Lock and per-chat lock use `ring::pbkdf2` PBKDF2-HMAC-SHA256 with
//!   600,000 rounds, a 16-byte CSPRNG salt, 32-byte derived hash, constant-time
//!   verification, and explicit domain separation (`Password`, `pin:<digits>`,
//!   `pattern:<nodes>`).
//! - Backups use AES-256-GCM with keys derived via PBKDF2-HMAC-SHA256 (200,000 rounds).
//! - SQLCipher vault master keys (32 bytes) live in the OS Secret Service keyring
//!   with read-back verification, falling back cleanly to a `0o600` local key file
//!   in isolated (`--demo`/test) or headless environments.

use std::fs;
use std::io::Write;
use std::num::NonZeroU32;
use std::path::Path;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::core::config::LockMethod;
use crate::core::paths::{AppPaths, ensure_private_dir};

/// Minimum length of an App Lock password in Unicode scalar values.
pub const MIN_PASSWORD_CHARS: usize = 6;
/// Minimum length of a numeric PIN in ASCII digits.
pub const MIN_PIN_DIGITS: usize = 4;
/// Maximum length of a numeric PIN in ASCII digits.
pub const MAX_PIN_DIGITS: usize = 8;
/// Minimum unique nodes required for a 3x3 unlock pattern.
pub const MIN_PATTERN_NODES: usize = 4;

/// OWASP-aligned PBKDF2-HMAC-SHA256 round count for App Lock verifiers.
pub const PBKDF2_ROUNDS: u32 = 600_000;
/// Upper bound accepted when parsing stored verifiers to prevent CPU DoS.
pub const MAX_VERIFY_ROUNDS: u32 = 10 * PBKDF2_ROUNDS;
/// PBKDF2-HMAC-SHA256 round count for portable `.ifbackup` passphrases.
pub const BACKUP_KDF_ROUNDS: u32 = 200_000;
/// Verifier scheme prefix.
pub const SCHEME_PBKDF2_SHA256: &str = "pbkdf2-sha256";

/// OS keyring service name for InstaFast Plus vault keys.
const KEYRING_SERVICE: &str = "rocks.instafast.InstaFastPlus";

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("password must be at least {MIN_PASSWORD_CHARS} characters")]
    PasswordTooShort,
    #[error("PIN must be {MIN_PIN_DIGITS} to {MAX_PIN_DIGITS} digits")]
    InvalidPin,
    #[error("pattern must connect at least {MIN_PATTERN_NODES} dots")]
    PatternTooShort,
    #[error("invalid 3x3 pattern format")]
    InvalidPattern,
    #[error("stored verifier is malformed")]
    InvalidVerifier,
    #[error("random number generator failed: {0}")]
    RandomFailed(String),
    #[error("AES-256-GCM encryption failed")]
    EncryptionFailed,
    #[error("AES-256-GCM decryption failed (wrong passphrase or corrupted data)")]
    DecryptionFailed,
    #[error("vault key error: {0}")]
    VaultKey(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

// ---------------------------------------------------------------------------
// Lock credential validation, pattern canonicalization, and PBKDF2 verifiers
// ---------------------------------------------------------------------------

/// Returns whether `raw` meets the minimum password length (`>= 6` chars).
pub fn validate_password(raw: &str) -> bool {
    raw.chars().count() >= MIN_PASSWORD_CHARS
}

/// Returns whether `digits` is a valid numeric PIN (`4..=8` ASCII digits).
pub fn validate_pin(digits: &str) -> bool {
    (MIN_PIN_DIGITS..=MAX_PIN_DIGITS).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Returns the collinear midpoint node skipped when traversing directly between
/// `from` and `to` on a 3x3 pattern grid (`0..9`), if any.
pub fn pattern_midpoint(from: u8, to: u8) -> Option<u8> {
    if from >= 9 || to >= 9 || from == to {
        return None;
    }
    let (low, high) = if from < to { (from, to) } else { (to, from) };
    match (low, high) {
        (0, 2) => Some(1),
        (3, 5) => Some(4),
        (6, 8) => Some(7),
        (0, 6) => Some(3),
        (1, 7) => Some(4),
        (2, 8) => Some(5),
        (0, 8) | (2, 6) => Some(4),
        _ => None,
    }
}

/// Deduplicates valid `0..9` grid nodes in traversal order and automatically
/// inserts any unvisited collinear midpoint skipped between consecutive nodes.
pub fn normalize_pattern(nodes: &[u8]) -> Vec<u8> {
    let mut normalized = Vec::with_capacity(9);
    for &node in nodes {
        if node >= 9 || normalized.contains(&node) {
            continue;
        }
        if let Some(&prev) = normalized.last()
            && let Some(mid) = pattern_midpoint(prev, node)
            && !normalized.contains(&mid)
        {
            normalized.push(mid);
        }
        normalized.push(node);
    }
    normalized
}

/// Formats pattern node indices as a dash-separated string (e.g. `"0-1-2-5"`).
pub fn format_pattern(nodes: &[u8]) -> String {
    let mut out = String::with_capacity(nodes.len().saturating_mul(2));
    for (idx, node) in nodes.iter().enumerate() {
        if idx > 0 {
            out.push('-');
        }
        out.push(char::from(b'0' + (*node).min(8)));
    }
    out
}

/// Parses a dash-separated pattern string (`"0-2-8"`) and inserts collinear midpoints.
pub fn parse_pattern(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parsed = Vec::with_capacity(9);
    for part in trimmed.split('-') {
        let bytes = part.as_bytes();
        if bytes.len() != 1 || !(b'0'..=b'8').contains(&bytes[0]) {
            return None;
        }
        parsed.push(bytes[0] - b'0');
    }
    Some(normalize_pattern(&parsed))
}

/// Returns whether `nodes` normalizes to at least 4 unique nodes on the 3x3 grid.
pub fn validate_pattern(nodes: &[u8]) -> bool {
    normalize_pattern(nodes).len() >= MIN_PATTERN_NODES
}

/// Builds the domain-separated payload passed to PBKDF2 for `method`.
pub fn canonical_lock_payload(
    method: LockMethod,
    raw: &str,
    enforce_min_password: bool,
) -> Result<Zeroizing<String>, CryptoError> {
    match method {
        LockMethod::Password => {
            if enforce_min_password && !validate_password(raw) {
                return Err(CryptoError::PasswordTooShort);
            }
            Ok(Zeroizing::new(raw.to_owned()))
        }
        LockMethod::Pin => {
            if validate_pin(raw) {
                Ok(Zeroizing::new(format!("pin:{raw}")))
            } else {
                Err(CryptoError::InvalidPin)
            }
        }
        LockMethod::Pattern => {
            let Some(normalized) = parse_pattern(raw) else {
                return Err(CryptoError::InvalidPattern);
            };
            if normalized.len() < MIN_PATTERN_NODES {
                return Err(CryptoError::PatternTooShort);
            }
            Ok(Zeroizing::new(format!(
                "pattern:{}",
                format_pattern(&normalized)
            )))
        }
    }
}

/// Builds a salted PBKDF2-HMAC-SHA256 verifier (`pbkdf2-sha256$<rounds>$<salt_hex>$<hash_hex>`)
/// using [`PBKDF2_ROUNDS`] (`600_000`). Slow by design; call off the GTK UI thread.
pub fn hash_lock_secret(method: LockMethod, raw: &str) -> Result<String, CryptoError> {
    hash_lock_secret_with_rounds(method, raw, PBKDF2_ROUNDS)
}

/// Same as [`hash_lock_secret`] with an explicit round count (for tests or future upgrades).
pub fn hash_lock_secret_with_rounds(
    method: LockMethod,
    raw: &str,
    rounds: u32,
) -> Result<String, CryptoError> {
    let payload = canonical_lock_payload(method, raw, true)?;
    let rounds_nz = NonZeroU32::new(rounds.max(1)).expect("rounds >= 1");
    let salt: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
        .map_err(|_| CryptoError::RandomFailed("SystemRandom unavailable".into()))?
        .expose();
    let mut hash = Zeroizing::new([0u8; 32]);
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds_nz,
        &salt,
        payload.as_bytes(),
        hash.as_mut(),
    );
    Ok(format!(
        "{SCHEME_PBKDF2_SHA256}${rounds_nz}${}${}",
        hex::encode(salt),
        hex::encode(hash.as_slice())
    ))
}

/// Verifies `attempt` against `stored` under `method` in constant time via `ring::pbkdf2::verify`.
/// Caps parsed round counts at [`MAX_VERIFY_ROUNDS`] (`6_000_000`).
pub fn verify_lock_secret(method: LockMethod, stored: &str, attempt: &str) -> bool {
    let Ok(payload) = canonical_lock_payload(method, attempt, false) else {
        return false;
    };
    verify_raw_pbkdf2(stored, &payload)
}

fn verify_raw_pbkdf2(stored: &str, payload: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some(scheme), Some(rounds_str), Some(salt_hex), Some(hash_hex), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    if scheme != SCHEME_PBKDF2_SHA256 {
        return false;
    }
    let Some(rounds) = rounds_str
        .parse::<u32>()
        .ok()
        .filter(|&r| r > 0 && r <= MAX_VERIFY_ROUNDS)
        .and_then(NonZeroU32::new)
    else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (hex::decode(salt_hex), hex::decode(hash_hex)) else {
        return false;
    };
    if salt.is_empty() || expected.is_empty() {
        return false;
    }
    ring::pbkdf2::verify(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        &salt,
        payload.as_bytes(),
        &expected,
    )
    .is_ok()
}

// ---------------------------------------------------------------------------
// General CSPRNG, PBKDF2 key derivation, and AES-256-GCM
// ---------------------------------------------------------------------------

/// Fills a fixed-size buffer with OS CSPRNG bytes.
pub fn random_bytes<const N: usize>() -> Result<Zeroizing<[u8; N]>, CryptoError> {
    let mut buf = Zeroizing::new([0u8; N]);
    getrandom::fill(buf.as_mut()).map_err(|e| CryptoError::RandomFailed(e.to_string()))?;
    Ok(buf)
}

/// Generates a 256-bit hex session nonce for authenticating WebView <-> Rust IPC messages.
pub fn generate_session_nonce() -> String {
    let bytes = random_bytes::<32>().expect("OS CSPRNG unavailable");
    hex::encode(bytes.as_slice())
}

/// Derives a 256-bit key from `passphrase` and `salt` via PBKDF2-HMAC-SHA256.
pub fn derive_key_pbkdf2(passphrase: &str, salt: &[u8], rounds: u32) -> Zeroizing<[u8; 32]> {
    let rounds_nz = NonZeroU32::new(rounds.max(1)).expect("rounds >= 1");
    let mut key = Zeroizing::new([0u8; 32]);
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds_nz,
        salt,
        passphrase.as_bytes(),
        key.as_mut(),
    );
    key
}

/// Encrypts `plaintext` with AES-256-GCM and associated data `aad`, returning `(nonce, ciphertext)`.
pub fn encrypt_aes256_gcm(
    key: &[u8; 32],
    plaintext: &[u8],
    aad: &[u8],
) -> Result<([u8; 12], Vec<u8>), CryptoError> {
    let nonce_bytes = random_bytes::<12>()?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::EncryptionFailed)?;
    let nonce = Nonce::from_slice(&*nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;
    Ok((*nonce_bytes, ciphertext))
}

/// Decrypts AES-256-GCM `ciphertext` with `key`, `nonce`, and `aad`.
pub fn decrypt_aes256_gcm(
    key: &[u8; 32],
    nonce: &[u8; 12],
    ciphertext: &[u8],
    aad: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::DecryptionFailed)?;
    let nonce = Nonce::from_slice(nonce);
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)
}

/// Computes lowercase hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    hex::encode(digest)
}

// ---------------------------------------------------------------------------
// SQLCipher 32-byte master key (OS keyring + safe headless/isolated fallback)
// ---------------------------------------------------------------------------

/// Computes a privacy-preserving keyring identity derived from the canonical
/// state directory path (`vault-<sha256>`).
pub fn vault_key_identity(state_dir: &Path) -> Result<String, CryptoError> {
    ensure_private_dir(state_dir)?;
    let canonical = state_dir
        .canonicalize()
        .unwrap_or_else(|_| state_dir.to_path_buf());
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    Ok(format!("vault-{}", hex::encode(digest)))
}

/// Loads or creates the 32-byte SQLCipher master key for `paths`.
pub fn load_or_create_vault_key(paths: &AppPaths) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    ensure_private_dir(&paths.state)?;
    let fallback_path = paths.vault_key_fallback_path();
    let db_exists = paths.vault_db_path().is_file();

    if paths.isolated {
        return load_or_create_file_key(&fallback_path, db_exists);
    }

    #[cfg(target_os = "linux")]
    if fallback_path.is_file() {
        return load_or_create_file_key(&fallback_path, db_exists);
    }

    match load_or_create_keyring_key(&paths.state, db_exists) {
        Ok(key) => Ok(key),
        Err(KeyringAttemptError::KeyMissingForExistingDb(msg)) => Err(CryptoError::VaultKey(msg)),
        Err(KeyringAttemptError::Unavailable(reason)) => {
            #[cfg(target_os = "linux")]
            {
                log::warn!(
                    "OS keyring unavailable ({reason}); falling back to 0600 local vault key file"
                );
                load_or_create_file_key(&fallback_path, db_exists)
            }
            #[cfg(not(target_os = "linux"))]
            {
                Err(CryptoError::VaultKey(format!(
                    "OS keyring unavailable: {reason}"
                )))
            }
        }
    }
}

/// Removes the stored vault key (for account/data wipe flows).
pub fn forget_vault_key(paths: &AppPaths) -> Result<(), CryptoError> {
    let fallback = paths.vault_key_fallback_path();
    if fallback.is_file() {
        let _ = fs::remove_file(&fallback);
    }
    if !paths.isolated
        && let Ok(entry) = vault_keyring_entry(&paths.state)
    {
        let _ = entry.delete_credential();
    }
    Ok(())
}

enum KeyringAttemptError {
    Unavailable(String),
    KeyMissingForExistingDb(String),
}

fn vault_keyring_entry(state_dir: &Path) -> Result<keyring_core::Entry, KeyringAttemptError> {
    #[cfg(target_os = "macos")]
    use apple_native_keyring_store::keychain::Store;
    use keyring_core::api::CredentialStoreApi;
    #[cfg(windows)]
    use windows_native_keyring_store::Store;
    #[cfg(target_os = "linux")]
    use zbus_secret_service_keyring_store::Store;

    let identity = vault_key_identity(state_dir)
        .map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))?;
    let store = Store::new().map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))?;
    store
        .build(KEYRING_SERVICE, &identity, None)
        .map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))
}

fn load_or_create_keyring_key(
    state_dir: &Path,
    db_exists: bool,
) -> Result<Zeroizing<[u8; 32]>, KeyringAttemptError> {
    let entry = vault_keyring_entry(state_dir)?;
    match entry.get_secret() {
        Ok(secret) => {
            let secret = Zeroizing::new(secret);
            if secret.len() == 32 {
                let mut key = Zeroizing::new([0u8; 32]);
                key.copy_from_slice(&secret);
                return Ok(key);
            }
            if db_exists {
                return Err(KeyringAttemptError::KeyMissingForExistingDb(
                    "vault key in OS keyring has invalid length".into(),
                ));
            }
            create_keyring_key(&entry)
        }
        Err(keyring_core::Error::NoEntry) => {
            if db_exists {
                return Err(KeyringAttemptError::KeyMissingForExistingDb(
                    "encrypted vault exists but its OS keyring key is missing".into(),
                ));
            }
            create_keyring_key(&entry)
        }
        Err(err) => Err(KeyringAttemptError::Unavailable(err.to_string())),
    }
}

fn create_keyring_key(
    entry: &keyring_core::Entry,
) -> Result<Zeroizing<[u8; 32]>, KeyringAttemptError> {
    let key = random_bytes::<32>().map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))?;
    entry
        .set_secret(key.as_ref())
        .map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))?;
    let saved = Zeroizing::new(
        entry
            .get_secret()
            .map_err(|e| KeyringAttemptError::Unavailable(e.to_string()))?,
    );
    if saved.as_slice() != key.as_ref() {
        return Err(KeyringAttemptError::Unavailable(
            "OS keyring did not retain the vault key".into(),
        ));
    }
    Ok(key)
}

fn load_or_create_file_key(
    key_path: &Path,
    db_exists: bool,
) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    if key_path.is_file() {
        let raw = Zeroizing::new(fs::read_to_string(key_path)?);
        let decoded = Zeroizing::new(
            hex::decode(raw.trim())
                .map_err(|_| CryptoError::VaultKey("local vault key file is malformed".into()))?,
        );
        if decoded.len() != 32 {
            return Err(CryptoError::VaultKey(
                "local vault key file has invalid length".into(),
            ));
        }
        let mut key = Zeroizing::new([0u8; 32]);
        key.copy_from_slice(&decoded);
        return Ok(key);
    }

    if db_exists {
        return Err(CryptoError::VaultKey(
            "encrypted vault exists but its key file is missing".into(),
        ));
    }

    let parent = key_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_private_dir(parent)?;

    let key = random_bytes::<32>()?;
    let hex_key = Zeroizing::new(hex::encode(key.as_slice()));
    let mut temp = NamedTempFile::new_in(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    temp.write_all(hex_key.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(key_path)
        .map_err(|e| CryptoError::Io(e.error))?;
    Ok(key)
}
