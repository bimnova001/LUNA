//! Needs the phase-1 test video and ffmpeg on PATH (or C:\ffmpeg\bin).

use std::path::PathBuf;

fn test_video() -> PathBuf {
    let dir = std::env::temp_dir().join("bim-mpv-test");
    ["e2e1080p30.mp4", "1080p30.mp4"]
        .iter()
        .map(|name| dir.join(name))
        .find(|candidate| candidate.is_file())
        .expect("no test video; run the phase-1 renderer tests first")
}

#[test]
#[ignore]
fn imports_mp4_and_makes_a_thumbnail() {
    let tools = bim_core::library::discover_tools();
    assert!(tools.ffmpeg.is_some(), "ffmpeg required for this test");
    let video = test_video();
    let dir = tempfile::TempDir::new().unwrap();

    let wallpaper = bim_core::library::import(&video, dir.path(), &tools).expect("import");
    assert_eq!(wallpaper.path, video, "import must reference the original file");
    assert!(wallpaper.duration_ms.unwrap_or(0) > 1_000);
    assert_ne!(wallpaper.thumb, video, "thumbnail must be generated");
    assert!(std::fs::metadata(&wallpaper.thumb).unwrap().len() > 0);
    assert_eq!(wallpaper.import_hash.len(), 64, "blake3 hex digest");
    assert!(!wallpaper.missing && !wallpaper.blacklisted);
}

#[test]
#[ignore]
fn importing_the_same_file_twice_yields_the_same_hash() {
    let tools = bim_core::library::discover_tools();
    let video = test_video();
    let dir = tempfile::TempDir::new().unwrap();

    let first = bim_core::library::import(&video, dir.path(), &tools).expect("first");
    let second = bim_core::library::import(&video, dir.path(), &tools).expect("second");
    assert_eq!(first.import_hash, second.import_hash);
    assert_ne!(first.id, second.id);
}

#[test]
#[ignore]
fn importing_a_missing_file_reports_missing() {
    let tools = bim_core::library::discover_tools();
    let dir = tempfile::TempDir::new().unwrap();
    let missing = dir.path().join("nope.mp4");
    let error = bim_core::library::import(&missing, dir.path(), &tools).unwrap_err();
    assert_eq!(error, bim_core::library::ImportError::Missing);
}
