//! Pure-Rust Instagram redirect unwrapper and tracking parameter scrubber.

use url::Url;

/// Maximum recursive unwrap depth to prevent redirect loops.
const MAX_UNWRAP_DEPTH: usize = 5;

/// Exact query parameter keys (case-insensitive) stripped from cleaned URLs.
const TRACKING_EXACT_KEYS: &[&str] = &[
    "igshid",
    "igsh",
    "img_index",
    "fbclid",
    "gclid",
    "mc_cid",
    "mc_eid",
    "ref",
    "ref_src",
    "ref_url",
    "hl_ref",
    "e",
    "s",
    "__tn__",
    "mibextid",
    "sfnsn",
    "share_url",
    "notif_id",
    "notif_t",
];

/// Returns `true` if `host` is a dedicated Instagram / Meta outbound redirect shim.
pub fn is_instagram_redirect_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "l.instagram.com" | "lm.instagram.com" | "l.facebook.com" | "lm.facebook.com"
    )
}

/// Returns `true` if `key` is a tracking query parameter that should be stripped.
pub fn is_tracking_param(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("utm_") || lower.starts_with("__cft__") {
        return true;
    }
    TRACKING_EXACT_KEYS.contains(&lower.as_str())
}

/// Attempts one layer of unwrapping for Instagram outbound redirect links
/// (`l.instagram.com/?u=...`, `l.instagram.com/l.php?u=...`, or `/linkshim/?u=...`).
pub fn unwrap_redirect_once(raw: &str) -> Option<String> {
    let url = Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path();

    let is_shim = is_instagram_redirect_host(&host)
        || ((host == "instagram.com" || host.ends_with(".instagram.com"))
            && (path == "/l.php" || path.starts_with("/linkshim")));

    if !is_shim {
        return None;
    }

    let target = url
        .query_pairs()
        .find(|(k, _)| k == "u")
        .map(|(_, v)| v.into_owned())?;

    // Only unwrap to valid HTTP(S) destinations to prevent javascript:/file: injection.
    let parsed_target = Url::parse(&target).ok()?;
    if !matches!(parsed_target.scheme(), "http" | "https") {
        return None;
    }
    Some(parsed_target.into())
}

/// Recursively unwraps Instagram redirect wrappers and strips tracking query
/// parameters (`igshid`, `igsh`, `fbclid`, `utm_*`, etc.). Preserves legitimate
/// parameters and fragments.
pub fn clean_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut current = trimmed.to_owned();
    for _ in 0..MAX_UNWRAP_DEPTH {
        match unwrap_redirect_once(&current) {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }

    let Ok(mut url) = Url::parse(&current) else {
        return current;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return current;
    }

    if url.query().is_some() {
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(k, _)| !is_tracking_param(k))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();

        if kept.is_empty() {
            url.set_query(None);
        } else {
            let mut pairs = url.query_pairs_mut();
            pairs.clear();
            for (k, v) in kept {
                pairs.append_pair(&k, &v);
            }
        }
    }

    url.into()
}

/// Returns `true` if `raw` belongs to Instagram or the internal `instafast://`
/// demo sandbox (excluding outbound redirect shims such as `l.instagram.com`).
pub fn is_instagram_internal_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw.trim()) else {
        return false;
    };
    if url.scheme() == "instafast" {
        return true;
    }
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    if is_instagram_redirect_host(&host) {
        return false;
    }
    if (host == "instagram.com" || host.ends_with(".instagram.com"))
        && (url.path() == "/l.php" || url.path().starts_with("/linkshim"))
    {
        return false;
    }

    const INTERNAL_DOMAINS: &[&str] = &[
        "instagram.com",
        "cdninstagram.com",
        "ig.me",
        "fbcdn.net",
        "facebook.com",
    ];
    INTERNAL_DOMAINS
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

/// Returns `true` for embedded human-verification, CAPTCHA, and Meta/Instagram auth hosts
/// that must always render inside the WebView instead of being opened externally.
pub fn is_embedded_auth_or_challenge_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    let path = parsed.path().to_ascii_lowercase();

    if (h == "google.com" || h.ends_with(".google.com")) && path.contains("/recaptcha") {
        return true;
    }

    const ALLOWED_SUFFIXES: &[&str] = &[
        "recaptcha.net",
        "gstatic.com",
        "arkoselabs.com",
        "funcaptcha.com",
        "hcaptcha.com",
        "challenges.cloudflare.com",
        "fbsbx.com",
        "meta.com",
    ];

    ALLOWED_SUFFIXES
        .iter()
        .any(|suffix| h == *suffix || h.ends_with(&format!(".{suffix}")))
}

/// Returns `true` when `raw` uses a safe scheme suitable for opening externally (`http`, `https`, `mailto`).
pub fn is_safe_external_url(raw: &str) -> bool {
    Url::parse(raw.trim())
        .ok()
        .is_some_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
}
