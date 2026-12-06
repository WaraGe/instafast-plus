//! SQLCipher encrypted vault, Anti-Delete & Anti-View-Once preservation,
//! async streaming media downloads with FFmpeg Story music muxing,
//! Unfollow Tracker & Non-Reciprocal followers, cached translations, and desktop notifications.

pub mod anti_delete;
pub mod db;
pub mod downloads;
pub mod ffmpeg;
pub mod followers;
pub mod notify;
pub mod translate;
pub mod view_once_api;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use thiserror::Error;

use crate::core::config::AppConfig;
use crate::core::paths::AppPaths;
use crate::ipc::{SyncUserEntry, UnfollowTarget};

pub use anti_delete::{
    AntiDeleteFilter, DeletedMessage, DirectMessage, RecordDeletedMessageInput,
    RecordDirectMessageInput, RecordViewOnceInput, ViewOnceCapture, get_view_once_by_capture_id,
    list_view_once_for_threads, normalize_view_mode, normalize_view_once_media_type,
    record_view_once_capture_ext,
};
pub use db::VaultDb;
pub use downloads::{
    ArchiveViewOnceInput, ArchiveViewOnceResult, DownloadManager, DownloadMediaType,
    DownloadProgress, DownloadRecord, DownloadRequest, DownloadStatus, MediaCandidate,
    extract_dash_media_urls, infer_extension_with_hints, select_max_resolution_url,
    upgrade_instagram_cdn_url,
};
pub use view_once_api::{
    InstagramSessionCookies, MobileFetchError, MobileFetchReport, MobileFetchRequest,
    MobileViewOnceItem, ViewOnceMobileClient, is_long_direct_v2_thread_id,
};
pub use ffmpeg::{AudioFormat, FfmpegProbe, MuxMode};
pub use followers::{
    FollowerCounts, FollowerProfile, FollowerRecord, FollowerRelationship, FollowerSyncResult,
    FollowersOverview, SnapshotDiff, UnfollowEvent, UnfollowQueueItem, UnfollowQueueSummary,
    compute_snapshot_diff, normalize_user_id, normalize_username,
};
pub use notify::{
    DispatchOutcome, FormattedNotification, NotificationInput, NotificationKind,
    NotificationPrivacy, Notifier,
};
pub use translate::{TranslationContext, TranslationRequest, TranslationResult, Translator};

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("invalid vault encryption key or corrupted encrypted database")]
    WrongKey,
    #[error("SQLCipher encryption is unavailable in SQLite runtime")]
    CipherUnavailable,
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("FFmpeg error: {0}")]
    Ffmpeg(String),
    #[error("download error: {0}")]
    Download(String),
    #[error("translation error: {0}")]
    Translation(String),
    #[error("notification error: {0}")]
    Notification(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("operation cancelled")]
    Cancelled,
}

pub type VaultResult<T> = Result<T, VaultError>;

/// Initialization parameters for [`Vault`].
#[derive(Clone)]
pub struct VaultConfig {
    pub db_path: PathBuf,
    pub db_key: [u8; 32],
    pub download_dir: PathBuf,
    pub managed_state_dir: Option<PathBuf>,
    pub download_concurrency: u8,
    pub translate_endpoint: Option<String>,
    pub demo_mode: bool,
    pub progress_tx: Option<async_channel::Sender<DownloadProgress>>,
    pub runtime_handle: Option<tokio::runtime::Handle>,
}

impl VaultConfig {
    /// Builds a [`VaultConfig`] from [`AppPaths`] and [`AppConfig`].
    pub fn from_app(
        paths: &AppPaths,
        config: &AppConfig,
        db_key: [u8; 32],
        demo_mode: bool,
        progress_tx: Option<async_channel::Sender<DownloadProgress>>,
        runtime_handle: Option<tokio::runtime::Handle>,
    ) -> Self {
        Self {
            db_path: paths.vault_db_path(),
            db_key,
            download_dir: config.download_dir.clone(),
            managed_state_dir: Some(paths.state.clone()),
            download_concurrency: 3,
            translate_endpoint: None,
            demo_mode,
            progress_tx,
            runtime_handle,
        }
    }
}

impl std::fmt::Debug for VaultConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultConfig")
            .field("db_path", &self.db_path)
            .field("db_key", &"<redacted 32 bytes>")
            .field("download_dir", &self.download_dir)
            .field("managed_state_dir", &self.managed_state_dir)
            .field("download_concurrency", &self.download_concurrency)
            .field("demo_mode", &self.demo_mode)
            .finish()
    }
}

/// High-level facade wrapping SQLCipher [`VaultDb`], [`DownloadManager`], [`Translator`],
/// and [`Notifier`].
#[derive(Clone)]
pub struct Vault {
    db: Arc<Mutex<VaultDb>>,
    downloads: DownloadManager,
    translator: Translator,
    notifier: Arc<Notifier>,
}

pub type VaultService = Vault;

impl Vault {
    pub fn open(cfg: VaultConfig) -> VaultResult<Self> {
        let vault_db = VaultDb::open(&cfg.db_path, &cfg.db_key)?;
        followers::ensure_schema(&vault_db)?;
        let db = Arc::new(Mutex::new(vault_db));

        let downloads = DownloadManager::new(
            Arc::clone(&db),
            cfg.download_dir,
            cfg.download_concurrency,
            cfg.progress_tx,
            cfg.managed_state_dir,
            cfg.runtime_handle,
        );
        let translator = Translator::new(Arc::clone(&db), cfg.translate_endpoint, cfg.demo_mode);
        let notifier = Arc::new(Notifier::new());

        Ok(Self {
            db,
            downloads,
            translator,
            notifier,
        })
    }

    pub fn db(&self) -> &Arc<Mutex<VaultDb>> {
        &self.db
    }

    pub fn downloads(&self) -> &DownloadManager {
        &self.downloads
    }

    pub fn translator(&self) -> &Translator {
        &self.translator
    }

    pub fn notifier(&self) -> &Arc<Notifier> {
        &self.notifier
    }

    pub fn cipher_version(&self) -> VaultResult<String> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.cipher_version()
    }

    pub fn checkpoint(&self) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.checkpoint()
    }

    pub fn update_download_dir(&self, dir: PathBuf) {
        self.downloads.set_download_dir(dir);
    }

    pub fn set_demo_mode(&self, demo: bool) {
        self.translator.set_demo_mode(demo);
    }

    // -----------------------------------------------------------------------
    // Anti-Delete & Anti-View-Once
    // -----------------------------------------------------------------------

    pub fn record_direct_message(
        &self,
        input: &RecordDirectMessageInput,
    ) -> VaultResult<DirectMessage> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::record_direct_message(&guard, input)
    }

    pub fn record_deleted_message(
        &self,
        input: &RecordDeletedMessageInput,
    ) -> VaultResult<DeletedMessage> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::record_deleted_message(&guard, input)
    }

    pub fn mark_message_deleted(
        &self,
        account_id: &str,
        message_id: &str,
        thread_id: Option<&str>,
        deleted_at: i64,
    ) -> VaultResult<Option<DeletedMessage>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::mark_message_deleted(&guard, account_id, message_id, thread_id, deleted_at)
    }

    pub fn list_deleted_messages(
        &self,
        filter: &AntiDeleteFilter,
    ) -> VaultResult<Vec<DeletedMessage>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::list_deleted_messages(&guard, filter)
    }

    pub fn delete_preserved_message(
        &self,
        account_id: &str,
        message_id: &str,
    ) -> VaultResult<bool> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::delete_preserved_message(&guard, account_id, message_id)
    }

    pub fn count_deleted_messages(&self, account_id: Option<&str>) -> VaultResult<u64> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::count_deleted_messages(&guard, account_id)
    }

    pub fn record_view_once_capture(
        &self,
        input: &RecordViewOnceInput,
    ) -> VaultResult<ViewOnceCapture> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::record_view_once_capture(&guard, input)
    }

    pub fn record_view_once_capture_ext(
        &self,
        input: &RecordViewOnceInput,
        view_mode: Option<&str>,
        thread_aliases: &[String],
    ) -> VaultResult<ViewOnceCapture> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::record_view_once_capture_ext(&guard, input, view_mode, thread_aliases)
    }

    pub fn list_view_once_captures(
        &self,
        account_id: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<ViewOnceCapture>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::list_view_once_captures(&guard, account_id, limit)
    }

    pub fn list_view_once_for_threads(
        &self,
        account_id: &str,
        thread_ids: &[String],
        limit: usize,
    ) -> VaultResult<Vec<ViewOnceCapture>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::list_view_once_for_threads(&guard, account_id, thread_ids, limit)
    }

    pub fn get_view_once_by_capture_id(
        &self,
        account_id: &str,
        capture_id: &str,
    ) -> VaultResult<Option<ViewOnceCapture>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        anti_delete::get_view_once_by_capture_id(&guard, account_id, capture_id)
    }

    pub async fn archive_view_once(
        &self,
        input: ArchiveViewOnceInput,
    ) -> VaultResult<ArchiveViewOnceResult> {
        self.downloads.archive_view_once_with_options(input).await
    }

    // -----------------------------------------------------------------------
    // Downloads
    // -----------------------------------------------------------------------

    pub fn enqueue_download(&self, req: DownloadRequest) -> VaultResult<i64> {
        self.downloads.enqueue(req)
    }

    pub async fn download_now(&self, req: DownloadRequest) -> VaultResult<DownloadRecord> {
        self.downloads.download_now(req).await
    }

    pub fn list_downloads(
        &self,
        account_id: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<DownloadRecord>> {
        self.downloads.list_downloads(account_id, limit)
    }

    pub fn cancel_download(&self, id: i64) -> bool {
        self.downloads.cancel(id)
    }

    // -----------------------------------------------------------------------
    // Followers & Unfollow Tracker
    // -----------------------------------------------------------------------

    pub fn sync_followers_and_following(
        &self,
        account_id: &str,
        followers: &[FollowerProfile],
        following: &[FollowerProfile],
    ) -> VaultResult<FollowerSyncResult> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::sync_followers_and_following(&guard, account_id, followers, following, None)
    }

    pub fn sync_follower_usernames(
        &self,
        account_id: &str,
        followers: &[String],
        following: &[String],
    ) -> VaultResult<FollowerSyncResult> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::sync_usernames(&guard, account_id, followers, following)
    }

    pub fn record_snapshot_with_ids(
        &self,
        account_id: &str,
        followers: &[SyncUserEntry],
        following: &[SyncUserEntry],
    ) -> VaultResult<FollowerSyncResult> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::record_snapshot_with_ids(&guard, account_id, followers, following)
    }

    pub fn is_following_me(&self, account_id: &str, username: &str) -> VaultResult<bool> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::is_following_me(&guard, account_id, username)
    }

    pub fn non_reciprocal_followers(&self, account_id: &str) -> VaultResult<Vec<FollowerRecord>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::non_reciprocal_followers(&guard, account_id)
    }

    pub fn list_non_reciprocal_followers(
        &self,
        account_id: &str,
    ) -> VaultResult<Vec<FollowerRecord>> {
        self.non_reciprocal_followers(account_id)
    }

    pub fn non_reciprocal_targets(
        &self,
        account_id: &str,
        whitelist: &[String],
    ) -> VaultResult<Vec<UnfollowTarget>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::non_reciprocal_targets(&guard, account_id, whitelist)
    }

    pub fn lookup_follower_user_id(
        &self,
        account_id: &str,
        username: &str,
    ) -> VaultResult<Option<String>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::lookup_user_id(&guard, account_id, username)
    }

    pub fn remove_following_user(&self, account_id: &str, username: &str) -> VaultResult<bool> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.remove_following_user(account_id, username)
    }

    pub fn remove_following_user_with_id(
        &self,
        account_id: &str,
        username: &str,
        user_id: Option<&str>,
    ) -> VaultResult<bool> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::remove_following_user_with_id(&guard, account_id, username, user_id)
    }

    pub fn mark_follower_mutual(
        &self,
        account_id: &str,
        username: &str,
        user_id: Option<&str>,
    ) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::mark_follower_mutual(&guard, account_id, username, user_id)
    }

    pub fn list_unfollow_events(
        &self,
        account_id: &str,
        relationship: Option<FollowerRelationship>,
        limit: usize,
    ) -> VaultResult<Vec<UnfollowEvent>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::list_unfollow_events(&guard, account_id, relationship, limit)
    }

    pub fn followers_overview(&self, account_id: &str) -> VaultResult<FollowersOverview> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::overview(&guard, account_id)
    }

    pub fn follower_counts(&self, account_id: &str) -> VaultResult<FollowerCounts> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::follower_counts(&guard, account_id)
    }

    pub fn recent_unfollow_counts(&self, account_id: &str) -> VaultResult<(u32, u32)> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::recent_unfollow_counts(&guard, account_id)
    }

    pub fn enqueue_unfollow_targets(
        &self,
        account_id: &str,
        targets: &[UnfollowTarget],
        replace_pending: bool,
    ) -> VaultResult<usize> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::enqueue_unfollow_targets(&guard, account_id, targets, replace_pending)
    }

    pub fn list_pending_unfollow_targets(
        &self,
        account_id: &str,
        limit: Option<usize>,
    ) -> VaultResult<Vec<UnfollowTarget>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::list_pending_unfollow_targets(&guard, account_id, limit)
    }

    pub fn record_unfollow_outcome(
        &self,
        account_id: &str,
        username: &str,
        user_id: Option<&str>,
        outcome: &str,
        error: Option<&str>,
    ) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::record_unfollow_outcome(&guard, account_id, username, user_id, outcome, error)
    }

    pub fn record_target_snapshot(
        &self,
        account_id: &str,
        target_username: &str,
        target_user_id: Option<&str>,
        followers: &[SyncUserEntry],
        following: &[SyncUserEntry],
    ) -> VaultResult<followers::TargetSyncDiff> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::record_target_snapshot(
            &guard,
            account_id,
            target_username,
            target_user_id,
            followers,
            following,
        )
    }

    pub fn list_tracked_targets(
        &self,
        account_id: &str,
    ) -> VaultResult<Vec<followers::TrackedTargetSummary>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::list_tracked_targets(&guard, account_id)
    }

    pub fn list_tracked_target_events(
        &self,
        account_id: &str,
        target_username: Option<&str>,
        event_kind: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<followers::TrackedTargetEvent>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::list_tracked_target_events(&guard, account_id, target_username, event_kind, limit)
    }

    pub fn remove_tracked_target(
        &self,
        account_id: &str,
        target_username: &str,
    ) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::remove_tracked_target(&guard, account_id, target_username)
    }

    pub fn retry_failed_unfollow_queue(&self, account_id: &str) -> VaultResult<usize> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::retry_failed_unfollow_queue(&guard, account_id)
    }

    pub fn clear_unfollow_queue(&self, account_id: &str) -> VaultResult<usize> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::clear_unfollow_queue(&guard, account_id)
    }

    pub fn list_failed_unfollows(
        &self,
        account_id: &str,
        limit: usize,
    ) -> VaultResult<Vec<UnfollowQueueItem>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::list_failed_unfollows(&guard, account_id, limit)
    }

    pub fn unfollow_queue_summary(&self, account_id: &str) -> VaultResult<UnfollowQueueSummary> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::unfollow_queue_summary(&guard, account_id)
    }

    pub fn set_unfollow_cooldown(
        &self,
        account_id: &str,
        cooldown_until: Option<i64>,
        profile: Option<&str>,
        last_error: Option<&str>,
    ) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        followers::set_unfollow_cooldown(&guard, account_id, cooldown_until, profile, last_error)
    }

    // -----------------------------------------------------------------------
    // Translations & Notifications
    // -----------------------------------------------------------------------

    pub async fn translate(&self, req: &TranslationRequest) -> TranslationResult {
        self.translator.translate(req).await
    }

    pub fn notify(&self, kind: NotificationKind, title: &str, body: &str) -> DispatchOutcome {
        self.notifier.notify_simple(kind, title, body)
    }

    /// Selects the language used for privacy-masked notification text.
    pub fn set_notification_language(&self, language: crate::core::config::Language) {
        self.notifier.set_language(language);
    }
}
