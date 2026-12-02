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
use crate::policy::{PauseAction, PauseReason, SystemSnapshot, decide};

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

    let rect = virtual_rect(&monitors);
    let mut surface = match WallpaperSurface::create(crate::desktop::Rect {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
    }) {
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

    let started = Instant::now();
    let mut last_metrics = Instant::now() - METRICS_EVERY;
    let mut last_attach_check = Instant::now();
    let mut attach_failures = 0u32;
    let mut reasons: Vec<PauseReason> = Vec::new();
    let mut paused = false;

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

        if args.respect_pause_policy && last_attach_check.elapsed() >= ATTACH_CHECK_EVERY {
            let snapshot = system_snapshot(&monitors);
            let (next, action) = decide(&reasons, &snapshot);
            match action {
                PauseAction::PauseKeepFrame => {
                    player.set_pause(true);
                    paused = true;
                    log("info", &format!("paused: {next:?}"));
                }
                PauseAction::Teardown => {
                    log("info", "on battery: tearing down");
                    return EXIT_OK;
                }
                PauseAction::Resume if paused => {
                    player.set_pause(false);
                    paused = false;
                    log("info", "resumed");
                }
                PauseAction::Resume => {
                    if paused {
                        player.set_pause(false);
                        paused = false;
                    }
                }
                PauseAction::None => {}
            }
            reasons = next;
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
                let _ = write_frame(&mut accepted, &encode(&Event::Ready { version: env!("CARGO_PKG_VERSION").to_string() }));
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
                    "rss_mb={} vram_mb={} fps={:.1} uptime_s={}",
                    snapshot.rss_bytes / (1024 * 1024),
                    snapshot.vram_bytes / (1024 * 1024),
                    snapshot.fps,
                    snapshot.uptime_secs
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
                && write_frame(active, &encode(&Event::Metrics(batch))).is_err()
            {
                log("warn", "metrics pipe closed");
                closed = true;
            }
            if closed {
                conn = None;
            }
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    log("info", &format!("exit ok, log at {}", log_path().display()));
    EXIT_OK
}

fn system_snapshot(monitors: &[MonitorRect]) -> SystemSnapshot {
    let _ = monitors;
    SystemSnapshot {
        notification_state: 0,
        ac_online: ac_online(),
        locked: false,
        session_connected: true,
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

