//! WebKitGTK 6.0 controller for InstaFast Plus.
//!
//! Manages per-account isolated `NetworkSession` & `NetworkProxySettings`, custom
//! `instafast://demo/` URI scheme for `--demo`, `UserContentManager` (DocumentStart/End
//! scripts, live `UserStyleSheet`, `UserContentFilterStore`, nonce-authenticated
//! `instafast` IPC), `decide-policy` external link handling, and live config hot-reload.

pub use crate::core::url_cleaner::is_embedded_auth_or_challenge_url;
use crate::core::config::{AccountProfile, AppConfig, ProxyConfig, ProxyKind};
use crate::core::crypto::generate_session_nonce;
use crate::core::paths::AppPaths;
use crate::core::url_cleaner::{clean_url, is_instagram_internal_url, is_safe_external_url};
use crate::ipc::{JsEnvelope, JsEvent, NavSection, RustCommand};
use crate::mods::{CompiledWebMods, compile_all, compile_rust_command_js, demo_sandbox, themes};
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Orientation, glib};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webkit6::prelude::*;
use webkit6::{
    AutoplayPolicy, CookiePersistentStorage, HardwareAccelerationPolicy, NavigationPolicyDecision,
    NavigationType, NetworkProxyMode, NetworkProxySettings, NetworkSession, PolicyDecision,
    PolicyDecisionType, Settings, URISchemeRequest, UserContentFilterStore,
    UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime,
    UserStyleLevel, UserStyleSheet, WebContext, WebView, WebsiteDataTypes, WebsitePolicies,
};

const INSTAGRAM_ORIGIN: &str = "https://www.instagram.com";
const DEMO_URI: &str = "instafast://demo/";
const FILTER_ID: &str = "instafast-mods";

thread_local! {
    static SCHEME_REGISTERED: Cell<bool> = const { Cell::new(false) };
    static DEMO_HTML_SLOT: RefCell<String> = const { RefCell::new(String::new()) };
}

struct AccountViewSet {
    account_id: String,
    session_nonce: String,
    session: NetworkSession,
    ucm: UserContentManager,
    filter_store: UserContentFilterStore,
    webview: WebView,
    active_stylesheet: Option<UserStyleSheet>,
    last_filter_json: String,
}

#[derive(Clone)]
pub struct WebViewHost {
    container: GtkBox,
    paths: AppPaths,
    is_demo: bool,
    safe_mode: bool,
    js_tx: async_channel::Sender<JsEvent>,
    open_external_flag: Rc<Cell<bool>>,
    clean_urls_flag: Rc<Cell<bool>>,
    active: Rc<RefCell<AccountViewSet>>,
}

impl WebViewHost {
    pub fn build(
        paths: &AppPaths,
        config: &AppConfig,
        is_demo: bool,
        safe_mode: bool,
        js_tx: async_channel::Sender<JsEvent>,
    ) -> Self {
        ensure_instafast_uri_scheme();

        let container = GtkBox::new(Orientation::Horizontal, 0);
        container.set_hexpand(true);
        container.set_vexpand(true);
        container.set_halign(Align::Fill);
        container.set_valign(Align::Fill);

        let open_external_flag = Rc::new(Cell::new(config.open_links_external));
        let clean_urls_flag = Rc::new(Cell::new(config.clean_outbound_urls));

        let account = config
            .active_account()
            .cloned()
            .unwrap_or_else(AccountProfile::default_primary);

        let view_set = build_account_view_set(
            paths,
            &account,
            config,
            is_demo,
            safe_mode,
            &js_tx,
            &open_external_flag,
            &clean_urls_flag,
        );
        container.append(&view_set.webview);

        let host = Self {
            container,
            paths: paths.clone(),
            is_demo,
            safe_mode,
            js_tx,
            open_external_flag,
            clean_urls_flag,
            active: Rc::new(RefCell::new(view_set)),
        };

        if is_demo {
            host.load_demo(config);
        } else {
            host.navigate_section(NavSection::Feed);
        }

        host
    }

    pub fn widget(&self) -> gtk4::Widget {
        self.container.clone().upcast()
    }

    pub fn load_demo(&self, config: &AppConfig) {
        let html = demo_sandbox::build_demo_html(config);
        DEMO_HTML_SLOT.with(|slot| {
            *slot.borrow_mut() = html;
        });
        self.active.borrow().webview.load_uri(DEMO_URI);
    }

    pub fn navigate_section(&self, section: NavSection) {
        let Some(route) = section.web_route() else {
            return;
        };

        if self.is_demo {
            let current = self.current_uri();
            if current.starts_with("instafast://demo") {
                if let Some(tab) = section.tab_id() {
                    self.dispatch(&RustCommand::NavigateTab {
                        tab: tab.to_owned(),
                    });
                }
            } else {
                self.active.borrow().webview.load_uri(DEMO_URI);
            }
            return;
        }

        let target = format!("{INSTAGRAM_ORIGIN}{route}");
        self.active.borrow().webview.load_uri(&target);
    }

    pub fn load_uri(&self, uri: &str) {
        self.active.borrow().webview.load_uri(uri);
    }

    pub fn current_uri(&self) -> String {
        self.active
            .borrow()
            .webview
            .uri()
            .map(|u| u.to_string())
            .unwrap_or_default()
    }

    pub fn go_back(&self) {
        let wv = self.active.borrow().webview.clone();
        if wv.can_go_back() {
            wv.go_back();
        }
    }

    pub fn go_forward(&self) {
        let wv = self.active.borrow().webview.clone();
        if wv.can_go_forward() {
            wv.go_forward();
        }
    }

    pub fn reload(&self) {
        self.active.borrow().webview.reload();
    }

    pub fn open_dev_tools(&self) {
        let active = self.active.borrow();
        if let Some(settings) = WebViewExt::settings(&active.webview) {
            settings.set_enable_developer_extras(true);
        }
        if let Some(inspector) = active.webview.inspector() {
            inspector.show();
        }
    }

    /// Dispatches a typed `RustCommand` into the active WebView via `window.__instafastDispatch`.
    pub fn dispatch(&self, cmd: &RustCommand) {
        let Ok(cmd_json) = serde_json::to_string(cmd) else {
            return;
        };
        let active = self.active.borrow();
        let js = compile_rust_command_js(&active.session_nonce, &cmd_json);
        active
            .webview
            .evaluate_javascript(&js, None, None, gio::Cancellable::NONE, |_| {});
    }

    /// Live hot-reloads CSS, WebKit Content Blocker rules, and runtime JS config without reloading the page.
    pub fn apply_config(&self, config: &AppConfig) {
        self.open_external_flag.set(config.open_links_external);
        self.clean_urls_flag.set(config.clean_outbound_urls);

        let mut active = self.active.borrow_mut();
        let compiled = compile_all(config, &active.session_nonce);

        // Update background color to match active theme
        let palette = themes::resolve_palette(config);
        if let Ok(rgba) = gdk4::RGBA::parse(&palette.window) {
            active.webview.set_background_color(&rgba);
        }

        // Replace live UserStyleSheet
        if !self.safe_mode {
            if let Some(old) = active.active_stylesheet.take() {
                active.ucm.remove_style_sheet(&old);
            }
            let next_sheet = UserStyleSheet::new(
                &compiled.web_css,
                UserContentInjectedFrames::TopFrame,
                UserStyleLevel::User,
                &[],
                &[],
            );
            active.ucm.add_style_sheet(&next_sheet);
            active.active_stylesheet = Some(next_sheet);

            if compiled.content_filters_json != active.last_filter_json {
                active.last_filter_json = compiled.content_filters_json.clone();
                apply_content_filters(&active.ucm, &active.filter_store, &compiled);
            }
        }

        // Push live config update to running JS
        let cmd = RustCommand::UpdateConfig {
            config: Box::new(config.clone()),
        };
        if let Ok(cmd_json) = serde_json::to_string(&cmd) {
            let js = compile_rust_command_js(&active.session_nonce, &cmd_json);
            active
                .webview
                .evaluate_javascript(&js, None, None, gio::Cancellable::NONE, |_| {});
        }
    }

    /// Switches to a different isolated `AccountProfile` (new `NetworkSession` + cookies + cache).
    pub fn switch_account(&self, account: &AccountProfile, config: &AppConfig) {
        if self.active.borrow().account_id == account.id {
            self.apply_config(config);
            return;
        }

        let new_set = build_account_view_set(
            &self.paths,
            account,
            config,
            self.is_demo,
            self.safe_mode,
            &self.js_tx,
            &self.open_external_flag,
            &self.clean_urls_flag,
        );

        while let Some(child) = self.container.first_child() {
            self.container.remove(&child);
        }
        self.container.append(&new_set.webview);
        *self.active.borrow_mut() = new_set;

        if self.is_demo {
            self.load_demo(config);
        } else {
            self.navigate_section(NavSection::Feed);
        }
    }

    pub fn clear_active_cache(&self) {
        let active = self.active.borrow();
        if let Some(wdm) = active.session.website_data_manager() {
            wdm.clear(
                WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE,
                glib::TimeSpan::from_seconds(0),
                gio::Cancellable::NONE,
                |res| {
                    if let Err(err) = res {
                        log::warn!("failed to clear WebKit cache: {err}");
                    }
                },
            );
        }
    }

    /// Clears cookies, storage, and cache of the active account's isolated WebKit
    /// `NetworkSession` (preserving local Vault data) and navigates to Instagram login.
    pub fn logout_active_account(&self) {
        let active = self.active.borrow();
        if let Some(wdm) = active.session.website_data_manager() {
            let wv = active.webview.clone();
            let is_demo = self.is_demo;
            let (done_tx, done_rx) = async_channel::bounded::<()>(1);
            wdm.clear(
                WebsiteDataTypes::COOKIES
                    | WebsiteDataTypes::LOCAL_STORAGE
                    | WebsiteDataTypes::SESSION_STORAGE
                    | WebsiteDataTypes::INDEXEDDB_DATABASES
                    | WebsiteDataTypes::DISK_CACHE
                    | WebsiteDataTypes::MEMORY_CACHE,
                glib::TimeSpan::from_seconds(0),
                gio::Cancellable::NONE,
                move |res| {
                    if let Err(err) = res {
                        log::warn!("failed to clear WebKit session data on logout: {err}");
                    }
                    let _ = done_tx.try_send(());
                },
            );
            glib::MainContext::default().spawn_local(async move {
                let _ = done_rx.recv().await;
                if !is_demo {
                    wv.load_uri("https://www.instagram.com/accounts/login/");
                }
            });
        } else if !self.is_demo {
            active
                .webview
                .load_uri("https://www.instagram.com/accounts/login/");
        }
    }

    /// Reads `instagram.com` cookies (including `HttpOnly` session cookies) from the active
    /// account's isolated WebKit `NetworkSession::cookie_manager()`.
    ///
    /// Must be awaited on the GTK/GLib main context. Never logs cookie values.
    pub async fn get_instagram_cookies(&self, account_id: &str) -> Vec<(String, String)> {
        if self.is_demo {
            return Vec::new();
        }

        let cookie_manager = {
            let active = self.active.borrow();
            if !account_id.is_empty() && active.account_id != account_id {
                return Vec::new();
            }
            active.session.cookie_manager()
        };

        let Some(cm) = cookie_manager else {
            return Vec::new();
        };

        let mut merged = std::collections::BTreeMap::<String, String>::new();

        match cm.cookies_future("https://www.instagram.com/").await {
            Ok(mut cookies) => {
                for cookie in &mut cookies {
                    if let (Some(name), Some(value)) = (cookie.name(), cookie.value()) {
                        let k = name.as_str().trim();
                        if !k.is_empty() && !value.is_empty() {
                            merged.insert(k.to_owned(), value.to_string());
                        }
                    }
                }
            }
            Err(err) => {
                log::warn!("failed to read WebKit cookies for instagram.com: {err}");
            }
        }

        const KEY_COOKIES: &[&str] = &[
            "sessionid",
            "ds_user_id",
            "csrftoken",
            "mid",
            "rur",
            "ig_did",
        ];
        let missing_any_key = KEY_COOKIES.iter().any(|k| !merged.contains_key(*k));
        if missing_any_key {
            match cm.all_cookies_future().await {
                Ok(mut all_cookies) => {
                    for cookie in &mut all_cookies {
                        let domain_matches = cookie.domain().is_some_and(|dom| {
                            let d = dom.as_str().trim().trim_start_matches('.').to_ascii_lowercase();
                            d == "instagram.com" || d.ends_with(".instagram.com")
                        });
                        if !domain_matches {
                            continue;
                        }
                        if let (Some(name), Some(value)) = (cookie.name(), cookie.value()) {
                            let k = name.as_str().trim();
                            if !k.is_empty() && !value.is_empty() {
                                merged.entry(k.to_owned()).or_insert_with(|| value.to_string());
                            }
                        }
                    }
                }
                Err(err) => {
                    log::warn!("failed to enumerate all WebKit cookies: {err}");
                }
            }
        }

        merged.into_iter().collect()
    }
}

fn ensure_instafast_uri_scheme() {
    SCHEME_REGISTERED.with(|flag| {
        if flag.get() {
            return;
        }
        if let Some(ctx) = WebContext::default() {
            if let Some(sec) = ctx.security_manager() {
                sec.register_uri_scheme_as_secure("instafast");
                sec.register_uri_scheme_as_cors_enabled("instafast");
            }
            ctx.register_uri_scheme("instafast", |req: &URISchemeRequest| {
                let html = DEMO_HTML_SLOT.with(|slot| slot.borrow().clone());
                let bytes = html.into_bytes();
                let len = bytes.len() as i64;
                let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
                req.finish(&stream, len, Some("text/html; charset=utf-8"));
            });
            flag.set(true);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn build_account_view_set(
    paths: &AppPaths,
    account: &AccountProfile,
    config: &AppConfig,
    is_demo: bool,
    safe_mode: bool,
    js_tx: &async_channel::Sender<JsEvent>,
    open_external_flag: &Rc<Cell<bool>>,
    clean_urls_flag: &Rc<Cell<bool>>,
) -> AccountViewSet {
    let session = if is_demo {
        NetworkSession::new_ephemeral()
    } else {
        let _ = paths.ensure_account(&account.id);
        let data_dir = paths.account_session_dir(&account.id);
        let cache_dir = paths.account_cache_dir(&account.id);
        let s = NetworkSession::new(
            Some(&data_dir.to_string_lossy()),
            Some(&cache_dir.to_string_lossy()),
        );
        if let Some(cm) = s.cookie_manager() {
            let cookies = paths.account_cookies_path(&account.id);
            cm.set_persistent_storage(&cookies.to_string_lossy(), CookiePersistentStorage::Sqlite);
        }
        s
    };

    apply_proxy_to_session(&session, &account.proxy);

    // Bridge WebKit-initiated downloads into InstaFast's DownloadManager
    {
        let tx = js_tx.clone();
        session.connect_download_started(move |_, dl| {
            let uri = dl
                .request()
                .and_then(|r| r.uri())
                .map(|u| u.to_string())
                .unwrap_or_default();
            if uri.is_empty() || uri.starts_with("blob:") {
                return;
            }
            dl.cancel();
            let _ = tx.try_send(JsEvent::DownloadMedia {
                url: uri,
                media_type: "feed_photo".to_owned(),
                filename_hint: None,
                audio_url: None,
                username: None,
                max_resolution: true,
            });
        });
    }

    let session_nonce = generate_session_nonce();
    let compiled = compile_all(config, &session_nonce);
    let ucm = UserContentManager::new();

    let mut active_stylesheet = None;
    let filter_dir = paths.content_filter_dir();
    let _ = std::fs::create_dir_all(&filter_dir);
    let filter_store = UserContentFilterStore::new(&filter_dir.to_string_lossy());

    if !safe_mode {
        let start_script = UserScript::new(
            &compiled.js_start,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        );
        ucm.add_script(&start_script);

        let end_script = UserScript::new(
            &compiled.js_end,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::End,
            &[],
            &[],
        );
        ucm.add_script(&end_script);

        let sheet = UserStyleSheet::new(
            &compiled.web_css,
            UserContentInjectedFrames::TopFrame,
            UserStyleLevel::User,
            &[],
            &[],
        );
        ucm.add_style_sheet(&sheet);
        active_stylesheet = Some(sheet);

        apply_content_filters(&ucm, &filter_store, &compiled);
    }

    // Nonce-authenticated JS -> Rust IPC bridge
    ucm.register_script_message_handler("instafast", None);
    {
        let expected_nonce = session_nonce.clone();
        let tx = js_tx.clone();
        ucm.connect_script_message_received(Some("instafast"), move |_, value| {
            let raw = if value.is_string() {
                value.to_str().to_string()
            } else if let Some(json) = value.to_json(0) {
                json.to_string()
            } else {
                return;
            };

            match serde_json::from_str::<JsEnvelope>(&raw) {
                Ok(envelope) => {
                    if envelope.nonce == expected_nonce {
                        let _ = tx.try_send(envelope.event);
                    } else {
                        log::warn!("rejected JsEvent with invalid session nonce");
                    }
                }
                Err(err) => {
                    log::debug!("ignored unparseable JsEvent payload: {err}");
                }
            }
        });
    }

    let settings = Settings::new();
    settings.set_enable_javascript(true);
    settings.set_enable_developer_extras(true);
    settings.set_enable_smooth_scrolling(true);
    settings.set_enable_webgl(true);
    settings.set_enable_webaudio(true);
    settings.set_enable_media(true);
    settings.set_enable_mediasource(true);
    settings.set_enable_media_stream(true);
    settings.set_enable_encrypted_media(true);
    settings.set_enable_page_cache(true);
    settings.set_enable_html5_local_storage(true);
    settings.set_enable_html5_database(true);
    settings.set_javascript_can_access_clipboard(true);
    settings.set_media_playback_requires_user_gesture(false);
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some() {
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
    } else {
        settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Always);
    }
    const DEFAULT_CHROME_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";
    let ua = account
        .user_agent_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_CHROME_UA);
    settings.set_user_agent(Some(ua));

    let policies = WebsitePolicies::builder()
        .autoplay(AutoplayPolicy::Allow)
        .build();

    let webview = WebView::builder()
        .network_session(&session)
        .user_content_manager(&ucm)
        .settings(&settings)
        .website_policies(&policies)
        .hexpand(true)
        .vexpand(true)
        .build();
    webview.set_halign(Align::Fill);
    webview.set_valign(Align::Fill);

    let palette = themes::resolve_palette(config);
    if let Ok(rgba) = gdk4::RGBA::parse(&palette.window) {
        webview.set_background_color(&rgba);
    }

    // Auto-recover when the web process dies. WebKitGTK's GStreamer MSE stack
    // has known crashes (e.g. SourceBufferPrivateGStreamer ->
    // MediaPlayerPrivateGStreamerMSE::emitStreams, upstream bug 260455 family)
    // triggered by Instagram's Reels/video player; without this handler the
    // webview is left frozen and unclickable. Mirrors Epiphany's reload model,
    // with a backoff so a crash loop cannot spin.
    {
        let wv_weak = webview.downgrade();
        let crash_count = Rc::new(std::cell::Cell::new(0u32));
        let reset_counter = Rc::clone(&crash_count);
        webview.connect_web_process_terminated(move |_, reason| {
            let reset_counter = reset_counter.clone();
            let count = crash_count.get().saturating_add(1);
            crash_count.set(count);
            let delay_ms: u64 = if count > 3 { 5_000 } else { 400 };
            log::warn!(
                "webkit web process terminated (reason {reason:?}, count {count}); reloading in {delay_ms}ms"
            );
            let Some(wv) = wv_weak.upgrade() else {
                return;
            };
            glib::timeout_add_local_once(
                std::time::Duration::from_millis(delay_ms),
                move || {
                    wv.reload();
                },
            );
            glib::timeout_add_local_once(std::time::Duration::from_secs(60), move || {
                reset_counter.set(0);
            });
        });
    }

    // Intercept ONLY explicit user-clicked external links when `open_links_external` is enabled.
    // Never intercept automatic subframe/iframe/challenge/auth/form navigations.
    {
        let open_ext = open_external_flag.clone();
        let clean_flag = clean_urls_flag.clone();
        let tx = js_tx.clone();
        webview.connect_decide_policy(move |wv, decision: &PolicyDecision, kind| {
            if !matches!(
                kind,
                PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction
            ) {
                return false;
            }
            let Some(nav) = decision.downcast_ref::<NavigationPolicyDecision>() else {
                return false;
            };
            let Some(action) = nav.navigation_action() else {
                return false;
            };
            let Some(uri) = action.request().and_then(|r| r.uri()).map(|u| u.to_string()) else {
                return false;
            };
            if uri.starts_with("instafast://")
                || uri.starts_with("about:")
                || uri.starts_with("blob:")
                || uri.starts_with("data:")
            {
                return false;
            }
            if kind == PolicyDecisionType::NewWindowAction {
                if is_instagram_internal_url(&uri) {
                    decision.ignore();
                    wv.load_uri(&uri);
                    return true;
                }
                if !is_embedded_auth_or_challenge_url(&uri) && is_safe_external_url(&uri) {
                    let final_url = if clean_flag.get() {
                        clean_url(&uri)
                    } else {
                        uri
                    };
                    decision.ignore();
                    let _ = tx.try_send(JsEvent::OpenExternalUrl { url: final_url });
                    return true;
                }
                return false;
            }
            let is_user_link = action.navigation_type() == NavigationType::LinkClicked;
            if !is_user_link {
                return false;
            }
            if is_instagram_internal_url(&uri) || is_embedded_auth_or_challenge_url(&uri) {
                return false;
            }
            if open_ext.get() && is_safe_external_url(&uri) {
                let final_url = if clean_flag.get() {
                    clean_url(&uri)
                } else {
                    uri
                };
                decision.ignore();
                let _ = tx.try_send(JsEvent::OpenExternalUrl { url: final_url });
                return true;
            }
            false
        });
    }
    // Fallback for Story link stickers / JS `window.open(...)` that reach `create` directly.
    {
        let clean_flag = clean_urls_flag.clone();
        let tx = js_tx.clone();
        webview.connect_create(move |wv, action| {
            if let Some(uri) = action.request().and_then(|r| r.uri()).map(|u| u.to_string()) {
                if is_instagram_internal_url(&uri) {
                    wv.load_uri(&uri);
                } else if !is_embedded_auth_or_challenge_url(&uri) && is_safe_external_url(&uri) {
                    let final_url = if clean_flag.get() {
                        clean_url(&uri)
                    } else {
                        uri
                    };
                    let _ = tx.try_send(JsEvent::OpenExternalUrl { url: final_url });
                }
            }
            None
        });
    }

    AccountViewSet {
        account_id: account.id.clone(),
        session_nonce,
        session,
        ucm,
        filter_store,
        webview,
        active_stylesheet,
        last_filter_json: compiled.content_filters_json,
    }
}

fn apply_content_filters(
    ucm: &UserContentManager,
    store: &UserContentFilterStore,
    compiled: &CompiledWebMods,
) {
    ucm.remove_all_filters();
    if !compiled.has_content_filters() {
        return;
    }
    let bytes = glib::Bytes::from_owned(compiled.content_filters_json.clone().into_bytes());
    let ucm_clone = ucm.clone();
    store.save(FILTER_ID, &bytes, gio::Cancellable::NONE, move |res| {
        match res {
            Ok(filter) => {
                ucm_clone.add_filter(&filter);
            }
            Err(err) => {
                log::warn!("failed to compile WebKit content filter rules: {err}");
            }
        }
    });
}

fn apply_proxy_to_session(session: &NetworkSession, proxy: &ProxyConfig) {
    match proxy.kind {
        ProxyKind::System => {
            session.set_proxy_settings(NetworkProxyMode::Default, None);
        }
        ProxyKind::Direct => {
            session.set_proxy_settings(NetworkProxyMode::NoProxy, None);
        }
        ProxyKind::Http | ProxyKind::Https | ProxyKind::Socks5 => {
            if let Some(uri) = proxy.to_uri() {
                let ignore_refs: Vec<&str> = proxy.ignore_hosts.iter().map(|s| s.as_str()).collect();
                let settings = NetworkProxySettings::new(Some(&uri), &ignore_refs);
                session.set_proxy_settings(NetworkProxyMode::Custom, Some(&settings));
            } else {
                session.set_proxy_settings(NetworkProxyMode::Default, None);
            }
        }
    }
}
