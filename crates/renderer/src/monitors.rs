//! Monitor topology: physical rectangles, DPI, and the spanning virtual desktop.

use bim_core::monitor::MonitorKey;
use serde::{Deserialize, Serialize};
use windows::core::BOOL;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorRect {
    pub key: MonitorKey,
    pub rect: Rect,
    pub dpi: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Union of every monitor in physical pixels. Handles negative origins.
pub fn virtual_rect(monitors: &[MonitorRect]) -> Rect {
    let Some(first) = monitors.first() else {
        return Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
    };
    let mut min_x = first.rect.x;
    let mut min_y = first.rect.y;
    let mut max_x = first.rect.x + first.rect.w;
    let mut max_y = first.rect.y + first.rect.h;
    for monitor in &monitors[1..] {
        min_x = min_x.min(monitor.rect.x);
        min_y = min_y.min(monitor.rect.y);
        max_x = max_x.max(monitor.rect.x + monitor.rect.w);
        max_y = max_y.max(monitor.rect.y + monitor.rect.h);
    }
    Rect {
        x: min_x,
        y: min_y,
        w: max_x - min_x,
        h: max_y - min_y,
    }
}

/// Live view of the monitor arrangement. Call `snapshot` after WM_DISPLAYCHANGE.
pub struct MonitorWatcher;

impl MonitorWatcher {
    pub fn new() -> Self {
        Self
    }

    pub fn snapshot(&self) -> Vec<MonitorRect> {
        use windows::Win32::Foundation::LPARAM;
        use windows::Win32::Graphics::Gdi::EnumDisplayMonitors;

        let mut collected: Vec<MonitorRect> = Vec::new();
        let target: *mut Vec<MonitorRect> = &mut collected;
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(collect_monitor),
                LPARAM(target as isize),
            );
        }
        collected
    }
}

impl Default for MonitorWatcher {
    fn default() -> Self {
        Self::new()
    }
}

unsafe extern "system" fn collect_monitor(
    monitor: windows::Win32::Graphics::Gdi::HMONITOR,
    _hdc: windows::Win32::Graphics::Gdi::HDC,
    _clip: *mut windows::Win32::Foundation::RECT,
    lparam: windows::Win32::Foundation::LPARAM,
) -> BOOL {
    use windows::Win32::Foundation::TRUE;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFOEXW};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    let out = unsafe { &mut *(lparam.0 as *mut Vec<MonitorRect>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

    if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
        let rc = info.monitorInfo.rcMonitor;
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let name = device_name(&info.szDevice);
        let (edid, device_id) = monitor_identity(&name);
        out.push(MonitorRect {
            key: MonitorKey {
                edid,
                device_id,
                device_name: name,
                adapter_luid: 0,
            },
            rect: Rect {
                x: rc.left,
                y: rc.top,
                w: rc.right - rc.left,
                h: rc.bottom - rc.top,
            },
            dpi: dpi_x,
        });
    }
    TRUE
}

/// EDID and `EnumDisplayDevices` device id for the adapter monitor `\\.\DISPLAYn`.
/// Both are `None` when the monitor exposes neither (rare); identity then falls
/// back to the device name.
fn monitor_identity(device_name: &str) -> (Option<bim_core::monitor::EdidId>, Option<String>) {
    /// `EDD_GET_DEVICE_INTERFACE_NAME`
    const GET_DEVICE_INTERFACE_NAME: u32 = 0x0000_0001;

    let plain = enum_device(device_name, 0);
    let interface = enum_device(device_name, GET_DEVICE_INTERFACE_NAME);
    let edid = interface
        .as_deref()
        .and_then(edid_from_interface_path)
        .or_else(|| plain.as_deref().and_then(edid_from_enum_key));
    (edid, plain)
}

/// `DISPLAY_DEVICEW.DeviceID` for the monitor attached to `device_name`.
fn enum_device(device_name: &str, flags: u32) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};

    let wide: Vec<u16> = device_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut device = DISPLAY_DEVICEW {
        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `wide` is a NUL-terminated UTF-16 string, `device` is initialized
    // and `cb` describes it as required by the API.
    if !unsafe { EnumDisplayDevicesW(windows::core::PCWSTR(wide.as_ptr()), 0, &mut device, flags) }
        .as_bool()
    {
        return None;
    }
    let id = utf16_array_to_string(&device.DeviceID);
    (!id.is_empty()).then_some(id)
}

/// Interface path form: `\\?\DISPLAY#AUO61ED#5&2b0f&0&UID4352#{guid}`.
/// The third segment is the true registry instance id, which is what a desktop
/// monitor reports under `Enum\MONITOR` but laptops report under `Enum\DISPLAY`.
fn edid_from_interface_path(path: &str) -> Option<bim_core::monitor::EdidId> {
    let mut parts = path.split('#');
    let _enumerator = parts.next()?;
    let hardware = parts.next()?;
    let instance = parts.next()?;
    ["DISPLAY", "MONITOR"].iter().find_map(|class| {
        let subkey = format!(
            r"SYSTEM\CurrentControlSet\Enum\{class}\{hardware}\{instance}\Device Parameters"
        );
        read_edid_registry(&subkey)
    })
}

/// Plain form: `MONITOR\DEL41B2\{guid}\0001`, used directly as the Enum subkey.
fn edid_from_enum_key(device_id: &str) -> Option<bim_core::monitor::EdidId> {
    read_edid_registry(&format!(
        r"SYSTEM\CurrentControlSet\Enum\{device_id}\Device Parameters"
    ))
}

/// Read the `EDID` REG_BINARY value under an `Enum` subkey.
fn read_edid_registry(subkey: &str) -> Option<bim_core::monitor::EdidId> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };

    const MAX_EDID_BYTES: u32 = 4096;
    let path: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let mut key = HKEY::default();
    // SAFETY: `path` is NUL terminated; `key` is valid storage for the handle.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            windows::core::PCWSTR(path.as_ptr()),
            Some(0),
            KEY_READ,
            &mut key,
        )
    };
    if status.is_err() {
        return None;
    }

    let mut kind = REG_BINARY;
    let mut len = 0u32;
    // SAFETY: querying size only; both out params are valid writable storage.
    let mut status = unsafe {
        RegQueryValueExW(
            key,
            windows::core::w!("EDID"),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if status.is_err() || len == 0 || len > MAX_EDID_BYTES {
        // SAFETY: `key` was opened above and is closed exactly once here.
        unsafe { let _ = RegCloseKey(key); };
        return None;
    }

    let mut buffer = vec![0u8; len as usize];
    let mut read = len;
    // SAFETY: `buffer` has `len` writable bytes and `read` matches its length.
    status = unsafe {
        RegQueryValueExW(
            key,
            windows::core::w!("EDID"),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut read),
        )
    };
    // SAFETY: `key` was opened above and is closed exactly once here.
    unsafe { let _ = RegCloseKey(key); };
    if status.is_err() {
        return None;
    }
    buffer.truncate(read.min(len) as usize);
    bim_core::monitor::edid_from_registry_blob(&buffer)
}

fn utf16_array_to_string(raw: &[u16]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len])
}

fn device_name(raw: &[u16; 32]) -> String {
    let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..len])
}

#[cfg(test)]
mod tests {
    use super::*;
    use bim_core::monitor::MonitorKey;

    fn key(name: &str) -> MonitorKey {
        MonitorKey {
            edid: None,
            device_id: None,
            device_name: name.to_string(),
            adapter_luid: 1,
        }
    }

    #[test]
    fn virtual_rect_handles_negative_origin_and_portrait() {
        let monitors = vec![
            MonitorRect {
                key: key("\\\\.\\DISPLAY2"),
                rect: Rect {
                    x: -1080,
                    y: 0,
                    w: 1080,
                    h: 1920,
                },
                dpi: 120,
            },
            MonitorRect {
                key: key("\\\\.\\DISPLAY1"),
                rect: Rect {
                    x: 0,
                    y: 0,
                    w: 2560,
                    h: 1440,
                },
                dpi: 144,
            },
        ];
        assert_eq!(
            virtual_rect(&monitors),
            Rect {
                x: -1080,
                y: 0,
                w: 3640,
                h: 1920
            }
        );
    }

    #[test]
    fn virtual_rect_of_single_monitor_is_its_own_rect() {
        let only = Rect {
            x: 100,
            y: -50,
            w: 1920,
            h: 1080,
        };
        let monitors = vec![MonitorRect {
            key: key("\\\\.\\DISPLAY1"),
            rect: only,
            dpi: 96,
        }];
        assert_eq!(virtual_rect(&monitors), only);
    }

    #[test]
    fn virtual_rect_of_empty_topology_is_zero() {
        assert_eq!(
            virtual_rect(&[]),
            Rect {
                x: 0,
                y: 0,
                w: 0,
                h: 0
            }
        );
    }
}

