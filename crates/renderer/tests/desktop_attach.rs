//! Requires an interactive desktop session: `cargo test -p bim_renderer -- --ignored`

use bim_renderer::desktop::{AttachState, WallpaperSurface, virtual_screen_rect};
use std::time::{Duration, Instant};

#[test]
#[ignore]
fn attaches_under_workerw() {
    let mut surface = WallpaperSurface::create(virtual_screen_rect()).expect("create window");

    assert_eq!(
        surface.ensure_attached(Duration::from_secs(3)),
        AttachState::Attached,
        "wallpaper window must attach to the shell"
    );
}

#[test]
#[ignore]
fn window_survives_explorer_restart() {
    let mut surface = WallpaperSurface::create(virtual_screen_rect()).expect("create window");
    assert_eq!(
        surface.ensure_attached(Duration::from_secs(3)),
        AttachState::Attached
    );

    // Killing the shell destroys the WorkerW our window is parented to.
    std::process::Command::new("taskkill")
        .args(["/f", "/im", "explorer.exe"])
        .status()
        .expect("taskkill explorer");
    std::thread::sleep(Duration::from_secs(1));
    let _ = std::process::Command::new("explorer.exe")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut recovered = false;
    while Instant::now() < deadline {
        if surface.ensure_attached(Duration::from_secs(2)) == AttachState::Attached {
            recovered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    assert!(recovered, "wallpaper did not re-attach after explorer restart");
}
