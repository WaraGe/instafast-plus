//! Translation service for comments, captions/posts, and Direct messages
//! with SQLCipher `translations_cache` persistence and offline/demo fallback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use super::db::{VaultDb, now_unix};
use super::{VaultError, VaultResult};

pub const DEFAULT_GTX_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TranslationContext {
    #[default]
    Comment,
    Caption,
    DirectMessage,
}

impl TranslationContext {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "post" | "caption" => Self::Caption,
            "direct" | "dm" | "direct_message" => Self::DirectMessage,
            _ => Self::Comment,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub request_id: String,
    pub text: String,
    pub source_lang: Option<String>,
    pub target_lang: String,
    pub context: TranslationContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub request_id: String,
    pub original_text: String,
    pub translated_text: String,
    pub target_lang: String,
    pub cached: bool,
    pub offline_fallback: bool,
    pub error: Option<String>,
}

/// Computes a stable SHA-256 hex digest of normalized input text for `translations_cache`.
pub fn translation_source_hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.trim().as_bytes());
    hex::encode(hasher.finalize())
}

/// Normalizes a target language code (`"pt-BR"` -> `"pt"`, `"en-US"` -> `"en"`).
pub fn normalize_target_lang(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return "pt".to_string();
    }
    if let Some((base, _)) = trimmed.split_once(['-', '_'])
        && !base.is_empty()
    {
        return base.to_string();
    }
    trimmed
}

#[derive(Clone)]
pub struct Translator {
    db: Arc<Mutex<VaultDb>>,
    custom_endpoint: Arc<RwLock<Option<String>>>,
    demo_mode: Arc<AtomicBool>,
}

impl Translator {
    pub fn new(db: Arc<Mutex<VaultDb>>, custom_endpoint: Option<String>, demo_mode: bool) -> Self {
        let normalized_ep = custom_endpoint
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            db,
            custom_endpoint: Arc::new(RwLock::new(normalized_ep)),
            demo_mode: Arc::new(AtomicBool::new(demo_mode)),
        }
    }

    pub fn set_demo_mode(&self, enabled: bool) {
        self.demo_mode.store(enabled, Ordering::Relaxed);
    }

    pub fn is_demo_mode(&self) -> bool {
        self.demo_mode.load(Ordering::Relaxed)
    }

    pub fn set_custom_endpoint(&self, endpoint: Option<String>) {
        let cleaned = endpoint
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Ok(mut guard) = self.custom_endpoint.write() {
            *guard = cleaned;
        }
    }

    pub fn lookup_cache(&self, text: &str, target_lang: &str) -> VaultResult<Option<String>> {
        let hash = translation_source_hash(text);
        let tl = normalize_target_lang(target_lang);
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.get_cached_translation(&hash, &tl)
    }

    pub fn store_cache(
        &self,
        text: &str,
        target_lang: &str,
        translated_text: &str,
    ) -> VaultResult<()> {
        let hash = translation_source_hash(text);
        let tl = normalize_target_lang(target_lang);
        let guard = self.db.lock().unwrap_or_else(|p| p.into_inner());
        guard.put_cached_translation(&hash, &tl, translated_text, now_unix())
    }

    /// Translates `req.text` into `req.target_lang`, checking SQLCipher `translations_cache` first.
    /// In `--demo` mode (or when offline), returns a deterministic offline fallback translation
    /// and caches it so subsequent lookups are instant.
    pub async fn translate(&self, req: &TranslationRequest) -> TranslationResult {
        let target_lang = normalize_target_lang(&req.target_lang);
        let trimmed = req.text.trim();
        if trimmed.is_empty() {
            return TranslationResult {
                request_id: req.request_id.clone(),
                original_text: String::new(),
                translated_text: String::new(),
                target_lang,
                cached: true,
                offline_fallback: false,
                error: None,
            };
        }

        if let Ok(Some(cached_text)) = self.lookup_cache(trimmed, &target_lang) {
            return TranslationResult {
                request_id: req.request_id.clone(),
                original_text: trimmed.to_string(),
                translated_text: cached_text,
                target_lang,
                cached: true,
                offline_fallback: false,
                error: None,
            };
        }

        if self.is_demo_mode() {
            let fallback = offline_mock_translate(trimmed, &target_lang);
            let _ = self.store_cache(trimmed, &target_lang, &fallback);
            return TranslationResult {
                request_id: req.request_id.clone(),
                original_text: trimmed.to_string(),
                translated_text: fallback,
                target_lang,
                cached: false,
                offline_fallback: true,
                error: None,
            };
        }

        let source_lang = req
            .source_lang
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_target_lang)
            .unwrap_or_else(|| "auto".to_string());

        let endpoint = self
            .custom_endpoint
            .read()
            .ok()
            .and_then(|g| g.clone());

        match fetch_translation(endpoint.as_deref(), trimmed, &source_lang, &target_lang).await {
            Ok(translated_text) => {
                if let Err(err) = self.store_cache(trimmed, &target_lang, &translated_text) {
                    log::debug!("failed to cache translation: {err}");
                }
                TranslationResult {
                    request_id: req.request_id.clone(),
                    original_text: trimmed.to_string(),
                    translated_text,
                    target_lang,
                    cached: false,
                    offline_fallback: false,
                    error: None,
                }
            }
            Err(err) => {
                let fallback = offline_mock_translate(trimmed, &target_lang);
                TranslationResult {
                    request_id: req.request_id.clone(),
                    original_text: trimmed.to_string(),
                    translated_text: fallback,
                    target_lang,
                    cached: false,
                    offline_fallback: true,
                    error: Some(err.to_string()),
                }
            }
        }
    }
}

/// Deterministic offline/demo translation fallback with built-in common social phrases.
pub fn offline_mock_translate(text: &str, target_lang: &str) -> String {
    let lower = text.trim().to_ascii_lowercase();
    let tl = normalize_target_lang(target_lang);

    if tl == "pt" {
        match lower.as_str() {
            "hello world" => return "Olá mundo".to_string(),
            "love this photo!" | "love this photo" => return "Amei essa foto!".to_string(),
            "amazing shot!" | "amazing shot" => return "Foto incrível!".to_string(),
            "where was this taken?" => return "Onde essa foto foi tirada?".to_string(),
            "good morning!" | "good morning" => return "Bom dia!".to_string(),
            "see you tonight" => return "Te vejo hoje à noite".to_string(),
            _ => {}
        }
    } else if tl == "en" {
        match lower.as_str() {
            "olá mundo" => return "Hello world".to_string(),
            "amei essa foto!" | "amei essa foto" => return "Love this photo!".to_string(),
            "foto incrível!" | "foto incrível" => return "Amazing shot!".to_string(),
            "bom dia!" | "bom dia" => return "Good morning!".to_string(),
            _ => {}
        }
    }

    format!("[{tl}] {}", text.trim())
}

async fn fetch_translation(
    custom_endpoint: Option<&str>,
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> VaultResult<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent("InstaFastPlus/0.1")
        .build()?;

    if let Some(ep) = custom_endpoint {
        if ep.contains("{q}") || ep.contains("{tl}") || ep.contains("{sl}") {
            let encoded_q =
                url::form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
            let rendered = ep
                .replace("{q}", &encoded_q)
                .replace("{sl}", source_lang)
                .replace("{tl}", target_lang);
            let resp = client.get(rendered).send().await?.error_for_status()?;
            let body = resp.text().await?;
            return parse_translation_payload(&body);
        }

        if ep.trim_end_matches('/').ends_with("/translate") && !ep.contains("translate_a/single") {
            let payload = serde_json::json!({
                "q": text,
                "source": source_lang,
                "target": target_lang,
                "format": "text"
            });
            let resp = client
                .post(ep)
                .json(&payload)
                .send()
                .await?
                .error_for_status()?;
            let body = resp.text().await?;
            return parse_translation_payload(&body);
        }
    }

    let base = custom_endpoint.unwrap_or(DEFAULT_GTX_ENDPOINT);
    let url = Url::parse_with_params(
        base,
        &[
            ("client", "gtx"),
            ("sl", source_lang),
            ("tl", target_lang),
            ("dt", "t"),
            ("q", text),
        ],
    )
    .map_err(|e| VaultError::Translation(format!("invalid translation endpoint {base}: {e}")))?;

    let resp = client.get(url).send().await?.error_for_status()?;
    let body = resp.text().await?;
    parse_translation_payload(&body)
}

/// Parses Google GTX nested-array JSON or standard JSON objects.
pub fn parse_translation_payload(body: &str) -> VaultResult<String> {
    let val: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| VaultError::Translation(format!("invalid translation JSON: {e}")))?;

    if let Some(arr) = val.as_array()
        && let Some(sentences) = arr.first().and_then(|v| v.as_array())
    {
        let mut combined = String::new();
        for segment in sentences {
            if let Some(piece) = segment
                .as_array()
                .and_then(|s| s.first())
                .and_then(|t| t.as_str())
            {
                combined.push_str(piece);
            }
        }
        if !combined.is_empty() {
            return Ok(combined);
        }
    }

    if let Some(obj) = val.as_object() {
        for key in ["translatedText", "translated_text", "translation", "text"] {
            if let Some(s) = obj.get(key).and_then(|v| v.as_str())
                && !s.is_empty()
            {
                return Ok(s.to_string());
            }
        }
    }

    Err(VaultError::Translation(
        "translation response did not contain translated text".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demo_mode_translates_and_caches_in_sqlcipher() {
        let tmp = tempfile::tempdir().unwrap();
        let db = Arc::new(Mutex::new(
            VaultDb::open(tmp.path().join("vault.db"), &[0x55u8; 32]).unwrap(),
        ));
        let translator = Translator::new(db, None, true);

        let req = TranslationRequest {
            request_id: "req-1".to_string(),
            text: "Love this photo!".to_string(),
            source_lang: None,
            target_lang: "pt-BR".to_string(),
            context: TranslationContext::Comment,
        };

        let first = translator.translate(&req).await;
        assert_eq!(first.translated_text, "Amei essa foto!");
        assert!(!first.cached);
        assert!(first.offline_fallback);
        assert!(first.error.is_none());

        let second = translator.translate(&req).await;
        assert_eq!(second.translated_text, "Amei essa foto!");
        assert!(second.cached);
        assert!(!second.offline_fallback);
    }

    #[test]
    fn parse_gtx_and_libretranslate_payloads() {
        let gtx = r#"[[["Olá mundo","Hello world",null,null,1]],null,"en"]"#;
        assert_eq!(parse_translation_payload(gtx).unwrap(), "Olá mundo");

        let libre = r#"{"translatedText":"Bom dia"}"#;
        assert_eq!(parse_translation_payload(libre).unwrap(), "Bom dia");
    }
}
