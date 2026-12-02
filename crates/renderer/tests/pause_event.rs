//! Real renderer + named pause event: playback must freeze and resume.

use bim_ipc::{Event, PipeClient, decode, read_frame};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent};
use windows::core::PCWSTR;

fn ensure_video() -> PathBuf {
    let dir = std::env::temp_dir().join("bim-mpv-test");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("pause1080p30.mp4");
    if path.exists() {
        return path;
    }
    let status = Command::new("ffmpeg")
        .args([
            "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30", "-t", "40", "-c:v",
            "libx264", "-pix_fmt", "yuv420p", "-loglevel", "error",
        ])
        .arg(&path)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed");
    path
}

fn positions(log: &str) -> Vec<f64> {
    log.lines()
        .filter(|line| line.contains(" metrics "))
        .filter_map(|line| {
            line.split_whitespace()
                .find_map(|token| token.strip_prefix("pos_s="))
                .and_then(|value| value.parse::<f64>().ok())
        })
        .collect()
}

#[test]
#[ignore]
fn pause_event_freezes_and_resumes_playback() {
    let video = ensure_video();
    let pipe_name = format!("bim-pause-e2e-{}", std::process::id());
    let event_name = format!(r"Local\bim-pause-e2e-{}", std::process::id());

    let wide: Vec<u16> = event_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // Created before the renderer starts, exactly like the agent does.
    let event = unsafe { CreateEventW(None, true, false, PCWSTR(wide.as_ptr())) }.expect("event");

    let log_path = bim_renderer::logger::log_path();
    std::fs::create_dir_all(log_path.parent().unwrap()).expect("log dir");
    std::fs::write(&log_path, b"").expect("truncate log");

    let mut child = Command::new(env!("CARGO_BIN_EXE_renderer"))
        .arg("--file")
        .arg(&video)
        .args(["--duration", "26", "--pipe", &pipe_name, "--rect", "0,0,1280,720", "--pause-event"])
        .arg(&event_name)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn renderer");

    let mut conn = PipeClient::connect(&pipe_name, Duration::from_secs(20)).expect("connect");
    let ready = match read_frame(&mut conn).and_then(|bytes| {
        decode(&bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }) {
        Ok(Event::Ready { .. }) => true,
        other => panic!("expected Ready, got {other:?}"),
    };

    // Metrics land every 5 s. Pause between the first and second sample, resume
    // after two frozen samples, then check that playback advanced again.
    std::thread::sleep(Duration::from_secs(6));
    unsafe { SetEvent(event).expect("set") };
    std::thread::sleep(Duration::from_secs(11));
    unsafe { ResetEvent(event).expect("reset") };
    std::thread::sleep(Duration::from_secs(6));

    let status = child.wait().expect("wait renderer");
    let log = std::fs::read_to_string(&log_path).expect("read log");

    assert!(ready, "renderer must announce Ready");
    assert_eq!(status.code(), Some(0), "renderer must exit cleanly");

    let pause_at = log.find("paused by agent").expect("pause must be logged");
    let resume_at = log.find("resumed by agent").expect("resume must be logged");
    let frozen: Vec<f64> = positions(&log[pause_at..resume_at]);
    assert!(
        frozen.len() >= 2,
        "need two samples while paused, got {frozen:?}\n{log}"
    );
    let first = frozen[0];
    assert!(
        frozen.iter().all(|pos| (pos - first).abs() < 0.01),
        "position must not move while paused: {frozen:?}"
    );

    let after: Vec<f64> = positions(&log[resume_at..]);
    assert!(!after.is_empty(), "no metrics after resume\n{log}");
    assert!(
        after.iter().any(|pos| *pos > first + 0.5),
        "playback must continue after resume: paused at {first}, after {after:?}"
    );

    unsafe { let _ = CloseHandle(event); };
}


