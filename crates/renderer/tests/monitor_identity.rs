//! Requires a real desktop session with at least one monitor attached.

use bim_renderer::monitors::MonitorWatcher;

#[test]
#[ignore]
fn every_real_monitor_exposes_edid_or_device_id() {
    let monitors = MonitorWatcher::new().snapshot();
    assert!(!monitors.is_empty(), "no monitors found");
    for monitor in &monitors {
        println!(
            "{} -> edid={:?} device_id={:?} rect={:?} dpi={}",
            monitor.key.device_name, monitor.key.edid, monitor.key.device_id, monitor.rect, monitor.dpi
        );
        assert!(
            monitor.key.edid.is_some() || monitor.key.device_id.is_some(),
            "{} has neither EDID nor device id",
            monitor.key.device_name
        );
    }
}
