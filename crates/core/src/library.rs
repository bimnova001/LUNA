//! Wallpaper library: registry of imported files, dedupe and crash accounting.
//!
//! The library lives on `AppConfig.library` (`Vec<Wallpaper>`), so these helpers
//! operate on the slice directly instead of wrapping it in another type.

use crate::types::Wallpaper;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Files larger than a thumbnail are hashed from their first and last chunk
/// plus their size, which is cheap and stable for video files.
const HASH_CHUNK: usize = 64 * 1024;

pub fn insert(wallpapers: &mut Vec<Wallpaper>, w: Wallpaper) -> bool {
    if wallpapers.iter().any(|e| e.import_hash == w.import_hash) {
        return false;
    }
    wallpapers.push(w);
    true
}

pub fn remove(wallpapers: &mut Vec<Wallpaper>, id: Uuid) -> bool {
    let before = wallpapers.len();
    wallpapers.retain(|w| w.id != id);
    wallpapers.len() != before
}

pub fn find(wallpapers: &[Wallpaper], id: Uuid) -> Option<&Wallpaper> {
    wallpapers.iter().find(|w| w.id == id)
}

/// Mark one wallpaper missing. Returns true when this call changed it.
pub fn set_missing(wallpapers: &mut [Wallpaper], id: Uuid) -> bool {
    match wallpapers.iter_mut().find(|w| w.id == id) {
        Some(wallpaper) if !wallpaper.missing => {
            wallpaper.missing = true;
            true
        }
        _ => false,
    }
}

/// Recover: clear `blacklisted`, reset `crash_count`, clear `missing`. Returns
/// true when the wallpaper is now playable-candidate.
pub fn reset_crash(wallpapers: &mut [Wallpaper], id: Uuid) -> bool {
    match wallpapers.iter_mut().find(|w| w.id == id) {
        Some(wallpaper) => {
            wallpaper.blacklisted = false;
            wallpaper.crash_count = 0;
            wallpaper.missing = false;
            true
        }
        None => false,
    }
}

/// Re-check every wallpaper against the filesystem. Returns the ids that went
/// missing in this call (already-missing ids stay quiet).
pub fn mark_missing(wallpapers: &mut [Wallpaper]) -> Vec<Uuid> {
    let mut newly_missing = Vec::new();
    for wallpaper in wallpapers.iter_mut() {
        let exists = wallpaper.path.exists();
        if !exists && !wallpaper.missing {
            wallpaper.missing = true;
            newly_missing.push(wallpaper.id);
        } else if exists && wallpaper.missing {
            wallpaper.missing = false;
        }
    }
    newly_missing
}

/// Count a crash for `id`; returns `true` once the wallpaper is blacklisted.
pub fn bump_crash(wallpapers: &mut [Wallpaper], id: Uuid, blacklist_after: u32) -> bool {
    let Some(wallpaper) = wallpapers.iter_mut().find(|w| w.id == id) else {
        return false;
    };
    wallpaper.crash_count = wallpaper.crash_count.saturating_add(1);
    if wallpaper.crash_count >= blacklist_after {
        wallpaper.blacklisted = true;
    }
    wallpaper.blacklisted
}

pub fn crash_count(wallpapers: &[Wallpaper]) -> u32 {
    wallpapers.iter().map(|w| w.crash_count).sum()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FfmpegTools {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ImportError {
    #[error("file does not exist")]
    Missing,
    #[error("cannot read file: {0}")]
    Unreadable(String),
    #[error("file is already in the library")]
    Duplicate,
}

/// Locate ffmpeg/ffprobe: `PATH` first, then `BIM_FFMPEG_DIR`, the folder of
/// the running executable and its `resources` subfolder (where the installer
/// puts them), then the conventional install folder.
pub fn discover_tools() -> FfmpegTools {
    const FALLBACK_DIR: &str = r"C:\ffmpeg\bin";
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("BIM_FFMPEG_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
        dirs.push(parent.join("resources"));
    }
    dirs.push(PathBuf::from(FALLBACK_DIR));
    let lookup = |exe: &str| find_on_path(exe).or_else(|| first_existing(&dirs, exe));
    FfmpegTools {
        ffmpeg: lookup("ffmpeg.exe"),
        ffprobe: lookup("ffprobe.exe"),
    }
}

/// First `dir/exe` that exists.
fn first_existing(dirs: &[PathBuf], exe: &str) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}

fn find_on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}

/// Size + first/last 64 KiB hashed with blake3. Duplicate imports share it.
pub fn content_hash(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&len.to_le_bytes());

    let mut buffer = vec![0u8; HASH_CHUNK];
    let read = file.read(&mut buffer)?;
    hasher.update(&buffer[..read]);

    if len > HASH_CHUNK as u64 {
        file.seek(SeekFrom::Start(len.saturating_sub(HASH_CHUNK as u64)))?;
        let read = file.read(&mut buffer)?;
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Import by reference: the file stays where it is (design §6). Thumbnail and
/// duration are best-effort; a missing ffmpeg only costs the thumbnail.
pub fn import(path: &Path, thumbs_dir: &Path, tools: &FfmpegTools) -> Result<Wallpaper, ImportError> {
    if !path.is_file() {
        return Err(ImportError::Missing);
    }
    let import_hash = content_hash(path).map_err(|e| ImportError::Unreadable(e.to_string()))?;
    let id = Uuid::new_v4();
    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "untitled".to_string());

    let thumb = match &tools.ffmpeg {
        Some(ffmpeg) => {
            let target = thumbs_dir.join(format!("{id}.jpg"));
            match write_thumbnail(ffmpeg, path, thumbs_dir, &target) {
                true => target,
                false => path.to_path_buf(),
            }
        }
        None => path.to_path_buf(),
    };

    let duration_ms = tools
        .ffprobe
        .as_deref()
        .and_then(|probe| probe_duration_ms(probe, path));

    Ok(Wallpaper {
        id,
        path: path.to_path_buf(),
        title,
        duration_ms,
        thumb,
        import_hash,
        crash_count: 0,
        blacklisted: false,
        missing: false,
        video: Default::default(),
    })
}

/// True when this entry still shows the video file instead of a thumbnail.
/// Imports made without ffmpeg store the video path as `thumb` (`import`), so a
/// late ffmpeg install leaves a broken picture in the GUI until it is rebuilt.
pub fn needs_thumb(wallpaper: &Wallpaper) -> bool {
    wallpaper.thumb == wallpaper.path || !wallpaper.thumb.is_file()
}

/// Rebuild the thumbnail and duration of an existing entry. Returns what could
/// be produced; either part is `None` when the matching tool is unavailable.
pub fn refresh_media(
    tools: &FfmpegTools,
    id: Uuid,
    path: &Path,
    thumbs_dir: &Path,
) -> (Option<PathBuf>, Option<u64>) {
    let thumb = tools.ffmpeg.as_deref().and_then(|ffmpeg| {
        let target = thumbs_dir.join(format!("{id}.jpg"));
        write_thumbnail(ffmpeg, path, thumbs_dir, &target).then_some(target)
    });
    let duration_ms = tools
        .ffprobe
        .as_deref()
        .and_then(|probe| probe_duration_ms(probe, path));
    (thumb, duration_ms)
}

fn write_thumbnail(ffmpeg: &Path, video: &Path, dir: &Path, target: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    std::process::Command::new(ffmpeg)
        .args(["-y", "-ss", "1", "-i"])
        .arg(video)
        .args(["-frames:v", "1", "-vf", "scale=320:-1"])
        .arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|status| status.success() && target.is_file())
        .unwrap_or(false)
}

fn probe_duration_ms(ffprobe: &Path, video: &Path) -> Option<u64> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let output = std::process::Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(video)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let seconds: f64 = String::from_utf8_lossy(&output.stdout).trim().parse().ok()?;
    (seconds.is_finite() && seconds > 0.0).then(|| (seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::{bump_crash, crash_count, insert, mark_missing, needs_thumb, remove};
    use crate::types::Wallpaper;
    use std::path::PathBuf;
    use uuid::Uuid;
    fn wallpaper_fixture(hash: &str) -> Wallpaper {
        Wallpaper {
            id: Uuid::new_v4(),
            path: PathBuf::from(format!("C:/videos/{hash}.mp4")),
            title: hash.to_string(),
            duration_ms: Some(1_000),
            thumb: PathBuf::from(format!("C:/thumbs/{hash}.jpg")),
            import_hash: hash.to_string(),
            crash_count: 0,
            blacklisted: false,
            missing: false,
            video: Default::default(),
        }
    }

    #[test]
    fn insert_rejects_duplicate_hash() {
        let mut lib: Vec<Wallpaper> = Vec::new();
        let a = wallpaper_fixture("aaa");
        assert!(insert(&mut lib, a));
        let mut b = wallpaper_fixture("aaa");
        b.id = Uuid::new_v4();
        assert!(!insert(&mut lib, b), "same import_hash must be rejected");
        assert_eq!(lib.len(), 1);
    }

    #[test]
    fn remove_drops_only_the_requested_id() {
        let mut lib: Vec<Wallpaper> = Vec::new();
        let a = wallpaper_fixture("a");
        let b = wallpaper_fixture("b");
        let (id_a, id_b) = (a.id, b.id);
        insert(&mut lib, a);
        insert(&mut lib, b);
        assert!(remove(&mut lib, id_a));
        assert!(!remove(&mut lib, id_a), "second remove is a no-op");
        assert_eq!(lib.len(), 1);
        assert_eq!(lib[0].id, id_b);
    }

    #[test]
    fn mark_missing_flags_deleted_files() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("gone.mp4");
        std::fs::write(&file, b"x").unwrap();
        let mut lib: Vec<Wallpaper> = Vec::new();
        let mut w = wallpaper_fixture("hash1");
        w.path = file.clone();
        insert(&mut lib, w);
        std::fs::remove_file(&file).unwrap();
        let missing = mark_missing(&mut lib);
        assert_eq!(missing.len(), 1);
        assert!(lib[0].missing);
        assert!(mark_missing(&mut lib).is_empty(), "already flagged stays quiet");
    }

    #[test]
    fn mark_missing_clears_flag_when_file_returns() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("back.mp4");
        let mut lib: Vec<Wallpaper> = Vec::new();
        let mut w = wallpaper_fixture("hash2");
        w.path = file.clone();
        w.missing = true;
        insert(&mut lib, w);
        std::fs::write(&file, b"x").unwrap();
        assert!(mark_missing(&mut lib).is_empty());
        assert!(!lib[0].missing);
    }

    #[test]
    fn bump_crash_blacklists_on_third_crash() {
        let mut lib: Vec<Wallpaper> = Vec::new();
        let mut w = wallpaper_fixture("h");
        w.id = Uuid::nil();
        insert(&mut lib, w);
        assert!(!bump_crash(&mut lib, Uuid::nil(), 3));
        assert!(!bump_crash(&mut lib, Uuid::nil(), 3));
        assert!(bump_crash(&mut lib, Uuid::nil(), 3), "third crash blacklists");
        assert!(lib[0].blacklisted);
        assert_eq!(crash_count(&lib), 3);
    }

    #[test]
    fn a_thumbnail_is_rebuilt_when_it_is_still_the_video_or_gone() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut w = wallpaper_fixture("t");
        w.path = dir.path().join("clip.mp4");
        w.thumb = w.path.clone();
        assert!(
            needs_thumb(&w),
            "the video path is the no-thumbnail sentinel"
        );

        w.thumb = dir.path().join("gone.jpg");
        assert!(needs_thumb(&w), "a deleted thumbnail is rebuilt");

        let real = dir.path().join("real.jpg");
        std::fs::write(&real, b"jpeg").unwrap();
        w.thumb = real;
        assert!(!needs_thumb(&w));
    }

    #[test]
    fn tools_are_found_in_the_installer_resources_folder() {
        let dir = tempfile::TempDir::new().unwrap();
        let resources = dir.path().join("resources");
        std::fs::create_dir_all(&resources).unwrap();
        let ffmpeg = resources.join("ffmpeg.exe");
        std::fs::write(&ffmpeg, b"x").unwrap();

        let dirs = vec![dir.path().to_path_buf(), resources.clone()];
        assert_eq!(
            super::first_existing(&dirs, "ffmpeg.exe"),
            Some(ffmpeg),
            "next to the exe or under resources/"
        );
        assert_eq!(super::first_existing(&dirs, "ffprobe.exe"), None);
    }
}
