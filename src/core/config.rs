//! Atomic JSON configuration store, proxy parsing, validation, and complete
//! [`AppConfig`] covering all 8 InstaFast Plus feature groups.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;
use url::Url;

use crate::core::paths::{AppPaths, ensure_private_dir};

/// Current config schema version.
pub const CONFIG_VERSION: u32 = 1;

/// Built-in theme identifiers supported by InstaFast Plus.
pub const BUILTIN_THEME_IDS: &[&str] = &[
    "instagram_dark",
    "instagram_light",
    "amoled",
    "amoled_crimson",
    "sunset",
    "ocean",
    "nord",
    "custom",
];

/// Supported UI languages (Korean default, Portuguese, and English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    PtBr,
    #[default]
    En,
    #[default]
    Ko,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::PtBr => "pt-BR",
            Self::En => "en",
            Self::Ko => "ko",
        }
    }

    pub fn translate_code(self) -> &'static str {
        match self {
            Self::PtBr => "pt",
            Self::En => "en",
            Self::Ko => "ko",
        }
    }
}

/// Credential method used for App Lock and per-chat lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LockMethod {
    #[default]
    Pin,
    Password,
    Pattern,
}

/// Network proxy type for an account profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProxyKind {
    #[default]
    System,
    Direct,
    Http,
    Https,
    Socks5,
}

/// Per-account proxy configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProxyConfig {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub ignore_hosts: Vec<String>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            kind: ProxyKind::System,
            host: String::new(),
            port: 0,
            username: None,
            password: None,
            ignore_hosts: vec!["localhost".to_owned(), "127.0.0.1".to_owned()],
        }
    }
}

impl ProxyConfig {
    pub fn scheme(&self) -> Option<&'static str> {
        match self.kind {
            ProxyKind::System | ProxyKind::Direct => None,
            ProxyKind::Http => Some("http"),
            ProxyKind::Https => Some("https"),
            ProxyKind::Socks5 => Some("socks5"),
        }
    }

    pub fn to_uri(&self) -> Option<String> {
        let scheme = self.scheme()?;
        let host = self.host.trim();
        if host.is_empty() || self.port == 0 {
            return None;
        }
        let host_fmt = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        match (&self.username, &self.password) {
            (Some(u), Some(p)) if !u.is_empty() => {
                Some(format!("{scheme}://{u}:{p}@{host_fmt}:{}", self.port))
            }
            (Some(u), None) if !u.is_empty() => {
                Some(format!("{scheme}://{u}@{host_fmt}:{}", self.port))
            }
            _ => Some(format!("{scheme}://{host_fmt}:{}", self.port)),
        }
    }
}

/// Isolated Instagram account profile stored in [`AppConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountProfile {
    pub id: String,
    pub display_name: String,
    pub username_hint: String,
    pub avatar_color: String,
    pub proxy: ProxyConfig,
    pub user_agent_override: Option<String>,
    #[serde(default)]
    pub mobile_device_id: Option<String>,
    #[serde(default)]
    pub mobile_android_id: Option<String>,
    pub created_at: i64,
}

impl Default for AccountProfile {
    fn default() -> Self {
        Self::default_primary()
    }
}

impl AccountProfile {
    pub fn default_primary() -> Self {
        Self {
            id: "primary".to_owned(),
            display_name: "Primary".to_owned(),
            username_hint: String::new(),
            avatar_color: "#E1306C".to_owned(),
            proxy: ProxyConfig::default(),
            user_agent_override: None,
            mobile_device_id: None,
            mobile_android_id: None,
            created_at: Utc::now().timestamp(),
        }
    }

    /// Ensures this account has a persisted, stable synthetic Android `device_id` (UUID v4)
    /// and `android_id` (`android-<16 lowercase hex>`). Returns `(device_id, android_id, mutated)`.
    pub fn ensure_mobile_device_ids(&mut self) -> (String, String, bool) {
        let mut mutated = false;

        let device_id = match self
            .mobile_device_id
            .as_deref()
            .map(str::trim)
            .filter(|s| uuid::Uuid::parse_str(s).is_ok())
        {
            Some(valid) => {
                let normalized = valid.to_ascii_lowercase();
                if self.mobile_device_id.as_deref() != Some(normalized.as_str()) {
                    self.mobile_device_id = Some(normalized.clone());
                    mutated = true;
                }
                normalized
            }
            None => {
                let generated = uuid::Uuid::new_v4().to_string();
                self.mobile_device_id = Some(generated.clone());
                mutated = true;
                generated
            }
        };

        let android_id = match self
            .mobile_android_id
            .as_deref()
            .map(str::trim)
            .filter(|s| is_valid_mobile_android_id(s))
        {
            Some(valid) => {
                let normalized = valid.to_ascii_lowercase();
                if self.mobile_android_id.as_deref() != Some(normalized.as_str()) {
                    self.mobile_android_id = Some(normalized.clone());
                    mutated = true;
                }
                normalized
            }
            None => {
                let random_bytes = uuid::Uuid::new_v4();
                let generated = format!("android-{}", hex::encode(&random_bytes.as_bytes()[..8]));
                self.mobile_android_id = Some(generated.clone());
                mutated = true;
                generated
            }
        };

        (device_id, android_id, mutated)
    }
}

fn is_valid_mobile_android_id(raw: &str) -> bool {
    let Some(hex_part) = raw.strip_prefix("android-") else {
        return false;
    };
    hex_part.len() == 16 && hex_part.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Complete application configuration covering all 8 InstaFast Plus feature groups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    // ── General & Accounts ──────────────────────────────────────────────────
    pub version: u32,
    pub language: Language,
    pub active_account_id: String,
    pub accounts: Vec<AccountProfile>,
    pub window_width: i32,
    pub window_height: i32,
    pub window_maximized: bool,
    pub start_minimized_to_tray: bool,
    pub close_to_tray: bool,
    pub notifications_enabled: bool,
    pub clean_outbound_urls: bool,

    // ── 1) Privacy & Ghost Mode ─────────────────────────────────────────────
    pub ghost_story: bool,
    pub ghost_live: bool,
    pub ghost_direct: bool,
    pub anti_typing: bool,
    pub hide_online_status: bool,
    pub hide_last_activity: bool,
    pub manual_mark_read: bool,
    pub anti_delete: bool,
    pub hidden_chats: Vec<String>,
    pub locked_chats: Vec<String>,
    pub app_lock_enabled: bool,
    pub app_lock_method: LockMethod,
    pub app_lock_verifier: Option<String>,
    pub chat_lock_method: LockMethod,
    pub chat_lock_verifier: Option<String>,
    pub biometric_unlock_enabled: bool,
    pub auto_lock_minutes: u32,

    // ── 2) Media Downloads ──────────────────────────────────────────────────
    pub download_feed_photos: bool,
    pub download_feed_videos: bool,
    pub download_reels: bool,
    pub download_stories: bool,
    pub download_highlights: bool,
    pub download_igtv: bool,
    pub download_profile_pics: bool,
    pub download_carousels: bool,
    pub download_direct_media: bool,
    pub download_audio_messages: bool,
    pub download_stories_with_music: bool,
    pub anti_view_once_download: bool,
    #[serde(default)]
    pub view_once_mobile_fallback: bool,
    pub triple_tap_download: bool,
    pub download_max_resolution: bool,
    pub download_dir: PathBuf,

    // ── 3) Profiles & Followers ─────────────────────────────────────────────
    pub unfollow_tracker_enabled: bool,
    pub follows_you_indicator: bool,
    pub non_reciprocal_detector: bool,
    #[serde(default)]
    pub unfollow_whitelist: Vec<String>,
    pub zoom_profile_pics: bool,
    pub max_res_profile_pics: bool,
    pub copy_bio: bool,
    pub copy_username: bool,

    // ── 4) Ad Blocking ──────────────────────────────────────────────────────
    pub block_feed_ads: bool,
    pub block_story_ads: bool,
    pub block_reels_ads: bool,
    pub block_shopping_ads: bool,
    pub hide_sponsored_posts: bool,

    // ── 5) Media Quality ────────────────────────────────────────────────────
    pub hq_photo_upload: bool,
    pub hq_story_upload: bool,
    pub hq_reels_upload: bool,
    pub enhanced_camera_quality: bool,
    pub disable_auto_crop: bool,
    pub fullscreen_stories: bool,
    pub extend_story_duration: bool,

    // ── 6) UI Customization ─────────────────────────────────────────────────
    /// Default `"instagram_dark"`, plus `"instagram_light"`, `"amoled"`,
    /// `"sunset"`, `"ocean"`, `"custom"`.
    pub theme_id: String,
    pub custom_accent_color: Option<String>,
    pub custom_font_family: String,
    pub font_scale: f32,
    pub custom_icon_pack: String,
    pub direct_wallpaper_path: Option<PathBuf>,
    pub chat_themes: HashMap<String, String>,
    pub customize_top_bar: bool,
    pub customize_nav_bar: bool,
    pub hide_theme_button: bool,
    pub disable_double_tap_like: bool,
    pub disable_camera_swipe: bool,
    pub disable_direct_swipe: bool,
    pub long_press_zoom_images: bool,

    // ── 7) Media Playback ───────────────────────────────────────────────────
    pub video_progress_bar: bool,
    pub video_manual_seek: bool,
    pub reels_start_with_audio: bool,
    pub stories_autoplay: bool,
    pub disable_stories_auto_advance: bool,
    pub media_preview_enabled: bool,

    // ── 8) Text & Communication ─────────────────────────────────────────────
    pub copy_comments: bool,
    pub copy_captions: bool,
    pub selectable_bio: bool,
    pub translate_comments: bool,
    pub translate_posts: bool,
    pub translate_direct: bool,
    pub translate_target_lang: String,
    pub clickable_comment_links: bool,
    pub open_links_external: bool,
    pub forward_messages_enabled: bool,
    pub multi_account_enabled: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            // General & Accounts
            version: CONFIG_VERSION,
            language: Language::Ko,
            active_account_id: "primary".to_owned(),
            accounts: vec![AccountProfile::default_primary()],
            window_width: 1280,
            window_height: 820,
            window_maximized: false,
            start_minimized_to_tray: false,
            close_to_tray: true,
            notifications_enabled: true,
            clean_outbound_urls: true,

            // 1) Privacy & Ghost Mode
            ghost_story: false,
            ghost_live: false,
            ghost_direct: false,
            anti_typing: false,
            hide_online_status: false,
            hide_last_activity: false,
            manual_mark_read: false,
            anti_delete: true,
            hidden_chats: Vec::new(),
            locked_chats: Vec::new(),
            app_lock_enabled: false,
            app_lock_method: LockMethod::Pin,
            app_lock_verifier: None,
            chat_lock_method: LockMethod::Pin,
            chat_lock_verifier: None,
            biometric_unlock_enabled: false,
            auto_lock_minutes: 5,

            // 2) Media Downloads
            download_feed_photos: true,
            download_feed_videos: true,
            download_reels: true,
            download_stories: true,
            download_highlights: true,
            download_igtv: true,
            download_profile_pics: true,
            download_carousels: true,
            download_direct_media: true,
            download_audio_messages: true,
            download_stories_with_music: true,
            anti_view_once_download: true,
            view_once_mobile_fallback: false,
            triple_tap_download: true,
            download_max_resolution: true,
            download_dir: AppPaths::discover().default_download_dir(),

            // 3) Profiles & Followers
            unfollow_tracker_enabled: true,
            follows_you_indicator: true,
            non_reciprocal_detector: true,
            unfollow_whitelist: Vec::new(),
            zoom_profile_pics: true,
            max_res_profile_pics: true,
            copy_bio: true,
            copy_username: true,

            // 4) Ad Blocking
            block_feed_ads: true,
            block_story_ads: true,
            block_reels_ads: true,
            block_shopping_ads: true,
            hide_sponsored_posts: true,

            // 5) Media Quality
            hq_photo_upload: true,
            hq_story_upload: true,
            hq_reels_upload: true,
            enhanced_camera_quality: true,
            disable_auto_crop: true,
            fullscreen_stories: false,
            extend_story_duration: false,

            // 6) UI Customization
            theme_id: "instagram_dark".to_owned(),
            custom_accent_color: None,
            custom_font_family: String::new(),
            font_scale: 1.0,
            custom_icon_pack: "default".to_owned(),
            direct_wallpaper_path: None,
            chat_themes: HashMap::new(),
            customize_top_bar: false,
            customize_nav_bar: false,
            hide_theme_button: false,
            disable_double_tap_like: false,
            disable_camera_swipe: false,
            disable_direct_swipe: false,
            long_press_zoom_images: true,

            // 7) Media Playback
            video_progress_bar: true,
            video_manual_seek: true,
            reels_start_with_audio: true,
            stories_autoplay: true,
            disable_stories_auto_advance: false,
            media_preview_enabled: true,

            // 8) Text & Communication
            copy_comments: true,
            copy_captions: true,
            selectable_bio: true,
            translate_comments: true,
            translate_posts: true,
            translate_direct: true,
            translate_target_lang: "ko".to_owned(),
            clickable_comment_links: true,
            open_links_external: true,
            forward_messages_enabled: true,
            multi_account_enabled: true,
        }
    }
}

impl AppConfig {
    /// Returns the currently active [`AccountProfile`], falling back to the first profile.
    pub fn active_account(&self) -> Option<&AccountProfile> {
        self.accounts
            .iter()
            .find(|a| a.id == self.active_account_id)
            .or_else(|| self.accounts.first())
    }

    /// Returns whether `chat_id` is currently hidden from the Direct inbox.
    pub fn is_chat_hidden(&self, chat_id: &str) -> bool {
        self.hidden_chats.iter().any(|id| id == chat_id)
    }

    /// Returns whether `chat_id` is currently protected by per-chat lock.
    pub fn is_chat_locked(&self, chat_id: &str) -> bool {
        self.locked_chats.iter().any(|id| id == chat_id)
    }

    /// Returns whether `username` is protected in `unfollow_whitelist`.
    pub fn is_unfollow_whitelisted(&self, username: &str) -> bool {
        let normalized = username.trim().trim_start_matches('@').to_ascii_lowercase();
        !normalized.is_empty()
            && self
                .unfollow_whitelist
                .iter()
                .any(|u| u.eq_ignore_ascii_case(&normalized))
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("invalid proxy URI: {0}")]
    InvalidProxy(String),
    #[error("cannot remove the last remaining account")]
    CannotRemoveLastAccount,
    #[error("account not found: {0}")]
    AccountNotFound(String),
    #[error("display name cannot be empty")]
    EmptyDisplayName,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Atomic disk persistence wrapper for [`AppConfig`].
#[derive(Clone, Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn from_paths(paths: &AppPaths) -> Self {
        Self::new(paths.config_path())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Loads [`AppConfig`] from disk. Missing or damaged JSON files gracefully
    /// fall back to [`AppConfig::default()`]. Always runs [`validate_and_clamp`].
    pub fn load(&self) -> AppConfig {
        let mut config = match std::fs::read_to_string(&self.path) {
            Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                Ok(parsed) => parsed,
                Err(err) => {
                    log::warn!(
                        "settings file at {} is unreadable ({err}); using defaults",
                        self.path.display()
                    );
                    AppConfig::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => AppConfig::default(),
            Err(err) => {
                log::warn!(
                    "could not read settings at {}: {err}; using defaults",
                    self.path.display()
                );
                AppConfig::default()
            }
        };
        // Older releases persisted pt_br as the only default language and had no
        // language picker. Upgrade that legacy default to Korean; preserve any
        // explicitly selected English locale.
        if config.language == Language::PtBr {
            config.language = Language::Ko;
        }
        if config.translate_target_lang.eq_ignore_ascii_case("pt") {
            config.translate_target_lang = "ko".to_owned();
        }
        validate_and_clamp(&mut config);
        config
    }

    /// Atomically writes `config` to disk (`NamedTempFile` -> `0o600` -> `sync_all` -> `persist`).
    pub fn save(&self, config: &AppConfig) -> Result<(), ConfigError> {
        let mut sanitized = config.clone();
        validate_and_clamp(&mut sanitized);

        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        ensure_private_dir(parent)?;

        let json = serde_json::to_string_pretty(&sanitized)?;
        let mut temp = NamedTempFile::new_in(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temp.as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        temp.write_all(json.as_bytes())?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        temp.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }
}

/// Parses a proxy URI string into a [`ProxyConfig`].
pub fn parse_proxy_uri(raw: &str) -> Result<ProxyConfig, ConfigError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return Ok(ProxyConfig {
            kind: ProxyKind::System,
            ..ProxyConfig::default()
        });
    }
    if trimmed.eq_ignore_ascii_case("direct") || trimmed.eq_ignore_ascii_case("none") {
        return Ok(ProxyConfig {
            kind: ProxyKind::Direct,
            ..ProxyConfig::default()
        });
    }

    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("http://{trimmed}")
    };

    let url = Url::parse(&with_scheme).map_err(|_| {
        ConfigError::InvalidProxy("expected http://, https://, or socks5://host:port".into())
    })?;

    let (kind, default_port) = match url.scheme() {
        "http" => (ProxyKind::Http, 80u16),
        "https" => (ProxyKind::Https, 443u16),
        "socks5" | "socks5h" | "socks" => (ProxyKind::Socks5, 1080u16),
        other => {
            return Err(ConfigError::InvalidProxy(format!(
                "unsupported proxy scheme '{other}'"
            )));
        }
    };

    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err(ConfigError::InvalidProxy(
            "proxy address must not contain a path, query, or fragment".into(),
        ));
    }

    let host = url
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ConfigError::InvalidProxy("missing proxy host".into()))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();

    let port = url.port().unwrap_or(default_port);
    if port == 0 {
        return Err(ConfigError::InvalidProxy(
            "proxy port must be 1..=65535".into(),
        ));
    }

    let username = (!url.username().is_empty()).then(|| percent_decode(url.username()));
    let password = if username.is_some() {
        url.password().map(percent_decode)
    } else {
        None
    };

    Ok(ProxyConfig {
        kind,
        host,
        port,
        username,
        password,
        ignore_hosts: ProxyConfig::default().ignore_hosts,
    })
}

/// Formats a [`ProxyConfig`] for logs and UI without exposing credentials.
pub fn format_proxy_redacted(proxy: &ProxyConfig) -> String {
    match proxy.kind {
        ProxyKind::System => "system".to_owned(),
        ProxyKind::Direct => "direct".to_owned(),
        ProxyKind::Http | ProxyKind::Https | ProxyKind::Socks5 => {
            let Some(scheme) = proxy.scheme() else {
                return "system".to_owned();
            };
            let host = proxy.host.trim();
            if host.is_empty() || proxy.port == 0 {
                return "system".to_owned();
            }
            let host_fmt = if host.contains(':') {
                format!("[{host}]")
            } else {
                host.to_owned()
            };
            match &proxy.username {
                Some(user) if !user.is_empty() => {
                    if proxy.password.is_some() {
                        format!("{scheme}://{user}:***@{host_fmt}:{}", proxy.port)
                    } else {
                        format!("{scheme}://{user}@{host_fmt}:{}", proxy.port)
                    }
                }
                _ => format!("{scheme}://{host_fmt}:{}", proxy.port),
            }
        }
    }
}

/// Clamps numeric fields, validates hex colors and theme IDs, deduplicates
/// chat lists, sanitizes account rosters, and normalizes invariants.
pub fn validate_and_clamp(config: &mut AppConfig) {
    config.version = config.version.max(CONFIG_VERSION);

    // Sanitize accounts: keep safe, deduplicated IDs and at least one profile.
    let mut seen_ids = HashSet::new();
    config.accounts.retain_mut(|account| {
        if !AppPaths::is_safe_account_id(&account.id) {
            account.id = AppPaths::sanitize_account_id(&account.id);
        }
        if account.display_name.trim().is_empty() {
            account.display_name = account.id.clone();
        }
        if !is_valid_hex_color(&account.avatar_color) {
            account.avatar_color = "#E1306C".to_owned();
        }
        if account
            .mobile_device_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            account.mobile_device_id = None;
        }
        if account
            .mobile_android_id
            .as_deref()
            .is_some_and(|s| s.trim().is_empty())
        {
            account.mobile_android_id = None;
        }
        seen_ids.insert(account.id.clone())
    });
    if config.accounts.is_empty() {
        config.accounts.push(AccountProfile::default_primary());
    }
    if !config
        .accounts
        .iter()
        .any(|a| a.id == config.active_account_id)
    {
        config.active_account_id = config.accounts[0].id.clone();
    }

    // Clamp window geometry & typography.
    config.window_width = config.window_width.clamp(640, 7680);
    config.window_height = config.window_height.clamp(480, 4320);
    if !config.font_scale.is_finite() {
        config.font_scale = 1.0;
    }
    config.font_scale = config.font_scale.clamp(0.8, 1.5);
    config.auto_lock_minutes = config.auto_lock_minutes.min(1440);

    // Normalize theme ID.
    let trimmed_theme = config.theme_id.trim().to_owned();
    if BUILTIN_THEME_IDS.contains(&trimmed_theme.as_str()) {
        config.theme_id = trimmed_theme;
    } else {
        config.theme_id = "instagram_dark".to_owned();
    }

    // Validate optional custom accent color.
    if let Some(accent) = config.custom_accent_color.as_deref() {
        let trimmed = accent.trim();
        if is_valid_hex_color(trimmed) {
            config.custom_accent_color = Some(trimmed.to_owned());
        } else {
            config.custom_accent_color = None;
        }
    }

    // Normalize icon pack and translate target language.
    if config.custom_icon_pack.trim().is_empty() {
        config.custom_icon_pack = "default".to_owned();
    }
    if config.translate_target_lang.trim().is_empty() {
        config.translate_target_lang = config.language.translate_code().to_owned();
    }

    // Ensure download_dir is non-empty.
    if config.download_dir.as_os_str().is_empty() {
        config.download_dir = AppPaths::discover().default_download_dir();
    }

    // Deduplicate hidden_chats, locked_chats, and normalize unfollow_whitelist.
    dedup_non_empty(&mut config.hidden_chats);
    dedup_non_empty(&mut config.locked_chats);
    normalize_usernames(&mut config.unfollow_whitelist);

    // Keep app_lock state consistent with presence of verifier.
    if config
        .app_lock_verifier
        .as_deref()
        .is_none_or(str::is_empty)
    {
        config.app_lock_verifier = None;
        config.app_lock_enabled = false;
    }
    if config
        .chat_lock_verifier
        .as_deref()
        .is_none_or(str::is_empty)
    {
        config.chat_lock_verifier = None;
    }
}

fn dedup_non_empty(list: &mut Vec<String>) {
    let mut seen = HashSet::new();
    list.retain_mut(|item| {
        let trimmed = item.trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        *item = trimmed;
        seen.insert(item.clone())
    });
}

fn normalize_usernames(list: &mut Vec<String>) {
    let mut seen = HashSet::new();
    list.retain_mut(|item| {
        let normalized = item.trim().trim_start_matches('@').to_ascii_lowercase();
        if normalized.is_empty() {
            return false;
        }
        *item = normalized;
        seen.insert(item.clone())
    });
}

/// Checks whether `raw` is a valid `#RRGGBB` hex color.
pub fn is_valid_hex_color(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = value
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensure_mobile_device_ids_generates_stable_valid_ids() {
        let mut acc = AccountProfile::default_primary();
        assert!(acc.mobile_device_id.is_none());
        assert!(acc.mobile_android_id.is_none());

        let (dev1, and1, mutated1) = acc.ensure_mobile_device_ids();
        assert!(mutated1);
        assert!(uuid::Uuid::parse_str(&dev1).is_ok());
        assert!(and1.starts_with("android-"));
        assert_eq!(and1.len(), 24);
        assert!(and1[8..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let (dev2, and2, mutated2) = acc.ensure_mobile_device_ids();
        assert!(!mutated2);
        assert_eq!(dev1, dev2);
        assert_eq!(and1, and2);

        // Corrupted values are regenerated cleanly
        acc.mobile_device_id = Some("not-a-uuid".to_owned());
        acc.mobile_android_id = Some("bad".to_owned());
        let (dev3, and3, mutated3) = acc.ensure_mobile_device_ids();
        assert!(mutated3);
        assert!(uuid::Uuid::parse_str(&dev3).is_ok());
        assert!(is_valid_mobile_android_id(&and3));
    }

    #[test]
    fn legacy_config_defaults_view_once_mobile_fallback_false() {
        let parsed: AppConfig = serde_json::from_str("{}").expect("parse empty config");
        assert!(!parsed.view_once_mobile_fallback);
        assert!(parsed.anti_view_once_download);
        let acc = parsed.active_account().expect("primary account");
        assert!(acc.mobile_device_id.is_none());
        assert!(acc.mobile_android_id.is_none());
    }
}
