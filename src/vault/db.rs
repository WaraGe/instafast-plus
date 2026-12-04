//! SQLCipher-encrypted SQLite database and schema v1 migrations per account.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};
use zeroize::Zeroize;

use super::{VaultError, VaultResult};

pub const SCHEMA_VERSION: i32 = 1;

const SCHEMA_V1_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS direct_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    message_id TEXT NOT NULL,
    thread_id TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    content TEXT NOT NULL DEFAULT '',
    media_url TEXT,
    timestamp INTEGER NOT NULL DEFAULT 0,
    captured_at INTEGER NOT NULL,
    is_deleted INTEGER NOT NULL DEFAULT 0,
    UNIQUE(account_id, message_id)
);

CREATE INDEX IF NOT EXISTS idx_direct_messages_thread
    ON direct_messages(account_id, thread_id, timestamp);

CREATE TABLE IF NOT EXISTS deleted_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    message_id TEXT NOT NULL,
    thread_id TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    content TEXT NOT NULL DEFAULT '',
    media_url TEXT,
    original_timestamp INTEGER NOT NULL DEFAULT 0,
    deleted_at INTEGER NOT NULL,
    UNIQUE(account_id, message_id)
);

CREATE INDEX IF NOT EXISTS idx_deleted_messages_recent
    ON deleted_messages(account_id, deleted_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_deleted_messages_thread
    ON deleted_messages(account_id, thread_id, deleted_at DESC);

CREATE TABLE IF NOT EXISTS view_once_captures (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    capture_id TEXT NOT NULL,
    thread_id TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    media_type TEXT NOT NULL DEFAULT 'photo',
    source_url TEXT NOT NULL DEFAULT '',
    local_path TEXT NOT NULL DEFAULT '',
    caption TEXT NOT NULL DEFAULT '',
    captured_at INTEGER NOT NULL,
    UNIQUE(account_id, capture_id)
);

CREATE INDEX IF NOT EXISTS idx_view_once_recent
    ON view_once_captures(account_id, captured_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS downloads (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    media_type TEXT NOT NULL DEFAULT 'feed_photo',
    source_url TEXT NOT NULL DEFAULT '',
    local_path TEXT NOT NULL DEFAULT '',
    resolution TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'queued',
    bytes_total INTEGER NOT NULL DEFAULT 0,
    bytes_done INTEGER NOT NULL DEFAULT 0,
    username TEXT NOT NULL DEFAULT '',
    error_message TEXT,
    created_at INTEGER NOT NULL,
    completed_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_downloads_recent
    ON downloads(account_id, created_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS follower_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    username TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    avatar_url TEXT NOT NULL DEFAULT '',
    relationship TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    UNIQUE(account_id, relationship, username)
);

CREATE INDEX IF NOT EXISTS idx_follower_snapshots_active
    ON follower_snapshots(account_id, relationship, active, username);

CREATE TABLE IF NOT EXISTS unfollow_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    username TEXT NOT NULL,
    display_name TEXT NOT NULL DEFAULT '',
    avatar_url TEXT NOT NULL DEFAULT '',
    relationship TEXT NOT NULL DEFAULT 'follower',
    first_seen INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    unfollowed_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_unfollow_events_recent
    ON unfollow_events(account_id, unfollowed_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS translations_cache (
    source_hash TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    translated_text TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (source_hash, target_lang)
);

CREATE INDEX IF NOT EXISTS idx_translations_cache_created
    ON translations_cache(created_at DESC);
"#;

pub struct VaultDb {
    conn: Connection,
    path: PathBuf,
}

impl VaultDb {
    /// Opens or creates a SQLCipher-encrypted database at `path` unlocked by raw 32-byte `key`.
    pub fn open(path: impl AsRef<Path>, key: &[u8; 32]) -> VaultResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
            set_dir_owner_only(parent);
        }

        let conn = Connection::open(&path)?;

        // Unlock SQLCipher using a raw 256-bit hex key (`x'<64hex>'`).
        let mut key_hex = hex::encode(key);
        let mut key_pragma = format!("PRAGMA key = \"x'{key_hex}'\";");
        let key_result = conn.execute_batch(&key_pragma);
        key_hex.zeroize();
        key_pragma.zeroize();
        key_result?;

        // Verify SQLCipher runtime is genuinely active.
        let cipher_version: Option<String> = conn
            .query_row("PRAGMA cipher_version;", [], |row| row.get(0))
            .optional()?;
        if cipher_version
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
        {
            return Err(VaultError::CipherUnavailable);
        }

        // Verify key correctness against sqlite_master (fails with NOTADB on wrong key).
        let master_check: rusqlite::Result<i64> =
            conn.query_row("SELECT count(*) FROM sqlite_master;", [], |row| row.get(0));
        if let Err(err) = master_check {
            return Err(classify_unlock_error(err));
        }

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\n\
             PRAGMA foreign_keys = ON;\n\
             PRAGMA synchronous = NORMAL;\n\
             PRAGMA busy_timeout = 5000;",
        )?;

        let db = Self { conn, path };
        db.run_migrations()?;
        db.enforce_file_permissions()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn cipher_version(&self) -> VaultResult<String> {
        let version: Option<String> = self
            .conn
            .query_row("PRAGMA cipher_version;", [], |row| row.get(0))
            .optional()?;
        version
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or(VaultError::CipherUnavailable)
    }

    pub fn schema_version(&self) -> VaultResult<i32> {
        let version: i32 = self
            .conn
            .query_row("PRAGMA user_version;", [], |row| row.get(0))?;
        Ok(version)
    }

    pub fn checkpoint(&self) -> VaultResult<()> {
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    pub fn get_cached_translation(
        &self,
        source_hash: &str,
        target_lang: &str,
    ) -> VaultResult<Option<String>> {
        let res = self
            .conn
            .query_row(
                "SELECT translated_text FROM translations_cache
                 WHERE source_hash = ?1 AND target_lang = ?2",
                params![source_hash, target_lang],
                |row| row.get(0),
            )
            .optional()?;
        Ok(res)
    }

    pub fn put_cached_translation(
        &self,
        source_hash: &str,
        target_lang: &str,
        translated_text: &str,
        created_at: i64,
    ) -> VaultResult<()> {
        self.conn.execute(
            "INSERT INTO translations_cache (source_hash, target_lang, translated_text, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source_hash, target_lang) DO UPDATE SET
                 translated_text = excluded.translated_text,
                 created_at = excluded.created_at",
            params![source_hash, target_lang, translated_text, created_at],
        )?;
        Ok(())
    }

    fn run_migrations(&self) -> VaultResult<()> {
        let current = self.schema_version()?;
        if current < SCHEMA_VERSION {
            self.conn.execute_batch(SCHEMA_V1_SQL)?;
            self.conn
                .execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    fn enforce_file_permissions(&self) -> VaultResult<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for suffix in ["", "-wal", "-shm"] {
                let candidate = if suffix.is_empty() {
                    self.path.clone()
                } else {
                    let mut os = self.path.as_os_str().to_os_string();
                    os.push(suffix);
                    PathBuf::from(os)
                };
                if candidate.exists() {
                    let _ = fs::set_permissions(&candidate, fs::Permissions::from_mode(0o600));
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

pub(crate) fn normalize_account_id(account_id: &str) -> &str {
    let trimmed = account_id.trim();
    if trimmed.is_empty() {
        "primary"
    } else {
        trimmed
    }
}

fn classify_unlock_error(err: rusqlite::Error) -> VaultError {
    if let rusqlite::Error::SqliteFailure(sqlite_err, _) = &err
        && matches!(
            sqlite_err.code,
            rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt
        )
    {
        return VaultError::WrongKey;
    }
    let msg = err.to_string().to_ascii_lowercase();
    if msg.contains("not a database") || msg.contains("file is encrypted") {
        return VaultError::WrongKey;
    }
    VaultError::Sql(err)
}

#[cfg(unix)]
fn set_dir_owner_only(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_dir_owner_only(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlcipher_encrypts_and_rejects_wrong_key() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("vault.db");
        let key1 = [0x11u8; 32];
        let key2 = [0x22u8; 32];

        {
            let db = VaultDb::open(&db_path, &key1).unwrap();
            assert!(!db.cipher_version().unwrap().is_empty());
            assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
            db.put_cached_translation("hash1", "pt", "Olá mundo", 123456)
                .unwrap();
            db.checkpoint().unwrap();
        }

        // Raw file bytes must not contain plaintext SQLite header or data.
        let raw = fs::read(&db_path).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3\0"));

        // Opening with wrong key must return VaultError::WrongKey.
        let err = VaultDb::open(&db_path, &key2).err().unwrap();
        assert!(matches!(err, VaultError::WrongKey));

        // Re-opening with right key reads cached row cleanly.
        let db = VaultDb::open(&db_path, &key1).unwrap();
        assert_eq!(
            db.get_cached_translation("hash1", "pt").unwrap().as_deref(),
            Some("Olá mundo")
        );
    }
}
