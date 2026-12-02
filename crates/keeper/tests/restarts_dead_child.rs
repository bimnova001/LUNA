//! Needs a real Windows session. Build the fake agent first:
//! `cargo build -p bim_testkit`.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

fn testkit() -> PathBuf {
    let exe = std::env::current_exe().expect("current exe");
    let mut dir = exe.parent().expect("exe dir");
    for _ in 0..8 {
        let candidate = dir.join("testkit.exe");
        if candidate.is_file() {
            return candidate;
        }
        dir = dir.parent().expect("target dir");
    }
    panic!("testkit.exe missing; run `cargo build -p bim_testkit` first");
}

#[test]
#[ignore]
fn keeper_respawns_the_watched_child_once() {
    let dir = tempfile::TempDir::new().expect("temp");
    let log = dir.path().join("keeper.log");

    // Dies after 300 ms with exit code 3.
    let mut victim = Command::new(testkit())
        .args(["sleep", "300", "--exit", "3"])
        .spawn()
        .expect("spawn victim");
    let pid = victim.id();

    let keeper = Command::new(env!("CARGO_BIN_EXE_keeper"))
        .args([
            "--pid",
            &pid.to_string(),
            "--exe",
            testkit().to_str().expect("utf8 path"),
            "--args",
            "sleep 500 --exit 0",
        ])
        .env("BIM_LOG_DIR", dir.path())
        .spawn()
        .expect("spawn keeper");

    let status = keeper.wait_with_output().expect("wait keeper");
    assert_eq!(status.status.code(), Some(0), "keeper exits 0 after a restart");

    let text = std::fs::read_to_string(&log).expect("keeper log must exist");
    assert!(
        text.lines().any(|line| line.starts_with("watched pid=")),
        "keeper must log what it watches:\n{text}"
    );
    assert!(
        text.lines().any(|line| line.starts_with("exited pid=")),
        "keeper must log the exit it saw:\n{text}"
    );
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with("restarted pid="))
            .count(),
        1,
        "keeper must restart exactly once; log was:\n{text}"
    );

    // Let the victim be reaped so no test child survives the run.
    let _ = victim.wait();
    std::thread::sleep(Duration::from_millis(600));
}
