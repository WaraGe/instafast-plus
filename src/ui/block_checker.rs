//! Cross-platform Instagram block vs deleted/deactivated account checker.
//!
//! Combines the authenticated WebView probe (`AuthProfileProbe`) with a zero-cookie
//! public OpenGraph check (`check_public_instagram_profile`) to distinguish a user
//! who blocked the viewer from a deactivated, deleted, or renamed account.

use crate::core::config::{Language, ProxyConfig};
use crate::core::i18n::tr;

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
                    "{}\n{} ({og_title}).{desc}",
                    format!(
                        "{} (HTTP {}).",
                        tr(
                            lang,
                            "Sua conta: perfil indisponível",
                            "Your account: profile unavailable"
                        ),
                        auth.status
                    ),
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
                "{}\n{}",
                format!(
                    "{} (HTTP {}).",
                    tr(
                        lang,
                        "Sua conta: não encontrado",
                        "Your account: not found"
                    ),
                    auth.status
                ),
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
                "{}\n{} {reason}",
                format!(
                    "{} (HTTP {}).",
                    tr(
                        lang,
                        "Sua conta: indisponível",
                        "Your account: unavailable"
                    ),
                    auth.status
                ),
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
