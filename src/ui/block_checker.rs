//! Cross-platform Instagram block vs deleted/deactivated account checker.
//!
//! Combines the authenticated WebView probe (`AuthProfileProbe`) with a zero-cookie
//! public OpenGraph check (`check_public_instagram_profile`) to distinguish a user
//! who blocked the viewer from a deactivated, deleted, or renamed account.

use crate::core::config::ProxyConfig;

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

pub fn parse_public_og_profile(html: &str, username: &str) -> PublicProfileProbe {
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
            "Instagram redirecionou a consulta pública para login.".to_owned(),
        );
    }
    PublicProfileProbe::NotFound
}

pub async fn check_public_instagram_profile(
    username: &str,
    proxy: Option<&ProxyConfig>,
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
        Err(e) => return PublicProfileProbe::Inconclusive(format!("Erro de rede: {e}")),
    };
    let status = resp.status().as_u16();
    if status == 429 {
        return PublicProfileProbe::Inconclusive(
            "Limite temporário do Instagram na consulta pública (HTTP 429).".to_owned(),
        );
    }
    if status == 404 {
        return PublicProfileProbe::NotFound;
    }
    if status >= 400 {
        return PublicProfileProbe::Inconclusive(format!("HTTP {status} na consulta pública."));
    }
    if resp.url().path().starts_with("/accounts/login") {
        return PublicProfileProbe::Inconclusive(
            "Instagram exigiu login na consulta pública.".to_owned(),
        );
    }
    match resp.text().await {
        Ok(html) => parse_public_og_profile(&html, clean),
        Err(e) => PublicProfileProbe::Inconclusive(format!("Erro ao ler resposta: {e}")),
    }
}

pub fn evaluate_block_verdict(
    auth: &AuthProfileProbe,
    public: &PublicProfileProbe,
) -> (String, String, bool) {
    let u = &auth.username;
    if auth.has_blocked_viewer {
        return (
            format!("Você foi bloqueado por @{u}"),
            "A sua sessão recebeu o sinal direto de bloqueio (has_blocked_viewer = true)."
                .to_owned(),
            true,
        );
    }
    if auth.found && auth.blocked_by_viewer {
        return (
            format!("Você bloqueou @{u}"),
            "O perfil está ativo, mas consta na sua própria lista de bloqueados.".to_owned(),
            false,
        );
    }
    if auth.found {
        let mut parts = Vec::new();
        if let Some(name) = auth.full_name.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(name.to_owned());
        }
        parts.push(if auth.is_private {
            "Conta privada".to_owned()
        } else {
            "Conta pública".to_owned()
        });
        if let Some(f) = auth.followers_count {
            parts.push(format!("{f} seguidores"));
        }
        if let Some(p) = auth.posts_count {
            parts.push(format!("{p} publicações"));
        }
        return (
            format!("@{u} está ativo e não bloqueou você"),
            format!("Sua conta: perfil visível ({}).", parts.join(" · ")),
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
                format!("Consulta pública: perfil EXISTE e está ativo{extra}.")
            }
            PublicProfileProbe::NotFound => {
                "Consulta pública: perfil NÃO encontrado (pode ter sido apagado/desativado)."
                    .to_owned()
            }
            PublicProfileProbe::Inconclusive(pe) => format!("Consulta pública: {pe}"),
            PublicProfileProbe::Skipped => String::new(),
        };
        return (
            format!("Consulta incompleta para @{u}"),
            format!("Sua conta: {err}. {pub_note}").trim().to_owned(),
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
                .map(|d| format!("\nDados públicos: {d}"))
                .unwrap_or_default();
            (
                format!("Você foi bloqueado por @{u}"),
                format!(
                    "Sua conta: perfil indisponível (HTTP {}).\nConsulta pública (anônima): perfil ATIVO ({og_title}).{desc}",
                    auth.status
                ),
                true,
            )
        }
        PublicProfileProbe::NotFound => (
            format!("@{u} apagou, desativou ou teve o perfil derrubado"),
            format!(
                "Sua conta: não encontrado (HTTP {}).\nConsulta pública (anônima): também não existe (conta desativada, removida, suspensa ou mudou de @).",
                auth.status
            ),
            false,
        ),
        PublicProfileProbe::Inconclusive(reason) => (
            format!("Resultado inconclusivo para @{u}"),
            format!(
                "Sua conta: indisponível (HTTP {}).\nConsulta pública: {reason}",
                auth.status
            ),
            false,
        ),
        PublicProfileProbe::Skipped => (
            format!("Resultado inconclusivo para @{u}"),
            "Não foi possível executar a consulta pública anônima.".to_owned(),
            false,
        ),
    }
}
