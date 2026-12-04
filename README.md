<p align="center">
  <img src="assets/icon-512.png" width="112" alt="InstaFast Plus" />
</p>

# InstaFast Plus

InstaFast Plus is a Rust desktop client for Instagram with per-account browser sessions and an encrypted SQLCipher vault.

## Platform support

| Platform | WebView | Vault key | Distribution |
| --- | --- | --- | --- |
| Linux x86_64 (Wayland and X11) | WebKitGTK 6.0 | Secret Service | tar.gz, AUR |
| Windows x86_64 | WebView2 | Credential Manager | ZIP containing the executable |
| macOS 14+ (Apple Silicon and Intel) | WKWebView | Keychain | ZIP containing the app bundle |

Windows and macOS provide isolated account profiles, App Lock, per-conversation protection for recognized Direct threads, and Ghost Mode and ad filtering. With Ghost Direct and manual receipts enabled, **Send read receipt** reloads the selected conversation with a 12-second allowance for Instagram's native receipt for that conversation.

**Save media** downloads displayed posts, Reels, and Stories. When a Story exposes a video and its separate audio track in the player, the download can combine them with FFmpeg. The Downloads panel also extracts MP3 audio or combines files you select locally. The Vault panel reports the active account's archive count and handles encrypted preferences backups. The Followers panel builds local history from Instagram JSON exports, and **Go to…** opens a typed Instagram profile or a main section.

Native WebKit content rules, account automation, private media retrieval, and ephemeral media archival are outside the Windows and macOS port. The desktop preferences backup covers application preferences. Account sessions, vault content and per-conversation credentials stay local.

WebView data stays local to its platform and profile. Sign in again when moving from Linux to Windows or macOS.

## Linux features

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

### Windows and macOS packages

Download the ZIP for your operating system and CPU from [GitHub Releases](https://github.com/lucasapolinarioo/instafast-plus/releases) or the artifacts of a desktop workflow run. Extract before opening the executable or app bundle.

- Windows requires the [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 includes it.
- The macOS workflow creates an ad-hoc-signed app. Public distribution through Gatekeeper requires Developer ID signing and notarization.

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
cargo build --release --locked
```

On Windows, build with the Rust MSVC toolchain, Visual Studio C++ Build Tools, Perl, and NASM. Run `target/release/instafast-plus.exe`. On macOS, install the Xcode command-line tools. To build the app bundle locally:

```bash
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --locked
mkdir -p dist
bash packaging/macos/package.sh target/release/instafast-plus dist/instafast-plus-macos.zip 0.1.0
```

On Linux, run `target/release/instafast-plus` after installing the system dependencies above.

## CLI options

- `--demo` opens an offline interactive sandbox in a temporary directory.
- `--account <ID>` launches with a specific isolated account profile.
- `--safe-mode` disables Linux WebView mods. Windows and macOS already run without those mods.
- `--disable-dmabuf` on Linux sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` before GTK/WebKit initialization.
- `--reset-lock` clears the App Lock and per-chat lock verifiers.
- `--quit` asks a running instance to exit cleanly.

## License

MIT. See [LICENSE](LICENSE).
