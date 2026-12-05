//! Wallpaper renderer process: WorkerW attachment + D3D11 + libmpv.

pub mod app;
pub mod cli;
pub mod desktop;
pub mod gpu;
pub mod logger;
pub mod metrics;
pub mod monitors;
pub mod mpv;
pub mod pause_event;
pub mod policy;

/// Suppress every Windows error dialog + hang detection for this process.
///
/// Uses the shared `bim_win` implementation, which also calls
/// `DisableProcessWindowsGhosting()` so no "not responding" dialog can appear.
pub fn suppress_windows_error_dialogs() {
    bim_win::dialogs::suppress_error_dialogs();
}

