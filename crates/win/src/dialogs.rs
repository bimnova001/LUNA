//! Win32 hardening shared by every BIM binary.

use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
    THREAD_ERROR_MODE,
};

/// Suppress every Windows error dialog for this process (no dialogs, ever).
///
/// # Safety
/// `SetErrorMode` is a process-wide setting and safe to call once at startup.
pub fn suppress_error_dialogs() {
    let mask = THREAD_ERROR_MODE(
        SEM_FAILCRITICALERRORS.0 | SEM_NOGPFAULTERRORBOX.0 | SEM_NOOPENFILEERRORBOX.0,
    );
    unsafe {
        let _ = SetErrorMode(mask);
    }
    // Windows hang detection ("not responding" / end process) must not appear.
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::DisableProcessWindowsGhosting();
    }
}
