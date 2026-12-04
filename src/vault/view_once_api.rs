//! Opt-in, on-demand Instagram Mobile Private API (`i.instagram.com`) fallback client
//! for retrieving unseen Direct View-Once (`raven_media` / `visual_media`) items when
//! Instagram Web withholds media URLs.
//!
//! Safety guarantees:
//! - Never executes automatically or on timers; only called on explicit user action.
//! - Enforces a per-account cooldown (>= 15s by default) stamped before HTTP execution.
//! - Immediately trips a sticky per-account circuit breaker on HTTP 429 or any
//!   `challenge_required` / `checkpoint_required` / `login_required` / `feedback_required`
//!   signal so the account is never repeatedly probed.
//! - Never logs or exposes raw cookies, `Authorization` headers, or message bodies.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use reqwest::header::{ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, HeaderMap, HeaderName, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::core::config::{ProxyConfig, ProxyKind};

use super::anti_delete::normalize_view_mode;
use super::db::normalize_account_id;

pub const DEFAULT_MOBILE_API_BASE_URL: &str = "https://i.instagram.com";
pub const DEFAULT_COOLDOWN_SECS: u64 = 15;
pub const MOBILE_USER_AGENT: &str = "Instagram 454.0.0.54.77 Android (34/14; 480dpi; 1344x2992; Google/google; Pixel 8 Pro; husky; husky; en_US; 1105698528)";
pub const MOBILE_IG_APP_ID: &str = "567067343352427";
pub const MOBILE_IG_CAPABILITIES: &str = "3brTv10=";

const BREAKER_SIGNALS: &[&str] = &[
    "challenge_required",
    "checkpoint_required",
    "login_required",
    "feedback_required",
    "consent_required",
    "sentry_block",
];

/// Extracted Instagram cookies from WebKitGTK's per-account `CookieManager`.
/// `Debug` output is strictly redacted and never prints raw cookie values.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct InstagramSessionCookies {
    pub sessionid: Option<String>,
    pub ds_user_id: Option<String>,
    pub csrftoken: Option<String>,
    pub mid: Option<String>,
    pub rur: Option<String>,
    pub ig_did: Option<String>,
}

impl fmt::Debug for InstagramSessionCookies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn tag(v: &Option<String>) -> &'static str {
            if v.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                "<present>"
            } else {
                "<absent>"
            }
        }
        f.debug_struct("InstagramSessionCookies")
            .field("sessionid", &tag(&self.sessionid))
            .field("ds_user_id", &tag(&self.ds_user_id))
            .field("csrftoken", &tag(&self.csrftoken))
            .field("mid", &tag(&self.mid))
            .field("rur", &tag(&self.rur))
            .field("ig_did", &tag(&self.ig_did))
            .finish()
    }
}

#[derive(Serialize)]
struct Igt2Payload<'a> {
    ds_user_id: &'a str,
    sessionid: &'a str,
    should_use_header_over_cookies: bool,
}

impl InstagramSessionCookies {
    /// Builds an [`InstagramSessionCookies`] snapshot from `(name, value)` pairs.
    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut out = Self::default();
        for (k, v) in pairs {
            let val = v.as_ref().trim();
            if val.is_empty() {
                continue;
            }
            match k.as_ref().trim().to_ascii_lowercase().as_str() {
                "sessionid" => out.sessionid = Some(val.to_string()),
                "ds_user_id" => out.ds_user_id = Some(val.to_string()),
                "csrftoken" => out.csrftoken = Some(val.to_string()),
                "mid" => out.mid = Some(val.to_string()),
                "rur" => out.rur = Some(val.to_string()),
                "ig_did" => out.ig_did = Some(val.to_string()),
                _ => {}
            }
        }
        out
    }

    /// Returns `true` when both `sessionid` and `ds_user_id` are non-empty.
    pub fn has_auth_session(&self) -> bool {
        self.sessionid
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            && self
                .ds_user_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    /// Constructs the `Bearer IGT:2:<base64>` Authorization header value used by `i.instagram.com`.
    pub fn build_igt2_authorization(&self) -> Option<String> {
        let ds_user_id = self.ds_user_id.as_deref()?.trim();
        let sessionid = self.sessionid.as_deref()?.trim();
        if ds_user_id.is_empty() || sessionid.is_empty() {
            return None;
        }
        let payload = Igt2Payload {
            ds_user_id,
            sessionid,
            should_use_header_over_cookies: true,
        };
        let json = serde_json::to_string(&payload).ok()?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(json.as_bytes());
        Some(format!("Bearer IGT:2:{encoded}"))
    }
}

/// Extracted disappearing media item returned by the `direct_v2` mobile API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileViewOnceItem {
    pub capture_id: String,
    pub message_id: String,
    pub thread_id: String,
    pub thread_v2_id: Option<String>,
    pub sender: String,
    /// `"image"` | `"video"`
    pub media_type: String,
    /// `"once"` | `"replayable"` | `"permanent"`
    pub view_mode: String,
    pub media_url: String,
    pub fallback_url: Option<String>,
    pub dash_manifest: Option<String>,
    pub timestamp_ms: i64,
    pub seen_count: u32,
}

impl MobileViewOnceItem {
    /// Returns all known thread identifiers for this item (deduplicated).
    pub fn thread_aliases(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.thread_id.trim().is_empty() {
            out.push(self.thread_id.trim().to_string());
        }
        if let Some(v2) = self
            .thread_v2_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !out.iter().any(|x| x == v2)
        {
            out.push(v2.to_string());
        }
        out
    }
}

/// Structured outcome from a single on-demand mobile API lookup for a thread.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MobileFetchReport {
    pub matched_thread_id: Option<String>,
    pub matched_thread_v2_id: Option<String>,
    pub items: Vec<MobileViewOnceItem>,
    pub expired_or_seen_count: usize,
    pub sent_by_viewer_count: usize,
    pub thread_matched: bool,
}

/// Request parameters for [`ViewOnceMobileClient::fetch_unseen_for_thread`].
#[derive(Clone)]
pub struct MobileFetchRequest {
    pub account_id: String,
    pub thread_id: String,
    pub thread_aliases: Vec<String>,
    pub peer_hints: Vec<String>,
    pub cookies: InstagramSessionCookies,
    pub device_id: String,
    pub android_id: String,
    pub proxy: Option<ProxyConfig>,
}

impl fmt::Debug for MobileFetchRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MobileFetchRequest")
            .field("account_id", &self.account_id)
            .field("thread_id", &self.thread_id)
            .field("thread_aliases_count", &self.thread_aliases.len())
            .field("peer_hints_count", &self.peer_hints.len())
            .field("cookies", &self.cookies)
            .field("has_device_id", &!self.device_id.trim().is_empty())
            .field("has_android_id", &!self.android_id.trim().is_empty())
            .field("has_proxy", &self.proxy.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum MobileFetchError {
    #[error("missing required Instagram session cookies (sessionid / ds_user_id)")]
    MissingSession,
    #[error("mobile API fallback is on cooldown ({retry_after_secs}s remaining)")]
    CooldownActive { retry_after_secs: u64 },
    #[error("mobile API fallback paused by circuit breaker: {reason}")]
    CircuitBreakerTripped { reason: String },
    #[error("mobile API HTTP error {status}: {detail}")]
    HttpStatus { status: u16, detail: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("failed to parse mobile API response: {0}")]
    Parse(String),
}

#[derive(Debug, Default)]
struct AccountGuardState {
    last_request_at: Option<Instant>,
    breaker_reason: Option<String>,
}

/// Guarded, per-account cooldown & circuit-breaker client for read-only
/// `i.instagram.com/api/v1/direct_v2/` View-Once lookups.
#[derive(Clone)]
pub struct ViewOnceMobileClient {
    base_url: String,
    cooldown: Duration,
    guards: Arc<Mutex<HashMap<String, AccountGuardState>>>,
}

impl Default for ViewOnceMobileClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewOnceMobileClient {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_MOBILE_API_BASE_URL)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        let base = base_url.into().trim_end_matches('/').to_string();
        Self {
            base_url: base,
            cooldown: Duration::from_secs(DEFAULT_COOLDOWN_SECS),
            guards: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_cooldown(mut self, cooldown: Duration) -> Self {
        self.cooldown = cooldown;
        self
    }

    /// Returns the active circuit-breaker reason if tripped for `account_id`.
    pub fn is_circuit_breaker_tripped(&self, account_id: &str) -> Option<String> {
        let acc = normalize_account_id(account_id);
        self.guards
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(acc)
            .and_then(|g| g.breaker_reason.clone())
    }

    /// Returns remaining cooldown seconds (0 if ready) for `account_id`.
    pub fn cooldown_remaining_secs(&self, account_id: &str) -> u64 {
        let acc = normalize_account_id(account_id);
        let guard = self.guards.lock().unwrap_or_else(|p| p.into_inner());
        let Some(state) = guard.get(acc) else {
            return 0;
        };
        let Some(last) = state.last_request_at else {
            return 0;
        };
        let elapsed = last.elapsed();
        if elapsed >= self.cooldown {
            0
        } else {
            (self.cooldown - elapsed).as_secs().max(1)
        }
    }

    /// Clears cooldown and circuit-breaker state for `account_id` (intended for tests or account re-login).
    pub fn reset_account_guard(&self, account_id: &str) {
        let acc = normalize_account_id(account_id);
        self.guards
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(acc);
    }

    /// Builds the Android mobile API headers from WebKitGTK session cookies and stable account device IDs.
    pub fn build_mobile_headers(
        cookies: &InstagramSessionCookies,
        device_id: &str,
        android_id: &str,
    ) -> Result<HeaderMap, MobileFetchError> {
        let auth = cookies
            .build_igt2_authorization()
            .ok_or(MobileFetchError::MissingSession)?;
        let ds_user_id = cookies
            .ds_user_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(MobileFetchError::MissingSession)?;

        let mut headers = HeaderMap::new();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&auth).map_err(|_| MobileFetchError::MissingSession)?,
        );
        headers.insert(USER_AGENT, HeaderValue::from_static(MOBILE_USER_AGENT));
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("pt-BR,en-US;q=0.9"),
        );
        headers.insert(
            HeaderName::from_static("x-ig-app-id"),
            HeaderValue::from_static(MOBILE_IG_APP_ID),
        );
        headers.insert(
            HeaderName::from_static("x-ig-capabilities"),
            HeaderValue::from_static(MOBILE_IG_CAPABILITIES),
        );
        if let Ok(val) = HeaderValue::from_str(ds_user_id) {
            headers.insert(HeaderName::from_static("ig-u-ds-user-id"), val.clone());
            headers.insert(HeaderName::from_static("ig-intended-user-id"), val);
        }
        if !device_id.trim().is_empty()
            && let Ok(val) = HeaderValue::from_str(device_id.trim())
        {
            headers.insert(HeaderName::from_static("x-ig-device-id"), val);
        }
        if !android_id.trim().is_empty()
            && let Ok(val) = HeaderValue::from_str(android_id.trim())
        {
            headers.insert(HeaderName::from_static("x-ig-android-id"), val);
        }
        if let Some(mid) = cookies
            .mid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(val) = HeaderValue::from_str(mid)
        {
            headers.insert(HeaderName::from_static("x-mid"), val);
        }
        if let Some(rur) = cookies
            .rur
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(val) = HeaderValue::from_str(rur)
        {
            headers.insert(HeaderName::from_static("ig-u-rur"), val);
        }
        if let Some(csrf) = cookies
            .csrftoken
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(val) = HeaderValue::from_str(csrf)
        {
            headers.insert(HeaderName::from_static("x-csrftoken"), val);
        }

        Ok(headers)
    }

    /// Performs a read-only on-demand fetch for unseen View-Once items in the requested thread.
    /// Does NOT mark any message as seen.
    pub async fn fetch_unseen_for_thread(
        &self,
        req: &MobileFetchRequest,
    ) -> Result<MobileFetchReport, MobileFetchError> {
        if !req.cookies.has_auth_session() {
            return Err(MobileFetchError::MissingSession);
        }

        let acc = normalize_account_id(&req.account_id).to_string();
        self.acquire_guard_slot(&acc)?;

        let headers = Self::build_mobile_headers(&req.cookies, &req.device_id, &req.android_id)?;
        let client = build_mobile_http_client(req.proxy.as_ref())?;

        // Step 1: Single lightweight inbox fetch (returns latest 10 messages across active threads).
        let inbox_url = format!(
            "{}/api/v1/direct_v2/inbox/?visual_message_return_type=unseen&persistentBadging=true&limit=10&thread_message_limit=10&fetch_reason=manual_refresh",
            self.base_url
        );
        let inbox_json = self.get_checked_json(&client, &acc, &inbox_url, &headers).await?;

        let candidate_ids = collect_candidate_ids(&req.thread_id, &req.thread_aliases);
        let normalized_peers = normalize_peer_hints(&req.peer_hints);

        let threads = inbox_json
            .get("inbox")
            .and_then(|v| v.get("threads"))
            .and_then(Value::as_array);

        if let Some(threads_arr) = threads
            && let Some(matched) = find_matching_thread(threads_arr, &candidate_ids, &normalized_peers)
        {
            let report = extract_report_from_thread(matched);
            if !report.items.is_empty()
                || report.expired_or_seen_count > 0
                || report.sent_by_viewer_count > 0
            {
                return Ok(report);
            }

            // Thread matched in inbox, but the disappearing item may be older than the last 10 messages.
            if let Some(real_tid) = report
                .matched_thread_id
                .as_deref()
                .filter(|id| is_long_direct_v2_thread_id(id))
            {
                let thread_url = format!(
                    "{}/api/v1/direct_v2/threads/{}/?visual_message_return_type=unseen&direction=older&limit=20",
                    self.base_url, real_tid
                );
                let thread_json = self.get_checked_json(&client, &acc, &thread_url, &headers).await?;
                if let Some(thread_obj) = thread_json.get("thread") {
                    return Ok(extract_report_from_thread(thread_obj));
                }
            }
            return Ok(report);
        }

        // Step 2: Optional single thread GET only when inbox didn't contain the thread AND a 30+ digit direct_v2 thread_id alias is known.
        if let Some(long_tid) = candidate_ids
            .iter()
            .find(|id| is_long_direct_v2_thread_id(id))
        {
            let thread_url = format!(
                "{}/api/v1/direct_v2/threads/{}/?visual_message_return_type=unseen&direction=older&limit=20",
                self.base_url, long_tid
            );
            let thread_json = self.get_checked_json(&client, &acc, &thread_url, &headers).await?;
            if let Some(thread_obj) = thread_json.get("thread") {
                return Ok(extract_report_from_thread(thread_obj));
            }
        }

        Ok(MobileFetchReport::default())
    }

    fn acquire_guard_slot(&self, account_id: &str) -> Result<(), MobileFetchError> {
        let mut guards = self.guards.lock().unwrap_or_else(|p| p.into_inner());
        let entry = guards.entry(account_id.to_string()).or_default();

        if let Some(reason) = &entry.breaker_reason {
            return Err(MobileFetchError::CircuitBreakerTripped {
                reason: reason.clone(),
            });
        }

        if let Some(last) = entry.last_request_at {
            let elapsed = last.elapsed();
            if elapsed < self.cooldown {
                let remaining = (self.cooldown - elapsed).as_secs().max(1);
                return Err(MobileFetchError::CooldownActive {
                    retry_after_secs: remaining,
                });
            }
        }

        entry.last_request_at = Some(Instant::now());
        Ok(())
    }

    fn trip_breaker(&self, account_id: &str, reason: String) -> MobileFetchError {
        let mut guards = self.guards.lock().unwrap_or_else(|p| p.into_inner());
        let entry = guards.entry(account_id.to_string()).or_default();
        entry.breaker_reason = Some(reason.clone());
        MobileFetchError::CircuitBreakerTripped { reason }
    }

    async fn get_checked_json(
        &self,
        client: &reqwest::Client,
        account_id: &str,
        url: &str,
        headers: &HeaderMap,
    ) -> Result<Value, MobileFetchError> {
        let resp = client
            .get(url)
            .headers(headers.clone())
            .send()
            .await
            .map_err(|e| MobileFetchError::Network(e.to_string()))?;

        let status = resp.status().as_u16();
        let body = resp
            .text()
            .await
            .map_err(|e| MobileFetchError::Network(e.to_string()))?;

        if status == 429 {
            return Err(self.trip_breaker(account_id, "HTTP 429 rate limited".to_string()));
        }

        if let Some(signal) = detect_breaker_signal(&body) {
            return Err(self.trip_breaker(account_id, format!("HTTP {status} ({signal})")));
        }

        if !(200..300).contains(&status) {
            let detail = extract_safe_error_detail(&body);
            return Err(MobileFetchError::HttpStatus { status, detail });
        }

        let parsed: Value = serde_json::from_str(&body)
            .map_err(|e| MobileFetchError::Parse(format!("invalid JSON: {e}")))?;

        if parsed
            .get("require_login")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Err(self.trip_breaker(account_id, "require_login".to_string()));
        }

        Ok(parsed)
    }
}

fn build_mobile_http_client(proxy: Option<&ProxyConfig>) -> Result<reqwest::Client, MobileFetchError> {
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::limited(5));

    if let Some(p) = proxy {
        match p.kind {
            ProxyKind::Direct => {
                builder = builder.no_proxy();
            }
            ProxyKind::Http | ProxyKind::Https | ProxyKind::Socks5 => {
                if let Some(uri) = p.to_uri() {
                    let req_proxy = reqwest::Proxy::all(&uri)
                        .map_err(|e| MobileFetchError::Network(e.to_string()))?;
                    builder = builder.proxy(req_proxy);
                }
            }
            ProxyKind::System => {}
        }
    }

    builder
        .build()
        .map_err(|e| MobileFetchError::Network(e.to_string()))
}

fn detect_breaker_signal(body: &str) -> Option<&'static str> {
    let lower = body.to_ascii_lowercase();
    for sig in BREAKER_SIGNALS {
        if lower.contains(sig) {
            return Some(*sig);
        }
    }
    if lower.contains("\"require_login\":true") || lower.contains("\"require_login\": true") {
        return Some("login_required");
    }
    None
}

fn extract_safe_error_detail(body: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = val.get("message").and_then(Value::as_str)
            && !msg.trim().is_empty()
        {
            return msg.trim().chars().take(120).collect();
        }
        if let Some(status) = val.get("status").and_then(Value::as_str)
            && !status.trim().is_empty()
        {
            return status.trim().chars().take(120).collect();
        }
    }
    "unexpected response".to_string()
}

fn collect_candidate_ids(thread_id: &str, aliases: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut push_clean = |raw: &str| {
        let s = raw.trim();
        if s.is_empty() {
            return;
        }
        if !out.iter().any(|existing| existing == s) {
            out.push(s.to_string());
        }
    };
    push_clean(thread_id);
    for a in aliases {
        push_clean(a);
    }
    out
}

fn normalize_peer_hints(hints: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for h in hints {
        let norm = h.trim().trim_start_matches('@').to_ascii_lowercase();
        if !norm.is_empty() && !out.iter().any(|x| x == &norm) {
            out.push(norm);
        }
    }
    out
}

/// Returns `true` for long numeric `direct_v2` `thread_id` values (~30-38 digits)
/// as opposed to shorter ~17-digit `thread_v2_id` / `thread_fbid` identifiers.
pub fn is_long_direct_v2_thread_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.len() >= 25 && trimmed.bytes().all(|b| b.is_ascii_digit())
}

fn json_id_as_string(val: Option<&Value>) -> Option<String> {
    match val? {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn find_matching_thread<'a>(
    threads: &'a [Value],
    candidate_ids: &[String],
    peer_hints: &[String],
) -> Option<&'a Value> {
    // Pass 1: exact match against thread_v2_id or thread_id
    for t in threads {
        let tid = json_id_as_string(t.get("thread_id"));
        let tv2 = json_id_as_string(t.get("thread_v2_id"));
        if candidate_ids.iter().any(|cand| {
            tid.as_deref() == Some(cand.as_str()) || tv2.as_deref() == Some(cand.as_str())
        }) {
            return Some(t);
        }
    }

    // Pass 2: peer username match (preferring 1:1 chats over groups)
    if !peer_hints.is_empty() {
        let mut group_fallback: Option<&'a Value> = None;
        for t in threads {
            let Some(users) = t.get("users").and_then(Value::as_array) else {
                continue;
            };
            let matches_peer = users.iter().any(|u| {
                u.get("username")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().trim_start_matches('@').to_ascii_lowercase())
                    .is_some_and(|uname| peer_hints.iter().any(|h| h == &uname))
            });
            if matches_peer {
                if users.len() == 1 {
                    return Some(t);
                }
                if group_fallback.is_none() {
                    group_fallback = Some(t);
                }
            }
        }
        if group_fallback.is_some() {
            return group_fallback;
        }
    }

    None
}

fn extract_report_from_thread(thread: &Value) -> MobileFetchReport {
    let thread_id = json_id_as_string(thread.get("thread_id")).unwrap_or_default();
    let thread_v2_id = json_id_as_string(thread.get("thread_v2_id"));

    let mut user_map: HashMap<String, String> = HashMap::new();
    if let Some(users) = thread.get("users").and_then(Value::as_array) {
        for u in users {
            let uid = json_id_as_string(u.get("pk")).or_else(|| json_id_as_string(u.get("id")));
            let uname = u
                .get("username")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if let (Some(id), Some(name)) = (uid, uname) {
                user_map.insert(id, name.to_string());
            }
        }
    }

    let mut report = MobileFetchReport {
        matched_thread_id: (!thread_id.is_empty()).then(|| thread_id.clone()),
        matched_thread_v2_id: thread_v2_id.clone(),
        items: Vec::new(),
        expired_or_seen_count: 0,
        sent_by_viewer_count: 0,
        thread_matched: true,
    };

    let Some(items) = thread.get("items").and_then(Value::as_array) else {
        return report;
    };

    for (idx, item) in items.iter().enumerate() {
        let item_type = item
            .get("item_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let vm = item
            .get("visual_media")
            .or_else(|| item.get("raven_media"));

        let is_raven = item_type == "raven_media" || item_type == "visual_media" || vm.is_some();
        if !is_raven {
            continue;
        }

        let is_sent_by_viewer = item
            .get("is_sent_by_viewer")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let vm_obj = vm.unwrap_or(item);
        let media = vm_obj.get("media").unwrap_or(vm_obj);

        let (video_primary, video_fallback) = pick_top_two_candidates(media.get("video_versions"));
        let (image_primary, image_fallback) = pick_top_two_candidates(
            media
                .get("image_versions2")
                .and_then(|v| v.get("candidates")),
        );
        let dash_manifest = media
            .get("video_dash_manifest")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let raw_media_type = media.get("media_type").and_then(Value::as_i64).unwrap_or(0);
        let is_video =
            raw_media_type == 2 || video_primary.is_some() || dash_manifest.is_some();

        let (media_url, fallback_url) = if is_video {
            let primary = video_primary.unwrap_or_default();
            let fb = video_fallback.or(image_primary);
            (primary, fb)
        } else {
            let primary = image_primary.unwrap_or_default();
            (primary, image_fallback)
        };

        if media_url.is_empty() && dash_manifest.is_none() {
            if is_sent_by_viewer {
                report.sent_by_viewer_count += 1;
            } else {
                report.expired_or_seen_count += 1;
            }
            continue;
        }

        let message_id = json_id_as_string(item.get("message_id"))
            .or_else(|| json_id_as_string(item.get("item_id")))
            .unwrap_or_else(|| format!("vo_mobile_{idx}"));
        let capture_id = message_id.clone();

        let sender_id = json_id_as_string(item.get("user_id")).unwrap_or_default();
        let sender = user_map
            .get(&sender_id)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if sender_id.is_empty() {
                    "direct_user".to_string()
                } else {
                    sender_id
                }
            });

        let view_mode = normalize_view_mode(
            vm_obj
                .get("view_mode")
                .and_then(Value::as_str)
                .or_else(|| item.get("view_mode").and_then(Value::as_str)),
        );
        let seen_count = vm_obj
            .get("seen_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        let timestamp_ms = normalize_timestamp_ms(item.get("timestamp"));

        report.items.push(MobileViewOnceItem {
            capture_id,
            message_id,
            thread_id: thread_id.clone(),
            thread_v2_id: thread_v2_id.clone(),
            sender,
            media_type: if is_video {
                "video".to_string()
            } else {
                "image".to_string()
            },
            view_mode,
            media_url,
            fallback_url,
            dash_manifest,
            timestamp_ms,
            seen_count,
        });
    }

    report
        .items
        .sort_by_key(|item| std::cmp::Reverse(item.timestamp_ms));
    report
}

fn pick_top_two_candidates(arr: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some(list) = arr.and_then(Value::as_array) else {
        return (None, None);
    };
    let mut scored: Vec<(u64, String)> = Vec::new();
    for c in list {
        let Some(url) = c
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let w = c.get("width").and_then(Value::as_u64).unwrap_or(0);
        let h = c.get("height").and_then(Value::as_u64).unwrap_or(1);
        let score = w.saturating_mul(h);
        if !scored.iter().any(|(_, existing)| existing == url) {
            scored.push((score, url.to_string()));
        }
    }
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let first = scored.first().map(|(_, u)| u.clone());
    let second = scored.get(1).map(|(_, u)| u.clone());
    (first, second)
}

fn normalize_timestamp_ms(val: Option<&Value>) -> i64 {
    let raw = match val {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    if raw <= 0 {
        return chrono::Utc::now().timestamp_millis();
    }
    // direct_v2 timestamps are microseconds (16 digits); convert to ms.
    if raw > 10_000_000_000_000 {
        raw / 1000
    } else if raw < 10_000_000_000 {
        raw * 1000
    } else {
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn sample_cookies() -> InstagramSessionCookies {
        InstagramSessionCookies::from_pairs([
            ("sessionid", "SECRET_SESSION_TOKEN_999"),
            ("ds_user_id", "123456789"),
            ("csrftoken", "SECRET_CSRF_ABC"),
            ("mid", "MID_XYZ_001"),
            ("rur", "RVA,123456789,1800000000:01f7abc"),
            ("ig_did", "IG-DID-UUID"),
        ])
    }

    #[test]
    fn session_cookies_debug_is_redacted_and_builds_valid_igt2_header() {
        let cookies = sample_cookies();
        let dbg = format!("{cookies:?}");
        assert!(!dbg.contains("SECRET_SESSION_TOKEN_999"));
        assert!(!dbg.contains("SECRET_CSRF_ABC"));
        assert!(!dbg.contains("123456789"));
        assert!(dbg.contains("<present>"));

        let auth = cookies
            .build_igt2_authorization()
            .expect("auth header");
        let b64 = auth
            .strip_prefix("Bearer IGT:2:")
            .expect("Bearer IGT:2: prefix");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .expect("valid base64");
        let parsed: Value = serde_json::from_slice(&decoded).expect("valid json");
        assert_eq!(parsed["ds_user_id"], "123456789");
        assert_eq!(parsed["sessionid"], "SECRET_SESSION_TOKEN_999");
        assert_eq!(parsed["should_use_header_over_cookies"], true);

        let headers = ViewOnceMobileClient::build_mobile_headers(
            &cookies,
            "11111111-2222-4333-8444-555555555555",
            "android-0123456789abcdef",
        )
        .expect("headers");
        assert_eq!(headers.get("x-ig-app-id").unwrap(), MOBILE_IG_APP_ID);
        assert_eq!(
            headers.get("x-ig-capabilities").unwrap(),
            MOBILE_IG_CAPABILITIES
        );
        assert_eq!(headers.get("ig-u-ds-user-id").unwrap(), "123456789");
        assert_eq!(headers.get("ig-intended-user-id").unwrap(), "123456789");
        assert_eq!(headers.get("x-mid").unwrap(), "MID_XYZ_001");
        assert_eq!(
            headers.get("x-ig-device-id").unwrap(),
            "11111111-2222-4333-8444-555555555555"
        );
        assert_eq!(
            headers.get("x-ig-android-id").unwrap(),
            "android-0123456789abcdef"
        );
        assert_eq!(headers.get(USER_AGENT).unwrap(), MOBILE_USER_AGENT);
    }

    async fn spawn_mock_server(
        responses: Vec<(u16, String)>,
    ) -> (std::net::SocketAddr, Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let seen_reqs = Arc::new(Mutex::new(Vec::new()));
        let hits_c = Arc::clone(&hits);
        let reqs_c = Arc::clone(&seen_reqs);

        tokio::spawn(async move {
            for (status, body) in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                hits_c.fetch_add(1, Ordering::SeqCst);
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
                reqs_c
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&raw).to_string());

                let reason = match status {
                    200 => "OK",
                    400 => "Bad Request",
                    429 => "Too Many Requests",
                    _ => "Error",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        (addr, hits, seen_reqs)
    }

    #[tokio::test]
    async fn mock_inbox_matches_thread_v2_and_peer_and_extracts_raven_media() {
        let inbox_json = serde_json::json!({
            "status": "ok",
            "inbox": {
                "threads": [
                    {
                        "thread_id": "340282366841710300949128115000000000001",
                        "thread_v2_id": "17840000000000001",
                        "users": [
                            { "pk": "9001", "username": "alice.dev" }
                        ],
                        "items": [
                            {
                                "item_id": "item_photo_1",
                                "message_id": "mid.$photo_1",
                                "item_type": "raven_media",
                                "user_id": 9001,
                                "timestamp": 1792053266326758i64,
                                "is_sent_by_viewer": false,
                                "visual_media": {
                                    "view_mode": "once",
                                    "seen_count": 0,
                                    "media": {
                                        "media_type": 1,
                                        "image_versions2": {
                                            "candidates": [
                                                { "url": "https://scontent.cdninstagram.com/small.jpg", "width": 320, "height": 480 },
                                                { "url": "https://scontent.cdninstagram.com/full.jpg", "width": 1278, "height": 2272 }
                                            ]
                                        }
                                    }
                                }
                            },
                            {
                                "item_id": "item_video_2",
                                "message_id": "mid.$video_2",
                                "item_type": "raven_media",
                                "user_id": 9001,
                                "timestamp": 1792053300000000i64,
                                "is_sent_by_viewer": false,
                                "visual_media": {
                                    "view_mode": "replayable",
                                    "seen_count": 1,
                                    "media": {
                                        "media_type": 2,
                                        "video_versions": [
                                            { "url": "https://video.cdninstagram.com/sd.mp4", "width": 360, "height": 640 },
                                            { "url": "https://video.cdninstagram.com/hd.mp4", "width": 720, "height": 1280 }
                                        ],
                                        "video_dash_manifest": "<MPD></MPD>"
                                    }
                                }
                            },
                            {
                                "item_id": "item_expired_3",
                                "message_id": "mid.$expired_3",
                                "item_type": "raven_media",
                                "user_id": 9001,
                                "timestamp": 1792053100000000i64,
                                "is_sent_by_viewer": false,
                                "visual_media": {
                                    "view_mode": "once",
                                    "seen_count": 1,
                                    "media": { "media_type": 1 }
                                }
                            },
                            {
                                "item_id": "item_self_4",
                                "message_id": "mid.$self_4",
                                "item_type": "raven_media",
                                "user_id": 123456789,
                                "timestamp": 1792053000000000i64,
                                "is_sent_by_viewer": true,
                                "visual_media": {
                                    "view_mode": "once",
                                    "seen_count": 0,
                                    "media": { "media_type": 1 }
                                }
                            }
                        ]
                    }
                ]
            }
        });

        let (addr, _hits, seen_reqs) =
            spawn_mock_server(vec![(200, inbox_json.to_string()), (200, inbox_json.to_string())])
                .await;

        let client = ViewOnceMobileClient::with_base_url(format!("http://{addr}"))
            .with_cooldown(Duration::from_secs(15));

        let req = MobileFetchRequest {
            account_id: "primary".to_string(),
            thread_id: "17840000000000001".to_string(),
            thread_aliases: Vec::new(),
            peer_hints: Vec::new(),
            cookies: sample_cookies(),
            device_id: "11111111-2222-4333-8444-555555555555".to_string(),
            android_id: "android-0123456789abcdef".to_string(),
            proxy: None,
        };

        let report = client.fetch_unseen_for_thread(&req).await.unwrap();
        assert!(report.thread_matched);
        assert_eq!(
            report.matched_thread_id.as_deref(),
            Some("340282366841710300949128115000000000001")
        );
        assert_eq!(
            report.matched_thread_v2_id.as_deref(),
            Some("17840000000000001")
        );
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.expired_or_seen_count, 1);
        assert_eq!(report.sent_by_viewer_count, 1);

        // Newest first (video_2 then photo_1)
        assert_eq!(report.items[0].capture_id, "mid.$video_2");
        assert_eq!(report.items[0].media_type, "video");
        assert_eq!(report.items[0].view_mode, "replayable");
        assert_eq!(
            report.items[0].media_url,
            "https://video.cdninstagram.com/hd.mp4"
        );
        assert_eq!(
            report.items[0].fallback_url.as_deref(),
            Some("https://video.cdninstagram.com/sd.mp4")
        );
        assert_eq!(report.items[0].dash_manifest.as_deref(), Some("<MPD></MPD>"));
        assert_eq!(report.items[0].sender, "alice.dev");
        assert_eq!(report.items[0].timestamp_ms, 1_792_053_300_000);

        assert_eq!(report.items[1].capture_id, "mid.$photo_1");
        assert_eq!(report.items[1].media_type, "image");
        assert_eq!(report.items[1].view_mode, "once");
        assert_eq!(
            report.items[1].media_url,
            "https://scontent.cdninstagram.com/full.jpg"
        );
        assert_eq!(
            report.items[1].fallback_url.as_deref(),
            Some("https://scontent.cdninstagram.com/small.jpg")
        );

        // Verify immediate second call is blocked by cooldown
        let err = client.fetch_unseen_for_thread(&req).await.unwrap_err();
        assert!(matches!(err, MobileFetchError::CooldownActive { retry_after_secs } if retry_after_secs >= 1));

        // Peer-hint fallback works on a separate account (no cooldown on acc-2)
        let req_peer = MobileFetchRequest {
            account_id: "acc-2".to_string(),
            thread_id: "unknown_url_id".to_string(),
            thread_aliases: Vec::new(),
            peer_hints: vec!["@Alice.Dev".to_string()],
            ..req
        };
        let peer_report = client.fetch_unseen_for_thread(&req_peer).await.unwrap();
        assert!(peer_report.thread_matched);
        assert_eq!(peer_report.items.len(), 2);

        let raw_reqs = seen_reqs.lock().unwrap();
        assert!(raw_reqs[0].contains("visual_message_return_type=unseen"));
        assert!(raw_reqs[0].contains("fetch_reason=manual_refresh"));
    }

    #[tokio::test]
    async fn circuit_breaker_trips_on_challenge_and_429_and_blocks_further_http() {
        let (addr_challenge, hits_c, _) = spawn_mock_server(vec![(
            400,
            r#"{"message":"challenge_required","status":"fail"}"#.to_string(),
        )])
        .await;

        let client = ViewOnceMobileClient::with_base_url(format!("http://{addr_challenge}"))
            .with_cooldown(Duration::from_millis(0));

        let req = MobileFetchRequest {
            account_id: "primary".to_string(),
            thread_id: "17840000000000001".to_string(),
            thread_aliases: Vec::new(),
            peer_hints: Vec::new(),
            cookies: sample_cookies(),
            device_id: "11111111-2222-4333-8444-555555555555".to_string(),
            android_id: "android-0123456789abcdef".to_string(),
            proxy: None,
        };

        let first = client.fetch_unseen_for_thread(&req).await.unwrap_err();
        assert!(matches!(
            first,
            MobileFetchError::CircuitBreakerTripped { ref reason } if reason.contains("challenge_required")
        ));
        assert!(client.is_circuit_breaker_tripped("primary").is_some());
        assert_eq!(hits_c.load(Ordering::SeqCst), 1);

        // Subsequent request is rejected immediately without any network call
        let second = client.fetch_unseen_for_thread(&req).await.unwrap_err();
        assert!(matches!(second, MobileFetchError::CircuitBreakerTripped { .. }));
        assert_eq!(hits_c.load(Ordering::SeqCst), 1);

        // HTTP 429 also trips circuit breaker
        let (addr_429, hits_429, _) =
            spawn_mock_server(vec![(429, r#"{"message":"Please wait"}"#.to_string())]).await;
        let client_429 = ViewOnceMobileClient::with_base_url(format!("http://{addr_429}"))
            .with_cooldown(Duration::from_millis(0));
        let err_429 = client_429.fetch_unseen_for_thread(&req).await.unwrap_err();
        assert!(matches!(
            err_429,
            MobileFetchError::CircuitBreakerTripped { ref reason } if reason.contains("429")
        ));
        assert_eq!(hits_429.load(Ordering::SeqCst), 1);

        // Verify checkpoint_required, login_required, and feedback_required all trip the breaker
        for sig in ["checkpoint_required", "login_required", "feedback_required"] {
            let (addr_sig, _, _) =
                spawn_mock_server(vec![(400, format!(r#"{{"message":"{sig}","status":"fail"}}"#))])
                    .await;
            let client_sig = ViewOnceMobileClient::with_base_url(format!("http://{addr_sig}"))
                .with_cooldown(Duration::from_millis(0));
            let err = client_sig.fetch_unseen_for_thread(&req).await.unwrap_err();
            assert!(matches!(
                err,
                MobileFetchError::CircuitBreakerTripped { ref reason } if reason.contains(sig)
            ));
        }
    }

    #[tokio::test]
    async fn falls_back_to_direct_v2_thread_endpoint_when_long_thread_id_alias_known() {
        let long_tid = "340282366841710300949128115000000000099";
        let empty_inbox = serde_json::json!({
            "status": "ok",
            "inbox": { "threads": [] }
        });
        let thread_resp = serde_json::json!({
            "status": "ok",
            "thread": {
                "thread_id": long_tid,
                "thread_v2_id": "17840000000000099",
                "users": [{ "pk": "42", "username": "bob.rust" }],
                "items": [{
                    "item_id": "item_dash_1",
                    "message_id": "mid.$dash_1",
                    "item_type": "raven_media",
                    "user_id": 42,
                    "timestamp": 1792053400000000i64,
                    "is_sent_by_viewer": false,
                    "visual_media": {
                        "view_mode": "permanent",
                        "seen_count": 0,
                        "media": {
                            "media_type": 2,
                            "video_dash_manifest": "<MPD><BaseURL>https://video.xx.fbcdn.net/only_dash.mp4</BaseURL></MPD>"
                        }
                    }
                }]
            }
        });

        let (addr, hits, seen_reqs) = spawn_mock_server(vec![
            (200, empty_inbox.to_string()),
            (200, thread_resp.to_string()),
        ])
        .await;

        let client = ViewOnceMobileClient::with_base_url(format!("http://{addr}"))
            .with_cooldown(Duration::from_millis(0));

        let req = MobileFetchRequest {
            account_id: "primary".to_string(),
            thread_id: "17840000000000099".to_string(),
            thread_aliases: vec![long_tid.to_string()],
            peer_hints: Vec::new(),
            cookies: sample_cookies(),
            device_id: "11111111-2222-4333-8444-555555555555".to_string(),
            android_id: "android-0123456789abcdef".to_string(),
            proxy: None,
        };

        let report = client.fetch_unseen_for_thread(&req).await.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert!(report.thread_matched);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].capture_id, "mid.$dash_1");
        assert_eq!(report.items[0].view_mode, "permanent");
        assert_eq!(report.items[0].media_type, "video");
        assert!(report.items[0].dash_manifest.is_some());

        let reqs = seen_reqs.lock().unwrap();
        assert!(reqs[1].contains(&format!("/api/v1/direct_v2/threads/{long_tid}/")));
    }
}
