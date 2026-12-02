//! Keeper: a one-shot watchdog that wakes the agent when it dies.
//!
//! The GUI starts `keeper.exe --pid <agent> --exe <agent.exe>`; the keeper waits
//! for the agent to exit and spawns it once more, respecting a restart budget so
//! a crash loop cannot spin forever.

use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};

pub const MAX_RESTARTS: u32 = 5;
pub const WINDOW: Duration = Duration::from_secs(600);

/// Block until `handle` is signalled, then report its exit code.
pub fn wait_for_exit(handle: HANDLE) -> u32 {
    let mut code = 0u32;
    // SAFETY: the handle is owned by the caller and valid for the call.
    unsafe {
        let _ = WaitForSingleObject(handle, INFINITE);
        let _ = GetExitCodeProcess(handle, &mut code);
    }
    code
}

#[derive(Debug, Clone, Copy)]
pub struct RestartBudget {
    pub started: Instant,
    pub restarts: u32,
}

impl RestartBudget {
    pub fn new(now: Instant) -> Self {
        Self {
            started: now,
            restarts: 0,
        }
    }

    /// Count one restart, or refuse once the budget for this window is spent.
    pub fn may_restart(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.started) > WINDOW {
            self.started = now;
            self.restarts = 0;
        }
        if self.restarts >= MAX_RESTARTS {
            return false;
        }
        self.restarts += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_RESTARTS, RestartBudget};
    use std::time::{Duration, Instant};

    #[test]
    fn budget_allows_five_restarts_then_gives_up() {
        let t0 = Instant::now();
        let mut budget = RestartBudget::new(t0);
        for i in 0..MAX_RESTARTS {
            assert!(
                budget.may_restart(t0 + Duration::from_secs(i as u64)),
                "restart {i} must be allowed"
            );
        }
        assert!(!budget.may_restart(t0 + Duration::from_secs(10)));
        assert_eq!(budget.restarts, MAX_RESTARTS);
    }

    #[test]
    fn window_resets_the_budget() {
        let t0 = Instant::now();
        let mut budget = RestartBudget::new(t0);
        for i in 0..MAX_RESTARTS {
            assert!(budget.may_restart(t0 + Duration::from_secs(i as u64)));
        }
        assert!(budget.may_restart(t0 + Duration::from_secs(601)));
        assert_eq!(budget.restarts, 1);
    }
}
