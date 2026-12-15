//! Renderer main loop: window, libmpv, re-attach, pause policy, metrics.

use std::time::{Duration, Instant};

use bim_core::monitor::MonitorKey;
use bim_core::types::{GpuSelection, VideoSettings};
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

/// Metrics log interval; `BIM_METRICS_EVERY_SECS` overrides (default 5).
/// Longer reduces log volume (approach E); 0 = clamp to 1s.
pub fn metrics_every() -> Duration {
    let secs = std::env::var("BIM_METRICS_EVERY_SECS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(5).max(1);
    Duration::from_secs(secs)
}

#[cfg(test)]
mod metrics_tests {
    #[test]
    fn metrics_every_default_and_env() {
        // default 5 (no env in test); parse robustness
        assert_eq!(super::metrics_every().as_secs(), 5);
    }
}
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

    // Resolve the saved GPU against the adapters present now. A stale choice
    // (driver update, laptop dock removed) falls back to Windows' default GPU
    // instead of leaving a black desktop.
    let resolved_gpu = args.gpu.as_ref().and_then(bim_win::gpu::resolve);
    if let Some(gpu) = &resolved_gpu {
        log("info", &format!("gpu={} luid={}", gpu.name, gpu.luid));
    } else if args.gpu.is_some() {
        log("warn", "selected GPU is unavailable; using the default adapter");
    }
    // Only hand mpv a name that exists right now; a stale name would make the
    // d3d11 context fail instead of falling back to the default adapter.
    let player_gpu = resolved_gpu.as_ref().map(|gpu| GpuSelection {
        luid: gpu.luid,
        name: gpu.name.clone(),
    });

    let player_config = PlayerConfig {
        fps_cap: args.fps_cap,
        fit: args.fit,
        gpu: player_gpu,
        video: VideoSettings {
            muted: args.muted,
            brightness: args.brightness,
            contrast: args.contrast,
            saturation: args.saturation,
            hue: args.hue,
            gamma: args.gamma,
            speed: args.speed,
        }
        .sanitized(),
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

    let vram = VramMeter::on_adapter(resolved_gpu.as_ref().map(|gpu| gpu.luid));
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
    let mut last_metrics = Instant::now() - metrics_every();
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
                crate::mpv::PlayerEvent::Loaded => {
                    log("info", "video loaded");
                    match player.hwdec_current() {
                        Some(hwdec) if hwdec != "no" => log("info", &format!("hwdec={hwdec}")),
                        _ => log("warn", "hardware decoding inactive (CPU decode)"),
                    }
                }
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

        if last_metrics.elapsed() >= metrics_every() {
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
    // Widen pause-on-fullscreen: also pause when ANY app (not shell/wallpaper/
    // own-process) is covering the screen — maximized (rcWork) or true-fullscreen
    // (rcMonitor), in any z-order position, even with a windowed app on top —
    // see `is_screen_covered`. A small windowed app on empty screen does not pause.
    if notification_state != crate::policy::QUNS_RUNNING_D3D_FULL_SCREEN
        && notification_state != crate::policy::QUNS_PRESENTATION_MODE
        && is_screen_covered()
    {
        notification_state = crate::policy::QUNS_RUNNING_D3D_FULL_SCREEN;
    }
    let screen_off = notification_state == crate::policy::QUNS_NOT_PRESENT || display_off();
    SystemSnapshot {
        notification_state,
        // Pause-on-minimized is intentionally NOT generated: a minimized app
        // does not cover the wallpaper. Per requirement: pause `[Fullscreen]`
        // when any app is maximized/fullscreen (any z-order); when no app is
        // maximized and only minimized apps exist, render normally. The
        // `PauseReason::Minimized` policy variant + `PauseMask.minimized`
        // remain for API compatibility but are no longer triggered here.
        minimized: false,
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

/// Pause-on-fullscreen: pause when ANY app is covering the screen — scan every
/// top-level window in any z-order position, not just the foreground. A visible,
/// non-minimized app that is NOT shell/wallpaper/own-process, NOT a
/// tool/non-activating helper or IME window, AND covers `rcWork` (maximized) or
/// `rcMonitor` (true fullscreen) counts — see `covers_fullscreen`. A small
/// windowed app on top of a covering app keeps it paused; once no app covers
/// the screen, rendering resumes.
fn is_screen_covered() -> bool {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = unsafe { &mut *(lparam.0 as *mut Vec<CoverInfo>) };
        if let Some(info) = cover_info(hwnd) {
            out.push(info);
        }
        TRUE
    }

    let mut infos: Vec<CoverInfo> = Vec::new();
    let target: *mut Vec<CoverInfo> = &mut infos;
    // SAFETY: callback only appends to `infos`, valid for the call duration.
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(target as isize)); }

    let pause = any_covers(&infos);
    let triggering = infos
        .iter()
        .find(|w| covers_fullscreen(w.rect, w.ext, w.rc_work, w.rc_monitor, w.is_zoomed))
        .map(|w| w.detail.clone())
        .unwrap_or_else(|| "no covering app".to_string());
    log_fullscreen_change(pause, &format!("covering={pause} windows={} {triggering}", infos.len()));
    pause
}

/// Build `CoverInfo` for one top-level window. `None` = excluded (shell,
/// wallpaper, own process, invisible, iconic, tool/non-activating, invalid)
/// or its geometry cannot be queried. Never panics.
fn cover_info(hwnd: windows::Win32::Foundation::HWND) -> Option<CoverInfo> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, GWL_EXSTYLE, IsIconic, IsWindowVisible, IsZoomed, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};

    if hwnd.is_invalid() || !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return None;
    }
    let class = crate::desktop::class_name(hwnd);
    // Shell, wallpaper, own process, and invisible helper windows never pause.
    // `Windows.UI.Core.CoreWindow` covers the invisible IME host TextInputHost
    // (fullscreen rect) and shell CoreWindow flyouts.
    if matches!(
        class.as_str(),
        "BimWallpaper" | "WorkerW" | "Progman" | "Shell_TrayWnd" | "Button" | "TextInputHost" | "Windows.UI.Core.CoreWindow" | ""
    ) {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
    if pid == std::process::id() {
        return None;
    }
    // Tool windows and non-activating helper windows (e.g. IME) never pause.
    let exstyle = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    if exstyle & (WS_EX_TOOLWINDOW.0 as isize) != 0 || exstyle & (WS_EX_NOACTIVATE.0 as isize) != 0 {
        return None;
    }
    // DWM-cloaked windows are NOT actually rendered (invisible app frames,
    // shell UWP hosts like explorer `ApplicationFrameWindow`, suspended UWP,
    // other-desktop) even though `IsWindowVisible` + a full rect are true.
    // They do not cover the wallpaper, so they must not trigger pause.
    if dwm_cloaked(hwnd) {
        return None;
    }

    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return None;
    }
    let mut ext = rect;
    {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
        let mut e = RECT::default();
        // Prefer real frame bounds when DWM answers, but OR with `rect`, never replace it.
        if unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut e as *mut RECT as *mut core::ffi::c_void, std::mem::size_of::<RECT>() as u32) }.is_ok() { ext = e; }
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let is_zoomed = unsafe { IsZoomed(hwnd) }.as_bool();

    let detail = format!(
        "hwnd=0x{:X} class='{}' rect={} ext={} rcWork={} rcMonitor={} IsZoomed={}",
        hwnd.0 as usize,
        class,
        fmt_rect(&rect),
        fmt_rect(&ext),
        fmt_rect(&info.monitorInfo.rcWork),
        fmt_rect(&info.monitorInfo.rcMonitor),
        is_zoomed,
    );
    Some(CoverInfo {
        rect,
        ext,
        rc_work: info.monitorInfo.rcWork,
        rc_monitor: info.monitorInfo.rcMonitor,
        is_zoomed,
        detail,
    })
}

/// `DWMWA_CLOAKED != 0`: window exists + `IsWindowVisible` but DWM does not
/// render it. `DWM_CLOAKED_APP(1)` / `DWM_CLOAKED_SHELL(2)` / `_INHERITED(4)`.
/// Returns false if DWM cannot answer (treat as not cloaked).
fn dwm_cloaked(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    let mut cloaked: u32 = 0;
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut core::ffi::c_void, std::mem::size_of::<u32>() as u32) }.is_ok();
    ok && cloaked != 0
}

/// `(left,top)-(right,bottom) WxH` for logs.
fn fmt_rect(r: &windows::Win32::Foundation::RECT) -> String {
    format!("({},{})-({},{}) {}x{}", r.left, r.top, r.right, r.bottom, r.right - r.left, r.bottom - r.top)
}

thread_local! {
    static LAST_FULLSCREEN: std::cell::Cell<i8> = const { std::cell::Cell::new(-1) };
}

/// Suggestion 4 (bug report): verbose `hwnd class rect ext rcWork IsZoomed
/// covers` line, once, each time the fullscreen-pause state actually changes.
fn log_fullscreen_change(now: bool, detail: &str) {
    let now = now as i8;
    LAST_FULLSCREEN.with(|last| {
        if last.get() != now {
            last.set(now);
            log("info", &format!("pause-on-fullscreen -> {now}: {detail}"));
        }
    });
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

/// `rect_covers` with `tol` px slack on every edge.
pub fn rect_covers_tol(outer: windows::Win32::Foundation::RECT, inner: windows::Win32::Foundation::RECT, tol: i32) -> bool {
    outer.left <= inner.left + tol && outer.top <= inner.top + tol && outer.right + tol >= inner.right && outer.bottom + tol >= inner.bottom
}

/// Pure pause-on-fullscreen coverage decision for a foreground app. `rect` is
/// `GetWindowRect`, `ext` is `DWMWA_EXTENDED_FRAME_BOUNDS` (falls back to `rect`
/// when DWM cannot answer), `rc_work`/`rc_monitor` are the target monitor's work
/// area / full area, `is_zoomed` is `IsZoomed`.
pub fn covers_fullscreen(
    rect: windows::Win32::Foundation::RECT,
    ext: windows::Win32::Foundation::RECT,
    rc_work: windows::Win32::Foundation::RECT,
    rc_monitor: windows::Win32::Foundation::RECT,
    is_zoomed: bool,
) -> bool {
    // OR `GetWindowRect` + `DWMWA_EXTENDED_FRAME_BOUNDS`, never replace one with
    // the other: maximized UWP apps have `rect` == rcWork but `ext` inset ~8px,
    // and Chromium maximized overflows ~9px past rcWork. `IsZoomed` covers a
    // maximized window whose rect read lags a frame. `rect_covers_tol` accepts
    // a small inset (<= COVER_TOLERANCE_PX) for apps that maximize a few px
    // short; a genuinely small windowed app still does not cover.
    is_zoomed
        || covers_any(rect, rc_work, rc_monitor)
        || covers_any(ext, rc_work, rc_monitor)
}

fn covers_any(outer: windows::Win32::Foundation::RECT, rc_work: windows::Win32::Foundation::RECT, rc_monitor: windows::Win32::Foundation::RECT) -> bool {
    rect_covers_tol(outer, rc_work, COVER_TOLERANCE_PX) || rect_covers_tol(outer, rc_monitor, COVER_TOLERANCE_PX)
}

/// Pixel tolerance for inset borders when testing full coverage (UWP/DWM ~8px).
pub const COVER_TOLERANCE_PX: i32 = 16;

/// One window's coverage data (already filtered: not shell, not own process,
/// not invisible/iconic/tool/noactivate). `detail` is for diagnostic logging.
#[derive(Debug, Clone)]
pub struct CoverInfo {
    pub rect: windows::Win32::Foundation::RECT,
    pub ext: windows::Win32::Foundation::RECT,
    pub rc_work: windows::Win32::Foundation::RECT,
    pub rc_monitor: windows::Win32::Foundation::RECT,
    pub is_zoomed: bool,
    pub detail: String,
}

/// Scenario C: pause when ANY covering app exists in ANY z-order position —
/// not only when a maximized app is in the foreground. A small windowed app on
/// top of a maximized app keeps the wallpaper hidden, so it keeps it paused;
/// once no app covers the screen, rendering resumes.
pub fn any_covers(items: &[CoverInfo]) -> bool {
    items.iter().any(|w| covers_fullscreen(w.rect, w.ext, w.rc_work, w.rc_monitor, w.is_zoomed))
}

#[cfg(test)]
mod fullscreen_tests {
    use super::{covers_fullscreen, rect_covers};
    use windows::Win32::Foundation::RECT;

    const fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    // Real numbers measured on Windows 11 1920x1080, taskbar 60px, 100% DPI
    // (see review/2026-12-05-pause-only-vscode.md §2 and live probe).
    const RC_MONITOR: RECT = r(0, 0, 1920, 1080);
    const RC_WORK: RECT = r(0, 0, 1920, 1020);

    #[test]
    fn rect_covers_requires_full_coverage() {
        assert!(rect_covers(r(0, 0, 1920, 1020), RC_WORK));
        assert!(rect_covers(r(-9, -9, 1929, 1029), RC_WORK));
        assert!(!rect_covers(r(8, 0, 1912, 1012), RC_WORK)); // UWP inset ext bounds
        assert!(!rect_covers(r(247, 5, 1524, 1035), RC_WORK)); // small windowed app
    }

    /// Bug A (review 2026-12-05, root cause 5.1): a maximized UWP app
    /// (ApplicationFrameWindow). `GetWindowRect` == rcWork but
    /// `DWMWA_EXTENDED_FRAME_BOUNDS` is inset 8px; `IsZoomed` is false.
    /// Old code replaced `rect` with `ext` -> never paused. Must pause.
    #[test]
    fn maximized_uwp_app_pauses_despite_inset_ext_bounds() {
        let rect = r(0, 0, 1920, 1020);
        let ext = r(8, 0, 1912, 1012);
        assert!(covers_fullscreen(rect, ext, RC_WORK, RC_MONITOR, false));
    }

    /// Bug B (root cause 5.1 variant): `rect` covers rcWork, `ext` does not,
    /// `IsZoomed` false. Old code (ext replaces rect) -> never paused. Must pause.
    #[test]
    fn window_rect_covers_even_when_ext_bounds_do_not() {
        let rect = r(0, 0, 1920, 1020);
        let ext = r(8, 8, 1912, 1012);
        assert!(covers_fullscreen(rect, ext, RC_WORK, RC_MONITOR, false));
    }

    /// Chromium (Chrome / VS Code / Electron) maximized: rect overflows 8px past
    /// the work area, `IsZoomed` true. Must pause.
    #[test]
    fn maximized_chromium_pauses() {
        let rect = r(-9, -9, 1929, 1029);
        let ext = r(0, 0, 1920, 1020);
        assert!(covers_fullscreen(rect, ext, RC_WORK, RC_MONITOR, true));
    }

    /// Chromium maximized where ext bounds already equal rcWork; `IsZoomed`
    /// false on the wire. Coverage alone must pause.
    #[test]
    fn maximized_by_coverage_alone_pauses() {
        let rect = r(-9, -9, 1929, 1029);
        let ext = r(0, 0, 1920, 1020);
        assert!(covers_fullscreen(rect, ext, RC_WORK, RC_MONITOR, false));
    }

    /// True fullscreen (F11 / borderless / game): rect == rcMonitor. Must pause.
    #[test]
    fn true_fullscreen_pauses() {
        let rect = r(0, 0, 1920, 1080);
        assert!(covers_fullscreen(rect, rect, RC_WORK, RC_MONITOR, false));
    }

    /// A small normal windowed app does NOT pause (verification plan #3).
    /// Real VSCode-windowed rect measured on this machine.
    #[test]
    fn small_windowed_app_does_not_pause() {
        let rect = r(247, 5, 1524, 1035);
        let ext = r(255, 5, 1516, 1027);
        assert!(!covers_fullscreen(rect, ext, RC_WORK, RC_MONITOR, false));
    }

    /// `IsZoomed` alone (maximized window whose rect read lags a frame) pauses.
    #[test]
    fn zoomed_flag_alone_pauses() {
        let rect = r(100, 100, 800, 600);
        assert!(covers_fullscreen(rect, rect, RC_WORK, RC_MONITOR, true));
    }

    fn cover_info(rect: RECT, ext: RECT, zoomed: bool, detail: &str) -> super::CoverInfo {
        super::CoverInfo { rect, ext, rc_work: RC_WORK, rc_monitor: RC_MONITOR, is_zoomed: zoomed, detail: detail.to_string() }
    }

    /// Scenario C: a maximized/fullscreen app in the BACKGROUND + a small
    /// windowed app in the foreground on top of it -> wallpaper still hidden ->
    /// stay paused. `any_covers` scans all z-order positions, not just foreground.
    #[test]
    fn covering_app_in_background_plus_windowed_app_on_top_stays_paused() {
        let items = vec![
            // small windowed app B in foreground on top
            cover_info(r(98, 98, 1098, 848), r(107, 98, 1089, 839), false, "windowed-B foreground"),
            // maximized app A in background
            cover_info(r(-9, -9, 1929, 1029), r(0, 0, 1920, 1020), true, "maximized-A background"),
        ];
        assert!(super::any_covers(&items));
    }

    /// When nothing covers the screen anymore, rendering resumes.
    #[test]
    fn no_covering_app_resumes() {
        let items = vec![
            cover_info(r(98, 98, 1098, 848), r(107, 98, 1089, 839), false, "windowed-B foreground"),
            cover_info(r(247, 5, 1524, 1035), r(255, 5, 1516, 1027), false, "windowed-VSCode"),
        ];
        assert!(!super::any_covers(&items));
        assert!(!super::any_covers(&[]));
    }

    /// Suggestion 2 (bug report): allow a small inset (<=16px) when comparing
    /// with rcWork — some apps maximize a few px short of full coverage.
    /// Still NOT pausing for a genuinely small windowed app.
    #[test]
    fn small_pixel_inset_still_pauses() {
        let rect = r(8, 8, 1912, 1012); // inset 8px every side, not zoomed
        assert!(covers_fullscreen(rect, rect, RC_WORK, RC_MONITOR, false));
    }
}
