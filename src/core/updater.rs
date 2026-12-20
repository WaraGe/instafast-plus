//! GitHub Releases auto-updater: checks for newer versions, verifies SHA-256
//! when available, downloads the platform package, installs it, and relaunches.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use reqwest::header::{ACCEPT, USER_AGENT};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::config::{ProxyConfig, ProxyKind};

const RELEASES_LATEST_API: &str =
    "https://api.github.com/repos/WaraGe/instafast-plus/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub release_notes: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub html_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

/// Parses a semantic version string such as `"v0.2.5"` or `"0.2.5-rc1"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` when `candidate` is strictly newer than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

fn build_client(proxy: Option<&ProxyConfig>, timeout: Duration) -> anyhow::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10));
    if let Some(p) = proxy
        && !matches!(p.kind, ProxyKind::System | ProxyKind::Direct)
        && !p.host.trim().is_empty()
        && p.port > 0
    {
        let scheme = match p.kind {
            ProxyKind::Http => "http",
            ProxyKind::Https => "https",
            ProxyKind::Socks5 => "socks5h",
            ProxyKind::System | ProxyKind::Direct => "http",
        };
        let url = format!("{scheme}://{}:{}", p.host.trim(), p.port);
        let mut req_proxy = reqwest::Proxy::all(&url)?;
        if let (Some(user), Some(pass)) = (
            p.username.as_deref().filter(|s| !s.is_empty()),
            p.password.as_deref(),
        ) {
            req_proxy = req_proxy.basic_auth(user, pass);
        }
        builder = builder.proxy(req_proxy);
    }
    builder.build().map_err(Into::into)
}

fn select_asset_for_platform(
    assets: &[GithubAsset],
    is_appimage: bool,
) -> Option<(&GithubAsset, Option<&GithubAsset>)> {
    #[cfg(target_os = "linux")]
    let target_suffix = if is_appimage {
        "linux-x86_64.AppImage"
    } else {
        "linux-x86_64.tar.gz"
    };
    #[cfg(windows)]
    let target_suffix = {
        let _ = is_appimage;
        "windows-x86_64.zip"
    };
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let target_suffix = {
        let _ = is_appimage;
        "macos-aarch64.zip"
    };
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    let target_suffix = {
        let _ = is_appimage;
        "macos-x86_64.zip"
    };

    let main_asset = assets
        .iter()
        .find(|a| a.name.ends_with(target_suffix))
        .or_else(|| {
            #[cfg(target_os = "linux")]
            {
                assets
                    .iter()
                    .find(|a| a.name.ends_with("linux-x86_64.tar.gz"))
            }
            #[cfg(not(target_os = "linux"))]
            {
                None
            }
        })?;
    let sha_name = format!("{}.sha256", main_asset.name);
    let sha_asset = assets.iter().find(|a| a.name == sha_name);
    Some((main_asset, sha_asset))
}

/// Checks GitHub Releases for a version newer than the running binary.
pub async fn check_latest_release(proxy: Option<&ProxyConfig>) -> anyhow::Result<Option<UpdateInfo>> {
    let current = env!("CARGO_PKG_VERSION");
    let client = build_client(proxy, Duration::from_secs(12))?;
    let resp = client
        .get(RELEASES_LATEST_API)
        .header(ACCEPT, "application/vnd.github+json")
        .header(USER_AGENT, format!("instafast-plus/{current}"))
        .send()
        .await?
        .error_for_status()?;
    let release: GithubRelease = resp.json().await?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    if !is_newer_version(current, &release.tag_name) {
        return Ok(None);
    }
    let is_appimage = std::env::var_os("APPIMAGE").is_some();
    let Some((asset, sha_asset)) = select_asset_for_platform(&release.assets, is_appimage) else {
        return Ok(None);
    };
    let latest_version = release
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_owned();
    Ok(Some(UpdateInfo {
        current_version: current.to_owned(),
        latest_version,
        tag_name: release.tag_name,
        release_notes: release.body.unwrap_or_default().trim().to_owned(),
        asset_name: asset.name.clone(),
        download_url: asset.browser_download_url.clone(),
        sha256_url: sha_asset.map(|s| s.browser_download_url.clone()),
        html_url: release.html_url,
    }))
}

/// Downloads, verifies (when `.sha256` exists), installs the update, and spawns the new version.
/// On success, the caller should exit the current process cleanly.
pub async fn download_and_install_update(
    info: &UpdateInfo,
    proxy: Option<&ProxyConfig>,
) -> anyhow::Result<()> {
    let client = build_client(proxy, Duration::from_secs(180))?;
    let bytes = client
        .get(&info.download_url)
        .header(USER_AGENT, format!("instafast-plus/{}", info.current_version))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    if let Some(sha_url) = info.sha256_url.as_deref() {
        let sha_text = client
            .get(sha_url)
            .header(USER_AGENT, format!("instafast-plus/{}", info.current_version))
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let expected = sha_text
            .split_whitespace()
            .next()
            .context("invalid sha256 file")?
            .to_ascii_lowercase();
        let actual = hex::encode(Sha256::digest(&bytes));
        if expected != actual {
            bail!("SHA-256 verification failed for {}", info.asset_name);
        }
    }

    let staging = tempfile::Builder::new()
        .prefix("instafast-update-")
        .tempdir()?;
    let pkg_path = staging.path().join(&info.asset_name);
    tokio::fs::write(&pkg_path, &bytes).await?;

    install_staged_package(&pkg_path, staging.path(), &info.asset_name)?;
    // Keep staging dir on disk for detached Windows/macOS updater scripts to finish moving files.
    let _ = staging.keep();
    Ok(())
}

#[cfg(target_os = "linux")]
fn install_staged_package(
    pkg_path: &Path,
    staging_dir: &Path,
    asset_name: &str,
) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    if asset_name.ends_with(".AppImage")
        && let Some(appimage_path) = std::env::var_os("APPIMAGE").map(PathBuf::from)
    {
        let parent = appimage_path
            .parent()
            .context("invalid APPIMAGE parent path")?;
        let tmp_dest = parent.join(format!(
            ".instafast-plus-update-{}.AppImage",
            std::process::id()
        ));
        std::fs::copy(pkg_path, &tmp_dest)
            .with_context(|| format!("cannot write to {}", parent.display()))?;
        std::fs::set_permissions(&tmp_dest, std::fs::Permissions::from_mode(0o755))?;
        std::fs::rename(&tmp_dest, &appimage_path)?;
        std::process::Command::new(&appimage_path)
            .arg("--replace-running")
            .spawn()
            .or_else(|_| std::process::Command::new(&appimage_path).spawn())?;
        return Ok(());
    }

    let extract_dir = staging_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;
    let status = std::process::Command::new("tar")
        .arg("-xzf")
        .arg(pkg_path)
        .arg("-C")
        .arg(&extract_dir)
        .status()
        .context("failed to invoke tar")?;
    anyhow::ensure!(status.success(), "failed to extract update archive");

    let new_bin = find_file_named(&extract_dir, "instafast-plus")
        .context("updated binary not found inside archive")?;
    let current_exe = std::env::current_exe()?;
    let parent = current_exe
        .parent()
        .context("invalid executable parent path")?;
    let tmp_dest = parent.join(format!(".instafast-plus-new-{}", std::process::id()));
    std::fs::copy(&new_bin, &tmp_dest)
        .with_context(|| format!("cannot write update to {} (read-only or system package)", parent.display()))?;
    std::fs::set_permissions(&tmp_dest, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&tmp_dest, &current_exe)?;

    std::process::Command::new(&current_exe).spawn()?;
    Ok(())
}

#[cfg(windows)]
fn install_staged_package(
    pkg_path: &Path,
    staging_dir: &Path,
    _asset_name: &str,
) -> anyhow::Result<()> {
    let extract_dir = staging_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;
    let ps_extract = format!(
        "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        escape_ps(pkg_path),
        escape_ps(&extract_dir)
    );
    let status = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = std::process::Command::new("powershell");
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd }
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_extract])
        .status()
        .context("failed to run PowerShell Expand-Archive")?;
    anyhow::ensure!(status.success(), "failed to extract Windows update zip");

    let new_exe = find_file_named(&extract_dir, "instafast-plus.exe")
        .context("instafast-plus.exe not found in update archive")?;
    let current_exe = std::env::current_exe()?;
    let script_path = staging_dir.join("apply-update.ps1");
    let script = format!(
        "Start-Sleep -Milliseconds 900\nMove-Item -LiteralPath '{}' -Destination '{}' -Force\nStart-Process -FilePath '{}'\n",
        escape_ps(&new_exe),
        escape_ps(&current_exe),
        escape_ps(&current_exe)
    );
    std::fs::write(&script_path, script)?;
    { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = { let mut cmd = std::process::Command::new("powershell");
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd };
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); cmd }
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_path.to_string_lossy(),
        ])
        .spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn install_staged_package(
    pkg_path: &Path,
    staging_dir: &Path,
    _asset_name: &str,
) -> anyhow::Result<()> {
    let extract_dir = staging_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir)?;
    let status = std::process::Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(pkg_path)
        .arg(&extract_dir)
        .status()
        .context("failed to run ditto")?;
    anyhow::ensure!(status.success(), "failed to extract macOS update zip");

    let new_app = find_dir_named(&extract_dir, "InstaFast Plus.app")
        .context("InstaFast Plus.app not found in update archive")?;
    let current_exe = std::env::current_exe()?;
    let target_app = current_exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .context("automatic update requires running from InstaFast Plus.app")?
        .to_path_buf();

    let script = format!(
        "sleep 0.9; rm -rf '{}' && mv '{}' '{}' && open '{}'",
        escape_sh(&target_app),
        escape_sh(&new_app),
        escape_sh(&target_app),
        escape_sh(&target_app)
    );
    std::process::Command::new("/bin/sh")
        .args(["-c", &script])
        .spawn()?;
    Ok(())
}

fn find_file_named(root: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n == name) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn find_dir_named(root: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n == name) {
                    return Some(p);
                }
                stack.push(p);
            }
        }
    }
    None
}

#[cfg(windows)]
fn escape_ps(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

#[cfg(target_os = "macos")]
fn escape_sh(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "'\\''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_newer_versions() {
        assert_eq!(parse_semver("v0.2.4"), Some((0, 2, 4)));
        assert_eq!(parse_semver("0.2.5"), Some((0, 2, 5)));
        assert!(is_newer_version("0.2.4", "v0.2.5"));
        assert!(is_newer_version("0.2.4", "0.3.0"));
        assert!(is_newer_version("0.2.4", "1.0.0"));
        assert!(!is_newer_version("0.2.4", "v0.2.4"));
        assert!(!is_newer_version("0.2.4", "v0.2.3"));
    }

    #[test]
    fn platform_asset_selection_picks_expected_package_and_sha() {
        let assets = vec![
            GithubAsset {
                name: "instafast-plus-v0.2.5-linux-x86_64.tar.gz".into(),
                browser_download_url: "https://example.invalid/tar".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-linux-x86_64.tar.gz.sha256".into(),
                browser_download_url: "https://example.invalid/tar.sha256".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-linux-x86_64.AppImage".into(),
                browser_download_url: "https://example.invalid/appimage".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-linux-x86_64.AppImage.sha256".into(),
                browser_download_url: "https://example.invalid/appimage.sha256".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-windows-x86_64.zip".into(),
                browser_download_url: "https://example.invalid/win.zip".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-macos-aarch64.zip".into(),
                browser_download_url: "https://example.invalid/mac-arm.zip".into(),
            },
            GithubAsset {
                name: "instafast-plus-v0.2.5-macos-x86_64.zip".into(),
                browser_download_url: "https://example.invalid/mac-x64.zip".into(),
            },
        ];

        #[cfg(target_os = "linux")]
        {
            let (tar_asset, tar_sha) = select_asset_for_platform(&assets, false).unwrap();
            assert!(tar_asset.name.ends_with(".tar.gz"));
            assert!(tar_sha.is_some());

            let (ai_asset, ai_sha) = select_asset_for_platform(&assets, true).unwrap();
            assert!(ai_asset.name.ends_with(".AppImage"));
            assert!(ai_sha.is_some());
        }
        #[cfg(windows)]
        {
            let (win_asset, _) = select_asset_for_platform(&assets, false).unwrap();
            assert!(win_asset.name.ends_with("windows-x86_64.zip"));
        }
        #[cfg(target_os = "macos")]
        {
            let (mac_asset, _) = select_asset_for_platform(&assets, false).unwrap();
            assert!(mac_asset.name.ends_with(".zip"));
        }
    }
}
