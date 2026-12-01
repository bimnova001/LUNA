//! testkit ต้องปลอมตัวเป็น renderer ได้: นอนตามเวลาที่สั่ง, ออกด้วย exit code ที่กำหนด,
//! หรือค้างอยู่จนถูกฆ่า — supervisor/keeper ใช้ modes เหล่านี้ในเทสต์

use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn sleep_exits_with_requested_code() {
    let started = Instant::now();
    let status = Command::new(env!("CARGO_BIN_EXE_testkit"))
        .args(["sleep", "200", "--exit", "7"])
        .status()
        .expect("run testkit");
    assert_eq!(status.code(), Some(7));
    assert!(started.elapsed() >= Duration::from_millis(150));
}

#[test]
fn hang_does_not_exit_by_itself() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_testkit"))
        .arg("hang")
        .spawn()
        .expect("spawn testkit");
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "hang must still run"
    );
    let _ = child.kill();
    let _ = child.wait();
}
