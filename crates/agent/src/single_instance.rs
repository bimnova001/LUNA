//! One agent per Windows session: a named mutex held for the whole run.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, WIN32_ERROR};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// Exit code for a second instance: clean `0` (not an error; no dialog;
/// keeper must not treat it as a crash). Task 6 `single_instance→0`.
pub const SECOND_INSTANCE_EXIT_CODE: i32 = 0;

/// Take the session mutex. `None` means another agent already owns it.
///
/// The returned handle must be kept alive for as long as this process is the
/// agent; dropping it lets a second instance start.
pub fn acquire(session: u32) -> Option<HANDLE> {
    acquire_named(&format!("Local\\bim-wallpaper-agent-{session}"))
}

fn acquire_named(name: &str) -> Option<HANDLE> {
    let name = HSTRING::from(name);
    // SAFETY: the name is a valid NUL-terminated wide string; the handle is
    // closed by the caller when the agent exits.
    unsafe {
        windows::Win32::Foundation::SetLastError(WIN32_ERROR(0));
    };
    let handle = match unsafe { CreateMutexW(None, false, &name) } {
        Ok(handle) => handle,
        Err(_) => return None,
    };
    // CreateMutexW reports the existing mutex through GetLastError; the
    // windows crate surfaces that as a success with ERROR_ALREADY_EXISTS.
    if unsafe { windows::Win32::Foundation::GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        };
        None
    } else {
        Some(handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_fails_until_the_first_is_released() {
        let name = format!("Local\\bim-wallpaper-agent-test-{}", std::process::id());

        let first = acquire_named(&name).expect("first acquire");
        assert!(
            acquire_named(&name).is_none(),
            "a second agent must be refused"
        );

        // SAFETY: we own this handle and release it exactly once.
        unsafe {
            let _ = CloseHandle(first);
        };
        let again = acquire_named(&name).expect("acquire after release");
        // SAFETY: same handle, released once.
        unsafe {
            let _ = CloseHandle(again);
        };
    }
}

