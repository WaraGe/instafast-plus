//! Coordinated GTK4 and WebView theme CSS generators for InstaFast Plus.
//!
//! Defaults to Instagram's original color scheme:
//! - `instagram_dark`: `#000000` background, `#121212` surface, `#262626` border,
//!   `#F5F5F5` text, and the official Instagram gradient
//!   (`#833AB4` -> `#C13584` -> `#E1306C` -> `#F77737` -> `#FCAF45`).
//! - `instagram_light`: `#FFFFFF` background, `#FAFAFA` surface, `#DBDBDB` border,
//!   `#000000` text, and the same official Instagram gradient accent.
//!
//! Also supports `amoled`, `sunset`, `ocean`, `nord`, and `custom` themes,
//! custom font family injection, custom icon pack CSS variables, Direct custom
//! wallpaper CSS, per-conversation chat themes, top bar / nav bar layout
//! customization, and hide-theme-button styling.

use crate::core::config::{AppConfig, is_valid_hex_color};

/// Official Instagram brand gradient.
pub const INSTAGRAM_GRADIENT: &str =
    "linear-gradient(45deg, #833AB4 0%, #C13584 25%, #E1306C 50%, #F77737 75%, #FCAF45 100%)";

/// Resolved color and style tokens for a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemePalette {
    pub id: String,
    pub is_dark: bool,
    pub is_instagram_native: bool,
    pub window: String,
    pub surface: String,
    pub surface_elevated: String,
    pub surface_hover: String,
    pub border: String,
    pub text: String,
    pub text_secondary: String,
    pub text_muted: String,
    pub accent: String,
    pub accent_hover: String,
    pub on_accent: String,
    pub gradient_css: String,
    pub danger: String,
    pub warning: String,
    pub success: String,
    pub bubble_in: String,
    pub bubble_out: String,
    pub link: String,
}

/// Resolves the active [`ThemePalette`] for `config`, applying any valid custom
/// accent override.
pub fn resolve_palette(config: &AppConfig) -> ThemePalette {
    let mut palette = palette_for_id(&config.theme_id);
    if let Some(hex) = config.custom_accent_color.as_deref().map(str::trim)
        && is_valid_hex_color(hex)
        && let Some((r, g, b)) = parse_hex_rgb(hex)
    {
        let normalized = format!("#{r:02X}{g:02X}{b:02X}");
        let (hr, hg, hb) = lighten_rgb(r, g, b, 0.14);
        let (lr, lg, lb) = lighten_rgb(r, g, b, 0.24);
        palette.accent = normalized.clone();
        palette.accent_hover = format!("#{hr:02X}{hg:02X}{hb:02X}");
        palette.on_accent = if relative_luminance(r, g, b) > 0.36 {
            "#000000".to_owned()
        } else {
            "#FFFFFF".to_owned()
        };
        palette.bubble_out = normalized.clone();
        palette.link = format!("#{lr:02X}{lg:02X}{lb:02X}");
        if palette.id == "custom" {
            palette.gradient_css = format!(
                "linear-gradient(45deg, #{r:02X}{g:02X}{b:02X} 0%, #{hr:02X}{hg:02X}{hb:02X} 55%, #{lr:02X}{lg:02X}{lb:02X} 100%)"
            );
        }
    }
    palette
}

/// Returns the canonical token palette for a theme identifier.
pub fn palette_for_id(theme_id: &str) -> ThemePalette {
    match theme_id.trim() {
        "instagram_light" => ThemePalette {
            id: "instagram_light".to_owned(),
            is_dark: false,
            is_instagram_native: true,
            window: "#FFFFFF".to_owned(),
            surface: "#FAFAFA".to_owned(),
            surface_elevated: "#EFEFEF".to_owned(),
            surface_hover: "#DBDBDB".to_owned(),
            border: "#DBDBDB".to_owned(),
            text: "#000000".to_owned(),
            text_secondary: "#737373".to_owned(),
            text_muted: "#8E8E8E".to_owned(),
            accent: "#0095F6".to_owned(),
            accent_hover: "#1877F2".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: INSTAGRAM_GRADIENT.to_owned(),
            danger: "#ED4956".to_owned(),
            warning: "#F77737".to_owned(),
            success: "#0095F6".to_owned(),
            bubble_in: "#EFEFEF".to_owned(),
            bubble_out: "#3797F0".to_owned(),
            link: "#00376B".to_owned(),
        },
        "amoled" => ThemePalette {
            id: "amoled".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#000000".to_owned(),
            surface: "#000000".to_owned(),
            surface_elevated: "#0B0B0B".to_owned(),
            surface_hover: "#161616".to_owned(),
            border: "#1F1F1F".to_owned(),
            text: "#FFFFFF".to_owned(),
            text_secondary: "#B3B3B3".to_owned(),
            text_muted: "#7A7A7A".to_owned(),
            accent: "#E1306C".to_owned(),
            accent_hover: "#F77737".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: INSTAGRAM_GRADIENT.to_owned(),
            danger: "#FF3040".to_owned(),
            warning: "#FCAF45".to_owned(),
            success: "#2EE59D".to_owned(),
            bubble_in: "#141414".to_owned(),
            bubble_out: "#833AB4".to_owned(),
            link: "#70B5F9".to_owned(),
        },
        "amoled_crimson" => ThemePalette {
            id: "amoled_crimson".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#000000".to_owned(),
            surface: "#0F0506".to_owned(),
            surface_elevated: "#180708".to_owned(),
            surface_hover: "#24080A".to_owned(),
            border: "#5E1316".to_owned(),
            text: "#FFFFFF".to_owned(),
            text_secondary: "#DADADE".to_owned(),
            text_muted: "#B4B4BC".to_owned(),
            accent: "#F72525".to_owned(),
            accent_hover: "#FF4545".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: "linear-gradient(45deg, #7A090F 0%, #C81018 48%, #F72525 100%)"
                .to_owned(),
            danger: "#FF3838".to_owned(),
            warning: "#FF9933".to_owned(),
            success: "#F72525".to_owned(),
            bubble_in: "#130607".to_owned(),
            bubble_out: "#4D0A0D".to_owned(),
            link: "#FF4D4D".to_owned(),
        },
        "sunset" => ThemePalette {
            id: "sunset".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#140A14".to_owned(),
            surface: "#1E1020".to_owned(),
            surface_elevated: "#2A172D".to_owned(),
            surface_hover: "#371F3A".to_owned(),
            border: "#4A294E".to_owned(),
            text: "#FFF5F7".to_owned(),
            text_secondary: "#D8B4C6".to_owned(),
            text_muted: "#A68096".to_owned(),
            accent: "#F77737".to_owned(),
            accent_hover: "#FCAF45".to_owned(),
            on_accent: "#140A14".to_owned(),
            gradient_css: "linear-gradient(45deg, #833AB4 0%, #E1306C 45%, #F77737 80%, #FCAF45 100%)"
                .to_owned(),
            danger: "#FF4D6D".to_owned(),
            warning: "#FCAF45".to_owned(),
            success: "#4CC9F0".to_owned(),
            bubble_in: "#2D1930".to_owned(),
            bubble_out: "#C13584".to_owned(),
            link: "#FCAF45".to_owned(),
        },
        "ocean" => ThemePalette {
            id: "ocean".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#06111B".to_owned(),
            surface: "#0C1C2C".to_owned(),
            surface_elevated: "#13293E".to_owned(),
            surface_hover: "#1B3752".to_owned(),
            border: "#234565".to_owned(),
            text: "#EBF6FF".to_owned(),
            text_secondary: "#9BC0DC".to_owned(),
            text_muted: "#6B91AE".to_owned(),
            accent: "#0095F6".to_owned(),
            accent_hover: "#38B6FF".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: "linear-gradient(45deg, #0052D4 0%, #0095F6 50%, #38EF7D 100%)".to_owned(),
            danger: "#FF5C77".to_owned(),
            warning: "#FFD166".to_owned(),
            success: "#38EF7D".to_owned(),
            bubble_in: "#13293E".to_owned(),
            bubble_out: "#0077CC".to_owned(),
            link: "#56CCF2".to_owned(),
        },
        "nord" => ThemePalette {
            id: "nord".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#2E3440".to_owned(),
            surface: "#3B4252".to_owned(),
            surface_elevated: "#434C5E".to_owned(),
            surface_hover: "#4C566A".to_owned(),
            border: "#4C566A".to_owned(),
            text: "#ECEFF4".to_owned(),
            text_secondary: "#D8DEE9".to_owned(),
            text_muted: "#9AA5B8".to_owned(),
            accent: "#88C0D0".to_owned(),
            accent_hover: "#8FBCBB".to_owned(),
            on_accent: "#2E3440".to_owned(),
            gradient_css: "linear-gradient(45deg, #5E81AC 0%, #81A1C1 50%, #88C0D0 100%)".to_owned(),
            danger: "#BF616A".to_owned(),
            warning: "#EBCB8B".to_owned(),
            success: "#A3BE8C".to_owned(),
            bubble_in: "#434C5E".to_owned(),
            bubble_out: "#5E81AC".to_owned(),
            link: "#88C0D0".to_owned(),
        },
        "custom" => ThemePalette {
            id: "custom".to_owned(),
            is_dark: true,
            is_instagram_native: false,
            window: "#0A0A0E".to_owned(),
            surface: "#14141B".to_owned(),
            surface_elevated: "#1D1D27".to_owned(),
            surface_hover: "#262634".to_owned(),
            border: "#2E2E3E".to_owned(),
            text: "#F5F5F7".to_owned(),
            text_secondary: "#A8A8B8".to_owned(),
            text_muted: "#7A7A8C".to_owned(),
            accent: "#E1306C".to_owned(),
            accent_hover: "#F77737".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: INSTAGRAM_GRADIENT.to_owned(),
            danger: "#ED4956".to_owned(),
            warning: "#FCAF45".to_owned(),
            success: "#2EE59D".to_owned(),
            bubble_in: "#1D1D27".to_owned(),
            bubble_out: "#E1306C".to_owned(),
            link: "#67B7FF".to_owned(),
        },
        // Default: authentic Instagram Dark
        _ => ThemePalette {
            id: "instagram_dark".to_owned(),
            is_dark: true,
            is_instagram_native: true,
            window: "#000000".to_owned(),
            surface: "#121212".to_owned(),
            surface_elevated: "#262626".to_owned(),
            surface_hover: "#363636".to_owned(),
            border: "#262626".to_owned(),
            text: "#F5F5F5".to_owned(),
            text_secondary: "#A8A8A8".to_owned(),
            text_muted: "#737373".to_owned(),
            accent: "#0095F6".to_owned(),
            accent_hover: "#1877F2".to_owned(),
            on_accent: "#FFFFFF".to_owned(),
            gradient_css: INSTAGRAM_GRADIENT.to_owned(),
            danger: "#ED4956".to_owned(),
            warning: "#FCAF45".to_owned(),
            success: "#0095F6".to_owned(),
            bubble_in: "#262626".to_owned(),
            bubble_out: "#3797F0".to_owned(),
            link: "#E0F1FF".to_owned(),
        },
    }
}

/// Generates the native GTK4 stylesheet for the desktop window, rail, drawers,
/// settings, and lock screen.
pub fn gtk_css(config: &AppConfig) -> String {
    let p = resolve_palette(config);
    let font_rule = sanitized_font_family(&config.custom_font_family)
        .map(|f| format!("font-family: \"{f}\", -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif;"))
        .unwrap_or_else(|| {
            "font-family: -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif;"
                .to_owned()
        });
    let base_pt = (13.0 * config.font_scale.clamp(0.8, 1.5)).round() as i32;

    let hide_theme_btn_css = if config.hide_theme_button {
        ".if-theme-toggle-btn { opacity: 0; min-width: 0; min-height: 0; padding: 0; margin: 0; border: 0; }\n"
    } else {
        ""
    };

    let compact_nav_css = if config.customize_nav_bar {
        ".if-rail { min-width: 56px; padding: 6px 4px; }\n.if-rail-btn { min-width: 42px; min-height: 42px; border-radius: 12px; }\n"
    } else {
        ""
    };

    let compact_top_css = if config.customize_top_bar {
        "headerbar, .if-headerbar { min-height: 36px; padding: 2px 8px; }\n"
    } else {
        ""
    };

    let btn_sec_bg = if p.is_instagram_native {
        if p.is_dark { "#363636" } else { "#EFEFEF" }
    } else {
        p.surface_hover.as_str()
    };
    let btn_sec_hover = if p.is_instagram_native {
        if p.is_dark { "#262626" } else { "#DBDBDB" }
    } else {
        p.surface_elevated.as_str()
    };
    let input_bg = if p.is_instagram_native {
        if p.is_dark { "#262626" } else { "#EFEFEF" }
    } else {
        p.surface_elevated.as_str()
    };
    let input_focus_border = if p.is_instagram_native {
        if p.is_dark { "#555555" } else { "#A8A8A8" }
    } else {
        p.accent.as_str()
    };
    let modal_bg = if p.is_instagram_native {
        if p.is_dark { "#262626" } else { "#FFFFFF" }
    } else {
        p.surface.as_str()
    };
    let card_bg = if p.is_instagram_native {
        if p.is_dark { "#121212" } else { "#FAFAFA" }
    } else {
        p.surface.as_str()
    };
    let switch_off_bg = if p.is_instagram_native {
        if p.is_dark { "#363636" } else { "#DBDBDB" }
    } else {
        p.surface_hover.as_str()
    };
    let chip_active_bg = if p.is_instagram_native {
        if p.is_dark { "#F5F5F5" } else { "#000000" }
    } else {
        p.accent.as_str()
    };
    let chip_active_fg = if p.is_instagram_native {
        if p.is_dark { "#000000" } else { "#FFFFFF" }
    } else {
        p.on_accent.as_str()
    };
    let scroll_thumb = if p.is_dark {
        "rgba(255, 255, 255, 0.22)"
    } else {
        "rgba(0, 0, 0, 0.22)"
    };
    let scroll_thumb_hover = if p.is_dark {
        "rgba(255, 255, 255, 0.38)"
    } else {
        "rgba(0, 0, 0, 0.38)"
    };
    let subtle_hover = if p.is_dark {
        "rgba(255, 255, 255, 0.08)"
    } else {
        "rgba(0, 0, 0, 0.05)"
    };

    format!(
        r#"/* InstaFast Plus Native Instagram GTK4 Theme: {id} */
window, .if-window {{
    background-color: {window};
    color: {text};
    {font_rule}
    font-size: {base_pt}px;
}}

headerbar, .if-headerbar {{
    background-color: {window};
    color: {text};
    border-bottom: 1px solid {border};
    box-shadow: none;
}}

separator {{
    background-color: {border};
    min-height: 1px;
    min-width: 1px;
}}

.if-rail {{
    background-color: {window};
    border-right: 1px solid {border};
    padding: 10px 10px;
    transition: box-shadow 180ms ease, background-color 180ms ease;
}}

.if-rail.expanded {{
    box-shadow: 6px 0 28px rgba(0, 0, 0, 0.55);
}}

.if-rail-item-label {{
    color: {text};
    font-size: 14px;
    font-weight: 500;
    margin-left: 2px;
    margin-right: 16px;
}}

.if-rail-btn.active .if-rail-item-label {{
    font-weight: 700;
}}

.if-rail-dot {{
    min-width: 8px;
    min-height: 8px;
    border-radius: 999px;
    background-color: #FF3040;
    border: 1px solid {window};
}}

.if-rail-avatar {{
    border-radius: 999px;
}}

.if-brand-badge {{
    background-image: {gradient};
    color: #FFFFFF;
    border-radius: 12px;
    font-weight: 800;
    padding: 6px 8px;
}}

.if-rail-btn {{
    background-color: transparent;
    color: {text};
    border-radius: 12px;
    border: none;
    box-shadow: none;
    padding: 0;
    transition: background-color 140ms ease, color 140ms ease;
}}

.if-rail-btn:hover {{
    background-color: {subtle_hover};
    color: {text};
}}

.if-rail-btn.active {{
    background-color: {subtle_hover};
    color: {text};
    border: none;
}}

.if-drawer {{
    background-color: {window};
    color: {text};
    border-left: 1px solid {border};
    padding: 18px 18px 14px 18px;
}}

.if-drawer-header {{
    padding-bottom: 6px;
}}

.if-drawer-title {{
    color: {text};
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.01em;
}}

.if-card {{
    background-color: {card_bg};
    border: 1px solid {border};
    border-radius: 16px;
    padding: 14px 16px;
}}

.if-card-active {{
    border-color: {accent};
}}

.if-card-title {{
    color: {text};
    font-weight: 700;
    font-size: 14px;
}}

.if-section-title {{
    color: {text};
    font-weight: 700;
    font-size: 14px;
    margin-top: 4px;
}}

.if-setting-row {{
    padding: 10px 4px;
    border-radius: 0;
    border: none;
    border-bottom: 1px solid {border};
    background-color: transparent;
}}

.if-setting-title {{
    color: {text};
    font-weight: 500;
    font-size: 14px;
}}

.if-muted, .if-muted-label {{
    color: {text_secondary};
    font-size: 12px;
    opacity: 1.0;
}}

.if-tab-bar {{
    border-bottom: 1px solid {border};
    padding-bottom: 0;
}}

.if-tab-btn {{
    background-color: transparent;
    background-image: none;
    color: {text_secondary};
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    box-shadow: none;
    padding: 9px 10px;
    font-size: 13px;
    font-weight: 600;
    transition: color 140ms ease, border-color 140ms ease;
}}

.if-tab-btn:hover {{
    color: {text};
    background-color: transparent;
}}

.if-tab-btn.active {{
    background-color: transparent;
    color: {text};
    border-bottom: 2px solid {text};
}}

.if-chip-btn {{
    background-color: {input_bg};
    background-image: none;
    color: {text};
    border: none;
    border-radius: 8px;
    box-shadow: none;
    padding: 6px 10px;
    font-size: 12px;
    font-weight: 600;
    transition: background-color 140ms ease, color 140ms ease;
}}

.if-chip-btn:hover {{
    background-color: {btn_sec_hover};
}}

.if-chip-btn.active {{
    background-color: {chip_active_bg};
    color: {chip_active_fg};
}}

.if-primary-btn, .if-accent-btn {{
    background-color: {accent};
    background-image: none;
    color: {on_accent};
    border-radius: 8px;
    border: none;
    box-shadow: none;
    font-weight: 600;
    font-size: 13px;
    min-height: 34px;
    padding: 6px 16px;
    transition: background-color 140ms ease, opacity 140ms ease;
}}

.if-primary-btn:hover, .if-accent-btn:hover {{
    background-color: {accent_hover};
}}

.if-primary-btn:disabled, .if-accent-btn:disabled {{
    opacity: 0.42;
}}

.if-secondary-btn {{
    background-color: {btn_sec_bg};
    background-image: none;
    color: {text};
    border-radius: 8px;
    border: none;
    box-shadow: none;
    font-weight: 600;
    font-size: 13px;
    min-height: 32px;
    padding: 6px 14px;
    transition: background-color 140ms ease;
}}

.if-secondary-btn:hover {{
    background-color: {btn_sec_hover};
}}

.if-secondary-btn:disabled {{
    opacity: 0.42;
}}

.if-danger-btn {{
    background-color: rgba(237, 73, 86, 0.14);
    background-image: none;
    color: {danger};
    border-radius: 8px;
    border: none;
    box-shadow: none;
    font-weight: 600;
    font-size: 13px;
    min-height: 32px;
    padding: 6px 14px;
    transition: background-color 140ms ease;
}}

.if-danger-btn:hover {{
    background-color: rgba(237, 73, 86, 0.24);
}}

.if-icon-btn {{
    background-color: transparent;
    background-image: none;
    color: {text};
    border: none;
    box-shadow: none;
    min-width: 32px;
    min-height: 32px;
    padding: 4px;
    border-radius: 999px;
    transition: background-color 140ms ease;
}}

.if-icon-btn:hover {{
    background-color: {subtle_hover};
}}

.if-badge {{
    background-color: {input_bg};
    color: {text_secondary};
    border: none;
    border-radius: 6px;
    padding: 2px 8px;
    font-size: 11px;
    font-weight: 600;
}}

.if-badge-accent, .if-pill-accent {{
    background-color: {accent};
    background-image: none;
    color: {on_accent};
    border-radius: 6px;
    padding: 2px 8px;
    font-size: 11px;
    font-weight: 600;
}}

switch {{
    background-color: {switch_off_bg};
    border: none;
    border-radius: 999px;
    min-width: 44px;
    min-height: 24px;
    padding: 0;
    box-shadow: none;
    transition: background-color 160ms ease;
}}

switch:checked {{
    background-color: {accent};
}}

switch > slider {{
    background-color: #FFFFFF;
    border-radius: 999px;
    min-width: 20px;
    min-height: 20px;
    margin: 2px;
    border: none;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
}}

entry, passwordentry, spinbutton {{
    background-color: {input_bg};
    color: {text};
    border: 1px solid transparent;
    border-radius: 10px;
    min-height: 36px;
    padding: 4px 12px;
    box-shadow: none;
}}

entry:focus-within, passwordentry:focus-within, spinbutton:focus-within {{
    border-color: {input_focus_border};
    outline: none;
}}

dropdown > button {{
    background-color: {input_bg};
    background-image: none;
    color: {text};
    border: none;
    border-radius: 8px;
    min-height: 34px;
    padding: 4px 12px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: none;
}}

dropdown > button:hover {{
    background-color: {btn_sec_hover};
}}

popover > contents {{
    background-color: {modal_bg};
    color: {text};
    border: 1px solid {border};
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 10px 32px rgba(0, 0, 0, 0.45);
}}

popover listview {{
    background-color: transparent;
}}

popover listview > row {{
    border-radius: 8px;
    padding: 8px 10px;
    color: {text};
}}

popover listview > row:hover,
popover listview > row:selected {{
    background-color: {subtle_hover};
    color: {text};
}}

listbox {{
    background-color: transparent;
}}

listbox > row {{
    border-radius: 10px;
    padding: 6px 8px;
}}

listbox > row:hover,
listbox > row:selected {{
    background-color: {subtle_hover};
}}

scrollbar {{
    background-color: transparent;
    border: none;
}}

scrollbar slider {{
    min-width: 6px;
    min-height: 28px;
    border-radius: 999px;
    background-color: {scroll_thumb};
    margin: 2px;
}}

scrollbar slider:hover {{
    background-color: {scroll_thumb_hover};
}}

.if-lock-overlay {{
    background-color: {window};
    color: {text};
}}

.if-lock-card, .if-palette-card, .if-vo-card {{
    background-color: {modal_bg};
    color: {text};
    border: 1px solid {border};
    border-radius: 16px;
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.55);
}}

.if-toast {{
    background-color: {modal_bg};
    color: {text};
    border: 1px solid {border};
    border-radius: 10px;
    padding: 10px 18px;
    font-weight: 600;
    font-size: 13px;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.45);
}}

.if-download-toast {{
    background-color: {modal_bg};
    color: {text};
    border: 1px solid {border};
    border-radius: 12px;
    padding: 8px 12px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.5);
}}

.if-download-toast-label {{
    color: {text};
    font-weight: 600;
    font-size: 12.5px;
}}

.if-toast-action-btn {{
    background-color: {input_bg};
    color: {text};
    border: 1px solid {border};
    border-radius: 8px;
    padding: 4px 10px;
    font-size: 12px;
    font-weight: 600;
}}

.if-toast-action-btn:hover {{
    background-color: {subtle_hover};
}}

.if-toast-action-primary {{
    background-color: {accent};
    color: #ffffff;
    border-color: {accent};
}}

.if-toast-action-primary:hover {{
    opacity: 0.9;
}}

.if-uf-progress trough {{
    min-height: 6px;
    border-radius: 999px;
    background-color: {input_bg};
}}

.if-uf-progress progress {{
    min-height: 6px;
    border-radius: 999px;
    background-color: {accent};
}}

.if-uf-banner {{
    padding: 10px 12px;
    border-radius: 12px;
    font-size: 12px;
    font-weight: 600;
    background-color: {input_bg};
    border: 1px solid {border};
    border-left: 3px solid {accent};
    color: {text};
}}

.if-uf-banner.is-cooldown {{
    border-left-color: {warning};
}}

.if-uf-banner.is-paused {{
    border-left-color: {accent};
}}

.if-uf-banner.is-error {{
    border-left-color: {danger};
}}

.if-uf-telemetry {{
    font-size: 12px;
    color: {text_secondary};
    padding: 4px 2px;
}}

.if-uf-log-box {{
    background-color: {card_bg};
    border: 1px solid {border};
    border-radius: 12px;
    padding: 10px 12px;
}}

{hide_theme_btn_css}{compact_nav_css}{compact_top_css}"#,
        id = p.id,
        window = p.window,
        border = p.border,
        text = p.text,
        text_secondary = p.text_secondary,
        accent = p.accent,
        accent_hover = p.accent_hover,
        on_accent = p.on_accent,
        gradient = p.gradient_css,
        danger = p.danger,
        warning = p.warning,
        btn_sec_bg = btn_sec_bg,
        btn_sec_hover = btn_sec_hover,
        input_bg = input_bg,
        input_focus_border = input_focus_border,
        modal_bg = modal_bg,
        card_bg = card_bg,
        switch_off_bg = switch_off_bg,
        chip_active_bg = chip_active_bg,
        chip_active_fg = chip_active_fg,
        scroll_thumb = scroll_thumb,
        scroll_thumb_hover = scroll_thumb_hover,
        subtle_hover = subtle_hover,
        font_rule = font_rule,
        base_pt = base_pt,
        hide_theme_btn_css = hide_theme_btn_css,
        compact_nav_css = compact_nav_css,
        compact_top_css = compact_top_css,
    )
}

/// Generates the WebView `UserStyleSheet` CSS injected into Instagram and the
/// `--demo` sandbox.
pub fn web_css(config: &AppConfig) -> String {
    let p = resolve_palette(config);
    let icon_pack = sanitize_css_ident(&config.custom_icon_pack, "default");

    let mut css = format!(
        r#"/* InstaFast Plus WebView Theme: {id} */
:root {{
    --if-bg: {window};
    --if-surface: {surface};
    --if-surface-elevated: {surface_elevated};
    --if-surface-hover: {surface_hover};
    --if-border: {border};
    --if-text: {text};
    --if-text-secondary: {text_secondary};
    --if-text-muted: {text_muted};
    --if-accent: {accent};
    --if-accent-hover: {accent_hover};
    --if-on-accent: {on_accent};
    --if-ig-gradient: {gradient};
    --if-danger: {danger};
    --if-warning: {warning};
    --if-success: {success};
    --if-bubble-in: {bubble_in};
    --if-bubble-out: {bubble_out};
    --if-link: {link};
    --if-icon-pack: "{icon_pack}";
    --if-icon-stroke: {icon_stroke};
    --if-icon-radius: {icon_radius};
    --if-font-scale: {font_scale:.2};
}}

html, body {{
    background-color: var(--if-bg) !important;
    color: var(--if-text) !important;
    color-scheme: {color_scheme};
}}
"#,
        id = p.id,
        window = p.window,
        surface = p.surface,
        surface_elevated = p.surface_elevated,
        surface_hover = p.surface_hover,
        border = p.border,
        text = p.text,
        text_secondary = p.text_secondary,
        text_muted = p.text_muted,
        accent = p.accent,
        accent_hover = p.accent_hover,
        on_accent = p.on_accent,
        gradient = p.gradient_css,
        danger = p.danger,
        warning = p.warning,
        success = p.success,
        bubble_in = p.bubble_in,
        bubble_out = p.bubble_out,
        link = p.link,
        icon_pack = icon_pack,
        icon_stroke = icon_pack_stroke(&icon_pack),
        icon_radius = icon_pack_radius(&icon_pack),
        font_scale = config.font_scale.clamp(0.8, 1.5),
        color_scheme = if p.is_dark { "dark" } else { "light" },
    );

    // For non-native themes, override Instagram's primary CSS surface tokens.
    if !p.is_instagram_native {
        css.push_str(&format!(
            r#"
:root, body {{
    --ig-primary-background: {window} !important;
    --ig-secondary-background: {surface} !important;
    --ig-elevated-background: {surface_elevated} !important;
    --ig-primary-text: {text} !important;
    --ig-secondary-text: {text_secondary} !important;
    --ig-separator: {border} !important;
    --ig-primary-button: {accent} !important;
    --ig-link: {link} !important;
}}
"#,
            window = p.window,
            surface = p.surface,
            surface_elevated = p.surface_elevated,
            text = p.text,
            text_secondary = p.text_secondary,
            border = p.border,
            accent = p.accent,
            link = p.link,
        ));
    }

    // Custom font family injection.
    if let Some(font) = sanitized_font_family(&config.custom_font_family) {
        css.push_str(&format!(
            "body, button, input, textarea, span, p, a, div {{ font-family: \"{font}\", -apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif !important; }}\n"
        ));
    }

    // Direct custom wallpaper CSS.
    if let Some(wallpaper) = &config.direct_wallpaper_path
        && let Some(url) = path_to_css_url(wallpaper)
    {
        css.push_str(&format!(
            r#"
[data-if-direct-messages],
div[role="main"] div[role="grid"],
.if-direct-thread-body {{
    background-image: linear-gradient(rgba(0, 0, 0, 0.42), rgba(0, 0, 0, 0.42)), url("{url}") !important;
    background-size: cover !important;
    background-position: center !important;
    background-attachment: local !important;
}}
"#
        ));
    }

    // Per-conversation chat theme CSS.
    for (thread_id, theme_val) in &config.chat_themes {
        let safe_id = sanitize_css_attr_value(thread_id);
        if safe_id.is_empty() {
            continue;
        }
        let bg = resolve_chat_theme_css(theme_val);
        css.push_str(&format!(
            r#"
[data-thread-id="{safe_id}"] .if-msg-out,
[data-thread-id="{safe_id}"] [data-if-bubble="out"] {{
    background: {bg} !important;
    color: #FFFFFF !important;
}}
[data-thread-id="{safe_id}"] .if-thread-header {{
    border-bottom: 2px solid {accent_border} !important;
}}
"#,
            accent_border = if is_valid_hex_color(theme_val.trim()) {
                theme_val.trim()
            } else {
                p.accent.as_str()
            }
        ));
    }

    // Top bar / Nav bar / Hide theme button customizations.
    if config.customize_top_bar {
        css.push_str(
            r#"
.if-topbar, header[role="banner"] {
    padding-top: 4px !important;
    padding-bottom: 4px !important;
    min-height: 44px !important;
}
"#,
        );
    }

    if config.customize_nav_bar {
        css.push_str(
            r#"
.if-navbar, nav[role="navigation"] {
    gap: 4px !important;
    padding-top: 6px !important;
    padding-bottom: 6px !important;
}
"#,
        );
    }

    if config.hide_theme_button {
        css.push_str(
            r#"
.if-theme-toggle-btn, [data-if-action="toggle-theme"] {
    display: none !important;
}
"#,
        );
    }

    // Media Quality & Viewing CSS hooks.
    if config.fullscreen_stories {
        css.push_str(
            r#"
.if-story-viewer, section[data-if-story-modal] {
    max-width: 100vw !important;
    width: 100% !important;
    height: 100vh !important;
    border-radius: 0 !important;
}
.if-story-viewer img, .if-story-viewer video {
    width: 100% !important;
    height: 100% !important;
    object-fit: cover !important;
}
"#,
        );
    }

    if config.disable_auto_crop {
        css.push_str(
            r#"
article img, article video, .if-post-media img, .if-post-media video {
    object-fit: contain !important;
    max-height: 85vh !important;
    background-color: #000000 !important;
}
"#,
        );
    }

    if config.selectable_bio {
        css.push_str(
            r#"
.if-profile-bio, header section, [data-if-bio] {
    user-select: text !important;
    -webkit-user-select: text !important;
    cursor: text !important;
}
"#,
        );
    }

    // Ad-blocking CSS rules.
    if config.block_feed_ads || config.hide_sponsored_posts {
        css.push_str(
            r#"
[data-ad-feed-item="true"],
[data-if-ad-kind="feed"],
[data-if-ad-kind="sponsored"] {
    display: none !important;
}
article[data-if-sponsored="true"],
.if-sponsored-collapsed {
    height: 1px !important;
    min-height: 1px !important;
    max-height: 1px !important;
    margin-top: 0 !important;
    margin-bottom: 0 !important;
    padding-top: 0 !important;
    padding-bottom: 0 !important;
    border: none !important;
    overflow: hidden !important;
    opacity: 0 !important;
    pointer-events: none !important;
}
"#,
        );
    }
    if config.block_story_ads {
        css.push_str(
            r#"
[data-if-ad-kind="story"], [data-story-ad="true"] {
    display: none !important;
}
"#,
        );
    }
    if config.block_reels_ads {
        css.push_str(
            r#"
[data-if-ad-kind="reel"], [data-reel-ad="true"] {
    display: none !important;
}
"#,
        );
    }
    if config.block_shopping_ads {
        css.push_str(
            r#"
[data-if-ad-kind="shopping"], a[href*="/shop/"], [data-shopping-tag="true"] {
    display: none !important;
}
"#,
        );
    }

    // InstaFast Plus injected UI component styles.
    css.push_str(
        r#"
.if-dl-btn, .if-inline-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    background: var(--if-surface-hover);
    color: var(--if-text);
    border: none;
    border-radius: 8px;
    padding: 5px 12px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background 140ms ease, opacity 140ms ease;
}
.if-dl-btn:hover, .if-inline-btn:hover {
    background: var(--if-surface-elevated);
}
.if-dl-btn-primary {
    background: var(--if-accent);
    color: var(--if-on-accent, #FFFFFF);
    border: none;
}
.if-dl-btn-primary:hover {
    background: var(--if-accent-hover);
}
.if-ig-action-btn {
    -webkit-appearance: none !important;
    appearance: none !important;
    display: inline-flex !important;
    align-items: center !important;
    justify-content: center !important;
    width: auto !important;
    height: auto !important;
    min-width: 0 !important;
    min-height: 0 !important;
    padding: 8px !important;
    margin: 0 !important;
    background: transparent !important;
    background-color: transparent !important;
    color: var(--if-text) !important;
    border: none !important;
    border-radius: 0 !important;
    box-shadow: none !important;
    outline: none !important;
    cursor: pointer !important;
    flex-shrink: 0 !important;
    line-height: 0 !important;
    transition: opacity 120ms ease, transform 120ms ease !important;
}
.if-ig-action-btn:hover {
    opacity: 0.55 !important;
    background: transparent !important;
    background-color: transparent !important;
}
.if-ig-action-btn:active {
    transform: scale(0.92) !important;
}
.if-ig-action-btn-sm {
    padding: 4px !important;
    color: var(--if-text-secondary) !important;
}
.if-ig-action-btn-sm:hover {
    color: var(--if-text) !important;
    opacity: 0.85 !important;
}
.if-dl-popover {
    position: fixed;
    z-index: 2147483645;
    min-width: 210px;
    padding: 6px;
    border-radius: 12px;
    background: var(--if-surface-elevated, #262626);
    border: 1px solid var(--if-border, #363636);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    gap: 2px;
}
.if-dl-popover-item {
    -webkit-appearance: none !important;
    appearance: none !important;
    display: flex !important;
    align-items: center !important;
    gap: 8px !important;
    width: 100% !important;
    padding: 9px 12px !important;
    margin: 0 !important;
    border: none !important;
    border-radius: 8px !important;
    background: transparent !important;
    color: var(--if-text, #f5f5f5) !important;
    font-size: 13px !important;
    font-weight: 500 !important;
    text-align: left !important;
    cursor: pointer !important;
    box-shadow: none !important;
    transition: background 120ms ease !important;
}
.if-dl-popover-item:hover {
    background: var(--if-surface-hover, rgba(255, 255, 255, 0.08)) !important;
}
.if-floating-media-bar {
    position: fixed;
    bottom: 20px;
    right: 20px;
    z-index: 2147483640;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px;
    border-radius: 999px;
    background: rgba(24, 24, 24, 0.72);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.14);
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.42);
}
.if-floating-icon-btn {
    -webkit-appearance: none !important;
    appearance: none !important;
    display: inline-flex !important;
    align-items: center !important;
    justify-content: center !important;
    width: 36px !important;
    height: 36px !important;
    min-width: 0 !important;
    min-height: 0 !important;
    padding: 0 !important;
    margin: 0 !important;
    border: none !important;
    border-radius: 50% !important;
    background: transparent !important;
    background-color: transparent !important;
    box-shadow: none !important;
    outline: none !important;
    color: #ffffff !important;
    cursor: pointer !important;
    line-height: 0 !important;
    transition: background 140ms ease, transform 120ms ease !important;
}
.if-floating-icon-btn:hover {
    background: rgba(255, 255, 255, 0.14) !important;
    background-color: rgba(255, 255, 255, 0.14) !important;
}
.if-floating-icon-btn:active {
    transform: scale(0.94) !important;
}
.if-vo-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
}
[data-if-native-sidebar="1"] {
    position: fixed !important;
    left: -9999px !important;
    top: 0 !important;
    width: 0 !important;
    min-width: 0 !important;
    max-width: 0 !important;
    height: 1px !important;
    overflow: hidden !important;
    opacity: 0 !important;
    pointer-events: none !important;
    border: none !important;
}
[data-if-native-sidebar-offset="1"] {
    margin-left: 0 !important;
    padding-left: 0 !important;
    left: 0 !important;
    width: 100% !important;
    max-width: 100% !important;
}
.if-badge-follows {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 600;
    background: var(--if-surface-elevated);
    border: none;
    color: var(--if-text-secondary);
    margin-left: 8px;
}
.if-translation-box {
    margin-top: 6px;
    padding: 6px 10px;
    border-left: 3px solid var(--if-accent);
    background: var(--if-surface-elevated);
    border-radius: 6px;
    font-size: 12px;
    color: var(--if-text-secondary);
}
.if-video-controls {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    background: rgba(0, 0, 0, 0.72);
    border-radius: 8px;
    margin-top: 6px;
    color: #FFFFFF;
    font-size: 11px;
}
.if-video-controls input[type="range"] {
    flex: 1;
    accent-color: var(--if-accent);
    cursor: pointer;
}
.if-lightbox {
    position: fixed;
    inset: 0;
    z-index: 999999;
    background: rgba(0, 0, 0, 0.92);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 24px;
}
.if-lightbox img {
    max-width: 90vw;
    max-height: 82vh;
    border-radius: 12px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.75);
}
.if-locked-mask {
    filter: blur(8px);
    opacity: 0.45;
    pointer-events: none;
    user-select: none;
}
.if-locked-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    border-radius: 10px;
    background: var(--if-surface-elevated);
    border: 1px dashed var(--if-accent);
    margin-bottom: 8px;
}
.if-anti-delete-pill {
    display: inline-block;
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 6px;
    font-size: 10px;
    font-weight: 700;
    background: rgba(237, 73, 86, 0.18);
    color: var(--if-danger);
    border: 1px solid var(--if-danger);
}
.if-ad-container {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 6px 16px 8px 16px;
    width: 100%;
    box-sizing: border-box;
}
.if-ad-row {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    max-width: 78%;
}
.if-ad-bubble {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 10px 14px;
    border-radius: 18px;
    background: var(--if-bubble-in, #262626);
    border: 1px solid var(--if-border, #262626);
    color: var(--if-text, #F5F5F5);
    font-size: 14px;
    line-height: 1.38;
    word-break: break-word;
    box-sizing: border-box;
}
.if-ad-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
}
.if-ad-text {
    color: var(--if-text, #F5F5F5);
    font-size: 14px;
    font-weight: 400;
}
.if-ad-time {
    color: var(--if-text-secondary, #A8A8A8);
    font-size: 11px;
    white-space: nowrap;
}
.if-ad-media {
    max-width: 260px;
    max-height: 280px;
    border-radius: 12px;
    margin: 2px 0 4px 0;
    cursor: pointer;
    display: block;
    object-fit: cover;
}
video.if-ad-media {
    max-width: 260px;
    max-height: 320px;
    width: auto;
    height: auto;
    object-fit: contain;
    background: #000000;
}
video.if-ad-media:fullscreen,
video.if-ad-media:-webkit-full-screen {
    width: 100vw !important;
    height: 100vh !important;
    max-width: none !important;
    max-height: none !important;
    border-radius: 0 !important;
    margin: 0 !important;
    object-fit: contain !important;
    background: #000000 !important;
}
.if-ad-notice {
    color: var(--if-danger, #ED4956);
    font-size: 12px;
    font-weight: 500;
    margin-top: 1px;
}
.if-preview-popover {
    position: fixed;
    z-index: 999998;
    pointer-events: none;
    background: var(--if-surface-elevated);
    border: 1px solid var(--if-border);
    border-radius: 12px;
    padding: 6px;
    box-shadow: 0 12px 36px rgba(0, 0, 0, 0.6);
    max-width: 320px;
}
.if-preview-popover img {
    display: block;
    max-width: 308px;
    max-height: 308px;
    border-radius: 8px;
}
.if-toast-banner {
    position: fixed;
    bottom: 20px;
    right: 20px;
    z-index: 999999;
    background: var(--if-surface-elevated);
    color: var(--if-text);
    border: 1px solid var(--if-border);
    border-radius: 10px;
    padding: 10px 16px;
    font-size: 13px;
    font-weight: 600;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.45);
}
"#,
    );

    css
}

fn icon_pack_stroke(pack: &str) -> &'static str {
    match pack {
        "minimal" => "1.5px",
        "bold" => "2.5px",
        "neon" => "2px",
        _ => "2px",
    }
}

fn icon_pack_radius(pack: &str) -> &'static str {
    match pack {
        "rounded" => "14px",
        "minimal" => "6px",
        _ => "10px",
    }
}

fn resolve_chat_theme_css(raw: &str) -> String {
    let trimmed = raw.trim();
    if is_valid_hex_color(trimmed) {
        return trimmed.to_owned();
    }
    match trimmed {
        "instagram" | "gradient" => INSTAGRAM_GRADIENT.to_owned(),
        "sunset" => "linear-gradient(135deg, #E1306C 0%, #F77737 100%)".to_owned(),
        "ocean" => "linear-gradient(135deg, #0052D4 0%, #0095F6 100%)".to_owned(),
        "berry" => "linear-gradient(135deg, #833AB4 0%, #C13584 100%)".to_owned(),
        "monochrome" => "#363636".to_owned(),
        _ => INSTAGRAM_GRADIENT.to_owned(),
    }
}

fn sanitized_font_family(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn sanitize_css_ident(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if cleaned.is_empty() {
        fallback.to_owned()
    } else {
        cleaned
    }
}

fn sanitize_css_attr_value(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect()
}

fn path_to_css_url(path: &std::path::Path) -> Option<String> {
    let s = path.to_str()?.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("http://") || s.starts_with("https://") || s.starts_with("file://") {
        Some(s.replace(['"', '\'', '\n', '\r'], ""))
    } else {
        let escaped = s.replace(['"', '\'', '\n', '\r'], "").replace(' ', "%20");
        Some(format!("file://{escaped}"))
    }
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    if !is_valid_hex_color(hex) {
        return None;
    }
    let r = u8::from_str_radix(&hex[1..3], 16).ok()?;
    let g = u8::from_str_radix(&hex[3..5], 16).ok()?;
    let b = u8::from_str_radix(&hex[5..7], 16).ok()?;
    Some((r, g, b))
}

fn lighten_rgb(r: u8, g: u8, b: u8, factor: f32) -> (u8, u8, u8) {
    let f = factor.clamp(0.0, 1.0);
    let mix = |c: u8| -> u8 { ((c as f32) + (255.0 - c as f32) * f).round().clamp(0.0, 255.0) as u8 };
    (mix(r), mix(g), mix(b))
}

fn relative_luminance(r: u8, g: u8, b: u8) -> f32 {
    let norm = |c: u8| -> f32 {
        let s = c as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * norm(r) + 0.7152 * norm(g) + 0.0722 * norm(b)
}
