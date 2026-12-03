//! Needs a real Windows session. Build the fake renderer first:
//! `cargo build -p bim_testkit` (or run the whole workspace test suite).

use bim_agent::job::create_kill_job;
use bim_agent::spawn::{SpawnRequest, spawn_renderer};
use std::path::PathBuf;
use std::time::{Duration, Instant};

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
fn closing_the_job_kills_the_child() {
    let job = create_kill_job().expect("job object");
    let request = SpawnRequest {
        exe: testkit(),
        args: vec!["hang".to_string()],
    };
    let mut child = spawn_renderer(&job, &request, "job-test").expect("spawn");
    assert!(child.is_alive(), "fake renderer must be running");
    assert_ne!(child.pid, 0);

    drop(job);

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !child.is_alive() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!child.is_alive(), "child must die with the job object");
}

#[test]
#[ignore]
fn pause_event_is_passed_to_the_child() {
    let job = create_kill_job().expect("job object");
    let request = SpawnRequest {
        exe: testkit(),
        args: vec!["sleep".to_string(), "300".to_string()],
    };
    let mut child = spawn_renderer(&job, &request, "pause-test").expect("spawn");

    // The named event must be openable by another process, which is exactly how
    // the renderer finds it.
    let opened = bim_agent::spawn::open_pause_event("pause-test");
    assert!(opened, "renderer must be able to open Local\\bim-pause-pause-test");

    child.set_paused(true);
    child.set_paused(false);
    assert!(
        child.is_alive(),
        "a child spawned with --pause-event must stay alive across pausing"
    );
    let _ = child.process.kill();
    let _ = child.process.wait();
}
