//! FFmpeg discovery, encoder probing, Story video + background music muxing,
//! and Direct voice note conversion with graceful fallback when FFmpeg is absent.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{VaultError, VaultResult};

pub const ENV_FFMPEG_PATH: &str = "INSTAFAST_FFMPEG";

fn bin_name() -> &'static str {
    if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }
}

/// Returns `<managed_state_dir>/bin/ffmpeg` (or `ffmpeg.exe` on Windows).
pub fn managed_binary_path(managed_state_dir: &Path) -> PathBuf {
    managed_state_dir.join("bin").join(bin_name())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FfmpegProbe {
    pub path: PathBuf,
    pub version_line: String,
    pub has_aac: bool,
    pub has_h264: bool,
    pub has_opus: bool,
    pub has_mp3: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MuxMode {
    StreamCopy,
    Transcoded,
    FallbackUnmuxed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioFormat {
    OggOpus,
    M4aAac,
    Mp3,
}

impl AudioFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::OggOpus => "ogg",
            Self::M4aAac => "m4a",
            Self::Mp3 => "mp3",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext
            .trim()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "ogg" | "opus" => Some(Self::OggOpus),
            "m4a" | "aac" | "mp4" => Some(Self::M4aAac),
            "mp3" => Some(Self::Mp3),
            _ => None,
        }
    }
}

/// Resolves an executable `ffmpeg` binary following priority order:
/// 1. `INSTAFAST_FFMPEG` environment variable
/// 2. Executable directory (and relative `lib`/`share`/`libexec` app dirs)
/// 3. Managed state directory (`<managed_state_dir>/bin/ffmpeg`)
/// 4. System `PATH`
pub fn resolve_ffmpeg(managed_state_dir: Option<&Path>) -> Option<PathBuf> {
    resolve_ffmpeg_with_env(
        std::env::var_os(ENV_FFMPEG_PATH).as_deref(),
        managed_state_dir,
    )
}

/// Resolution helper accepting an explicit env override value (for deterministic testing).
pub fn resolve_ffmpeg_with_env(
    env_override: Option<&OsStr>,
    managed_state_dir: Option<&Path>,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(raw) = env_override {
        let trimmed = raw.to_string_lossy().trim().to_string();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }

    let name = bin_name();
    if let Ok(exe) = std::env::current_exe() {
        let exe = exe.canonicalize().unwrap_or(exe);
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(name));
            if let Some(prefix) = dir.parent() {
                candidates.push(prefix.join("lib").join("instafast-plus").join(name));
                candidates.push(prefix.join("share").join("instafast-plus").join(name));
                candidates.push(prefix.join("libexec").join("instafast-plus").join(name));
            }
        }
    }

    if let Some(state_dir) = managed_state_dir {
        candidates.push(managed_binary_path(state_dir));
    }

    for candidate in candidates {
        if candidate.is_file() && is_runnable_ffmpeg(&candidate) {
            return Some(candidate);
        }
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() && is_runnable_ffmpeg(&candidate) {
                return Some(candidate);
            }
        }
    }

    let bare = PathBuf::from(name);
    if is_runnable_ffmpeg(&bare) {
        return Some(bare);
    }

    None
}

/// Probes an FFmpeg binary for its version string and key audio/video encoders.
pub fn probe_ffmpeg(binary: &Path) -> VaultResult<FfmpegProbe> {
    let ver_out = Command::new(binary)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| VaultError::Ffmpeg(format!("failed to spawn {}: {e}", binary.display())))?;

    if !ver_out.status.success() {
        let stderr = String::from_utf8_lossy(&ver_out.stderr);
        return Err(VaultError::Ffmpeg(format!(
            "ffmpeg -version failed ({}): {}",
            ver_out.status,
            stderr.trim()
        )));
    }

    let version_stdout = String::from_utf8_lossy(&ver_out.stdout);
    let version_line = version_stdout
        .lines()
        .next()
        .map(str::trim)
        .unwrap_or("ffmpeg")
        .to_string();

    let enc_out = Command::new(binary)
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| VaultError::Ffmpeg(format!("failed to probe ffmpeg encoders: {e}")))?;

    let enc_text = if enc_out.status.success() {
        String::from_utf8_lossy(&enc_out.stdout).into_owned()
    } else {
        String::new()
    };

    Ok(FfmpegProbe {
        path: binary.to_path_buf(),
        version_line,
        has_aac: encoder_listed(&enc_text, "aac"),
        has_h264: encoder_listed(&enc_text, "libx264") || encoder_listed(&enc_text, "h264"),
        has_opus: encoder_listed(&enc_text, "libopus") || encoder_listed(&enc_text, "opus"),
        has_mp3: encoder_listed(&enc_text, "libmp3lame") || encoder_listed(&enc_text, "mp3"),
    })
}

/// Resolves and probes FFmpeg in a single call.
pub fn resolve_and_probe(managed_state_dir: Option<&Path>) -> Option<FfmpegProbe> {
    let bin = resolve_ffmpeg(managed_state_dir)?;
    probe_ffmpeg(&bin).ok()
}

/// Muxes a Story video track with a background music audio track into a faststart MP4.
///
/// Attempts lossless stream copy first (`-c copy -shortest -movflags +faststart`) and
/// falls back to H.264/AAC transcoding if stream copy fails.
pub async fn mux_story_video_audio(
    ffmpeg_bin: &Path,
    video_path: &Path,
    audio_path: &Path,
    output_path: &Path,
) -> VaultResult<MuxMode> {
    if !video_path.is_file() {
        return Err(VaultError::Ffmpeg(format!(
            "story video input not found: {}",
            video_path.display()
        )));
    }
    if !audio_path.is_file() {
        return Err(VaultError::Ffmpeg(format!(
            "story audio input not found: {}",
            audio_path.display()
        )));
    }

    ensure_parent_dir(output_path).await?;
    let tmp_out = temp_sibling_with_ext(output_path, "mp4");

    let video_str = video_path
        .to_str()
        .ok_or_else(|| VaultError::InvalidInput("video path is not valid UTF-8".to_string()))?;
    let audio_str = audio_path
        .to_str()
        .ok_or_else(|| VaultError::InvalidInput("audio path is not valid UTF-8".to_string()))?;
    let out_str = tmp_out
        .to_str()
        .ok_or_else(|| VaultError::InvalidInput("output path is not valid UTF-8".to_string()))?;

    // Attempt 1: fast lossless stream copy.
    let copy_args = [
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        video_str,
        "-i",
        audio_str,
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c",
        "copy",
        "-shortest",
        "-movflags",
        "+faststart",
        out_str,
    ];

    let copy_err = match run_ffmpeg_async(ffmpeg_bin, &copy_args).await {
        Ok(()) if file_non_empty(&tmp_out).await => {
            tokio::fs::rename(&tmp_out, output_path).await?;
            return Ok(MuxMode::StreamCopy);
        }
        Ok(()) => "ffmpeg stream copy produced an empty file".to_string(),
        Err(err) => err,
    };

    let _ = tokio::fs::remove_file(&tmp_out).await;

    // Attempt 2: transcode to broadly compatible H.264 + AAC.
    let transcode_args = [
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        video_str,
        "-i",
        audio_str,
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        "-shortest",
        "-movflags",
        "+faststart",
        out_str,
    ];

    match run_ffmpeg_async(ffmpeg_bin, &transcode_args).await {
        Ok(()) if file_non_empty(&tmp_out).await => {
            tokio::fs::rename(&tmp_out, output_path).await?;
            Ok(MuxMode::Transcoded)
        }
        Ok(()) => {
            let _ = tokio::fs::remove_file(&tmp_out).await;
            Err(VaultError::Ffmpeg(format!(
                "story mux transcode produced an empty output (copy error: {copy_err})"
            )))
        }
        Err(transcode_err) => {
            let _ = tokio::fs::remove_file(&tmp_out).await;
            Err(VaultError::Ffmpeg(format!(
                "story mux failed (copy: {copy_err}; transcode: {transcode_err})"
            )))
        }
    }
}

/// Muxes Story video + background music when FFmpeg is available; gracefully falls back to
/// copying the video track to `output_path` when FFmpeg is absent or fails.
pub async fn mux_story_or_fallback(
    managed_state_dir: Option<&Path>,
    video_path: &Path,
    audio_path: &Path,
    output_path: &Path,
) -> VaultResult<MuxMode> {
    if let Some(ffmpeg_bin) = resolve_ffmpeg(managed_state_dir) {
        match mux_story_video_audio(&ffmpeg_bin, video_path, audio_path, output_path).await {
            Ok(mode) => return Ok(mode),
            Err(err) => {
                log::warn!("ffmpeg story mux failed ({err}); falling back to unmuxed video");
            }
        }
    } else {
        log::info!("ffmpeg binary not found; saving story video without audio muxing");
    }

    ensure_parent_dir(output_path).await?;
    if video_path != output_path {
        tokio::fs::copy(video_path, output_path).await?;
    }
    Ok(MuxMode::FallbackUnmuxed)
}

/// Converts a Direct voice audio clip into the requested [`AudioFormat`].
pub async fn convert_audio(
    ffmpeg_bin: &Path,
    input_path: &Path,
    output_path: &Path,
    format: AudioFormat,
) -> VaultResult<()> {
    if !input_path.is_file() {
        return Err(VaultError::Ffmpeg(format!(
            "audio input not found: {}",
            input_path.display()
        )));
    }
    ensure_parent_dir(output_path).await?;
    let tmp_out = temp_sibling_with_ext(output_path, format.extension());

    let in_str = input_path
        .to_str()
        .ok_or_else(|| VaultError::InvalidInput("input path is not valid UTF-8".to_string()))?;
    let out_str = tmp_out
        .to_str()
        .ok_or_else(|| VaultError::InvalidInput("output path is not valid UTF-8".to_string()))?;

    let args: Vec<&str> = match format {
        AudioFormat::OggOpus => vec![
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            in_str,
            "-vn",
            "-c:a",
            "libopus",
            "-b:a",
            "96k",
            out_str,
        ],
        AudioFormat::M4aAac => vec![
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            in_str,
            "-vn",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-movflags",
            "+faststart",
            out_str,
        ],
        AudioFormat::Mp3 => vec![
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-i",
            in_str,
            "-vn",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "128k",
            out_str,
        ],
    };

    match run_ffmpeg_async(ffmpeg_bin, &args).await {
        Ok(()) if file_non_empty(&tmp_out).await => {
            tokio::fs::rename(&tmp_out, output_path).await?;
            Ok(())
        }
        Ok(()) => {
            let _ = tokio::fs::remove_file(&tmp_out).await;
            Err(VaultError::Ffmpeg(
                "audio conversion produced an empty file".to_string(),
            ))
        }
        Err(err) => {
            let _ = tokio::fs::remove_file(&tmp_out).await;
            Err(VaultError::Ffmpeg(err))
        }
    }
}

async fn run_ffmpeg_async(ffmpeg_bin: &Path, args: &[&str]) -> Result<(), String> {
    let output = tokio::process::Command::new(ffmpeg_bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("failed to run {}: {e}", ffmpeg_bin.display()))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        if msg.is_empty() {
            Err(format!("ffmpeg exited with status {}", output.status))
        } else {
            Err(format!("ffmpeg exited with {}: {msg}", output.status))
        }
    }
}

fn is_runnable_ffmpeg(path: &Path) -> bool {
    Command::new(path)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn encoder_listed(encoder_output: &str, name: &str) -> bool {
    encoder_output.lines().any(|line| {
        let mut parts = line.split_whitespace();
        let _flags = parts.next();
        parts.next() == Some(name)
    })
}

async fn ensure_parent_dir(path: &Path) -> VaultResult<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent).await?;
    }
    Ok(())
}

fn temp_sibling_with_ext(path: &Path, ext: &str) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("mux");
    parent.join(format!(".{stem}.{}.tmp.{ext}", Uuid::new_v4().simple()))
}

async fn file_non_empty(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .map(|m| m.len() > 0)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_format_extensions_round_trip() {
        assert_eq!(AudioFormat::OggOpus.extension(), "ogg");
        assert_eq!(AudioFormat::M4aAac.extension(), "m4a");
        assert_eq!(AudioFormat::Mp3.extension(), "mp3");
        assert_eq!(AudioFormat::from_extension(".OPUS"), Some(AudioFormat::OggOpus));
        assert_eq!(AudioFormat::from_extension("m4a"), Some(AudioFormat::M4aAac));
        assert_eq!(AudioFormat::from_extension("mp3"), Some(AudioFormat::Mp3));
        assert_eq!(AudioFormat::from_extension("flac"), None);
    }

    #[tokio::test]
    async fn mux_story_or_fallback_copies_video_when_ffmpeg_unavailable() {
        let tmp = tempfile::tempdir().unwrap();
        let video = tmp.path().join("story.mp4");
        let audio = tmp.path().join("music.m4a");
        let out = tmp.path().join("out/final_story.mp4");
        tokio::fs::write(&video, b"fake-video-bytes").await.unwrap();
        tokio::fs::write(&audio, b"fake-audio-bytes").await.unwrap();

        // Even if system ffmpeg exists, fake bytes fail muxing and trigger graceful fallback.
        let mode = mux_story_or_fallback(Some(tmp.path()), &video, &audio, &out)
            .await
            .unwrap();
        assert_eq!(mode, MuxMode::FallbackUnmuxed);
        let saved = tokio::fs::read(&out).await.unwrap();
        assert_eq!(saved, b"fake-video-bytes");
    }
}
