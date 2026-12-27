<div align="center">

<p align="center">
  <img src="assets/icon-512.png" width="112" alt="InstaFast Plus" />
</p>

# InstaFast Plus

[English](README.md) · **한국어**

InstaFast Plus는 Instagram용 데스크톱 클라이언트입니다. 계정마다 별도의 프로필을 사용하고, 미디어를 내려받거나 다이렉트 메시지를 기기에 암호화해 보관할 수 있습니다.

<p align="center">
  <img src="assets/screenshot-home.jpg" alt="InstaFast Plus Home" width="860" />
</p>

## 지원 환경

| 운영체제 | WebView | 키 저장소 | 배포 형식 |
| --- | --- | --- | --- |
| Linux x86_64 (Wayland and X11) | WebKitGTK 6.0 | Secret Service | tar.gz, AppImage, AUR |
| Windows x86_64 | WebView2 | 자격 증명 관리자 | 실행 파일 ZIP |
| macOS 14 이상 (Apple Silicon 및 Intel) | WKWebView | 키체인 | 앱 번들 ZIP |

WebView 데이터는 운영체제와 프로필별로 저장됩니다. 다른 운영체제로 옮기면 다시 로그인하세요.

## 주요 기능

<div align="left">

- **개인정보 보호** — 읽음 표시, 스토리 조회, 입력 중 표시와 접속 상태를 관리합니다. 앱이나 개별 대화를 PIN으로 잠글 수 있습니다.
- **미디어** — 게시물, 릴스, 스토리와 메시지 첨부 파일을 저장합니다. 여러 장의 사진은 한 장씩 또는 한꺼번에 받을 수 있습니다. 음악이 있는 스토리에는 `ffmpeg`를 사용합니다.
- **보관함** — 받은 메시지와 미디어를 SQLCipher로 암호화해 보관합니다. 설정과 보관함은 암호화된 `.ifbackup` 파일로 백업하고 복원합니다.
- **탐색** — `Ctrl+K`로 프로필을 검색하고 광고를 필터링하거나 팔로워 변동을 확인합니다.

</div>

## Linux 필수 구성 요소

<div align="left">

- GTK 4 (`gtk4`)
- WebKitGTK 6.0 (`webkitgtk-6.0`)
- GStreamer base, good, bad, and libav plugins (`gst-plugins-base`, `gst-plugins-good`, `gst-plugins-bad`, `gst-libav`) for H.264/VP9/AV1 video playback
- 선택 사항으로 음악 합성에는 `ffmpeg`, 생체 인증에는 `fprintd` 또는 `pkexec`가 필요합니다.
- 소스 빌드에는 Rust 1.98 이상(2024 에디션)이 필요합니다.

</div>

## 설치

### Linux 배포 파일

[GitHub Releases](https://github.com/lucasapolinarioo/instafast-plus/releases)에서 Linux용 압축 파일을 받은 뒤 실행하세요.

<div align="left">

```bash
tar -xzf instafast-plus-v0.1.0-linux-x86_64.tar.gz
cd instafast-plus-v0.1.0-linux-x86_64
./instafast-plus
```

</div>

### Windows 및 macOS

같은 릴리스 페이지나 데스크톱 워크플로에서 운영체제와 CPU에 맞는 ZIP 파일을 받아 압축을 풉니다.

<div align="left">

- Windows에는 [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)이 필요합니다. Windows 11에는 기본으로 포함됩니다.
- macOS 앱은 임시 서명됩니다. Gatekeeper를 통한 공개 배포에는 Developer ID 서명과 공증이 필요합니다.

</div>

### Arch Linux (AUR)

[소스 빌드](packaging/aur/instafast-plus)와 [사전 빌드 패키지](packaging/aur/instafast-plus-bin)를 제공합니다.

<div align="left">

```bash
cd packaging/aur/instafast-plus-bin
makepkg -si
```

</div>

### 소스에서 빌드

<div align="left">

```bash
git clone https://github.com/lucasapolinarioo/instafast-plus.git
cd instafast-plus
cargo build --release --locked
```

</div>

Windows는 Rust MSVC, Visual Studio C++ Build Tools, Perl, NASM을 설치하고 `target/release/instafast-plus.exe`를 실행합니다. macOS는 Xcode 명령줄 도구를 설치하고 아래 명령으로 앱 번들을 만듭니다.

<div align="left">

```bash
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --locked
mkdir -p dist
bash packaging/macos/package.sh target/release/instafast-plus dist/instafast-plus-macos.zip 0.1.0
```

</div>

Linux는 의존성을 설치한 뒤 `target/release/instafast-plus`를 실행하세요.

## 명령줄 옵션

| 옵션 | 동작 |
| --- | --- |
| `--demo` | 임시 폴더에서 오프라인 데모 실행 |
| `--account <ID>` | 지정한 계정 프로필로 실행 |
| `--safe-mode` | Linux WebView 수정 기능 비활성화 |
| `--disable-dmabuf` | Linux에서 DMA-BUF 렌더러 비활성화 |
| `--reset-lock` | 앱 및 대화 잠금 검증 정보 초기화 |
| `--quit` | 실행 중인 앱 종료 요청 |

## 라이선스

[MIT](LICENSE)

</div>
