<p align="center">
  <img src="assets/icon-512.png" width="112" alt="InstaFast Plus" />
</p>

# InstaFast Plus

InstaFast Plus is a native Linux desktop client for Instagram written in Rust with GTK4, WebKitGTK 6.0, and SQLCipher. It keeps Instagram's default dark and light palettes while adding privacy controls, media downloads, ad filtering, an unfollow tracker, encrypted local archiving, and multi-account session isolation.

## Platform support

InstaFast Plus currently supports Linux (x86_64) on Wayland and X11.

Windows and macOS builds are not available yet. The desktop shell depends on Linux-only libraries (`webkit6` / WebKitGTK 6.0, `ksni` for the D-Bus system tray, `zbus-secret-service-keyring-store`, and Unix domain sockets for single-instance handoff).

## Features

### Privacy and Ghost Mode

- Ghost Story blocks REST and GraphQL story-seen mutations (`PolarisStoriesV3SeenMutation`, `StoriesUpdateSeenStateMutation`, and legacy `/stories/reel/seen`).
- Ghost Direct blocks HTTP, GraphQL, and binary MQTT/LightSpeed WebSocket read receipts.
- Manual mark-as-read adds an inline double-check button to both full-screen Direct and the minimized feed chat popup.
- Anti-typing, Ghost Live, and online presence suppression block outgoing typing, live heartbeat, and activity requests.
- App Lock and per-chat lock protect the window or individual Direct threads with a PIN or password (PBKDF2-HMAC-SHA256) and optional Linux biometric unlock (`fprintd`).

### Media downloads and viewing

- Native-style download icons sit directly inside feed posts, Stories, Reels, and Direct messages.
- Carousel posts open a menu to download either the active slide or every photo and video in the carousel.
- Story downloads support audio muxing via `ffmpeg` when music is attached.
- Completed downloads show a 3-second action bar to open the saved file or its folder.
- Clicking a profile picture opens Stories as usual; clicking and holding opens the full-resolution profile photo (`profile_pic_url_hd`).

### Direct Anti-Delete and encrypted vault

- Incoming Direct messages and media are archived locally in an encrypted SQLCipher database so unsent messages stay visible inline.
- View-once media can be archived locally for replay inside the native viewer.
- Encrypted `.ifbackup` (AES-256-GCM) export and import cover local settings and vault data.

### Feed, navigation, and account tools

- Content blockers and DOM collapse rules hide feed, Story, Reels, and Shopping ads without breaking Instagram's virtualized feed scroll.
- `Ctrl+K` opens the command palette with live Instagram profile search.
- Unfollow Tracker syncs followers and following lists, lists non-reciprocal accounts, and supports paced batch unfollowing with automatic GraphQL fallback and cooldowns.
- Block checker runs an authenticated probe plus a zero-cookie public check to distinguish blocked accounts from deleted or deactivated profiles.
- Multi-account profiles isolate WebKit cookies, storage, proxies, and vault namespaces, with a built-in logout action for the active account.

## System requirements (Linux)

- GTK 4 (`gtk4`)
- WebKitGTK 6.0 (`webkitgtk-6.0`)
- GStreamer base, good, bad, and libav plugins (`gst-plugins-base`, `gst-plugins-good`, `gst-plugins-bad`, `gst-libav`) for H.264/VP9/AV1 video playback
- `ffmpeg` (optional, for muxing Stories with music)
- `fprintd` or `pkexec` (optional, for biometric unlock)
- Rust 1.98+ (edition 2024) when building from source

## Installation

### Prebuilt Linux release

Download `instafast-plus-v0.1.0-linux-x86_64.tar.gz` from the [GitHub Releases](https://github.com/lucasapolinarioo/instafast-plus/releases) page, extract it, and run:

```bash
tar -xzf instafast-plus-v0.1.0-linux-x86_64.tar.gz
cd instafast-plus-v0.1.0-linux-x86_64
./instafast-plus
```

### Arch Linux (AUR)

AUR packaging files (`PKGBUILD` and `.SRCINFO`) live under [packaging/aur/instafast-plus](packaging/aur/instafast-plus) (build from source) and [packaging/aur/instafast-plus-bin](packaging/aur/instafast-plus-bin) (prebuilt binary):

```bash
cd packaging/aur/instafast-plus-bin
makepkg -si
```

### Build from source

```bash
git clone https://github.com/lucasapolinarioo/instafast-plus.git
cd instafast-plus
cargo build --release
./target/release/instafast-plus
```

## CLI options

- `--demo` opens an offline interactive sandbox in a temporary directory.
- `--account <ID>` launches with a specific isolated account profile.
- `--safe-mode` disables injected CSS, JS, and content filter rules.
- `--disable-dmabuf` sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` before GTK/WebKit initialization.
- `--reset-lock` clears the App Lock and per-chat lock verifiers.
- `--quit` asks a running instance to exit cleanly.

## License

MIT. See [LICENSE](LICENSE).
