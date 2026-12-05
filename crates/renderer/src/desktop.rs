//! Desktop wallpaper window: WorkerW attachment, bottom-most fallback, re-attach.
//!
//! The shell (`WorkerW`) is destroyed whenever Explorer restarts, which destroys
//! every child window we parented into it. `WallpaperSurface` therefore owns the
//! window lifecycle: it recreates and re-attaches instead of assuming its HWND
//! stays valid.

use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDNEXT, GetClassNameW, GetParent, GetSystemMetrics,
    GetTopWindow, GetWindow, GetWindowLongPtrW, IsWindow, RegisterClassW, SMTO_NORMAL,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOZORDER, SendMessageTimeoutW, SetParent, SetWindowLongPtrW,
    SetWindowPos, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_VISIBLE, HWND_BOTTOM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::w;

const WM_SPAWN_WORKERW: u32 = 0x052C;

unsafe extern "system" fn wallpaper_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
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

    unsafe {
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
    }
}

pub fn destroy_window(hwnd: HWND) {
    if hwnd.is_invalid() {
        return;
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Find the `WorkerW` window that sits behind the desktop icons.
pub fn find_workerw(timeout: Duration) -> Option<HWND> {
    let progman = unsafe { FindWindowW(w!("Progman"), None) }.ok()?;
    unsafe {
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            200,
            None,
        );
    }

    let started = Instant::now();
    loop {
        if let Some(found) = workerw_behind_icons() {
            return Some(found);
        }
        if started.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn workerw_behind_icons() -> Option<HWND> {
    unsafe {
        let mut current = GetTopWindow(None).ok()?;
        loop {
            if class_name(current) == "WorkerW"
                && FindWindowExW(Some(current), None, w!("SHELLDLL_DefView"), None).is_err()
            {
                return Some(current);
            }
            current = GetWindow(current, GW_HWNDNEXT).ok()?;
        }
    }
}

/// Parent the window under WorkerW, or keep it bottom-most if the shell refuses.
pub fn attach(hwnd: HWND, timeout: Duration) -> AttachOutcome {
    let parent_result = match find_workerw(timeout) {
        Some(worker) => unsafe { SetParent(hwnd, Some(worker)) },
        None => {
            return match fallback_bottom_most(hwnd) {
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
                let rect = virtual_screen_rect();
                let _ = SetWindowPos(
                    hwnd,
                    // Do not re-order to the top; stay behind desktop icons/folders.
                    None,
                    0,
                    0,
                    rect.w,
                    rect.h,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOZORDER,
                );
            }
            AttachOutcome::Parented(hwnd)
        }
        Err(_) => match fallback_bottom_most(hwnd) {
            Ok(()) => AttachOutcome::BottomMost,
            Err(err) => AttachOutcome::Failed(format!("SetParent failed: {err}")),
        },
    }
}

fn fallback_bottom_most(hwnd: HWND) -> windows::core::Result<()> {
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
        let rect = virtual_screen_rect();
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
            if class_name(parent) == "WorkerW" {
                AttachState::Attached
            } else {
                AttachState::Lost
            }
        }
        // Fallback mode: no parent, but the window still exists bottom-most.
        _ => AttachState::Attached,
    }
}

pub fn reattach(hwnd: HWND, timeout: Duration) -> AttachOutcome {
    match attach(hwnd, timeout) {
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
        match attach(self.hwnd, timeout) {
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
