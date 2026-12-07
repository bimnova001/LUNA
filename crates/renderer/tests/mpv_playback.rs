//! Requires an interactive desktop session + libmpv-2.dll in vendor/mpv/dev.

use bim_core::types::VideoSettings;
use bim_renderer::desktop::{WallpaperSurface, virtual_screen_rect};
use bim_renderer::mpv::{EndReason, Player, PlayerConfig, PlayerEvent};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("bim-mpv-test");
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn ensure_video(name: &str, size: &str, rate: u32, secs: u32) -> PathBuf {
    let path = temp_dir().join(name);
    if path.exists() {
        return path;
    }
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size={size}:rate={rate}"),
            "-t",
            &secs.to_string(),
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-loglevel",
            "error",
        ])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed for {name}");
    path
}

fn play(file: &Path, fps_cap: u8) -> (WallpaperSurface, Player) {
    let surface = WallpaperSurface::create(virtual_screen_rect()).expect("window");
    let player = Player::new(
        surface.hwnd(),
        file,
        PlayerConfig {
            fps_cap,
            ..Default::default()
        },
    )
    .expect("mpv player");
    (surface, player)
}

fn wait_loaded(player: &mut Player, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if player
            .poll()
            .iter()
            .any(|event| matches!(event, PlayerEvent::Loaded))
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
#[ignore]
fn uses_hardware_decoding() {
    let file = ensure_video("1080p30.mp4", "1920x1080", 30, 6);
    let (_surface, mut player) = play(&file, 30);
    assert!(wait_loaded(&mut player, Duration::from_secs(10)), "never loaded");

    std::thread::sleep(Duration::from_millis(800));
    let hwdec = player.hwdec().unwrap_or_default();
    assert!(
        hwdec.starts_with("d3d11"),
        "expected d3d11va hardware decoding, got {hwdec:?}"
    );
    assert!(
        player.fps().unwrap_or(0.0) >= 25.0,
        "expected realtime-ish fps, got {:?}",
        player.fps()
    );
}

#[test]
#[ignore]
fn loops_forever() {
    let file = ensure_video("loop6s.mp4", "1280x720", 30, 3);
    let (_surface, mut player) = play(&file, 30);
    assert!(wait_loaded(&mut player, Duration::from_secs(10)));
    std::thread::sleep(Duration::from_secs(5));

    let ended = player
        .poll()
        .into_iter()
        .any(|event| matches!(event, PlayerEvent::Ended(_)));
    assert!(!ended, "loop-file=inf must not end after one pass");
}

#[test]
#[ignore]
fn broken_file_reports_error_without_panic() {
    let file = temp_dir().join("broken.mp4");
    std::fs::write(&file, b"not a video").expect("write broken file");

    let (_surface, mut player) = play(&file, 30);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut error = None;
    while Instant::now() < deadline {
        for event in player.poll() {
            if let PlayerEvent::Ended(EndReason::Error(detail)) = event {
                error = Some(detail);
            }
        }
        if error.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(error.is_some(), "broken file must report an error event");
}

#[test]
#[ignore]
fn thai_path_loads() {
    let source = ensure_video("thai-src.mp4", "1280x720", 30, 3);
    let dir = temp_dir().join("ทดสอบวอลเปเปอร์");
    std::fs::create_dir_all(&dir).expect("thai dir");
    let target = dir.join("วิดีโอ ไทย.mp4");
    if !target.exists() {
        std::fs::copy(&source, &target).expect("copy");
    }

    let (_surface, mut player) = play(&target, 30);
    assert!(
        wait_loaded(&mut player, Duration::from_secs(10)),
        "Thai file path must load"
    );
}

#[test]
#[ignore]
fn unmuted_per_video_adjustments_start() {
    let file = ensure_video("1080p30.mp4", "1920x1080", 30, 6);
    let surface = WallpaperSurface::create(virtual_screen_rect()).expect("window");
    let player = Player::new(
        surface.hwnd(),
        &file,
        PlayerConfig {
            video: VideoSettings {
                muted: false,
                brightness: 10,
                contrast: 20,
                saturation: 30,
                hue: -15,
                gamma: 15,
                speed: 1.5,
            },
            ..Default::default()
        },
    );
    assert!(player.is_ok(), "unmuted per-video renderer starts: {:?}", player.err());
}
