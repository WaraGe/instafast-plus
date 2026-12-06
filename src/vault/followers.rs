//! Unfollow Tracker, "Follows You" check (`is_following_me`), Non-Reciprocal Followers
//! detection (`following` minus `followers`), persisted `ig_user_id` (`pk`) caching,
//! and per-account resumable unfollow queue backed by SQLCipher.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::ipc::{SyncUserEntry, UnfollowTarget};

use super::VaultResult;
use super::db::{VaultDb, normalize_account_id, now_unix};

const FOLLOWERS_EXTENDED_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS unfollow_queue (
    account_id TEXT NOT NULL DEFAULT 'primary',
    username TEXT NOT NULL,
    ig_user_id TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    last_error TEXT,
    outcome TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0,
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, username)
);

CREATE INDEX IF NOT EXISTS idx_unfollow_queue_status_pos
    ON unfollow_queue(account_id, status, position, username);

CREATE TABLE IF NOT EXISTS unfollow_action_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    username TEXT NOT NULL,
    outcome TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_unfollow_action_log_recent
    ON unfollow_action_log(account_id, created_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS unfollow_state (
    account_id TEXT PRIMARY KEY,
    profile TEXT,
    cooldown_until INTEGER,
    last_error TEXT,
    updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_follower_snapshots_user
    ON follower_snapshots(account_id, username);

CREATE INDEX IF NOT EXISTS idx_unfollow_events_rel
    ON unfollow_events(account_id, relationship);

CREATE TABLE IF NOT EXISTS tracked_targets (
    account_id TEXT NOT NULL DEFAULT 'primary',
    target_username TEXT NOT NULL,
    target_user_id TEXT NOT NULL DEFAULT '',
    followers_count INTEGER NOT NULL DEFAULT 0,
    following_count INTEGER NOT NULL DEFAULT 0,
    has_baseline INTEGER NOT NULL DEFAULT 0,
    last_synced_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, target_username)
);

CREATE TABLE IF NOT EXISTS tracked_target_snapshots (
    account_id TEXT NOT NULL DEFAULT 'primary',
    target_username TEXT NOT NULL,
    relationship TEXT NOT NULL,
    username TEXT NOT NULL,
    ig_user_id TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, target_username, relationship, username)
);

CREATE TABLE IF NOT EXISTS tracked_target_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL DEFAULT 'primary',
    target_username TEXT NOT NULL,
    actor_username TEXT NOT NULL,
    event_kind TEXT NOT NULL,
    detected_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tracked_target_events_lookup
    ON tracked_target_events(account_id, target_username, detected_at DESC, id DESC);
"#;

/// Idempotently ensures the additive `ig_user_id` column on `follower_snapshots`
/// and the persistent unfollow queue/log/state tables exist while keeping `SCHEMA_VERSION = 1`.
pub fn ensure_schema(db: &VaultDb) -> VaultResult<()> {
    let mut has_ig_user_id = false;
    {
        let mut stmt = db.conn().prepare("PRAGMA table_info(follower_snapshots);")?;
        let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for col in cols {
            if col?.as_str() == "ig_user_id" {
                has_ig_user_id = true;
            }
        }
    }
    if !has_ig_user_id {
        db.conn().execute(
            "ALTER TABLE follower_snapshots ADD COLUMN ig_user_id TEXT NOT NULL DEFAULT '';",
            [],
        )?;
    }
    db.conn().execute_batch(FOLLOWERS_EXTENDED_DDL)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowerRelationship {
    Follower,
    Following,
}

impl FollowerRelationship {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Follower => "follower",
            Self::Following => "following",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "following" => Self::Following,
            _ => Self::Follower,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowerProfile {
    pub username: String,
    pub display_name: String,
    pub avatar_url: String,
    #[serde(default)]
    pub ig_user_id: String,
}

impl FollowerProfile {
    pub fn from_username(username: impl Into<String>) -> Self {
        let norm = normalize_username(&username.into());
        Self {
            display_name: norm.clone(),
            username: norm,
            avatar_url: String::new(),
            ig_user_id: String::new(),
        }
    }

    pub fn from_sync_entry(entry: &SyncUserEntry) -> Self {
        let norm = normalize_username(&entry.username);
        Self {
            display_name: norm.clone(),
            username: norm,
            avatar_url: String::new(),
            ig_user_id: normalize_user_id(entry.user_id.as_deref()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowerRecord {
    pub account_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: String,
    #[serde(default)]
    pub ig_user_id: String,
    pub relationship: FollowerRelationship,
    pub first_seen: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfollowEvent {
    pub id: i64,
    pub account_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: String,
    pub relationship: FollowerRelationship,
    pub first_seen: i64,
    pub last_seen: i64,
    pub unfollowed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SnapshotDiff {
    pub added: Vec<FollowerProfile>,
    pub removed: Vec<FollowerRecord>,
    pub retained: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FollowerSyncResult {
    pub new_followers: Vec<FollowerProfile>,
    pub unfollowed_me: Vec<UnfollowEvent>,
    pub new_following: Vec<FollowerProfile>,
    pub unfollowed_by_me: Vec<UnfollowEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FollowersOverview {
    pub followers_count: usize,
    pub following_count: usize,
    pub mutual_count: usize,
    pub non_reciprocal_count: usize,
    pub unfollow_events_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnfollowQueueItem {
    pub account_id: String,
    pub username: String,
    pub ig_user_id: String,
    pub status: String,
    pub last_error: Option<String>,
    pub outcome: Option<String>,
    pub attempts: u32,
    pub updated_at: i64,
    pub position: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UnfollowQueueSummary {
    pub pending: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub done_last_hour: u32,
    pub done_last_24h: u32,
    pub cooldown_until: Option<i64>,
    pub last_profile: Option<String>,
    pub last_error: Option<String>,
}

impl UnfollowQueueSummary {
    /// Returns remaining cooldown seconds relative to the current UTC timestamp, or `0` if inactive.
    pub fn active_cooldown_remaining_secs(&self) -> u32 {
        let now = now_unix();
        self.cooldown_until
            .filter(|&until| until > now)
            .map(|until| (until - now).min(u32::MAX as i64) as u32)
            .unwrap_or(0)
    }
}

/// Combined fast SQL `COUNT(*)` snapshot + persistent queue telemetry for incremental UI refreshes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FollowerCounts {
    pub overview: FollowersOverview,
    pub queue: UnfollowQueueSummary,
}

/// Normalizes an Instagram username (trims whitespace, strips leading `@`, lowercases).
pub fn normalize_username(raw: &str) -> String {
    raw.trim().trim_start_matches('@').to_ascii_lowercase()
}

/// Normalizes an optional Instagram user ID (`pk`), returning `""` when absent or blank.
pub fn normalize_user_id(raw: Option<&str>) -> String {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string()
}

/// Pure diff computation between a previous active snapshot and an incoming snapshot.
pub fn compute_snapshot_diff(
    previous: &[FollowerRecord],
    current: &[FollowerProfile],
) -> SnapshotDiff {
    let prev_map: HashMap<String, &FollowerRecord> = previous
        .iter()
        .map(|r| (normalize_username(&r.username), r))
        .filter(|(u, _)| !u.is_empty())
        .collect();

    let mut seen_current = HashSet::new();
    let mut added = Vec::new();
    let mut retained = 0usize;

    for profile in current {
        let uname = normalize_username(&profile.username);
        if uname.is_empty() || !seen_current.insert(uname.clone()) {
            continue;
        }
        if prev_map.contains_key(&uname) {
            retained += 1;
        } else {
            added.push(FollowerProfile {
                username: uname,
                display_name: profile.display_name.trim().to_string(),
                avatar_url: profile.avatar_url.trim().to_string(),
                ig_user_id: normalize_user_id(Some(&profile.ig_user_id)),
            });
        }
    }

    let mut removed: Vec<FollowerRecord> = prev_map
        .into_iter()
        .filter(|(uname, _)| !seen_current.contains(uname))
        .map(|(_, rec)| rec.clone())
        .collect();
    removed.sort_by(|a, b| a.username.cmp(&b.username));
    added.sort_by(|a, b| a.username.cmp(&b.username));

    SnapshotDiff {
        added,
        removed,
        retained,
    }
}

/// Persists a snapshot for `(account_id, relationship)`, updates `first_seen`/`last_seen`,
/// preserves non-empty `ig_user_id`, and records `unfollow_events` for any previously active
/// user missing from `profiles`.
pub fn record_snapshot(
    db: &VaultDb,
    account_id: &str,
    relationship: FollowerRelationship,
    profiles: &[FollowerProfile],
    observed_at: Option<i64>,
) -> VaultResult<(Vec<FollowerProfile>, Vec<UnfollowEvent>)> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let rel_str = relationship.as_str();
    let now = observed_at.filter(|&ts| ts > 0).unwrap_or_else(now_unix);

    let previous = list_active_by_relationship(db, account_id, relationship)?;
    let diff = compute_snapshot_diff(&previous, profiles);

    // Deduplicate incoming profiles by normalized username, preferring non-empty fields.
    let mut normalized_current: HashMap<String, FollowerProfile> = HashMap::new();
    for p in profiles {
        let uname = normalize_username(&p.username);
        if uname.is_empty() {
            continue;
        }
        let display_name = p.display_name.trim().to_string();
        let avatar_url = p.avatar_url.trim().to_string();
        let ig_user_id = normalize_user_id(Some(&p.ig_user_id));

        normalized_current
            .entry(uname.clone())
            .and_modify(|existing| {
                if existing.display_name.is_empty() && !display_name.is_empty() {
                    existing.display_name = display_name.clone();
                }
                if existing.avatar_url.is_empty() && !avatar_url.is_empty() {
                    existing.avatar_url = avatar_url.clone();
                }
                if existing.ig_user_id.is_empty() && !ig_user_id.is_empty() {
                    existing.ig_user_id = ig_user_id.clone();
                }
            })
            .or_insert_with(|| FollowerProfile {
                username: uname,
                display_name,
                avatar_url,
                ig_user_id,
            });
    }

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;

    for profile in normalized_current.values() {
        tx.execute(
            "INSERT INTO follower_snapshots (
                 account_id, username, display_name, avatar_url, ig_user_id, relationship,
                 first_seen, last_seen, active
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 1)
             ON CONFLICT(account_id, relationship, username) DO UPDATE SET
                 display_name = CASE
                     WHEN excluded.display_name != '' THEN excluded.display_name
                     ELSE follower_snapshots.display_name
                 END,
                 avatar_url = CASE
                     WHEN excluded.avatar_url != '' THEN excluded.avatar_url
                     ELSE follower_snapshots.avatar_url
                 END,
                 ig_user_id = CASE
                     WHEN excluded.ig_user_id != '' THEN excluded.ig_user_id
                     ELSE follower_snapshots.ig_user_id
                 END,
                 last_seen = excluded.last_seen,
                 active = 1",
            params![
                account_id,
                profile.username,
                profile.display_name,
                profile.avatar_url,
                profile.ig_user_id,
                rel_str,
                now,
            ],
        )?;
    }

    let mut unfollow_events = Vec::new();
    for removed in &diff.removed {
        tx.execute(
            "UPDATE follower_snapshots
             SET active = 0
             WHERE account_id = ?1 AND relationship = ?2 AND username = ?3",
            params![account_id, rel_str, removed.username],
        )?;
        tx.execute(
            "INSERT INTO unfollow_events (
                 account_id, username, display_name, avatar_url, relationship,
                 first_seen, last_seen, unfollowed_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                account_id,
                removed.username,
                removed.display_name,
                removed.avatar_url,
                rel_str,
                removed.first_seen,
                removed.last_seen,
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        unfollow_events.push(UnfollowEvent {
            id,
            account_id: account_id.to_string(),
            username: removed.username.clone(),
            display_name: removed.display_name.clone(),
            avatar_url: removed.avatar_url.clone(),
            relationship,
            first_seen: removed.first_seen,
            last_seen: removed.last_seen,
            unfollowed_at: now,
        });
    }

    tx.commit()?;
    Ok((diff.added, unfollow_events))
}

/// Syncs both followers and following snapshots in one call, and reconciles any `'pending'`
/// items in `unfollow_queue` that became mutual followers or were already unfollowed externally.
pub fn sync_followers_and_following(
    db: &VaultDb,
    account_id: &str,
    followers: &[FollowerProfile],
    following: &[FollowerProfile],
    observed_at: Option<i64>,
) -> VaultResult<FollowerSyncResult> {
    let (new_followers, unfollowed_me) = record_snapshot(
        db,
        account_id,
        FollowerRelationship::Follower,
        followers,
        observed_at,
    )?;
    let (new_following, unfollowed_by_me) = record_snapshot(
        db,
        account_id,
        FollowerRelationship::Following,
        following,
        observed_at,
    )?;
    let now = observed_at.filter(|&ts| ts > 0).unwrap_or_else(now_unix);
    reconcile_pending_queue_after_sync(db, account_id, now)?;
    Ok(FollowerSyncResult {
        new_followers,
        unfollowed_me,
        new_following,
        unfollowed_by_me,
    })
}

/// Reconciles `'pending'` rows in `unfollow_queue` against the latest `follower_snapshots`
/// so resuming a paused/stopped queue after a re-sync never unfollows newly mutual followers
/// or wastes requests on accounts already unfollowed externally.
fn reconcile_pending_queue_after_sync(
    db: &VaultDb,
    account_id: &str,
    now: i64,
) -> VaultResult<()> {
    ensure_schema(db)?;
    let account_id = normalize_account_id(account_id);
    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;

    // 1. Pending targets no longer active in 'following' were already unfollowed externally.
    tx.execute(
        "UPDATE unfollow_queue
         SET status = 'skipped',
             outcome = 'already_unfollowed',
             last_error = NULL,
             updated_at = ?2
         WHERE account_id = ?1
           AND status = 'pending'
           AND NOT EXISTS (
               SELECT 1 FROM follower_snapshots f
               WHERE f.account_id = unfollow_queue.account_id
                 AND f.relationship = 'following'
                 AND f.active = 1
                 AND f.username = unfollow_queue.username
           )",
        params![account_id, now],
    )?;

    // 2. Remaining pending targets that now follow back are mutuals and must not be unfollowed.
    tx.execute(
        "UPDATE unfollow_queue
         SET status = 'skipped',
             outcome = 'mutual',
             last_error = NULL,
             updated_at = ?2
         WHERE account_id = ?1
           AND status = 'pending'
           AND EXISTS (
               SELECT 1 FROM follower_snapshots r
               WHERE r.account_id = unfollow_queue.account_id
                 AND r.relationship = 'follower'
                 AND r.active = 1
                 AND r.username = unfollow_queue.username
           )",
        params![account_id, now],
    )?;

    tx.commit()?;
    Ok(())
}

/// Syncs both followers and following lists with optional numeric `ig_user_id` (`pk`) values.
///
/// Existing non-empty `ig_user_id` values are never overwritten with empty strings, and IDs
/// present in one list are cross-populated to matching usernames in the other list.
pub fn record_snapshot_with_ids(
    db: &VaultDb,
    account_id: &str,
    followers: &[SyncUserEntry],
    following: &[SyncUserEntry],
) -> VaultResult<FollowerSyncResult> {
    let mut known_ids: HashMap<String, String> = HashMap::new();
    for entry in followers.iter().chain(following.iter()) {
        let uname = normalize_username(&entry.username);
        let uid = normalize_user_id(entry.user_id.as_deref());
        if !uname.is_empty() && !uid.is_empty() {
            known_ids.entry(uname).or_insert(uid);
        }
    }

    let to_profile = |entry: &SyncUserEntry| -> FollowerProfile {
        let mut p = FollowerProfile::from_sync_entry(entry);
        if p.ig_user_id.is_empty()
            && let Some(uid) = known_ids.get(&p.username)
        {
            p.ig_user_id = uid.clone();
        }
        p
    };

    let follower_profiles: Vec<FollowerProfile> = followers.iter().map(to_profile).collect();
    let following_profiles: Vec<FollowerProfile> = following.iter().map(to_profile).collect();
    sync_followers_and_following(db, account_id, &follower_profiles, &following_profiles, None)
}

/// Convenience wrapper for syncing plain username lists (e.g. legacy JS `followers_sync`).
pub fn sync_usernames(
    db: &VaultDb,
    account_id: &str,
    followers: &[String],
    following: &[String],
) -> VaultResult<FollowerSyncResult> {
    let follower_entries: Vec<SyncUserEntry> = followers
        .iter()
        .map(|u| SyncUserEntry {
            username: u.clone(),
            user_id: None,
        })
        .collect();
    let following_entries: Vec<SyncUserEntry> = following
        .iter()
        .map(|u| SyncUserEntry {
            username: u.clone(),
            user_id: None,
        })
        .collect();
    record_snapshot_with_ids(db, account_id, &follower_entries, &following_entries)
}

/// Marks a user inactive (`active = 0`) in the `following` snapshot while preserving `ig_user_id`
/// (and updating it if discovered during unfollow), and logs a `FollowerRelationship::Following`
/// event in `unfollow_events` when the user was previously active.
///
/// Returns `Ok(true)` if the user was active and deactivated, or `Ok(false)` otherwise.
pub fn remove_following_user_with_id(
    db: &VaultDb,
    account_id: &str,
    username: &str,
    user_id: Option<&str>,
) -> VaultResult<bool> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let uname = normalize_username(username);
    if uname.is_empty() {
        return Ok(false);
    }
    let clean_uid = normalize_user_id(user_id);
    let now = now_unix();

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;
    let removed = deactivate_following_in_tx(&tx, account_id, &uname, &clean_uid, now, true)?;
    tx.commit()?;
    Ok(removed)
}

/// Marks a user inactive (`active = 0`) in the `following` snapshot for `account_id` while
/// preserving `ig_user_id`, and records a `FollowerRelationship::Following` event in
/// `unfollow_events`.
pub fn remove_following_user(
    db: &VaultDb,
    account_id: &str,
    username: &str,
) -> VaultResult<bool> {
    remove_following_user_with_id(db, account_id, username, None)
}

impl VaultDb {
    pub fn remove_following_user(&self, account_id: &str, username: &str) -> VaultResult<bool> {
        remove_following_user(self, account_id, username)
    }
}

/// Marks `username` as an active follower (`relationship = 'follower', active = 1`) when
/// `friendships/show_many/` discovers `followed_by: true`, preserving/updating `ig_user_id`.
pub fn mark_follower_mutual(
    db: &VaultDb,
    account_id: &str,
    username: &str,
    user_id: Option<&str>,
) -> VaultResult<()> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let uname = normalize_username(username);
    if uname.is_empty() {
        return Ok(());
    }
    let clean_uid = normalize_user_id(user_id);
    let now = now_unix();

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;
    mark_follower_mutual_in_tx(&tx, account_id, &uname, &clean_uid, now)?;
    tx.commit()?;
    Ok(())
}

/// Looks up any cached non-empty `ig_user_id` (`pk`) for `(account_id, username)`.
pub fn lookup_user_id(
    db: &VaultDb,
    account_id: &str,
    username: &str,
) -> VaultResult<Option<String>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let uname = normalize_username(username);
    if uname.is_empty() {
        return Ok(None);
    }

    let from_snapshots: Option<String> = db
        .conn()
        .query_row(
            "SELECT ig_user_id
             FROM follower_snapshots
             WHERE account_id = ?1 AND username = ?2 AND ig_user_id != ''
             ORDER BY last_seen DESC
             LIMIT 1",
            params![account_id, uname],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(uid) = from_snapshots.filter(|s| !s.trim().is_empty()) {
        return Ok(Some(uid));
    }

    let from_queue: Option<String> = db
        .conn()
        .query_row(
            "SELECT ig_user_id
             FROM unfollow_queue
             WHERE account_id = ?1 AND username = ?2 AND ig_user_id != ''
             LIMIT 1",
            params![account_id, uname],
            |r| r.get(0),
        )
        .optional()?;
    Ok(from_queue.filter(|s| !s.trim().is_empty()))
}

/// "Follows You" check: returns `true` if `username` is an active follower of `account_id`.
pub fn is_following_me(db: &VaultDb, account_id: &str, username: &str) -> VaultResult<bool> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let uname = normalize_username(username);
    if uname.is_empty() {
        return Ok(false);
    }
    let count: i64 = db.conn().query_row(
        "SELECT count(*) FROM follower_snapshots
         WHERE account_id = ?1 AND relationship = 'follower' AND active = 1 AND username = ?2",
        params![account_id, uname],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

/// Non-Reciprocal Followers list (`following` minus `followers`): accounts you follow
/// that do not currently follow you back, including persisted `ig_user_id`.
pub fn non_reciprocal_followers(
    db: &VaultDb,
    account_id: &str,
) -> VaultResult<Vec<FollowerRecord>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let mut stmt = db.conn().prepare(
        "SELECT f.account_id, f.username, f.display_name, f.avatar_url,
                COALESCE(
                    NULLIF(f.ig_user_id, ''),
                    (SELECT NULLIF(r2.ig_user_id, '')
                     FROM follower_snapshots r2
                     WHERE r2.account_id = f.account_id
                       AND r2.username = f.username
                       AND r2.ig_user_id != ''
                     LIMIT 1),
                    ''
                ) AS resolved_ig_user_id,
                f.relationship, f.first_seen, f.last_seen
         FROM follower_snapshots f
         WHERE f.account_id = ?1
           AND f.relationship = 'following'
           AND f.active = 1
           AND NOT EXISTS (
               SELECT 1 FROM follower_snapshots r
               WHERE r.account_id = f.account_id
                 AND r.relationship = 'follower'
                 AND r.active = 1
                 AND r.username = f.username
           )
         ORDER BY f.username ASC",
    )?;
    let rows = stmt.query_map(params![account_id], map_follower_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Returns non-reciprocal [`UnfollowTarget`]s (username + persisted `ig_user_id`),
/// excluding any usernames in `whitelist` and preserving deterministic alphabetical order.
pub fn non_reciprocal_targets(
    db: &VaultDb,
    account_id: &str,
    whitelist: &[String],
) -> VaultResult<Vec<UnfollowTarget>> {
    ensure_schema(db)?;

    let protected: HashSet<String> = whitelist
        .iter()
        .map(|u| normalize_username(u))
        .filter(|u| !u.is_empty())
        .collect();

    let account_id = normalize_account_id(account_id);
    let mut stmt = db.conn().prepare(
        "SELECT f.username,
                COALESCE(
                    NULLIF(f.ig_user_id, ''),
                    (SELECT NULLIF(r2.ig_user_id, '')
                     FROM follower_snapshots r2
                     WHERE r2.account_id = f.account_id
                       AND r2.username = f.username
                       AND r2.ig_user_id != ''
                     LIMIT 1),
                    (SELECT NULLIF(q.ig_user_id, '')
                     FROM unfollow_queue q
                     WHERE q.account_id = f.account_id
                       AND q.username = f.username
                       AND q.ig_user_id != ''
                     LIMIT 1),
                    ''
                ) AS resolved_ig_user_id
         FROM follower_snapshots f
         WHERE f.account_id = ?1
           AND f.relationship = 'following'
           AND f.active = 1
           AND NOT EXISTS (
               SELECT 1 FROM follower_snapshots r
               WHERE r.account_id = f.account_id
                 AND r.relationship = 'follower'
                 AND r.active = 1
                 AND r.username = f.username
           )
         ORDER BY f.username ASC",
    )?;
    let rows = stmt.query_map(params![account_id], |r| {
        let username: String = r.get(0)?;
        let ig_user_id: String = r.get(1)?;
        Ok((username, ig_user_id))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (username, ig_user_id) = row?;
        if protected.contains(&username) {
            continue;
        }
        out.push(UnfollowTarget {
            username,
            user_id: (!ig_user_id.is_empty()).then_some(ig_user_id),
        });
    }
    Ok(out)
}

pub fn list_active_by_relationship(
    db: &VaultDb,
    account_id: &str,
    relationship: FollowerRelationship,
) -> VaultResult<Vec<FollowerRecord>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let mut stmt = db.conn().prepare(
        "SELECT account_id, username, display_name, avatar_url, ig_user_id, relationship,
                first_seen, last_seen
         FROM follower_snapshots
         WHERE account_id = ?1 AND relationship = ?2 AND active = 1
         ORDER BY username ASC",
    )?;
    let rows = stmt.query_map(params![account_id, relationship.as_str()], map_follower_row)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn list_unfollow_events(
    db: &VaultDb,
    account_id: &str,
    relationship: Option<FollowerRelationship>,
    limit: usize,
) -> VaultResult<Vec<UnfollowEvent>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let limit = if limit == 0 { 200 } else { limit } as i64;
    let mut out = Vec::new();

    if let Some(rel) = relationship {
        let mut stmt = db.conn().prepare(
            "SELECT id, account_id, username, display_name, avatar_url, relationship,
                    first_seen, last_seen, unfollowed_at
             FROM unfollow_events
             WHERE account_id = ?1 AND relationship = ?2
             ORDER BY unfollowed_at DESC, id DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![account_id, rel.as_str(), limit], map_unfollow_row)?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = db.conn().prepare(
            "SELECT id, account_id, username, display_name, avatar_url, relationship,
                    first_seen, last_seen, unfollowed_at
             FROM unfollow_events
             WHERE account_id = ?1
             ORDER BY unfollowed_at DESC, id DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![account_id, limit], map_unfollow_row)?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// Fast SQL `COUNT(*)` followers overview (zero full-table row materializations).
pub fn overview(db: &VaultDb, account_id: &str) -> VaultResult<FollowersOverview> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let conn = db.conn();

    let followers_count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM follower_snapshots
         WHERE account_id = ?1 AND relationship = 'follower' AND active = 1",
        params![account_id],
        |r| r.get(0),
    )?;

    let following_count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM follower_snapshots
         WHERE account_id = ?1 AND relationship = 'following' AND active = 1",
        params![account_id],
        |r| r.get(0),
    )?;

    let mutual_count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM follower_snapshots f
         WHERE f.account_id = ?1
           AND f.relationship = 'following'
           AND f.active = 1
           AND EXISTS (
               SELECT 1 FROM follower_snapshots r
               WHERE r.account_id = f.account_id
                 AND r.relationship = 'follower'
                 AND r.active = 1
                 AND r.username = f.username
           )",
        params![account_id],
        |r| r.get(0),
    )?;

    let unfollow_events_count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM unfollow_events
         WHERE account_id = ?1 AND relationship = 'follower'",
        params![account_id],
        |r| r.get(0),
    )?;

    let followers_u = followers_count.max(0) as usize;
    let following_u = following_count.max(0) as usize;
    let mutual_u = mutual_count.max(0) as usize;

    Ok(FollowersOverview {
        followers_count: followers_u,
        following_count: following_u,
        mutual_count: mutual_u,
        non_reciprocal_count: following_u.saturating_sub(mutual_u),
        unfollow_events_count: unfollow_events_count.max(0) as usize,
    })
}

/// Combined fast SQL `COUNT(*)` query returning both overview and queue stats.
pub fn follower_counts(db: &VaultDb, account_id: &str) -> VaultResult<FollowerCounts> {
    Ok(FollowerCounts {
        overview: overview(db, account_id)?,
        queue: unfollow_queue_summary(db, account_id)?,
    })
}

// ---------------------------------------------------------------------------
// Persistent Resumable Unfollow Queue & Rolling Rate Telemetry
// ---------------------------------------------------------------------------

/// Enqueues `targets` into `unfollow_queue` for `account_id`.
///
/// When `replace_pending` is `true`, existing `'pending'` items for `account_id` are removed first
/// and the incoming `targets` become the active pending queue in their exact order.
/// When `replace_pending` is `false`, incoming targets are appended (existing `'pending'` items
/// keep their position while picking up any newly discovered `user_id`).
///
/// Returns the number of targets placed into `'pending'`.
pub fn enqueue_unfollow_targets(
    db: &VaultDb,
    account_id: &str,
    targets: &[UnfollowTarget],
    replace_pending: bool,
) -> VaultResult<usize> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let now = now_unix();

    // Deduplicate targets while preserving deterministic input order.
    let mut deduped: Vec<(String, String)> = Vec::with_capacity(targets.len());
    let mut index_by_user: HashMap<String, usize> = HashMap::new();
    for target in targets {
        let uname = normalize_username(&target.username);
        if uname.is_empty() {
            continue;
        }
        let uid = normalize_user_id(target.user_id.as_deref());
        if let Some(&idx) = index_by_user.get(&uname) {
            if deduped[idx].1.is_empty() && !uid.is_empty() {
                deduped[idx].1 = uid;
            }
        } else {
            index_by_user.insert(uname.clone(), deduped.len());
            deduped.push((uname, uid));
        }
    }

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;

    if replace_pending {
        tx.execute(
            "DELETE FROM unfollow_queue WHERE account_id = ?1 AND status = 'pending'",
            params![account_id],
        )?;
    }

    let mut next_pos: i64 = if replace_pending {
        0
    } else {
        tx.query_row(
            "SELECT COALESCE(MAX(position), -1) + 1
             FROM unfollow_queue
             WHERE account_id = ?1",
            params![account_id],
            |r| r.get(0),
        )?
    };

    let mut enqueued = 0usize;
    for (uname, mut uid) in deduped {
        if uid.is_empty() {
            uid = tx
                .query_row(
                    "SELECT ig_user_id
                     FROM follower_snapshots
                     WHERE account_id = ?1 AND username = ?2 AND ig_user_id != ''
                     LIMIT 1",
                    params![account_id, uname],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
                .unwrap_or_default();
        }

        if replace_pending {
            tx.execute(
                "INSERT INTO unfollow_queue (
                     account_id, username, ig_user_id, status, last_error, outcome,
                     attempts, updated_at, position
                 ) VALUES (?1, ?2, ?3, 'pending', NULL, NULL, 0, ?4, ?5)
                 ON CONFLICT(account_id, username) DO UPDATE SET
                     ig_user_id = CASE
                         WHEN excluded.ig_user_id != '' THEN excluded.ig_user_id
                         ELSE unfollow_queue.ig_user_id
                     END,
                     status = 'pending',
                     last_error = NULL,
                     outcome = NULL,
                     attempts = 0,
                     updated_at = excluded.updated_at,
                     position = excluded.position",
                params![account_id, uname, uid, now, next_pos],
            )?;
            next_pos += 1;
            enqueued += 1;
        } else {
            let existing_status: Option<String> = tx
                .query_row(
                    "SELECT status FROM unfollow_queue
                     WHERE account_id = ?1 AND username = ?2",
                    params![account_id, uname],
                    |r| r.get(0),
                )
                .optional()?;

            match existing_status.as_deref() {
                Some("pending") => {
                    if !uid.is_empty() {
                        tx.execute(
                            "UPDATE unfollow_queue
                             SET ig_user_id = ?3, updated_at = ?4
                             WHERE account_id = ?1 AND username = ?2",
                            params![account_id, uname, uid, now],
                        )?;
                    }
                }
                Some(_) => {
                    tx.execute(
                        "UPDATE unfollow_queue
                         SET ig_user_id = CASE WHEN ?3 != '' THEN ?3 ELSE ig_user_id END,
                             status = 'pending',
                             last_error = NULL,
                             outcome = NULL,
                             updated_at = ?4,
                             position = ?5
                         WHERE account_id = ?1 AND username = ?2",
                        params![account_id, uname, uid, now, next_pos],
                    )?;
                    next_pos += 1;
                    enqueued += 1;
                }
                None => {
                    tx.execute(
                        "INSERT INTO unfollow_queue (
                             account_id, username, ig_user_id, status, last_error, outcome,
                             attempts, updated_at, position
                         ) VALUES (?1, ?2, ?3, 'pending', NULL, NULL, 0, ?4, ?5)",
                        params![account_id, uname, uid, now, next_pos],
                    )?;
                    next_pos += 1;
                    enqueued += 1;
                }
            }
        }
    }

    tx.commit()?;
    Ok(enqueued)
}

/// Lists `'pending'` targets in deterministic queue order (`position ASC, username ASC`),
/// enriching any missing `user_id` from `follower_snapshots`.
pub fn list_pending_unfollow_targets(
    db: &VaultDb,
    account_id: &str,
    limit: Option<usize>,
) -> VaultResult<Vec<UnfollowTarget>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let mut out = Vec::new();

    if let Some(lim) = limit {
        if lim == 0 {
            return Ok(out);
        }
        let mut stmt = db.conn().prepare(
            "SELECT q.username,
                    COALESCE(
                        NULLIF(q.ig_user_id, ''),
                        (SELECT NULLIF(s.ig_user_id, '')
                         FROM follower_snapshots s
                         WHERE s.account_id = q.account_id
                           AND s.username = q.username
                           AND s.ig_user_id != ''
                         LIMIT 1),
                        ''
                    ) AS resolved_ig_user_id
             FROM unfollow_queue q
             WHERE q.account_id = ?1
               AND q.status = 'pending'
               AND NOT EXISTS (
                   SELECT 1 FROM follower_snapshots r
                   WHERE r.account_id = q.account_id
                     AND r.relationship = 'follower'
                     AND r.active = 1
                     AND r.username = q.username
               )
             ORDER BY q.position ASC, q.username ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![account_id, lim as i64], |r| {
            let username: String = r.get(0)?;
            let uid: String = r.get(1)?;
            Ok(UnfollowTarget {
                username,
                user_id: (!uid.is_empty()).then_some(uid),
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut stmt = db.conn().prepare(
            "SELECT q.username,
                    COALESCE(
                        NULLIF(q.ig_user_id, ''),
                        (SELECT NULLIF(s.ig_user_id, '')
                         FROM follower_snapshots s
                         WHERE s.account_id = q.account_id
                           AND s.username = q.username
                           AND s.ig_user_id != ''
                         LIMIT 1),
                        ''
                    ) AS resolved_ig_user_id
             FROM unfollow_queue q
             WHERE q.account_id = ?1
               AND q.status = 'pending'
               AND NOT EXISTS (
                   SELECT 1 FROM follower_snapshots r
                   WHERE r.account_id = q.account_id
                     AND r.relationship = 'follower'
                     AND r.active = 1
                     AND r.username = q.username
               )
             ORDER BY q.position ASC, q.username ASC",
        )?;
        let rows = stmt.query_map(params![account_id], |r| {
            let username: String = r.get(0)?;
            let uid: String = r.get(1)?;
            Ok(UnfollowTarget {
                username,
                user_id: (!uid.is_empty()).then_some(uid),
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }

    Ok(out)
}

/// Records the outcome of an unfollow attempt atomically across `unfollow_queue`,
/// `unfollow_action_log`, `follower_snapshots`, and `unfollow_state`.
///
/// Supported `outcome` values:
/// - `"unfollowed"`: marks queue `'done'`, logs in `unfollow_action_log`, sets `active = 0` on
///   `'following'` snapshot + logs `unfollow_events`.
/// - `"already_unfollowed"` | `"not_found"`: marks queue `'skipped'`, sets `active = 0` on
///   `'following'` snapshot (preserving `ig_user_id`).
/// - `"mutual"`: marks queue `'skipped'` and marks `'follower'` snapshot active (`active = 1`).
/// - `"soft_rate_limit"` | `"hard_block"` | `"checkpoint"` | `"auth_required"`: preserves
///   `'pending'` status for any queued item so resumption never drops the user, while recording
///   the error detail and attempt count.
/// - `"error"` (or other): marks queue `'failed'` with `last_error` so it can be retried via
///   [`retry_failed_unfollow_queue`].
pub fn record_unfollow_outcome(
    db: &VaultDb,
    account_id: &str,
    username: &str,
    user_id: Option<&str>,
    outcome: &str,
    error: Option<&str>,
) -> VaultResult<()> {
    record_unfollow_outcome_at(db, account_id, username, user_id, outcome, error, now_unix())
}

fn record_unfollow_outcome_at(
    db: &VaultDb,
    account_id: &str,
    username: &str,
    user_id: Option<&str>,
    outcome: &str,
    error: Option<&str>,
    now: i64,
) -> VaultResult<()> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let uname = normalize_username(username);
    if uname.is_empty() {
        return Ok(());
    }
    let clean_uid = normalize_user_id(user_id);
    let norm_outcome = outcome.trim().to_ascii_lowercase();
    let err_clean = error.map(str::trim).filter(|s| !s.is_empty());

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;

    // Persist discovered numeric PK on all snapshot rows for this user.
    if !clean_uid.is_empty() {
        tx.execute(
            "UPDATE follower_snapshots
             SET ig_user_id = ?3
             WHERE account_id = ?1 AND username = ?2",
            params![account_id, uname, clean_uid],
        )?;
    }

    match norm_outcome.as_str() {
        "unfollowed" => {
            upsert_queue_terminal_in_tx(
                &tx,
                account_id,
                &uname,
                &clean_uid,
                "done",
                "unfollowed",
                None,
                now,
            )?;
            tx.execute(
                "INSERT INTO unfollow_action_log (account_id, username, outcome, created_at)
                 VALUES (?1, ?2, 'unfollowed', ?3)",
                params![account_id, uname, now],
            )?;
            deactivate_following_in_tx(&tx, account_id, &uname, &clean_uid, now, true)?;
        }
        "already_unfollowed" | "not_found" => {
            upsert_queue_terminal_in_tx(
                &tx,
                account_id,
                &uname,
                &clean_uid,
                "skipped",
                &norm_outcome,
                err_clean,
                now,
            )?;
            deactivate_following_in_tx(&tx, account_id, &uname, &clean_uid, now, false)?;
        }
        "mutual" => {
            upsert_queue_terminal_in_tx(
                &tx,
                account_id,
                &uname,
                &clean_uid,
                "skipped",
                "mutual",
                err_clean,
                now,
            )?;
            mark_follower_mutual_in_tx(&tx, account_id, &uname, &clean_uid, now)?;
        }
        "soft_rate_limit" | "hard_block" | "checkpoint" | "auth_required" => {
            // Keep existing queued item 'pending' so cooldown/resume never drops it.
            tx.execute(
                "UPDATE unfollow_queue
                 SET ig_user_id = CASE WHEN ?3 != '' THEN ?3 ELSE ig_user_id END,
                     last_error = ?4,
                     outcome = ?5,
                     attempts = attempts + 1,
                     updated_at = ?6
                 WHERE account_id = ?1 AND username = ?2",
                params![account_id, uname, clean_uid, err_clean, norm_outcome, now],
            )?;
            if let Some(err_msg) = err_clean {
                tx.execute(
                    "INSERT INTO unfollow_state (account_id, profile, cooldown_until, last_error, updated_at)
                     VALUES (?1, NULL, NULL, ?2, ?3)
                     ON CONFLICT(account_id) DO UPDATE SET
                         last_error = excluded.last_error,
                         updated_at = excluded.updated_at",
                    params![account_id, err_msg, now],
                )?;
            }
        }
        _ => {
            let stored_outcome = if norm_outcome.is_empty() {
                "error"
            } else {
                norm_outcome.as_str()
            };
            upsert_queue_terminal_in_tx(
                &tx,
                account_id,
                &uname,
                &clean_uid,
                "failed",
                stored_outcome,
                err_clean,
                now,
            )?;
        }
    }

    tx.commit()?;
    Ok(())
}

/// Returns rolling `(done_last_hour, done_last_24h)` counts from `unfollow_action_log`.
pub fn recent_unfollow_counts(db: &VaultDb, account_id: &str) -> VaultResult<(u32, u32)> {
    recent_unfollow_counts_at(db, account_id, now_unix())
}

fn recent_unfollow_counts_at(
    db: &VaultDb,
    account_id: &str,
    now: i64,
) -> VaultResult<(u32, u32)> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let hour_cutoff = now.saturating_sub(3_600);
    let day_cutoff = now.saturating_sub(86_400);

    let (last_hour, last_24h): (i64, i64) = db.conn().query_row(
        "SELECT
             COALESCE(SUM(CASE WHEN created_at >= ?2 THEN 1 ELSE 0 END), 0),
             COALESCE(SUM(CASE WHEN created_at >= ?3 THEN 1 ELSE 0 END), 0)
         FROM unfollow_action_log
         WHERE account_id = ?1 AND outcome = 'unfollowed' AND created_at >= ?3",
        params![account_id, hour_cutoff, day_cutoff],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    Ok((
        last_hour.clamp(0, u32::MAX as i64) as u32,
        last_24h.clamp(0, u32::MAX as i64) as u32,
    ))
}

/// Moves all `'failed'` items in `unfollow_queue` for `account_id` back to `'pending'`.
/// Returns the number of re-queued items.
pub fn retry_failed_unfollow_queue(db: &VaultDb, account_id: &str) -> VaultResult<usize> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let now = now_unix();
    let updated = db.conn().execute(
        "UPDATE unfollow_queue
         SET status = 'pending', last_error = NULL, outcome = NULL, updated_at = ?2
         WHERE account_id = ?1 AND status = 'failed'",
        params![account_id, now],
    )?;
    Ok(updated)
}

/// Deletes all rows in `unfollow_queue` for `account_id`. Returns the number of removed rows.
pub fn clear_unfollow_queue(db: &VaultDb, account_id: &str) -> VaultResult<usize> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let deleted = db.conn().execute(
        "DELETE FROM unfollow_queue WHERE account_id = ?1",
        params![account_id],
    )?;
    Ok(deleted)
}

/// Lists `'failed'` items from `unfollow_queue` for `account_id`, most recently updated first.
pub fn list_failed_unfollows(
    db: &VaultDb,
    account_id: &str,
    limit: usize,
) -> VaultResult<Vec<UnfollowQueueItem>> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let lim = if limit == 0 { 100 } else { limit } as i64;
    let mut stmt = db.conn().prepare(
        "SELECT account_id, username, ig_user_id, status, last_error, outcome,
                attempts, updated_at, position
         FROM unfollow_queue
         WHERE account_id = ?1 AND status = 'failed'
         ORDER BY updated_at DESC, username ASC
         LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![account_id, lim], |r| {
        let attempts_raw: i64 = r.get(6)?;
        Ok(UnfollowQueueItem {
            account_id: r.get(0)?,
            username: r.get(1)?,
            ig_user_id: r.get(2)?,
            status: r.get(3)?,
            last_error: r.get(4)?,
            outcome: r.get(5)?,
            attempts: attempts_raw.clamp(0, u32::MAX as i64) as u32,
            updated_at: r.get(7)?,
            position: r.get(8)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Returns queue status counts, rolling 1h/24h unfollow totals, persisted cooldown, and last profile.
pub fn unfollow_queue_summary(
    db: &VaultDb,
    account_id: &str,
) -> VaultResult<UnfollowQueueSummary> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let mut summary = UnfollowQueueSummary::default();

    {
        let mut stmt = db.conn().prepare(
            "SELECT status, COUNT(*)
             FROM unfollow_queue
             WHERE account_id = ?1
             GROUP BY status",
        )?;
        let rows = stmt.query_map(params![account_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (status, count) = row?;
            let count = count.max(0) as usize;
            match status.as_str() {
                "pending" => summary.pending = count,
                "done" => summary.done = count,
                "skipped" => summary.skipped = count,
                "failed" => summary.failed = count,
                _ => {}
            }
        }
    }

    let (last_hour, last_24h) = recent_unfollow_counts(db, account_id)?;
    summary.done_last_hour = last_hour;
    summary.done_last_24h = last_24h;

    let state: Option<(Option<String>, Option<i64>, Option<String>)> = db
        .conn()
        .query_row(
            "SELECT profile, cooldown_until, last_error
             FROM unfollow_state
             WHERE account_id = ?1",
            params![account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    if let Some((profile, cooldown_until, last_error)) = state {
        summary.last_profile = profile.filter(|s| !s.trim().is_empty());
        summary.cooldown_until = cooldown_until;
        summary.last_error = last_error.filter(|s| !s.trim().is_empty());
    }

    Ok(summary)
}

/// Persists (or clears) the unfollow cooldown timestamp, last profile, and error state for `account_id`.
pub fn set_unfollow_cooldown(
    db: &VaultDb,
    account_id: &str,
    cooldown_until: Option<i64>,
    profile: Option<&str>,
    last_error: Option<&str>,
) -> VaultResult<()> {
    ensure_schema(db)?;

    let account_id = normalize_account_id(account_id);
    let now = now_unix();
    let profile_clean = profile.map(str::trim).filter(|s| !s.is_empty());
    let err_clean = last_error.map(str::trim).filter(|s| !s.is_empty());

    db.conn().execute(
        "INSERT INTO unfollow_state (account_id, profile, cooldown_until, last_error, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(account_id) DO UPDATE SET
             profile = COALESCE(excluded.profile, unfollow_state.profile),
             cooldown_until = excluded.cooldown_until,
             last_error = excluded.last_error,
             updated_at = excluded.updated_at",
        params![account_id, profile_clean, cooldown_until, err_clean, now],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Internal Transaction Helpers & Row Mappers
// ---------------------------------------------------------------------------

fn deactivate_following_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    uname: &str,
    clean_uid: &str,
    now: i64,
    record_event: bool,
) -> VaultResult<bool> {
    if !clean_uid.is_empty() {
        tx.execute(
            "UPDATE follower_snapshots
             SET ig_user_id = ?3
             WHERE account_id = ?1 AND username = ?2 AND ig_user_id = ''",
            params![account_id, uname, clean_uid],
        )?;
    }

    let existing: Option<(String, String, i64, i64, i64)> = tx
        .query_row(
            "SELECT display_name, avatar_url, first_seen, last_seen, active
             FROM follower_snapshots
             WHERE account_id = ?1 AND relationship = 'following' AND username = ?2",
            params![account_id, uname],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let Some((display_name, avatar_url, first_seen, last_seen, active)) = existing else {
        return Ok(false);
    };

    if active == 0 {
        if !clean_uid.is_empty() {
            tx.execute(
                "UPDATE follower_snapshots
                 SET ig_user_id = ?3
                 WHERE account_id = ?1 AND relationship = 'following' AND username = ?2",
                params![account_id, uname, clean_uid],
            )?;
        }
        return Ok(false);
    }

    tx.execute(
        "UPDATE follower_snapshots
         SET active = 0,
             last_seen = ?3,
             ig_user_id = CASE WHEN ?4 != '' THEN ?4 ELSE ig_user_id END
         WHERE account_id = ?1 AND relationship = 'following' AND username = ?2",
        params![account_id, uname, now, clean_uid],
    )?;

    if record_event {
        tx.execute(
            "INSERT INTO unfollow_events (
                 account_id, username, display_name, avatar_url, relationship,
                 first_seen, last_seen, unfollowed_at
             ) VALUES (?1, ?2, ?3, ?4, 'following', ?5, ?6, ?7)",
            params![
                account_id,
                uname,
                display_name,
                avatar_url,
                first_seen,
                last_seen,
                now,
            ],
        )?;
    }

    Ok(true)
}

fn mark_follower_mutual_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    uname: &str,
    clean_uid: &str,
    now: i64,
) -> VaultResult<()> {
    let from_following: Option<(String, String, String)> = tx
        .query_row(
            "SELECT display_name, avatar_url, ig_user_id
             FROM follower_snapshots
             WHERE account_id = ?1 AND relationship = 'following' AND username = ?2",
            params![account_id, uname],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let (display_name, avatar_url, resolved_uid) = match from_following {
        Some((dn, av, uid)) => {
            let merged_uid = if !clean_uid.is_empty() {
                clean_uid.to_string()
            } else {
                uid
            };
            (dn, av, merged_uid)
        }
        None => (uname.to_string(), String::new(), clean_uid.to_string()),
    };

    tx.execute(
        "INSERT INTO follower_snapshots (
             account_id, username, display_name, avatar_url, ig_user_id, relationship,
             first_seen, last_seen, active
         ) VALUES (?1, ?2, ?3, ?4, ?5, 'follower', ?6, ?6, 1)
         ON CONFLICT(account_id, relationship, username) DO UPDATE SET
             display_name = CASE
                 WHEN excluded.display_name != '' THEN excluded.display_name
                 ELSE follower_snapshots.display_name
             END,
             avatar_url = CASE
                 WHEN excluded.avatar_url != '' THEN excluded.avatar_url
                 ELSE follower_snapshots.avatar_url
             END,
             ig_user_id = CASE
                 WHEN excluded.ig_user_id != '' THEN excluded.ig_user_id
                 ELSE follower_snapshots.ig_user_id
             END,
             last_seen = excluded.last_seen,
             active = 1",
        params![account_id, uname, display_name, avatar_url, resolved_uid, now],
    )?;

    if !resolved_uid.is_empty() {
        tx.execute(
            "UPDATE follower_snapshots
             SET ig_user_id = ?3
             WHERE account_id = ?1 AND relationship = 'following' AND username = ?2",
            params![account_id, uname, resolved_uid],
        )?;
    }

    tx.execute(
        "UPDATE unfollow_queue
         SET status = 'skipped',
             outcome = 'mutual',
             last_error = NULL,
             updated_at = ?3
         WHERE account_id = ?1 AND username = ?2 AND status = 'pending'",
        params![account_id, uname, now],
    )?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn upsert_queue_terminal_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    uname: &str,
    clean_uid: &str,
    status: &str,
    outcome: &str,
    last_error: Option<&str>,
    now: i64,
) -> VaultResult<()> {
    tx.execute(
        "INSERT INTO unfollow_queue (
             account_id, username, ig_user_id, status, last_error, outcome,
             attempts, updated_at, position
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, 0)
         ON CONFLICT(account_id, username) DO UPDATE SET
             ig_user_id = CASE
                 WHEN excluded.ig_user_id != '' THEN excluded.ig_user_id
                 ELSE unfollow_queue.ig_user_id
             END,
             status = excluded.status,
             last_error = excluded.last_error,
             outcome = excluded.outcome,
             attempts = unfollow_queue.attempts + 1,
             updated_at = excluded.updated_at",
        params![account_id, uname, clean_uid, status, last_error, outcome, now],
    )?;
    Ok(())
}

fn map_follower_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<FollowerRecord> {
    let rel_raw: String = row.get(5)?;
    Ok(FollowerRecord {
        account_id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        avatar_url: row.get(3)?,
        ig_user_id: row.get(4)?,
        relationship: FollowerRelationship::from_str_lossy(&rel_raw),
        first_seen: row.get(6)?,
        last_seen: row.get(7)?,
    })
}

fn map_unfollow_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<UnfollowEvent> {
    let rel_raw: String = row.get(5)?;
    Ok(UnfollowEvent {
        id: row.get(0)?,
        account_id: row.get(1)?,
        username: row.get(2)?,
        display_name: row.get(3)?,
        avatar_url: row.get(4)?,
        relationship: FollowerRelationship::from_str_lossy(&rel_raw),
        first_seen: row.get(6)?,
        last_seen: row.get(7)?,
        unfollowed_at: row.get(8)?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedTargetSummary {
    pub target_username: String,
    pub target_user_id: String,
    pub followers_count: u32,
    pub following_count: u32,
    pub has_baseline: bool,
    pub last_synced_at: i64,
    pub unfollowed_target_count: u32,
    pub new_follower_count: u32,
    pub target_unfollowed_count: u32,
    pub target_followed_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedTargetEvent {
    pub id: i64,
    pub target_username: String,
    pub actor_username: String,
    pub event_kind: String,
    pub detected_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSyncDiff {
    pub target_username: String,
    pub is_baseline: bool,
    pub followers_count: usize,
    pub following_count: usize,
    pub unfollowed_target: Vec<String>,
    pub new_followers: Vec<String>,
    pub target_unfollowed: Vec<String>,
    pub target_followed: Vec<String>,
}

/// Records a complete followers/following snapshot for a tracked target user and diffs it against the previous snapshot.
pub fn record_target_snapshot(
    db: &VaultDb,
    account_id: &str,
    target_username: &str,
    target_user_id: Option<&str>,
    followers: &[SyncUserEntry],
    following: &[SyncUserEntry],
) -> VaultResult<TargetSyncDiff> {
    let acc = normalize_account_id(account_id);
    let target = normalize_username(target_username);
    let target_uid = normalize_user_id(target_user_id);
    let now = now_unix();

    let mut f_map: HashMap<String, String> = HashMap::with_capacity(followers.len());
    for entry in followers {
        let u = normalize_username(&entry.username);
        if !u.is_empty() {
            let uid = normalize_user_id(entry.user_id.as_deref());
            f_map
                .entry(u)
                .and_modify(|cur| {
                    if cur.is_empty() && !uid.is_empty() {
                        *cur = uid.clone();
                    }
                })
                .or_insert(uid);
        }
    }

    let mut g_map: HashMap<String, String> = HashMap::with_capacity(following.len());
    for entry in following {
        let u = normalize_username(&entry.username);
        if !u.is_empty() {
            let uid = normalize_user_id(entry.user_id.as_deref());
            g_map
                .entry(u)
                .and_modify(|cur| {
                    if cur.is_empty() && !uid.is_empty() {
                        *cur = uid.clone();
                    }
                })
                .or_insert(uid);
        }
    }

    let conn = db.conn();
    let tx = conn.unchecked_transaction()?;

    let prev_baseline: bool = tx
        .query_row(
            "SELECT has_baseline FROM tracked_targets WHERE account_id = ?1 AND target_username = ?2;",
            params![&acc, &target],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .unwrap_or(0)
        != 0;

    let mut unfollowed_target = Vec::new();
    let mut new_followers = Vec::new();
    let mut target_unfollowed = Vec::new();
    let mut target_followed = Vec::new();

    if prev_baseline {
        let mut prev_f = HashSet::new();
        let mut prev_g = HashSet::new();
        {
            let mut stmt = tx.prepare(
                "SELECT relationship, username FROM tracked_target_snapshots WHERE account_id = ?1 AND target_username = ?2;",
            )?;
            let rows = stmt.query_map(params![&acc, &target], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (rel, uname) = row?;
                if rel == "following" {
                    prev_g.insert(uname);
                } else {
                    prev_f.insert(uname);
                }
            }
        }

        for old_f in &prev_f {
            if !f_map.contains_key(old_f) {
                unfollowed_target.push(old_f.clone());
            }
        }
        for cur_f in f_map.keys() {
            if !prev_f.contains(cur_f) {
                new_followers.push(cur_f.clone());
            }
        }
        for old_g in &prev_g {
            if !g_map.contains_key(old_g) {
                target_unfollowed.push(old_g.clone());
            }
        }
        for cur_g in g_map.keys() {
            if !prev_g.contains(cur_g) {
                target_followed.push(cur_g.clone());
            }
        }

        unfollowed_target.sort();
        new_followers.sort();
        target_unfollowed.sort();
        target_followed.sort();

        let mut ins_ev = tx.prepare(
            "INSERT INTO tracked_target_events (account_id, target_username, actor_username, event_kind, detected_at) VALUES (?1, ?2, ?3, ?4, ?5);",
        )?;
        for u in &unfollowed_target {
            ins_ev.execute(params![&acc, &target, u, "unfollowed_target", now])?;
        }
        for u in &new_followers {
            ins_ev.execute(params![&acc, &target, u, "new_follower", now])?;
        }
        for u in &target_unfollowed {
            ins_ev.execute(params![&acc, &target, u, "target_unfollowed", now])?;
        }
        for u in &target_followed {
            ins_ev.execute(params![&acc, &target, u, "target_followed", now])?;
        }
    }

    tx.execute(
        "DELETE FROM tracked_target_snapshots WHERE account_id = ?1 AND target_username = ?2;",
        params![&acc, &target],
    )?;
    {
        let mut ins_snap = tx.prepare(
            "INSERT INTO tracked_target_snapshots (account_id, target_username, relationship, username, ig_user_id, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6);",
        )?;
        for (uname, uid) in &f_map {
            ins_snap.execute(params![&acc, &target, "follower", uname, uid, now])?;
        }
        for (uname, uid) in &g_map {
            ins_snap.execute(params![&acc, &target, "following", uname, uid, now])?;
        }
    }

    tx.execute(
        "INSERT INTO tracked_targets (account_id, target_username, target_user_id, followers_count, following_count, has_baseline, last_synced_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)
         ON CONFLICT(account_id, target_username) DO UPDATE SET
           target_user_id = CASE WHEN excluded.target_user_id != '' THEN excluded.target_user_id ELSE tracked_targets.target_user_id END,
           followers_count = excluded.followers_count,
           following_count = excluded.following_count,
           has_baseline = 1,
           last_synced_at = excluded.last_synced_at;",
        params![
            &acc,
            &target,
            &target_uid,
            f_map.len() as i64,
            g_map.len() as i64,
            now
        ],
    )?;

    tx.commit()?;

    Ok(TargetSyncDiff {
        target_username: target,
        is_baseline: !prev_baseline,
        followers_count: f_map.len(),
        following_count: g_map.len(),
        unfollowed_target,
        new_followers,
        target_unfollowed,
        target_followed,
    })
}

/// Lists all tracked target profiles for `account_id` along with event counts.
pub fn list_tracked_targets(db: &VaultDb, account_id: &str) -> VaultResult<Vec<TrackedTargetSummary>> {
    let acc = normalize_account_id(account_id);
    let mut stmt = db.conn().prepare(
        "SELECT
            t.target_username,
            t.target_user_id,
            t.followers_count,
            t.following_count,
            t.has_baseline,
            t.last_synced_at,
            COALESCE((SELECT COUNT(*) FROM tracked_target_events e WHERE e.account_id = t.account_id AND e.target_username = t.target_username AND e.event_kind = 'unfollowed_target'), 0),
            COALESCE((SELECT COUNT(*) FROM tracked_target_events e WHERE e.account_id = t.account_id AND e.target_username = t.target_username AND e.event_kind = 'new_follower'), 0),
            COALESCE((SELECT COUNT(*) FROM tracked_target_events e WHERE e.account_id = t.account_id AND e.target_username = t.target_username AND e.event_kind = 'target_unfollowed'), 0),
            COALESCE((SELECT COUNT(*) FROM tracked_target_events e WHERE e.account_id = t.account_id AND e.target_username = t.target_username AND e.event_kind = 'target_followed'), 0)
         FROM tracked_targets t
         WHERE t.account_id = ?1
         ORDER BY t.last_synced_at DESC, t.target_username ASC;",
    )?;
    let rows = stmt.query_map(params![acc], |row| {
        Ok(TrackedTargetSummary {
            target_username: row.get(0)?,
            target_user_id: row.get(1)?,
            followers_count: row.get::<_, i64>(2)?.max(0) as u32,
            following_count: row.get::<_, i64>(3)?.max(0) as u32,
            has_baseline: row.get::<_, i64>(4)? != 0,
            last_synced_at: row.get(5)?,
            unfollowed_target_count: row.get::<_, i64>(6)?.max(0) as u32,
            new_follower_count: row.get::<_, i64>(7)?.max(0) as u32,
            target_unfollowed_count: row.get::<_, i64>(8)?.max(0) as u32,
            target_followed_count: row.get::<_, i64>(9)?.max(0) as u32,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Lists follower/following change events for tracked targets.
pub fn list_tracked_target_events(
    db: &VaultDb,
    account_id: &str,
    target_username: Option<&str>,
    event_kind: Option<&str>,
    limit: usize,
) -> VaultResult<Vec<TrackedTargetEvent>> {
    let acc = normalize_account_id(account_id);
    let lim = limit.clamp(1, 500) as i64;
    let t_filter = target_username.map(normalize_username).filter(|s| !s.is_empty());
    let k_filter = event_kind.map(str::trim).filter(|s| !s.is_empty());

    let mut stmt = db.conn().prepare(
        "SELECT id, target_username, actor_username, event_kind, detected_at
         FROM tracked_target_events
         WHERE account_id = ?1
           AND (?2 IS NULL OR target_username = ?2)
           AND (?3 IS NULL OR event_kind = ?3)
         ORDER BY detected_at DESC, id DESC
         LIMIT ?4;",
    )?;
    let rows = stmt.query_map(params![acc, t_filter, k_filter, lim], |row| {
        Ok(TrackedTargetEvent {
            id: row.get(0)?,
            target_username: row.get(1)?,
            actor_username: row.get(2)?,
            event_kind: row.get(3)?,
            detected_at: row.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Removes a tracked target and its snapshots/events for `account_id`.
pub fn remove_tracked_target(
    db: &VaultDb,
    account_id: &str,
    target_username: &str,
) -> VaultResult<()> {
    let acc = normalize_account_id(account_id);
    let target = normalize_username(target_username);
    let tx = db.conn().unchecked_transaction()?;
    tx.execute(
        "DELETE FROM tracked_target_events WHERE account_id = ?1 AND target_username = ?2;",
        params![&acc, &target],
    )?;
    tx.execute(
        "DELETE FROM tracked_target_snapshots WHERE account_id = ?1 AND target_username = ?2;",
        params![&acc, &target],
    )?;
    tx.execute(
        "DELETE FROM tracked_targets WHERE account_id = ?1 AND target_username = ?2;",
        params![&acc, &target],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::db::SCHEMA_VERSION;

    fn prof(u: &str) -> FollowerProfile {
        FollowerProfile {
            username: u.to_string(),
            display_name: format!("Name {u}"),
            avatar_url: format!("https://cdn.example/{u}.jpg"),
            ig_user_id: String::new(),
        }
    }

    fn sync_entry(u: &str, id: Option<&str>) -> SyncUserEntry {
        SyncUserEntry {
            username: u.to_string(),
            user_id: id.map(ToString::to_string),
        }
    }

    fn target(u: &str, id: Option<&str>) -> UnfollowTarget {
        UnfollowTarget {
            username: u.to_string(),
            user_id: id.map(ToString::to_string),
        }
    }

    #[test]
    fn snapshot_diff_detects_unfollows_follows_you_and_non_reciprocal() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x44u8; 32]).unwrap();

        // Snapshot 1: followers = [alice, bob], following = [alice, bob, charlie]
        let r1 = sync_followers_and_following(
            &db,
            "primary",
            &[prof("@Alice"), prof("bob")],
            &[prof("alice"), prof("bob"), prof("charlie")],
            Some(1000),
        )
        .unwrap();
        assert_eq!(r1.new_followers.len(), 2);
        assert!(r1.unfollowed_me.is_empty());

        assert!(is_following_me(&db, "primary", "@ALICE").unwrap());
        assert!(is_following_me(&db, "primary", "bob").unwrap());
        assert!(!is_following_me(&db, "primary", "charlie").unwrap());

        let non_rec = non_reciprocal_followers(&db, "primary").unwrap();
        assert_eq!(non_rec.len(), 1);
        assert_eq!(non_rec[0].username, "charlie");

        // Snapshot 2: bob unfollows us, dave starts following us
        let r2 = sync_followers_and_following(
            &db,
            "primary",
            &[prof("alice"), prof("dave")],
            &[prof("alice"), prof("bob"), prof("charlie")],
            Some(2000),
        )
        .unwrap();
        assert_eq!(r2.new_followers.len(), 1);
        assert_eq!(r2.new_followers[0].username, "dave");
        assert_eq!(r2.unfollowed_me.len(), 1);
        assert_eq!(r2.unfollowed_me[0].username, "bob");
        assert_eq!(r2.unfollowed_me[0].first_seen, 1000);
        assert_eq!(r2.unfollowed_me[0].unfollowed_at, 2000);

        assert!(!is_following_me(&db, "primary", "bob").unwrap());
        assert!(is_following_me(&db, "primary", "dave").unwrap());

        // Now both bob and charlie are non-reciprocal
        let non_rec2 = non_reciprocal_followers(&db, "primary").unwrap();
        let names: Vec<&str> = non_rec2.iter().map(|r| r.username.as_str()).collect();
        assert_eq!(names, vec!["bob", "charlie"]);

        let ov = overview(&db, "primary").unwrap();
        assert_eq!(ov.followers_count, 2);
        assert_eq!(ov.following_count, 3);
        assert_eq!(ov.mutual_count, 1);
        assert_eq!(ov.non_reciprocal_count, 2);
        assert_eq!(ov.unfollow_events_count, 1);
    }

    #[test]
    fn remove_following_user_deactivates_snapshot_preserves_id_and_logs_unfollow_event() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x45u8; 32]).unwrap();

        record_snapshot_with_ids(
            &db,
            "primary",
            &[sync_entry("alice", Some("101"))],
            &[
                sync_entry("alice", Some("101")),
                sync_entry("charlie", Some("303")),
                sync_entry("dave", Some("404")),
            ],
        )
        .unwrap();

        assert!(db.remove_following_user("primary", "@Charlie").unwrap());
        assert!(!db.remove_following_user("primary", "charlie").unwrap());
        assert!(!db.remove_following_user("primary", "unknown_user").unwrap());

        // Row is soft-deactivated (active = 0) and retains ig_user_id = "303".
        assert_eq!(
            lookup_user_id(&db, "primary", "charlie").unwrap().as_deref(),
            Some("303")
        );

        let non_rec = non_reciprocal_followers(&db, "primary").unwrap();
        let names: Vec<&str> = non_rec.iter().map(|r| r.username.as_str()).collect();
        assert_eq!(names, vec!["dave"]);
        assert_eq!(non_rec[0].ig_user_id, "404");

        let events =
            list_unfollow_events(&db, "primary", Some(FollowerRelationship::Following), 10)
                .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].username, "charlie");
        assert_eq!(events[0].relationship, FollowerRelationship::Following);

        // Discovering an ID on removal updates it without losing deactivation state.
        assert!(
            remove_following_user_with_id(&db, "primary", "dave", Some("404999")).unwrap()
        );
        assert_eq!(
            lookup_user_id(&db, "primary", "dave").unwrap().as_deref(),
            Some("404999")
        );
    }

    #[test]
    fn additive_schema_migration_preserves_v1_and_existing_rows() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("legacy_v1.db");
        let key = [0x46u8; 32];

        {
            let db = VaultDb::open(&db_path, &key).unwrap();
            assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);

            // Simulate a pre-existing v1 row inserted before `ig_user_id` existed.
            db.conn()
                .execute(
                    "INSERT INTO follower_snapshots (
                         account_id, username, display_name, avatar_url, relationship,
                         first_seen, last_seen, active
                     ) VALUES ('primary', 'legacy_user', 'Legacy', '', 'following', 500, 500, 1)",
                    [],
                )
                .unwrap();
        }

        let db = VaultDb::open(&db_path, &key).unwrap();
        // Calling ensure_schema multiple times is idempotent and keeps SCHEMA_VERSION == 1.
        ensure_schema(&db).unwrap();
        ensure_schema(&db).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);

        let non_rec = non_reciprocal_followers(&db, "primary").unwrap();
        assert_eq!(non_rec.len(), 1);
        assert_eq!(non_rec[0].username, "legacy_user");
        assert_eq!(non_rec[0].ig_user_id, "");
    }

    #[test]
    fn ig_user_id_never_overwritten_with_empty_and_targets_exclude_whitelist() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x47u8; 32]).unwrap();

        // First sync with IDs
        record_snapshot_with_ids(
            &db,
            "primary",
            &[sync_entry("alice", Some("1001"))],
            &[
                sync_entry("alice", None), // cross-filled from followers!
                sync_entry("bob", Some("2002")),
                sync_entry("vip_friend", Some("3003")),
                sync_entry("zoe", None),
            ],
        )
        .unwrap();

        // Subsequent legacy sync without IDs MUST preserve existing non-empty IDs
        sync_usernames(
            &db,
            "primary",
            &["alice".to_owned()],
            &[
                "alice".to_owned(),
                "bob".to_owned(),
                "vip_friend".to_owned(),
                "zoe".to_owned(),
            ],
        )
        .unwrap();

        assert_eq!(
            lookup_user_id(&db, "primary", "alice").unwrap().as_deref(),
            Some("1001")
        );
        assert_eq!(
            lookup_user_id(&db, "primary", "bob").unwrap().as_deref(),
            Some("2002")
        );

        // non_reciprocal_targets excludes whitelist and preserves deterministic order + IDs
        let targets = non_reciprocal_targets(
            &db,
            "primary",
            &["@VIP_Friend".to_owned()],
        )
        .unwrap();
        assert_eq!(
            targets,
            vec![
                target("bob", Some("2002")),
                target("zoe", None),
            ]
        );
    }

    #[test]
    fn mark_follower_mutual_removes_user_from_non_reciprocal_and_updates_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x48u8; 32]).unwrap();

        record_snapshot_with_ids(
            &db,
            "primary",
            &[],
            &[sync_entry("bob", Some("2002")), sync_entry("charlie", Some("3003"))],
        )
        .unwrap();
        assert_eq!(overview(&db, "primary").unwrap().non_reciprocal_count, 2);

        mark_follower_mutual(&db, "primary", "bob", Some("2002")).unwrap();

        assert!(is_following_me(&db, "primary", "bob").unwrap());
        let ov = overview(&db, "primary").unwrap();
        assert_eq!(ov.followers_count, 1);
        assert_eq!(ov.following_count, 2);
        assert_eq!(ov.mutual_count, 1);
        assert_eq!(ov.non_reciprocal_count, 1);
    }

    #[test]
    fn persistent_queue_lifecycle_outcomes_retry_clear_and_rolling_windows() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x49u8; 32]).unwrap();

        record_snapshot_with_ids(
            &db,
            "acct_a",
            &[sync_entry("alice", Some("1"))],
            &[
                sync_entry("alice", Some("1")),
                sync_entry("bob", Some("2")),
                sync_entry("carol", Some("3")),
                sync_entry("dave", Some("4")),
                sync_entry("erin", Some("5")),
                sync_entry("frank", None),
            ],
        )
        .unwrap();

        let targets = non_reciprocal_targets(&db, "acct_a", &[]).unwrap();
        assert_eq!(targets.len(), 5);

        let count = enqueue_unfollow_targets(&db, "acct_a", &targets, true).unwrap();
        assert_eq!(count, 5);

        // Pending list respects order and limit
        let first_two = list_pending_unfollow_targets(&db, "acct_a", Some(2)).unwrap();
        assert_eq!(
            first_two,
            vec![target("bob", Some("2")), target("carol", Some("3"))]
        );

        let t0 = 1_700_100_000i64;
        // 1) bob -> unfollowed (logged 25 hours ago -> outside 24h window)
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "bob",
            Some("2"),
            "unfollowed",
            None,
            t0 - 90_000,
        )
        .unwrap();
        // 2) carol -> already_unfollowed (skipped, active=0, NOT counted in action log)
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "carol",
            Some("3"),
            "already_unfollowed",
            None,
            t0 - 10_000,
        )
        .unwrap();
        // 3) dave -> mutual (skipped, marked active in followers!)
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "dave",
            Some("4"),
            "mutual",
            None,
            t0 - 5_000,
        )
        .unwrap();
        assert!(is_following_me(&db, "acct_a", "dave").unwrap());

        // 4) erin -> soft_rate_limit (remains pending so resume does not lose her!)
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "erin",
            Some("5"),
            "soft_rate_limit",
            Some("HTTP 429: please wait"),
            t0 - 1_000,
        )
        .unwrap();
        // 5) frank -> error (moves to failed, saves discovered user_id "6")
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "frank",
            Some("6"),
            "error",
            Some("Unexpected HTTP 500"),
            t0 - 500,
        )
        .unwrap();
        assert_eq!(
            lookup_user_id(&db, "acct_a", "frank").unwrap().as_deref(),
            Some("6")
        );

        // Pending should still have erin!
        let pending_now = list_pending_unfollow_targets(&db, "acct_a", None).unwrap();
        assert_eq!(pending_now, vec![target("erin", Some("5"))]);

        // Failed list should contain frank with error detail
        let failed = list_failed_unfollows(&db, "acct_a", 20).unwrap();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].username, "frank");
        assert_eq!(failed[0].ig_user_id, "6");
        assert_eq!(failed[0].last_error.as_deref(), Some("Unexpected HTTP 500"));
        assert_eq!(failed[0].attempts, 1);

        // Cooldown & profile persistence
        set_unfollow_cooldown(
            &db,
            "acct_a",
            Some(t0 + 300),
            Some("balanced"),
            Some("HTTP 429"),
        )
        .unwrap();
        // Clearing cooldown with profile=None keeps last_profile="balanced"
        set_unfollow_cooldown(&db, "acct_a", None, None, None).unwrap();

        let summary = unfollow_queue_summary(&db, "acct_a").unwrap();
        assert_eq!(summary.pending, 1);
        assert_eq!(summary.done, 1);
        assert_eq!(summary.skipped, 2);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.cooldown_until, None);
        assert_eq!(summary.last_profile.as_deref(), Some("balanced"));
        assert_eq!(summary.last_error, None);

        // Rolling 1h & 24h counts: log 2 more unfollows (one 3h ago, one 10m ago)
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "erin",
            Some("5"),
            "unfollowed",
            None,
            t0 - 10_800,
        )
        .unwrap();
        record_unfollow_outcome_at(
            &db,
            "acct_a",
            "extra_recent",
            None,
            "unfollowed",
            None,
            t0 - 600,
        )
        .unwrap();
        let (last_1h, last_24h) = recent_unfollow_counts_at(&db, "acct_a", t0).unwrap();
        assert_eq!(last_1h, 1); // only extra_recent (10m ago)
        assert_eq!(last_24h, 2); // extra_recent + erin (3h ago); bob (25h ago) excluded

        // Retry failed moves frank back to pending with persisted user_id "6"
        assert_eq!(retry_failed_unfollow_queue(&db, "acct_a").unwrap(), 1);
        let pending_retry = list_pending_unfollow_targets(&db, "acct_a", None).unwrap();
        assert_eq!(pending_retry, vec![target("frank", Some("6"))]);

        // Clear queue empties all queue rows for acct_a
        let cleared = clear_unfollow_queue(&db, "acct_a").unwrap();
        assert!(cleared >= 5);
        let after_clear = unfollow_queue_summary(&db, "acct_a").unwrap();
        assert_eq!(after_clear.pending, 0);
        assert_eq!(after_clear.done, 0);
        assert_eq!(after_clear.skipped, 0);
        assert_eq!(after_clear.failed, 0);
    }

    #[test]
    fn fast_overview_and_counts_match_across_accounts() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x4Au8; 32]).unwrap();

        record_snapshot_with_ids(
            &db,
            "acc1",
            &[sync_entry("u1", Some("1")), sync_entry("u2", Some("2"))],
            &[
                sync_entry("u1", Some("1")),
                sync_entry("u3", Some("3")),
                sync_entry("u4", Some("4")),
            ],
        )
        .unwrap();
        record_snapshot_with_ids(
            &db,
            "acc2",
            &[sync_entry("x1", Some("10"))],
            &[sync_entry("x1", Some("10"))],
        )
        .unwrap();

        let c1 = follower_counts(&db, "acc1").unwrap();
        assert_eq!(c1.overview.followers_count, 2);
        assert_eq!(c1.overview.following_count, 3);
        assert_eq!(c1.overview.mutual_count, 1);
        assert_eq!(c1.overview.non_reciprocal_count, 2);
        assert_eq!(c1.overview.unfollow_events_count, 0);

        let c2 = follower_counts(&db, "acc2").unwrap();
        assert_eq!(c2.overview.followers_count, 1);
        assert_eq!(c2.overview.following_count, 1);
        assert_eq!(c2.overview.mutual_count, 1);
        assert_eq!(c2.overview.non_reciprocal_count, 0);
    }

    #[test]
    fn resync_reconciles_pending_queue_for_new_mutuals_and_external_unfollows() {
        let tmp = tempfile::tempdir().unwrap();
        let db = VaultDb::open(tmp.path().join("vault.db"), &[0x4Bu8; 32]).unwrap();

        // Initial sync: bob, carol, dave are non-reciprocal.
        record_snapshot_with_ids(
            &db,
            "primary",
            &[sync_entry("alice", Some("1"))],
            &[
                sync_entry("alice", Some("1")),
                sync_entry("bob", Some("2")),
                sync_entry("carol", Some("3")),
                sync_entry("dave", Some("4")),
            ],
        )
        .unwrap();

        let targets = non_reciprocal_targets(&db, "primary", &[]).unwrap();
        assert_eq!(enqueue_unfollow_targets(&db, "primary", &targets, true).unwrap(), 3);

        // User pauses before finishing, then re-syncs later:
        // - bob started following back (now mutual -> must NOT be unfollowed on resume)
        // - carol was unfollowed externally (no longer in following -> skip)
        // - dave is still non-reciprocal (remains pending)
        record_snapshot_with_ids(
            &db,
            "primary",
            &[sync_entry("alice", Some("1")), sync_entry("bob", Some("2"))],
            &[
                sync_entry("alice", Some("1")),
                sync_entry("bob", Some("2")),
                sync_entry("dave", Some("4")),
            ],
        )
        .unwrap();

        let pending = list_pending_unfollow_targets(&db, "primary", None).unwrap();
        assert_eq!(pending, vec![target("dave", Some("4"))]);

        let summary = unfollow_queue_summary(&db, "primary").unwrap();
        assert_eq!(summary.pending, 1);
        assert_eq!(summary.skipped, 2);

        let bob_outcome: (String, Option<String>) = db
            .conn()
            .query_row(
                "SELECT status, outcome FROM unfollow_queue WHERE account_id = 'primary' AND username = 'bob'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(bob_outcome, ("skipped".to_owned(), Some("mutual".to_owned())));

        let carol_outcome: (String, Option<String>) = db
            .conn()
            .query_row(
                "SELECT status, outcome FROM unfollow_queue WHERE account_id = 'primary' AND username = 'carol'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            carol_outcome,
            ("skipped".to_owned(), Some("already_unfollowed".to_owned()))
        );
    }

    #[test]
    fn target_tracker_detects_new_followers_unfollowers_and_target_unfollows() {
        let dir = tempfile::tempdir().unwrap();
        let db = VaultDb::open(dir.path().join("vault.db"), b"test-key-32bytes-padded-00000001").unwrap();
        ensure_schema(&db).unwrap();

        let entry = |u: &str| SyncUserEntry {
            username: u.to_owned(),
            user_id: None,
        };

        let d1 = record_target_snapshot(
            &db,
            "primary",
            "@Ana.Foto",
            Some("100001"),
            &[entry("alice"), entry("bob")],
            &[entry("alice"), entry("carol")],
        )
        .unwrap();
        assert!(d1.is_baseline);
        assert!(d1.unfollowed_target.is_empty());
        assert!(d1.new_followers.is_empty());
        assert!(d1.target_unfollowed.is_empty());

        // Second sync: bob unfollowed ana.foto, dave started following ana.foto, ana.foto unfollowed carol
        let d2 = record_target_snapshot(
            &db,
            "primary",
            "ana.foto",
            Some("100001"),
            &[entry("alice"), entry("dave")],
            &[entry("alice"), entry("erin")],
        )
        .unwrap();
        assert!(!d2.is_baseline);
        assert_eq!(d2.unfollowed_target, vec!["bob"]);
        assert_eq!(d2.new_followers, vec!["dave"]);
        assert_eq!(d2.target_unfollowed, vec!["carol"]);
        assert_eq!(d2.target_followed, vec!["erin"]);

        let targets = list_tracked_targets(&db, "primary").unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].target_username, "ana.foto");
        assert_eq!(targets[0].unfollowed_target_count, 1);
        assert_eq!(targets[0].new_follower_count, 1);
        assert_eq!(targets[0].target_unfollowed_count, 1);
        assert_eq!(targets[0].target_followed_count, 1);

        let events = list_tracked_target_events(&db, "primary", Some("ana.foto"), None, 50).unwrap();
        assert_eq!(events.len(), 4);

        remove_tracked_target(&db, "primary", "ana.foto").unwrap();
        assert!(list_tracked_targets(&db, "primary").unwrap().is_empty());
    }
}
