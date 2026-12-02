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

use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
    THREAD_ERROR_MODE,
};

/// Suppress every Windows error dialog for this process.
///
/// # Safety
/// `SetErrorMode` is a process-wide setting and is safe to call at startup.
pub fn suppress_windows_error_dialogs() {
    let mask = THREAD_ERROR_MODE(
        SEM_FAILCRITICALERRORS.0 | SEM_NOGPFAULTERRORBOX.0 | SEM_NOOPENFILEERRORBOX.0,
    );
    unsafe {
        let _ = SetErrorMode(mask);
    }
}

