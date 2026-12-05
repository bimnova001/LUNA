#![windows_subsystem = "windows"]

//! `keeper.exe --pid <agent_pid> --exe <agent_exe> [--args "..."]`
//!
//! Watches `pid`; when it dies, respawns `exe` with the same arguments and
//! keeps watching. A clean exit (code 0, e.g. a user quitting) is not revived.
//! Restarts are limited to 5 per 10 minutes.

use bim_keeper::{RestartBudget, armed_name, try_acquire_armed, wait_for_exit};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, 
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const EXIT_CLEAN: u32 = 0;

fn main() {
    bim_win::dialogs::suppress_error_dialogs();
    bim_core::logfile::install_panic_hook(log_path());

    let mut pid: Option<u32> = None;
    let mut exe: Option<PathBuf> = None;
    let mut child_args: Vec<String> = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--pid" => pid = args.next().and_then(|value| value.parse().ok()),
            "--exe" => exe = args.next().map(PathBuf::from),
            "--args" => {
                child_args = args
                    .next()
                    .map(|value| value.split_whitespace().map(str::to_string).collect())
                    .unwrap_or_default();
            }
            other => log_line(&format!("ignored argument {other}")),
        }
    }

    let (Some(mut pid), Some(exe)) = (pid, exe) else {
        log_line("usage: keeper --pid <pid> --exe <exe> [--args \"...\"]");
        std::process::exit(2);
    };

    // no-second-keeper-on-revival: single-flight named `Local\bim-keeper-armed-<session>`.
    let session = session_id();
    let _armed = match try_acquire_armed(&armed_name(session)) {
        Some(armed) => armed,
        None => {
            log_line(&format!(
                "another keeper already armed for session {session}; exiting (no second keeper)"
            ));
            return;
        }
    };

    log_line(&format!("watched pid={pid}"));
    let mut budget = RestartBudget::new(Instant::now());

    loop {
        match open(pid) {
            Ok(handle) => {
                let code = wait_for_exit(handle);
                close(handle);
                log_line(&format!("exited pid={pid} code={code}"));
                if code == EXIT_CLEAN {
                    log_line("clean exit; not restarting");
                    return;
                }
            }
            Err(error) => {
                // Already dead: restart right away, without waiting.
                log_line(&format!("cannot open pid={pid}: {error}; restarting now"));
            }
        }

        // Respawn with retry; `may_restart` is consulted once per attempt.
        loop {
            if !budget.may_restart(Instant::now()) {
                log_line(&format!("gave_up restarts={}", budget.restarts));
                std::process::exit(1);
            }
            match Command::new(&exe)
                .args(&child_args)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
            {
                Ok(child) => {
                    pid = child.id();
                    log_line(&format!("restarted pid={pid}"));
                    break;
                }
                Err(error) => {
                    log_line(&format!("spawn failed for {}: {error}", exe.display()));
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            }
        }
    }
}

fn session_id() -> u32 {
    let mut id = 0u32;
    // SAFETY: `id` is valid writable storage; failure yields session 0.
    if unsafe { windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }.is_err() {
        return 0;
    }
    id
}

fn open(pid: u32) -> Result<HANDLE, String> {
    // SAFETY: a failed open yields no handle; success is closed in `close`.
    unsafe {
        OpenProcess(
            PROCESS_ACCESS_RIGHTS(PROCESS_SYNCHRONIZE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0),
            false,
            pid,
        )
    }
    .map_err(|error| error.to_string())
}

fn close(handle: HANDLE) {
    // SAFETY: handle came from `open` and is closed exactly once.
    unsafe {
        let _ = CloseHandle(handle);
    }
}

fn log_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BIM_LOG_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BIMWallpaper").join("logs")
}

fn log_path() -> PathBuf {
    log_dir().join("keeper.log")
}

fn log_line(message: &str) {
    bim_core::logfile::append(&log_path(), message);
}
