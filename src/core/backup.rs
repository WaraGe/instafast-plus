//! Encrypted `.ifbackup` ZIP export and import for InstaFast Plus.
//!
//! Layout of an `.ifbackup` archive:
//! - `manifest.json`: unencrypted metadata (format version, KDF salt/rounds,
//!   AES-256-GCM nonce, payload SHA-256, media file count, `excludes_sessions: true`).
//! - `payload.enc`: AES-256-GCM ciphertext (with AAD `instafast-plus:ifbackup:v1`)
//!   wrapping a deflated inner ZIP containing:
//!   - `config.json` (`AppConfig`)
//!   - `vault_snapshot.json` (vault JSON snapshot from SQLCipher Vault)
//!   - optional `media/<rel_path>` files (explicitly excluding any WebKit
//!     session, cookie, or storage directories so credentials never leak).

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::core::config::{AppConfig, validate_and_clamp};
use crate::core::crypto::{
    BACKUP_KDF_ROUNDS, CryptoError, decrypt_aes256_gcm, derive_key_pbkdf2, encrypt_aes256_gcm,
    random_bytes, sha256_hex,
};
use crate::core::paths::ensure_private_dir;

pub const IFBACKUP_FORMAT_VERSION: u32 = 1;
pub const IFBACKUP_MAGIC: &str = "instafast-plus-backup-v1";
pub const IFBACKUP_AAD: &[u8] = b"instafast-plus:ifbackup:v1";
pub const MAX_BACKUP_KDF_ROUNDS: u32 = 2_000_000;
/// Cap individual manifest size to 4 MiB to avoid memory exhaustion on malformed archives.
const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: u64 = 640 * 1024 * 1024;
const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
/// Default aggregate cap for bundled downloaded media (512 MiB).
pub const DEFAULT_MAX_MEDIA_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("passphrase cannot be empty for encrypted .ifbackup archives")]
    EmptyPassphrase,
    #[error("backup archive is invalid: {0}")]
    InvalidArchive(String),
    #[error("unsupported backup format version: {0}")]
    UnsupportedVersion(u32),
    #[error("invalid or unsafe path inside backup: {0}")]
    UnsafePath(String),
    #[error("backup integrity checksum mismatch")]
    ChecksumMismatch,
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),
}

/// Unencrypted manifest stored at `manifest.json` inside `.ifbackup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub magic: String,
    pub format_version: u32,
    pub created_at: i64,
    pub app_version: String,
    pub encrypted: bool,
    pub cipher: String,
    pub kdf_algorithm: String,
    pub kdf_salt_hex: String,
    pub kdf_rounds: u32,
    pub nonce_hex: String,
    pub payload_sha256: String,
    pub media_files_count: usize,
    /// Always `true`: WebKit sessions, cookies, and storage are strictly excluded.
    pub excludes_sessions: bool,
}

/// Inputs to [`export_backup`].
#[derive(Debug, Clone)]
pub struct BackupExportOptions {
    pub passphrase: String,
    pub include_media: bool,
    pub media_dir: Option<PathBuf>,
    pub max_media_bytes: u64,
    /// KDF round count (defaults to [`BACKUP_KDF_ROUNDS`] = 200,000).
    pub kdf_rounds: u32,
}

impl BackupExportOptions {
    pub fn new(
        passphrase: impl Into<String>,
        include_media: bool,
        media_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            passphrase: passphrase.into(),
            include_media,
            media_dir,
            max_media_bytes: DEFAULT_MAX_MEDIA_BYTES,
            kdf_rounds: BACKUP_KDF_ROUNDS,
        }
    }
}

/// Summary returned after creating an `.ifbackup` archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupExportResult {
    pub path: PathBuf,
    pub manifest: BackupManifest,
    pub total_bytes: u64,
}

/// Decrypted contents restored from an `.ifbackup` archive.
#[derive(Debug, Clone)]
pub struct BackupImportResult {
    pub manifest: BackupManifest,
    pub config: AppConfig,
    pub vault_snapshot_json: String,
    pub restored_media_files: Vec<PathBuf>,
}

/// Returns `true` if `rel_path` belongs to WebKit sessions, cookies, or private
/// state that must NEVER be exported into or extracted from `.ifbackup`.
pub fn is_excluded_session_path(rel_path: &Path) -> bool {
    for component in rel_path.components() {
        let Component::Normal(segment) = component else {
            return true;
        };
        let lower = segment.to_string_lossy().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "webkit-data"
                | "webkit-cache"
                | "accounts"
                | "cookies.sqlite"
                | "cookies.sqlite-wal"
                | "cookies.sqlite-shm"
                | "cookies.binarycookies"
                | "localstorage"
                | "indexeddb"
                | "sessionstorage"
                | "databases"
                | "serviceworkers"
                | "session.db"
                | "vault.key"
                | "instance.lock"
                | "instance.sock"
        ) || lower.contains("cookie")
            || lower.contains("webkit-data")
            || lower.contains("webkit-cache")
        {
            return true;
        }
    }
    false
}

/// Exports `config`, `vault_snapshot_json`, and optional downloaded media into
/// an AES-256-GCM encrypted `.ifbackup` ZIP written atomically.
pub fn export_backup(
    dest: &Path,
    config: &AppConfig,
    vault_snapshot_json: &str,
    options: &BackupExportOptions,
) -> Result<BackupExportResult, BackupError> {
    if options.passphrase.is_empty() {
        return Err(BackupError::EmptyPassphrase);
    }
    let kdf_rounds = options.kdf_rounds.clamp(1, MAX_BACKUP_KDF_ROUNDS);

    let mut inner_buf = Vec::new();
    let mut media_files_count = 0usize;
    {
        let cursor = Cursor::new(&mut inner_buf);
        let mut inner_zip = ZipWriter::new(cursor);
        let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let config_json = serde_json::to_vec_pretty(config)?;
        inner_zip.start_file("config.json", deflate)?;
        inner_zip.write_all(&config_json)?;

        inner_zip.start_file("vault_snapshot.json", deflate)?;
        inner_zip.write_all(vault_snapshot_json.as_bytes())?;

        if options.include_media
            && let Some(media_root) = options.media_dir.as_deref()
            && media_root.is_dir()
        {
            let mut total_media = 0u64;
            media_files_count = collect_media_into_zip(
                &mut inner_zip,
                media_root,
                media_root,
                options.max_media_bytes,
                &mut total_media,
            )?;
        }

        inner_zip.finish()?;
    }

    let salt = random_bytes::<16>()?;
    let key = derive_key_pbkdf2(&options.passphrase, &*salt, kdf_rounds);
    let (nonce, ciphertext) = encrypt_aes256_gcm(&key, &inner_buf, IFBACKUP_AAD)?;
    let payload_sha256 = sha256_hex(&ciphertext);

    let manifest = BackupManifest {
        magic: IFBACKUP_MAGIC.to_owned(),
        format_version: IFBACKUP_FORMAT_VERSION,
        created_at: Utc::now().timestamp(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        encrypted: true,
        cipher: "aes-256-gcm".to_owned(),
        kdf_algorithm: "pbkdf2-hmac-sha256".to_owned(),
        kdf_salt_hex: hex::encode(salt.as_slice()),
        kdf_rounds,
        nonce_hex: hex::encode(nonce),
        payload_sha256,
        media_files_count,
        excludes_sessions: true,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;

    let dest_parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_private_dir(dest_parent)?;

    let mut temp = NamedTempFile::new_in(dest_parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    {
        let mut outer_zip = ZipWriter::new(temp.as_file_mut());
        outer_zip.start_file(
            "manifest.json",
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
        )?;
        outer_zip.write_all(&manifest_bytes)?;

        outer_zip.start_file(
            "payload.enc",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )?;
        outer_zip.write_all(&ciphertext)?;
        outer_zip.finish()?;
    }

    temp.as_file().sync_all()?;
    let total_bytes = temp.as_file().metadata()?.len();
    temp.persist(dest).map_err(|e| BackupError::Io(e.error))?;

    Ok(BackupExportResult {
        path: dest.to_path_buf(),
        manifest,
        total_bytes,
    })
}

/// Reads and validates only the unencrypted `manifest.json` from an `.ifbackup` file.
pub fn inspect_backup_manifest(path: &Path) -> Result<BackupManifest, BackupError> {
    let file = fs::File::open(path)?;
    let mut outer = ZipArchive::new(file)?;
    read_and_validate_manifest(&mut outer)
}

/// Decrypts, verifies, and imports an `.ifbackup` archive.
pub fn import_backup(
    archive_path: &Path,
    passphrase: &str,
    media_restore_dir: Option<&Path>,
) -> Result<BackupImportResult, BackupError> {
    if passphrase.is_empty() {
        return Err(BackupError::EmptyPassphrase);
    }
    let file = fs::File::open(archive_path)?;
    let mut outer = ZipArchive::new(file)?;
    let manifest = read_and_validate_manifest(&mut outer)?;

    let salt = hex::decode(&manifest.kdf_salt_hex)
        .map_err(|_| BackupError::InvalidArchive("invalid KDF salt hex".into()))?;
    if salt.len() < 8 || salt.len() > 64 {
        return Err(BackupError::InvalidArchive(
            "invalid KDF salt length".into(),
        ));
    }
    let nonce_vec = hex::decode(&manifest.nonce_hex)
        .map_err(|_| BackupError::InvalidArchive("invalid nonce hex".into()))?;
    let nonce: [u8; 12] = nonce_vec
        .try_into()
        .map_err(|_| BackupError::InvalidArchive("AES-GCM nonce must be 12 bytes".into()))?;

    let ciphertext = read_backup_entry(
        outer
            .by_name("payload.enc")
            .map_err(|_| BackupError::InvalidArchive("missing payload.enc".into()))?,
        MAX_PAYLOAD_BYTES,
    )?;

    if sha256_hex(&ciphertext) != manifest.payload_sha256 {
        return Err(BackupError::ChecksumMismatch);
    }

    let key = derive_key_pbkdf2(passphrase, &salt, manifest.kdf_rounds);
    let plaintext = decrypt_aes256_gcm(&key, &nonce, &ciphertext, IFBACKUP_AAD)?;

    let mut inner = ZipArchive::new(Cursor::new(plaintext))?;

    let config_raw = read_backup_entry(
        inner.by_name("config.json").map_err(|_| {
            BackupError::InvalidArchive("missing config.json inside payload".into())
        })?,
        MAX_CONFIG_BYTES,
    )?;
    let mut config: AppConfig = serde_json::from_slice(&config_raw)?;
    validate_and_clamp(&mut config);

    let vault_snapshot_json = match inner.by_name("vault_snapshot.json") {
        Ok(entry) => String::from_utf8(read_backup_entry(entry, MAX_SNAPSHOT_BYTES)?)
            .map_err(|_| BackupError::InvalidArchive("invalid UTF-8 in vault snapshot".into()))?,
        Err(zip::result::ZipError::FileNotFound) => String::new(),
        Err(err) => return Err(err.into()),
    };

    let mut restored_media_files = Vec::new();
    if let Some(dest_media_root) = media_restore_dir {
        for idx in 0..inner.len() {
            let mut entry = inner.by_index(idx)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry
                .name()
                .map_err(|_| BackupError::InvalidArchive("non-UTF-8 entry name".into()))?
                .into_owned();
            let Some(rel_str) = name.strip_prefix("media/") else {
                continue;
            };
            let rel_path = Path::new(rel_str);
            validate_safe_relative_path(rel_path)?;
            if is_excluded_session_path(rel_path) {
                return Err(BackupError::UnsafePath(name));
            }
            let target = dest_media_root.join(rel_path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = fs::File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
            restored_media_files.push(target);
        }
    }

    Ok(BackupImportResult {
        manifest,
        config,
        vault_snapshot_json,
        restored_media_files,
    })
}

fn read_backup_entry(
    entry: zip::read::ZipFile<'_, impl Read>,
    max: u64,
) -> Result<Vec<u8>, BackupError> {
    if entry.size() > max {
        return Err(BackupError::InvalidArchive(
            "backup entry exceeds size limit".into(),
        ));
    }
    let mut bytes = Vec::new();
    entry.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(BackupError::InvalidArchive(
            "backup entry exceeds size limit".into(),
        ));
    }
    Ok(bytes)
}

fn read_and_validate_manifest<R: Read + std::io::Seek>(
    outer: &mut ZipArchive<R>,
) -> Result<BackupManifest, BackupError> {
    let mut entry = outer
        .by_name("manifest.json")
        .map_err(|_| BackupError::InvalidArchive("missing manifest.json".into()))?;
    if entry.size() > MAX_MANIFEST_BYTES {
        return Err(BackupError::InvalidArchive(
            "manifest.json exceeds size limit".into(),
        ));
    }
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    let manifest: BackupManifest = serde_json::from_str(&raw)?;
    if manifest.magic != IFBACKUP_MAGIC {
        return Err(BackupError::InvalidArchive(
            "unrecognized backup magic header".into(),
        ));
    }
    if manifest.format_version != IFBACKUP_FORMAT_VERSION {
        return Err(BackupError::UnsupportedVersion(manifest.format_version));
    }
    if !manifest.encrypted || manifest.cipher != "aes-256-gcm" {
        return Err(BackupError::InvalidArchive(
            "unsupported backup cipher".into(),
        ));
    }
    if manifest.kdf_rounds == 0 || manifest.kdf_rounds > MAX_BACKUP_KDF_ROUNDS {
        return Err(BackupError::InvalidArchive(
            "invalid KDF round count".into(),
        ));
    }
    if manifest.payload_sha256.len() != 64
        || !manifest
            .payload_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err(BackupError::InvalidArchive(
            "invalid payload SHA-256 checksum".into(),
        ));
    }
    Ok(manifest)
}

fn validate_safe_relative_path(path: &Path) -> Result<(), BackupError> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(BackupError::UnsafePath(path.display().to_string()));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(BackupError::UnsafePath(path.display().to_string()));
        }
    }
    Ok(())
}

fn collect_media_into_zip<W: Write + std::io::Seek>(
    zip: &mut ZipWriter<W>,
    root: &Path,
    dir: &Path,
    max_total_bytes: u64,
    running_bytes: &mut u64,
) -> Result<usize, BackupError> {
    let mut count = 0usize;
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

    for path in entries {
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        if is_excluded_session_path(rel) {
            continue;
        }
        if meta.is_dir() {
            count += collect_media_into_zip(zip, root, &path, max_total_bytes, running_bytes)?;
        } else if meta.is_file() {
            let size = meta.len();
            if running_bytes.saturating_add(size) > max_total_bytes {
                continue;
            }
            let rel_posix = rel
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => s.to_str(),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/");
            if rel_posix.is_empty() {
                continue;
            }
            zip.start_file(format!("media/{rel_posix}"), stored)?;
            let mut f = fs::File::open(&path)?;
            std::io::copy(&mut f, zip)?;
            *running_bytes = running_bytes.saturating_add(size);
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_preferences_round_trip_and_reject_wrong_password() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.ifbackup");
        let config = AppConfig {
            ghost_direct: true,
            manual_mark_read: true,
            ..AppConfig::default()
        };
        let options = BackupExportOptions {
            kdf_rounds: 1_000,
            ..BackupExportOptions::new("test passphrase", false, None)
        };
        export_backup(&path, &config, "{}", &options).unwrap();
        assert!(import_backup(&path, "wrong password", None).is_err());
        let restored = import_backup(&path, "test passphrase", None).unwrap();
        assert!(restored.config.ghost_direct && restored.config.manual_mark_read);
        assert!(restored.manifest.excludes_sessions);
        assert!(restored.restored_media_files.is_empty());
    }
}
