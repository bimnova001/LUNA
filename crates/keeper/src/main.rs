//! `keeper.exe --pid <agent_pid> --exe <agent_exe> [--args "..."]`

use bim_keeper::{RestartBudget, wait_for_exit};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() {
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

    let (Some(pid), Some(exe)) = (pid, exe) else {
        log_line("usage: keeper --pid <pid> --exe <exe> [--args \"...\"]");
        std::process::exit(2);
    };

    log_line(&format!("watched pid={pid}"));
    let handle = match unsafe {
        OpenProcess(
            PROCESS_ACCESS_RIGHTS(PROCESS_SYNCHRONIZE.0 | PROCESS_QUERY_LIMITED_INFORMATION.0),
            false,
            pid,
        )
    } {
        Ok(handle) => handle,
        Err(error) => {
            log_line(&format!("cannot open pid={pid}: {error}"));
            std::process::exit(1);
        }
    };

    let code = wait_for_exit(handle);
    log_line(&format!("exited pid={pid} code={code}"));

    let mut budget = RestartBudget::new(Instant::now());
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
            log_line(&format!("restarted pid={}", child.id()));
        }
        Err(error) => {
            log_line(&format!("spawn failed for {}: {error}", exe.display()));
            std::process::exit(1);
        }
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

