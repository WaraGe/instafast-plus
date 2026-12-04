//! Self-contained offline interactive Instagram sandbox for `--demo` mode.
//!
//! Renders an authentic Instagram-styled Feed, Stories (with music & fullscreen),
//! Reels, Direct inbox (normal chat, locked/hidden chat, view-once capture,
//! anti-delete trigger), and Profile view (avatar zoom, Follows You badge,
//! Copy Bio/Username, Unfollow Tracker sample lists) so every InstaFast Plus
//! feature can be exercised offline.

use crate::core::config::{AppConfig, Language};
use crate::mods::themes;

/// Builds the complete self-contained HTML document for `--demo` mode.
pub fn build_demo_html(config: &AppConfig) -> String {
    let theme_css = themes::web_css(config);
    let palette = themes::resolve_palette(config);
    let en = config.language == Language::En;
    let html_lang = if en { "en" } else { "pt-BR" };
    let lbl_profile = if en { "Profile" } else { "Perfil" };
    let lbl_activity = if en { "Activity" } else { "Atividade" };
    let lbl_create = if en { "Create" } else { "Criar" };
    let lbl_more = if en { "More" } else { "Mais" };
    let lbl_sponsored = if en { "Sponsored" } else { "Patrocinado" };
    let lbl_like = if en { "Like" } else { "Curtir" };
    let lbl_liked = if en { "Liked" } else { "Curtido" };
    let lbl_sunset = if en {
        "Sunset in SP%20%E2%80%94%20Triple-Tap%20or%20Long-Press"
    } else {
        "P%C3%B4r%20do%20sol%20em%20SP%20%E2%80%94%20Triple-Tap%20ou%20Long-Press"
    };
    let lbl_carousel_1 = if en { "Carousel (1/3)" } else { "Carrossel (1/3)" };
    let lbl_prev = if en { "◀ Previous" } else { "◀ Anterior" };
    let lbl_next = if en { "Next ▶" } else { "Próximo ▶" };
    let lbl_slide_1 = if en { "Slide 1 of 3" } else { "Slide 1 de 3" };
    let lbl_slide_word = if en { "of" } else { "de" };
    let lbl_carousel_word = if en { "Carousel" } else { "Carrossel" };
    let lbl_carousel_cap = if en {
        "Official Instagram Dark palette (#000000 / #121212 / #262626) + original gradient."
    } else {
        "Paleta oficial do Instagram Dark (#000000 / #121212 / #262626) + gradiente original."
    };
    let lbl_story_music = if en {
        "ana.foto • Story with Music 🎵"
    } else {
        "ana.foto • Story com Música 🎵"
    };
    let lbl_test_ghost_story = if en { "Test Ghost Story" } else { "Testar Ghost Story" };
    let lbl_test_ghost_live = if en { "Test Ghost Live" } else { "Testar Ghost Live" };
    let lbl_direct_with = if en {
        "Direct with @ana.foto"
    } else {
        "Direct com @ana.foto"
    };
    let lbl_sim_antidel = if en {
        "Simulate Anti-Delete"
    } else {
        "Simular Anti-Delete"
    };
    let lbl_sim_vo = if en {
        "Simulate View-Once"
    } else {
        "Simular View-Once"
    };
    let lbl_sim_dgw = if en {
        "Simulate DGW Frame"
    } else {
        "Simular Frame DGW"
    };
    let lbl_dm_reply = if en {
        "Yes! All running natively in Rust + GTK4 + WebKitGTK 6."
    } else {
        "Sim! Tudo rodando nativo em Rust + GTK4 + WebKitGTK 6."
    };
    let lbl_voice_msg = if en {
        "Voice message (0:14)"
    } else {
        "Mensagem de áudio (0:14)"
    };
    let lbl_vo_photo = if en {
        "You received a photo. Use the Instagram app to view."
    } else {
        "Você recebeu uma foto. Use o app do Instagram para ver."
    };
    let lbl_vo_video = if en {
        "You received a video. Open the Instagram app to view."
    } else {
        "Você recebeu um vídeo. Abra no app do Instagram para ver."
    };
    let lbl_private_chat = if en {
        "Private Chat (thread_vip)"
    } else {
        "Conversa Privada (thread_vip)"
    };
    let lbl_private_body = if en {
        "Protected content when thread_vip is in locked or hidden chats."
    } else {
        "Conteúdo protegido quando thread_vip está em conversas bloqueadas ou ocultas."
    };
    let lbl_bio = if en {
        "Rust & Linux Developer • Creator of InstaFast Plus • Click and hold avatar to view in full resolution."
    } else {
        "Desenvolvedor Rust & Linux • Criador do InstaFast Plus • Clique na foto para ampliar em resolução máxima."
    };
    let lbl_uf_sample = if en {
        "Followers Sample (Unfollow Tracker)"
    } else {
        "Amostra de Seguidores (Unfollow Tracker)"
    };
    let lbl_deleted_pill = if en {
        "Deleted (preserved)"
    } else {
        "Apagada (preservada)"
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="{html_lang}">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>InstaFast Plus — Demo Sandbox</title>
<style>
{theme_css}
* {{ box-sizing: border-box; }}
body {{
  margin: 0;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  background: var(--if-bg);
  color: var(--if-text);
}}
.if-topbar {{
  position: sticky;
  top: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 20px;
  background: var(--if-surface);
  border-bottom: 1px solid var(--if-border);
}}
.if-logo {{
  font-size: 20px;
  font-weight: 800;
  background: var(--if-ig-gradient);
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
  letter-spacing: -0.4px;
}}
.if-navbar {{
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}}
.if-tab-btn {{
  display: inline-flex;
  align-items: center;
  gap: 7px;
  background: var(--if-surface-elevated);
  color: var(--if-text-secondary);
  border: 1px solid var(--if-border);
  border-radius: 999px;
  padding: 6px 13px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  position: relative;
}}
.if-tab-btn svg {{
  width: 20px;
  height: 20px;
  display: block;
  flex-shrink: 0;
}}
.if-tab-btn.active {{
  background: var(--if-ig-gradient);
  color: #FFFFFF;
  border-color: transparent;
}}
.if-nav-badge {{
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 17px;
  height: 17px;
  padding: 0 5px;
  border-radius: 999px;
  background: #FF3040;
  color: #FFFFFF;
  font-size: 10px;
  font-weight: 700;
  line-height: 1;
}}
.if-nav-dot {{
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #FF3040;
  display: inline-block;
}}
.if-icon-inline {{
  width: 16px;
  height: 16px;
  vertical-align: -3px;
  display: inline-block;
}}
.if-shell {{
  max-width: 720px;
  margin: 18px auto 48px;
  padding: 0 14px;
}}
.if-view {{ display: none; }}
.if-view.active {{ display: block; }}
.if-stories-strip {{
  display: flex;
  gap: 14px;
  overflow-x: auto;
  padding: 12px;
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 12px;
  margin-bottom: 18px;
}}
.if-story-ring {{
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  min-width: 72px;
}}
.if-story-ring img {{
  width: 60px;
  height: 60px;
  border-radius: 50%;
  padding: 3px;
  background: var(--if-ig-gradient);
  object-fit: cover;
}}
.if-story-ring span {{
  font-size: 11px;
  color: var(--if-text-secondary);
}}
article.if-post {{
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 12px;
  margin-bottom: 20px;
  overflow: hidden;
}}
.if-post-header {{
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 14px;
}}
.if-post-author {{
  display: flex;
  align-items: center;
  gap: 10px;
  font-weight: 700;
  font-size: 14px;
}}
.if-post-author img {{
  width: 34px;
  height: 34px;
  border-radius: 50%;
  border: 2px solid var(--if-accent);
}}
.if-post-media {{
  position: relative;
  background: #000000;
  text-align: center;
}}
.if-post-media img, .if-post-media video {{
  width: 100%;
  max-height: 420px;
  object-fit: cover;
  display: block;
}}
.if-carousel-nav {{
  display: flex;
  justify-content: space-between;
  padding: 6px 12px;
  background: var(--if-surface-elevated);
  border-top: 1px solid var(--if-border);
  font-size: 12px;
}}
.if-post-body {{
  padding: 12px 14px;
}}
.if-actions-row {{
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}}
.if-caption-block {{
  margin: 8px 0;
  font-size: 14px;
  line-height: 1.45;
}}
.if-comment-item {{
  margin-top: 8px;
  padding: 8px 10px;
  background: var(--if-surface-elevated);
  border-radius: 8px;
  font-size: 13px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}}
.if-story-viewer {{
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 16px;
  padding: 16px;
  max-width: 420px;
  margin: 0 auto 18px;
}}
.if-story-viewer img {{
  width: 100%;
  border-radius: 12px;
  margin: 10px 0;
}}
.if-reel-card {{
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 16px;
  padding: 14px;
  margin-bottom: 18px;
}}
.if-reel-card video {{
  width: 100%;
  max-height: 360px;
  border-radius: 12px;
  background: #000000;
}}
.if-direct-grid {{
  display: grid;
  grid-template-columns: 1fr;
  gap: 16px;
}}
.if-thread-card {{
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 14px;
  padding: 14px;
}}
.if-thread-header {{
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  padding-bottom: 10px;
  margin-bottom: 12px;
  border-bottom: 1px solid var(--if-border);
}}
.if-direct-thread-body {{
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px;
  border-radius: 10px;
}}
.if-msg-bubble {{
  padding: 10px 12px;
  border-radius: 14px;
  max-width: 88%;
  font-size: 13px;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}}
.if-msg-in {{
  align-self: flex-start;
  background: var(--if-bubble-in);
  color: var(--if-text);
}}
.if-msg-out {{
  align-self: flex-end;
  background: var(--if-bubble-out);
  color: #FFFFFF;
}}
.if-profile-card {{
  background: var(--if-surface);
  border: 1px solid var(--if-border);
  border-radius: 14px;
  padding: 18px;
}}
.if-profile-top {{
  display: flex;
  align-items: center;
  gap: 18px;
  flex-wrap: wrap;
}}
.if-profile-top img {{
  width: 92px;
  height: 92px;
  border-radius: 50%;
  padding: 3px;
  background: var(--if-ig-gradient);
}}
.if-pill-list {{
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}}
.if-pill {{
  padding: 4px 10px;
  border-radius: 999px;
  background: var(--if-surface-elevated);
  border: 1px solid var(--if-border);
  font-size: 12px;
}}
</style>
</head>
<body data-if-theme="{theme_id}">
<header class="if-topbar" role="banner">
  <div class="if-logo">InstaFast Plus</div>
  <nav class="if-navbar" role="navigation">
    <button class="if-tab-btn active" data-tab-btn="feed" aria-label="Feed">
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 2.6a2 2 0 0 0-1.33.51l-7.2 6.4A2 2 0 0 0 2.8 11v8.2A2.3 2.3 0 0 0 5.1 21.5h3.7a1 1 0 0 0 1-1v-4.7a2.2 2.2 0 0 1 4.4 0v4.7a1 1 0 0 0 1 1h3.7a2.3 2.3 0 0 0 2.3-2.3V11a2 2 0 0 0-.67-1.49l-7.2-6.4A2 2 0 0 0 12 2.6Z"/></svg>
      <span>Feed</span>
    </button>
    <button class="if-tab-btn" data-tab-btn="stories" aria-label="Stories">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="10.5" cy="10.5" r="7"/><path d="m20.5 20.5-4.7-4.7"/></svg>
      <span>Stories</span>
    </button>
    <button class="if-tab-btn" data-tab-btn="reels" aria-label="Reels">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="3" width="18" height="18" rx="5"/><path d="M10 8.8 16 12l-6 3.2V8.8Z"/></svg>
      <span>Reels</span>
    </button>
    <button class="if-tab-btn" data-tab-btn="direct" aria-label="Direct">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 4.5 10.6 14.9"/><path d="M21 4.5 14.3 20.5 10.6 14.9 3.5 11.2 21 4.5Z"/></svg>
      <span>Direct</span>
      <span class="if-nav-badge">4</span>
    </button>
    <button class="if-tab-btn" data-tab-btn="profile" aria-label="{lbl_profile}">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="8.5" r="3.8"/><path d="M4.8 19.5a7.5 7.5 0 0 1 14.4 0"/></svg>
      <span>{lbl_profile}</span>
      <span class="if-nav-dot" title="{lbl_activity}"></span>
    </button>
    <button class="if-tab-btn" type="button" onclick="switchTab('stories')" aria-label="{lbl_create}" title="{lbl_create}">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>
    </button>
    <button class="if-tab-btn" type="button" onclick="switchTab('feed')" aria-label="Menu" title="Menu">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M4 6.5h16M4 12h16M4 17.5h16"/></svg>
    </button>
    <button class="if-tab-btn" type="button" onclick="switchTab('direct')" aria-label="{lbl_more}" title="{lbl_more}">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="4" width="6" height="6" rx="1.6"/><rect x="4" y="13.5" width="6" height="6" rx="1.6"/><rect x="14" y="13.5" width="6" height="6" rx="1.6"/></svg>
    </button>
  </nav>
</header>

<main class="if-shell">
  <!-- ── FEED VIEW ──────────────────────────────────────────────────────── -->
  <section id="view-feed" class="if-view active">
    <div class="if-stories-strip">
      <div class="if-story-ring" onclick="switchTab('stories')" data-if-preview-src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='480' height='640'%3E%3Cdefs%3E%3ClinearGradient id='g' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='480' height='640' fill='url(%23g)'/%3E%3Ctext x='240' y='320' text-anchor='middle' fill='white' font-size='32' font-family='sans-serif'%3EStory %2B M%C3%BAsica%3C/text%3E%3C/svg%3E">
        <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='120' height='120'%3E%3Crect width='120' height='120' fill='%23833AB4'/%3E%3Ctext x='60' y='70' text-anchor='middle' fill='white' font-size='40' font-family='sans-serif'%3EA%3C/text%3E%3C/svg%3E" alt="ana.foto" />
        <span>ana.foto</span>
      </div>
      <div class="if-story-ring" onclick="switchTab('stories')">
        <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='120' height='120'%3E%3Crect width='120' height='120' fill='%23E1306C'/%3E%3Ctext x='60' y='70' text-anchor='middle' fill='white' font-size='40' font-family='sans-serif'%3ER%3C/text%3E%3C/svg%3E" alt="rust.br" />
        <span>rust.br</span>
      </div>
      <div class="if-story-ring" data-if-ad-kind="story">
        <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='120' height='120'%3E%3Crect width='120' height='120' fill='%23444'/%3E%3Ctext x='60' y='68' text-anchor='middle' fill='white' font-size='22' font-family='sans-serif'%3EAD%3C/text%3E%3C/svg%3E" alt="Ad" />
        <span>{lbl_sponsored}</span>
      </div>
    </div>

    <!-- Feed Photo Post -->
    <article class="if-post" data-if-media-type="feed_photo" data-username="ana.foto" data-filename="ana_sunset_hd.svg" data-media-url="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1080' height='720'%3E%3Cdefs%3E%3ClinearGradient id='s' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='1080' height='720' fill='url(%23s)'/%3E%3Ctext x='540' y='360' text-anchor='middle' fill='white' font-size='46' font-family='sans-serif'%3E4K%20Feed%20Photo%3C/text%3E%3C/svg%3E">
      <div class="if-post-header">
        <div class="if-post-author">
          <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='64' height='64'%3E%3Crect width='64' height='64' fill='%23C13584'/%3E%3Ctext x='32' y='40' text-anchor='middle' fill='white' font-size='24' font-family='sans-serif'%3EA%3C/text%3E%3C/svg%3E" alt="ana.foto" />
          <span>ana.foto</span>
        </div>
        <span style="font-size:12px;color:var(--if-text-secondary);">São Paulo, Brasil</span>
      </div>
      <div class="if-post-media">
        <img
          src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='900' height='560'%3E%3Cdefs%3E%3ClinearGradient id='s' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='900' height='560' fill='url(%23s)'/%3E%3Ctext x='450' y='280' text-anchor='middle' fill='white' font-size='34' font-family='sans-serif'%3E{lbl_sunset}%3C/text%3E%3C/svg%3E"
          data-max-src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1600' height='1000'%3E%3Cdefs%3E%3ClinearGradient id='s' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='1600' height='1000' fill='url(%23s)'/%3E%3Ctext x='800' y='500' text-anchor='middle' fill='white' font-size='54' font-family='sans-serif'%3EMax%20Resolution%20(1600x1000)%3C/text%3E%3C/svg%3E"
          data-if-preview-src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='400' height='260'%3E%3Crect width='400' height='260' fill='%23E1306C'/%3E%3Ctext x='200' y='135' text-anchor='middle' fill='white' font-size='22' font-family='sans-serif'%3EPreview%3C/text%3E%3C/svg%3E"
          alt="Sunset"
        />
      </div>
      <div class="if-post-body">
        <div class="if-actions-row" data-if-actions="1">
          <button class="if-inline-btn" type="button" onclick="toggleLikeBtn(this)" data-liked="0">
            <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20.4s-7.5-4.7-9.5-9.2C.9 7.6 3.2 4 6.8 4c2.1 0 3.9 1.1 5.2 2.8C13.3 5.1 15.1 4 17.2 4c3.6 0 5.9 3.6 4.3 7.2-2 4.5-9.5 9.2-9.5 9.2Z"/></svg>
            <span>{lbl_like}</span>
          </button>
        </div>
        <div class="if-caption-block">
          <strong>ana.foto</strong>
          <span data-if-caption="1">Amazing sunset from Paulista Avenue today! Testing InstaFast Plus native desktop client.</span>
        </div>
        <div class="if-comment-item" data-if-comment="1">
          <strong>rust.br</strong>
          <span data-if-comment-text="1">Incredible shot! Check the docs at https://www.rust-lang.org for more native Linux apps.</span>
        </div>
      </div>
    </article>

    <!-- Sponsored Ad Post (hidden automatically when ad blocker is enabled) -->
    <article class="if-post" data-if-sponsored="true" data-if-ad-kind="sponsored">
      <div class="if-post-header">
        <div class="if-post-author">
          <span>loja.promo</span>
        </div>
        <span style="font-size:12px;color:var(--if-warning);">{lbl_sponsored}</span>
      </div>
      <div class="if-post-body">
        <p>{lbl_sponsored}</p>
      </div>
    </article>

    <!-- Carousel Post -->
    <article class="if-post" data-if-media-type="carousel" data-username="design.daily" data-filename="carousel_slide_1.svg">
      <div class="if-post-header">
        <div class="if-post-author">
          <span>design.daily</span>
        </div>
        <span style="font-size:12px;color:var(--if-text-secondary);">{lbl_carousel_1}</span>
      </div>
      <div class="if-post-media">
        <img id="carousel-img" src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='900' height='500'%3E%3Crect width='900' height='500' fill='%23121212'/%3E%3Ctext x='450' y='255' text-anchor='middle' fill='%23FCAF45' font-size='36' font-family='sans-serif'%3E{lbl_carousel_word} Slide 1 / 3%3C/text%3E%3C/svg%3E" alt="Carousel Slide 1" />
      </div>
      <div class="if-carousel-nav">
        <button class="if-inline-btn" type="button" onclick="stepCarousel(-1)">{lbl_prev}</button>
        <span id="carousel-counter">{lbl_slide_1}</span>
        <button class="if-inline-btn" type="button" onclick="stepCarousel(1)">{lbl_next}</button>
      </div>
      <div class="if-post-body">
        <div class="if-actions-row" data-if-actions="1"></div>
        <div class="if-caption-block">
          <strong>design.daily</strong>
          <span data-if-caption="1">{lbl_carousel_cap}</span>
        </div>
      </div>
    </article>
  </section>

  <!-- ── STORIES VIEW ───────────────────────────────────────────────────── -->
  <section id="view-stories" class="if-view">
    <div class="if-story-viewer" data-if-media-type="story_music" data-username="ana.foto" data-filename="story_music_ana.svg" data-audio-url="https://cdn.example.invalid/story-track.mp3">
      <div style="display:flex;justify-content:space-between;align-items:center;">
        <strong>{lbl_story_music}</strong>
        <button class="if-inline-btn" type="button" onclick="testGhostStory()">{lbl_test_ghost_story}</button>
      </div>
      <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='540' height='760'%3E%3Cdefs%3E%3ClinearGradient id='st' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23C13584'/%3E%3Cstop offset='100%25' stop-color='%23F77737'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='540' height='760' fill='url(%23st)'/%3E%3Ctext x='270' y='360' text-anchor='middle' fill='white' font-size='32' font-family='sans-serif'%3EStory %2B Music%3C/text%3E%3Ctext x='270' y='410' text-anchor='middle' fill='%23FCAF45' font-size='20' font-family='sans-serif'%3EGhost Mode%3C/text%3E%3C/svg%3E" alt="Story with music" />
      <div class="if-actions-row" data-if-actions="1"></div>
    </div>

    <div class="if-story-viewer" data-if-media-type="highlight" data-username="ana.foto" data-filename="highlight_viagens.svg">
      <strong>Highlight • Travel</strong>
      <img src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='540' height='300'%3E%3Crect width='540' height='300' fill='%231C1C1C'/%3E%3Ctext x='270' y='155' text-anchor='middle' fill='%23F5F5F5' font-size='28' font-family='sans-serif'%3EHighlight%3C/text%3E%3C/svg%3E" alt="Highlight" />
      <div class="if-actions-row" data-if-actions="1"></div>
    </div>
  </section>

  <!-- ── REELS VIEW ─────────────────────────────────────────────────────── -->
  <section id="view-reels" class="if-view">
    <div class="if-reel-card" data-if-media-type="reel" data-username="rust.br" data-filename="reel_rust_linux.mp4" data-media-url="https://cdn.example.invalid/reel_rust_linux.mp4">
      <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;">
        <strong>@rust.br • Reels</strong>
        <button class="if-inline-btn" type="button" onclick="testGhostLive()">{lbl_test_ghost_live}</button>
      </div>
      <video controls playsinline poster="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='640' height='360'%3E%3Cdefs%3E%3ClinearGradient id='r' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23000000'/%3E%3Cstop offset='100%25' stop-color='%23E1306C'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='640' height='360' fill='url(%23r)'/%3E%3Ctext x='320' y='185' text-anchor='middle' fill='white' font-size='28' font-family='sans-serif'%3EReel Demo — -5s / %2B5s%3C/text%3E%3C/svg%3E"></video>
      <div class="if-actions-row" data-if-actions="1" style="margin-top:10px;"></div>
    </div>
    <div class="if-reel-card" data-if-ad-kind="reel">
      <strong>{lbl_sponsored} • Reels Ad</strong>
    </div>
  </section>

  <!-- ── DIRECT VIEW ────────────────────────────────────────────────────── -->
  <section id="view-direct" class="if-view">
    <div class="if-direct-grid">
      <div class="if-thread-card" data-thread-id="thread_ana" data-thread-name="ana.foto">
        <div class="if-thread-header">
          <strong style="display:inline-flex;align-items:center;gap:6px;">
            <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 4.5 10.6 14.9"/><path d="M21 4.5 14.3 20.5 10.6 14.9 3.5 11.2 21 4.5Z"/></svg>
            {lbl_direct_with}
          </strong>
          <div style="display:flex;gap:6px;flex-wrap:wrap;">
            <button class="if-inline-btn" type="button" onclick="simulateAntiDelete()">{lbl_sim_antidel}</button>
            <button class="if-inline-btn" type="button" onclick="simulateViewOnce()">{lbl_sim_vo}</button>
            <button class="if-inline-btn" type="button" onclick="simulateDgwRavenFrame()">{lbl_sim_dgw}</button>
          </div>
        </div>
        <div class="if-direct-thread-body" data-if-direct-messages="1">
          <div class="if-msg-bubble if-msg-in" data-if-direct-msg="1" data-message-id="dm_101">
            <span data-if-msg-text="1">Hey! Did you test the Ghost Direct and Anti-Delete features yet?</span>
          </div>
          <div class="if-msg-bubble if-msg-out" data-if-direct-msg="1" data-message-id="dm_102" data-if-bubble="out">
            <span data-if-msg-text="1">{lbl_dm_reply}</span>
          </div>
          <div class="if-msg-bubble if-msg-in if-audio-msg" data-if-media-type="audio_message" data-media-url="https://cdn.example.invalid/voice_note.m4a" data-username="ana.foto">
            <span style="display:inline-flex;align-items:center;gap:6px;">
              <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3"/></svg>
              {lbl_voice_msg}
            </span>
            <span data-if-actions="1"></span>
          </div>
          <div class="if-msg-bubble if-msg-in if-direct-media" data-if-media-type="view_once" data-message-id="mid.$demo_vo_img_1" data-media-url="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAANklEQVR42mNottpCU8QwasGoBaMW0MGChwY5NEWjFoxaMGrBsLDgz3pXmqJRC0YtGLVgOFgAAOXmg3sSXQrGAAAAAElFTkSuQmCC" data-username="ana.foto">
            <span style="display:inline-flex;align-items:center;gap:6px;">
              <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M12 8v4l2.5 2.5"/></svg>
              {lbl_vo_photo}
            </span>
            <span data-if-actions="1"></span>
          </div>
          <div class="if-msg-bubble if-msg-in if-direct-media" data-if-media-type="view_once" data-message-id="mid.$demo_vo_vid_1" data-media-url="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAMElEQVR42mOQKP9EU8QwasGoBaMWjFowasGQsKDZagtN0agFoxaMWjBqwagFQ8ICAFN55EywnbrWAAAAAElFTkSuQmCC" data-username="ana.foto">
            <span style="display:inline-flex;align-items:center;gap:6px;">
              <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polygon points="6 4 20 12 6 20 6 4"/></svg>
              {lbl_vo_video}
            </span>
            <span data-if-actions="1"></span>
          </div>
        </div>
      </div>

      <div class="if-thread-card" data-thread-id="thread_vip" data-thread-name="Conversa Privada">
        <div class="if-thread-header">
          <strong style="display:inline-flex;align-items:center;gap:6px;">
            <svg class="if-icon-inline" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="5" y="11" width="14" height="10" rx="2.5"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>
            {lbl_private_chat}
          </strong>
        </div>
        <div class="if-direct-thread-body" data-if-direct-messages="1">
          <div class="if-msg-bubble if-msg-in" data-if-direct-msg="1" data-message-id="dm_vip_1">
            <span data-if-msg-text="1">{lbl_private_body}</span>
          </div>
        </div>
      </div>
    </div>
  </section>

  <!-- ── PROFILE VIEW ───────────────────────────────────────────────────── -->
  <section id="view-profile" class="if-view">
    <div class="if-profile-card" data-if-profile="1" data-username="@lucas.dev" data-follows-you="true">
      <div class="if-profile-top">
        <img
          data-if-profile-avatar="1"
          src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='240' height='240'%3E%3Cdefs%3E%3ClinearGradient id='av' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='240' height='240' fill='url(%23av)'/%3E%3Ctext x='120' y='138' text-anchor='middle' fill='white' font-size='84' font-family='sans-serif'%3EL%3C/text%3E%3C/svg%3E"
          data-max-src="data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='1080' height='1080'%3E%3Cdefs%3E%3ClinearGradient id='av' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0%25' stop-color='%23833AB4'/%3E%3Cstop offset='50%25' stop-color='%23E1306C'/%3E%3Cstop offset='100%25' stop-color='%23FCAF45'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='1080' height='1080' fill='url(%23av)'/%3E%3Ctext x='540' y='580' text-anchor='middle' fill='white' font-size='260' font-family='sans-serif'%3EL%3C/text%3E%3C/svg%3E"
          alt="Avatar lucas.dev"
        />
        <div>
          <div style="display:flex;align-items:center;flex-wrap:wrap;gap:6px;">
            <strong data-if-username="1" style="font-size:20px;">@lucas.dev</strong>
          </div>
          <p class="if-profile-bio" data-if-bio="1" style="margin:8px 0;color:var(--if-text-secondary);">
            {lbl_bio}
          </p>
          <div class="if-actions-row" data-if-profile-actions="1"></div>
        </div>
      </div>

      <div style="margin-top:16px;">
        <strong>{lbl_uf_sample}</strong>
        <div class="if-pill-list">
          <span class="if-pill" data-if-follower="ana.foto" data-if-following="ana.foto" data-if-pk="100001">@ana.foto (mútuo)</span>
          <span class="if-pill" data-if-follower="rust.br" data-if-following="rust.br" data-if-pk="100002">@rust.br (mútuo)</span>
          <span class="if-pill" data-if-follower="design.daily" data-if-pk="100003">@design.daily (fã)</span>
          <span class="if-pill" data-if-following="celeb.nao.segue" data-if-pk="200001">@celeb.nao.segue (não segue de volta)</span>
          <span class="if-pill" data-if-following="brand.studio" data-if-pk="200002">@brand.studio (não segue de volta)</span>
          <span class="if-pill" data-if-following="viagens.hd" data-if-pk="200003" data-if-demo-status="already_unfollowed">@viagens.hd (já removido · show_many)</span>
          <span class="if-pill" data-if-following="tech.news.br" data-if-pk="200004">@tech.news.br (não segue de volta)</span>
          <span class="if-pill" data-if-following="cafe.paulista" data-if-pk="200005" data-if-demo-status="mutual">@cafe.paulista (mútuo · show_many)</span>
          <span class="if-pill" data-if-following="cinema.clube" data-if-pk="200006">@cinema.clube (não segue de volta)</span>
          <span class="if-pill" data-if-following="arq.urbana" data-if-pk="200007">@arq.urbana (não segue de volta)</span>
          <span class="if-pill" data-if-following="musica.indie" data-if-pk="200008">@musica.indie (não segue de volta)</span>
          <span class="if-pill" data-if-following="foto.rua.sp" data-if-pk="200009">@foto.rua.sp (não segue de volta)</span>
          <span class="if-pill" data-if-following="dev.podcast" data-if-pk="200010">@dev.podcast (não segue de volta)</span>
          <span class="if-pill" data-if-following="gadget.lab" data-if-pk="200011">@gadget.lab (não segue de volta)</span>
          <span class="if-pill" data-if-following="editorial.arte" data-if-pk="200012">@editorial.arte (não segue de volta)</span>
        </div>
      </div>
    </div>
  </section>
</main>

<script type="application/json" data-sjs>
{{
  "data": {{
    "get_slide_thread_nullable": {{
      "as_ig_direct_thread": {{
        "id": "thread_ana",
        "thread_fbid": "thread_ana",
        "thread_id": "340282366841710300949128531777654287999",
        "thread_key": "17840000000000999",
        "users": [
          {{
            "id": "100001",
            "interop_messaging_user_fbid": "100001",
            "username": "ana.foto",
            "full_name": "Ana Foto"
          }}
        ],
        "slide_messages": {{
          "edges": [
            {{
              "node": {{
                "id": "mid.$demo_vo_img_1",
                "message_id": "mid.$demo_vo_img_1",
                "thread_fbid": "thread_ana",
                "sender_fbid": "100001",
                "timestamp_ms": "1792053266326",
                "content": {{
                  "__typename": "SlideMessageRavenImageContent",
                  "view_mode": 0,
                  "attachment": {{
                    "attachment_fbid": "demo_att_img_1",
                    "attachment_cdn_url": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAANklEQVR42mNottpCU8QwasGoBaMW0MGChwY5NEWjFoxaMGrBsLDgz3pXmqJRC0YtGLVgOFgAAOXmg3sSXQrGAAAAAElFTkSuQmCC",
                    "preview_width": 32,
                    "preview_height": 32
                  }}
                }}
              }}
            }},
            {{
              "node": {{
                "id": "mid.$demo_vo_vid_1",
                "message_id": "mid.$demo_vo_vid_1",
                "thread_fbid": "thread_ana",
                "sender_fbid": "100001",
                "timestamp_ms": "1792053279000",
                "content": {{
                  "__typename": "SlideMessageRavenVideoContent",
                  "view_mode": 0,
                  "attachment": {{
                    "attachment_fbid": "demo_att_vid_1",
                    "attachment_cdn_url": "data:video/mp4;base64,AAAAIGZ0eXBpc29tAAACAGlzb21pc28yYXZjMW1wNDEAAAMTbW9vdgAAAGxtdmhkAAAAAAAAAAAAAAAAAAAD6AAAA+gAAQAAAQAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAgAAAmJ0cmFrAAAAXHRraGQAAAADAAAAAAAAAAAAAAABAAAAAAAAA+gAAAAAAAAAAAAAAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAABAAAAAAAAAAAAAAAAAABAAAAAAEAAAABAAAAAAAAkZWR0cwAAABxlbHN0AAAAAAAAAAEAAAPoAAAAAAABAAAAAAHabWRpYQAAACBtZGhkAAAAAAAAAAAAAAAAAAAoAAAAKABVxAAAAAAALWhkbHIAAAAAAAAAAHZpZGUAAAAAAAAAAAAAAABWaWRlb0hhbmRsZXIAAAABhW1pbmYAAAAUdm1oZAAAAAEAAAAAAAAAAAAAACRkaW5mAAAAHGRyZWYAAAAAAAAAAQAAAAx1cmwgAAAAAQAAAUVzdGJsAAAAuXN0c2QAAAAAAAAAAQAAAKlhdmMxAAAAAAAAAAEAAAAAAAAAAAAAAAAAAAAAAEAAQABIAAAASAAAAAAAAAABDExhdmMgbGlieDI2NAAAAAAAAAAAAAAAAAAAAAAAAAAAGP//AAAAL2F2Y0MBQsAe/+EAF2dCwB7ZBCbARAAAAwAEAAADACg8WLkgAQAFaMuAlLIAAAAQcGFzcAAAAAEAAAABAAAAFGJ0cnQAAAAAAAAWCAAAAAAAAAAYc3R0cwAAAAAAAAABAAAABQAACAAAAAAUc3RzcwAAAAAAAAABAAAAAQAAABxzdHNjAAAAAAAAAAEAAAABAAAABQAAAAEAAAAoc3RzegAAAAAAAAAAAAAABQAAApgAAAAKAAAACwAAAAoAAAAKAAAAFHN0Y28AAAAAAAAAAQAAA0MAAAA9dWR0YQAAADVtZXRhAAAAAAAAACFoZGxyAAAAAAAAAABtZGlyYXBwbAAAAAAAAAAAAAAAAAhpbHN0AAAACGZyZWUAAALJbWRhdAAAAnAGBf//bNxF6b3m2Ui3lizYINkj7u94MjY0IC0gY29yZSAxNjUgcjMyMjIgYjM1NjA1YSAtIEguMjY0L01QRUctNCBBVkMgY29kZWMgLSBDb3B5bGVmdCAyMDAzLTIwMjUgLSBodHRwOi8vd3d3LnZpZGVvbGFuLm9yZy94MjY0Lmh0bWwgLSBvcHRpb25zOiBjYWJhYz0wIHJlZj0zIGRlYmxvY2s9MTowOjAgYW5hbHlzZT0weDE6MHgxMTEgbWU9aGV4IHN1Ym1lPTcgcHN5PTEgcHN5X3JkPTEuMDA6MC4wMCBtaXhlZF9yZWY9MSBtZV9yYW5nZT0xNiBjaHJvbWFfbWU9MSB0cmVsbGlzPTEgOHg4ZGN0PTAgY3FtPTAgZGVhZHpvbmU9MjEsMTEgZmFzdF9wc2tpcD0xIGNocm9tYV9xcF9vZmZzZXQ9LTIgdGhyZWFkcz0yIGxvb2thaGVhZF90aHJlYWRzPTEgc2xpY2VkX3RocmVhZHM9MCBucj0wIGRlY2ltYXRlPTEgaW50ZXJsYWNlZD0wIGJsdXJheV9jb21wYXQ9MCBjb25zdHJhaW5lZF9pbnRyYT0wIGJmcmFtZXM9MCB3ZWlnaHRwPTAga2V5aW50PTI1MCBrZXlpbnRfbWluPTUgc2NlbmVjdXQ9NDAgaW50cmFfcmVmcmVzaD0wIHJjX2xvb2thaGVhZD00MCByYz1jcmYgbWJ0cmVlPTEgY3JmPTM1LjAgcWNvbXA9MC42MCBxcG1pbj0wIHFwbWF4PTY5IHFwc3RlcD00IGlwX3JhdGlvPTEuNDAgYXE9MToxLjAwAIAAAAAgZYiEBHxGKAAIUscAAQiI4AAgcScnJ1111111111114AAAAAGQZo4CPhGAAAAB0GaVAI+EYAAAAAGQZpgEPCMAAAABkGagD/CMA==",
                    "preview_cdn_url": "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAMElEQVR42mOQKP9EU8QwasGoBaMWjFowasGQsKDZagtN0agFoxaMWjBqwagFQ8ICAFN55EywnbrWAAAAAElFTkSuQmCC",
                    "preview_width": 32,
                    "preview_height": 32
                  }}
                }}
              }}
            }}
          ]
        }}
      }}
    }}
  }}
}}
</script>

<script>
(function () {{
  const slides = [
    {{ label: "Slide 1 {lbl_slide_word} 3", color: "%23FCAF45", text: "{lbl_carousel_word} Slide 1 / 3" }},
    {{ label: "Slide 2 {lbl_slide_word} 3", color: "%23E1306C", text: "{lbl_carousel_word} Slide 2 / 3" }},
    {{ label: "Slide 3 {lbl_slide_word} 3", color: "%23833AB4", text: "{lbl_carousel_word} Slide 3 / 3" }}
  ];
  let slideIdx = 0;

  window.switchTab = function (tab) {{
    document.querySelectorAll(".if-view").forEach(function (v) {{
      v.classList.toggle("active", v.id === "view-" + tab);
    }});
    document.querySelectorAll("[data-tab-btn]").forEach(function (b) {{
      b.classList.toggle("active", b.getAttribute("data-tab-btn") === tab);
    }});
  }};

  document.querySelectorAll("[data-tab-btn]").forEach(function (btn) {{
    btn.addEventListener("click", function () {{
      window.switchTab(btn.getAttribute("data-tab-btn"));
    }});
  }});

  window.addEventListener("instafast:navigate", function (ev) {{
    if (ev.detail && ev.detail.tab) {{
      window.switchTab(ev.detail.tab);
    }}
  }});

  window.toggleLikeBtn = function (btn) {{
    const liked = btn.getAttribute("data-liked") === "1";
    btn.setAttribute("data-liked", liked ? "0" : "1");
    const svg = btn.querySelector("svg");
    const span = btn.querySelector("span");
    if (svg) {{
      svg.setAttribute("fill", liked ? "none" : "#FF3040");
      svg.setAttribute("stroke", liked ? "currentColor" : "#FF3040");
    }}
    if (span) span.textContent = liked ? "{lbl_like}" : "{lbl_liked}";
  }};

  window.stepCarousel = function (delta) {{
    slideIdx = (slideIdx + delta + slides.length) % slides.length;
    const s = slides[slideIdx];
    const img = document.getElementById("carousel-img");
    const counter = document.getElementById("carousel-counter");
    if (img) {{
      img.src = "data:image/svg+xml;utf8,%3Csvg xmlns='http://www.w3.org/2000/svg' width='900' height='500'%3E%3Crect width='900' height='500' fill='%23121212'/%3E%3Ctext x='450' y='255' text-anchor='middle' fill='" + s.color + "' font-size='36' font-family='sans-serif'%3E" + encodeURIComponent(s.text) + "%3C/text%3E%3C/svg%3E";
    }}
    if (counter) counter.textContent = s.label;
  }};

  window.testGhostStory = function () {{
    fetch("https://www.instagram.com/api/v1/stories/reel/seen", {{ method: "POST", body: '{{"story_id":"demo_1"}}' }}).catch(function () {{}});
  }};

  window.testGhostLive = function () {{
    fetch("https://www.instagram.com/api/v1/live/12345/heartbeat", {{ method: "POST" }}).catch(function () {{}});
  }};

  window.simulateAntiDelete = function () {{
    const msg = document.querySelector('[data-message-id="dm_101"]');
    if (msg && !msg.querySelector(".if-anti-delete-pill")) {{
      const pill = document.createElement("span");
      pill.className = "if-anti-delete-pill";
      pill.textContent = "{lbl_deleted_pill}";
      msg.appendChild(pill);
    }}
    if (window.__instafastBridge) {{
      window.__instafastBridge.captureAntiDelete(
        "thread_ana",
        "dm_101",
        "ana.foto",
        "Hey! Did you test the Ghost Direct and Anti-Delete features yet?",
        null
      );
    }}
  }};

  window.simulateViewOnce = function () {{
    if (window.__instafastBridge) {{
      const mid = "vo_demo_" + Date.now();
      const pngUrl = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAANklEQVR42mNottpCU8QwasGoBaMW0MGChwY5NEWjFoxaMGrBsLDgz3pXmqJRC0YtGLVgOFgAAOXmg3sSXQrGAAAAAElFTkSuQmCC";
      window.__instafastBridge.recordViewOnceItem({{
        itemId: mid,
        messageId: mid,
        threadId: "thread_ana",
        sender: "ana.foto",
        mediaUrl: pngUrl,
        mediaType: "image",
        viewMode: "once",
        timestampMs: Date.now()
      }});
      window.__instafastBridge.captureViewOnce(
        "thread_ana",
        mid,
        "ana.foto",
        pngUrl,
        "image",
        {{ viewMode: "once", timestampMs: Date.now() }}
      );
    }}
  }};

  function encodeDemoVarint(n) {{
    const out = [];
    let v = n >>> 0;
    while (v >= 0x80) {{
      out.push((v & 0x7f) | 0x80);
      v >>>= 7;
    }}
    out.push(v);
    return out;
  }}

  function wrapDemoProtoField(fieldNum, bytes) {{
    const tag = encodeDemoVarint((fieldNum << 3) | 2);
    const len = encodeDemoVarint(bytes.length);
    const res = new Uint8Array(tag.length + len.length + bytes.length);
    res.set(tag, 0);
    res.set(len, tag.length);
    res.set(bytes, tag.length + len.length);
    return res;
  }}

  window.simulateDgwRavenFrame = function () {{
    if (!window.__instafastBridge || typeof window.__instafastBridge.inspectBinaryWsFrame !== "function") return;
    const mid = "mid.$demo_dgw_" + Date.now();
    const pngUrl = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAIAAAD8GO2jAAAAMElEQVR42mOQKP9EU8QwasGoBaMWjFowasGQsKDZagtN0agFoxaMWjBqwagFQ8ICAFN55EywnbrWAAAAAElFTkSuQmCC";
    const deltaJson = JSON.stringify([{{
      data: {{
        slide_delta_processor: [{{
          __typename: "SlideUQPPNewRavenMessage",
          uq_seq_id: String(9000 + Math.floor(Math.random() * 900)),
          thread_fbid: "thread_ana",
          message: {{
            id: mid,
            message_id: mid,
            thread_fbid: "thread_ana",
            sender_fbid: "100001",
            timestamp_ms: String(Date.now()),
            content: {{
              __typename: "SlideMessageRavenImageContent",
              view_mode: 0,
              attachment: {{
                attachment_fbid: "dgw_" + Date.now(),
                attachment_cdn_url: pngUrl,
                preview_width: 32,
                preview_height: 32
              }}
            }}
          }}
        }}]
      }}
    }}]);

    const enc = new TextEncoder();
    const mailboxDelta = wrapDemoProtoField(2, enc.encode(deltaJson));
    const operation = wrapDemoProtoField(3, mailboxDelta);
    const lsResponse = wrapDemoProtoField(2, operation);
    let binStr = "";
    for (let i = 0; i < lsResponse.length; i++) binStr += String.fromCharCode(lsResponse[i]);
    const igFrameBytes = enc.encode(JSON.stringify({{ request_id: 4, payload: btoa(binStr) }}));

    // DGW DataFrame (frame_type = 13): 1B type + 2B streamId LE + 3B len LE + 2B ackId + payload
    const dgwLen = 2 + igFrameBytes.length;
    const frame = new Uint8Array(6 + dgwLen);
    frame[0] = 13;
    frame[1] = 1;
    frame[2] = 0;
    frame[3] = dgwLen & 0xff;
    frame[4] = (dgwLen >> 8) & 0xff;
    frame[5] = (dgwLen >> 16) & 0xff;
    frame[6] = 7;
    frame[7] = 0;
    frame.set(igFrameBytes, 8);

    window.__instafastBridge.inspectBinaryWsFrame("wss://gateway.instagram.com/ws/lightspeed", frame);

    const body = document.querySelector('#view-direct [data-thread-id="thread_ana"] [data-if-direct-messages="1"]');
    if (body) {{
      const bubble = document.createElement("div");
      bubble.className = "if-msg-bubble if-msg-in if-direct-media";
      bubble.setAttribute("data-if-media-type", "view_once");
      bubble.setAttribute("data-message-id", mid);
      bubble.setAttribute("data-username", "ana.foto");
      bubble.innerHTML = '<span>Você recebeu uma foto. Use o app do Instagram para ver. (DGW)</span><span data-if-actions="1"></span>';
      body.appendChild(bubble);
    }}
  }};
}})();
</script>
</body>
</html>
"##,
        theme_css = theme_css,
        theme_id = palette.id,
    )
}
