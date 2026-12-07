//! End-to-end smoke tests for agent.exe. They spawn the real binary, a real
//! renderer and talk over the real named pipe, so they are `#[ignore]`d.
//!
//! Run with:
//! `cargo build -p bim_renderer && cargo test -p bim_agent --test agent_smoke -- --ignored --test-threads=1`

use bim_core::config_store::{AppConfig, Assignment, ConfigStore};
use bim_core::types::Wallpaper;
use bim_ipc::{AgentStateDto, Event, RendererStateDto, Request};
use bim_win::monitors::MonitorWatcher;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use uuid::Uuid;

const WAIT: Duration = Duration::from_secs(20);

/// Kills the child if the test panics, so a failure never leaves an agent behind.
struct AgentGuard(Option<Child>);

impl AgentGuard {
    fn spawn(config_dir: &Path) -> Self {
        let exe = PathBuf::from(env!("CARGO_BIN_EXE_agent"));
        let renderer = exe.with_file_name("renderer.exe");
        assert!(
            renderer.exists(),
            "build the renderer first: cargo build -p bim_renderer (missing {})",
            renderer.display()
        );
        let child = Command::new(&exe)
            .env("BIM_CONFIG_DIR", config_dir)
            .env("BIM_LOG_DIR", config_dir)
            .env("BIM_RENDERER", &renderer)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn agent");
        AgentGuard(Some(child))
    }

    fn wait_for_exit(&mut self, timeout: Duration) -> Option<i32> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(child) = &mut self.0 {
                if let Ok(Some(status)) = child.try_wait() {
                    return status.code();
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }
}

impl Drop for AgentGuard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn pipe_name() -> String {
    format!("bim-wallpaper-{}", bim_agent::ipc_server::session_id())
}

fn get_state() -> Option<AgentStateDto> {
    match bim_ipc::client::request(&pipe_name(), &Request::GetState, Duration::from_secs(2)) {
        Ok(Event::StateChanged(state)) => Some(state),
        _ => None,
    }
}

/// Wait until the agent answers and report the last state seen.
fn wait_for_state(
    deadline: Instant,
    mut ready: impl FnMut(&AgentStateDto) -> bool,
) -> AgentStateDto {
    let mut last = None;
    while Instant::now() < deadline {
        if let Some(state) = get_state() {
            if ready(&state) {
                return state;
            }
            last = Some(state);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    panic!("agent did not reach the expected state; last = {last:?}");
}

fn test_video() -> PathBuf {
    let dir = std::env::temp_dir().join("bim-mpv-test");
    std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("no test videos in {}: {e}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
        })
        .unwrap_or_else(|| panic!("no .mp4 in {}", dir.display()))
}

fn write_config(dir: &Path, video: &Path) {
    let monitors = MonitorWatcher::new().snapshot();
    let monitor = monitors.first().expect("at least one monitor").key.clone();
    let wallpaper = Wallpaper {
        id: Uuid::new_v4(),
        path: video.to_path_buf(),
        title: "smoke".to_string(),
        duration_ms: Some(1000),
        thumb: dir.join("thumb.jpg"),
        import_hash: "smoke".to_string(),
        crash_count: 0,
        blacklisted: false,
        missing: false,
        video: Default::default(),
    };
    let config = AppConfig {
        assignments: vec![Assignment {
            monitor,
            wallpaper: Some(wallpaper.id),
        }],
        library: vec![wallpaper],
        ..Default::default()
    };
    ConfigStore::new(dir).save(&config).expect("write config");
}

fn pid_running(pid: u32) -> bool {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&output.stdout).contains(&pid.to_string())
}

fn renderer_count() -> usize {
    let output = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq renderer.exe", "/NH"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.to_ascii_lowercase().contains("renderer.exe"))
        .count()
}

fn running_pids(state: &AgentStateDto) -> Vec<u32> {
    state
        .renderers
        .iter()
        .filter(|r| matches!(r.state, RendererStateDto::Running))
        .filter_map(|r| r.pid)
        .collect()
}

#[test]
#[ignore]
fn agent_starts_one_renderer_and_shuts_down_cleanly() {
    let dir = tempfile::TempDir::new().unwrap();
    write_config(dir.path(), &test_video());

    let mut agent = AgentGuard::spawn(dir.path());
    let state = wait_for_state(Instant::now() + WAIT, |state| {
        !running_pids(state).is_empty()
    });
    let pid = running_pids(&state)[0];
    assert!(pid_running(pid), "renderer pid {pid} must exist");

    // Metrics prove the renderer connected back to the agent and is decoding.
    let deadline = Instant::now() + WAIT;
    let mut metrics = Vec::new();
    while Instant::now() < deadline {
        if let Ok(Event::Metrics(batch)) =
            bim_ipc::client::request(&pipe_name(), &Request::GetMetrics, Duration::from_secs(2))
        {
            if !batch.is_empty() {
                metrics = batch;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(
        !metrics.is_empty(),
        "renderer must report metrics to the agent"
    );

    let _ = bim_ipc::client::request(&pipe_name(), &Request::Shutdown, Duration::from_secs(3));
    assert_eq!(agent.wait_for_exit(Duration::from_secs(10)), Some(0));
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !pid_running(pid),
        "renderer {pid} must not survive the agent"
    );
}

#[test]
#[ignore]
fn second_agent_instance_exits_without_doing_anything() {
    let dir = tempfile::TempDir::new().unwrap();

    let mut first = AgentGuard::spawn(dir.path());
    wait_for_state(Instant::now() + WAIT, |_| true);

    let mut second = AgentGuard::spawn(dir.path());
    assert_eq!(
        second.wait_for_exit(Duration::from_secs(5)),
        Some(0),
        "the second agent must exit quietly"
    );
    // The first agent must still be serving.
    assert!(get_state().is_some(), "the first agent must survive");

    let _ = bim_ipc::client::request(&pipe_name(), &Request::Shutdown, Duration::from_secs(3));
    assert_eq!(first.wait_for_exit(Duration::from_secs(10)), Some(0));
}

#[test]
#[ignore]
fn explorer_restart_leaves_exactly_one_renderer_per_monitor() {
    let dir = tempfile::TempDir::new().unwrap();
    write_config(dir.path(), &test_video());

    let mut agent = AgentGuard::spawn(dir.path());
    let state = wait_for_state(Instant::now() + WAIT, |state| {
        !running_pids(state).is_empty()
    });
    let before = running_pids(&state);
    let processes_before = renderer_count();
    assert_eq!(
        processes_before,
        before.len(),
        "one renderer.exe per monitor"
    );

    let _ = Command::new("taskkill")
        .args(["/f", "/im", "explorer.exe"])
        .status();
    std::thread::sleep(Duration::from_secs(2));
    let _ = Command::new("explorer.exe")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    std::thread::sleep(Duration::from_secs(10));

    let after = get_state().expect("agent still answers after an explorer restart");
    assert_eq!(
        running_pids(&after),
        before,
        "renderers must not be restarted or duplicated"
    );
    assert_eq!(
        renderer_count(),
        processes_before,
        "no ghost renderer.exe may appear"
    );
    assert!(
        !after.monitors.is_empty(),
        "monitors must still be enumerated"
    );

    let _ = bim_ipc::client::request(&pipe_name(), &Request::Shutdown, Duration::from_secs(3));
    assert_eq!(agent.wait_for_exit(Duration::from_secs(10)), Some(0));
}

