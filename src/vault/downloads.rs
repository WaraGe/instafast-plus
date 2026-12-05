//! Async `reqwest` streaming media downloader with max-resolution selection,
//! custom download directory, carousel batch downloads, HD profile pic downloads,
//! Direct media & voice audio downloads, Anti-View-Once local archival, and
//! Story video + background music muxing via `ffmpeg.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::StreamExt;
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::core::config::{ProxyConfig, ProxyKind};

use super::anti_delete::{
    RecordViewOnceInput, ViewOnceCapture, get_view_once_by_capture_id,
    normalize_view_once_media_type, record_view_once_capture_ext,
};
use super::db::{VaultDb, normalize_account_id, now_unix};
use super::ffmpeg::{MuxMode, mux_story_or_fallback};
use super::{VaultError, VaultResult};

const DEFAULT_CONCURRENCY: usize = 3;
const BROWSER_CDN_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DownloadMediaType {
    #[default]
    FeedPhoto,
    FeedVideo,
    Reel,
    Story,
    Highlight,
    Igtv,
    ProfilePic,
    Carousel,
    Direct,
    Audio,
    StoryMusic,
    ViewOnce,
}

impl DownloadMediaType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeedPhoto => "feed_photo",
            Self::FeedVideo => "feed_video",
            Self::Reel => "reel",
            Self::Story => "story",
            Self::Highlight => "highlight",
            Self::Igtv => "igtv",
            Self::ProfilePic => "profile_pic",
            Self::Carousel => "carousel",
            Self::Direct => "direct",
            Self::Audio => "audio",
            Self::StoryMusic => "story_music",
            Self::ViewOnce => "view_once",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "feed_photo" | "photo" | "image" => Self::FeedPhoto,
            "feed_video" | "video" => Self::FeedVideo,
            "reel" | "reels" => Self::Reel,
            "story" | "stories" => Self::Story,
            "highlight" | "highlights" => Self::Highlight,
            "igtv" => Self::Igtv,
            "profile_pic" | "avatar" | "dp" => Self::ProfilePic,
            "carousel" => Self::Carousel,
            "direct" | "direct_media" | "dm" => Self::Direct,
            "audio" | "audio_message" | "voice" => Self::Audio,
            "story_music" | "story_audio" => Self::StoryMusic,
            "view_once" | "anti_view_once" => Self::ViewOnce,
            _ => Self::FeedPhoto,
        }
    }

    pub const fn default_extension(self) -> &'static str {
        match self {
            Self::FeedPhoto | Self::ProfilePic | Self::Carousel => "jpg",
            Self::FeedVideo
            | Self::Reel
            | Self::Story
            | Self::Highlight
            | Self::Igtv
            | Self::StoryMusic => "mp4",
            Self::Audio => "m4a",
            Self::Direct | Self::ViewOnce => "jpg",
        }
    }

    pub const fn subfolder(self) -> &'static str {
        match self {
            Self::FeedPhoto | Self::FeedVideo | Self::Carousel => "feed",
            Self::Reel => "reels",
            Self::Story | Self::StoryMusic => "stories",
            Self::Highlight => "highlights",
            Self::Igtv => "igtv",
            Self::ProfilePic => "profiles",
            Self::Direct => "direct",
            Self::Audio => "audio",
            Self::ViewOnce => "view_once",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    #[default]
    Queued,
    InProgress,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::InProgress => "in_progress",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "in_progress" | "downloading" => Self::InProgress,
            "completed" | "done" => Self::Completed,
            "failed" | "error" => Self::Failed,
            "cancelled" | "canceled" => Self::Cancelled,
            _ => Self::Queued,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaCandidate {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: i64,
    pub account_id: String,
    pub media_type: DownloadMediaType,
    pub source_url: String,
    pub local_path: String,
    pub resolution: String,
    pub status: DownloadStatus,
    pub bytes_total: u64,
    pub bytes_done: u64,
    pub username: String,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub id: i64,
    pub media_type: DownloadMediaType,
    pub status: DownloadStatus,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub local_path: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRequest {
    pub account_id: String,
    pub media_type: DownloadMediaType,
    pub source_url: String,
    #[serde(default)]
    pub fallback_url: Option<String>,
    #[serde(default)]
    pub dash_manifest: Option<String>,
    #[serde(default)]
    pub media_type_hint: Option<String>,
    pub candidate_urls: Vec<MediaCandidate>,
    pub audio_url: Option<String>,
    pub carousel_urls: Vec<String>,
    pub username: Option<String>,
    pub filename_hint: Option<String>,
    pub resolution: Option<String>,
    pub max_resolution: bool,
    pub custom_dir: Option<PathBuf>,
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
}

impl Default for DownloadRequest {
    fn default() -> Self {
        Self {
            account_id: "primary".to_string(),
            media_type: DownloadMediaType::FeedPhoto,
            source_url: String::new(),
            fallback_url: None,
            dash_manifest: None,
            media_type_hint: None,
            candidate_urls: Vec::new(),
            audio_url: None,
            carousel_urls: Vec::new(),
            username: None,
            filename_hint: None,
            resolution: None,
            max_resolution: true,
            custom_dir: None,
            proxy: None,
        }
    }
}

/// Rich archival request for Anti-View-Once disappearing photos & videos.
#[derive(Debug, Clone, Default)]
pub struct ArchiveViewOnceInput {
    pub account_id: String,
    pub capture_id: String,
    pub thread_id: String,
    pub thread_aliases: Vec<String>,
    pub sender: String,
    /// `"image"` | `"video"` (also accepts `"photo"`)
    pub media_type: String,
    /// `"once"` | `"replayable"` | `"permanent"`
    pub view_mode: Option<String>,
    pub source_url: String,
    pub fallback_url: Option<String>,
    pub dash_manifest: Option<String>,
    pub caption: String,
    pub custom_dir: Option<PathBuf>,
    pub proxy: Option<ProxyConfig>,
}

/// Outcome of archiving a View-Once capture (either freshly downloaded or deduplicated from disk).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveViewOnceResult {
    pub capture: ViewOnceCapture,
    pub download: Option<DownloadRecord>,
    pub reused_existing: bool,
}

/// Selects the highest-resolution URL from `candidates` when `prefer_max_res` is true,
/// falling back to `primary_url`. Also strips common Instagram CDN thumbnail size constraints
/// (`s150x150`, `s320x320`, `p640x640`) when upgrading to HD.
pub fn select_max_resolution_url(
    primary_url: &str,
    candidates: &[MediaCandidate],
    prefer_max_res: bool,
) -> (String, String) {
    if prefer_max_res
        && !candidates.is_empty()
        && let Some(best) = candidates
            .iter()
            .filter(|c| !c.url.trim().is_empty())
            .max_by_key(|c| u64::from(c.width) * u64::from(c.height))
    {
        let res = if best.width > 0 && best.height > 0 {
            format!("{}x{}", best.width, best.height)
        } else {
            "max".to_string()
        };
        return (best.url.trim().to_string(), res);
    }

    let cleaned = if prefer_max_res {
        upgrade_instagram_cdn_url(primary_url.trim())
    } else {
        primary_url.trim().to_string()
    };
    let res = if prefer_max_res {
        "max".to_string()
    } else {
        "default".to_string()
    };
    (cleaned, res)
}

/// Attempts to remove Instagram CDN downscaling path segments (e.g. `/s150x150/`, `/s320x320/`)
/// so profile pictures and feed photos download in full resolution.
/// Signed CDN URLs containing `oh=`, `oe=`, `_nc_ohc=`, or `efg=` are left untouched so their
/// HMAC signatures remain valid.
pub fn upgrade_instagram_cdn_url(url: &str) -> String {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return url.to_string();
    }
    let Ok(mut parsed) = Url::parse(url) else {
        return url.to_string();
    };
    if parsed
        .query_pairs()
        .any(|(k, _)| matches!(k.as_ref(), "oh" | "oe" | "_nc_ohc" | "efg" | "ccb"))
    {
        return url.to_string();
    }
    let segments: Vec<String> = parsed
        .path_segments()
        .map(|it| {
            it.filter(|seg| !is_cdn_resize_segment(seg))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    if !segments.is_empty() {
        parsed.set_path(&format!("/{}", segments.join("/")));
    }
    parsed.to_string()
}

fn is_cdn_resize_segment(seg: &str) -> bool {
    let bytes = seg.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    let prefix = bytes[0];
    if prefix != b's' && prefix != b'p' {
        return false;
    }
    let rest = &seg[1..];
    if let Some((w, h)) = rest.split_once('x') {
        !w.is_empty()
            && !h.is_empty()
            && w.chars().all(|c| c.is_ascii_digit())
            && h.chars().all(|c| c.is_ascii_digit())
    } else {
        false
    }
}

#[derive(Clone)]
pub struct DownloadManager {
    db: Arc<Mutex<VaultDb>>,
    download_dir: Arc<RwLock<PathBuf>>,
    managed_state_dir: Option<PathBuf>,
    semaphore: Arc<Semaphore>,
    active_tokens: Arc<Mutex<HashMap<i64, CancellationToken>>>,
    progress_tx: Option<async_channel::Sender<DownloadProgress>>,
    runtime_handle: Option<tokio::runtime::Handle>,
}

impl DownloadManager {
    pub fn new(
        db: Arc<Mutex<VaultDb>>,
        download_dir: PathBuf,
        concurrency: u8,
        progress_tx: Option<async_channel::Sender<DownloadProgress>>,
        managed_state_dir: Option<PathBuf>,
        runtime_handle: Option<tokio::runtime::Handle>,
    ) -> Self {
        let permits = usize::from(concurrency.max(1)).min(12);
        Self {
            db,
            download_dir: Arc::new(RwLock::new(download_dir)),
            managed_state_dir,
            semaphore: Arc::new(Semaphore::new(if permits == 0 {
                DEFAULT_CONCURRENCY
            } else {
                permits
            })),
            active_tokens: Arc::new(Mutex::new(HashMap::new())),
            progress_tx,
            runtime_handle,
        }
    }

    pub fn set_download_dir(&self, dir: PathBuf) {
        if let Ok(mut guard) = self.download_dir.write() {
            *guard = dir;
        }
    }

    pub fn download_dir(&self) -> PathBuf {
        self.download_dir
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| PathBuf::from("."))
    }

    /// Resolves the initial candidate URL from `source_url`, `candidate_urls`, `fallback_url`, or `dash_manifest`.
    fn resolve_initial_url(req: &DownloadRequest) -> (String, String, Option<String>) {
        let (primary, res) =
            select_max_resolution_url(&req.source_url, &req.candidate_urls, req.max_resolution);
        if !primary.is_empty() {
            return (primary, res, req.audio_url.clone());
        }
        if let Some(fb) = req
            .fallback_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return (fb.to_string(), res, req.audio_url.clone());
        }
        if let Some(mpd) = req
            .dash_manifest
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (dash_video, dash_audio) = extract_dash_media_urls(mpd);
            if let Some(v_url) = dash_video {
                return (
                    v_url,
                    "dash".to_string(),
                    req.audio_url.clone().or(dash_audio),
                );
            }
            if let Some(a_url) = dash_audio {
                return (a_url, "dash".to_string(), None);
            }
        }
        (String::new(), res, req.audio_url.clone())
    }

    /// Inserts a queued download row and spawns it asynchronously on Tokio.
    pub fn enqueue(&self, req: DownloadRequest) -> VaultResult<i64> {
        self.enqueue_with_policy(req, false)
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn enqueue_displayed_media(
        &self,
        account_id: &str,
        media_type: DownloadMediaType,
        source: &str,
        audio: Option<&str>,
    ) -> VaultResult<i64> {
        if !is_displayed_media_url(source) || audio.is_some_and(|url| !is_displayed_media_url(url))
        {
            return Err(VaultError::InvalidInput("invalid media CDN URL".to_owned()));
        }
        self.enqueue_with_policy(
            DownloadRequest {
                account_id: account_id.to_owned(),
                media_type,
                source_url: source.to_owned(),
                audio_url: audio.map(str::to_owned),
                max_resolution: false,
                ..DownloadRequest::default()
            },
            true,
        )
    }

    fn enqueue_with_policy(
        &self,
        mut req: DownloadRequest,
        displayed_media: bool,
    ) -> VaultResult<i64> {
        let (resolved_url, resolved_res, effective_audio) = Self::resolve_initial_url(&req);
        if resolved_url.is_empty() {
            return Err(VaultError::InvalidInput(
                "download source_url cannot be empty".to_string(),
            ));
        }
        req.audio_url = effective_audio;

        let resolution = req
            .resolution
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(resolved_res);
        let id = self.insert_queued_record(
            &req.account_id,
            req.media_type,
            &resolved_url,
            &resolution,
            req.username.as_deref().unwrap_or(""),
        )?;

        let token = CancellationToken::new();
        self.active_tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, token.clone());

        let mgr = self.clone();
        let fut = async move {
            let _ = mgr
                .execute_download(id, req, resolved_url, token, displayed_media)
                .await;
        };

        if let Some(handle) = &self.runtime_handle {
            handle.spawn(fut);
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(fut);
        } else {
            return Err(VaultError::Download(
                "no Tokio runtime available to execute download".to_string(),
            ));
        }

        Ok(id)
    }

    /// Executes a download immediately and awaits its completion, returning the final [`DownloadRecord`].
    pub async fn download_now(&self, mut req: DownloadRequest) -> VaultResult<DownloadRecord> {
        let (resolved_url, resolved_res, effective_audio) = Self::resolve_initial_url(&req);
        if resolved_url.is_empty() {
            return Err(VaultError::InvalidInput(
                "download source_url cannot be empty".to_string(),
            ));
        }
        req.audio_url = effective_audio;

        let resolution = req
            .resolution
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(resolved_res);
        let id = self.insert_queued_record(
            &req.account_id,
            req.media_type,
            &resolved_url,
            &resolution,
            req.username.as_deref().unwrap_or(""),
        )?;

        let token = CancellationToken::new();
        self.active_tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, token.clone());

        self.execute_download(id, req, resolved_url, token, false)
            .await?;
        self.get_download(id)?
            .ok_or_else(|| VaultError::NotFound(format!("download record {id} missing")))
    }

    /// Batch-downloads every slide of a Carousel post into the carousel directory.
    pub async fn download_carousel(
        &self,
        account_id: &str,
        urls: &[String],
        username: Option<&str>,
        max_resolution: bool,
        custom_dir: Option<PathBuf>,
    ) -> VaultResult<Vec<DownloadRecord>> {
        let mut results = Vec::with_capacity(urls.len());
        for (idx, url) in urls.iter().enumerate() {
            if url.trim().is_empty() {
                continue;
            }
            let req = DownloadRequest {
                account_id: account_id.to_string(),
                media_type: DownloadMediaType::Carousel,
                source_url: url.clone(),
                username: username.map(ToString::to_string),
                filename_hint: Some(format!(
                    "carousel_{}_{:02}",
                    username.unwrap_or("post"),
                    idx + 1
                )),
                max_resolution,
                custom_dir: custom_dir.clone(),
                ..Default::default()
            };
            results.push(self.download_now(req).await?);
        }
        Ok(results)
    }

    /// Downloads an HD profile picture, automatically selecting max-res candidates or stripping resize segments.
    pub async fn download_profile_pic_hd(
        &self,
        account_id: &str,
        url: &str,
        candidates: Vec<MediaCandidate>,
        username: &str,
        custom_dir: Option<PathBuf>,
    ) -> VaultResult<DownloadRecord> {
        let req = DownloadRequest {
            account_id: account_id.to_string(),
            media_type: DownloadMediaType::ProfilePic,
            source_url: url.to_string(),
            candidate_urls: candidates,
            username: Some(username.to_string()),
            filename_hint: Some(format!("profile_{}", sanitize_filename(username))),
            max_resolution: true,
            custom_dir,
            ..Default::default()
        };
        self.download_now(req).await
    }

    /// Downloads a Story video along with its background music track and muxes them via FFmpeg
    /// (with graceful fallback to unmuxed video if FFmpeg is absent).
    pub async fn download_story_with_music(
        &self,
        account_id: &str,
        video_url: &str,
        audio_url: &str,
        username: Option<&str>,
        custom_dir: Option<PathBuf>,
    ) -> VaultResult<DownloadRecord> {
        let req = DownloadRequest {
            account_id: account_id.to_string(),
            media_type: DownloadMediaType::StoryMusic,
            source_url: video_url.to_string(),
            audio_url: Some(audio_url.to_string()),
            username: username.map(ToString::to_string),
            max_resolution: true,
            custom_dir,
            ..Default::default()
        };
        self.download_now(req).await
    }

    /// Archives an Anti-View-Once photo/video locally before expiration and records it
    /// in both `downloads` and `view_once_captures`. Deduplicates against already-archived local files.
    #[allow(clippy::too_many_arguments)]
    pub async fn archive_view_once(
        &self,
        account_id: &str,
        capture_id: &str,
        thread_id: &str,
        sender: &str,
        media_type: &str,
        source_url: &str,
        caption: &str,
    ) -> VaultResult<(DownloadRecord, ViewOnceCapture)> {
        let res = self
            .archive_view_once_with_options(ArchiveViewOnceInput {
                account_id: account_id.to_string(),
                capture_id: capture_id.to_string(),
                thread_id: thread_id.to_string(),
                thread_aliases: Vec::new(),
                sender: sender.to_string(),
                media_type: media_type.to_string(),
                view_mode: None,
                source_url: source_url.to_string(),
                fallback_url: None,
                dash_manifest: None,
                caption: caption.to_string(),
                custom_dir: None,
                proxy: None,
            })
            .await?;

        let dl = res.download.unwrap_or_else(|| DownloadRecord {
            id: 0,
            account_id: res.capture.account_id.clone(),
            media_type: DownloadMediaType::ViewOnce,
            source_url: res.capture.source_url.clone(),
            local_path: res.capture.local_path.clone(),
            resolution: "cached".to_string(),
            status: DownloadStatus::Completed,
            bytes_total: std::fs::metadata(&res.capture.local_path)
                .map(|m| m.len())
                .unwrap_or(0),
            bytes_done: std::fs::metadata(&res.capture.local_path)
                .map(|m| m.len())
                .unwrap_or(0),
            username: res.capture.sender.clone(),
            error_message: None,
            created_at: res.capture.captured_at,
            completed_at: Some(res.capture.captured_at),
        });
        Ok((dl, res.capture))
    }

    /// Archives a View-Once photo or video with fallback URL, DASH MPD support, proxy routing,
    /// thread alias indexing, `view_mode` persistence, and on-disk deduplication.
    pub async fn archive_view_once_with_options(
        &self,
        input: ArchiveViewOnceInput,
    ) -> VaultResult<ArchiveViewOnceResult> {
        let capture_id = input.capture_id.trim();
        if capture_id.is_empty() {
            return Err(VaultError::InvalidInput(
                "view-once capture_id cannot be empty".to_string(),
            ));
        }

        // Deduplicate: if we already archived this capture to an existing non-empty local file, reuse it!
        let existing_reuse = {
            let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(existing) =
                get_view_once_by_capture_id(&guard, &input.account_id, capture_id)?
                && existing.has_local_file()
            {
                let merged = record_view_once_capture_ext(
                    &guard,
                    &RecordViewOnceInput {
                        account_id: input.account_id.clone(),
                        capture_id: capture_id.to_string(),
                        thread_id: input.thread_id.clone(),
                        sender: input.sender.clone(),
                        media_type: existing.media_type.clone(),
                        source_url: input.source_url.clone(),
                        local_path: existing.local_path.clone(),
                        caption: input.caption.clone(),
                        captured_at: existing.captured_at,
                    },
                    input.view_mode.as_deref(),
                    &input.thread_aliases,
                )?;
                Some(merged)
            } else {
                None
            }
        };

        if let Some(capture) = existing_reuse {
            return Ok(ArchiveViewOnceResult {
                capture,
                download: None,
                reused_existing: true,
            });
        }

        let normalized_hint = normalize_view_once_media_type(&input.media_type);
        let req = DownloadRequest {
            account_id: input.account_id.clone(),
            media_type: DownloadMediaType::ViewOnce,
            source_url: input.source_url.clone(),
            fallback_url: input.fallback_url.clone(),
            dash_manifest: input.dash_manifest.clone(),
            media_type_hint: Some(normalized_hint.to_string()),
            username: Some(input.sender.clone()),
            filename_hint: Some(format!("view_once_{}", sanitize_filename(capture_id))),
            max_resolution: false,
            custom_dir: input.custom_dir.clone(),
            proxy: input.proxy.clone(),
            ..Default::default()
        };

        let dl = self.download_now(req).await?;
        let final_media_type = if is_video_path(&dl.local_path) || normalized_hint == "video" {
            "video"
        } else {
            "image"
        };

        let capture = {
            let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
            record_view_once_capture_ext(
                &guard,
                &RecordViewOnceInput {
                    account_id: input.account_id,
                    capture_id: capture_id.to_string(),
                    thread_id: input.thread_id,
                    sender: input.sender,
                    media_type: final_media_type.to_string(),
                    source_url: if input.source_url.trim().is_empty() {
                        dl.source_url.clone()
                    } else {
                        input.source_url
                    },
                    local_path: dl.local_path.clone(),
                    caption: input.caption,
                    captured_at: now_unix(),
                },
                input.view_mode.as_deref(),
                &input.thread_aliases,
            )?
        };

        Ok(ArchiveViewOnceResult {
            capture,
            download: Some(dl),
            reused_existing: false,
        })
    }

    pub fn cancel(&self, id: i64) -> bool {
        let token = self
            .active_tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        if let Some(t) = token {
            t.cancel();
            true
        } else {
            false
        }
    }

    pub fn get_download(&self, id: i64) -> VaultResult<Option<DownloadRecord>> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        let row = guard
            .conn()
            .query_row(
                "SELECT id, account_id, media_type, source_url, local_path, resolution, status,
                        bytes_total, bytes_done, username, error_message, created_at, completed_at
                 FROM downloads
                 WHERE id = ?1",
                params![id],
                map_download_row,
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_downloads(
        &self,
        account_id: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<DownloadRecord>> {
        let limit = if limit == 0 { 200 } else { limit } as i64;
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::new();
        if let Some(acc) = account_id.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = guard.conn().prepare(
                "SELECT id, account_id, media_type, source_url, local_path, resolution, status,
                        bytes_total, bytes_done, username, error_message, created_at, completed_at
                 FROM downloads
                 WHERE account_id = ?1
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![acc, limit], map_download_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = guard.conn().prepare(
                "SELECT id, account_id, media_type, source_url, local_path, resolution, status,
                        bytes_total, bytes_done, username, error_message, created_at, completed_at
                 FROM downloads
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit], map_download_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn delete_download_record(&self, id: i64) -> VaultResult<bool> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        let n = guard
            .conn()
            .execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(n > 0)
    }

    async fn execute_download(
        &self,
        id: i64,
        req: DownloadRequest,
        resolved_url: String,
        token: CancellationToken,
        displayed_media: bool,
    ) -> VaultResult<()> {
        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|_| VaultError::Cancelled)?;

        let result = self
            .run_download_pipeline(id, &req, &resolved_url, &token, displayed_media)
            .await;

        self.active_tokens
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);

        if let Err(ref err) = result {
            let status = if matches!(err, VaultError::Cancelled) {
                DownloadStatus::Cancelled
            } else {
                DownloadStatus::Failed
            };
            let _ = self.update_download_state(
                id,
                status,
                None,
                None,
                None,
                Some(&err.to_string()),
                false,
            );
            self.emit_progress(DownloadProgress {
                id,
                media_type: req.media_type,
                status,
                bytes_done: 0,
                bytes_total: 0,
                local_path: String::new(),
                error: Some(err.to_string()),
            });
        }
        result
    }

    async fn run_download_pipeline(
        &self,
        id: i64,
        req: &DownloadRequest,
        resolved_url: &str,
        token: &CancellationToken,
        displayed_media: bool,
    ) -> VaultResult<()> {
        if token.is_cancelled() {
            return Err(VaultError::Cancelled);
        }

        let base_dir = req
            .custom_dir
            .clone()
            .unwrap_or_else(|| self.download_dir());
        let target_dir = base_dir.join(req.media_type.subfolder());
        tokio::fs::create_dir_all(&target_dir).await?;

        let stem = req
            .filename_hint
            .as_deref()
            .map(strip_known_extension)
            .map(sanitize_filename)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let user = req
                    .username
                    .as_deref()
                    .map(sanitize_filename)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "instagram".to_string());
                format!("{}_{}_{}", user, req.media_type.as_str(), id)
            });

        // Build ordered transfer candidates: primary -> fallback_url -> DASH MPD fallback.
        let mut candidates: Vec<(String, Option<String>)> = Vec::new();
        candidates.push((resolved_url.to_string(), req.audio_url.clone()));
        if let Some(fb) = req
            .fallback_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != resolved_url)
        {
            candidates.push((fb.to_string(), req.audio_url.clone()));
        }
        if let Some(mpd) = req
            .dash_manifest
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (dash_video, dash_audio) = extract_dash_media_urls(mpd);
            if let Some(v_url) = dash_video
                && !candidates.iter().any(|(u, _)| u == &v_url)
            {
                candidates.push((v_url, req.audio_url.clone().or(dash_audio)));
            }
        }

        let is_video_hint = is_video_request(req);
        let initial_ext = infer_extension_with_hints(
            None,
            req.media_type_hint.as_deref(),
            resolved_url,
            req.filename_hint.as_deref(),
            req.media_type,
        );
        let provisional_path = unique_output_path(&target_dir, &stem, &initial_ext);
        self.update_download_state(
            id,
            DownloadStatus::InProgress,
            Some(&provisional_path.to_string_lossy()),
            None,
            None,
            None,
            false,
        )?;

        let mut last_err: Option<VaultError> = None;
        let mut completed: Option<(PathBuf, u64, u64)> = None;

        for (cand_url, cand_audio) in candidates {
            if token.is_cancelled() {
                return Err(VaultError::Cancelled);
            }

            let has_audio_mux = cand_audio
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());

            if has_audio_mux {
                let tmp_video = target_dir.join(format!(".dl_v_{id}.tmp"));
                let tmp_audio = target_dir.join(format!(".dl_a_{id}.m4a"));

                match self
                    .stream_url_to_file(
                        id,
                        req.media_type,
                        &cand_url,
                        &tmp_video,
                        "video",
                        req.proxy.as_ref(),
                        token,
                        displayed_media,
                    )
                    .await
                {
                    Ok((v_done, v_total, v_ct)) => {
                        let audio_url = cand_audio.as_deref().unwrap_or_default().trim();
                        let ext = if displayed_media {
                            "mp4".to_owned()
                        } else {
                            let inferred = infer_extension_with_hints(
                                v_ct.as_deref(),
                                req.media_type_hint.as_deref().or(Some("video")),
                                &cand_url,
                                req.filename_hint.as_deref(),
                                req.media_type,
                            );
                            if matches!(inferred.as_str(), "mp4" | "mov" | "webm" | "m4v") {
                                inferred
                            } else {
                                "mp4".to_string()
                            }
                        };
                        let final_path = unique_output_path(&target_dir, &stem, &ext);

                        let audio_res = self
                            .stream_url_to_file(
                                id,
                                req.media_type,
                                audio_url,
                                &tmp_audio,
                                "audio",
                                req.proxy.as_ref(),
                                token,
                                displayed_media,
                            )
                            .await;

                        match audio_res {
                            Ok((a_done, a_total, _)) => {
                                if displayed_media {
                                    let mux = match super::ffmpeg::resolve_ffmpeg(
                                        self.managed_state_dir.as_deref(),
                                    ) {
                                        Some(binary) => {
                                            super::ffmpeg::mux_story_video_audio(
                                                &binary,
                                                &tmp_video,
                                                &tmp_audio,
                                                &final_path,
                                            )
                                            .await
                                        }
                                        None => Err(VaultError::Ffmpeg(
                                            "FFmpeg is required to combine a Story with its audio"
                                                .to_owned(),
                                        )),
                                    };
                                    let _ = tokio::fs::remove_file(&tmp_video).await;
                                    let _ = tokio::fs::remove_file(&tmp_audio).await;
                                    mux?;
                                } else {
                                    let mode = mux_story_or_fallback(
                                        self.managed_state_dir.as_deref(),
                                        &tmp_video,
                                        &tmp_audio,
                                        &final_path,
                                    )
                                    .await?;
                                    let _ = tokio::fs::remove_file(&tmp_video).await;
                                    if mode == MuxMode::FallbackUnmuxed {
                                        let sidecar_audio = final_path.with_extension("m4a");
                                        let _ = tokio::fs::rename(&tmp_audio, &sidecar_audio).await;
                                    } else {
                                        let _ = tokio::fs::remove_file(&tmp_audio).await;
                                    }
                                }
                                let final_size = tokio::fs::metadata(&final_path)
                                    .await
                                    .map(|m| m.len())
                                    .unwrap_or(v_done + a_done);
                                completed = Some((
                                    final_path,
                                    final_size,
                                    v_total.saturating_add(a_total).max(final_size),
                                ));
                                break;
                            }
                            Err(err) if displayed_media || matches!(err, VaultError::Cancelled) => {
                                let _ = tokio::fs::remove_file(&tmp_video).await;
                                let _ = tokio::fs::remove_file(&tmp_audio).await;
                                return Err(err);
                            }
                            Err(err) => {
                                log::warn!(
                                    "audio track download failed ({err}); saving video only"
                                );
                                tokio::fs::rename(&tmp_video, &final_path).await?;
                                let _ = tokio::fs::remove_file(&tmp_audio).await;
                                completed = Some((final_path, v_done, v_total));
                                break;
                            }
                        }
                    }
                    Err(VaultError::Cancelled) => {
                        let _ = tokio::fs::remove_file(&tmp_video).await;
                        let _ = tokio::fs::remove_file(&tmp_audio).await;
                        return Err(VaultError::Cancelled);
                    }
                    Err(err) => {
                        let _ = tokio::fs::remove_file(&tmp_video).await;
                        let _ = tokio::fs::remove_file(&tmp_audio).await;
                        last_err = Some(err);
                    }
                }
            } else {
                let tmp_file = target_dir.join(format!(".dl_tmp_{id}.part"));
                let dest_hint = if is_video_hint {
                    "video"
                } else if req.media_type == DownloadMediaType::Audio {
                    "audio"
                } else {
                    "image"
                };

                match self
                    .stream_url_to_file(
                        id,
                        req.media_type,
                        &cand_url,
                        &tmp_file,
                        dest_hint,
                        req.proxy.as_ref(),
                        token,
                        displayed_media,
                    )
                    .await
                {
                    Ok((bytes_done, bytes_total, detected_ct)) => {
                        let final_ext = infer_extension_with_hints(
                            detected_ct.as_deref(),
                            req.media_type_hint.as_deref(),
                            &cand_url,
                            req.filename_hint.as_deref(),
                            req.media_type,
                        );
                        let final_path = unique_output_path(&target_dir, &stem, &final_ext);
                        tokio::fs::rename(&tmp_file, &final_path).await?;
                        completed = Some((final_path, bytes_done, bytes_total));
                        break;
                    }
                    Err(VaultError::Cancelled) => {
                        let _ = tokio::fs::remove_file(&tmp_file).await;
                        return Err(VaultError::Cancelled);
                    }
                    Err(err) => {
                        let _ = tokio::fs::remove_file(&tmp_file).await;
                        last_err = Some(err);
                    }
                }
            }
        }

        let Some((final_path, bytes_done, bytes_total)) = completed else {
            return Err(last_err.unwrap_or_else(|| {
                VaultError::Download("all media download candidates failed".to_string())
            }));
        };

        let local_path_str = final_path.to_string_lossy().to_string();
        self.update_download_state(
            id,
            DownloadStatus::Completed,
            Some(&local_path_str),
            Some(bytes_total.max(bytes_done)),
            Some(bytes_done),
            None,
            true,
        )?;

        self.emit_progress(DownloadProgress {
            id,
            media_type: req.media_type,
            status: DownloadStatus::Completed,
            bytes_done,
            bytes_total: bytes_total.max(bytes_done),
            local_path: local_path_str,
            error: None,
        });

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_url_to_file(
        &self,
        id: i64,
        media_type: DownloadMediaType,
        url: &str,
        dest: &Path,
        sec_fetch_dest: &str,
        proxy: Option<&ProxyConfig>,
        token: &CancellationToken,
        displayed_media: bool,
    ) -> VaultResult<(u64, u64, Option<String>)> {
        const MAX_DISPLAYED_MEDIA: u64 = 250 * 1024 * 1024;
        if displayed_media && !is_displayed_media_url(url) {
            return Err(VaultError::InvalidInput("invalid media CDN URL".to_owned()));
        }

        if let Some(local_src) = url.strip_prefix("file://") {
            let bytes = tokio::fs::read(local_src).await?;
            tokio::fs::write(dest, &bytes).await?;
            let len = bytes.len() as u64;
            return Ok((len, len, None));
        }

        if let Some(data_payload) = url.strip_prefix("data:") {
            let mime = data_url_mime_type(data_payload);
            let bytes = decode_data_url(data_payload)?;
            tokio::fs::write(dest, &bytes).await?;
            let len = bytes.len() as u64;
            return Ok((len, len, mime));
        }

        let client = build_cdn_client(proxy, displayed_media)?;

        // Intentionally omit `Referer` (Meta CDN rejects or breaks redirects when Referer is set).
        let resp = client
            .get(url)
            .header(reqwest::header::USER_AGENT, BROWSER_CDN_USER_AGENT)
            .header(reqwest::header::ACCEPT, "*/*")
            .header("Sec-Fetch-Mode", "no-cors")
            .header("Sec-Fetch-Site", "cross-site")
            .header("Sec-Fetch-Dest", sec_fetch_dest)
            .send()
            .await?
            .error_for_status()?;

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let total = resp.content_length().unwrap_or(0);

        if displayed_media {
            let mime = content_type
                .as_deref()
                .unwrap_or("")
                .split(';')
                .next()
                .unwrap_or("");
            if !resp.status().is_success()
                || !matches!(
                    mime,
                    "image/jpeg"
                        | "image/png"
                        | "image/webp"
                        | "image/avif"
                        | "video/mp4"
                        | "video/webm"
                        | "audio/mpeg"
                        | "audio/mp4"
                        | "audio/aac"
                )
                || total > MAX_DISPLAYED_MEDIA
            {
                return Err(VaultError::Download("unexpected media response".to_owned()));
            }
        }
        let mut file = tokio::fs::File::create(dest).await?;
        let mut stream = resp.bytes_stream();
        let mut done: u64 = 0;
        // Throttle per-chunk progress events: without this, every 8-64 KB network
        // chunk fans out into a UI refresh (SQL query + full widget rebuild on the
        // GTK main thread), stalling the loop long enough for WebKit's IPC watchdog
        // (`crashAfter10Seconds`) to abort the web process. See PR discussion.
        const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(300);
        const PROGRESS_MIN_DELTA: u64 = 1024 * 1024;
        let mut last_emit_at = Instant::now();
        let mut last_emit_done: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            if token.is_cancelled() {
                let _ = tokio::fs::remove_file(dest).await;
                return Err(VaultError::Cancelled);
            }
            let chunk = chunk_res?;
            done = done.saturating_add(chunk.len() as u64);
            if displayed_media && done > MAX_DISPLAYED_MEDIA {
                return Err(VaultError::Download(
                    "media exceeds the download limit".to_owned(),
                ));
            }
            file.write_all(&chunk).await?;

            if last_emit_at.elapsed() >= PROGRESS_MIN_INTERVAL
                || done.saturating_sub(last_emit_done) >= PROGRESS_MIN_DELTA
            {
                last_emit_at = Instant::now();
                last_emit_done = done;
                self.emit_progress(DownloadProgress {
                    id,
                    media_type,
                    status: DownloadStatus::InProgress,
                    bytes_done: done,
                    bytes_total: total.max(done),
                    local_path: dest.to_string_lossy().to_string(),
                    error: None,
                });
            }
        }
        file.flush().await?;
        Ok((done, total.max(done), content_type))
    }

    fn insert_queued_record(
        &self,
        account_id: &str,
        media_type: DownloadMediaType,
        source_url: &str,
        resolution: &str,
        username: &str,
    ) -> VaultResult<i64> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.conn().execute(
            "INSERT INTO downloads (
                 account_id, media_type, source_url, local_path, resolution, status,
                 bytes_total, bytes_done, username, created_at
             ) VALUES (?1, ?2, ?3, '', ?4, 'queued', 0, 0, ?5, ?6)",
            params![
                normalize_account_id(account_id),
                media_type.as_str(),
                source_url,
                resolution,
                username.trim(),
                now_unix(),
            ],
        )?;
        Ok(guard.conn().last_insert_rowid())
    }

    #[allow(clippy::too_many_arguments)]
    fn update_download_state(
        &self,
        id: i64,
        status: DownloadStatus,
        local_path: Option<&str>,
        bytes_total: Option<u64>,
        bytes_done: Option<u64>,
        error_message: Option<&str>,
        mark_completed: bool,
    ) -> VaultResult<()> {
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        let completed_at = if mark_completed {
            Some(now_unix())
        } else {
            None
        };
        guard.conn().execute(
            "UPDATE downloads SET
                 status = ?2,
                 local_path = COALESCE(?3, local_path),
                 bytes_total = COALESCE(?4, bytes_total),
                 bytes_done = COALESCE(?5, bytes_done),
                 error_message = COALESCE(?6, error_message),
                 completed_at = COALESCE(?7, completed_at)
             WHERE id = ?1",
            params![
                id,
                status.as_str(),
                local_path,
                bytes_total.map(|v| v as i64),
                bytes_done.map(|v| v as i64),
                error_message,
                completed_at,
            ],
        )?;
        Ok(())
    }

    fn emit_progress(&self, progress: DownloadProgress) {
        if let Some(tx) = &self.progress_tx {
            let _ = tx.try_send(progress);
        }
    }
}

pub(crate) fn is_displayed_media_url(raw: &str) -> bool {
    raw.len() <= 8192
        && url::Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none()
                && url.host_str().is_some_and(|host| {
                    host.ends_with(".cdninstagram.com") || host.ends_with(".fbcdn.net")
                })
        })
}

fn build_cdn_client(
    proxy: Option<&ProxyConfig>,
    displayed_media: bool,
) -> VaultResult<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .redirect(if displayed_media {
            reqwest::redirect::Policy::none()
        } else {
            reqwest::redirect::Policy::limited(10)
        });

    if let Some(p) = proxy {
        match p.kind {
            ProxyKind::Direct => {
                builder = builder.no_proxy();
            }
            ProxyKind::Http | ProxyKind::Https | ProxyKind::Socks5 => {
                if let Some(uri) = p.to_uri() {
                    builder = builder.proxy(reqwest::Proxy::all(&uri)?);
                }
            }
            ProxyKind::System => {}
        }
    }

    Ok(builder.build()?)
}

fn is_video_request(req: &DownloadRequest) -> bool {
    if let Some(hint) = req.media_type_hint.as_deref()
        && matches!(
            hint.trim().to_ascii_lowercase().as_str(),
            "video" | "feed_video" | "reel" | "video/mp4" | "video/webm"
        )
    {
        return true;
    }
    matches!(
        req.media_type,
        DownloadMediaType::FeedVideo
            | DownloadMediaType::Reel
            | DownloadMediaType::Igtv
            | DownloadMediaType::StoryMusic
    ) || req
        .dash_manifest
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
}

fn is_video_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".mp4")
        || lower.ends_with(".webm")
        || lower.ends_with(".mov")
        || lower.ends_with(".m4v")
}

fn data_url_mime_type(payload: &str) -> Option<String> {
    let (meta, _) = payload.split_once(',')?;
    let mime = meta.split(';').next()?.trim();
    if mime.is_empty() {
        None
    } else {
        Some(mime.to_ascii_lowercase())
    }
}

fn decode_data_url(payload: &str) -> VaultResult<Vec<u8>> {
    let Some((meta, data)) = payload.split_once(',') else {
        return Err(VaultError::Download("malformed data: URL".to_string()));
    };
    if meta.ends_with(";base64") {
        base64::engine::general_purpose::STANDARD
            .decode(data.trim())
            .map_err(|e| VaultError::Download(format!("invalid base64 data URL: {e}")))
    } else {
        Ok(data.as_bytes().to_vec())
    }
}

fn is_known_media_extension(ext: &str) -> bool {
    matches!(
        ext,
        "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "avif"
            | "svg"
            | "gif"
            | "mp4"
            | "webm"
            | "mov"
            | "m4v"
            | "m4a"
            | "mp3"
            | "ogg"
            | "aac"
    )
}

fn extension_from_content_type(content_type: &str) -> Option<&'static str> {
    let mime = content_type
        .split(';')
        .next()
        .map(str::trim)
        .unwrap_or("")
        .to_ascii_lowercase();
    match mime.as_str() {
        "video/mp4" | "video/m4v" => Some("mp4"),
        "video/webm" => Some("webm"),
        "video/quicktime" => Some("mov"),
        "image/webp" => Some("webp"),
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/avif" => Some("avif"),
        "image/svg+xml" => Some("svg"),
        "image/gif" => Some("gif"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/ogg" | "audio/opus" => Some("ogg"),
        "audio/aac" => Some("aac"),
        _ => None,
    }
}

fn extension_from_media_hint(hint: &str) -> Option<&'static str> {
    match hint.trim().to_ascii_lowercase().as_str() {
        "video" | "feed_video" | "reel" | "igtv" | "video/mp4" | "mp4" => Some("mp4"),
        "image" | "photo" | "feed_photo" | "image/jpeg" | "jpg" => Some("jpg"),
        "webp" | "image/webp" => Some("webp"),
        "png" | "image/png" => Some("png"),
        "audio" | "voice" | "audio_message" | "audio/mp4" | "m4a" => Some("m4a"),
        _ => None,
    }
}

fn extension_from_url_path(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let ext = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .and_then(|seg| seg.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())?;
    is_known_media_extension(&ext).then_some(ext)
}

fn extension_from_filename_hint(hint: &str) -> Option<String> {
    let trimmed = hint.trim();
    let (_, raw_ext) = trimmed.rsplit_once('.')?;
    let ext = raw_ext.trim().to_ascii_lowercase();
    is_known_media_extension(&ext).then_some(ext)
}

fn strip_known_extension(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((stem, ext)) = trimmed.rsplit_once('.')
        && !stem.is_empty()
        && is_known_media_extension(&ext.to_ascii_lowercase())
    {
        return stem;
    }
    trimmed
}

/// Infers the target file extension with strict priority:
/// 1. HTTP `Content-Type` header (or `data:` MIME type)
/// 2. Explicit `media_type_hint` (`"video"` -> `mp4`, `"image"` -> `jpg`, etc.)
/// 3. URL path extension
/// 4. `filename_hint` extension
/// 5. `DownloadMediaType` category default
pub fn infer_extension_with_hints(
    content_type: Option<&str>,
    media_type_hint: Option<&str>,
    url: &str,
    filename_hint: Option<&str>,
    media_type: DownloadMediaType,
) -> String {
    if let Some(ct) = content_type
        && let Some(ext) = extension_from_content_type(ct)
    {
        return ext.to_string();
    }
    if let Some(hint) = media_type_hint
        && let Some(ext) = extension_from_media_hint(hint)
    {
        return ext.to_string();
    }
    if let Some(ext) = extension_from_url_path(url) {
        return ext;
    }
    if let Some(fname) = filename_hint
        && let Some(ext) = extension_from_filename_hint(fname)
    {
        return ext;
    }
    media_type.default_extension().to_string()
}

/// Extracts the best video `<BaseURL>` and optional audio `<BaseURL>` from Instagram DASH MPD XML,
/// unescaping XML entities (`&amp;`, etc.). Prefers widely compatible H.264/VP9 streams over AV1/HEVC
/// when both are available, while falling back to AV1/HEVC if no other video track exists.
pub fn extract_dash_media_urls(mpd_xml: &str) -> (Option<String>, Option<String>) {
    let trimmed = mpd_xml.trim();
    if trimmed.is_empty() {
        return (None, None);
    }

    let Ok(adapt_re) = Regex::new(r"(?is)<AdaptationSet\b([^>]*)>(.*?)</AdaptationSet>") else {
        return (None, None);
    };
    let Ok(rep_re) = Regex::new(r"(?is)<Representation\b([^>]*)>(.*?)</Representation>") else {
        return (None, None);
    };
    let Ok(base_re) = Regex::new(r"(?is)<BaseURL\b[^>]*>(.*?)</BaseURL>") else {
        return (None, None);
    };

    #[derive(Clone)]
    struct VideoCand {
        url: String,
        compatible: bool,
        pixels: u64,
        bandwidth: u64,
    }
    #[derive(Clone)]
    struct AudioCand {
        url: String,
        bandwidth: u64,
    }

    let mut videos: Vec<VideoCand> = Vec::new();
    let mut audios: Vec<AudioCand> = Vec::new();

    for adapt_cap in adapt_re.captures_iter(trimmed) {
        let adapt_attrs = adapt_cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let adapt_body = adapt_cap.get(2).map(|m| m.as_str()).unwrap_or("");

        let adapt_kind = classify_dash_track(adapt_attrs, "");
        let mut saw_rep = false;

        for rep_cap in rep_re.captures_iter(adapt_body) {
            saw_rep = true;
            let rep_attrs = rep_cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let rep_body = rep_cap.get(2).map(|m| m.as_str()).unwrap_or("");
            let Some(url_cap) = base_re.captures(rep_body) else {
                continue;
            };
            let url =
                unescape_xml_entities(url_cap.get(1).map(|m| m.as_str()).unwrap_or("").trim());
            if url.is_empty() {
                continue;
            }
            let kind = adapt_kind.or_else(|| classify_dash_track(rep_attrs, &url));
            let bandwidth = parse_xml_u64_attr(rep_attrs, "bandwidth").unwrap_or(0);
            let width = parse_xml_u64_attr(rep_attrs, "width").unwrap_or(0);
            let height = parse_xml_u64_attr(rep_attrs, "height").unwrap_or(0);
            let codecs = parse_xml_str_attr(rep_attrs, "codecs")
                .unwrap_or_default()
                .to_ascii_lowercase();

            match kind {
                Some("audio") => audios.push(AudioCand { url, bandwidth }),
                _ => {
                    let incompatible = codecs.starts_with("av01")
                        || codecs.starts_with("hev1")
                        || codecs.starts_with("hvc1");
                    videos.push(VideoCand {
                        url,
                        compatible: !incompatible,
                        pixels: width.saturating_mul(height),
                        bandwidth,
                    });
                }
            }
        }

        if !saw_rep && let Some(url_cap) = base_re.captures(adapt_body) {
            let url =
                unescape_xml_entities(url_cap.get(1).map(|m| m.as_str()).unwrap_or("").trim());
            if !url.is_empty() {
                match adapt_kind.or_else(|| classify_dash_track("", &url)) {
                    Some("audio") => audios.push(AudioCand { url, bandwidth: 0 }),
                    _ => videos.push(VideoCand {
                        url,
                        compatible: true,
                        pixels: 0,
                        bandwidth: 0,
                    }),
                }
            }
        }
    }

    // Fallback when MPD omits AdaptationSet wrappers
    if videos.is_empty() && audios.is_empty() {
        for url_cap in base_re.captures_iter(trimmed) {
            let url =
                unescape_xml_entities(url_cap.get(1).map(|m| m.as_str()).unwrap_or("").trim());
            if url.is_empty() {
                continue;
            }
            if classify_dash_track("", &url) == Some("audio") {
                audios.push(AudioCand { url, bandwidth: 0 });
            } else {
                videos.push(VideoCand {
                    url,
                    compatible: true,
                    pixels: 0,
                    bandwidth: 0,
                });
            }
        }
    }

    let best_video = videos
        .into_iter()
        .max_by_key(|c| (c.compatible, c.pixels, c.bandwidth))
        .map(|c| c.url);
    let best_audio = audios
        .into_iter()
        .max_by_key(|c| c.bandwidth)
        .map(|c| c.url);

    (best_video, best_audio)
}

fn classify_dash_track(attrs: &str, url: &str) -> Option<&'static str> {
    let lower_attrs = attrs.to_ascii_lowercase();
    if lower_attrs.contains("contenttype=\"audio\"")
        || lower_attrs.contains("contenttype='audio'")
        || lower_attrs.contains("mimetype=\"audio/")
        || lower_attrs.contains("mimetype='audio/")
        || lower_attrs.contains("audiosamplingrate=")
        || lower_attrs.contains("codecs=\"mp4a")
        || lower_attrs.contains("codecs=\"opus")
    {
        return Some("audio");
    }
    if lower_attrs.contains("contenttype=\"video\"")
        || lower_attrs.contains("contenttype='video'")
        || lower_attrs.contains("mimetype=\"video/")
        || lower_attrs.contains("mimetype='video/")
        || lower_attrs.contains("width=")
        || lower_attrs.contains("codecs=\"avc")
        || lower_attrs.contains("codecs=\"vp9")
        || lower_attrs.contains("codecs=\"av01")
        || lower_attrs.contains("codecs=\"hev1")
        || lower_attrs.contains("codecs=\"hvc1")
    {
        return Some("video");
    }
    let lower_url = url.to_ascii_lowercase();
    if lower_url.contains("audio") || lower_url.contains(".m4a") {
        return Some("audio");
    }
    None
}

fn parse_xml_str_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let lower = attrs.to_ascii_lowercase();
    let needle_dq = format!("{}=\"", name.to_ascii_lowercase());
    if let Some(pos) = lower.find(&needle_dq) {
        let start = pos + needle_dq.len();
        let rest = &attrs[start..];
        let end = rest.find('"')?;
        return Some(&rest[..end]);
    }
    let needle_sq = format!("{}='", name.to_ascii_lowercase());
    if let Some(pos) = lower.find(&needle_sq) {
        let start = pos + needle_sq.len();
        let rest = &attrs[start..];
        let end = rest.find('\'')?;
        return Some(&rest[..end]);
    }
    None
}

fn parse_xml_u64_attr(attrs: &str, name: &str) -> Option<u64> {
    parse_xml_str_attr(attrs, name)?.trim().parse::<u64>().ok()
}

fn unescape_xml_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&#x26;", "&")
        .replace("&#X26;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn sanitize_filename(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('@')
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}

fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = dir.join(format!("{stem}.{ext}"));
    if !candidate.exists() {
        return candidate;
    }
    for idx in 1..10_000 {
        let next = dir.join(format!("{stem}_{idx}.{ext}"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}_{}.{ext}", uuid::Uuid::new_v4().simple()))
}

fn map_download_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let mt_raw: String = row.get(2)?;
    let st_raw: String = row.get(6)?;
    let bytes_total: i64 = row.get(7)?;
    let bytes_done: i64 = row.get(8)?;
    Ok(DownloadRecord {
        id: row.get(0)?,
        account_id: row.get(1)?,
        media_type: DownloadMediaType::from_str_lossy(&mt_raw),
        source_url: row.get(3)?,
        local_path: row.get(4)?,
        resolution: row.get(5)?,
        status: DownloadStatus::from_str_lossy(&st_raw),
        bytes_total: bytes_total.max(0) as u64,
        bytes_done: bytes_done.max(0) as u64,
        username: row.get(9)?,
        error_message: row.get(10)?,
        created_at: row.get(11)?,
        completed_at: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[test]
    fn max_resolution_selection_picks_largest_candidate_and_upgrades_cdn_url() {
        let candidates = vec![
            MediaCandidate {
                url: "https://cdn.example/small.jpg".to_string(),
                width: 320,
                height: 320,
            },
            MediaCandidate {
                url: "https://cdn.example/hd.jpg".to_string(),
                width: 1080,
                height: 1350,
            },
        ];
        let (url, res) =
            select_max_resolution_url("https://cdn.example/fallback.jpg", &candidates, true);
        assert_eq!(url, "https://cdn.example/hd.jpg");
        assert_eq!(res, "1080x1350");

        let upgraded = upgrade_instagram_cdn_url(
            "https://scontent.cdninstagram.com/v/t51.2885-19/s150x150/avatar.jpg",
        );
        assert_eq!(
            upgraded,
            "https://scontent.cdninstagram.com/v/t51.2885-19/avatar.jpg"
        );

        // Signed CDN URLs must NOT be modified
        let signed =
            "https://scontent.cdninstagram.com/v/t51/p640x640/photo.jpg?oh=abc123&oe=67890";
        assert_eq!(upgrade_instagram_cdn_url(signed), signed);
    }

    #[test]
    fn infer_extension_prioritizes_content_type_then_hint_then_url_then_filename() {
        // Content-Type overrides everything (e.g. ViewOnce video with extensionless URL)
        assert_eq!(
            infer_extension_with_hints(
                Some("video/mp4; charset=binary"),
                Some("image"),
                "https://video.cdninstagram.com/o1/v/t2/f2/m86/abc123?efg=xyz",
                Some("vo_1.jpg"),
                DownloadMediaType::ViewOnce,
            ),
            "mp4"
        );
        assert_eq!(
            infer_extension_with_hints(
                Some("image/webp"),
                Some("image"),
                "https://scontent.cdninstagram.com/photo",
                None,
                DownloadMediaType::ViewOnce,
            ),
            "webp"
        );
        assert_eq!(
            infer_extension_with_hints(
                Some("image/avif"),
                None,
                "https://scontent.cdninstagram.com/photo",
                None,
                DownloadMediaType::ViewOnce,
            ),
            "avif"
        );
        // media_type_hint prevents ViewOnce video from ever falling back to .jpg
        assert_eq!(
            infer_extension_with_hints(
                Some("application/octet-stream"),
                Some("video"),
                "https://video.cdninstagram.com/o1/v/t2/f2/m86/abc123?efg=xyz",
                None,
                DownloadMediaType::ViewOnce,
            ),
            "mp4"
        );
        // URL path extension
        assert_eq!(
            infer_extension_with_hints(
                None,
                None,
                "https://video.cdninstagram.com/clip.mp4?oe=123",
                None,
                DownloadMediaType::ViewOnce,
            ),
            "mp4"
        );
        // filename_hint extension before category default
        assert_eq!(
            infer_extension_with_hints(
                None,
                None,
                "https://video.cdninstagram.com/raw",
                Some("clip_1.mp4"),
                DownloadMediaType::ViewOnce,
            ),
            "mp4"
        );
    }

    #[test]
    fn extract_dash_media_urls_parses_instagram_mpd_and_unescapes_entities() {
        let mpd = r#"<?xml version="1.0" encoding="UTF-8"?>
<MPD>
  <Period>
    <AdaptationSet contentType="video" mimeType="video/mp4">
      <Representation id="1" width="720" height="1280" bandwidth="1800000" codecs="av01.0.08M.08">
        <BaseURL>https://video.xx.fbcdn.net/av1.mp4?a=1&amp;b=2</BaseURL>
      </Representation>
      <Representation id="2" width="720" height="1280" bandwidth="1500000" codecs="avc1.64001f">
        <BaseURL>https://video.xx.fbcdn.net/h264_hd.mp4?oh=111&amp;oe=222</BaseURL>
      </Representation>
      <Representation id="3" width="360" height="640" bandwidth="500000" codecs="avc1.42001e">
        <BaseURL>https://video.xx.fbcdn.net/h264_sd.mp4?oh=333&amp;oe=444</BaseURL>
      </Representation>
    </AdaptationSet>
    <AdaptationSet contentType="audio" mimeType="audio/mp4">
      <Representation id="a1" bandwidth="64000" codecs="mp4a.40.2">
        <BaseURL>https://video.xx.fbcdn.net/audio_low.m4a?a=1&amp;b=2</BaseURL>
      </Representation>
      <Representation id="a2" bandwidth="128000" codecs="mp4a.40.2">
        <BaseURL>https://video.xx.fbcdn.net/audio_hi.m4a?oh=555&amp;oe=666</BaseURL>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;

        let (video, audio) = extract_dash_media_urls(mpd);
        assert_eq!(
            video.as_deref(),
            Some("https://video.xx.fbcdn.net/h264_hd.mp4?oh=111&oe=222")
        );
        assert_eq!(
            audio.as_deref(),
            Some("https://video.xx.fbcdn.net/audio_hi.m4a?oh=555&oe=666")
        );
    }

    #[tokio::test]
    async fn download_now_carousel_and_view_once_work_offline_via_data_urls() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Arc::new(Mutex::new(
            VaultDb::open(tmp.path().join("vault.db"), &[0x66u8; 32]).unwrap(),
        ));
        let dl_dir = tmp.path().join("downloads");
        let mgr = DownloadManager::new(db, dl_dir.clone(), 2, None, None, None);

        let data_url = "data:image/jpeg;base64,aGVsbG8taW5zdGFmYXN0";
        let records = mgr
            .download_carousel(
                "primary",
                &[data_url.to_string(), data_url.to_string()],
                Some("@maria"),
                true,
                None,
            )
            .await
            .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].status, DownloadStatus::Completed);
        assert!(Path::new(&records[0].local_path).is_file());

        let (dl, vo) = mgr
            .archive_view_once(
                "primary", "vo_99", "thread_1", "@joao", "photo", data_url, "Segredo",
            )
            .await
            .unwrap();
        assert_eq!(dl.media_type, DownloadMediaType::ViewOnce);
        assert_eq!(vo.local_path, dl.local_path);
        assert!(Path::new(&vo.local_path).is_file());

        // Second archive with same capture_id deduplicates against existing local file
        let reused = mgr
            .archive_view_once_with_options(ArchiveViewOnceInput {
                account_id: "primary".to_string(),
                capture_id: "vo_99".to_string(),
                thread_id: "thread_1".to_string(),
                thread_aliases: vec!["340282366841710300949128115000000000000".to_string()],
                sender: "@joao".to_string(),
                media_type: "image".to_string(),
                view_mode: Some("replayable".to_string()),
                source_url: "http://127.0.0.1:1/should-not-be-fetched".to_string(),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(reused.reused_existing);
        assert_eq!(reused.capture.local_path, vo.local_path);
        assert_eq!(reused.capture.view_mode, "replayable");
        assert!(
            reused
                .capture
                .thread_aliases
                .contains(&"340282366841710300949128115000000000000".to_string())
        );
    }

    #[tokio::test]
    async fn view_once_cdn_download_omits_referer_uses_content_type_and_fallback_url() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let captured_headers = Arc::new(Mutex::new(Vec::<String>::new()));
        let headers_srv = Arc::clone(&captured_headers);

        let srv = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut raw = Vec::new();
                let mut buf = [0u8; 1024];
                loop {
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if raw.windows(4).any(|w| w == b"\r\n\r\n") || raw.len() >= 16_384 {
                        break;
                    }
                }
                let req_str = String::from_utf8_lossy(&raw).to_string();
                headers_srv.lock().unwrap().push(req_str.clone());

                if req_str.starts_with("GET /primary") {
                    let resp =
                        "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = sock.write_all(resp.as_bytes()).await;
                } else {
                    let body = b"FAKE_MP4_BYTES_12345";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.write_all(body).await;
                }
            }
        });

        let tmp = tempfile::tempdir().unwrap();
        let db = Arc::new(Mutex::new(
            VaultDb::open(tmp.path().join("vault.db"), &[0x77u8; 32]).unwrap(),
        ));
        let mgr = DownloadManager::new(db, tmp.path().join("downloads"), 2, None, None, None);

        let outcome = mgr
            .archive_view_once_with_options(ArchiveViewOnceInput {
                account_id: "primary".to_string(),
                capture_id: "mid.$vo_vid_1".to_string(),
                thread_id: "17840000000000001".to_string(),
                thread_aliases: vec!["340282366841710300949128115000000000000".to_string()],
                sender: "alice".to_string(),
                media_type: "video".to_string(),
                view_mode: Some("once".to_string()),
                source_url: format!("http://{addr}/primary?oe=123"),
                fallback_url: Some(format!("http://{addr}/fallback?oe=456")),
                ..Default::default()
            })
            .await
            .unwrap();

        let _ = srv.await;

        assert!(!outcome.reused_existing);
        assert!(
            outcome.capture.local_path.ends_with(".mp4"),
            "expected .mp4 extension, got {}",
            outcome.capture.local_path
        );
        assert_eq!(outcome.capture.media_type, "video");
        assert_eq!(
            std::fs::read(&outcome.capture.local_path).unwrap(),
            b"FAKE_MP4_BYTES_12345"
        );

        let reqs = captured_headers.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        for raw in reqs.iter() {
            let lower = raw.to_ascii_lowercase();
            assert!(
                !lower.contains("\r\nreferer:"),
                "Referer must be omitted: {raw}"
            );
            assert!(lower.contains("sec-fetch-mode: no-cors"));
            assert!(lower.contains("sec-fetch-site: cross-site"));
            assert!(lower.contains("sec-fetch-dest: video"));
            assert!(lower.contains("mozilla/5.0"));
        }
    }
}
