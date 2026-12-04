use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use gdk4::prelude::TextureExt;

use instafast_plus::core::accounts::AccountManager;
use instafast_plus::core::app_lock::{AppLockState, UnlockOutcome, detect_biometric_backend};
use instafast_plus::core::config::{
    AppConfig, BUILTIN_THEME_IDS, ConfigStore, Language, LockMethod, ProxyConfig,
};
use instafast_plus::core::crypto::{
    generate_session_nonce, hash_lock_secret_with_rounds, verify_lock_secret,
};
use instafast_plus::core::paths::AppPaths;
use instafast_plus::core::url_cleaner::{clean_url, is_instagram_redirect_host};
use instafast_plus::ipc::{
    JsEnvelope, JsEvent, RustCommand, SyncUserEntry, UnfollowSpeedProfile, UnfollowTarget,
    ViewOnceResolvedItem,
};
use instafast_plus::mods::{self, content_filters, demo_sandbox, js_end, js_start, themes};
#[cfg(target_os = "linux")]
use instafast_plus::ui::icons::{IconName, render_svg_icon};
use instafast_plus::vault::{
    AntiDeleteFilter, ArchiveViewOnceInput, DownloadMediaType, DownloadRequest, DownloadStatus,
    FollowerRelationship, InstagramSessionCookies, MediaCandidate, MobileFetchError,
    MobileFetchRequest, RecordDirectMessageInput, RecordViewOnceInput, TranslationContext,
    TranslationRequest, Vault, VaultConfig, VaultDb, VaultError, ViewOnceMobileClient,
    select_max_resolution_url,
};

// ---------------------------------------------------------------------------
// 1. Config defaults & serialization round-trip across all 8 feature groups
// ---------------------------------------------------------------------------

#[test]
fn config_defaults_and_round_trip_cover_all_8_categories() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    paths.ensure().expect("ensure paths");
    let store = ConfigStore::from_paths(&paths);

    // Verify Instagram original color scheme is the default theme
    let mut cfg = AppConfig::default();
    assert_eq!(cfg.theme_id, "instagram_dark");
    assert_eq!(cfg.language, Language::PtBr);
    assert!(BUILTIN_THEME_IDS.contains(&"instagram_dark"));
    assert!(BUILTIN_THEME_IDS.contains(&"instagram_light"));
    assert!(BUILTIN_THEME_IDS.contains(&"amoled"));
    assert!(BUILTIN_THEME_IDS.contains(&"custom"));

    // Toggle representative fields across all 8 categories
    // 1) Privacy & Ghost Mode
    cfg.ghost_story = true;
    cfg.ghost_live = true;
    cfg.ghost_direct = true;
    cfg.anti_typing = true;
    cfg.hide_online_status = true;
    cfg.hide_last_activity = true;
    cfg.manual_mark_read = true;
    cfg.anti_delete = true;
    cfg.hidden_chats = vec!["thread_secret_1".to_owned()];
    cfg.locked_chats = vec!["thread_locked_1".to_owned()];
    cfg.biometric_unlock_enabled = true;
    cfg.auto_lock_minutes = 15;

    // 2) Media Downloads
    cfg.download_feed_photos = true;
    cfg.download_feed_videos = true;
    cfg.download_reels = true;
    cfg.download_stories = true;
    cfg.download_highlights = true;
    cfg.download_igtv = true;
    cfg.download_profile_pics = true;
    cfg.download_carousels = true;
    cfg.download_direct_media = true;
    cfg.download_audio_messages = true;
    cfg.download_stories_with_music = true;
    cfg.anti_view_once_download = true;
    cfg.triple_tap_download = true;
    cfg.download_max_resolution = true;
    cfg.download_dir = dir.path().join("downloads");

    // 3) Profiles & Followers
    cfg.unfollow_tracker_enabled = true;
    cfg.follows_you_indicator = true;
    cfg.non_reciprocal_detector = true;
    cfg.unfollow_whitelist = vec!["vip_friend".to_owned()];
    cfg.zoom_profile_pics = true;
    cfg.max_res_profile_pics = true;
    cfg.copy_bio = true;
    cfg.copy_username = true;

    // 4) Ad Blocking
    cfg.block_feed_ads = true;
    cfg.block_story_ads = true;
    cfg.block_reels_ads = true;
    cfg.block_shopping_ads = true;
    cfg.hide_sponsored_posts = true;

    // 5) Media Quality
    cfg.hq_photo_upload = true;
    cfg.hq_story_upload = true;
    cfg.hq_reels_upload = true;
    cfg.enhanced_camera_quality = true;
    cfg.disable_auto_crop = true;
    cfg.fullscreen_stories = true;
    cfg.extend_story_duration = true;

    // 6) UI Customization
    cfg.theme_id = "custom".to_owned();
    cfg.custom_accent_color = Some("#E1306C".to_owned());
    cfg.custom_font_family = "Inter".to_owned();
    cfg.custom_icon_pack = "rounded".to_owned();
    cfg.direct_wallpaper_path = Some(PathBuf::from("/tmp/bg.png"));
    cfg.chat_themes = HashMap::from([("thread_1".to_owned(), "sunset".to_owned())]);
    cfg.customize_top_bar = true;
    cfg.customize_nav_bar = true;
    cfg.hide_theme_button = true;
    cfg.disable_double_tap_like = true;
    cfg.disable_camera_swipe = true;
    cfg.disable_direct_swipe = true;
    cfg.long_press_zoom_images = true;

    // 7) Media Playback
    cfg.video_progress_bar = true;
    cfg.video_manual_seek = true;
    cfg.reels_start_with_audio = true;
    cfg.stories_autoplay = false;
    cfg.disable_stories_auto_advance = true;
    cfg.media_preview_enabled = true;

    // 8) Text & Communication
    cfg.copy_comments = true;
    cfg.copy_captions = true;
    cfg.selectable_bio = true;
    cfg.translate_comments = true;
    cfg.translate_posts = true;
    cfg.translate_direct = true;
    cfg.translate_target_lang = "en".to_owned();
    cfg.clickable_comment_links = true;
    cfg.open_links_external = true;
    cfg.forward_messages_enabled = true;
    cfg.multi_account_enabled = true;

    store.save(&cfg).expect("save config");
    let loaded = store.load();
    assert_eq!(loaded, cfg);
}

// ---------------------------------------------------------------------------
// 2. App Lock & Per-Chat Lock PBKDF2 hashing/verification
// ---------------------------------------------------------------------------

#[test]
fn app_lock_and_chat_lock_pbkdf2_lifecycle() {
    let mut cfg = AppConfig::default();
    let t0 = Instant::now();
    let mut lock = AppLockState::from_config_at(&cfg, t0).with_rounds(1_000);

    assert!(!lock.is_enabled());
    assert!(!lock.is_locked());

    // Direct PBKDF2 verifier check
    let hash = hash_lock_secret_with_rounds(LockMethod::Pin, "2580", 1_000).expect("hash pin");
    assert!(verify_lock_secret(LockMethod::Pin, &hash, "2580"));
    assert!(!verify_lock_secret(LockMethod::Pin, &hash, "0000"));

    // Setup App Lock
    lock.setup_lock(&mut cfg, LockMethod::Pin, "1234", "1234", 5)
        .expect("setup app lock");
    assert!(lock.is_enabled());
    assert!(cfg.app_lock_enabled);
    assert!(cfg.app_lock_verifier.is_some());

    // Lock and test exponential backoff (0s on tries 1..=2, 1s on try 3)
    assert!(lock.lock_now());
    assert!(lock.is_locked());
    for attempt in 1..=2 {
        let outcome = lock.try_unlock_at("9999", t0);
        assert_eq!(
            outcome,
            UnlockOutcome::WrongSecret {
                failures: attempt,
                wait: Duration::ZERO
            }
        );
    }
    let third = lock.try_unlock_at("9999", t0);
    assert!(matches!(
        third,
        UnlockOutcome::WrongSecret { failures: 3, wait } if wait >= Duration::from_secs(1)
    ));
    assert!(matches!(
        lock.try_unlock_at("1234", t0),
        UnlockOutcome::LockedOut { .. }
    ));

    // After cooldown expires, correct PIN unlocks
    let t1 = t0 + Duration::from_secs(5);
    assert_eq!(lock.try_unlock_at("1234", t1), UnlockOutcome::Unlocked);
    assert!(!lock.is_locked());

    // Inactivity auto-lock after 5 minutes
    let t2 = t1 + Duration::from_secs(5 * 60 + 1);
    assert!(lock.check_inactivity_at(t2));
    assert!(lock.is_locked());

    // Per-chat lock with dedicated password
    cfg.locked_chats.push("dm_vip".to_owned());
    lock.setup_chat_lock(&mut cfg, LockMethod::Password, "secretpass", "secretpass")
        .expect("setup chat lock");
    assert!(lock.is_chat_currently_locked(&cfg, "dm_vip"));
    assert!(!lock.try_unlock_chat("dm_vip", "wrongpass").expect("try"));
    assert!(lock.is_chat_currently_locked(&cfg, "dm_vip"));
    assert!(lock.try_unlock_chat("dm_vip", "secretpass").expect("try"));
    assert!(!lock.is_chat_currently_locked(&cfg, "dm_vip"));
    lock.relock_chat(Some("dm_vip"));
    assert!(lock.is_chat_currently_locked(&cfg, "dm_vip"));

    // Biometric detection never panics
    let _ = detect_biometric_backend();
}

// ---------------------------------------------------------------------------
// 3. SQLCipher Vault: Anti-Delete, Anti-View-Once, Downloads, Followers, Translate
// ---------------------------------------------------------------------------

#[tokio::test]
async fn vault_end_to_end_persistence_and_encryption() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("vault.sqlite");
    let download_dir = dir.path().join("downloads");
    let key = [0x5Au8; 32];

    let vault = Vault::open(VaultConfig {
        db_path: db_path.clone(),
        db_key: key,
        download_dir: download_dir.clone(),
        managed_state_dir: Some(dir.path().to_path_buf()),
        download_concurrency: 2,
        translate_endpoint: None,
        demo_mode: true,
        progress_tx: None,
        runtime_handle: Some(tokio::runtime::Handle::current()),
    })
    .expect("open vault");

    // Wrong key must fail
    let wrong_key = [0x11u8; 32];
    match VaultDb::open(&db_path, &wrong_key) {
        Err(VaultError::WrongKey) => {}
        Err(other) => panic!("expected WrongKey, got {other}"),
        Ok(_) => panic!("wrong key must fail"),
    }

    // A) Anti-Delete preservation
    vault
        .record_direct_message(&RecordDirectMessageInput {
            account_id: "primary".to_owned(),
            message_id: "msg_100".to_owned(),
            thread_id: "thread_alpha".to_owned(),
            sender: "alice".to_owned(),
            content: "Mensagem secreta antes de apagar".to_owned(),
            media_url: None,
            timestamp: 1_700_000_000,
        })
        .expect("record dm");

    let preserved = vault
        .mark_message_deleted("primary", "msg_100", Some("thread_alpha"), 1_700_000_060)
        .expect("mark deleted")
        .expect("deleted record");
    assert_eq!(preserved.content, "Mensagem secreta antes de apagar");
    assert_eq!(
        vault
            .count_deleted_messages(Some("primary"))
            .expect("count"),
        1
    );

    let list = vault
        .list_deleted_messages(&AntiDeleteFilter {
            account_id: Some("primary".to_owned()),
            thread_id: None,
            search: Some("secreta".to_owned()),
            limit: 10,
            offset: 0,
        })
        .expect("list deleted");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].sender, "alice");

    // B) Anti-View-Once capture
    let vo = vault
        .record_view_once_capture(&RecordViewOnceInput {
            account_id: "primary".to_owned(),
            capture_id: "vo_1".to_owned(),
            thread_id: "thread_alpha".to_owned(),
            sender: "bob".to_owned(),
            media_type: "photo".to_owned(),
            source_url: "data:image/png;base64,iVBORw0KGgo=".to_owned(),
            local_path: download_dir
                .join("view_once/vo_1.png")
                .display()
                .to_string(),
            caption: "Foto temporária".to_owned(),
            captured_at: 1_700_000_100,
        })
        .expect("record view-once");
    assert_eq!(vo.sender, "bob");
    let vo_list = vault
        .list_view_once_captures(Some("primary"), 10)
        .expect("list view-once");
    assert_eq!(vo_list.len(), 1);

    // C) Downloads history + max-res CDN upgrade
    let (best_url, res) = select_max_resolution_url(
        "https://cdn.instagram.com/s150x150/pic.jpg",
        &[
            MediaCandidate {
                url: "https://cdn.instagram.com/low.jpg".to_owned(),
                width: 320,
                height: 320,
            },
            MediaCandidate {
                url: "https://cdn.instagram.com/hd.jpg".to_owned(),
                width: 1080,
                height: 1350,
            },
        ],
        true,
    );
    assert_eq!(best_url, "https://cdn.instagram.com/hd.jpg");
    assert_eq!(res, "1080x1350");

    let dl = vault
        .download_now(DownloadRequest {
            account_id: "primary".to_owned(),
            media_type: DownloadMediaType::FeedPhoto,
            source_url: "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/".to_owned(),
            username: Some("creator_br".to_owned()),
            filename_hint: Some("post_1.jpg".to_owned()),
            max_resolution: true,
            ..DownloadRequest::default()
        })
        .await
        .expect("download_now");
    assert_eq!(dl.status, DownloadStatus::Completed);
    assert!(PathBuf::from(&dl.local_path).exists());
    let history = vault
        .list_downloads(Some("primary"), 20)
        .expect("list downloads");
    assert_eq!(history.len(), 1);

    // D) Followers / Unfollow Tracker diff & Non-Reciprocal detection
    let _first = vault
        .sync_follower_usernames(
            "primary",
            &[
                "ana".to_owned(),
                "bruno".to_owned(),
                "carla".to_owned(),
            ],
            &[
                "ana".to_owned(),
                "bruno".to_owned(),
                "celebridade".to_owned(),
            ],
        )
        .expect("first sync");
    assert!(vault.is_following_me("primary", "ana").expect("follows"));
    assert!(!vault.is_following_me("primary", "celebridade").expect("follows"));

    let non_recip = vault
        .non_reciprocal_followers("primary")
        .expect("non-reciprocal");
    assert_eq!(non_recip.len(), 1);
    assert_eq!(non_recip[0].username, "celebridade");

    // Second sync: "bruno" unfollowed us!
    let second = vault
        .sync_follower_usernames(
            "primary",
            &["ana".to_owned(), "carla".to_owned()],
            &[
                "ana".to_owned(),
                "bruno".to_owned(),
                "celebridade".to_owned(),
            ],
        )
        .expect("second sync");
    let unfollowed_names: Vec<&str> = second
        .unfollowed_me
        .iter()
        .map(|e| e.username.as_str())
        .collect();
    assert_eq!(unfollowed_names, vec!["bruno"]);

    let events = vault
        .list_unfollow_events("primary", Some(FollowerRelationship::Follower), 10)
        .expect("unfollow events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].username, "bruno");

    let overview = vault.followers_overview("primary").expect("overview");
    assert_eq!(overview.followers_count, 2);
    assert_eq!(overview.following_count, 3);
    assert_eq!(overview.non_reciprocal_count, 2); // bruno + celebridade

    // Remove following user (auto-unfollow result)
    assert!(
        vault
            .remove_following_user("primary", "@Celebridade")
            .expect("remove following")
    );
    assert!(
        !vault
            .remove_following_user("primary", "celebridade")
            .expect("second remove false")
    );
    let after_unfollow = vault
        .list_non_reciprocal_followers("primary")
        .expect("list non-reciprocal");
    assert_eq!(after_unfollow.len(), 1);
    assert_eq!(after_unfollow[0].username, "bruno");
    let following_unfollows = vault
        .list_unfollow_events("primary", Some(FollowerRelationship::Following), 10)
        .expect("following unfollow events");
    assert_eq!(following_unfollows.len(), 1);
    assert_eq!(following_unfollows[0].username, "celebridade");

    // E) Translation cache (SQLCipher)
    let req = TranslationRequest {
        request_id: "tr_1".to_owned(),
        text: "Hello world!".to_owned(),
        source_lang: Some("en".to_owned()),
        target_lang: "pt-BR".to_owned(),
        context: TranslationContext::Comment,
    };
    let first_tr = vault.translate(&req).await;
    assert!(!first_tr.cached);
    assert!(!first_tr.translated_text.is_empty());

    let second_tr = vault.translate(&req).await;
    assert!(second_tr.cached);
    assert_eq!(second_tr.translated_text, first_tr.translated_text);
}

// ---------------------------------------------------------------------------
// 4. Mods: Themes, Content Filters, JS Start/End Hooks, Demo Sandbox
// ---------------------------------------------------------------------------

#[test]
fn mods_themes_filters_scripts_and_demo_sandbox() {
    // Default Instagram Dark theme
    let dark_cfg = AppConfig::default();
    let dark_palette = themes::resolve_palette(&dark_cfg);
    assert_eq!(dark_palette.id, "instagram_dark");
    assert!(dark_palette.is_dark);
    assert_eq!(dark_palette.window, "#000000");
    assert_eq!(dark_palette.surface, "#121212");
    assert_eq!(dark_palette.border, "#262626");
    assert_eq!(dark_palette.text, "#F5F5F5");

    // Instagram Light theme
    let light_cfg = AppConfig {
        theme_id: "instagram_light".to_owned(),
        ..AppConfig::default()
    };
    let light_palette = themes::resolve_palette(&light_cfg);
    assert!(!light_palette.is_dark);
    assert_eq!(light_palette.window, "#FFFFFF");
    assert_eq!(light_palette.surface, "#FAFAFA");
    assert_eq!(light_palette.border, "#DBDBDB");
    assert_eq!(light_palette.text, "#000000");

    // Custom theme + accent + font + Direct wallpaper + per-chat theme + UI chrome flags
    let mut custom_cfg = AppConfig {
        theme_id: "custom".to_owned(),
        custom_accent_color: Some("#FF5500".to_owned()),
        custom_font_family: "JetBrains Mono".to_owned(),
        direct_wallpaper_path: Some(PathBuf::from("/tmp/wallpaper.jpg")),
        hide_theme_button: true,
        customize_top_bar: true,
        customize_nav_bar: true,
        ghost_story: true,
        ghost_live: true,
        ghost_direct: true,
        anti_typing: true,
        hide_online_status: true,
        hide_last_activity: true,
        manual_mark_read: true,
        anti_delete: true,
        block_feed_ads: true,
        block_story_ads: true,
        block_reels_ads: true,
        block_shopping_ads: true,
        hide_sponsored_posts: true,
        ..AppConfig::default()
    };
    custom_cfg
        .chat_themes
        .insert("dm_1".to_owned(), "ocean".to_owned());

    let nonce = generate_session_nonce();
    let compiled = mods::compile_all(&custom_cfg, &nonce);

    // Theme CSS assertions
    assert!(compiled.gtk_css.contains("#FF5500"));
    assert!(compiled.web_css.contains("JetBrains Mono"));
    assert!(compiled.web_css.contains("wallpaper.jpg"));

    // Content filters valid JSON & WebKit schema compliance
    let parsed_rules: Vec<serde_json::Value> =
        serde_json::from_str(&compiled.content_filters_json).expect("valid JSON");
    assert_eq!(parsed_rules.len(), compiled.content_filter_rule_count);
    assert!(!parsed_rules.is_empty());
    for rule in &parsed_rules {
        content_filters::validate_rule_schema(rule).expect("valid WebKit content filter rule");
    }

    // JS start hooks (privacy, ghost mode, anti-delete, anti-view-once, HQ upload, AV1/HEVC guard)
    let start = js_start::build_js_start(&custom_cfg, &nonce);
    assert!(start.contains(&nonce));
    assert!(start.contains("__instafastMarkRead"));
    assert!(start.contains("anti_delete_capture"));
    assert!(start.contains("anti_view_once_capture"));
    assert!(start.contains("ghost_story"));
    assert!(start.contains("ghost_live"));
    assert!(start.contains("ghost_direct"));
    assert!(start.contains("anti_typing"));
    assert!(start.contains("decodingInfo"));
    assert!(start.contains("av01"));
    assert!(start.contains("isDirectInspectableUrl"));
    assert!(start.contains("__instafastMediaRegistry"));
    assert!(start.contains("__instafastFriendshipCache"));
    assert!(start.contains("sync_followers_now"));
    assert!(start.contains("cancel_followers_sync"));
    assert!(start.contains("unfollow_users"));
    assert!(start.contains("pause_auto_unfollow"));
    assert!(start.contains("resume_auto_unfollow"));
    assert!(start.contains("stop_auto_unfollow"));
    assert!(start.contains("nativeFetch"));
    assert!(start.contains("onSyncFollowers"));
    assert!(start.contains("__instafastViewOnceCache"));
    assert!(start.contains("getViewOnceForThread"));
    assert!(start.contains("recordViewOnceItem"));
    assert!(start.contains("raven_media"));
    assert!(start.contains("SlideMessageRavenImageContent"));
    assert!(start.contains("SlideMessageRavenVideoContent"));
    assert!(start.contains("parseDgwFrameBytes"));
    assert!(start.contains("scanSjsScripts"));
    assert!(start.contains("replayLiveThreadQuery"));
    assert!(start.contains("view_once_resolve_result"));
    assert!(start.contains("view_once_status"));

    // JS end hooks (downloads, playback, text, translation, followers, gestures)
    let end = js_end::build_js_end(&custom_cfg, &nonce);
    assert!(end.contains("download_media"));
    assert!(end.contains("translate_request"));
    assert!(end.contains("open_external_url"));
    assert!(end.contains("copy_text"));
    assert!(end.contains("followers_sync"));
    assert!(end.contains("followers_sync_progress"));
    assert!(end.contains("if-story-floating-bar"));
    assert!(end.contains("if-reel-floating-bar"));
    assert!(end.contains("/api/v1/friendships/"));
    assert!(end.contains("/api/v1/friendships/destroy/"));
    assert!(end.contains("/api/v1/friendships/show_many/"));
    assert!(end.contains("__instafastUserPkCache"));
    assert!(end.contains("unfollow_result"));
    assert!(end.contains("unfollow_progress"));
    assert!(!end.contains("/api/v1/web/friendships/"));
    assert!(end.contains("openMediaLightbox"));
    assert!(end.contains("view-once-open"));
    assert!(end.contains("createTreeWalker"));
    assert!(end.contains("requestViewOnceOpen"));
    assert!(end.contains("requestViewOnceResolve"));
    assert!(!end.contains("/api/v1/direct_v2/inbox/"));
    assert!(!end.contains("/api/v1/direct_v2/threads/"));
    assert!(end.contains("forward_message"));
    assert!(end.contains("request_chat_unlock"));
    assert!(end.contains("video_progress_bar"));
    assert!(end.contains("triple_tap_download"));

    // Rust -> JS dispatch escaping
    let cmd_js = mods::compile_rust_command_js(&nonce, r#"{"type":"test","html":"</script>"}"#);
    assert!(cmd_js.contains("__instafastDispatch"));
    assert!(!cmd_js.contains("</script>"));

    // Demo sandbox HTML validity & inline Instagram SVG icons
    let html = demo_sandbox::build_demo_html(&dark_cfg);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("InstaFast Plus"));
    assert!(html.contains("data-if-pk"));
    assert!(html.contains("<svg"));
    assert!(html.contains("</html>"));
    assert!(end.contains("<svg"));
}

#[cfg(target_os = "linux")]
#[test]
fn native_instagram_svg_icons_render_for_dark_and_light_themes() {
    let all_icons = [
        IconName::InstagramLogo,
        IconName::HomeOutline,
        IconName::HomeFilled,
        IconName::ReelsOutline,
        IconName::ReelsFilled,
        IconName::DirectOutline,
        IconName::DirectFilled,
        IconName::StoriesRing,
        IconName::Search,
        IconName::HeartOutline,
        IconName::HeartFilled,
        IconName::Download,
        IconName::ProfileOutline,
        IconName::ProfileFilled,
        IconName::AccountsSwitch,
        IconName::Ghost,
        IconName::ThemeContrast,
        IconName::Lock,
        IconName::MenuHamburger,
        IconName::MoreAppsPyramid,
        IconName::ArrowBack,
        IconName::ArrowForward,
        IconName::Reload,
    ];

    for icon in all_icons {
        let dark_tex = render_svg_icon(icon.svg_template(), 48, "#F5F5F5")
            .unwrap_or_else(|e| panic!("failed to render {icon:?} in dark theme: {e}"));
        let light_tex = render_svg_icon(icon.svg_template(), 48, "#000000")
            .unwrap_or_else(|e| panic!("failed to render {icon:?} in light theme: {e}"));
        assert_eq!(dark_tex.height(), 48);
        assert_eq!(light_tex.height(), 48);
    }
}

// ---------------------------------------------------------------------------
// 5. Multi-account path isolation & IPC / URL cleaner
// ---------------------------------------------------------------------------

#[test]
fn multi_account_isolation_and_ipc_round_trip() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    paths.ensure().expect("ensure paths");
    let manager = AccountManager::new(paths.clone());

    let mut cfg = AppConfig::default();
    let primary_iso = manager.isolation_for("primary");

    let (work_profile, work_iso) = manager
        .create_account(&mut cfg, "Trabalho", "@studio_br", ProxyConfig::default())
        .expect("create account");
    assert_eq!(work_profile.username_hint, "studio_br");

    // Verify strict directory & vault namespace isolation between accounts
    assert_ne!(primary_iso.webkit_data_dir, work_iso.webkit_data_dir);
    assert_ne!(primary_iso.webkit_cache_dir, work_iso.webkit_cache_dir);
    assert_ne!(primary_iso.cookies_path, work_iso.cookies_path);
    assert_ne!(primary_iso.vault_namespace, work_iso.vault_namespace);
    assert!(work_iso.webkit_data_dir.exists());
    assert!(work_iso.webkit_cache_dir.exists());

    // Switch and remove
    manager
        .switch_account(&mut cfg, &work_profile.id)
        .expect("switch");
    assert_eq!(cfg.active_account_id, work_profile.id);

    manager
        .remove_account(&mut cfg, &work_profile.id, true)
        .expect("remove");
    assert_eq!(cfg.accounts.len(), 1);
    assert_eq!(cfg.active_account_id, "primary");
    assert!(!work_iso.webkit_data_dir.exists());

    // Cannot remove last remaining account
    assert!(manager.remove_account(&mut cfg, "primary", false).is_err());

    // Path traversal sanitization
    let sanitized = AppPaths::sanitize_account_id("../../etc/passwd");
    assert!(!sanitized.contains(".."));
    assert!(!sanitized.contains('/'));

    // URL cleaner unwraps Instagram outbound redirect & strips tracking params
    assert!(is_instagram_redirect_host("l.instagram.com"));
    let cleaned = clean_url(
        "https://l.instagram.com/?u=https%3A%2F%2Fexample.com%2Fpage%3Futm_source%3Dig%26id%3D42&e=AT123",
    );
    assert_eq!(cleaned, "https://example.com/page?id=42");

    // IPC envelope & command serialization
    let env_json = r#"{"nonce":"abc","event":{"type":"copy_text","kind":"bio","text":"Ola mundo"}}"#;
    let env: JsEnvelope = serde_json::from_str(env_json).expect("parse JsEnvelope");
    assert_eq!(env.nonce, "abc");
    assert!(matches!(
        env.event,
        JsEvent::CopyText { ref kind, ref text } if kind == "bio" && text == "Ola mundo"
    ));

    let cmd = RustCommand::UpdateConfig {
        config: Box::new(AppConfig::default()),
    };
    let serialized = serde_json::to_string(&cmd).expect("serialize RustCommand");
    assert!(serialized.contains("\"type\":\"update_config\""));
    assert!(serialized.contains("\"theme_id\":\"instagram_dark\""));

    let sync_cmd = serde_json::to_string(&RustCommand::SyncFollowersNow).expect("sync cmd");
    assert!(sync_cmd.contains("\"type\":\"sync_followers_now\""));

    let prog_json = r#"{"nonce":"abc","event":{"type":"followers_sync_progress","message":"Lendo seguidores (100)..."}}"#;
    let prog_env: JsEnvelope = serde_json::from_str(prog_json).expect("parse progress");
    assert!(matches!(
        prog_env.event,
        JsEvent::FollowersSyncProgress {
            ref message,
            finished: false,
            error: false,
        } if message.contains("100")
    ));

    let unfollow_cmd = serde_json::to_string(&RustCommand::UnfollowUsers {
        usernames: vec!["non_recip_1".to_owned()],
        delay_min_secs: 3,
        delay_max_secs: 7,
        targets: vec![UnfollowTarget {
            username: "non_recip_1".to_owned(),
            user_id: Some("9001".to_owned()),
        }],
        delay_min_ms: 3_000,
        delay_max_ms: 7_000,
        burst_size: 18,
        burst_pause_min_secs: 300,
        burst_pause_max_secs: 600,
        profile: UnfollowSpeedProfile::Balanced.as_str().to_owned(),
        precheck_show_many: true,
        hourly_cap: 45,
        daily_cap: 150,
        already_done_hour: 0,
        already_done_day: 0,
        run_id: "run_1".to_owned(),
    })
    .expect("serialize UnfollowUsers");
    assert!(unfollow_cmd.contains("\"type\":\"unfollow_users\""));
    assert!(unfollow_cmd.contains("\"user_id\":\"9001\""));

    let pause_cmd = serde_json::to_string(&RustCommand::PauseAutoUnfollow).expect("pause");
    assert!(pause_cmd.contains("\"type\":\"pause_auto_unfollow\""));

    let resume_cmd = serde_json::to_string(&RustCommand::ResumeAutoUnfollow).expect("resume");
    assert!(resume_cmd.contains("\"type\":\"resume_auto_unfollow\""));

    let cancel_cmd = serde_json::to_string(&RustCommand::CancelFollowersSync).expect("cancel");
    assert!(cancel_cmd.contains("\"type\":\"cancel_followers_sync\""));

    let stop_cmd = serde_json::to_string(&RustCommand::StopAutoUnfollow).expect("stop");
    assert!(stop_cmd.contains("\"type\":\"stop_auto_unfollow\""));

    let unfollow_res_json = r#"{"nonce":"abc","event":{"type":"unfollow_result","username":"non_recip_1","success":true,"remaining":4,"error":null,"rate_limited":false}}"#;
    let unfollow_res: JsEnvelope = serde_json::from_str(unfollow_res_json).expect("parse result");
    assert!(matches!(
        unfollow_res.event,
        JsEvent::UnfollowResult { ref username, success: true, remaining: 4, rate_limited: false, .. } if username == "non_recip_1"
    ));

    let unfollow_prog_json = r#"{"nonce":"abc","event":{"type":"unfollow_progress","message":"Deixando de seguir (1/5)...","done":1,"total":5,"running":true}}"#;
    let unfollow_prog: JsEnvelope =
        serde_json::from_str(unfollow_prog_json).expect("parse unfollow progress");
    assert!(matches!(
        unfollow_prog.event,
        JsEvent::UnfollowProgress { done: 1, total: 5, running: true, .. }
    ));
}

// ---------------------------------------------------------------------------
// 6. End-to-end Direct View Once: IPC, multi-alias Vault archival, MIME, Mobile Fallback
// ---------------------------------------------------------------------------

#[tokio::test]
async fn view_once_end_to_end_ipc_vault_archival_and_mobile_fallback() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // A) Config defaults & persistent per-account mobile device IDs
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::under(dir.path());
    paths.ensure().expect("ensure paths");
    let store = ConfigStore::from_paths(&paths);
    let mut cfg = AppConfig::default();
    assert!(!cfg.view_once_mobile_fallback);
    let (dev_id, and_id, mutated) = cfg.accounts[0].ensure_mobile_device_ids();
    assert!(mutated);
    store.save(&cfg).expect("save config with device ids");
    let reloaded = store.load();
    assert_eq!(reloaded.accounts[0].mobile_device_id.as_deref(), Some(dev_id.as_str()));
    assert_eq!(reloaded.accounts[0].mobile_android_id.as_deref(), Some(and_id.as_str()));

    // B) Wire-format IPC roundtrips for all View-Once events & commands
    let open_env: JsEnvelope = serde_json::from_str(
        r#"{"nonce":"n1","event":{"type":"view_once_open_request","thread_id":"17840000000000001","thread_aliases":["340282366841710300949128115000000000001"],"message_id":"mid.$e2e_1","media_url":"https://video.cdninstagram.com/clip","media_type":"video","sender":"alice","view_mode":"once","peer_hints":["alice"],"allow_mobile_fallback":false,"download_only":false}}"#,
    )
    .expect("parse ViewOnceOpenRequest");
    assert!(matches!(
        open_env.event,
        JsEvent::ViewOnceOpenRequest { ref thread_id, allow_mobile_fallback: false, .. } if thread_id == "17840000000000001"
    ));

    let resolve_env: JsEnvelope = serde_json::from_str(
        r#"{"nonce":"n1","event":{"type":"view_once_resolve_request","request_id":"req_9","thread_id":"17840000000000001","thread_aliases":["17840000000000001"],"peer_hints":["alice"],"allow_mobile_fallback":false}}"#,
    )
    .expect("parse ViewOnceResolveRequest");
    assert!(matches!(
        resolve_env.event,
        JsEvent::ViewOnceResolveRequest { ref request_id, .. } if request_id == "req_9"
    ));

    let resolve_cmd = serde_json::to_string(&RustCommand::ViewOnceResolveResult {
        request_id: "req_9".to_owned(),
        thread_id: "17840000000000001".to_owned(),
        items: vec![ViewOnceResolvedItem {
            capture_id: "mid.$e2e_1".to_owned(),
            thread_id: "17840000000000001".to_owned(),
            sender: "alice".to_owned(),
            media_type: "video".to_owned(),
            view_mode: "once".to_owned(),
            local_ready: true,
            source_url: None,
            captured_at: 1_792_053_266,
        }],
        source: "vault".to_owned(),
        mobile_fallback_available: true,
        error: None,
    })
    .expect("serialize ViewOnceResolveResult");
    assert!(resolve_cmd.contains(r#""type":"view_once_resolve_result""#));

    let status_cmd = serde_json::to_string(&RustCommand::ViewOnceStatus {
        thread_id: "17840000000000001".to_owned(),
        thread_aliases: vec!["340282366841710300949128115000000000001".to_owned()],
        count: 1,
        latest_local_ready: true,
    })
    .expect("serialize ViewOnceStatus");
    assert!(status_cmd.contains(r#""type":"view_once_status""#));

    // C) Mock CDN archival + MIME-based .mp4 extension + multi-alias Vault lookup + dedup
    let cdn_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cdn_addr = cdn_listener.local_addr().unwrap();
    let cdn_srv = tokio::spawn(async move {
        let (mut sock, _) = cdn_listener.accept().await.unwrap();
        let mut raw = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            let n = sock.read(&mut buf).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let req_lower = String::from_utf8_lossy(&raw).to_ascii_lowercase();
        assert!(!req_lower.contains("\r\nreferer:"));
        let body = b"MP4_STREAM_PAYLOAD";
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = sock.write_all(resp.as_bytes()).await;
        let _ = sock.write_all(body).await;
    });

    let vault = Vault::open(VaultConfig {
        db_path: dir.path().join("vo_vault.db"),
        db_key: [0x91u8; 32],
        download_dir: dir.path().join("downloads"),
        managed_state_dir: Some(dir.path().to_path_buf()),
        download_concurrency: 2,
        translate_endpoint: None,
        demo_mode: true,
        progress_tx: None,
        runtime_handle: Some(tokio::runtime::Handle::current()),
    })
    .expect("open vault");

    let long_tid = "340282366841710300949128115000000000001";
    let short_fbid = "17840000000000001";
    let archived = vault
        .archive_view_once(ArchiveViewOnceInput {
            account_id: "primary".to_owned(),
            capture_id: "mid.$e2e_1".to_owned(),
            thread_id: short_fbid.to_owned(),
            thread_aliases: vec![long_tid.to_owned()],
            sender: "alice".to_owned(),
            media_type: "video".to_owned(),
            view_mode: Some("replayable".to_owned()),
            source_url: format!("http://{cdn_addr}/signed_blob?oh=111&oe=222"),
            ..Default::default()
        })
        .await
        .expect("archive view once video");
    let _ = cdn_srv.await;

    assert!(!archived.reused_existing);
    assert!(archived.capture.local_path.ends_with(".mp4"));
    assert_eq!(archived.capture.view_mode, "replayable");
    assert!(archived.capture.has_local_file());

    // Lookup via 38-digit direct_v2 alias succeeds even though saved under 17-digit Slide thread_fbid
    let by_alias = vault
        .list_view_once_for_threads("primary", &[long_tid.to_owned()], 20)
        .expect("list by alias");
    assert_eq!(by_alias.len(), 1);
    assert_eq!(by_alias[0].capture_id, "mid.$e2e_1");

    let by_id = vault
        .get_view_once_by_capture_id("primary", "mid.$e2e_1")
        .expect("get by id")
        .expect("exists");
    assert_eq!(by_id.local_path, archived.capture.local_path);

    // Second archive deduplicates cleanly without issuing any HTTP fetch
    let dedup = vault
        .archive_view_once(ArchiveViewOnceInput {
            account_id: "primary".to_owned(),
            capture_id: "mid.$e2e_1".to_owned(),
            thread_id: short_fbid.to_owned(),
            source_url: "http://127.0.0.1:1/never_called".to_owned(),
            ..Default::default()
        })
        .await
        .expect("dedup reuse");
    assert!(dedup.reused_existing);

    // D) Mobile API mock inbox + circuit-breaker test
    let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api_addr = api_listener.local_addr().unwrap();
    let inbox_body = serde_json::json!({
        "status": "ok",
        "inbox": {
            "threads": [{
                "thread_id": long_tid,
                "thread_v2_id": short_fbid,
                "users": [{ "pk": "77", "username": "alice" }],
                "items": [{
                    "item_id": "item_1",
                    "message_id": "mid.$mobile_1",
                    "item_type": "raven_media",
                    "user_id": 77,
                    "timestamp": 1792053266326758i64,
                    "is_sent_by_viewer": false,
                    "visual_media": {
                        "view_mode": "once",
                        "seen_count": 0,
                        "media": {
                            "media_type": 1,
                            "image_versions2": {
                                "candidates": [{ "url": "https://scontent.cdninstagram.com/pic.jpg", "width": 1080, "height": 1920 }]
                            }
                        }
                    }
                }]
            }]
        }
    })
    .to_string();

    let api_srv = tokio::spawn(async move {
        for (status, reason, body) in [
            (200u16, "OK", inbox_body),
            (
                400u16,
                "Bad Request",
                r#"{"message":"challenge_required","status":"fail"}"#.to_owned(),
            ),
        ] {
            let (mut sock, _) = api_listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let client = ViewOnceMobileClient::with_base_url(format!("http://{api_addr}"))
        .with_cooldown(Duration::from_millis(0));
    let cookies = InstagramSessionCookies::from_pairs([
        ("sessionid", "test_sess"),
        ("ds_user_id", "555"),
        ("mid", "test_mid"),
    ]);
    let req = MobileFetchRequest {
        account_id: "primary".to_owned(),
        thread_id: short_fbid.to_owned(),
        thread_aliases: Vec::new(),
        peer_hints: vec!["alice".to_owned()],
        cookies,
        device_id: dev_id,
        android_id: and_id,
        proxy: None,
    };

    let report = client.fetch_unseen_for_thread(&req).await.expect("mobile inbox ok");
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].capture_id, "mid.$mobile_1");
    assert_eq!(report.items[0].sender, "alice");

    let err = client.fetch_unseen_for_thread(&req).await.unwrap_err();
    assert!(matches!(
        err,
        MobileFetchError::CircuitBreakerTripped { ref reason } if reason.contains("challenge_required")
    ));
    let _ = api_srv.await;
}

// ---------------------------------------------------------------------------
// 7. End-to-end Unfollow Overhaul: ID persistence, fast counts, resumable queue
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unfollow_overhaul_vault_id_persistence_and_resumable_queue() {
    let dir = tempfile::tempdir().expect("tempdir");
    let vault = Vault::open(VaultConfig {
        db_path: dir.path().join("unfollow_vault.db"),
        db_key: [0x77u8; 32],
        download_dir: dir.path().join("downloads"),
        managed_state_dir: Some(dir.path().to_path_buf()),
        download_concurrency: 1,
        translate_endpoint: None,
        demo_mode: true,
        progress_tx: None,
        runtime_handle: Some(tokio::runtime::Handle::current()),
    })
    .expect("open vault");

    vault
        .record_snapshot_with_ids(
            "primary",
            &[SyncUserEntry {
                username: "mutual_friend".to_owned(),
                user_id: Some("100".to_owned()),
            }],
            &[
                SyncUserEntry {
                    username: "mutual_friend".to_owned(),
                    user_id: Some("100".to_owned()),
                },
                SyncUserEntry {
                    username: "vip_keep".to_owned(),
                    user_id: Some("200".to_owned()),
                },
                SyncUserEntry {
                    username: "nonrec_a".to_owned(),
                    user_id: Some("301".to_owned()),
                },
                SyncUserEntry {
                    username: "nonrec_b".to_owned(),
                    user_id: Some("302".to_owned()),
                },
                SyncUserEntry {
                    username: "nonrec_c".to_owned(),
                    user_id: Some("303".to_owned()),
                },
            ],
        )
        .expect("record snapshot with ids");

    let targets = vault
        .non_reciprocal_targets("primary", &["vip_keep".to_owned()])
        .expect("targets");
    assert_eq!(targets.len(), 3);
    assert_eq!(targets[0].username, "nonrec_a");
    assert_eq!(targets[0].user_id.as_deref(), Some("301"));

    let queued = vault
        .enqueue_unfollow_targets("primary", &targets, true)
        .expect("enqueue");
    assert_eq!(queued, 3);

    vault
        .record_unfollow_outcome("primary", "nonrec_a", Some("301"), "unfollowed", None)
        .expect("unfollowed");
    vault
        .record_unfollow_outcome("primary", "nonrec_b", Some("302"), "mutual", None)
        .expect("mutual");
    vault
        .record_unfollow_outcome(
            "primary",
            "nonrec_c",
            Some("303"),
            "error",
            Some("HTTP 500"),
        )
        .expect("error");

    assert_eq!(
        vault
            .lookup_follower_user_id("primary", "nonrec_a")
            .expect("lookup")
            .as_deref(),
        Some("301")
    );
    assert!(vault.is_following_me("primary", "nonrec_b").expect("mutual"));

    let counts = vault.follower_counts("primary").expect("counts");
    assert_eq!(counts.overview.followers_count, 2); // mutual_friend + nonrec_b
    assert_eq!(counts.overview.following_count, 4); // nonrec_a deactivated
    assert_eq!(counts.overview.mutual_count, 2);
    assert_eq!(counts.overview.non_reciprocal_count, 2); // vip_keep + nonrec_c
    assert_eq!(counts.queue.pending, 0);
    assert_eq!(counts.queue.done, 1);
    assert_eq!(counts.queue.skipped, 1);
    assert_eq!(counts.queue.failed, 1);
    assert_eq!(counts.queue.done_last_hour, 1);
    assert_eq!(counts.queue.done_last_24h, 1);

    let failed = vault.list_failed_unfollows("primary", 10).expect("failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].username, "nonrec_c");

    assert_eq!(
        vault
            .retry_failed_unfollow_queue("primary")
            .expect("retry failed"),
        1
    );
    let pending = vault
        .list_pending_unfollow_targets("primary", None)
        .expect("pending");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].username, "nonrec_c");
    assert_eq!(pending[0].user_id.as_deref(), Some("303"));

    vault
        .set_unfollow_cooldown("primary", Some(2_000_000_000), Some("balanced"), Some("429"))
        .expect("set cooldown");
    let summary = vault.unfollow_queue_summary("primary").expect("summary");
    assert_eq!(summary.cooldown_until, Some(2_000_000_000));
    assert_eq!(summary.last_profile.as_deref(), Some("balanced"));
    assert_eq!(summary.last_error.as_deref(), Some("429"));

    assert!(vault.clear_unfollow_queue("primary").expect("clear") >= 3);
    assert_eq!(
        vault
            .unfollow_queue_summary("primary")
            .expect("after clear")
            .pending,
        0
    );

    // Re-sync reconciles pending queue for newly mutual & externally unfollowed accounts.
    vault
        .enqueue_unfollow_targets(
            "primary",
            &[
                UnfollowTarget {
                    username: "nonrec_c".to_owned(),
                    user_id: Some("303".to_owned()),
                },
                UnfollowTarget {
                    username: "vip_keep".to_owned(),
                    user_id: Some("200".to_owned()),
                },
            ],
            true,
        )
        .expect("re-enqueue");
    vault
        .record_snapshot_with_ids(
            "primary",
            &[
                SyncUserEntry {
                    username: "mutual_friend".to_owned(),
                    user_id: Some("100".to_owned()),
                },
                SyncUserEntry {
                    username: "nonrec_c".to_owned(),
                    user_id: Some("303".to_owned()),
                },
            ],
            &[
                SyncUserEntry {
                    username: "mutual_friend".to_owned(),
                    user_id: Some("100".to_owned()),
                },
                SyncUserEntry {
                    username: "nonrec_c".to_owned(),
                    user_id: Some("303".to_owned()),
                },
            ],
        )
        .expect("resync reconcile");
    assert!(
        vault
            .list_pending_unfollow_targets("primary", None)
            .expect("pending after resync")
            .is_empty()
    );
}
