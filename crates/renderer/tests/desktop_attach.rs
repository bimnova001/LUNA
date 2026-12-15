//! Requires an interactive desktop session: `cargo test -p bim_renderer -- --ignored`

use bim_renderer::desktop::{AttachState, Rect, WallpaperSurface, virtual_screen_rect};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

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
fn window_keeps_its_monitor_rect_after_attach() {
    bim_win::dpi::set_per_monitor_dpi();
    let full = virtual_screen_rect();
    // A sub-rect of the desktop, like one renderer on one monitor.
    let rect = Rect {
        x: full.x,
        y: full.y,
        w: (full.w / 2).max(64),
        h: (full.h / 2).max(64),
    };
    let mut surface = WallpaperSurface::create(rect).expect("create window");
    assert_eq!(
        surface.ensure_attached(Duration::from_secs(3)),
        AttachState::Attached
    );

    let mut got = RECT::default();
    unsafe { GetWindowRect(surface.hwnd(), &mut got) }.expect("GetWindowRect");
    assert_eq!(got.left, rect.x, "window x must stay on its monitor");
    assert_eq!(got.top, rect.y, "window y must stay on its monitor");
    assert_eq!(got.right - got.left, rect.w, "window must not widen to the whole desktop");
    assert_eq!(got.bottom - got.top, rect.h, "window must not grow to the whole desktop");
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
