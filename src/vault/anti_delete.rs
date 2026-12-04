//! Anti-Delete Direct message preservation and Anti-View-Once media capture archival.

use rusqlite::{OptionalExtension, params, types::Value};
use serde::{Deserialize, Serialize};

use super::db::{VaultDb, normalize_account_id, now_unix};
use super::{VaultError, VaultResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectMessage {
    pub id: i64,
    pub account_id: String,
    pub message_id: String,
    pub thread_id: String,
    pub sender: String,
    pub content: String,
    pub media_url: Option<String>,
    pub timestamp: i64,
    pub captured_at: i64,
    pub is_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordDirectMessageInput {
    pub account_id: String,
    pub message_id: String,
    pub thread_id: String,
    pub sender: String,
    pub content: String,
    pub media_url: Option<String>,
    pub timestamp: i64,
}

impl Default for RecordDirectMessageInput {
    fn default() -> Self {
        Self {
            account_id: "primary".to_string(),
            message_id: String::new(),
            thread_id: String::new(),
            sender: String::new(),
            content: String::new(),
            media_url: None,
            timestamp: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedMessage {
    pub id: i64,
    pub account_id: String,
    pub message_id: String,
    pub thread_id: String,
    pub sender: String,
    pub content: String,
    pub media_url: Option<String>,
    pub original_timestamp: i64,
    pub deleted_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordDeletedMessageInput {
    pub account_id: String,
    pub message_id: String,
    pub thread_id: String,
    pub sender: String,
    pub content: Option<String>,
    pub media_url: Option<String>,
    pub deleted_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewOnceCapture {
    pub id: i64,
    pub account_id: String,
    pub capture_id: String,
    pub thread_id: String,
    pub sender: String,
    pub media_type: String,
    pub source_url: String,
    pub local_path: String,
    pub caption: String,
    pub captured_at: i64,
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
    #[serde(default)]
    pub thread_aliases: Vec<String>,
}

fn default_view_mode() -> String {
    "once".to_string()
}

impl ViewOnceCapture {
    /// Returns `"video"` or `"image"`, normalizing legacy `"photo"` and checking local file extension.
    pub fn normalized_media_type(&self) -> &'static str {
        let lower = self.media_type.trim().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "video" | "feed_video" | "reel" | "video/mp4" | "mp4" | "webm" | "mov"
        ) {
            return "video";
        }
        let path_lower = self.local_path.to_ascii_lowercase();
        if path_lower.ends_with(".mp4")
            || path_lower.ends_with(".webm")
            || path_lower.ends_with(".mov")
            || path_lower.ends_with(".m4v")
        {
            return "video";
        }
        "image"
    }

    /// Returns `true` when `local_path` points to an existing non-empty file on disk.
    pub fn has_local_file(&self) -> bool {
        let trimmed = self.local_path.trim();
        if trimmed.is_empty() {
            return false;
        }
        std::fs::metadata(trimmed)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    }

    /// Converts this capture into the wire format returned by `RustCommand::ViewOnceResolveResult`.
    pub fn to_resolved_item(&self) -> crate::ipc::ViewOnceResolvedItem {
        crate::ipc::ViewOnceResolvedItem {
            capture_id: self.capture_id.clone(),
            thread_id: self.thread_id.clone(),
            sender: self.sender.clone(),
            media_type: self.normalized_media_type().to_owned(),
            view_mode: normalize_view_mode(Some(&self.view_mode)),
            local_ready: self.has_local_file(),
            source_url: (!self.source_url.trim().is_empty()).then(|| self.source_url.clone()),
            captured_at: self.captured_at,
        }
    }
}

/// Normalizes Slide integer or `direct_v2` string view modes into `"once"`, `"replayable"`, or `"permanent"`.
pub fn normalize_view_mode(raw: Option<&str>) -> String {
    match raw.map(str::trim).unwrap_or("").to_ascii_lowercase().as_str() {
        "replayable" | "allow_replay" | "1" => "replayable".to_string(),
        "permanent" | "keep_in_chat" | "2" => "permanent".to_string(),
        _ => "once".to_string(),
    }
}

/// Normalizes a View-Once media type hint into `"image"` or `"video"`.
pub fn normalize_view_once_media_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "video" | "feed_video" | "reel" | "video/mp4" | "video/webm" | "2" => "video",
        _ => "image",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordViewOnceInput {
    pub account_id: String,
    pub capture_id: String,
    pub thread_id: String,
    pub sender: String,
    pub media_type: String,
    pub source_url: String,
    pub local_path: String,
    pub caption: String,
    pub captured_at: i64,
}

impl Default for RecordViewOnceInput {
    fn default() -> Self {
        Self {
            account_id: "primary".to_string(),
            capture_id: String::new(),
            thread_id: String::new(),
            sender: String::new(),
            media_type: "photo".to_string(),
            source_url: String::new(),
            local_path: String::new(),
            caption: String::new(),
            captured_at: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AntiDeleteFilter {
    pub account_id: Option<String>,
    pub thread_id: Option<String>,
    pub search: Option<String>,
    pub limit: usize,
    pub offset: usize,
}

/// Records or updates an incoming Direct message in `direct_messages`.
/// Never overwrites existing non-empty content once the message has been marked deleted.
pub fn record_direct_message(
    db: &VaultDb,
    input: &RecordDirectMessageInput,
) -> VaultResult<DirectMessage> {
    let message_id = input.message_id.trim();
    if message_id.is_empty() {
        return Err(VaultError::InvalidInput(
            "message_id cannot be empty".to_string(),
        ));
    }

    let account_id = normalize_account_id(&input.account_id);
    let now = now_unix();
    let timestamp = if input.timestamp > 0 {
        input.timestamp
    } else {
        now
    };
    let media_url = input
        .media_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    db.conn().execute(
        "INSERT INTO direct_messages (
             account_id, message_id, thread_id, sender, content, media_url,
             timestamp, captured_at, is_deleted
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)
         ON CONFLICT(account_id, message_id) DO UPDATE SET
             thread_id = CASE
                 WHEN excluded.thread_id != '' THEN excluded.thread_id
                 ELSE direct_messages.thread_id
             END,
             sender = CASE
                 WHEN excluded.sender != '' THEN excluded.sender
                 ELSE direct_messages.sender
             END,
             content = CASE
                 WHEN direct_messages.is_deleted = 0 AND excluded.content != '' THEN excluded.content
                 WHEN direct_messages.content = '' AND excluded.content != '' THEN excluded.content
                 ELSE direct_messages.content
             END,
             media_url = COALESCE(excluded.media_url, direct_messages.media_url),
             timestamp = CASE
                 WHEN direct_messages.timestamp = 0 THEN excluded.timestamp
                 ELSE direct_messages.timestamp
             END",
        params![
            account_id,
            message_id,
            input.thread_id.trim(),
            input.sender.trim(),
            input.content,
            media_url,
            timestamp,
            now,
        ],
    )?;

    get_direct_message(db, account_id, message_id)?.ok_or_else(|| {
        VaultError::NotFound(format!("direct message {account_id}:{message_id} not found"))
    })
}

pub fn get_direct_message(
    db: &VaultDb,
    account_id: &str,
    message_id: &str,
) -> VaultResult<Option<DirectMessage>> {
    let account_id = normalize_account_id(account_id);
    let row = db
        .conn()
        .query_row(
            "SELECT id, account_id, message_id, thread_id, sender, content, media_url,
                    timestamp, captured_at, is_deleted
             FROM direct_messages
             WHERE account_id = ?1 AND message_id = ?2",
            params![account_id, message_id.trim()],
            map_direct_message_row,
        )
        .optional()?;
    Ok(row)
}

/// Marks a Direct message as unsent/deleted and preserves it in `deleted_messages`.
/// If the message was already recorded in `direct_messages`, its original sender/content/media
/// are preserved even when the delete event payload omits them.
pub fn record_deleted_message(
    db: &VaultDb,
    input: &RecordDeletedMessageInput,
) -> VaultResult<DeletedMessage> {
    let message_id = input.message_id.trim();
    if message_id.is_empty() {
        return Err(VaultError::InvalidInput(
            "deleted message_id cannot be empty".to_string(),
        ));
    }

    let account_id = normalize_account_id(&input.account_id);
    let deleted_at = if input.deleted_at > 0 {
        input.deleted_at
    } else {
        now_unix()
    };

    let existing = get_direct_message(db, account_id, message_id)?;

    let thread_id = if !input.thread_id.trim().is_empty() {
        input.thread_id.trim().to_string()
    } else {
        existing
            .as_ref()
            .map(|m| m.thread_id.clone())
            .unwrap_or_default()
    };

    let sender = if !input.sender.trim().is_empty() {
        input.sender.trim().to_string()
    } else {
        existing
            .as_ref()
            .map(|m| m.sender.clone())
            .unwrap_or_default()
    };

    let content = existing
        .as_ref()
        .filter(|m| !m.content.is_empty())
        .map(|m| m.content.clone())
        .or_else(|| input.content.clone())
        .unwrap_or_default();

    let media_url = existing
        .as_ref()
        .and_then(|m| m.media_url.clone())
        .or_else(|| {
            input
                .media_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
        });

    let original_timestamp = existing
        .as_ref()
        .map(|m| m.timestamp)
        .unwrap_or(deleted_at);

    db.conn().execute(
        "UPDATE direct_messages SET is_deleted = 1 WHERE account_id = ?1 AND message_id = ?2",
        params![account_id, message_id],
    )?;

    db.conn().execute(
        "INSERT INTO deleted_messages (
             account_id, message_id, thread_id, sender, content, media_url,
             original_timestamp, deleted_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(account_id, message_id) DO UPDATE SET
             thread_id = CASE WHEN deleted_messages.thread_id = '' THEN excluded.thread_id ELSE deleted_messages.thread_id END,
             sender = CASE WHEN deleted_messages.sender = '' THEN excluded.sender ELSE deleted_messages.sender END,
             content = CASE WHEN deleted_messages.content = '' THEN excluded.content ELSE deleted_messages.content END,
             media_url = COALESCE(deleted_messages.media_url, excluded.media_url)",
        params![
            account_id,
            message_id,
            thread_id,
            sender,
            content,
            media_url,
            original_timestamp,
            deleted_at,
        ],
    )?;

    get_deleted_message(db, account_id, message_id)?.ok_or_else(|| {
        VaultError::NotFound(format!("deleted message {account_id}:{message_id} missing"))
    })
}

/// Convenience wrapper when detecting an unsend event for an already-captured `message_id`.
pub fn mark_message_deleted(
    db: &VaultDb,
    account_id: &str,
    message_id: &str,
    thread_id: Option<&str>,
    deleted_at: i64,
) -> VaultResult<Option<DeletedMessage>> {
    let account_id = normalize_account_id(account_id);
    let Some(existing) = get_direct_message(db, account_id, message_id)? else {
        return Ok(None);
    };
    let input = RecordDeletedMessageInput {
        account_id: account_id.to_string(),
        message_id: existing.message_id,
        thread_id: thread_id
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string)
            .unwrap_or(existing.thread_id),
        sender: existing.sender,
        content: Some(existing.content),
        media_url: existing.media_url,
        deleted_at,
    };
    record_deleted_message(db, &input).map(Some)
}

pub fn get_deleted_message(
    db: &VaultDb,
    account_id: &str,
    message_id: &str,
) -> VaultResult<Option<DeletedMessage>> {
    let account_id = normalize_account_id(account_id);
    let row = db
        .conn()
        .query_row(
            "SELECT id, account_id, message_id, thread_id, sender, content, media_url,
                    original_timestamp, deleted_at
             FROM deleted_messages
             WHERE account_id = ?1 AND message_id = ?2",
            params![account_id, message_id.trim()],
            map_deleted_message_row,
        )
        .optional()?;
    Ok(row)
}

pub fn list_deleted_messages(
    db: &VaultDb,
    filter: &AntiDeleteFilter,
) -> VaultResult<Vec<DeletedMessage>> {
    let mut sql = String::from(
        "SELECT id, account_id, message_id, thread_id, sender, content, media_url,
                original_timestamp, deleted_at
         FROM deleted_messages
         WHERE 1 = 1",
    );
    let mut bind_values: Vec<Value> = Vec::new();

    if let Some(acc) = filter
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        bind_values.push(Value::Text(acc.to_string()));
        sql.push_str(&format!(" AND account_id = ?{}", bind_values.len()));
    }
    if let Some(thread) = filter
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        bind_values.push(Value::Text(thread.to_string()));
        sql.push_str(&format!(" AND thread_id = ?{}", bind_values.len()));
    }
    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let escaped = escape_like(search);
        bind_values.push(Value::Text(format!("%{escaped}%")));
        let idx = bind_values.len();
        sql.push_str(&format!(
            " AND (sender LIKE ?{idx} ESCAPE '\\' OR content LIKE ?{idx} ESCAPE '\\' OR thread_id LIKE ?{idx} ESCAPE '\\')"
        ));
    }

    let limit = if filter.limit == 0 { 200 } else { filter.limit } as i64;
    let offset = filter.offset as i64;
    bind_values.push(Value::Integer(limit));
    let limit_idx = bind_values.len();
    bind_values.push(Value::Integer(offset));
    let offset_idx = bind_values.len();

    sql.push_str(&format!(
        " ORDER BY deleted_at DESC, id DESC LIMIT ?{limit_idx} OFFSET ?{offset_idx}"
    ));

    let mut stmt = db.conn().prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params_from_iter(bind_values.iter()),
        map_deleted_message_row,
    )?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn delete_preserved_message(
    db: &VaultDb,
    account_id: &str,
    message_id: &str,
) -> VaultResult<bool> {
    let account_id = normalize_account_id(account_id);
    let rows = db.conn().execute(
        "DELETE FROM deleted_messages WHERE account_id = ?1 AND message_id = ?2",
        params![account_id, message_id.trim()],
    )?;
    Ok(rows > 0)
}

pub fn count_deleted_messages(db: &VaultDb, account_id: Option<&str>) -> VaultResult<u64> {
    let count: i64 = if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
        db.conn().query_row(
            "SELECT count(*) FROM deleted_messages WHERE account_id = ?1",
            params![acc],
            |r| r.get(0),
        )?
    } else {
        db.conn()
            .query_row("SELECT count(*) FROM deleted_messages", [], |r| r.get(0))?
    };
    Ok(count.max(0) as u64)
}

/// Ensures additive `view_mode` and `thread_aliases` columns exist on `view_once_captures`
/// while preserving full backwards compatibility with existing schema v1 `vault.db` files.
pub(crate) fn ensure_view_once_extended_columns(db: &VaultDb) -> VaultResult<()> {
    let mut has_view_mode = false;
    let mut has_thread_aliases = false;
    {
        let mut stmt = db.conn().prepare("PRAGMA table_info(view_once_captures);")?;
        let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for col in cols {
            match col?.as_str() {
                "view_mode" => has_view_mode = true,
                "thread_aliases" => has_thread_aliases = true,
                _ => {}
            }
        }
    }
    if !has_view_mode {
        db.conn().execute(
            "ALTER TABLE view_once_captures ADD COLUMN view_mode TEXT NOT NULL DEFAULT 'once';",
            [],
        )?;
    }
    if !has_thread_aliases {
        db.conn().execute(
            "ALTER TABLE view_once_captures ADD COLUMN thread_aliases TEXT NOT NULL DEFAULT '';",
            [],
        )?;
    }
    Ok(())
}

fn encode_thread_aliases(primary_thread_id: &str, aliases: &[String]) -> String {
    let mut unique: Vec<String> = Vec::new();
    let mut push_clean = |raw: &str| {
        let cleaned = raw.trim().replace('|', "");
        if cleaned.is_empty() {
            return;
        }
        if !unique.iter().any(|existing| existing == &cleaned) {
            unique.push(cleaned);
        }
    };
    push_clean(primary_thread_id);
    for alias in aliases {
        push_clean(alias);
    }
    if unique.is_empty() {
        String::new()
    } else {
        format!("|{}|", unique.join("|"))
    }
}

fn decode_thread_aliases(raw: &str) -> Vec<String> {
    raw.split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

/// Records an Anti-View-Once media capture saved locally before expiration.
pub fn record_view_once_capture(
    db: &VaultDb,
    input: &RecordViewOnceInput,
) -> VaultResult<ViewOnceCapture> {
    let inferred_mode = match input.caption.trim().to_ascii_lowercase().as_str() {
        "once" | "replayable" | "permanent" => Some(input.caption.trim()),
        _ => None,
    };
    record_view_once_capture_ext(db, input, inferred_mode, &[])
}

/// Records or merges an Anti-View-Once capture with explicit `view_mode` (`"once"` | `"replayable"` | `"permanent"`)
/// and cross-protocol `thread_aliases` (e.g. Slide `thread_fbid` + `direct_v2` `thread_id` + `thread_key`).
pub fn record_view_once_capture_ext(
    db: &VaultDb,
    input: &RecordViewOnceInput,
    view_mode: Option<&str>,
    thread_aliases: &[String],
) -> VaultResult<ViewOnceCapture> {
    let capture_id = input.capture_id.trim();
    if capture_id.is_empty() {
        return Err(VaultError::InvalidInput(
            "view-once capture_id cannot be empty".to_string(),
        ));
    }

    ensure_view_once_extended_columns(db)?;

    let account_id = normalize_account_id(&input.account_id);
    let captured_at = if input.captured_at > 0 {
        input.captured_at
    } else {
        now_unix()
    };
    let media_type = if input.media_type.trim().is_empty() {
        "image"
    } else {
        input.media_type.trim()
    };

    let existing = get_view_once_by_capture_id(db, account_id, capture_id)?;

    let mut merged_aliases: Vec<String> = existing
        .as_ref()
        .map(|e| {
            let mut list = e.thread_aliases.clone();
            if !e.thread_id.trim().is_empty() {
                list.push(e.thread_id.clone());
            }
            list
        })
        .unwrap_or_default();
    merged_aliases.extend(thread_aliases.iter().cloned());
    let encoded_aliases = encode_thread_aliases(input.thread_id.trim(), &merged_aliases);

    let normalized_mode = match view_mode.map(str::trim).filter(|s| !s.is_empty()) {
        Some(explicit) => normalize_view_mode(Some(explicit)),
        None => existing
            .as_ref()
            .map(|e| normalize_view_mode(Some(&e.view_mode)))
            .unwrap_or_else(|| "once".to_string()),
    };

    db.conn().execute(
        "INSERT INTO view_once_captures (
             account_id, capture_id, thread_id, sender, media_type,
             source_url, local_path, caption, captured_at, view_mode, thread_aliases
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(account_id, capture_id) DO UPDATE SET
             thread_id = CASE
                 WHEN view_once_captures.thread_id = '' OR view_once_captures.thread_id = 'direct_unknown'
                     THEN excluded.thread_id
                 ELSE view_once_captures.thread_id
             END,
             sender = CASE
                 WHEN excluded.sender != ''
                      AND excluded.sender != 'unknown'
                      AND excluded.sender != 'direct_user'
                      AND (view_once_captures.sender = ''
                           OR view_once_captures.sender = 'unknown'
                           OR view_once_captures.sender = 'direct_user')
                     THEN excluded.sender
                 ELSE view_once_captures.sender
             END,
             media_type = CASE
                 WHEN excluded.media_type != '' THEN excluded.media_type
                 ELSE view_once_captures.media_type
             END,
             local_path = CASE
                 WHEN excluded.local_path != '' THEN excluded.local_path
                 ELSE view_once_captures.local_path
             END,
             source_url = CASE
                 WHEN excluded.source_url != '' THEN excluded.source_url
                 ELSE view_once_captures.source_url
             END,
             caption = CASE
                 WHEN excluded.caption != '' THEN excluded.caption
                 ELSE view_once_captures.caption
             END,
             view_mode = CASE
                 WHEN excluded.view_mode != '' THEN excluded.view_mode
                 ELSE view_once_captures.view_mode
             END,
             thread_aliases = CASE
                 WHEN excluded.thread_aliases != '' THEN excluded.thread_aliases
                 ELSE view_once_captures.thread_aliases
             END",
        params![
            account_id,
            capture_id,
            input.thread_id.trim(),
            input.sender.trim(),
            media_type,
            input.source_url.trim(),
            input.local_path.trim(),
            input.caption.trim(),
            captured_at,
            normalized_mode,
            encoded_aliases,
        ],
    )?;

    get_view_once_by_capture_id(db, account_id, capture_id)?.ok_or_else(|| {
        VaultError::NotFound(format!("view_once capture {account_id}:{capture_id} missing"))
    })
}

/// Looks up a single View-Once capture by `(account_id, capture_id)`.
pub fn get_view_once_by_capture_id(
    db: &VaultDb,
    account_id: &str,
    capture_id: &str,
) -> VaultResult<Option<ViewOnceCapture>> {
    let capture_id = capture_id.trim();
    if capture_id.is_empty() {
        return Ok(None);
    }
    ensure_view_once_extended_columns(db)?;
    let account_id = normalize_account_id(account_id);
    let row = db
        .conn()
        .query_row(
            "SELECT id, account_id, capture_id, thread_id, sender, media_type,
                    source_url, local_path, caption, captured_at, view_mode, thread_aliases
             FROM view_once_captures
             WHERE account_id = ?1 AND capture_id = ?2",
            params![account_id, capture_id],
            map_view_once_row,
        )
        .optional()?;
    Ok(row)
}

/// Lists View-Once captures belonging to `account_id` whose `thread_id` OR stored `thread_aliases`
/// match any identifier in `thread_ids` (ordered newest first).
pub fn list_view_once_for_threads(
    db: &VaultDb,
    account_id: &str,
    thread_ids: &[String],
    limit: usize,
) -> VaultResult<Vec<ViewOnceCapture>> {
    ensure_view_once_extended_columns(db)?;
    let account_id = normalize_account_id(account_id);

    let mut clean_ids: Vec<String> = Vec::new();
    for raw in thread_ids {
        let cleaned = raw.trim().replace('|', "");
        if cleaned.is_empty() {
            continue;
        }
        if !clean_ids.iter().any(|existing| existing == &cleaned) {
            clean_ids.push(cleaned);
        }
    }
    if clean_ids.is_empty() {
        return Ok(Vec::new());
    }

    let limit = if limit == 0 { 100 } else { limit } as i64;
    let mut bind_values: Vec<Value> = vec![Value::Text(account_id.to_string())];
    let mut clauses: Vec<String> = Vec::new();

    // Direct thread_id IN (...)
    let mut in_placeholders = Vec::with_capacity(clean_ids.len());
    for tid in &clean_ids {
        bind_values.push(Value::Text(tid.clone()));
        in_placeholders.push(format!("?{}", bind_values.len()));
    }
    clauses.push(format!("thread_id IN ({})", in_placeholders.join(", ")));

    // Exact pipe-delimited alias token match: `|alias|`
    for tid in &clean_ids {
        let escaped = escape_like(tid);
        bind_values.push(Value::Text(format!("%|{escaped}|%")));
        clauses.push(format!(
            "thread_aliases LIKE ?{} ESCAPE '\\'",
            bind_values.len()
        ));
    }

    bind_values.push(Value::Integer(limit));
    let limit_idx = bind_values.len();

    let sql = format!(
        "SELECT id, account_id, capture_id, thread_id, sender, media_type,
                source_url, local_path, caption, captured_at, view_mode, thread_aliases
         FROM view_once_captures
         WHERE account_id = ?1 AND ({})
         ORDER BY captured_at DESC, id DESC
         LIMIT ?{limit_idx}",
        clauses.join(" OR ")
    );

    let mut stmt = db.conn().prepare(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params_from_iter(bind_values.iter()),
        map_view_once_row,
    )?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn list_view_once_captures(
    db: &VaultDb,
    account_id: Option<&str>,
    limit: usize,
) -> VaultResult<Vec<ViewOnceCapture>> {
    ensure_view_once_extended_columns(db)?;
    let limit = if limit == 0 { 200 } else { limit } as i64;
    let mut out = Vec::new();
    if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
        let mut stmt = db.conn().prepare(
            "SELECT id, account_id, capture_id, thread_id, sender, media_type,
                    source_url, local_path, caption, captured_at, view_mode, thread_aliases
             FROM view_once_captures
             WHERE account_id = ?1
             ORDER BY captured_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![acc, limit], map_view_once_row)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = db.conn().prepare(
            "SELECT id, account_id, capture_id, thread_id, sender, media_type,
                    source_url, local_path, caption, captured_at, view_mode, thread_aliases
             FROM view_once_captures
             ORDER BY captured_at DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], map_view_once_row)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

pub fn count_view_once_captures(db: &VaultDb, account_id: Option<&str>) -> VaultResult<u64> {
    let count: i64 = if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
        db.conn().query_row(
            "SELECT count(*) FROM view_once_captures WHERE account_id = ?1",
            params![acc],
            |r| r.get(0),
        )?
    } else {
        db.conn()
            .query_row("SELECT count(*) FROM view_once_captures", [], |r| r.get(0))?
    };
    Ok(count.max(0) as u64)
}

fn map_direct_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DirectMessage> {
    let is_del: i64 = row.get(9)?;
    Ok(DirectMessage {
        id: row.get(0)?,
        account_id: row.get(1)?,
        message_id: row.get(2)?,
        thread_id: row.get(3)?,
        sender: row.get(4)?,
        content: row.get(5)?,
        media_url: row.get(6)?,
        timestamp: row.get(7)?,
        captured_at: row.get(8)?,
        is_deleted: is_del != 0,
    })
}

fn map_deleted_message_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DeletedMessage> {
    Ok(DeletedMessage {
        id: row.get(0)?,
        account_id: row.get(1)?,
        message_id: row.get(2)?,
        thread_id: row.get(3)?,
        sender: row.get(4)?,
        content: row.get(5)?,
        media_url: row.get(6)?,
        original_timestamp: row.get(7)?,
        deleted_at: row.get(8)?,
    })
}

fn map_view_once_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ViewOnceCapture> {
    let raw_mode: String = row.get(10).unwrap_or_else(|_| "once".to_string());
    let raw_aliases: String = row.get(11).unwrap_or_default();
    Ok(ViewOnceCapture {
        id: row.get(0)?,
        account_id: row.get(1)?,
        capture_id: row.get(2)?,
        thread_id: row.get(3)?,
        sender: row.get(4)?,
        media_type: row.get(5)?,
        source_url: row.get(6)?,
        local_path: row.get(7)?,
        caption: row.get(8)?,
        captured_at: row.get(9)?,
        view_mode: normalize_view_mode(Some(&raw_mode)),
        thread_aliases: decode_thread_aliases(&raw_aliases),
    })
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anti_delete_preserves_original_direct_message_and_view_once() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x33u8; 32]).unwrap();

        let msg = record_direct_message(
            &db,
            &RecordDirectMessageInput {
                account_id: "primary".to_string(),
                message_id: "mid_001".to_string(),
                thread_id: "thread_42".to_string(),
                sender: "@ana".to_string(),
                content: "Te encontro às 20h!".to_string(),
                media_url: None,
                timestamp: 1_700_000_000,
            },
        )
        .unwrap();
        assert!(!msg.is_deleted);

        let deleted = mark_message_deleted(&db, "primary", "mid_001", None, 1_700_000_120)
            .unwrap()
            .unwrap();
        assert_eq!(deleted.sender, "@ana");
        assert_eq!(deleted.content, "Te encontro às 20h!");
        assert_eq!(deleted.deleted_at, 1_700_000_120);

        let original_after = get_direct_message(&db, "primary", "mid_001")
            .unwrap()
            .unwrap();
        assert!(original_after.is_deleted);

        let list = list_deleted_messages(
            &db,
            &AntiDeleteFilter {
                search: Some("20h".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(count_deleted_messages(&db, Some("primary")).unwrap(), 1);

        let vo = record_view_once_capture(
            &db,
            &RecordViewOnceInput {
                account_id: "primary".to_string(),
                capture_id: "vo_001".to_string(),
                thread_id: "thread_42".to_string(),
                sender: "@ana".to_string(),
                media_type: "photo".to_string(),
                source_url: "https://cdn.example/vo.jpg".to_string(),
                local_path: "/tmp/vo_001.jpg".to_string(),
                caption: "Foto temporária".to_string(),
                captured_at: 1_700_000_200,
            },
        )
        .unwrap();
        assert_eq!(vo.local_path, "/tmp/vo_001.jpg");
        assert_eq!(vo.view_mode, "once");
        assert_eq!(list_view_once_captures(&db, Some("primary"), 10).unwrap().len(), 1);
    }

    #[test]
    fn view_once_thread_alias_lookup_and_conflict_merging() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x44u8; 32]).unwrap();

        let saved = record_view_once_capture_ext(
            &db,
            &RecordViewOnceInput {
                account_id: "primary".to_string(),
                capture_id: "mid.$vo_alias_1".to_string(),
                thread_id: "17840000000000001".to_string(),
                sender: "alice".to_string(),
                media_type: "video".to_string(),
                source_url: "https://video.cdninstagram.com/clip.mp4".to_string(),
                local_path: "/tmp/clip.mp4".to_string(),
                caption: String::new(),
                captured_at: 1_792_053_266,
            },
            Some("replayable"),
            &["340282366841710300949128115000000000000".to_string()],
        )
        .unwrap();

        assert_eq!(saved.view_mode, "replayable");
        assert!(saved.thread_aliases.contains(&"17840000000000001".to_string()));
        assert!(
            saved
                .thread_aliases
                .contains(&"340282366841710300949128115000000000000".to_string())
        );

        // Querying by the 38-digit direct_v2 alias finds the capture stored under 17-digit thread_fbid
        let by_long = list_view_once_for_threads(
            &db,
            "primary",
            &["340282366841710300949128115000000000000".to_string()],
            20,
        )
        .unwrap();
        assert_eq!(by_long.len(), 1);
        assert_eq!(by_long[0].capture_id, "mid.$vo_alias_1");

        // Partial prefix MUST NOT false-match
        let by_prefix = list_view_once_for_threads(&db, "primary", &["1784".to_string()], 20).unwrap();
        assert!(by_prefix.is_empty());

        // Account isolation
        let other_acc = list_view_once_for_threads(
            &db,
            "secondary",
            &["17840000000000001".to_string()],
            20,
        )
        .unwrap();
        assert!(other_acc.is_empty());

        // Conflict merge adds another alias without wiping local_path or view_mode
        let merged = record_view_once_capture_ext(
            &db,
            &RecordViewOnceInput {
                account_id: "primary".to_string(),
                capture_id: "mid.$vo_alias_1".to_string(),
                thread_id: "17840000000000001".to_string(),
                sender: "unknown".to_string(),
                media_type: "video".to_string(),
                source_url: String::new(),
                local_path: String::new(),
                caption: String::new(),
                captured_at: 1_792_053_300,
            },
            None,
            &["9988776655".to_string()],
        )
        .unwrap();
        assert_eq!(merged.local_path, "/tmp/clip.mp4");
        assert_eq!(merged.sender, "alice");
        assert_eq!(merged.view_mode, "replayable");
        assert!(merged.thread_aliases.contains(&"9988776655".to_string()));

        let exact = get_view_once_by_capture_id(&db, "primary", "mid.$vo_alias_1")
            .unwrap()
            .expect("capture exists");
        assert_eq!(exact.capture_id, "mid.$vo_alias_1");
        assert!(
            get_view_once_by_capture_id(&db, "secondary", "mid.$vo_alias_1")
                .unwrap()
                .is_none()
        );
    }
}
