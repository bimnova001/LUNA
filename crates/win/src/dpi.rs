//! DPI awareness hardening shared by every BIM binary.

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Make this process per-monitor DPI aware (v2) as early as possible.
///
/// Must be called before creating any window or querying monitor geometry.
/// A DPI-unaware process sees a virtualized screen (e.g. 1536x864 for a
/// 1920x1080 monitor at 125%), which produces a too-small wallpaper rect.
/// Returns `true` if Windows accepted the setting (false if already set or
/// unsupported); harmless either way.
pub fn set_per_monitor_dpi() -> bool {
    // SAFETY: process-wide setting, safe to call once at startup.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }.is_ok()
}
