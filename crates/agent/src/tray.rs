//! Tray icon: pause/resume, spanning toggle and quit.
//!
//! Everything here is best-effort: if the shell refuses the icon the agent keeps
//! running headless (the GUI is still usable through the pipe).

use crate::command::Command;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Once;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, LoadIconW, LoadImageW, MF_STRING, MSG, PM_REMOVE,
    PeekMessageW, PostMessageW, RegisterClassW, SetForegroundWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_NULL,
    WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

const TRAY_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 1;
static MENU_CHOICE: AtomicU16 = AtomicU16::new(0);
static MENU_LANG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub struct Tray {
    hwnd: HWND,
    added: bool,
}

impl Tray {
    /// `None` when the shell is unavailable; the agent must not fail for this.
    pub fn install() -> Option<Self> {
        static REGISTER: Once = Once::new();
        let mut registered = true;
        REGISTER.call_once(|| {
            let instance = match unsafe { GetModuleHandleW(None) } {
                Ok(module) => module.into(),
                Err(_) => {
                    registered = false;
                    return;
                }
            };
            let class = WNDCLASSW {
                lpfnWndProc: Some(tray_proc),
                hInstance: instance,
                lpszClassName: w!("BimAgentTray"),
                ..Default::default()
            };
            if unsafe { RegisterClassW(&class) } == 0 {
                registered = false;
            }
        });
        if !registered {
            return None;
        }

        let instance = unsafe { GetModuleHandleW(None) }.ok()?.into();
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BimAgentTray"),
                w!("BIM Wallpaper"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .ok()?;

        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        // Use the LUNA logo; fall back to the stock app icon.
        if let Some(icon) = luna_icon() {
            data.hIcon = icon;
            data.uFlags |= NIF_ICON;
        } else if let Ok(icon) = unsafe { LoadIconW(None, IDI_APPLICATION) } {
            data.hIcon = icon;
            data.uFlags |= NIF_ICON;
        }
        write_tip(&mut data.szTip, "LUNA");
        if unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
            Some(Self { hwnd, added: true })
        } else {
            unsafe { let _ = DestroyWindow(hwnd); };
            None
        }
    }

    /// Drain window messages and translate a menu pick into a command.
    pub fn pump(&self, spanning: bool, lang: bim_core::types::Language) -> Vec<Command> {
        MENU_LANG.store(
            u8::from(matches!(lang, bim_core::types::Language::En)),
            std::sync::atomic::Ordering::Relaxed,
        );
        let mut msg = MSG::default();
        // SAFETY: standard message pump; `msg` is valid storage.
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        match MENU_CHOICE.swap(0, Ordering::Relaxed) {
            1 => vec![Command::TrayPause],
            2 => vec![Command::TrayResume],
            3 => vec![Command::TraySetSpanning(!spanning)],
            4 => vec![Command::TrayQuit],
            _ => Vec::new(),
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.added {
            let data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ID,
                ..Default::default()
            };
            // SAFETY: removing the icon we added above.
            unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data); };
        }
        // SAFETY: the window belongs to this struct.
        unsafe { let _ = DestroyWindow(self.hwnd); };
    }
}

/// Load the LUNA `icon.ico`, from beside `agent.exe`, `icons\\`, or sibling `gui.exe`.
fn luna_icon() -> Option<HICON> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("icon.ico"));
            candidates.push(dir.join("icons").join("icon.ico"));
            candidates.push(dir.join("resources").join("icon.ico"));
        }
    }
    // Embedded fallback: always have the LUNA logo, no bundling required.
    {
        const ICON_BYTES: &[u8] = include_bytes!("../icon.ico");
        let tmp = std::env::temp_dir().join("luna-tray.ico");
        if std::fs::write(&tmp, ICON_BYTES).is_ok() {
            candidates.push(tmp);
        }
    }
    for cand in candidates {
        if !cand.exists() {
            continue;
        }
        let wide: Vec<u16> = cand.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: NUL-terminated path; HANDLE -> HICON.
        if let Ok(handle) = unsafe { LoadImageW(None, PCWSTR(wide.as_ptr()), IMAGE_ICON, 0, 0, LR_LOADFROMFILE | LR_DEFAULTSIZE) } {
            return Some(HICON(handle.0));
        }
    }
    None
}

fn write_tip(buffer: &mut [u16; 128], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(buffer.len() - 1).collect();
    buffer[..wide.len()].copy_from_slice(&wide);
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_TRAY {
        if (lparam.0 as u32 & 0xFFFF) == WM_RBUTTONUP {
            show_menu(hwnd);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn show_menu(hwnd: HWND) {
    // SAFETY: menu, cursor and window handles all belong to this thread.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let lang = if MENU_LANG.load(std::sync::atomic::Ordering::Relaxed) == 1 {
            bim_core::types::Language::En
        } else {
            bim_core::types::Language::Th
        };
        let items: [(u16, &str); 4] = [
            (1, crate::i18n::t(lang, "tray.pause")),
            (2, crate::i18n::t(lang, "tray.resume")),
            (3, crate::i18n::t(lang, "tray.toggle_spanning")),
            (4, crate::i18n::t(lang, "tray.quit")),
        ];
        for (id, label) in items {
            let wide: Vec<u16> = label.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(wide.as_ptr()));
        }

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if chosen.0 != 0 {
            MENU_CHOICE.store(chosen.0 as u16, Ordering::Relaxed);
        }
    }
}





