<div align="center">

<p align="center">
  <img src="assets/icon-512.png" width="112" alt="InstaFast Plus" />
</p>

# InstaFast Plus

**English** · [한국어](README.ko.md)

InstaFast Plus is a desktop client for Instagram. Switch between separate account profiles, download media, and keep an encrypted local archive of Direct messages.

<p align="center">
  <img src="assets/screenshot-home.jpg" alt="InstaFast Plus Home" width="860" />
</p>

## Platform support

| Platform | WebView | Vault key | Distribution |
| --- | --- | --- | --- |
| Linux x86_64 (Wayland and X11) | WebKitGTK 6.0 | Secret Service | tar.gz, AppImage, AUR |
| Windows x86_64 | WebView2 | Credential Manager | ZIP containing the executable |
| macOS 14+ (Apple Silicon and Intel) | WKWebView | Keychain | ZIP containing the app bundle |

WebView data stays local to its platform and profile. Sign in again when moving between Linux, Windows, and macOS.

## Features

<div align="left">

- **Privacy** — Control read receipts, Story views, typing indicators, and online status. Mark chats as read manually or lock the app and individual chats with a PIN.
- **Media** — Save posts, Reels, Stories, and Direct attachments. Download one carousel slide or the entire post. Story downloads with music use `ffmpeg`.
- **Local archive** — Store incoming messages and media in an encrypted SQLCipher vault. Export and restore settings and vault data with encrypted `.ifbackup` files.
- **Navigation** — Press `Ctrl+K` to search profiles. Filter ads, track follower changes, and switch accounts with separate cookies, storage, and vaults.

</div>

## System requirements (Linux)

<div align="left">

- GTK 4 (`gtk4`)
- WebKitGTK 6.0 (`webkitgtk-6.0`)
- GStreamer base, good, bad, and libav plugins (`gst-plugins-base`, `gst-plugins-good`, `gst-plugins-bad`, `gst-libav`) for H.264/VP9/AV1 video playback
- `ffmpeg` (optional, for muxing Stories with music)
- `fprintd` or `pkexec` (optional, for biometric unlock)
- Rust 1.98+ (edition 2024) when building from source

</div>

## Installation

### Prebuilt Linux release

Download `instafast-plus-v0.1.0-linux-x86_64.tar.gz` from the [GitHub Releases](https://github.com/lucasapolinarioo/instafast-plus/releases) page, extract it, and run:

<div align="left">

```bash
tar -xzf instafast-plus-v0.1.0-linux-x86_64.tar.gz
cd instafast-plus-v0.1.0-linux-x86_64
./instafast-plus
```

</div>

### Windows and macOS packages

Download the ZIP for your operating system and CPU from [GitHub Releases](https://github.com/lucasapolinarioo/instafast-plus/releases) or the artifacts of a desktop workflow run. Extract before opening the executable or app bundle.

<div align="left">

- Windows requires the [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 includes it.
- The macOS workflow creates an ad-hoc-signed app. Public distribution through Gatekeeper requires Developer ID signing and notarization.

</div>

### Arch Linux (AUR)

AUR packaging files (`PKGBUILD` and `.SRCINFO`) live under [packaging/aur/instafast-plus](packaging/aur/instafast-plus) (build from source) and [packaging/aur/instafast-plus-bin](packaging/aur/instafast-plus-bin) (prebuilt binary):

<div align="left">

```bash
cd packaging/aur/instafast-plus-bin
makepkg -si
```

</div>

### Build from source

<div align="left">

```bash
git clone https://github.com/lucasapolinarioo/instafast-plus.git
cd instafast-plus
cargo build --release --locked
```

</div>

On Windows, build with the Rust MSVC toolchain, Visual Studio C++ Build Tools, Perl, and NASM. Run `target/release/instafast-plus.exe`. On macOS, install the Xcode command-line tools. To build the app bundle locally:

<div align="left">

```bash
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --locked
mkdir -p dist
bash packaging/macos/package.sh target/release/instafast-plus dist/instafast-plus-macos.zip 0.1.0
```

</div>

On Linux, run `target/release/instafast-plus` after installing the system dependencies above.

## CLI options

<div align="left">

- `--demo` opens an offline interactive sandbox in a temporary directory.
- `--account <ID>` launches with a specific isolated account profile.
- `--safe-mode` disables Linux WebView mods. Windows and macOS already run without those mods.
- `--disable-dmabuf` on Linux sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` before GTK/WebKit initialization.
- `--reset-lock` clears the App Lock and per-chat lock verifiers.
- `--quit` asks a running instance to exit cleanly.

</div>

## License

MIT. See [LICENSE](LICENSE).

</div>
