//! Desired renderer set: what should be on screen for a given config + topology.

use bim_core::config_store::{Assignment, SpanSettings};
use bim_core::monitor::{EdidId, MonitorKey};
use bim_core::types::{Settings, VideoSettings, Wallpaper};
use bim_ipc::MonitorDto;
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DesiredRenderer {
    pub monitor: MonitorKey,
    pub rect: Rect,
    pub wallpaper: Option<Uuid>,
    pub path: Option<PathBuf>,
    pub video: VideoSettings,
}

/// How many attached monitors share each EDID. Identical panels (serial 0 is
/// common) collide here and must be told apart by device name instead.
pub fn edid_counts(monitors: &[MonitorDto]) -> HashMap<EdidId, usize> {
    let mut counts = HashMap::new();
    for monitor in monitors {
        if let Some(edid) = monitor.key.edid {
            *counts.entry(edid).or_insert(0) += 1;
        }
    }
    counts
}

pub fn plan(
    settings: &Settings,
    monitors: &[MonitorDto],
    assignments: &[Assignment],
    span: &SpanSettings,
    library: &[Wallpaper],
) -> Vec<DesiredRenderer> {
    let Some(first) = monitors.first() else {
        return Vec::new();
    };

    if settings.spanning {
        let chosen = span.wallpaper.and_then(|id| playable(library, id));
        return vec![DesiredRenderer {
            monitor: MonitorKey {
                edid: None,
                device_id: None,
                device_name: SPANNING_NAME.to_string(),
                adapter_luid: first.key.adapter_luid,
            },
            rect: union_rect(monitors),
            wallpaper: chosen.map(|w| w.id),
            path: chosen.map(|w| w.path.clone()),
            video: chosen.map(|w| w.video).unwrap_or_default(),
        }];
    }

    let counts = edid_counts(monitors);
    monitors
        .iter()
        .map(|monitor| {
            let ambiguous = monitor
                .key
                .edid
                .is_some_and(|edid| counts.get(&edid).copied().unwrap_or(0) > 1);
            let assigned = assignments
                .iter()
                .find(|candidate| {
                    if ambiguous {
                        candidate.monitor.device_name == monitor.key.device_name
                    } else {
                        candidate.monitor.matches(&monitor.key)
                    }
                })
                .and_then(|candidate| candidate.wallpaper);
            let chosen = assigned.and_then(|id| playable(library, id));
            DesiredRenderer {
                monitor: monitor.key.clone(),
                rect: Rect {
                    x: monitor.x,
                    y: monitor.y,
                    w: monitor.w,
                    h: monitor.h,
                },
                wallpaper: chosen.map(|w| w.id),
                path: chosen.map(|w| w.path.clone()),
                video: chosen.map(|w| w.video).unwrap_or_default(),
            }
        })
        .collect()
}

pub const SPANNING_NAME: &str = "spanning";
/// Public alias for callers.
pub const SPANNING_LABEL: &str = "spanning";

fn playable(library: &[Wallpaper], id: Uuid) -> Option<&Wallpaper> {
    library
        .iter()
        .find(|w| w.id == id && !w.blacklisted && !w.missing)
}

fn union_rect(monitors: &[MonitorDto]) -> Rect {
    let first = &monitors[0];
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x + first.w;
    let mut max_y = first.y + first.h;
    for monitor in &monitors[1..] {
        min_x = min_x.min(monitor.x);
        min_y = min_y.min(monitor.y);
        max_x = max_x.max(monitor.x + monitor.w);
        max_y = max_y.max(monitor.y + monitor.h);
    }
    Rect {
        x: min_x,
        y: min_y,
        w: max_x - min_x,
        h: max_y - min_y,
    }
}

#[cfg(test)]
mod tests {
    use super::{DesiredRenderer, Rect, plan};
    use bim_core::config_store::{Assignment, SpanSettings};
    use bim_core::monitor::{EdidId, MonitorKey};
    use bim_core::types::{Settings, Wallpaper};
    use bim_ipc::MonitorDto;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn key(name: &str) -> MonitorKey {
        MonitorKey {
            edid: None,
            device_id: None,
            device_name: name.to_string(),
            adapter_luid: 0,
        }
    }

    fn mon(name: &str, x: i32, y: i32, w: i32, h: i32) -> MonitorDto {
        MonitorDto {
            key: key(name),
            x,
            y,
            w,
            h,
            dpi: 96,
        }
    }

    fn wallpaper(hash: &str, blacklisted: bool, missing: bool) -> Wallpaper {
        Wallpaper {
            id: Uuid::new_v4(),
            path: PathBuf::from(format!("C:/videos/{hash}.mp4")),
            title: hash.to_string(),
            duration_ms: Some(1_000),
            thumb: PathBuf::from(format!("C:/thumbs/{hash}.jpg")),
            import_hash: hash.to_string(),
            crash_count: 0,
            blacklisted,
            missing,
            video: Default::default(),
        }
    }

    #[test]
    fn spanning_returns_one_renderer_covering_all_monitors() {
        let monitors = vec![mon("D2", -1080, 0, 1080, 1920), mon("D1", 0, 0, 2560, 1440)];
        let settings = Settings {
            spanning: true,
            ..Default::default()
        };
        let span = SpanSettings { wallpaper: None };

        let planned = plan(&settings, &monitors, &[], &span, &[]);
        assert_eq!(planned.len(), 1);
        assert_eq!(
            planned[0].rect,
            Rect {
                x: -1080,
                y: 0,
                w: 3640,
                h: 1920
            }
        );
        assert_eq!(planned[0].path, None, "no spanning wallpaper assigned yet");
    }

    #[test]
    fn per_monitor_mode_uses_assignments_and_black_fallback() {
        let monitors = vec![
            mon("D1", 0, 0, 1920, 1080),
            mon("D2", 1920, 0, 1920, 1080),
        ];
        let settings = Settings {
            spanning: false,
            ..Default::default()
        };
        let good = wallpaper("good", false, false);
        let bad = wallpaper("bad", true, false);
        let missing = wallpaper("missing", false, true);
        let ids = (good.id, bad.id, missing.id);
        let library = vec![good, bad, missing];
        let assignments = vec![
            Assignment {
                monitor: key("D1"),
                wallpaper: Some(ids.0),
            },
            Assignment {
                monitor: key("D2"),
                wallpaper: Some(ids.1),
            },
        ];

        let planned = plan(
            &settings,
            &monitors,
            &assignments,
            &SpanSettings::default(),
            &library,
        );
        assert_eq!(planned.len(), 2);
        assert_eq!(planned[0].wallpaper, Some(ids.0));
        assert_eq!(planned[0].path, Some(PathBuf::from("C:/videos/good.mp4")));
        assert_eq!(
            planned[1].wallpaper, None,
            "blacklisted wallpaper falls back to black"
        );
        assert_eq!(planned[1].path, None);
    }

    #[test]
    fn monitor_without_assignment_is_black_but_still_has_a_renderer() {
        let monitors = vec![mon("D1", 0, 0, 1920, 1080)];
        let planned = plan(
            &Settings::default(),
            &monitors,
            &[],
            &SpanSettings::default(),
            &[],
        );
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].wallpaper, None);
        assert_eq!(planned[0].rect.w, 1920);
    }

    #[test]
    fn assignment_to_a_wallpaper_that_left_the_library_is_black() {
        let monitors = vec![mon("D1", 0, 0, 1920, 1080)];
        let assignments = vec![Assignment {
            monitor: key("D1"),
            wallpaper: Some(Uuid::new_v4()),
        }];
        let planned = plan(
            &Settings::default(),
            &monitors,
            &assignments,
            &SpanSettings::default(),
            &[],
        );
        assert_eq!(planned[0].path, None);
    }

    #[test]
    fn duplicate_edid_monitors_keep_separate_assignments() {
        let edid = EdidId {
            manufacturer: 0x10AC,
            product: 0x41B2,
            serial: 0,
        };
        let mut first = mon("D1", 0, 0, 1920, 1080);
        let mut second = mon("D2", 1920, 0, 1920, 1080);
        first.key.edid = Some(edid);
        second.key.edid = Some(edid);
        let a = wallpaper("a", false, false);
        let b = wallpaper("b", false, false);
        let (id_a, id_b) = (a.id, b.id);
        let library = vec![a, b];
        let assignments = vec![
            Assignment {
                monitor: first.key.clone(),
                wallpaper: Some(id_a),
            },
            Assignment {
                monitor: second.key.clone(),
                wallpaper: Some(id_b),
            },
        ];

        let planned = plan(
            &Settings::default(),
            &[first, second],
            &assignments,
            &SpanSettings::default(),
            &library,
        );
        assert_eq!(planned.len(), 2);
        assert_eq!(
            planned[0].wallpaper,
            Some(id_a),
            "colliding EDIDs must be told apart by device name"
        );
        assert_eq!(planned[1].wallpaper, Some(id_b));
    }

    #[test]
    fn no_monitors_means_no_renderers() {
        let planned = plan(
            &Settings::default(),
            &[],
            &[],
            &SpanSettings::default(),
            &[],
        );
        assert!(planned.is_empty());
        let _: Option<DesiredRenderer> = None;
    }

    #[test]
    fn spanning_uses_the_spanning_wallpaper_when_it_is_playable() {
        let monitors = vec![mon("D1", 0, 0, 1920, 1080), mon("D2", 1920, 0, 1920, 1080)];
        let settings = Settings {
            spanning: true,
            ..Default::default()
        };
        let wide = wallpaper("wide", false, false);
        let id = wide.id;
        let span = SpanSettings {
            wallpaper: Some(id),
        };

        let planned = plan(&settings, &monitors, &[], &span, &[wide]);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].wallpaper, Some(id));
        assert_eq!(planned[0].path, Some(PathBuf::from("C:/videos/wide.mp4")));
        assert_eq!(planned[0].rect.w, 3840);
    }

    #[test]
    fn duplicate_edid_without_matching_name_falls_back_to_black() {
        let edid = EdidId {
            manufacturer: 1,
            product: 2,
            serial: 3,
        };
        let mut monitor = mon("D1", 0, 0, 1920, 1080);
        monitor.key.edid = Some(edid);
        let mut other = mon("D2", 1920, 0, 1920, 1080);
        other.key.edid = Some(edid);
        let w = wallpaper("w", false, false);
        let id = w.id;
        // assignment was made for the same EDID but a device name that is gone
        let mut stale = key("D9");
        stale.edid = Some(edid);
        let assignments = vec![Assignment {
            monitor: stale,
            wallpaper: Some(id),
        }];

        let planned = plan(
            &Settings::default(),
            &[monitor, other],
            &assignments,
            &SpanSettings::default(),
            &[w],
        );
        assert_eq!(
            planned[0].wallpaper, None,
            "ambiguous duplicate EDID must not be guessed"
        );
        assert_eq!(planned[1].wallpaper, None);
    }

    #[test]
    fn helper_map_counts_duplicate_edids() {
        let edid = EdidId {
            manufacturer: 1,
            product: 2,
            serial: 3,
        };
        let mut a = mon("D1", 0, 0, 100, 100);
        let mut b = mon("D2", 100, 0, 100, 100);
        a.key.edid = Some(edid);
        b.key.edid = Some(edid);
        let counts = super::edid_counts(&[a, b]);
        assert_eq!(counts.get(&edid), Some(&2));
        let _: HashMap<EdidId, usize> = counts;
    }
}



