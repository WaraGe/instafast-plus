//! Crisp 24x24 Instagram-style SVG icons rendered via `resvg` into HiDPI `gdk4::MemoryTexture`.
//!
//! Uses `currentColor` substitution so every icon automatically adapts to dark and light
//! themes (and accent highlights) without external icon theme dependencies.

use gdk4::MemoryFormat;
use gtk4::Image;

/// Native Instagram-style icon set used across the left rail and window header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconName {
    InstagramLogo,
    HomeOutline,
    HomeFilled,
    ReelsOutline,
    ReelsFilled,
    DirectOutline,
    DirectFilled,
    StoriesRing,
    Search,
    HeartOutline,
    HeartFilled,
    Download,
    ProfileOutline,
    ProfileFilled,
    AccountsSwitch,
    Ghost,
    ThemeContrast,
    Lock,
    MenuHamburger,
    MoreAppsPyramid,
    ArrowBack,
    ArrowForward,
    Reload,
}

impl IconName {
    /// Returns the raw 24x24 SVG template using `currentColor`.
    pub const fn svg_template(self) -> &'static str {
        match self {
            // Instagram camera glyph
            Self::InstagramLogo => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.5" y="2.5" width="19" height="19" rx="5.5"/>
  <circle cx="12" cy="12" r="4.3"/>
  <circle cx="17.6" cy="6.4" r="1.15" fill="currentColor" stroke="none"/>
</svg>"##,

            // Home: rounded house with arched doorway (outline)
            Self::HomeOutline => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M3.5 10.6L11.2 3.7a1.2 1.2 0 0 1 1.6 0l7.7 6.9a1.4 1.4 0 0 1 .5 1.1v7.8a1.5 1.5 0 0 1-1.5 1.5h-4.5v-5.6a3 3 0 0 0-6 0V21H4.5A1.5 1.5 0 0 1 3 19.5v-7.8a1.4 1.4 0 0 1 .5-1.1z"/>
</svg>"##,

            // Home: solid filled rounded house with arched doorway (active state, matching screenshot)
            Self::HomeFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">
  <path d="M12.85 3.18a1.3 1.3 0 0 0-1.7 0l-7.7 6.84A2.2 2.2 0 0 0 2.7 11.7v7.5a2.3 2.3 0 0 0 2.3 2.3h4.1a1 1 0 0 0 1-1v-4.9a1.9 1.9 0 0 1 3.8 0v4.9a1 1 0 0 0 1 1H19a2.3 2.3 0 0 0 2.3-2.3v-7.5a2.2 2.2 0 0 0-.75-1.68l-7.7-6.84z"/>
</svg>"##,

            // Reels: rounded square with play triangle inside (outline, matching screenshot)
            Self::ReelsOutline => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.75" y="2.75" width="18.5" height="18.5" rx="5.2"/>
  <path d="M9.7 8.75a.8.8 0 0 1 1.2-.69l5.3 3.25a.8.8 0 0 1 0 1.38l-5.3 3.25a.8.8 0 0 1-1.2-.69v-6.5z"/>
</svg>"##,

            // Reels: bold active variant
            Self::ReelsFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2.75" y="2.75" width="18.5" height="18.5" rx="5.2"/>
  <path d="M9.7 8.75a.8.8 0 0 1 1.2-.69l5.3 3.25a.8.8 0 0 1 0 1.38l-5.3 3.25a.8.8 0 0 1-1.2-.69v-6.5z" fill="currentColor"/>
</svg>"##,

            // Direct: Instagram angled paper-airplane outline (matching screenshot)
            Self::DirectOutline => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M21.2 4.1a1.1 1.1 0 0 0-1.15-.95H4.2a1.15 1.15 0 0 0-.82 1.96l5.45 5.42 2.48 8.32a1.15 1.15 0 0 0 2.13.18l7.68-13.8a1.1 1.1 0 0 0 .08-1.13z"/>
  <line x1="8.83" y1="10.53" x2="20.7" y2="3.7"/>
</svg>"##,

            // Direct: active bold paper-airplane
            Self::DirectFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">
  <path d="M20.9 3.2a1.3 1.3 0 0 0-1.1-.6H4.2a1.35 1.35 0 0 0-.96 2.3l5.15 5.12 7.9-4.55a.75.75 0 1 1 .75 1.3l-7.9 4.56 2.27 7.62a1.35 1.35 0 0 0 2.5.22l7.56-13.6a1.3 1.3 0 0 0-.57-2.37z"/>
</svg>"##,

            // Stories: concentric ring glyph in matching 2px rounded stroke
            Self::StoriesRing => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="9" stroke-dasharray="38 6"/>
  <circle cx="12" cy="12" r="4.5"/>
</svg>"##,

            // Search / Command Palette: magnifying glass (matching screenshot)
            Self::Search => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="10.8" cy="10.8" r="7"/>
  <line x1="16" y1="16" x2="20.8" y2="20.8"/>
</svg>"##,

            // Followers / Activity: Instagram heart outline (matching screenshot)
            Self::HeartOutline => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M12 20.4s-7.8-4.9-9.1-9.4C1.9 7.5 4.4 4.2 7.8 4.2c1.9 0 3.4 1 4.2 2.4.8-1.4 2.3-2.4 4.2-2.4 3.4 0 5.9 3.3 4.9 6.8-1.3 4.5-9.1 9.4-9.1 9.4z"/>
</svg>"##,

            // Followers / Activity: filled heart (active state)
            Self::HeartFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor">
  <path d="M12 21.1c-.3 0-.6-.1-.8-.2C9.5 19.8 2.9 15.2 1.8 11.2.8 7.3 3.6 3.5 7.7 3.5c1.8 0 3.4.8 4.3 2.1.9-1.3 2.5-2.1 4.3-2.1 4.1 0 6.9 3.8 5.9 7.7-1.1 4-7.7 8.6-9.4 9.7-.2.1-.5.2-.8.2z"/>
</svg>"##,

            // Downloads: clean 2px rounded arrow + tray
            Self::Download => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M12 3.5v11.5"/>
  <path d="M7.5 11.2L12 15.7l4.5-4.5"/>
  <path d="M4.2 17.5v1.3a1.7 1.7 0 0 0 1.7 1.7h12.2a1.7 1.7 0 0 0 1.7-1.7v-1.3"/>
</svg>"##,

            // Profile: circular user outline
            Self::ProfileOutline => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="9.2"/>
  <circle cx="12" cy="9.2" r="2.9"/>
  <path d="M6.8 18.6a6 6 0 0 1 10.4 0"/>
</svg>"##,

            // Profile: active bold user circle
            Self::ProfileFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="9.2"/>
  <circle cx="12" cy="9.2" r="2.9" fill="currentColor"/>
  <path d="M6.8 18.6a6 6 0 0 1 10.4 0"/>
</svg>"##,

            // Multi-account switcher: two overlapping circles / switch arrows
            Self::AccountsSwitch => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="9.2" cy="8.8" r="3.1"/>
  <path d="M3.5 19.2a5.8 5.8 0 0 1 11.4 0"/>
  <circle cx="16.4" cy="9.6" r="2.4"/>
  <path d="M16.4 14.5a4.6 4.6 0 0 1 4.1 4.7"/>
</svg>"##,

            // Ghost Mode: minimalist 2px ghost silhouette
            Self::Ghost => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M5 19.5V10a7 7 0 0 1 14 0v9.5l-2.3-1.8-2.3 1.8-2.4-1.8-2.4 1.8-2.3-1.8L5 19.5z"/>
  <circle cx="9.5" cy="10.2" r="1" fill="currentColor" stroke="none"/>
  <circle cx="14.5" cy="10.2" r="1" fill="currentColor" stroke="none"/>
</svg>"##,

            // Theme toggle: half-filled contrast circle
            Self::ThemeContrast => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <circle cx="12" cy="12" r="8.5"/>
  <path d="M12 3.5a8.5 8.5 0 0 1 0 17V3.5z" fill="currentColor" stroke="none"/>
</svg>"##,

            // App Lock: padlock outline
            Self::Lock => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <rect x="4.5" y="10.5" width="15" height="10" rx="2.8"/>
  <path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/>
</svg>"##,

            // Settings / Menu: Instagram 3-line hamburger (matching screenshot)
            Self::MenuHamburger => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round">
  <line x1="3.5" y1="6.2" x2="20.5" y2="6.2"/>
  <line x1="3.5" y1="12" x2="20.5" y2="12"/>
  <line x1="3.5" y1="17.8" x2="20.5" y2="17.8"/>
</svg>"##,

            // Vault / More apps: Instagram 3-rounded-squares pyramid (1 top, 2 bottom — exact match to screenshot)
            Self::MoreAppsPyramid => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <rect x="8.8" y="3.5" width="6.4" height="6.4" rx="1.7"/>
  <rect x="4.1" y="13.1" width="6.4" height="6.4" rx="1.7"/>
  <rect x="13.5" y="13.1" width="6.4" height="6.4" rx="1.7"/>
</svg>"##,

            // Header navigation arrows & reload
            Self::ArrowBack => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
  <path d="M15 5l-7 7 7 7"/>
</svg>"##,

            Self::ArrowForward => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
  <path d="M9 5l7 7-7 7"/>
</svg>"##,

            Self::Reload => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <path d="M20 12a8 8 0 1 1-2.34-5.66L20 8.5"/>
  <path d="M20 4v4.5h-4.5"/>
</svg>"##,
        }
    }
}

/// Rasterizes an SVG template with `currentColor` replaced by `color_hex` into a
/// `gdk4::MemoryTexture` at `size_px x size_px`.
pub fn render_svg_icon(
    svg: &str,
    size_px: u32,
    color_hex: &str,
) -> Result<gdk4::MemoryTexture, String> {
    if size_px == 0 {
        return Err("icon size must be > 0".to_owned());
    }
    let colored = svg.replace("currentColor", color_hex);
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&colored, &opts)
        .map_err(|e| format!("failed to parse SVG icon: {e}"))?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size_px, size_px)
        .ok_or_else(|| format!("failed to allocate {size_px}x{size_px} pixmap"))?;

    let src_size = tree.size();
    let sx = size_px as f32 / src_size.width();
    let sy = size_px as f32 / src_size.height();
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA8 from tiny-skia into straight RGBA8 for GDK MemoryTexture.
    let src = pixmap.data();
    let mut rgba = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a == 0 || a == 255 {
            rgba.extend_from_slice(&[r, g, b, a]);
        } else {
            let unpremul = |c: u8| -> u8 {
                (((c as u16) * 255 + (a as u16 / 2)) / (a as u16)).min(255) as u8
            };
            rgba.extend_from_slice(&[unpremul(r), unpremul(g), unpremul(b), a]);
        }
    }

    let bytes = glib::Bytes::from_owned(rgba);
    let stride = (size_px as usize) * 4;
    Ok(gdk4::MemoryTexture::new(
        size_px as i32,
        size_px as i32,
        MemoryFormat::R8g8b8a8,
        &bytes,
        stride,
    ))
}

/// Builds a `gtk4::Image` displaying `icon` at `logical_size` (rendered at 2x for crisp HiDPI).
pub fn make_icon_image(icon: IconName, logical_size: i32, color_hex: &str) -> Image {
    let img = Image::new();
    img.set_pixel_size(logical_size);
    update_icon_image(&img, icon, logical_size, color_hex);
    img
}

/// Updates an existing `gtk4::Image` with a freshly rendered `icon` + `color_hex`.
pub fn update_icon_image(img: &Image, icon: IconName, logical_size: i32, color_hex: &str) {
    let render_px = (logical_size.max(12) as u32).saturating_mul(2);
    if let Ok(tex) = render_svg_icon(icon.svg_template(), render_px, color_hex) {
        img.set_paintable(Some(&tex));
    }
}
