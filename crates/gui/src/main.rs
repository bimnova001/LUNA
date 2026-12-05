#![windows_subsystem = "windows"]

//! LUNA gui.exe: Tauri 2 shell around the agent IPC; no authoritative state.

mod agent;

use bim_win::dialogs::suppress_error_dialogs;
use std::path::PathBuf;

fn main() {
    suppress_error_dialogs();
    let log_dir = std::env::var_os("BIM_LOG_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("BIMWallpaper").join("logs")))
        .unwrap_or_else(std::env::temp_dir);
    bim_core::logfile::install_panic_hook(log_dir.join("gui.log"));

    if let Err(error) = run(log_dir.clone()) {
        bim_core::logfile::append(&log_dir.join("gui.log"), &format!("fatal: {error}"));
        std::process::exit(2);
    }
}

fn run(_log_dir: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    // Production: `gui.exe` is launched standalone; make sure `agent.exe` is up
    // before any IPC. No-op if an agent already owns the session (single_instance→0).
    ensure_agent();

    tauri::Builder::default().plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // protocol-3 push on a dedicated subscription thread.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                agent::subscribe_loop(|name, payload| {
                    use tauri::Emitter;
                    let _ = handle.emit(name, payload);
                });
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![agent_request, agent_state, agent_hello])
        .run(tauri::generate_context!())?;
    Ok(())
}

/// If no agent answers on the session pipe, spawn the sibling `agent.exe`
/// (no window) and wait briefly for the pipe. Never panic, never dialog.
/// A second agent would exit `0` anyway (`single_instance→0`).
fn ensure_agent() {
    let pid = std::process::id();
    if agent::hello(pid).is_ok() {
        return; // an agent already owns this session
    }

    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("agent.exe")))
        .filter(|p| p.exists());

    let Some(exe) = exe else {
        // No bundled agent beside gui.exe; GUI stays up, IPC reports errors.
        return;
    };

    let mut command = std::process::Command::new(&exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command.spawn();

    // Wait (condition-based, not a fixed sleep) for the pipe, ~5s max.
    for _ in 0..50 {
        if agent::hello(pid).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Send one IPC request to agent.exe; never panic, never dialog.
#[tauri::command]
async fn agent_request(request: serde_json::Value) -> Result<serde_json::Value, String> {
    let req: bim_ipc::Request =
        serde_json::from_value(request).map_err(|e| format!("bad request: {e}"))?;
    let event = tauri::async_runtime::spawn_blocking(move || agent::request(&req, std::time::Duration::from_secs(30)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    serde_json::to_value(event).map_err(|e| e.to_string())
}

#[tauri::command]
async fn agent_state() -> Result<serde_json::Value, String> {
    agent_request(serde_json::json!("GetState")).await
}

#[tauri::command]
async fn agent_hello() -> Result<serde_json::Value, String> {
    let pid = std::process::id();
    let event = tauri::async_runtime::spawn_blocking(move || agent::hello(pid))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    serde_json::to_value(event).map_err(|e| e.to_string())
}


