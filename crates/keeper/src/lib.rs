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

/// Named single-flight event for `no-second-keeper-on-revival` (Task 5).
/// Named object `Local\bim-keeper-armed-<session>`.
pub fn armed_name(session: u32) -> String {
    format!("Local\\bim-keeper-armed-{session}")
}

/// A held named mutex proving this process is the armed keeper for a session.
/// Released (and re-acquirable) when dropped.
pub struct Armed(HANDLE);

impl Drop for Armed {
    fn drop(&mut self) {
        // SAFETY: handle owned, closed exactly once.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// Try to become the single armed keeper for `name`. `None` if another
/// process already holds it (`ERROR_ALREADY_EXISTS`) or creation fails.
pub fn try_acquire_armed(name: &str) -> Option<Armed> {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError, WIN32_ERROR};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: reset last-error before the call.
    unsafe { SetLastError(WIN32_ERROR(0)) };
    // SAFETY: name is a valid NUL-terminated UTF-16 buffer; no inherit.
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(wide.as_ptr())) }.ok()?;
    // SAFETY: reading last-error immediately after the call.
    let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if already {
        // SAFETY: we own this handle reference.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        }
        return None;
    }
    Some(Armed(handle))
}

#[cfg(test)]
mod tests {
    use super::{MAX_RESTARTS, RestartBudget, armed_name, try_acquire_armed};
    use std::time::{Duration, Instant};

    #[test]
    fn armed_name_is_local_bim_keeper_armed_session() {
        assert_eq!(armed_name(3), "Local\\bim-keeper-armed-3");
    }

    #[test]
    fn second_acquire_while_held_fails_and_reacquire_after_drop_succeeds() {
        let name = armed_name(u32::MAX); // unique-ish; not used elsewhere
        // Ensure clean slate from any prior run.
        drop(try_acquire_armed(&name));

        let first = try_acquire_armed(&name);
        assert!(first.is_some(), "first keeper must arm");
        let second = try_acquire_armed(&name);
        assert!(second.is_none(), "a second keeper must NOT arm while one is held (single-flight)");
        assert!(first.is_some(), "first stays armed");

        drop(first);
        let again = try_acquire_armed(&name);
        assert!(again.is_some(), "after the first keeper exits, another may arm");
    }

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
