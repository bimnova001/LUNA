//! Agent pause control through a named event (no IPC on the render loop).

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::core::PCWSTR;

pub struct PauseEvent {
    handle: HANDLE,
}

// SAFETY: the handle is owned by this struct and only used through &self.
unsafe impl Send for PauseEvent {}

impl PauseEvent {
    /// `None` when the agent has not created the event (yet); the caller logs it
    /// once and keeps playing.
    pub fn open(name: &str) -> Option<Self> {
        let wide: Vec<u16> = name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is NUL terminated; the handle is owned by PauseEvent.
        match unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(wide.as_ptr())) } {
            Ok(handle) => Some(Self { handle }),
            Err(_) => None,
        }
    }

    /// Manual-reset event: set = paused, reset = playing.
    pub fn is_paused(&self) -> bool {
        // SAFETY: `handle` is a valid event handle for the life of `self`.
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for PauseEvent {
    fn drop(&mut self) {
        // SAFETY: the handle is owned here and closed exactly once.
        unsafe { let _ = CloseHandle(self.handle); };
    }
}

#[cfg(test)]
mod tests {
    use super::PauseEvent;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};
    use windows::core::PCWSTR;

    #[test]
    fn reads_the_state_of_a_named_event() {
        let name = format!(r"Local\bim-pause-unit-{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let owner = unsafe { CreateEventW(None, true, false, PCWSTR(wide.as_ptr())) }
            .expect("create event");

        let event = PauseEvent::open(&name).expect("open event");
        assert!(!event.is_paused(), "starts playing");

        unsafe { SetEvent(owner).expect("set") };
        assert!(event.is_paused(), "set means paused");

        drop(event);
        // SAFETY: owner was created above and is closed once.
        unsafe { let _ = CloseHandle(owner); };
    }

    #[test]
    fn unknown_event_is_none() {
        assert!(PauseEvent::open(r"Local\bim-pause-does-not-exist").is_none());
    }
}

