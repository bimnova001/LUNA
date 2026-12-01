//! Monitor topology: physical rectangles, DPI, and the spanning virtual desktop.

use bim_core::monitor::MonitorKey;
use serde::{Deserialize, Serialize};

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
    unimplemented!()
}

/// Live view of the monitor arrangement. Call `snapshot` after WM_DISPLAYCHANGE.
pub struct MonitorWatcher;

impl MonitorWatcher {
    pub fn new() -> Self {
        Self
    }

    pub fn snapshot(&self) -> Vec<MonitorRect> {
        unimplemented!()
    }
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
