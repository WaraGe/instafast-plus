//! WebKit Content Blocker JSON rule generator (`WebKitUserContentFilterStore`).
//!
//! Emits strict WebKit-compliant trigger/action rules (ASCII disjunction-free
//! regex `url-filter`, valid `action.type` values `block` and `css-display-none`)
//! for Instagram ad blocking, telemetry suppression, and Ghost Mode network
//! filtering.

use crate::core::config::AppConfig;
use serde_json::{Value, json};

const INSTAGRAM_DOMAINS: &[&str] = &[
    "*instagram.com",
    "*cdninstagram.com",
    "*fbcdn.net",
    "*facebook.com",
];

fn block_rule(
    url_filter: &str,
    resource_types: Option<&[&str]>,
    if_domain: Option<&[&str]>,
) -> Value {
    let mut trigger = serde_json::Map::new();
    trigger.insert("url-filter".to_owned(), json!(url_filter));
    if let Some(types) = resource_types {
        trigger.insert("resource-type".to_owned(), json!(types));
    }
    if let Some(domains) = if_domain {
        trigger.insert("if-domain".to_owned(), json!(domains));
    }
    json!({
        "trigger": Value::Object(trigger),
        "action": {
            "type": "block"
        }
    })
}

fn css_hide_rule(url_filter: &str, selector: &str, if_domain: Option<&[&str]>) -> Value {
    let mut trigger = serde_json::Map::new();
    trigger.insert("url-filter".to_owned(), json!(url_filter));
    if let Some(domains) = if_domain {
        trigger.insert("if-domain".to_owned(), json!(domains));
    }
    json!({
        "trigger": Value::Object(trigger),
        "action": {
            "type": "css-display-none",
            "selector": selector
        }
    })
}

/// Builds the WebKit Content Blocker rule array for `config`.
///
/// Every emitted `url-filter` is strictly ASCII and avoids `|` disjunctions and
/// lookarounds because WebKit's content-blocker compiler rejects them.
pub fn build_rules(config: &AppConfig) -> Vec<Value> {
    let mut rules = Vec::new();

    let any_ad_block = config.block_feed_ads
        || config.block_story_ads
        || config.block_reels_ads
        || config.block_shopping_ads
        || config.hide_sponsored_posts;

    if any_ad_block {
        let telemetry_and_ad_endpoints = [
            r"^https?://[^/]*instagram\.com/logging_client_events",
            r"^https?://graph\.instagram\.com/logging_client_events",
            r"^https?://[^/]*instagram\.com/ajax/bz",
            r"^https?://[^/]*instagram\.com/[^?]*falco",
            r"^https?://[^/]*instagram\.com/api/v1/ads/",
            r"^https?://[^/]*instagram\.com/api/v1/ads_async/",
            r"^https?://[^/]*instagram\.com/ad_impression",
            r"^https?://[^/]*instagram\.com/ads/impression",
            r"^https?://[^/]*instagram\.com/ads/pixel",
            r"^https?://[^/]*instagram\.com/ads/measurement",
            r"^https?://pixel\.facebook\.com/",
            r"^https?://an\.facebook\.com/",
            r"^https?://[^/]*facebook\.com/tr\?",
            r"^https?://connect\.facebook\.net/signals/",
        ];
        for filter in telemetry_and_ad_endpoints {
            rules.push(block_rule(filter, Some(&["raw", "script", "image"]), None));
        }
    }

    if config.block_feed_ads || config.hide_sponsored_posts {
        let feed_ad_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/feed/injected_feed_units",
            r"^https?://[^/]*instagram\.com/api/v1/feed/sponsored",
            r"^https?://[^/]*instagram\.com/graphql/query/.*ad_feed",
        ];
        for filter in feed_ad_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
        rules.push(css_hide_rule(
            r"^https?://[^/]*instagram\.com/",
            r#"[data-ad-feed-item="true"], [data-if-ad-kind="feed"], [data-if-ad-kind="sponsored"]"#,
            Some(INSTAGRAM_DOMAINS),
        ));
    }

    if config.block_story_ads {
        let story_ad_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/feed/reels_ads",
            r"^https?://[^/]*instagram\.com/api/v1/stories/ads",
        ];
        for filter in story_ad_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
        rules.push(css_hide_rule(
            r"^https?://[^/]*instagram\.com/",
            r#"[data-if-ad-kind="story"], [data-story-ad="true"]"#,
            Some(INSTAGRAM_DOMAINS),
        ));
    }

    if config.block_reels_ads {
        let reels_ad_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/clips/ads",
            r"^https?://[^/]*instagram\.com/api/v1/clips/ad_impression",
        ];
        for filter in reels_ad_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
        rules.push(css_hide_rule(
            r"^https?://[^/]*instagram\.com/",
            r#"[data-if-ad-kind="reel"], [data-reel-ad="true"]"#,
            Some(INSTAGRAM_DOMAINS),
        ));
    }

    if config.block_shopping_ads {
        let shopping_ad_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/commerce/ads",
            r"^https?://[^/]*instagram\.com/api/v1/shopping/ads",
        ];
        for filter in shopping_ad_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
        rules.push(css_hide_rule(
            r"^https?://[^/]*instagram\.com/",
            r#"[data-if-ad-kind="shopping"], [data-shopping-tag="true"], a[href*="/shop/"]"#,
            Some(INSTAGRAM_DOMAINS),
        ));
    }

    // Ghost Story network blocking.
    if config.ghost_story {
        let story_seen_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/stories/reel/seen",
            r"^https?://[^/]*instagram\.com/api/v1/media/seen",
            r"^https?://[^/]*instagram\.com/stories/reel/seen",
        ];
        for filter in story_seen_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
    }

    // Ghost Live network blocking.
    if config.ghost_live {
        let live_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/live/[^/]+/heartbeat",
            r"^https?://[^/]*instagram\.com/api/v1/live/[^/]+/enter",
            r"^https?://[^/]*instagram\.com/api/v1/live/[^/]+/join",
        ];
        for filter in live_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
    }

    // Ghost Direct read receipts: if manual_mark_read is enabled, js_start handles
    // interception so window.__instafastMarkRead(threadId) can selectively replay.
    if config.ghost_direct && !config.manual_mark_read {
        let direct_seen_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/threads/[^/]+/items/[^/]+/seen",
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/threads/mark_seen",
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/.*seen",
        ];
        for filter in direct_seen_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
    }

    // Anti-Typing indicator blocking.
    if config.anti_typing {
        let typing_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/threads/[^/]+/broadcast/typing",
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/typing",
        ];
        for filter in typing_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
    }

    // Hide Online Status & Hide Last Activity blocking.
    if config.hide_online_status || config.hide_last_activity {
        let presence_filters = [
            r"^https?://[^/]*instagram\.com/api/v1/direct_v2/get_presence",
            r"^https?://[^/]*instagram\.com/api/v1/presence/",
            r"^https?://[^/]*instagram\.com/api/v1/accounts/set_presence",
            r"^https?://[^/]*instagram\.com/api/v1/activity_status/",
        ];
        for filter in presence_filters {
            rules.push(block_rule(
                filter,
                Some(&["raw"]),
                Some(INSTAGRAM_DOMAINS),
            ));
        }
    }

    rules
}

/// Serializes the active WebKit Content Blocker rule array as pretty JSON.
pub fn build_json(config: &AppConfig) -> String {
    let rules = build_rules(config);
    serde_json::to_string_pretty(&rules).unwrap_or_else(|_| "[]".to_owned())
}

/// Validates that a single JSON rule conforms to WebKit's strict content-blocker schema.
pub fn validate_rule_schema(rule: &Value) -> Result<(), String> {
    let obj = rule
        .as_object()
        .ok_or_else(|| "rule must be a JSON object".to_owned())?;
    let trigger = obj
        .get("trigger")
        .and_then(Value::as_object)
        .ok_or_else(|| "missing object field `trigger`".to_owned())?;
    let action = obj
        .get("action")
        .and_then(Value::as_object)
        .ok_or_else(|| "missing object field `action`".to_owned())?;

    let url_filter = trigger
        .get("url-filter")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing string field `trigger.url-filter`".to_owned())?;
    if url_filter.is_empty() {
        return Err("`trigger.url-filter` must not be empty".to_owned());
    }
    if !url_filter.is_ascii() {
        return Err(format!("`trigger.url-filter` must be ASCII: {url_filter}"));
    }
    if url_filter.contains('|') {
        return Err(format!(
            "`trigger.url-filter` uses unsupported WebKit disjunction `|`: {url_filter}"
        ));
    }
    if url_filter.contains("(?=") || url_filter.contains("(?!") || url_filter.contains("(?<") {
        return Err(format!(
            "`trigger.url-filter` uses unsupported lookaround regex: {url_filter}"
        ));
    }
    if let Err(err) = regex::Regex::new(url_filter) {
        return Err(format!("invalid regex in `url-filter`: {err}"));
    }

    if let Some(types) = trigger.get("resource-type") {
        let arr = types
            .as_array()
            .ok_or_else(|| "`trigger.resource-type` must be an array".to_owned())?;
        const ALLOWED: &[&str] = &[
            "document",
            "image",
            "style-sheet",
            "script",
            "font",
            "raw",
            "svg-document",
            "media",
            "popup",
        ];
        for item in arr {
            let s = item
                .as_str()
                .ok_or_else(|| "`resource-type` entries must be strings".to_owned())?;
            if !ALLOWED.contains(&s) {
                return Err(format!("unsupported `resource-type`: {s}"));
            }
        }
    }

    let action_type = action
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing string field `action.type`".to_owned())?;
    match action_type {
        "block" => Ok(()),
        "css-display-none" => {
            let sel = action
                .get("selector")
                .and_then(Value::as_str)
                .ok_or_else(|| "`css-display-none` action requires `selector`".to_owned())?;
            if sel.trim().is_empty() {
                return Err("`action.selector` must not be empty".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unsupported `action.type`: {other}")),
    }
}
