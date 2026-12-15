//! Downscale cache: a screen-sized transcode of a wallpaper video.
//!
//! Decoding a 4K video costs much more memory than decoding the same clip at
//! the size of the monitor, even when the GPU scales the picture anyway. This
//! module plans, names, generates and prunes those cached files. Generation is
//! one ffmpeg pass per (source, fit, screen size); the source file is never
//! modified.

use crate::fit::Fit;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Videos longer than this are left alone: transcoding a feature-length clip
/// would cost more than it saves.
pub const MAX_CACHE_SECONDS: f64 = 20.0 * 60.0;

/// A cached video must remove at least 15% of the pixels to be worth building.
const MIN_AREA_GAIN: f64 = 0.85;

/// Video geometry and duration reported by ffprobe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SourceInfo {
    /// Display width after rotation metadata is applied.
    pub width: u32,
    /// Display height after rotation metadata is applied.
    pub height: u32,
    pub duration_secs: Option<f64>,
}

/// What a cached file should contain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachePlan {
    pub width: u32,
    pub height: u32,
    /// `true` when the filter scales to cover and crops (cover/stretch);
    /// `false` when the whole frame is kept (contain).
    pub crop: bool,
    pub fit: Fit,
}

impl CachePlan {
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

fn usable(dims: (u32, u32)) -> bool {
    dims.0 >= 64 && dims.1 >= 64
}

fn even(value: f64) -> u32 {
    let rounded = value.round().max(2.0) as u32;
    (rounded / 2 * 2).max(2)
}

fn area(dims: (u32, u32)) -> f64 {
    f64::from(dims.0) * f64::from(dims.1)
}

/// Plan a smaller version of `source` for a `rect`-sized screen.
///
/// `Cover` and `Stretch` produce exactly the rect size (cover crops, stretch
/// distorts); `Contain` keeps the source aspect ratio and fits inside the rect.
/// `Original` and anything that would not save enough pixels return `None`.
pub fn plan(source: (u32, u32), rect: (u32, u32), fit: Fit) -> Option<CachePlan> {
    if !usable(source) || !usable(rect) {
        return None;
    }
    let source_area = area(source);
    match fit {
        Fit::Original => None,
        Fit::Cover | Fit::Stretch => {
            let target = (even(f64::from(rect.0)), even(f64::from(rect.1)));
            if area(target) / source_area > MIN_AREA_GAIN {
                return None;
            }
            Some(CachePlan {
                width: target.0,
                height: target.1,
                crop: fit == Fit::Cover,
                fit,
            })
        }
        Fit::Contain => {
            let scale = (f64::from(rect.0) / f64::from(source.0))
                .min(f64::from(rect.1) / f64::from(source.1));
            if !scale.is_finite() || scale >= 0.90 || scale <= 0.0 {
                return None;
            }
            let target = (
                even(f64::from(source.0) * scale),
                even(f64::from(source.1) * scale),
            );
            if area(target) / source_area > MIN_AREA_GAIN {
                return None;
            }
            Some(CachePlan {
                width: target.0,
                height: target.1,
                crop: false,
                fit,
            })
        }
    }
}

fn fit_tag(fit: Fit) -> &'static str {
    match fit {
        Fit::Cover => "cover",
        Fit::Contain => "contain",
        Fit::Stretch => "stretch",
        Fit::Original => "original",
    }
}

/// Stable identity for a source file: path + size + modification time.
/// Returns `None` when the file cannot be inspected.
pub fn key(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos())
        .unwrap_or(0);
    let mut hasher = blake3::Hasher::new();
    hasher.update(path.to_string_lossy().to_lowercase().as_bytes());
    hasher.update(&meta.len().to_le_bytes());
    hasher.update(&modified.to_le_bytes());
    Some(hasher.finalize().to_hex()[..16].to_string())
}

/// Path of the cached file for `key` + plan. The name carries everything that
/// can invalidate the file, so a stale cache is simply never selected.
pub fn cache_path(dir: &Path, key: &str, plan: &CachePlan) -> PathBuf {
    dir.join(format!(
        "{key}-{}-{}x{}.mp4",
        fit_tag(plan.fit),
        plan.width,
        plan.height
    ))
}

/// True when `path` is a non-empty file.
pub fn is_ready(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

/// ffmpeg arguments for one cache pass. Kept separate so tests can assert the
/// filter without running ffmpeg.
pub fn transcode_args(source: &Path, target: &Path, plan: &CachePlan) -> Vec<String> {
    let size = format!("{}:{}", plan.width, plan.height);
    let filter = if plan.crop {
        format!(
            "scale={size}:force_original_aspect_ratio=increase:flags=lanczos,crop={size},setsar=1"
        )
    } else {
        format!("scale={size}:flags=lanczos,setsar=1")
    };
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-i".into(),
        source.to_string_lossy().into_owned(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-vf".into(),
        filter,
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "20".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-c:a".into(),
        "aac".into(),
        "-b:a".into(),
        "128k".into(),
        "-sn".into(),
        "-dn".into(),
        "-map_metadata".into(),
        "-1".into(),
        "-movflags".into(),
        "+faststart".into(),
        // Two threads keeps a background transcode from starving playback.
        "-threads".into(),
        "2".into(),
    ];
    args.push(target.to_string_lossy().into_owned());
    args
}

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("ffmpeg is unavailable")]
    NoFfmpeg,
    #[error("cannot create cache directory: {0}")]
    Directory(String),
    #[error("ffmpeg failed: {0}")]
    Ffmpeg(String),
    #[error("io: {0}")]
    Io(String),
    #[error("no output written")]
    Empty,
}

/// Generate the cache file unless it is already there. Writes to a temporary
/// name and renames, so an interrupted run never leaves a half-written cache
/// that would look valid.
pub fn ensure(
    ffmpeg: &Path,
    source: &Path,
    target: &Path,
    plan: &CachePlan,
) -> Result<(), CacheError> {
    if is_ready(target) {
        return Ok(());
    }
    let Some(parent) = target.parent() else {
        return Err(CacheError::Directory("no parent".into()));
    };
    std::fs::create_dir_all(parent).map_err(|e| CacheError::Directory(e.to_string()))?;

    let tmp = target.with_file_name(format!(
        "{}-tmp-{}.mp4",
        target
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "cache".into()),
        std::process::id()
    ));

    let status = hidden_command(ffmpeg)
        .args(transcode_args(source, &tmp, plan))
        .output()
        .map_err(|e| CacheError::Io(e.to_string()))?;
    if !status.status.success() {
        let _ = std::fs::remove_file(&tmp);
        let detail = String::from_utf8_lossy(&status.stderr);
        let tail: String = detail
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(CacheError::Ffmpeg(tail.trim().to_string()));
    }
    if !is_ready(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(CacheError::Empty);
    }
    if std::fs::rename(&tmp, target).is_err() {
        // Another writer won the race, or Windows saw a stale file. Replace it.
        let _ = std::fs::remove_file(target);
        std::fs::rename(&tmp, target).map_err(|e| CacheError::Io(e.to_string()))?;
    }
    Ok(())
}

fn hidden_command(exe: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new(exe);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Read size + duration with ffprobe. Handles rotation metadata (portrait
/// clips) by swapping width and height for 90/270 degree displays.
pub fn probe(ffprobe: &Path, source: &Path) -> Option<SourceInfo> {
    let output = hidden_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:stream_side_data=rotation:format=duration",
            "-of",
            "json",
        ])
        .arg(source)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_probe(&String::from_utf8_lossy(&output.stdout))
}

/// Parse ffprobe's JSON output. Split out so it can be tested without ffprobe.
pub fn parse_probe(json: &str) -> Option<SourceInfo> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let stream = value.get("streams")?.get(0)?;
    let width = stream.get("width")?.as_u64()? as u32;
    let height = stream.get("height")?.as_u64()? as u32;
    let rotation = stream
        .get("side_data_list")
        .and_then(|list| list.as_array())
        .and_then(|list| {
            list.iter()
                .find_map(|item| item.get("rotation").and_then(|value| value.as_f64()))
        })
        .unwrap_or(0.0);
    let swap = ((rotation.round() as i64) % 180).abs() == 90;
    let (width, height) = if swap {
        (height, width)
    } else {
        (width, height)
    };
    let duration_secs = value
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(|duration| duration.as_str())
        .and_then(|duration| duration.parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    Some(SourceInfo {
        width,
        height,
        duration_secs,
    })
}

/// Remove cache files whose source key is not in `keep` plus every temporary
/// file left by an interrupted run. Returns `(files_removed, bytes_freed)`.
pub fn prune(dir: &Path, keep: &HashSet<String>) -> (usize, u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0;
    let mut bytes = 0;
    // This process's own temp file belongs to a transcode that is still
    // running, so only temps from other (dead) processes count as abandoned.
    let own_temp = format!("-tmp-{}.mp4", std::process::id());
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_cache = name.ends_with(".mp4");
        if !is_cache {
            continue;
        }
        let stale = if name.contains("-tmp-") {
            !name.ends_with(&own_temp)
        } else {
            name.split_once('-')
                .map(|(key, _)| !keep.contains(key))
                .unwrap_or(true)
        };
        if !stale {
            continue;
        }
        let len = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        if std::fs::remove_file(&path).is_ok() {
            files += 1;
            bytes += len;
        }
    }
    (files, bytes)
}

/// Delete every cache file (used when the setting is turned off).
pub fn clear(dir: &Path) -> (usize, u64) {
    prune(dir, &HashSet::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_k_cover_matches_the_screen_and_crops() {
        let plan = plan((3840, 2160), (2560, 1600), Fit::Cover).expect("4K needs a cache");
        assert_eq!((plan.width, plan.height), (2560, 1600));
        assert!(plan.crop);
        assert!(plan.pixels() < 3840 * 2160 / 2);
    }

    #[test]
    fn no_cache_when_the_source_already_fits() {
        assert!(plan((1920, 1080), (2560, 1600), Fit::Cover).is_none());
        assert!(plan((1920, 1080), (1920, 1080), Fit::Contain).is_none());
        assert!(plan((3840, 2160), (2560, 1600), Fit::Original).is_none());
    }

    #[test]
    fn contain_keeps_aspect_ratio_and_even_dimensions() {
        let plan = plan((3840, 2160), (2560, 1600), Fit::Contain).expect("cache");
        assert_eq!((plan.width, plan.height), (2560, 1440));
        assert!(!plan.crop);
        assert_eq!(plan.width % 2, 0);
        assert_eq!(plan.height % 2, 0);
    }

    #[test]
    fn stretch_targets_the_screen_without_cropping() {
        let plan = plan((3840, 2160), (1280, 720), Fit::Stretch).expect("cache");
        assert_eq!((plan.width, plan.height), (1280, 720));
        assert!(!plan.crop);
    }

    #[test]
    fn cache_names_carry_key_fit_and_size() {
        let plan = plan((3840, 2160), (2560, 1600), Fit::Cover).unwrap();
        let path = cache_path(Path::new("C:/cache"), "abc123", &plan);
        assert!(path.ends_with("abc123-cover-2560x1600.mp4"));
    }

    #[test]
    fn transcode_filter_crops_only_for_cover() {
        let cover = plan((3840, 2160), (2560, 1600), Fit::Cover).unwrap();
        let args = transcode_args(Path::new("in.mp4"), Path::new("out.mp4"), &cover);
        let filter = args
            .windows(2)
            .find(|pair| pair[0] == "-vf")
            .map(|pair| pair[1].clone())
            .unwrap();
        assert!(filter.contains("force_original_aspect_ratio=increase"));
        assert!(filter.contains("crop=2560:1600"));

        let contain = plan((3840, 2160), (2560, 1600), Fit::Contain).unwrap();
        let args = transcode_args(Path::new("in.mp4"), Path::new("out.mp4"), &contain);
        let filter = args
            .windows(2)
            .find(|pair| pair[0] == "-vf")
            .map(|pair| pair[1].clone())
            .unwrap();
        assert!(!filter.contains("crop="));
        assert!(filter.contains("scale=2560:1440"));
    }

    #[test]
    fn probe_json_reads_size_duration_and_rotation() {
        let json = r#"{
            "streams": [{"width": 1920, "height": 1080,
                "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]}],
            "format": {"duration": "12.5"}
        }"#;
        let info = parse_probe(json).expect("parsed");
        assert_eq!((info.width, info.height), (1080, 1920));
        assert_eq!(info.duration_secs, Some(12.5));

        let plain = r#"{"streams":[{"width":3840,"height":2160}],"format":{"duration":"N/A"}}"#;
        let info = parse_probe(plain).expect("parsed");
        assert_eq!((info.width, info.height), (3840, 2160));
        assert_eq!(info.duration_secs, None);
    }

    #[test]
    fn key_changes_with_file_size_and_prune_keeps_live_entries() {
        let dir = tempfile::TempDir::new().unwrap();
        let source = dir.path().join("video.mp4");
        std::fs::write(&source, b"one").unwrap();
        let fresh = key(&source).expect("key");
        std::fs::write(&source, b"a longer file").unwrap();
        let changed = key(&source).expect("key");
        assert_ne!(fresh, changed);

        let cache = dir.path().join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let plan = CachePlan {
            width: 640,
            height: 360,
            crop: true,
            fit: Fit::Cover,
        };
        let live = cache_path(&cache, &fresh, &plan);
        let stale = cache_path(&cache, &changed, &plan);
        std::fs::write(&live, b"live").unwrap();
        std::fs::write(&stale, b"stale").unwrap();
        std::fs::write(cache.join("junk.txt"), b"keep me").unwrap();
        let temp = cache.join(format!("{fresh}-tmp-1.mp4"));
        std::fs::write(&temp, b"partial").unwrap();

        let keep: HashSet<String> = std::iter::once(fresh.clone()).collect();
        let (removed, bytes) = prune(&cache, &keep);
        assert_eq!(removed, 2);
        assert!(bytes > 0);
        assert!(live.is_file(), "active cache survives");
        assert!(!stale.is_file(), "orphan cache is removed");
        assert!(
            !temp.exists(),
            "temp file from an interrupted run is removed"
        );
        assert!(
            cache.join("junk.txt").is_file(),
            "unrelated files are left alone"
        );

        let (cleared, _) = clear(&cache);
        assert_eq!(cleared, 1);
        assert!(!live.is_file());
    }

    #[test]
    fn prune_spares_the_temp_file_of_a_running_transcode() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path()).unwrap();
        let own = dir.path().join(format!(
            "abc123-cover-640x360-tmp-{}.mp4",
            std::process::id()
        ));
        let dead = dir.path().join("abc123-cover-640x360-tmp-99999.mp4");
        std::fs::write(&own, b"in flight").unwrap();
        std::fs::write(&dead, b"abandoned").unwrap();

        let keep: HashSet<String> = std::iter::once("abc123".to_string()).collect();
        let (removed, _) = prune(dir.path(), &keep);
        assert_eq!(removed, 1);
        assert!(own.is_file(), "this process is still writing it");
        assert!(!dead.exists(), "an interrupted run is cleaned up");
    }
}
