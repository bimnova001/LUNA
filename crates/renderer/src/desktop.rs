//! Desktop wallpaper window: WorkerW attachment, bottom-most fallback, re-attach.
//!
//! The shell (`WorkerW`) is destroyed whenever Explorer restarts, which destroys
//! every child window we parented into it. `WallpaperSurface` therefore owns the
//! window lifecycle: it recreates and re-attaches instead of assuming its HWND
//! stays valid.

use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDNEXT, GetClassNameW, GetParent, GetSystemMetrics,
    GetTopWindow, GetWindow, GetWindowLongPtrW, IsWindow, RegisterClassW, SMTO_NORMAL,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageTimeoutW, SetParent, SetWindowLongPtrW,
    SetWindowPos, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_VISIBLE, HWND_BOTTOM,
};
use windows::Win32::Graphics::Gdi::MapWindowPoints;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::w;

const WM_SPAWN_WORKERW: u32 = 0x052C;

unsafe extern "system" fn wallpaper_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // Display/monitor power state -> pause-on-screen-off.
    const WM_POWERBROADCAST: u32 = 0x0218;
    const PBT_POWERSETTINGCHANGE: usize = 0x8013;
    if msg == WM_POWERBROADCAST && wparam.0 == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
        use windows::Win32::System::Power::POWERBROADCAST_SETTING;
        use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
        // SAFETY: lparam for PBT_POWERSETTINGCHANGE points to POWERBROADCAST_SETTING.
        let s = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
        if s.PowerSetting == GUID_CONSOLE_DISPLAY_STATE {
            // 0 = display off, 1 = on, 2 = dimmed.
            let off = s.Data.first().copied().unwrap_or(1) == 0;
            crate::app::DISPLAY_OFF.store(off, std::sync::atomic::Ordering::Relaxed);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachOutcome {
    /// Parented under the shell's `WorkerW` (real wallpaper behaviour).
    Parented(HWND),
    /// Shell unavailable: the window stays bottom-most with no parent.
    BottomMost,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachState {
    Attached,
    Lost,
}

/// The whole virtual desktop, including monitors with negative coordinates.
pub fn virtual_screen_rect() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// Create the window that will host the wallpaper.
pub fn create_wallpaper_window(rect: Rect) -> windows::core::Result<HWND> {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wallpaper_proc),
            hInstance: instance.into(),
            lpszClassName: w!("BimWallpaper"),
            ..Default::default()
        };
        RegisterClassW(&class);
    });

    let result = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("BimWallpaper"),
            w!("BIM Wallpaper"),
            WS_POPUP | WS_VISIBLE,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            None,
            None,
            None,
            None,
        )
    };
    // Notify us on display/monitor power changes (screen off/on) -> pause.
    if let Ok(hwnd) = result {
        use windows::Win32::System::Power::RegisterPowerSettingNotification;
        use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
        use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE;
        unsafe {
            let _ = RegisterPowerSettingNotification(
            windows::Win32::Foundation::HANDLE(hwnd.0),
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        }
    }
    result
}

pub fn destroy_window(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Find the safe wallpaper parent, anchored to `SHELLDLL_DefView` (the icons).
///
/// On Windows 11 `FindWindowW("Progman", ..)` can fail while `EnumWindows`-style
/// scanning still sees `Progman`, and `SHELLDLL_DefView` may live under
/// `Progman`. We resolve `Progman` robustly, send `WM_SPAWN_WORKERW`, and pick
/// the canonical wallpaper `WorkerW` *below* the icons — never a WorkerW above.
pub fn find_workerw(timeout: Duration) -> Option<HWND> {
    let progman = find_progman();
    if let Some(p) = progman {
        unsafe {
            let _ = SendMessageTimeoutW(
                p,
                WM_SPAWN_WORKERW,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                200,
                None,
            );
        }
    }

    let started = Instant::now();
    loop {
        if let Some(target) = wallpaper_parent_now(progman) {
            return Some(target);
        }
        if started.elapsed() >= timeout {
            // Fall back to Progman if it hosts the icons; never a random WorkerW.
            return progman.filter(|p| {
                unsafe { FindWindowExW(Some(*p), None, w!("SHELLDLL_DefView"), None) }.is_ok()
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Resolve `Progman` robustly: `FindWindowW` first, then scan top-level windows.
fn find_progman() -> Option<HWND> {
    if let Ok(p) = unsafe { FindWindowW(w!("Progman"), None) }
        && !p.is_invalid()
    {
        return Some(p);
    }
    shell_snapshot().into_iter().find(|(s, _)| s.class == "Progman").map(|(_, h)| h)
}

fn wallpaper_parent_now(progman: Option<HWND>) -> Option<HWND> {
    // Canonical Windows wallpaper layer: a `WorkerW` sibling of `SHELLDLL_DefView`
    // sitting *below* the (opaque) DefView, so we paint behind icons, not under
    // the desktop background. NOT Progman-bottom (that hides us under DefView).
    if let Some(worker) = sibling_wallpaper_workerw(progman) {
        return Some(worker);
    }
    let snapshot = shell_snapshot();
    let flat: Vec<ShellSnap> = snapshot.iter().map(|(s, _)| s.clone()).collect();
    match choose_wallpaper_parent(&flat)? {
        ParentPick::Progman => progman
            .or_else(|| snapshot.iter().find(|(s, _)| s.class == "Progman").map(|(_, h)| *h)),
        ParentPick::WorkerW(i) => snapshot.get(i).map(|(_, h)| *h),
    }
}

/// Find the canonical wallpaper-layer `WorkerW`: a sibling of `SHELLDLL_DefView`
/// located directly below it in z-order. `SHELLDLL_DefView` is usually a child
/// of `Progman`; its sibling `WorkerW` is the wallpaper layer.
fn sibling_wallpaper_workerw(progman: Option<HWND>) -> Option<HWND> {
    let progman = progman.or_else(find_progman)?;
    if let Ok(defview) = unsafe { FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) }
    {
        // WorkerW sibling after DefView within Progman...
        if let Ok(w) = unsafe { FindWindowExW(Some(progman), Some(defview), w!("WorkerW"), None) } {
            return Some(w);
        }
        // ...or any WorkerW after DefView anywhere.
        if let Ok(w) = unsafe { FindWindowExW(None, Some(defview), w!("WorkerW"), None) } {
            return Some(w);
        }
    }
    None
}

/// Enumerate top-level windows top-to-bottom, building a handle-free snapshot.
fn shell_snapshot() -> Vec<(ShellSnap, HWND)> {
    let mut out = Vec::new();
    let mut current = match unsafe { GetTopWindow(None) } {
        Ok(h) => h,
        Err(_) => return out,
    };
    let mut z: u32 = 0;
    loop {
        let class = class_name(current);
        let has_def_view =
            unsafe { FindWindowExW(Some(current), None, w!("SHELLDLL_DefView"), None) }.is_ok();
        out.push((ShellSnap { class, has_def_view, z }, current));
        match unsafe { GetWindow(current, GW_HWNDNEXT) } {
            Ok(next) => current = next,
            Err(_) => break,
        }
        z += 1;
        if z > 8192 {
            break; // safety bound
        }
    }
    out
}

/// Parent the window under WorkerW, or keep it bottom-most if the shell refuses.
///
/// Defaults to the whole virtual desktop. Renderers bound to one monitor must
/// use [`attach_at`] so the window stays inside that monitor instead of
/// covering every screen.
pub fn attach(hwnd: HWND, timeout: Duration) -> AttachOutcome {
    attach_at(hwnd, virtual_screen_rect(), timeout)
}

/// Parent the window under WorkerW and size it to `rect`.
pub fn attach_at(hwnd: HWND, rect: Rect, timeout: Duration) -> AttachOutcome {
    let parent_result = match find_workerw(timeout) {
        Some(worker) => unsafe { SetParent(hwnd, Some(worker)) },
        None => {
            return match fallback_bottom_most(hwnd, rect) {
                Ok(()) => AttachOutcome::BottomMost,
                Err(err) => AttachOutcome::Failed(format!("no WorkerW and fallback failed: {err}")),
            };
        }
    };

    match parent_result {
        Ok(_) => {
            // A parented popup draws relative to the shell; make it a real child
            // so it is clipped to the desktop and painted below the icons.
            unsafe {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let _ = SetWindowLongPtrW(
                    hwnd,
                    GWL_STYLE,
                    (style | WS_CHILD.0 as isize) & !(WS_POPUP.0 as isize),
                );
                // Do NOT push to the bottom of Progman: SHELLDLL_DefView (opaque
                // desktop background + icons) would paint over us. Under the
                // wallpaper-layer WorkerW / parent, keep order; never re-order up
                // over the icons. (canonical sibling-WorkerW parenting above.)
                // Child windows are positioned in the parent's client space.
                // Convert the wanted screen rect so negative-origin monitors
                // (left/above the primary) stay on their own screen.
                let parent = GetParent(hwnd).ok().filter(|p| !p.is_invalid());
                let mut origin = POINT { x: rect.x, y: rect.y };
                let _ = MapWindowPoints(None, parent, std::slice::from_mut(&mut origin));
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    origin.x,
                    origin.y,
                    rect.w,
                    rect.h,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOZORDER,
                );
            }
            // Verify the parent actually stuck; do not silently claim success.
            let actual = unsafe { GetParent(hwnd) }.ok().filter(|p| !p.is_invalid());
            let parent_class = actual.map(class_name).unwrap_or_default();
            let parented = matches!(parent_class.as_str(), "WorkerW" | "Progman");
            crate::logger::log(
                "info",
                &format!(
                    "attach SetParent ok; verified={parented} parentClass={parent_class} parent=0x{:X}",
                    actual.map(|h| h.0 as usize).unwrap_or(0)
                ),
            );
            if parented {
                AttachOutcome::Parented(hwnd)
            } else {
                match fallback_bottom_most(hwnd, rect) {
                    Ok(()) => AttachOutcome::BottomMost,
                    Err(err) => AttachOutcome::Failed(format!("parent did not stick: {err}")),
                }
            }
        }
        Err(err) => {
            crate::logger::log("warn", &format!("attach SetParent failed: {err}"));
            match fallback_bottom_most(hwnd, rect) {
                Ok(()) => AttachOutcome::BottomMost,
                Err(e) => AttachOutcome::Failed(format!("SetParent failed: {err}; {e}")),
            }
        }
    }
}

fn fallback_bottom_most(hwnd: HWND, rect: Rect) -> windows::core::Result<()> {
    crate::logger::log("warn", "attach fallback: no shell parent; bottom-most no-parent (degraded)");
    unsafe {
        let _ = SetParent(hwnd, None);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let _ = SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (style | WS_POPUP.0 as isize) & !(WS_CHILD.0 as isize),
        );
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let keep: isize = (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | keep);
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            SWP_NOACTIVATE,
        )
    }
}

pub fn attach_state(hwnd: HWND) -> AttachState {
    if hwnd.is_invalid() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return AttachState::Lost;
    }
    match unsafe { GetParent(hwnd) } {
        Ok(parent) if !parent.is_invalid() => {
            // Wallpaper is parented under WorkerW (canonical) or Progman.
            if matches!(class_name(parent).as_str(), "WorkerW" | "Progman") {
                AttachState::Attached
            } else {
                AttachState::Lost
            }
        }
        // No shell parent (bottom-most fallback): NOT truly behind the icons.
        _ => AttachState::Lost,
    }
}

pub fn reattach(hwnd: HWND, timeout: Duration) -> AttachOutcome {
    reattach_at(hwnd, virtual_screen_rect(), timeout)
}

pub fn reattach_at(hwnd: HWND, rect: Rect, timeout: Duration) -> AttachOutcome {
    match attach_at(hwnd, rect, timeout) {
        AttachOutcome::Failed(err) => {
            if hwnd.is_invalid() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
                AttachOutcome::Failed(format!("{err}; window handle is gone"))
            } else {
                AttachOutcome::Failed(err)
            }
        }
        other => other,
    }
}

/// Owns the wallpaper window and keeps it alive across Explorer restarts.
pub struct WallpaperSurface {
    hwnd: HWND,
    rect: Rect,
}

impl WallpaperSurface {
    pub fn create(rect: Rect) -> windows::core::Result<Self> {
        let hwnd = create_wallpaper_window(rect)?;
        Ok(Self { hwnd, rect })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn is_alive(&self) -> bool {
        !self.hwnd.is_invalid() && unsafe { IsWindow(Some(self.hwnd)) }.as_bool()
    }

    pub fn is_attached(&self) -> bool {
        self.is_alive() && attach_state(self.hwnd) == AttachState::Attached
    }

    /// Recreate the window if the shell destroyed it, then attach. Never panics.
    pub fn ensure_attached(&mut self, timeout: Duration) -> AttachState {
        if !self.is_alive() {
            match create_wallpaper_window(self.rect) {
                Ok(hwnd) => self.hwnd = hwnd,
                Err(_) => return AttachState::Lost,
            }
        }
        if self.is_attached() {
            return AttachState::Attached;
        }
        match attach_at(self.hwnd, self.rect, timeout) {
            AttachOutcome::Parented(_) | AttachOutcome::BottomMost => AttachState::Attached,
            AttachOutcome::Failed(_) => AttachState::Lost,
        }
    }
}

impl Drop for WallpaperSurface {
    fn drop(&mut self) {
        destroy_window(self.hwnd);
    }
}

/// Flat, handle-free snapshot of one top-level shell window (for testing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellSnap {
    /// Win32 class name.
    pub class: String,
    /// Has a `SHELLDLL_DefView` child (i.e. hosts the desktop icons).
    pub has_def_view: bool,
    /// z-order index: 0 = topmost, increasing = lower.
    pub z: u32,
}

/// Which shell window to parent the wallpaper under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParentPick {
    /// Parent under `Progman`; push the wallpaper below `SHELLDLL_DefView`.
    Progman,
    /// Parent under `WorkerW` at this snapshot index (canonical wallpaper worker).
    WorkerW(usize),
}

/// Pure parent selection, anchored to `SHELLDLL_DefView`. Never picks a WorkerW
/// that sits above the icons.
pub fn choose_wallpaper_parent(snapshot: &[ShellSnap]) -> Option<ParentPick> {
    // Locate the window that hosts the desktop icons (SHELLDLL_DefView).
    let dv_idx = snapshot.iter().position(|w| w.has_def_view);

    if let Some(idx) = dv_idx {
        let holder = &snapshot[idx];
        // Canonical Windows wallpaper layout: the wallpaper WorkerW is the
        // WorkerW *directly below* the DefView holder in z-order. Prefer it
        // over any WorkerW above the icons. (Parenting under Progman is NOT
        // reliable on Windows 11; a real spawned WorkerW is.)
        if let Some(w) = workerw_below(snapshot, idx) {
            return Some(ParentPick::WorkerW(w));
        }
        if holder.class == "Progman" {
            return Some(ParentPick::Progman);
        }
    }

    // Safe fallback: parent under Progman if present; never an arbitrary WorkerW.
    if snapshot.iter().any(|w| w.class == "Progman") {
        return Some(ParentPick::Progman);
    }
    None
}

/// Index of the WorkerW directly below `idx` in z-order (smallest z > holder.z).
fn workerw_below(snapshot: &[ShellSnap], idx: usize) -> Option<usize> {
    let holder_z = snapshot[idx].z;
    let mut best: Option<(u32, usize)> = None;
    for (i, w) in snapshot.iter().enumerate() {
        if i == idx || w.class != "WorkerW" || w.has_def_view || w.z <= holder_z {
            continue;
        }
        best = match best {
            None => Some((w.z, i)),
            Some(b) if w.z < b.0 => Some((w.z, i)),
            other => other,
        };
    }
    best.map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(class: &str, has_def_view: bool, z: u32) -> ShellSnap {
        ShellSnap { class: class.to_string(), has_def_view, z }
    }

    #[test]
    fn defview_under_progman_parents_under_progman() {
        let s = vec![snap("Shell_TrayWnd", false, 0), snap("WorkerW", false, 60), snap("Progman", true, 170)];
        assert_eq!(choose_wallpaper_parent(&s), Some(ParentPick::Progman));
    }

    #[test]
    fn many_workerw_above_progman_are_not_chosen() {
        let mut s = vec![snap("Shell_TrayWnd", false, 13)];
        for (i, z) in [60u32, 62, 71, 115, 119, 122, 124, 125, 133, 135, 136, 137, 139, 153, 158].iter().enumerate() {
            s.push(snap("WorkerW", false, *z));
            let _ = i;
        }
        s.push(snap("Progman", true, 170));
        assert_eq!(choose_wallpaper_parent(&s), Some(ParentPick::Progman));
    }

    #[test]
    fn defview_under_workerw_picks_workerw_below() {
        let s = vec![
            snap("WorkerW", true, 10),
            snap("WorkerW", false, 12),
            snap("Progman", false, 20),
        ];
        assert_eq!(choose_wallpaper_parent(&s), Some(ParentPick::WorkerW(1)));
    }

    #[test]
    fn no_defview_anywhere_is_none_or_progman_not_random_workerw() {
        let s = vec![snap("WorkerW", false, 60), snap("WorkerW", false, 62)];
        let got = choose_wallpaper_parent(&s);
        assert_ne!(got, Some(ParentPick::WorkerW(0)));
        assert_ne!(got, Some(ParentPick::WorkerW(1)));
    }
}
