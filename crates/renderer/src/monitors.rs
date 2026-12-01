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
        out.push(MonitorRect {
            key: MonitorKey {
                edid: None,
                device_id: None,
                device_name: device_name(&info.szDevice),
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
