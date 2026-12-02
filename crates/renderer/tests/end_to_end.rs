//! Runs the real `renderer.exe` and checks the memory gate from the design doc.

use bim_ipc::{Event, MetricsSnapshot, PipeClient, read_frame, decode};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RSS_BUDGET_BYTES: u64 = 260 * 1024 * 1024;
const VRAM_BUDGET_BYTES: u64 = 350 * 1024 * 1024;

fn ensure_video() -> PathBuf {
    let dir = std::env::temp_dir().join("bim-mpv-test");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("e2e1080p30.mp4");
    if path.exists() {
        return path;
    }
    let status = Command::new("ffmpeg")
        .args([
            "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30", "-t", "20", "-c:v",
            "libx264", "-pix_fmt", "yuv420p", "-loglevel", "error",
        ])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed");
    path
}

#[test]
#[ignore]
fn renderer_stays_inside_the_memory_budget() {
    let file = ensure_video();
    let pipe_name = format!("bim-e2e-{}", std::process::id());

    let mut child = Command::new(env!("CARGO_BIN_EXE_renderer"))
        .arg("--file")
        .arg(&file)
        .args(["--duration", "25", "--pipe", &pipe_name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn renderer");

    let mut conn = PipeClient::connect(&pipe_name, Duration::from_secs(20)).expect("connect pipe");
    let mut ready = false;
    let mut worst: Option<MetricsSnapshot> = None;
    let deadline = Instant::now() + Duration::from_secs(30);

    while Instant::now() < deadline {
        let event: Event = match read_frame(&mut conn).and_then(|bytes| {
            decode(&bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }) {
            Ok(event) => event,
            Err(_) => break,
        };
        match event {
            Event::Ready { .. } => ready = true,
            Event::Metrics(batch) => {
                let Some(snapshot) = batch.into_iter().next().map(|m| m.snapshot) else {
                    continue;
                };
                let worse = worst
                    .as_ref()
                    .map(|w| snapshot.rss_bytes > w.rss_bytes)
                    .unwrap_or(true);
                if worse {
                    worst = Some(snapshot);
                }
            }
            Event::Error { detail } => panic!("renderer reported error: {detail}"),
            _ => {}
        }
    }

    let status = child.wait().expect("wait renderer");
    let worst = worst.expect("at least one metrics sample");

    assert!(ready, "renderer must announce Ready");
    assert_eq!(status.code(), Some(0), "renderer must exit cleanly");
    assert!(
        worst.rss_bytes < RSS_BUDGET_BYTES,
        "RSS {} MB exceeds 260 MB budget",
        worst.rss_bytes / (1024 * 1024)
    );
    assert!(
        worst.vram_bytes < VRAM_BUDGET_BYTES,
        "VRAM {} MB exceeds 350 MB budget",
        worst.vram_bytes / (1024 * 1024)
    );
    assert!(worst.fps > 20.0, "fps {:.1} too low for a 30 fps cap", worst.fps);
}

