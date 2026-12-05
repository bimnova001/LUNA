//! Renderer main loop: window, libmpv, re-attach, pause policy, metrics.

use std::time::{Duration, Instant};

use bim_core::monitor::MonitorKey;
use bim_ipc::{Event, MetricsSnapshot, PipeConn, PipeServer, encode, write_frame};

use crate::cli::Args;
use crate::desktop::{AttachState, WallpaperSurface};
use crate::logger::{log, log_path};
use crate::metrics::{VramMeter, rss_bytes};
use crate::monitors::{MonitorRect, MonitorWatcher, virtual_rect};
use crate::mpv::{Player, PlayerConfig};
use crate::policy::{
    PauseAction, PauseMask, PauseReason, SystemSnapshot, decide, mask_snapshot, normalize,
};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FATAL: i32 = 2;
pub const EXIT_NO_MONITORS: i32 = 3;

/// RSS ceiling for a single renderer (design doc §4, revised 2026-12-01 after
/// measuring the real libmpv baseline: 240 MB untuned, ~225 MB tuned).
pub const RSS_BUDGET_BYTES: u64 = 260 * 1024 * 1024;
/// Local VRAM ceiling for a single renderer.
pub const VRAM_BUDGET_BYTES: u64 = 350 * 1024 * 1024;

const METRICS_EVERY: Duration = Duration::from_secs(5);
const ATTACH_CHECK_EVERY: Duration = Duration::from_secs(2);
const MAX_ATTACH_FAILURES: u32 = 3;

pub fn run(args: Args) -> i32 {
    let monitors = MonitorWatcher::new().snapshot();
    if monitors.is_empty() {
        log("error", "no monitors reported by the shell");
        return EXIT_NO_MONITORS;
    }
    log(
        "info",
        &format!(
            "{} monitor(s), file={}, fps_cap={}, fit={:?}",
            monitors.len(),
            args.file.display(),
            args.fps_cap,
            args.fit
        ),
    );

    let rect = args
        .rect
        .map(|(x, y, w, h)| crate::desktop::Rect { x, y, w, h })
        .unwrap_or_else(|| {
            let r = virtual_rect(&monitors);
            crate::desktop::Rect {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            }
        });
    let mut surface = match WallpaperSurface::create(rect) {
        Ok(surface) => surface,
        Err(err) => {
            log("error", &format!("cannot create wallpaper window: {err}"));
            return EXIT_FATAL;
        }
    };

    if surface.ensure_attached(Duration::from_secs(5)) != AttachState::Attached {
        log("warn", "attached in degraded mode; will keep retrying");
    }

    let player_config = PlayerConfig {
        fps_cap: args.fps_cap,
        fit: args.fit,
        muted: args.muted,
    };
    let mut player = match Player::new(surface.hwnd(), &args.file, player_config) {
        Ok(player) => player,
        Err(err) => {
            log("error", &format!("libmpv unavailable: {err}"));
            return EXIT_FATAL;
        }
    };

    let server: Option<PipeServer> = match args.pipe.as_deref().map(PipeServer::bind) {
        None => None,
        Some(Ok(server)) => Some(server),
        Some(Err(err)) => {
            log("warn", &format!("cannot bind metrics pipe: {err}"));
            None
        }
    };
    let mut conn: Option<PipeConn> = None;

    let vram = VramMeter::new();
    if vram.is_none() {
        log("warn", "VRAM meter unavailable; metrics will report 0");
    }

    let pause_event = args.pause_event.as_deref().and_then(|name| {
        let event = crate::pause_event::PauseEvent::open(name);
        if event.is_none() {
            log(
                "warn",
                &format!("cannot open pause event {name}; agent pause disabled"),
            );
        }
        event
    });

    let started = Instant::now();
    let mut last_metrics = Instant::now() - METRICS_EVERY;
    let mut last_attach_check = Instant::now();
    let mut attach_failures = 0u32;
    let mut reasons: Vec<PauseReason> = Vec::new();
    let mut policy_paused = false;
    let mut agent_paused = false;
    let mut paused = false;
    let mut agent_applied = false;
    let mask = PauseMask {
        battery: args.pause_on_battery,
        fullscreen: args.pause_on_fullscreen,
        lock: args.pause_on_lock,
        minimized: args.pause_on_minimized,
        screen_off: args.pause_on_screen_off,
    };
    let agent_managed = pause_event.is_some();

    loop {
        if let Some(limit) = args.duration_secs
            && started.elapsed() >= Duration::from_secs(limit)
        {
            log("info", "duration reached, stopping");
            break;
        }

        for event in player.poll() {
            match event {
                crate::mpv::PlayerEvent::Loaded => log("info", "video loaded"),
                crate::mpv::PlayerEvent::Ended(reason) => {
                    log("error", &format!("playback ended: {reason:?}"));
                    if !matches!(reason, crate::mpv::EndReason::Eof) {
                        player.stop();
                        return EXIT_FATAL;
                    }
                }
                crate::mpv::PlayerEvent::Warning(detail) => {
                    log("warn", &format!("mpv: {detail}"));
                }
            }
        }

        if let Some(event) = &pause_event {
            agent_paused = event.is_paused();
        }

        if args.respect_pause_policy && last_attach_check.elapsed() >= ATTACH_CHECK_EVERY {
            let snapshot = mask_snapshot(system_snapshot(&monitors), &mask);
            let (next, action) = decide(&reasons, &snapshot);
            match normalize(action, agent_managed) {
                PauseAction::Teardown => {
                    log("info", "on battery: tearing down");
                    return EXIT_OK;
                }
                PauseAction::PauseKeepFrame => policy_paused = true,
                PauseAction::Resume => policy_paused = false,
                PauseAction::None => {}
            }
            if next != reasons {
                log("info", &format!("pause reasons: {next:?}"));
            }
            reasons = next;
        }

        let want_pause = policy_paused || agent_paused;
        // Agent-driven transitions keep their own log lines.
        if agent_paused != agent_applied {
            agent_applied = agent_paused;
            log(
                "info",
                if agent_paused { "paused by agent" } else { "resumed by agent" },
            );
        }
        if want_pause != paused {
            player.set_pause(want_pause);
            paused = want_pause;
        }

        if last_attach_check.elapsed() >= ATTACH_CHECK_EVERY {
            last_attach_check = Instant::now();
            if surface.ensure_attached(Duration::from_secs(2)) == AttachState::Attached {
                attach_failures = 0;
            } else {
                attach_failures += 1;
                log(
                    "warn",
                    &format!("re-attach failed ({attach_failures}/{MAX_ATTACH_FAILURES})"),
                );
                if attach_failures >= MAX_ATTACH_FAILURES {
                    log("error", "giving up on this monitor");
                    return EXIT_FATAL;
                }
            }
        }

        if conn.is_none()
            && let Some(server) = &server
        {
            if let Ok(mut accepted) = server.accept(Duration::from_millis(1)) {
                let _ = encode(&Event::Ready { version: env!("CARGO_PKG_VERSION").to_string() }).map(|payload| write_frame(&mut accepted, &payload));
                conn = Some(accepted);
            }
        }

        if last_metrics.elapsed() >= METRICS_EVERY {
            last_metrics = Instant::now();
            let snapshot = MetricsSnapshot {
                rss_bytes: rss_bytes(),
                vram_bytes: vram.as_ref().map(|v| v.usage_bytes()).unwrap_or(0),
                fps: player.fps().unwrap_or(0.0) as f32,
                uptime_secs: started.elapsed().as_secs(),
            };
            log(
                "metrics",
                &format!(
                    "rss_mb={} vram_mb={} fps={:.1} uptime_s={} pos_s={:.2}",
                    snapshot.rss_bytes / (1024 * 1024),
                    snapshot.vram_bytes / (1024 * 1024),
                    snapshot.fps,
                    snapshot.uptime_secs,
                    player.time_pos().unwrap_or(-1.0)
                ),
            );
            let mut closed = false;
            let monitor_label = monitors
                .first()
                .map(|m| m.key.device_name.clone())
                .unwrap_or_else(|| "spanning".to_string());
            let batch = vec![bim_ipc::RendererMetrics {
                monitor: monitor_label,
                snapshot,
            }];
            if let Some(active) = conn.as_mut()
                && encode(&Event::Metrics(batch)).ok().is_some_and(|payload| write_frame(active, &payload).is_err())
            {
                log("warn", "metrics pipe closed");
                closed = true;
            }
            if closed {
                conn = None;
            }
        }

        pump_messages();
        std::thread::sleep(Duration::from_millis(20));
    }

    log("info", &format!("exit ok, log at {}", log_path().display()));
    EXIT_OK
}

fn system_snapshot(monitors: &[MonitorRect]) -> SystemSnapshot {
    let _ = monitors;
    let mut notification_state = notification_state();
    // `SHQueryUserNotificationState` only reports D3D-fullscreen/presentation.
    // Widen "pause on fullscreen": pause when ANOTHER app is active in the
    // foreground (not shell/wallpaper/own-process), regardless of maximized.
    if notification_state != crate::policy::QUNS_RUNNING_D3D_FULL_SCREEN
        && notification_state != crate::policy::QUNS_PRESENTATION_MODE
        && is_foreground_fullscreen()
    {
        notification_state = crate::policy::QUNS_RUNNING_D3D_FULL_SCREEN;
    }
    let screen_off = notification_state == crate::policy::QUNS_NOT_PRESENT || display_off();
    SystemSnapshot {
        notification_state,
        minimized: is_foreground_minimized(),
        screen_off,
        ac_online: ac_online(),
        locked: session_locked(),
        session_connected: true,
    }
}

fn display_off() -> bool {
    DISPLAY_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

/// Set by `WM_POWERBROADCAST` on the wallpaper window.
pub static DISPLAY_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// "/// Pause-on-fullscreen (narrow): a visible, non-minimized foreground app
/// that is NOT shell/wallpaper/own-process AND covers `rcWork` (maximized)
/// or `rcMonitor` (true fullscreen). A small normal windowed app does NOT pause.
fn is_foreground_fullscreen() -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed};
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() { return false; }
    let class = crate::desktop::class_name(hwnd);
    if matches!(class.as_str(), "BimWallpaper" | "WorkerW" | "Progman" | "Shell_TrayWnd" | "Button" | "TextInputHost" | "Windows.UI.Core.CoreWindow" | "") { return false; }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
    if pid == std::process::id() { return false; }
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() { return false; }
        // skip tool/non-activating helper windows (e.g. IME)
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        let tool = (WS_EX_TOOLWINDOW.0 as isize) != 0 && (ex & (WS_EX_TOOLWINDOW.0 as isize)) != 0;
        let noact = (WS_EX_NOACTIVATE.0 as isize) != 0 && (ex & (WS_EX_NOACTIVATE.0 as isize)) != 0;
        if tool || noact { return false; }
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() { return false; }
    let mut ext = rect;
    {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
        let mut e = RECT::default();
        if unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut e as *mut RECT as *mut core::ffi::c_void, std::mem::size_of::<RECT>() as u32) }.is_ok() { ext = e; }
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() { return false; }
    rect_covers(rect, info.monitorInfo.rcWork)
        || rect_covers(rect, info.monitorInfo.rcMonitor)
        || rect_covers(ext, info.monitorInfo.rcWork)
        || rect_covers(ext, info.monitorInfo.rcMonitor)
        || unsafe { IsZoomed(hwnd) }.as_bool()
}

/// Pause-on-minimize: scan top-level windows for any user app that `IsIconic`.
fn is_foreground_minimized() -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsIconic, IsWindowVisible};

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let found = unsafe { &mut *(lparam.0 as *mut bool) };
        if unsafe { IsWindowVisible(hwnd) }.as_bool() && unsafe { IsIconic(hwnd) }.as_bool() {
            let class = crate::desktop::class_name(hwnd);
            if !matches!(
                class.as_str(),
                "BimWallpaper" | "WorkerW" | "Progman" | "Shell_TrayWnd" | "Button" | ""
            ) {
                *found = true;
            }
        }
        TRUE
    }

    let mut found = false;
    let target: *mut bool = &mut found;
    // SAFETY: callback only writes through `lparam`, valid for the call duration.
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(target as isize)); }
    found
}

/// `SHQueryUserNotificationState`; 0 (nothing pauses) when it cannot be read.
fn notification_state() -> u32 {
    use windows::Win32::UI::Shell::SHQueryUserNotificationState;
    // SAFETY: no out-parameters; the windows crate returns the state.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) => state.0 as u32,
        Err(_) => 0,
    }
}

/// A locked session cannot open the input desktop; never stuck paused on error.
fn session_locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, OpenInputDesktop,
    };
    // SAFETY: no attributes; a successful handle is closed immediately.
    match unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_ACCESS_FLAGS(0)) } {
        Ok(desktop) => {
            unsafe { let _ = CloseDesktop(desktop); };
            false
        }
        Err(_) => true,
    }
}

fn ac_online() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    match unsafe { GetSystemPowerStatus(&mut status) } {
        Ok(()) => status.ACLineStatus == 1,
        Err(_) => true,
    }
}

/// Filled in by the monitor watcher; kept for the agent phase.
pub fn monitor_keys(monitors: &[MonitorRect]) -> Vec<MonitorKey> {
    monitors.iter().map(|m| m.key.clone()).collect()
}







fn pump_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
    let mut msg = MSG::default();
    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
}

/// True if `outer` fully covers `inner`.
pub fn rect_covers(outer: windows::Win32::Foundation::RECT, inner: windows::Win32::Foundation::RECT) -> bool {
    outer.left <= inner.left && outer.top <= inner.top && outer.right >= inner.right && outer.bottom >= inner.bottom
}
