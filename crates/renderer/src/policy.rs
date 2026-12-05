//! Pause policy: turn the outside world into "keep playing / freeze / tear down".

use serde::{Deserialize, Serialize};

/// Snapshot of everything outside the renderer that can pause playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemSnapshot {
    /// Raw `SHQueryUserNotificationState` value.
    pub notification_state: u32,
    /// The covering/foreground app is minimized.
    #[serde(default)]
    pub minimized: bool,
    /// Display/monitor is off or session has no presentable screen.
    #[serde(default)]
    pub screen_off: bool,
    pub ac_online: bool,
    pub locked: bool,
    pub session_connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PauseReason {
    Fullscreen,
    /// The covering app is minimized (wallpaper no longer needs rendering under it).
    Minimized,
    Battery,
    Locked,
    /// Display/monitor powered off or session has no presentable screen.
    ScreenOff,
    SessionDisconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PauseAction {
    None,
    /// Stop decoding, keep the last frame and the process (fast resume).
    PauseKeepFrame,
    /// Kill the player and free RAM/VRAM (battery).
    Teardown,
    Resume,
}

pub const QUNS_NOT_PRESENT: u32 = 1;
pub const QUNS_RUNNING_D3D_FULL_SCREEN: u32 = 3;
pub const QUNS_PRESENTATION_MODE: u32 = 4;

/// Active reasons, strongest first: battery wins over fullscreen wins over lock.
pub fn reasons_for(snap: &SystemSnapshot) -> Vec<PauseReason> {
    let mut reasons = Vec::new();
    if !snap.ac_online {
        reasons.push(PauseReason::Battery);
    }
    if snap.notification_state == QUNS_RUNNING_D3D_FULL_SCREEN
        || snap.notification_state == QUNS_PRESENTATION_MODE
    {
        reasons.push(PauseReason::Fullscreen);
    }
    if snap.minimized {
        reasons.push(PauseReason::Minimized);
    }
    if snap.screen_off || snap.notification_state == QUNS_NOT_PRESENT {
        reasons.push(PauseReason::ScreenOff);
    }
    if snap.locked {
        reasons.push(PauseReason::Locked);
    }
    if !snap.session_connected {
        reasons.push(PauseReason::SessionDisconnected);
    }
    reasons
}

/// Which outside conditions are allowed to pause playback (user settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseMask {
    pub battery: bool,
    pub fullscreen: bool,
    pub lock: bool,
    pub minimized: bool,
    pub screen_off: bool,
}

impl Default for PauseMask {
    fn default() -> Self {
        Self {
            battery: true,
            fullscreen: true,
            lock: true,
            minimized: true,
            screen_off: true,
        }
    }
}

/// Drop the conditions the user disabled before deciding.
pub fn mask_snapshot(mut snap: SystemSnapshot, mask: &PauseMask) -> SystemSnapshot {
    if !mask.battery {
        snap.ac_online = true;
    }
    if !mask.fullscreen {
        snap.notification_state = 0;
    }
    if !mask.lock {
        snap.locked = false;
    }
    if !mask.minimized {
        snap.minimized = false;
    }
    if !mask.screen_off {
        snap.screen_off = false;
    }
    snap
}

/// When an agent owns this process, a battery teardown becomes a pause so the
/// renderer survives until AC power returns.
pub fn normalize(action: PauseAction, agent_managed: bool) -> PauseAction {
    match (action, agent_managed) {
        (PauseAction::Teardown, true) => PauseAction::PauseKeepFrame,
        _ => action,
    }
}

/// Diff the previous reason set against the new snapshot and pick one action.
pub fn decide(prev: &[PauseReason], snap: &SystemSnapshot) -> (Vec<PauseReason>, PauseAction) {
    let now = reasons_for(snap);
    let action = if now == prev {
        PauseAction::None
    } else if now.is_empty() {
        PauseAction::Resume
    } else if now.contains(&PauseReason::Battery) {
        PauseAction::Teardown
    } else {
        PauseAction::PauseKeepFrame
    };
    (now, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> SystemSnapshot {
        SystemSnapshot {
            notification_state: 0,
            minimized: false,
            screen_off: false,
            ac_online: true,
            locked: false,
            session_connected: true,
        }
    }

    #[test]
    fn battery_tears_down() {
        let snap = SystemSnapshot {
            ac_online: false,
            ..snap()
        };
        let (reasons, action) = decide(&[], &snap);
        assert_eq!(reasons, vec![PauseReason::Battery]);
        assert_eq!(action, PauseAction::Teardown);
    }

    #[test]
    fn fullscreen_game_keeps_the_last_frame() {
        let snap = SystemSnapshot {
            notification_state: QUNS_RUNNING_D3D_FULL_SCREEN,
            ..snap()
        };
        let (reasons, action) = decide(&[], &snap);
        assert_eq!(reasons, vec![PauseReason::Fullscreen]);
        assert_eq!(action, PauseAction::PauseKeepFrame);
    }

    #[test]
    fn presentation_mode_counts_as_fullscreen() {
        let snap = SystemSnapshot {
            notification_state: QUNS_PRESENTATION_MODE,
            ..snap()
        };
        assert_eq!(decide(&[], &snap).0, vec![PauseReason::Fullscreen]);
    }

    #[test]
    fn busy_state_is_not_fullscreen() {
        // QUNS_BUSY(2) must not pause: it fires for ordinary modal work.
        let snap = SystemSnapshot {
            notification_state: 2,
            ..snap()
        };
        assert_eq!(decide(&[], &snap).0, Vec::<PauseReason>::new());
    }

    #[test]
    fn resume_when_all_reasons_clear() {
        let (reasons, action) = decide(&[PauseReason::Battery], &snap());
        assert!(reasons.is_empty());
        assert_eq!(action, PauseAction::Resume);
    }

    #[test]
    fn staying_paused_reports_no_action() {
        let (reasons, action) = decide(&[PauseReason::Fullscreen], &SystemSnapshot {
            notification_state: QUNS_RUNNING_D3D_FULL_SCREEN,
            ..snap()
        });
        assert_eq!(reasons, vec![PauseReason::Fullscreen]);
        assert_eq!(action, PauseAction::None);
    }

    #[test]
    fn battery_beats_fullscreen_when_both_apply() {
        let snap = SystemSnapshot {
            ac_online: false,
            notification_state: QUNS_RUNNING_D3D_FULL_SCREEN,
            ..snap()
        };
        let (reasons, action) = decide(&[], &snap);
        assert_eq!(reasons.first(), Some(&PauseReason::Battery));
        assert_eq!(action, PauseAction::Teardown);
    }

    #[test]
    fn locked_session_pauses_without_teardown() {
        let snap = SystemSnapshot {
            locked: true,
            ..snap()
        };
        let (reasons, action) = decide(&[], &snap);
        assert_eq!(reasons, vec![PauseReason::Locked]);
        assert_eq!(action, PauseAction::PauseKeepFrame);
    }

    #[test]
    fn disconnected_session_pauses() {
        let snap = SystemSnapshot {
            session_connected: false,
            ..snap()
        };
        assert_eq!(decide(&[], &snap).0, vec![PauseReason::SessionDisconnected]);
    }

    #[test]
    fn mask_removes_conditions_the_user_disabled() {
        let snap = SystemSnapshot {
            notification_state: QUNS_RUNNING_D3D_FULL_SCREEN,
            minimized: false,
            screen_off: false,
            ac_online: false,
            locked: true,
            session_connected: true,
        };
        let masked = mask_snapshot(snap, &PauseMask {
            battery: false,
            fullscreen: false,
            lock: false,
            minimized: true,
            screen_off: true,
        });
        assert!(masked.ac_online);
        assert_eq!(masked.notification_state, 0);
        assert!(!masked.locked);
        assert_eq!(decide(&[], &masked).1, PauseAction::None);
    }

    #[test]
    fn mask_keeps_enabled_conditions() {
        let snap = SystemSnapshot {
            ac_online: false,
            ..snap()
        };
        let masked = mask_snapshot(snap, &PauseMask::default());
        assert_eq!(decide(&[], &masked).1, PauseAction::Teardown);
    }

    #[test]
    fn agent_managed_teardown_becomes_a_pause() {
        assert_eq!(
            normalize(PauseAction::Teardown, true),
            PauseAction::PauseKeepFrame
        );
        assert_eq!(normalize(PauseAction::Teardown, false), PauseAction::Teardown);
        assert_eq!(normalize(PauseAction::Resume, true), PauseAction::Resume);
    }
}



#[cfg(test)]
mod minimized_screenoff_tests {
    use super::*;

    fn base() -> SystemSnapshot {
        SystemSnapshot {
            notification_state: 0,
            minimized: false,
            screen_off: false,
            ac_online: true,
            locked: false,
            session_connected: true,
        }
    }

    #[test]
    fn minimized_pauses() {
        let s = SystemSnapshot { minimized: true, ..base() };
        let (reasons, action) = decide(&[], &s);
        assert!(reasons.contains(&PauseReason::Minimized));
        assert_eq!(action, PauseAction::PauseKeepFrame);
    }

    #[test]
    fn screen_off_pauses() {
        let s = SystemSnapshot { screen_off: true, ..base() };
        let (reasons, action) = decide(&[], &s);
        assert!(reasons.contains(&PauseReason::ScreenOff));
        assert_eq!(action, PauseAction::PauseKeepFrame);
    }

    #[test]
    fn quns_not_present_counts_as_screen_off() {
        let s = SystemSnapshot { notification_state: QUNS_NOT_PRESENT, ..base() };
        assert!(decide(&[], &s).0.contains(&PauseReason::ScreenOff));
    }

    #[test]
    fn neither_minimized_nor_screen_off_resumes() {
        assert!(decide(&[PauseReason::ScreenOff], &base()).0.is_empty());
    }
}
