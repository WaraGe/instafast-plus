//! Desktop notification dispatcher via `notify-rust` with privacy masking,
//! App Lock redaction, DND suppression, and per-sender throttling.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::core::config::Language;
use crate::core::i18n::tr;

#[cfg(all(unix, not(target_os = "macos")))]
use notify_rust::Hint;
use notify_rust::{Notification, Timeout};
use serde::{Deserialize, Serialize};

pub const APP_NOTIFICATION_NAME: &str = "InstaFast Plus";
pub const DEFAULT_THROTTLE_WINDOW: Duration = Duration::from_secs(5);
const MAX_RECORDED_LOG: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    #[default]
    DirectMessage,
    AntiDelete,
    ViewOnceCaptured,
    DownloadComplete,
    UnfollowDetected,
    System,
}

impl NotificationKind {
    pub fn from_raw(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anti_delete" | "deleted" | "unsend" => Self::AntiDelete,
            "view_once" | "view_once_captured" => Self::ViewOnceCaptured,
            "download" | "download_complete" => Self::DownloadComplete,
            "unfollow" | "unfollow_detected" => Self::UnfollowDetected,
            "system" => Self::System,
            _ => Self::DirectMessage,
        }
    }

    pub const fn freedesktop_category(self) -> &'static str {
        match self {
            Self::DirectMessage => "im.received",
            Self::AntiDelete => "im.received",
            Self::ViewOnceCaptured => "transfer.complete",
            Self::DownloadComplete => "transfer.complete",
            Self::UnfollowDetected => "presence.offline",
            Self::System => "device",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationPrivacy {
    pub enabled: bool,
    pub hide_sender: bool,
    pub hide_preview: bool,
    pub mute_sound: bool,
    pub language: Language,
}

impl Default for NotificationPrivacy {
    fn default() -> Self {
        Self {
            enabled: true,
            hide_sender: false,
            hide_preview: false,
            mute_sound: false,
            language: Language::PtBr,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotificationInput {
    pub kind: NotificationKind,
    pub sender: String,
    pub body: String,
    pub thread_url: String,
}

impl NotificationInput {
    pub fn new(
        kind: NotificationKind,
        sender: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            sender: sender.into().trim().to_string(),
            body: body.into().trim().to_string(),
            thread_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedNotification {
    pub title: String,
    pub body: String,
    pub suppress_sound: bool,
    pub category: &'static str,
    pub thread_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchOutcome {
    Sent(FormattedNotification),
    SuppressedDnd,
    SuppressedDisabled,
    Throttled,
}

/// Pure notification formatter applying App Lock generic text and privacy masks.
pub fn format_notification(
    input: &NotificationInput,
    privacy: &NotificationPrivacy,
    is_locked: bool,
) -> FormattedNotification {
    let category = input.kind.freedesktop_category();
    let suppress_sound = privacy.mute_sound;

    let lang = privacy.language;
    if is_locked {
        let locked_body = match input.kind {
            NotificationKind::DirectMessage => {
                tr(lang, "Nova mensagem", "New message")
            }
            NotificationKind::AntiDelete => {
                tr(
                    lang,
                    "Mensagem preservada no Cofre",
                    "Message preserved in the Vault",
                )
            }
            NotificationKind::ViewOnceCaptured => {
                tr(
                    lang,
                    "Mídia de visualização única salva",
                    "View-once media saved",
                )
            }
            NotificationKind::DownloadComplete => {
                tr(lang, "Download concluído", "Download completed")
            }
            NotificationKind::UnfollowDetected => {
                tr(
                    lang,
                    "Atualização de seguidores",
                    "Follower update",
                )
            }
            NotificationKind::System => {
                tr(lang, "Nova notificação", "New notification")
            }
        };
        return FormattedNotification {
            title: APP_NOTIFICATION_NAME.to_string(),
            body: locked_body.to_string(),
            suppress_sound,
            category,
            thread_url: input.thread_url.clone(),
        };
    }

    let sender_clean = input.sender.trim();
    let body_clean = input.body.trim();

    let title = if privacy.hide_sender || sender_clean.is_empty() {
        APP_NOTIFICATION_NAME.to_string()
    } else {
        sender_clean.to_string()
    };

    let hidden_body = match input.kind {
        NotificationKind::DirectMessage => {
            tr(lang, "Nova mensagem no Direct", "New Direct message")
        }
        NotificationKind::AntiDelete => {
            tr(
                lang,
                "Mensagem apagada preservada",
                "Deleted message preserved",
            )
        }
        NotificationKind::ViewOnceCaptured => {
            tr(lang, "Mídia temporária arquivada", "Temporary media archived")
        }
        NotificationKind::DownloadComplete => {
            tr(lang, "Download concluído", "Download completed")
        }
        NotificationKind::UnfollowDetected => {
            tr(
                lang,
                "Alguém deixou de seguir você",
                "Someone unfollowed you",
            )
        }
        NotificationKind::System => {
            tr(lang, "Nova notificação", "New notification")
        }
    };

    let body = if privacy.hide_preview || body_clean.is_empty() {
        hidden_body.to_string()
    } else {
        body_clean.to_string()
    };

    FormattedNotification {
        title,
        body,
        suppress_sound,
        category,
        thread_url: input.thread_url.clone(),
    }
}

pub struct Notifier {
    throttle: Mutex<HashMap<String, Instant>>,
    throttle_window: RwLock<Duration>,
    dry_run: AtomicBool,
    recent_log: Mutex<Vec<FormattedNotification>>,
    language: RwLock<Language>,
}

impl Default for Notifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier {
    pub fn new() -> Self {
        Self::with_throttle_window(DEFAULT_THROTTLE_WINDOW)
    }

    pub fn with_throttle_window(window: Duration) -> Self {
        Self {
            throttle: Mutex::new(HashMap::new()),
            throttle_window: RwLock::new(window),
            dry_run: AtomicBool::new(false),
            recent_log: Mutex::new(Vec::new()),
            language: RwLock::new(Language::PtBr),
        }
    }

    /// Sets the language used for privacy-masked notification text.
    pub fn set_language(&self, language: Language) {
        if let Ok(mut guard) = self.language.write() {
            *guard = language;
        }
    }

    fn language(&self) -> Language {
        self.language.read().map(|g| *g).unwrap_or(Language::PtBr)
    }

    /// Enables dry-run mode (records formatted notifications without invoking D-Bus).
    pub fn set_dry_run(&self, dry_run: bool) {
        self.dry_run.store(dry_run, Ordering::Relaxed);
    }

    pub fn set_throttle_window(&self, window: Duration) {
        if let Ok(mut guard) = self.throttle_window.write() {
            *guard = window;
        }
    }

    pub fn clear_throttles(&self) {
        self.throttle
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    pub fn recent_dispatched(&self) -> Vec<FormattedNotification> {
        self.recent_log
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Convenience helper for simple one-shot notifications.
    pub fn notify_simple(&self, kind: NotificationKind, title: &str, body: &str) -> DispatchOutcome {
        let input = NotificationInput::new(kind, title, body);
        self.dispatch(&input, &NotificationPrivacy::default(), false, false)
    }

    /// Dispatches a notification without blocking the caller's UI thread.
    pub fn dispatch(
        &self,
        input: &NotificationInput,
        privacy: &NotificationPrivacy,
        dnd: bool,
        is_locked: bool,
    ) -> DispatchOutcome {
        self.dispatch_at(input, privacy, dnd, is_locked, Instant::now())
    }

    pub fn dispatch_at(
        &self,
        input: &NotificationInput,
        privacy: &NotificationPrivacy,
        dnd: bool,
        is_locked: bool,
        now: Instant,
    ) -> DispatchOutcome {
        if dnd {
            return DispatchOutcome::SuppressedDnd;
        }
        if !privacy.enabled {
            return DispatchOutcome::SuppressedDisabled;
        }

        let key = format!(
            "{:?}:{}",
            input.kind,
            input.sender.trim().to_ascii_lowercase()
        );
        let window = self
            .throttle_window
            .read()
            .map(|g| *g)
            .unwrap_or(DEFAULT_THROTTLE_WINDOW);

        if !window.is_zero() {
            let mut map = self.throttle.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(last) = map.get(&key)
                && now.saturating_duration_since(*last) < window
            {
                return DispatchOutcome::Throttled;
            }
            map.insert(key, now);
        }

        let mut effective_privacy = privacy.clone();
        effective_privacy.language = self.language();
        let formatted = format_notification(input, &effective_privacy, is_locked);
        self.record_recent(formatted.clone());

        if !self.dry_run.load(Ordering::Relaxed) {
            let to_send = formatted.clone();
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    send_via_notify_rust_async(&to_send).await;
                });
            } else {
                let _ = std::thread::Builder::new()
                    .name("instafast-notify".to_string())
                    .spawn(move || {
                        send_via_notify_rust_blocking(&to_send);
                    });
            }
        }

        DispatchOutcome::Sent(formatted)
    }

    fn record_recent(&self, item: FormattedNotification) {
        let mut log = self.recent_log.lock().unwrap_or_else(|p| p.into_inner());
        if log.len() >= MAX_RECORDED_LOG {
            log.remove(0);
        }
        log.push(item);
    }
}

fn build_notification(formatted: &FormattedNotification) -> Notification {
    let mut n = Notification::new();
    n.appname(APP_NOTIFICATION_NAME)
        .summary(&formatted.title)
        .body(&formatted.body)
        .icon("camera-photo")
        .timeout(Timeout::Milliseconds(5000));

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        n.hint(Hint::Category(formatted.category.to_string()));
        if formatted.suppress_sound {
            n.hint(Hint::SuppressSound(true));
        }
    }

    n
}

async fn send_via_notify_rust_async(formatted: &FormattedNotification) {
    let n = build_notification(formatted);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Err(err) = n.show_async().await {
            log::debug!("desktop notification failed: {err}");
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        if let Err(err) = n.show() {
            log::debug!("desktop notification failed: {err}");
        }
    }
}

fn send_via_notify_rust_blocking(formatted: &FormattedNotification) {
    let n = build_notification(formatted);
    if let Err(err) = n.show() {
        log::debug!("desktop notification failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_redacts_when_locked_or_private() {
        let input = NotificationInput::new(
            NotificationKind::DirectMessage,
            "@alice",
            "Segredo importante",
        );

        let locked = format_notification(&input, &NotificationPrivacy::default(), true);
        assert_eq!(locked.title, APP_NOTIFICATION_NAME);
        assert!(!locked.body.contains("Segredo"));

        let private = format_notification(
            &input,
            &NotificationPrivacy {
                enabled: true,
                hide_sender: true,
                hide_preview: true,
                mute_sound: true,
                ..Default::default()
            },
            false,
        );
        assert_eq!(private.title, APP_NOTIFICATION_NAME);
        assert!(!private.body.contains("Segredo"));
        assert!(private.suppress_sound);
    }

    #[test]
    fn notifier_throttles_and_respects_dnd() {
        let notifier = Notifier::with_throttle_window(Duration::from_secs(10));
        notifier.set_dry_run(true);

        let input = NotificationInput::new(NotificationKind::DownloadComplete, "Reels", "Salvo");
        let privacy = NotificationPrivacy::default();
        let t0 = Instant::now();

        assert_eq!(
            notifier.dispatch_at(&input, &privacy, true, false, t0),
            DispatchOutcome::SuppressedDnd
        );
        assert!(matches!(
            notifier.dispatch_at(&input, &privacy, false, false, t0),
            DispatchOutcome::Sent(_)
        ));
        assert_eq!(
            notifier.dispatch_at(&input, &privacy, false, false, t0 + Duration::from_secs(3)),
            DispatchOutcome::Throttled
        );
        assert!(matches!(
            notifier.dispatch_at(&input, &privacy, false, false, t0 + Duration::from_secs(11)),
            DispatchOutcome::Sent(_)
        ));
    }
}
