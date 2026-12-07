//! Cross-platform Instagram block vs deleted/deactivated account checker.
//!
//! Combines the authenticated WebView probe (`AuthProfileProbe`) with a zero-cookie
//! public OpenGraph check (`check_public_instagram_profile`) to distinguish a user
//! who blocked the viewer from a deactivated, deleted, or renamed account.

use crate::core::config::{Language, ProxyConfig};
use crate::core::i18n::tr;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicProfilePost {
    pub shortcode: String,
    pub post_url: String,
    pub thumbnail_url: String,
    pub caption: Option<String>,
    pub is_video: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicProfilePreview {
    pub username: String,
    pub full_name: Option<String>,
    pub biography: Option<String>,
    pub external_url: Option<String>,
    pub avatar_url: Option<String>,
    pub followers_text: Option<String>,
    pub following_text: Option<String>,
    pub posts_text: Option<String>,
    pub is_private: Option<bool>,
    pub is_verified: bool,
    pub profile_url: String,
    pub posts: Vec<PublicProfilePost>,
    pub source: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthProfileProbe {
    pub username: String,
    pub found: bool,
    pub status: u16,
    pub has_blocked_viewer: bool,
    pub blocked_by_viewer: bool,
    pub is_private: bool,
    pub full_name: Option<String>,
    pub followers_count: Option<u64>,
    pub posts_count: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublicProfileProbe {
    Skipped,
    Exists {
        og_title: String,
        og_description: Option<String>,
    },
    NotFound,
    Inconclusive(String),
}

fn unescape_html_entities(input: &str) -> String {
    input
        .replace("&#064;", "@")
        .replace("&#64;", "@")
        .replace("&#x2022;", "•")
        .replace("&bull;", "•")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn extract_og_meta_content(html: &str, property: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("property=\"{property}\"");
    let needle_sq = format!("property='{property}'");
    let pos = lower.find(&needle).or_else(|| lower.find(&needle_sq))?;
    let tail = &html[pos..html.len().min(pos + 600)];
    let tail_lower = tail.to_ascii_lowercase();
    let cpos = tail_lower.find("content=")?;
    let after = &tail[cpos + 8..];
    let quote = after.as_bytes().first().copied()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let rest = &after[1..];
    let end = rest.find(quote as char)?;
    let raw = rest[..end].trim();
    if raw.is_empty() {
        return None;
    }
    Some(unescape_html_entities(raw))
}

pub fn parse_public_og_profile(
    html: &str,
    username: &str,
    lang: Language,
) -> PublicProfileProbe {
    let og_title = extract_og_meta_content(html, "og:title");
    let og_description = extract_og_meta_content(html, "og:description");
    let expected_handle = format!("(@{})", username.trim().to_ascii_lowercase());

    if let Some(title) = og_title {
        let title_lower = title.to_ascii_lowercase();
        if title_lower.contains(&expected_handle)
            || title_lower.contains("instagram photos and videos")
            || title_lower.contains("instagram profile")
        {
            return PublicProfileProbe::Exists {
                og_title: title,
                og_description,
            };
        }
    }

    let lower = html.to_ascii_lowercase();
    if lower.contains("/accounts/login/") && !lower.contains("og:site_name") {
        return PublicProfileProbe::Inconclusive(
            tr(
                lang,
                "Instagram redirecionou a consulta pública para login.",
                "Instagram redirected the public lookup to login.",
            )
            .to_owned(),
        );
    }
    PublicProfileProbe::NotFound
}

pub async fn check_public_instagram_profile(
    username: &str,
    proxy: Option<&ProxyConfig>,
    lang: Language,
) -> PublicProfileProbe {
    let clean = username.trim().trim_start_matches('@');
    let url = format!("https://www.instagram.com/{clean}/");
    let mut builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("curl/8.5.0");
    if let Some(proxy_cfg) = proxy
        && let Some(uri) = proxy_cfg.to_uri()
        && let Ok(p) = reqwest::Proxy::all(&uri)
    {
        builder = builder.proxy(p);
    }
    let client = match builder.build() {
        Ok(c) => c,
        Err(e) => return PublicProfileProbe::Inconclusive(e.to_string()),
    };
    let resp = match client
        .get(&url)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "pt-BR,pt;q=0.9,en;q=0.8")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return PublicProfileProbe::Inconclusive(format!(
                "{} {e}",
                tr(lang, "Erro de rede:", "Network error:")
            ));
        }
    };
    let status = resp.status().as_u16();
    if status == 429 {
        return PublicProfileProbe::Inconclusive(
            tr(
                lang,
                "Limite temporário do Instagram na consulta pública (HTTP 429).",
                "Temporary Instagram rate limit on the public lookup (HTTP 429).",
            )
            .to_owned(),
        );
    }
    if status == 404 {
        return PublicProfileProbe::NotFound;
    }
    if status >= 400 {
        return PublicProfileProbe::Inconclusive(format!(
            "HTTP {status} {}",
            tr(lang, "na consulta pública.", "on the public lookup.")
        ));
    }
    if resp.url().path().starts_with("/accounts/login") {
        return PublicProfileProbe::Inconclusive(
            tr(
                lang,
                "Instagram exigiu login na consulta pública.",
                "Instagram required login for the public lookup.",
            )
            .to_owned(),
        );
    }
    match resp.text().await {
        Ok(html) => parse_public_og_profile(&html, clean, lang),
        Err(e) => PublicProfileProbe::Inconclusive(format!(
            "{} {e}",
            tr(lang, "Erro ao ler resposta:", "Error reading response:")
        )),
    }
}

pub fn evaluate_block_verdict(
    auth: &AuthProfileProbe,
    public: &PublicProfileProbe,
    lang: Language,
) -> (String, String, bool) {
    let u = &auth.username;
    if auth.has_blocked_viewer {
        return (
            format!(
                "{} @{u}",
                tr(lang, "Você foi bloqueado por", "You were blocked by")
            ),
            tr(
                lang,
                "A sua sessão recebeu o sinal direto de bloqueio (has_blocked_viewer = true).",
                "Your session received the direct block signal (has_blocked_viewer = true).",
            )
            .to_owned(),
            true,
        );
    }
    if auth.found && auth.blocked_by_viewer {
        return (
            format!(
                "{} @{u}",
                tr(lang, "Você bloqueou", "You blocked")
            ),
            tr(
                lang,
                "O perfil está ativo, mas consta na sua própria lista de bloqueados.",
                "The profile is active but is on your own blocked list.",
            )
            .to_owned(),
            false,
        );
    }
    if auth.found {
        let mut parts = Vec::new();
        if let Some(name) = auth.full_name.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(name.to_owned());
        }
        parts.push(if auth.is_private {
            tr(lang, "Conta privada", "Private account").to_owned()
        } else {
            tr(lang, "Conta pública", "Public account").to_owned()
        });
        if let Some(f) = auth.followers_count {
            parts.push(format!(
                "{f} {}",
                tr(lang, "seguidores", "followers")
            ));
        }
        if let Some(p) = auth.posts_count {
            parts.push(format!(
                "{p} {}",
                tr(lang, "publicações", "posts")
            ));
        }
        return (
            format!(
                "@{u} {}",
                tr(
                    lang,
                    "está ativo e não bloqueou você",
                    "is active and has not blocked you"
                )
            ),
            format!(
                "{} ({}).",
                tr(
                    lang,
                    "Sua conta: perfil visível",
                    "Your account: profile visible"
                ),
                parts.join(" · ")
            ),
            false,
        );
    }

    if let Some(err) = auth.error.as_deref() {
        let pub_note = match public {
            PublicProfileProbe::Exists { og_description, .. } => {
                let extra = og_description
                    .as_deref()
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                format!(
                    "{}{extra}.",
                    tr(
                        lang,
                        "Consulta pública: perfil EXISTE e está ativo",
                        "Public lookup: profile EXISTS and is active"
                    )
                )
            }
            PublicProfileProbe::NotFound => tr(
                lang,
                "Consulta pública: perfil NÃO encontrado (pode ter sido apagado/desativado).",
                "Public lookup: profile NOT found (may have been deleted/deactivated).",
            )
            .to_owned(),
            PublicProfileProbe::Inconclusive(pe) => {
                format!("{} {pe}", tr(lang, "Consulta pública:", "Public lookup:"))
            }
            PublicProfileProbe::Skipped => String::new(),
        };
        return (
            format!(
                "{} @{u}",
                tr(lang, "Consulta incompleta para", "Incomplete check for")
            ),
            format!(
                "{} {err}. {pub_note}",
                tr(lang, "Sua conta:", "Your account:")
            )
            .trim()
            .to_owned(),
            false,
        );
    }

    match public {
        PublicProfileProbe::Exists {
            og_title,
            og_description,
        } => {
            let desc = og_description
                .as_deref()
                .map(|d| {
                    format!(
                        "\n{} {d}",
                        tr(lang, "Dados públicos:", "Public data:")
                    )
                })
                .unwrap_or_default();
            (
                format!(
                    "{} @{u}",
                    tr(lang, "Você foi bloqueado por", "You were blocked by")
                ),
                format!(
                    "{} (HTTP {}).\n{} ({og_title}).{desc}",
                    tr(
                        lang,
                        "Sua conta: perfil indisponível",
                        "Your account: profile unavailable"
                    ),
                    auth.status,
                    tr(
                        lang,
                        "Consulta pública (anônima): perfil ATIVO",
                        "Public (anonymous) lookup: profile ACTIVE"
                    )
                ),
                true,
            )
        }
        PublicProfileProbe::NotFound => (
            format!(
                "@{u} {}",
                tr(
                    lang,
                    "apagou, desativou ou teve o perfil derrubado",
                    "deleted, deactivated, or had their profile taken down"
                )
            ),
            format!(
                "{} (HTTP {}).\n{}",
                tr(
                    lang,
                    "Sua conta: não encontrado",
                    "Your account: not found"
                ),
                auth.status,
                tr(
                    lang,
                    "Consulta pública (anônima): também não existe (conta desativada, removida, suspensa ou mudou de @).",
                    "Public (anonymous) lookup: also does not exist (account deactivated, removed, suspended, or changed @).",
                )
            ),
            false,
        ),
        PublicProfileProbe::Inconclusive(reason) => (
            format!(
                "{} @{u}",
                tr(lang, "Resultado inconclusivo para", "Inconclusive result for")
            ),
            format!(
                "{} (HTTP {}).\n{} {reason}",
                tr(
                    lang,
                    "Sua conta: indisponível",
                    "Your account: unavailable"
                ),
                auth.status,
                tr(lang, "Consulta pública:", "Public lookup:")
            ),
            false,
        ),
        PublicProfileProbe::Skipped => (
            format!(
                "{} @{u}",
                tr(lang, "Resultado inconclusivo para", "Inconclusive result for")
            ),
            tr(
                lang,
                "Não foi possível executar a consulta pública anônima.",
                "Could not run the anonymous public lookup.",
            )
            .to_owned(),
            false,
        ),
    }
}

fn format_compact_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Parses followers, following, and posts counts from an Instagram `og:description` string.
/// Example: `"684M Followers, 181 Following, 8,666 Posts - See Instagram photos and videos..."`
fn parse_og_counts(desc: &str) -> (Option<String>, Option<String>, Option<String>) {
    let head = desc.split(" - ").next().unwrap_or(desc);
    let mut followers = None;
    let mut following = None;
    let mut posts = None;
    for part in head.split(',') {
        let trimmed = part.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(val) = trimmed.split_whitespace().next() {
            if lower.contains("follower") || lower.contains("seguidor") {
                followers = Some(val.to_owned());
            } else if lower.contains("following") || lower.contains("seguindo") {
                following = Some(val.to_owned());
            } else if lower.contains("post") || lower.contains("publica") {
                posts = Some(val.to_owned());
            }
        }
    }
    (followers, following, posts)
}

pub fn parse_public_profile_preview_from_api(
    json: &serde_json::Value,
    username: &str,
    lang: Language,
) -> Option<PublicProfilePreview> {
    let user = json.get("data")?.get("user")?;
    if !user.is_object() {
        return None;
    }
    let clean = user
        .get("username")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| username.trim().trim_start_matches('@').to_ascii_lowercase());
    let full_name = user
        .get("full_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let biography = user
        .get("biography")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let external_url = user
        .get("external_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let avatar_url = user
        .get("profile_pic_url_hd")
        .or_else(|| user.get("profile_pic_url"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let followers_text = user
        .get("edge_followed_by")
        .and_then(|e| e.get("count"))
        .and_then(|v| v.as_u64())
        .map(format_compact_count);
    let following_text = user
        .get("edge_follow")
        .and_then(|e| e.get("count"))
        .and_then(|v| v.as_u64())
        .map(format_compact_count);
    let posts_text = user
        .get("edge_owner_to_timeline_media")
        .and_then(|e| e.get("count"))
        .and_then(|v| v.as_u64())
        .map(format_compact_count);
    let is_private = user.get("is_private").and_then(|v| v.as_bool());
    let is_verified = user
        .get("is_verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut posts = Vec::new();
    if let Some(edges) = user
        .get("edge_owner_to_timeline_media")
        .and_then(|e| e.get("edges"))
        .and_then(|v| v.as_array())
    {
        for edge in edges.iter().take(12) {
            let Some(node) = edge.get("node") else {
                continue;
            };
            let Some(shortcode) = node.get("shortcode").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(thumb) = node
                .get("thumbnail_src")
                .or_else(|| node.get("display_url"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let caption = node
                .get("edge_media_to_caption")
                .and_then(|c| c.get("edges"))
                .and_then(|e| e.as_array())
                .and_then(|arr| arr.first())
                .and_then(|first| first.get("node"))
                .and_then(|n| n.get("text"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(140).collect::<String>());
            let is_video = node
                .get("is_video")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            posts.push(PublicProfilePost {
                shortcode: shortcode.to_owned(),
                post_url: format!("https://www.instagram.com/p/{shortcode}/embed/captioned/"),
                thumbnail_url: thumb.to_owned(),
                caption,
                is_video,
            });
        }
    }

    let note = if is_private == Some(true) {
        Some(
            tr(
                lang,
                "Conta privada: apenas informações públicas (nome, foto, bio e contagens) ficam visíveis sem aprovação do perfil.",
                "Private account: only public info (name, avatar, bio, and counts) is visible without follower approval.",
            )
            .to_owned(),
        )
    } else {
        None
    };

    Some(PublicProfilePreview {
        profile_url: format!("https://www.instagram.com/{clean}/"),
        username: clean,
        full_name,
        biography,
        external_url,
        avatar_url,
        followers_text,
        following_text,
        posts_text,
        is_private,
        is_verified,
        posts,
        source: "api".to_owned(),
        note,
    })
}

pub fn parse_public_profile_preview_from_og(
    html: &str,
    username: &str,
    lang: Language,
) -> Result<PublicProfilePreview, String> {
    let clean = username.trim().trim_start_matches('@').to_ascii_lowercase();
    match parse_public_og_profile(html, &clean, lang) {
        PublicProfileProbe::Exists {
            og_title,
            og_description,
        } => {
            let avatar_url = extract_og_meta_content(html, "og:image");
            let full_name = og_title
                .split("(@")
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("instagram"))
                .map(ToOwned::to_owned);
            let (followers_text, following_text, posts_text) = og_description
                .as_deref()
                .map(parse_og_counts)
                .unwrap_or((None, None, None));
            let biography = og_description.as_deref().and_then(|d| {
                let tail = d.split(" - ").nth(1)?.trim();
                if tail.is_empty() {
                    None
                } else {
                    Some(tail.to_owned())
                }
            });
            Ok(PublicProfilePreview {
                profile_url: format!("https://www.instagram.com/{clean}/"),
                username: clean,
                full_name,
                biography,
                external_url: None,
                avatar_url,
                followers_text,
                following_text,
                posts_text,
                is_private: None,
                is_verified: false,
                posts: Vec::new(),
                source: "opengraph".to_owned(),
                note: Some(
                    tr(
                        lang,
                        "Resumo público carregado sem login. Use o WebView anônimo ou abra no navegador para ver as publicações públicas completas.",
                        "Public summary loaded without login. Use the Anonymous WebView or open in browser to view full public posts.",
                    )
                    .to_owned(),
                ),
            })
        }
        PublicProfileProbe::NotFound => Err(tr(
            lang,
            "Perfil não encontrado publicamente (pode ter sido apagado, desativado ou mudou de @).",
            "Profile not found publicly (it may be deleted, deactivated, or renamed).",
        )
        .to_owned()),
        PublicProfileProbe::Inconclusive(reason) => Err(reason),
        PublicProfileProbe::Skipped => Err(tr(
            lang,
            "Não foi possível consultar o perfil público.",
            "Could not query the public profile.",
        )
        .to_owned()),
    }
}

/// Fetches a public profile preview using zero cookies (completely unauthenticated),
/// so profiles that blocked the logged-in account can still be viewed if public.
pub async fn fetch_public_profile_preview(
    username: &str,
    proxy: Option<&ProxyConfig>,
    lang: Language,
) -> Result<PublicProfilePreview, String> {
    let clean = username.trim().trim_start_matches('@').to_ascii_lowercase();
    if clean.is_empty() {
        return Err(tr(lang, "Informe um @usuario.", "Enter a @username.").to_owned());
    }

    let mut api_builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");
    if let Some(proxy_cfg) = proxy
        && let Some(uri) = proxy_cfg.to_uri()
        && let Ok(p) = reqwest::Proxy::all(&uri)
    {
        api_builder = api_builder.proxy(p);
    }
    if let Ok(client) = api_builder.build() {
        let api_url = format!(
            "https://www.instagram.com/api/v1/users/web_profile_info/?username={clean}"
        );
        if let Ok(resp) = client
            .get(&api_url)
            .header("x-ig-app-id", "936619743392459")
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Accept", "application/json")
            .header("Referer", format!("https://www.instagram.com/{clean}/"))
            .send()
            .await
            && resp.status().is_success()
            && let Ok(json) = resp.json::<serde_json::Value>().await
            && let Some(preview) = parse_public_profile_preview_from_api(&json, &clean, lang)
        {
            return Ok(preview);
        }
    }

    // Fallback: zero-cookie OpenGraph HTML lookup
    let url = format!("https://www.instagram.com/{clean}/");
    let mut og_builder = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::limited(3))
        .user_agent("curl/8.5.0");
    if let Some(proxy_cfg) = proxy
        && let Some(uri) = proxy_cfg.to_uri()
        && let Ok(p) = reqwest::Proxy::all(&uri)
    {
        og_builder = og_builder.proxy(p);
    }
    let client = og_builder.build().map_err(|e| e.to_string())?;
    let resp = client
        .get(&url)
        .header("Accept", "text/html,application/xhtml+xml")
        .header("Accept-Language", "en-US,en;q=0.9,pt-BR;q=0.8")
        .send()
        .await
        .map_err(|e| format!("{} {e}", tr(lang, "Erro de rede:", "Network error:")))?;
    let status = resp.status().as_u16();
    if status == 404 {
        return Err(tr(
            lang,
            "Perfil não encontrado publicamente (HTTP 404).",
            "Profile not found publicly (HTTP 404).",
        )
        .to_owned());
    }
    if status == 429 {
        return Err(tr(
            lang,
            "Limite temporário do Instagram na consulta pública (HTTP 429).",
            "Temporary Instagram rate limit on public lookup (HTTP 429).",
        )
        .to_owned());
    }
    if status >= 400 {
        return Err(format!(
            "HTTP {status} {}",
            tr(lang, "na consulta pública.", "on public lookup.")
        ));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| format!("{} {e}", tr(lang, "Erro ao ler resposta:", "Error reading response:")))?;
    parse_public_profile_preview_from_og(&html, &clean, lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_preview_parses_opengraph_metadata_and_counts() {
        let html = r#"
            <html><head>
            <meta property="og:title" content="Jane Doe (&#064;janedoe) &#x2022; Instagram photos and videos" />
            <meta property="og:description" content="12.4K Followers, 340 Following, 89 Posts - See Instagram photos and videos from Jane Doe" />
            <meta property="og:image" content="https://scontent.cdninstagram.com/avatar.jpg" />
            </head></html>
        "#;
        let preview = parse_public_profile_preview_from_og(html, "janedoe", Language::En).unwrap();
        assert_eq!(preview.username, "janedoe");
        assert_eq!(preview.full_name.as_deref(), Some("Jane Doe"));
        assert_eq!(preview.followers_text.as_deref(), Some("12.4K"));
        assert_eq!(preview.following_text.as_deref(), Some("340"));
        assert_eq!(preview.posts_text.as_deref(), Some("89"));
        assert_eq!(
            preview.avatar_url.as_deref(),
            Some("https://scontent.cdninstagram.com/avatar.jpg")
        );
        assert_eq!(preview.source, "opengraph");
    }

    #[test]
    fn public_preview_parses_web_profile_info_json() {
        let json = serde_json::json!({
            "data": {
                "user": {
                    "username": "alice",
                    "full_name": "Alice Smith",
                    "biography": "Photographer",
                    "external_url": "https://alice.example",
                    "profile_pic_url_hd": "https://cdn.example/pic.jpg",
                    "is_private": false,
                    "is_verified": true,
                    "edge_followed_by": { "count": 15200 },
                    "edge_follow": { "count": 210 },
                    "edge_owner_to_timeline_media": {
                        "count": 42,
                        "edges": [
                            {
                                "node": {
                                    "shortcode": "ABC123",
                                    "thumbnail_src": "https://cdn.example/p1.jpg",
                                    "is_video": true,
                                    "edge_media_to_caption": {
                                        "edges": [{ "node": { "text": "Sunset in Rio" } }]
                                    }
                                }
                            }
                        ]
                    }
                }
            }
        });
        let preview = parse_public_profile_preview_from_api(&json, "alice", Language::En).unwrap();
        assert_eq!(preview.username, "alice");
        assert_eq!(preview.full_name.as_deref(), Some("Alice Smith"));
        assert_eq!(preview.biography.as_deref(), Some("Photographer"));
        assert_eq!(preview.followers_text.as_deref(), Some("15.2K"));
        assert_eq!(preview.following_text.as_deref(), Some("210"));
        assert_eq!(preview.posts_text.as_deref(), Some("42"));
        assert_eq!(preview.is_private, Some(false));
        assert!(preview.is_verified);
        assert_eq!(preview.posts.len(), 1);
        assert_eq!(preview.posts[0].shortcode, "ABC123");
        assert!(preview.posts[0].is_video);
        assert_eq!(preview.posts[0].caption.as_deref(), Some("Sunset in Rio"));
    }
}
