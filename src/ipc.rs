//! Typed IPC bridge between WebKitGTK JavaScript and Rust (`JsEvent` / `RustCommand`),
//! plus internal GTK4 UI navigation and action bus types (`UiAction`, `NavSection`, `DrawerKind`, `HudCounters`).

use crate::core::config::AppConfig;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// User entry reported during Instagram followers/following sync, preserving numeric `pk`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncUserEntry {
    pub username: String,
    #[serde(default)]
    pub user_id: Option<String>,
}

/// Target account passed to the WebView unfollow runner with optional cached numeric `pk`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UnfollowTarget {
    pub username: String,
    #[serde(default)]
    pub user_id: Option<String>,
}

/// Pacing profile for automated non-reciprocal unfollow runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnfollowSpeedProfile {
    Safe,
    #[default]
    Balanced,
    Turbo,
    Risky,
}

impl UnfollowSpeedProfile {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Balanced => "balanced",
            Self::Turbo => "turbo",
            Self::Risky => "risky",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "safe" | "seguro" | "slow" | "lento" => Self::Safe,
            "turbo" | "fast" | "rapido" | "rápido" => Self::Turbo,
            "risky" | "arriscado" | "sem_limite" | "nolimit" => Self::Risky,
            _ => Self::Balanced,
        }
    }

    /// Returns `(delay_min_ms, delay_max_ms, burst_size, burst_pause_min_secs, burst_pause_max_secs, hourly_cap, daily_cap)`.
    pub const fn pacing_params(self) -> (u32, u32, u32, u32, u32, u32, u32) {
        match self {
            Self::Safe => (10_000, 20_000, 12, 900, 1_200, 25, 100),
            Self::Balanced => (3_000, 7_000, 18, 300, 600, 45, 150),
            Self::Turbo => (1_500, 3_500, 20, 25, 45, 80, 200),
            Self::Risky => (250, 750, 0, 0, 0, 0, 0),
        }
    }

    /// Coarse whole-second `(delay_min_secs, delay_max_secs)` fallback matching `pacing_params()`.
    pub const fn delay_secs_range(self) -> (u32, u32) {
        match self {
            Self::Safe => (10, 20),
            Self::Balanced => (3, 7),
            Self::Turbo => (2, 4),
            Self::Risky => (0, 1),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IgSearchProfile {
    pub username: String,
    #[serde(default)]
    pub full_name: String,
    #[serde(default)]
    pub is_verified: bool,
    #[serde(default)]
    pub profile_pic_url: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
}

/// Nonce-authenticated wrapper sent from JS via
/// `window.webkit.messageHandlers.instafast.postMessage(JSON.stringify({ nonce, event }))`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsEnvelope {
    pub nonce: String,
    pub event: JsEvent,
}

/// Events emitted by injected Instagram JavaScript to the Rust host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JsEvent {
    DownloadMedia {
        url: String,
        media_type: String,
        #[serde(default)]
        filename_hint: Option<String>,
        #[serde(default)]
        audio_url: Option<String>,
        #[serde(default)]
        username: Option<String>,
        #[serde(default)]
        max_resolution: bool,
    },
    AntiDeleteCapture {
        thread_id: String,
        message_id: String,
        sender: String,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        media_url: Option<String>,
        #[serde(default)]
        media_type: Option<String>,
        #[serde(default)]
        deleted_at: i64,
    },
    AntiViewOnceCapture {
        thread_id: String,
        message_id: String,
        sender: String,
        media_url: String,
        media_type: String,
        #[serde(default)]
        thread_aliases: Vec<String>,
        #[serde(default)]
        fallback_url: Option<String>,
        #[serde(default)]
        dash_manifest: Option<String>,
        #[serde(default)]
        view_mode: Option<String>,
        #[serde(default)]
        timestamp_ms: Option<i64>,
    },
    ViewOnceOpenRequest {
        thread_id: String,
        #[serde(default)]
        thread_aliases: Vec<String>,
        #[serde(default)]
        message_id: Option<String>,
        #[serde(default)]
        media_url: Option<String>,
        #[serde(default)]
        fallback_url: Option<String>,
        #[serde(default)]
        dash_manifest: Option<String>,
        #[serde(default)]
        media_type: Option<String>,
        #[serde(default)]
        sender: Option<String>,
        #[serde(default)]
        view_mode: Option<String>,
        #[serde(default)]
        peer_hints: Vec<String>,
        #[serde(default)]
        allow_mobile_fallback: bool,
        #[serde(default)]
        download_only: bool,
    },
    ViewOnceResolveRequest {
        request_id: String,
        thread_id: String,
        #[serde(default)]
        thread_aliases: Vec<String>,
        #[serde(default)]
        peer_hints: Vec<String>,
        #[serde(default)]
        allow_mobile_fallback: bool,
    },
    ManualMarkRead {
        thread_id: String,
        #[serde(default)]
        item_id: Option<String>,
    },
    TranslateRequest {
        request_id: String,
        context: String,
        text: String,
        target_lang: String,
    },
    OpenExternalUrl {
        url: String,
    },
    CopyText {
        kind: String,
        text: String,
    },
    RequestChatUnlock {
        thread_id: String,
        #[serde(default)]
        thread_name: Option<String>,
    },
    FollowersSync {
        #[serde(default)]
        followers: Vec<String>,
        #[serde(default)]
        following: Vec<String>,
        #[serde(default)]
        reported_followers: Option<u32>,
        #[serde(default)]
        reported_following: Option<u32>,
        #[serde(default)]
        follower_entries: Vec<SyncUserEntry>,
        #[serde(default)]
        following_entries: Vec<SyncUserEntry>,
        #[serde(default = "default_true")]
        complete: bool,
    },
    FollowersSyncProgress {
        message: String,
        #[serde(default)]
        finished: bool,
        #[serde(default)]
        error: bool,
    },
    TargetFollowersSync {
        target_username: String,
        #[serde(default)]
        target_user_id: Option<String>,
        #[serde(default)]
        followers: Vec<SyncUserEntry>,
        #[serde(default)]
        following: Vec<SyncUserEntry>,
    },
    TargetFollowersSyncProgress {
        target_username: String,
        message: String,
        #[serde(default)]
        finished: bool,
        #[serde(default)]
        error: bool,
    },
    UnfollowResult {
        username: String,
        success: bool,
        #[serde(default)]
        remaining: u32,
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        rate_limited: bool,
        #[serde(default)]
        user_id: Option<String>,
        #[serde(default)]
        outcome: String,
        #[serde(default)]
        retry_after_secs: Option<u32>,
        #[serde(default)]
        endpoint_used: Option<String>,
        #[serde(default)]
        run_id: Option<String>,
    },
    UnfollowProgress {
        message: String,
        #[serde(default)]
        done: u32,
        #[serde(default)]
        total: u32,
        #[serde(default)]
        running: bool,
        #[serde(default)]
        state: String,
        #[serde(default)]
        succeeded: u32,
        #[serde(default)]
        skipped: u32,
        #[serde(default)]
        failed: u32,
        #[serde(default)]
        cooldown_secs_remaining: u32,
        #[serde(default)]
        rate_per_min: f32,
        #[serde(default)]
        eta_secs: u32,
        #[serde(default)]
        error_detail: Option<String>,
        #[serde(default)]
        run_id: Option<String>,
    },
    ForwardMessage {
        source_thread_id: String,
        message_id: String,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        media_url: Option<String>,
    },
    StatsIncrement {
        #[serde(default)]
        ads_blocked: u32,
        #[serde(default)]
        trackers_blocked: u32,
        #[serde(default)]
        ghost_blocks: u32,
    },
    Toast {
        message: String,
        #[serde(default = "default_toast_level")]
        level: String,
    },
    ViewerProfileUpdate {
        username: String,
        #[serde(default)]
        avatar_url: Option<String>,
    },
    NavBadgesUpdate {
        #[serde(default)]
        direct_unread: u32,
        #[serde(default)]
        notifications_unread: u32,
        #[serde(default)]
        notifications_dot: bool,
    },
    IgProfileSearchResult {
        request_id: String,
        query: String,
        #[serde(default)]
        profiles: Vec<IgSearchProfile>,
        #[serde(default)]
        error: Option<String>,
    },
    BlockStatusCheckResult {
        request_id: String,
        username: String,
        #[serde(default)]
        auth_found: bool,
        #[serde(default)]
        auth_status: u16,
        #[serde(default)]
        has_blocked_viewer: bool,
        #[serde(default)]
        blocked_by_viewer: bool,
        #[serde(default)]
        is_private: bool,
        #[serde(default)]
        full_name: Option<String>,
        #[serde(default)]
        followers_count: Option<u64>,
        #[serde(default)]
        posts_count: Option<u64>,
        #[serde(default)]
        auth_error: Option<String>,
    },
}

fn default_toast_level() -> String {
    "info".to_owned()
}

const fn default_true() -> bool {
    true
}

/// Serializable View-Once item returned to the WebView via `RustCommand::ViewOnceResolveResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewOnceResolvedItem {
    pub capture_id: String,
    pub thread_id: String,
    pub sender: String,
    pub media_type: String,
    pub view_mode: String,
    pub local_ready: bool,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub captured_at: i64,
}

/// Commands dispatched from Rust to WebKitGTK JavaScript via `window.__instafastDispatch(nonce, cmd)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RustCommand {
    UpdateConfig {
        config: Box<AppConfig>,
    },
    TranslationResult {
        request_id: String,
        translated_text: String,
        #[serde(default)]
        detected_lang: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    ChatUnlocked {
        thread_id: String,
    },
    DownloadStatus {
        url: String,
        status: String,
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    TriggerMarkRead {
        thread_id: String,
    },
    NavigateTab {
        tab: String,
    },
    HydrateAntiDelete {
        items: Vec<serde_json::Value>,
    },
    SyncFollowersNow,
    CancelFollowersSync,
    SyncTargetFollowers {
        target_username: String,
    },
    CancelTargetFollowersSync,
    UnfollowUsers {
        usernames: Vec<String>,
        delay_min_secs: u32,
        delay_max_secs: u32,
        #[serde(default)]
        targets: Vec<UnfollowTarget>,
        #[serde(default)]
        delay_min_ms: u32,
        #[serde(default)]
        delay_max_ms: u32,
        #[serde(default)]
        burst_size: u32,
        #[serde(default)]
        burst_pause_min_secs: u32,
        #[serde(default)]
        burst_pause_max_secs: u32,
        #[serde(default)]
        profile: String,
        #[serde(default = "default_true")]
        precheck_show_many: bool,
        #[serde(default)]
        hourly_cap: u32,
        #[serde(default)]
        daily_cap: u32,
        #[serde(default)]
        already_done_hour: u32,
        #[serde(default)]
        already_done_day: u32,
        #[serde(default)]
        run_id: String,
    },
    PauseAutoUnfollow,
    ResumeAutoUnfollow,
    StopAutoUnfollow,
    ViewOnceResolveResult {
        request_id: String,
        thread_id: String,
        items: Vec<ViewOnceResolvedItem>,
        source: String,
        #[serde(default)]
        mobile_fallback_available: bool,
        #[serde(default)]
        error: Option<String>,
    },
    ViewOnceStatus {
        thread_id: String,
        #[serde(default)]
        thread_aliases: Vec<String>,
        count: usize,
        latest_local_ready: bool,
    },
    OpenStories,
    ToggleIgSearch,
    ToggleIgNotifications,
    OpenViewerProfile,
    SearchIgProfiles {
        request_id: String,
        query: String,
    },
    CheckUserBlockStatus {
        request_id: String,
        username: String,
    },
}

/// Primary navigation sections shown in the native left rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavSection {
    Feed,
    Stories,
    Reels,
    Direct,
    Search,
    Notifications,
    Profile,
    Downloads,
    Vault,
    Followers,
    Accounts,
    Settings,
}

impl NavSection {
    /// Returns the Instagram web route for web-backed sections, or `None` for native drawers / JS-driven routes.
    pub const fn web_route(self) -> Option<&'static str> {
        match self {
            Self::Feed => Some("/"),
            Self::Reels => Some("/reels/"),
            Self::Direct => Some("/direct/inbox/"),
            Self::Stories
            | Self::Search
            | Self::Notifications
            | Self::Profile
            | Self::Downloads
            | Self::Vault
            | Self::Followers
            | Self::Accounts
            | Self::Settings => None,
        }
    }

    /// Returns the tab identifier used in `--demo` mode and `RustCommand::NavigateTab`.
    pub const fn tab_id(self) -> Option<&'static str> {
        match self {
            Self::Feed => Some("feed"),
            Self::Stories => Some("stories"),
            Self::Reels => Some("reels"),
            Self::Direct => Some("direct"),
            Self::Profile => Some("profile"),
            Self::Search
            | Self::Notifications
            | Self::Downloads
            | Self::Vault
            | Self::Followers
            | Self::Accounts
            | Self::Settings => None,
        }
    }

    pub const fn drawer(self) -> Option<DrawerKind> {
        match self {
            Self::Downloads => Some(DrawerKind::Downloads),
            Self::Vault => Some(DrawerKind::Vault),
            Self::Followers => Some(DrawerKind::Followers),
            Self::Accounts => Some(DrawerKind::Accounts),
            Self::Settings => Some(DrawerKind::Settings),
            _ => None,
        }
    }
}

/// Slide-over native drawers in the GTK4 shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawerKind {
    Settings,
    Downloads,
    Vault,
    Followers,
    Accounts,
}

/// Live runtime counters displayed on the rail badges and status bar.
#[derive(Debug, Clone, Default)]
pub struct HudCounters {
    pub ads_blocked: u64,
    pub trackers_blocked: u64,
    pub ghost_blocks: u64,
    pub active_downloads: u32,
    pub vault_items: u64,
    pub unfollowers_count: u64,
}

/// Internal UI action bus processed on the GTK4 main loop.
#[derive(Debug, Clone)]
pub enum UiAction {
    Navigate(NavSection),
    OpenDrawer(DrawerKind),
    CloseDrawer,
    ToggleTheme,
    ApplyConfig(Box<AppConfig>),
    ReloadWebView,
    GoBack,
    GoForward,
    OpenDevTools,
    OpenCommandPalette,
    LockApp,
    UnlockApp,
    RequestChatUnlock {
        thread_id: String,
        thread_name: Option<String>,
    },
    ChatUnlocked {
        thread_id: String,
    },
    SwitchAccount(String),
    AddAccount {
        display_name: String,
        username_hint: String,
    },
    RemoveAccount(String),
    LogoutActiveAccount,
    TriggerDownload {
        url: String,
        media_type: String,
        filename_hint: Option<String>,
        audio_url: Option<String>,
        username: Option<String>,
        max_resolution: bool,
    },
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    RefreshDownloads,
    RefreshVault,
    OpenViewOnceCapture {
        capture_id: String,
    },
    RefreshFollowers,
    TriggerFollowersSync,
    CancelFollowersSync,
    TriggerTargetFollowersSync {
        target_username: String,
    },
    CancelTargetFollowersSync,
    RemoveTrackedTarget {
        target_username: String,
    },
    ViewProfileAnonymously {
        username: String,
    },
    StartAutoUnfollow {
        delay_min_secs: u32,
        delay_max_secs: u32,
        max_batch: Option<usize>,
        profile: UnfollowSpeedProfile,
        resume_existing: bool,
    },
    PauseAutoUnfollow,
    ResumeAutoUnfollow,
    StopAutoUnfollow,
    ClearUnfollowQueue,
    RetryFailedUnfollows,
    UnfollowSingleUser(String),
    ToggleUnfollowWhitelist(String),
    SyncFollowersSnapshot {
        followers: Vec<String>,
        following: Vec<String>,
    },
    ManualMarkRead {
        thread_id: String,
    },
    ForwardMessage {
        source_thread_id: String,
        message_id: String,
        text: Option<String>,
        media_url: Option<String>,
    },
    CopyToClipboard {
        kind: String,
        text: String,
    },
    OpenExternalUrl(String),
    ShowToast {
        message: String,
        level: String,
    },
    ToggleGhostAll,
    ClearCache,
    NavigateUrl(String),
    ToggleIgSearch,
    ToggleIgNotifications,
    OpenStories,
    SearchIgProfiles {
        request_id: String,
        query: String,
    },
    OpenBlockChecker,
    CheckUserBlockStatus {
        username: String,
    },
    Quit,
}

/// Copies UTF-8 text to the system clipboard via `arboard`, returning an error on failure.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text.to_owned()).map_err(|e| e.to_string())
}

/// Opens an external HTTP(S) URL in the user's default browser via `open::that`.
pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(format!("Blocked non-HTTP external URL: {trimmed}"));
    }
    open::that(trimmed).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_once_ipc_events_and_commands_round_trip() {
        // Legacy AntiViewOnceCapture without optional fields still deserializes cleanly
        let legacy_json = r#"{
            "nonce": "n1",
            "event": {
                "type": "anti_view_once_capture",
                "thread_id": "17840000000000001",
                "message_id": "mid.$abc",
                "sender": "alice",
                "media_url": "https://scontent.cdninstagram.com/vo.jpg",
                "media_type": "image"
            }
        }"#;
        let env: JsEnvelope = serde_json::from_str(legacy_json).expect("legacy capture");
        match env.event {
            JsEvent::AntiViewOnceCapture {
                thread_id,
                thread_aliases,
                fallback_url,
                dash_manifest,
                view_mode,
                timestamp_ms,
                ..
            } => {
                assert_eq!(thread_id, "17840000000000001");
                assert!(thread_aliases.is_empty());
                assert!(fallback_url.is_none());
                assert!(dash_manifest.is_none());
                assert!(view_mode.is_none());
                assert!(timestamp_ms.is_none());
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Full ViewOnceOpenRequest
        let open_json = r#"{
            "nonce": "n2",
            "event": {
                "type": "view_once_open_request",
                "thread_id": "17840000000000001",
                "thread_aliases": ["340282366841710300949128115000000000000"],
                "message_id": "mid.$vo1",
                "media_url": "https://video.cdninstagram.com/v.mp4",
                "fallback_url": "https://video-fallback.cdninstagram.com/v.mp4",
                "dash_manifest": "<MPD></MPD>",
                "media_type": "video",
                "sender": "bob",
                "view_mode": "once",
                "peer_hints": ["bob"],
                "allow_mobile_fallback": true,
                "download_only": false
            }
        }"#;
        let open_env: JsEnvelope = serde_json::from_str(open_json).expect("open request");
        assert!(matches!(
            open_env.event,
            JsEvent::ViewOnceOpenRequest {
                allow_mobile_fallback: true,
                download_only: false,
                ..
            }
        ));

        // ViewOnceResolveRequest
        let resolve_json = r#"{
            "nonce": "n3",
            "event": {
                "type": "view_once_resolve_request",
                "request_id": "req_42",
                "thread_id": "17840000000000001",
                "thread_aliases": ["17840000000000001"],
                "peer_hints": ["alice"],
                "allow_mobile_fallback": false
            }
        }"#;
        let resolve_env: JsEnvelope = serde_json::from_str(resolve_json).expect("resolve request");
        assert!(matches!(
            resolve_env.event,
            JsEvent::ViewOnceResolveRequest {
                ref request_id,
                allow_mobile_fallback: false,
                ..
            } if request_id == "req_42"
        ));

        // RustCommand::ViewOnceResolveResult
        let res_cmd = RustCommand::ViewOnceResolveResult {
            request_id: "req_42".to_owned(),
            thread_id: "17840000000000001".to_owned(),
            items: vec![ViewOnceResolvedItem {
                capture_id: "mid.$vo1".to_owned(),
                thread_id: "17840000000000001".to_owned(),
                sender: "bob".to_owned(),
                media_type: "video".to_owned(),
                view_mode: "once".to_owned(),
                local_ready: true,
                source_url: Some("https://video.cdninstagram.com/v.mp4".to_owned()),
                captured_at: 1_792_053_266,
            }],
            source: "vault".to_owned(),
            mobile_fallback_available: true,
            error: None,
        };
        let res_str = serde_json::to_string(&res_cmd).expect("serialize resolve result");
        assert!(res_str.contains(r#""type":"view_once_resolve_result""#));
        assert!(res_str.contains(r#""local_ready":true"#));
        let round_trip: RustCommand = serde_json::from_str(&res_str).expect("deserialize");
        assert!(matches!(
            round_trip,
            RustCommand::ViewOnceResolveResult { ref items, .. } if items.len() == 1
        ));

        // RustCommand::ViewOnceStatus
        let st_cmd = RustCommand::ViewOnceStatus {
            thread_id: "17840000000000001".to_owned(),
            thread_aliases: vec!["340282366841710300949128115000000000000".to_owned()],
            count: 2,
            latest_local_ready: true,
        };
        let st_str = serde_json::to_string(&st_cmd).expect("serialize status");
        assert!(st_str.contains(r#""type":"view_once_status""#));
        assert!(st_str.contains(r#""count":2"#));
    }

    #[test]
    fn unfollow_speed_profile_pacing_and_serde() {
        assert_eq!(UnfollowSpeedProfile::default(), UnfollowSpeedProfile::Balanced);
        assert_eq!(UnfollowSpeedProfile::Safe.as_str(), "safe");
        assert_eq!(UnfollowSpeedProfile::Balanced.as_str(), "balanced");
        assert_eq!(UnfollowSpeedProfile::Turbo.as_str(), "turbo");
        assert_eq!(UnfollowSpeedProfile::Risky.as_str(), "risky");

        assert_eq!(
            UnfollowSpeedProfile::from_str_lossy("safe"),
            UnfollowSpeedProfile::Safe
        );
        assert_eq!(
            UnfollowSpeedProfile::from_str_lossy("TURBO"),
            UnfollowSpeedProfile::Turbo
        );
        assert_eq!(
            UnfollowSpeedProfile::from_str_lossy("risky"),
            UnfollowSpeedProfile::Risky
        );
        assert_eq!(
            UnfollowSpeedProfile::from_str_lossy("unknown"),
            UnfollowSpeedProfile::Balanced
        );

        let safe = UnfollowSpeedProfile::Safe.pacing_params();
        assert_eq!(safe, (10_000, 20_000, 12, 900, 1_200, 25, 100));
        let balanced = UnfollowSpeedProfile::Balanced.pacing_params();
        assert_eq!(balanced, (3_000, 7_000, 18, 300, 600, 45, 150));
        let turbo = UnfollowSpeedProfile::Turbo.pacing_params();
        assert_eq!(turbo, (1_500, 3_500, 20, 25, 45, 80, 200));
        let risky = UnfollowSpeedProfile::Risky.pacing_params();
        assert_eq!(risky, (250, 750, 0, 0, 0, 0, 0));

        assert_eq!(UnfollowSpeedProfile::Safe.delay_secs_range(), (10, 20));
        assert_eq!(UnfollowSpeedProfile::Balanced.delay_secs_range(), (3, 7));
        assert_eq!(UnfollowSpeedProfile::Turbo.delay_secs_range(), (2, 4));
        assert_eq!(UnfollowSpeedProfile::Risky.delay_secs_range(), (0, 1));

        for profile in [
            UnfollowSpeedProfile::Safe,
            UnfollowSpeedProfile::Balanced,
            UnfollowSpeedProfile::Turbo,
            UnfollowSpeedProfile::Risky,
        ] {
            let json = serde_json::to_string(&profile).expect("serialize profile");
            assert_eq!(json, format!("\"{}\"", profile.as_str()));
            let back: UnfollowSpeedProfile =
                serde_json::from_str(&json).expect("deserialize profile");
            assert_eq!(back, profile);
        }
    }

    #[test]
    fn followers_and_unfollow_ipc_legacy_and_extended_round_trips() {
        // Legacy FollowersSync without follower_entries/following_entries/complete defaults complete=true
        let legacy_sync: JsEnvelope = serde_json::from_str(
            r#"{
                "nonce": "n1",
                "event": {
                    "type": "followers_sync",
                    "followers": ["alice"],
                    "following": ["alice", "bob"],
                    "reported_followers": 1,
                    "reported_following": 2
                }
            }"#,
        )
        .expect("legacy followers_sync");
        match legacy_sync.event {
            JsEvent::FollowersSync {
                followers,
                following,
                follower_entries,
                following_entries,
                complete,
                ..
            } => {
                assert_eq!(followers, vec!["alice"]);
                assert_eq!(following, vec!["alice", "bob"]);
                assert!(follower_entries.is_empty());
                assert!(following_entries.is_empty());
                assert!(complete);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Extended FollowersSync with entries + complete=false
        let ext_sync: JsEnvelope = serde_json::from_str(
            r#"{
                "nonce": "n2",
                "event": {
                    "type": "followers_sync",
                    "followers": ["alice"],
                    "following": ["bob"],
                    "follower_entries": [{"username": "alice", "user_id": "1001"}],
                    "following_entries": [{"username": "bob", "user_id": "2002"}],
                    "complete": false
                }
            }"#,
        )
        .expect("extended followers_sync");
        match ext_sync.event {
            JsEvent::FollowersSync {
                follower_entries,
                following_entries,
                complete,
                ..
            } => {
                assert_eq!(
                    follower_entries,
                    vec![SyncUserEntry {
                        username: "alice".to_owned(),
                        user_id: Some("1001".to_owned()),
                    }]
                );
                assert_eq!(
                    following_entries,
                    vec![SyncUserEntry {
                        username: "bob".to_owned(),
                        user_id: Some("2002".to_owned()),
                    }]
                );
                assert!(!complete);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Legacy and extended FollowersSyncProgress
        let legacy_prog: JsEnvelope = serde_json::from_str(
            r#"{"nonce":"n3","event":{"type":"followers_sync_progress","message":"Lendo..."}}"#,
        )
        .expect("legacy sync progress");
        assert!(matches!(
            legacy_prog.event,
            JsEvent::FollowersSyncProgress {
                finished: false,
                error: false,
                ..
            }
        ));
        let ext_prog: JsEnvelope = serde_json::from_str(
            r#"{"nonce":"n3","event":{"type":"followers_sync_progress","message":"Erro","finished":true,"error":true}}"#,
        )
        .expect("ext sync progress");
        assert!(matches!(
            ext_prog.event,
            JsEvent::FollowersSyncProgress {
                finished: true,
                error: true,
                ..
            }
        ));

        // Legacy and extended UnfollowResult
        let legacy_res: JsEnvelope = serde_json::from_str(
            r#"{"nonce":"n4","event":{"type":"unfollow_result","username":"bob","success":true,"remaining":3}}"#,
        )
        .expect("legacy unfollow_result");
        assert!(matches!(
            legacy_res.event,
            JsEvent::UnfollowResult {
                ref username,
                success: true,
                remaining: 3,
                ref user_id,
                ref outcome,
                retry_after_secs: None,
                ref endpoint_used,
                ref run_id,
                ..
            } if username == "bob" && user_id.is_none() && outcome.is_empty() && endpoint_used.is_none() && run_id.is_none()
        ));

        let ext_res: JsEnvelope = serde_json::from_str(
            r#"{
                "nonce": "n5",
                "event": {
                    "type": "unfollow_result",
                    "username": "bob",
                    "success": false,
                    "remaining": 10,
                    "error": "Please wait a few minutes",
                    "rate_limited": true,
                    "user_id": "2002",
                    "outcome": "soft_rate_limit",
                    "retry_after_secs": 300,
                    "endpoint_used": "rest_destroy",
                    "run_id": "run_42"
                }
            }"#,
        )
        .expect("ext unfollow_result");
        assert!(matches!(
            ext_res.event,
            JsEvent::UnfollowResult {
                ref outcome,
                retry_after_secs: Some(300),
                ref user_id,
                ref endpoint_used,
                ref run_id,
                rate_limited: true,
                ..
            } if outcome == "soft_rate_limit"
                && user_id.as_deref() == Some("2002")
                && endpoint_used.as_deref() == Some("rest_destroy")
                && run_id.as_deref() == Some("run_42")
        ));

        // Extended UnfollowProgress
        let ext_up: JsEnvelope = serde_json::from_str(
            r#"{
                "nonce": "n6",
                "event": {
                    "type": "unfollow_progress",
                    "message": "Em cooldown (5m)",
                    "done": 18,
                    "total": 100,
                    "running": true,
                    "state": "cooldown",
                    "succeeded": 15,
                    "skipped": 2,
                    "failed": 1,
                    "cooldown_secs_remaining": 300,
                    "rate_per_min": 6.5,
                    "eta_secs": 900,
                    "error_detail": "HTTP 429",
                    "run_id": "run_42"
                }
            }"#,
        )
        .expect("ext unfollow_progress");
        match ext_up.event {
            JsEvent::UnfollowProgress {
                state,
                succeeded,
                skipped,
                failed,
                cooldown_secs_remaining,
                rate_per_min,
                eta_secs,
                error_detail,
                run_id,
                ..
            } => {
                assert_eq!(state, "cooldown");
                assert_eq!(succeeded, 15);
                assert_eq!(skipped, 2);
                assert_eq!(failed, 1);
                assert_eq!(cooldown_secs_remaining, 300);
                assert!((rate_per_min - 6.5).abs() < 0.01);
                assert_eq!(eta_secs, 900);
                assert_eq!(error_detail.as_deref(), Some("HTTP 429"));
                assert_eq!(run_id.as_deref(), Some("run_42"));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Legacy RustCommand::UnfollowUsers deserialization defaults precheck_show_many=true
        let legacy_cmd: RustCommand = serde_json::from_str(
            r#"{"type":"unfollow_users","usernames":["bob"],"delay_min_secs":3,"delay_max_secs":7}"#,
        )
        .expect("legacy unfollow_users");
        assert!(matches!(
            legacy_cmd,
            RustCommand::UnfollowUsers {
                precheck_show_many: true,
                ref targets,
                delay_min_ms: 0,
                ..
            } if targets.is_empty()
        ));

        // Full RustCommand::UnfollowUsers + Pause/Resume roundtrip
        let full_cmd = RustCommand::UnfollowUsers {
            usernames: vec!["bob".to_owned()],
            delay_min_secs: 3,
            delay_max_secs: 7,
            targets: vec![UnfollowTarget {
                username: "bob".to_owned(),
                user_id: Some("2002".to_owned()),
            }],
            delay_min_ms: 3_000,
            delay_max_ms: 7_000,
            burst_size: 18,
            burst_pause_min_secs: 300,
            burst_pause_max_secs: 600,
            profile: "balanced".to_owned(),
            precheck_show_many: true,
            hourly_cap: 45,
            daily_cap: 150,
            already_done_hour: 5,
            already_done_day: 20,
            run_id: "run_42".to_owned(),
        };
        let full_json = serde_json::to_string(&full_cmd).expect("serialize full UnfollowUsers");
        assert!(full_json.contains(r#""type":"unfollow_users""#));
        assert!(full_json.contains(r#""user_id":"2002""#));
        assert!(full_json.contains(r#""precheck_show_many":true"#));
        let back: RustCommand = serde_json::from_str(&full_json).expect("deserialize full");
        assert!(matches!(
            back,
            RustCommand::UnfollowUsers {
                delay_min_ms: 3_000,
                burst_size: 18,
                hourly_cap: 45,
                daily_cap: 150,
                already_done_hour: 5,
                already_done_day: 20,
                ref run_id,
                ..
            } if run_id == "run_42"
        ));

        let pause_json = serde_json::to_string(&RustCommand::PauseAutoUnfollow).unwrap();
        assert_eq!(pause_json, r#"{"type":"pause_auto_unfollow"}"#);
        let resume_json = serde_json::to_string(&RustCommand::ResumeAutoUnfollow).unwrap();
        assert_eq!(resume_json, r#"{"type":"resume_auto_unfollow"}"#);
    }
}
