//! Spawning renderers: hidden window, kill-on-close job, pause event.

use crate::job::{KillJob, assign};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, ResetEvent, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows::core::PCWSTR;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("cannot start renderer: {0}")]
    Io(String),
    #[error("win32: {0}")]
    Win32(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpawnRequest {
    pub exe: PathBuf,
    pub args: Vec<String>,
}

pub struct Child {
    pub pid: u32,
    pub handle: HANDLE,
    pub process: std::process::Child,
    pause_event: HANDLE,
}

// SAFETY: the handles are owned by this struct and only used through &self.
unsafe impl Send for Child {}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: both handles were created for this child and are closed once.
        unsafe {
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(self.pause_event);
        }
    }
}

impl Child {
    /// The renderer polls this manual-reset event every frame.
    pub fn set_paused(&self, paused: bool) {
        // SAFETY: `pause_event` is a valid manual-reset event handle.
        unsafe {
            let _ = if paused {
                SetEvent(self.pause_event)
            } else {
                ResetEvent(self.pause_event)
            };
        }
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.process.try_wait(), Ok(None))
    }
}

/// `true` when a renderer would be able to open this instance's pause event.
pub fn open_pause_event(instance: &str) -> bool {
    let name = format!(r"Local\bim-pause-{instance}");
    let wide: Vec<u16> = name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL terminated; the handle is closed immediately.
    match unsafe { windows::Win32::System::Threading::OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(wide.as_ptr())) }
    {
        Ok(handle) => {
            // SAFETY: handle was just opened and is not used again.
            unsafe { let _ = CloseHandle(handle); };
            true
        }
        Err(_) => false,
    }
}

/// Spawn one renderer inside `job`, give it a pause event named after
/// `instance`, and pass that name to the renderer on its command line.
pub fn spawn_renderer(
    job: &KillJob,
    request: &SpawnRequest,
    instance: &str,
) -> Result<Child, SpawnError> {
    let event_name = format!(r"Local\bim-pause-{instance}");
    let wide: Vec<u16> = event_name
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `wide` is NUL terminated; the handle is owned by Child.
    let pause_event = unsafe { CreateEventW(None, true, false, PCWSTR(wide.as_ptr())) }
        .map_err(|e| SpawnError::Win32(e.to_string()))?;

    let mut command = Command::new(&request.exe);
    command.args(&request.args);
    command.arg("--pause-event").arg(&event_name);
    command.creation_flags(CREATE_NO_WINDOW);

    let process = match command.spawn() {
        Ok(process) => process,
        Err(error) => {
            // SAFETY: the event handle is owned here and not used again.
            unsafe { let _ = CloseHandle(pause_event); };
            return Err(SpawnError::Io(error.to_string()));
        }
    };
    let pid = process.id();

    // SAFETY: `pid` belongs to the process we just spawned.
    let handle = match unsafe {
        OpenProcess(
            PROCESS_ACCESS_RIGHTS(PROCESS_SET_QUOTA.0 | PROCESS_TERMINATE.0 | PROCESS_SYNCHRONIZE.0),
            false,
            pid,
        )
    } {
        Ok(handle) => handle,
        Err(error) => {
            let mut process = process;
            let _ = process.kill();
            // SAFETY: the event handle is owned here and not used again.
            unsafe { let _ = CloseHandle(pause_event); };
            return Err(SpawnError::Win32(error.to_string()));
        }
    };

    if let Err(error) = assign(job, handle) {
        let mut process = process;
        let _ = process.kill();
        // SAFETY: both handles are owned here and not used again.
        unsafe {
            let _ = CloseHandle(handle);
            let _ = CloseHandle(pause_event);
        }
        return Err(SpawnError::Win32(error.to_string()));
    }

    Ok(Child {
        pid,
        handle,
        process,
        pause_event,
    })
}



