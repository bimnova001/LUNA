//! LUNA gui.exe: Tauri 2 shell around the agent IPC; no authoritative state.

use bim_win::dialogs::suppress_error_dialogs;

fn main() {
    suppress_error_dialogs();
    let log_dir = std::env::var_os("BIM_LOG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| std::path::PathBuf::from(p).join("BIMWallpaper").join("logs")))
        .unwrap_or_else(std::env::temp_dir);
    bim_core::logfile::install_panic_hook(log_dir.join("gui.log"));

    if let Err(error) = run() {
        bim_core::logfile::append(&log_dir.join("gui.log"), &format!("fatal: {error}"));
        std::process::exit(2);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![agent_request, agent_state])
        .run(tauri::generate_context!())?;
    Ok(())
}

/// Send one IPC request to agent.exe; never panic, never dialog.
#[tauri::command]
async fn agent_request(request: serde_json::Value) -> Result<serde_json::Value, String> {
    let req: bim_ipc::Request =
        serde_json::from_value(request).map_err(|e| format!("bad request: {e}"))?;
    let pipe = bim_agent_pipe();
    let event = tauri::async_runtime::spawn_blocking(move || {
        bim_ipc::client::request(&pipe, &req, std::time::Duration::from_secs(5))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    serde_json::to_value(event).map_err(|e| e.to_string())
}

#[tauri::command]
async fn agent_state() -> Result<serde_json::Value, String> {
    agent_request(serde_json::json!("GetState")).await
}

fn bim_agent_pipe() -> String {
    // session-scoped pipe, same as agent.exe
    let mut id = 0u32;
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(
            windows::Win32::System::Threading::GetCurrentProcessId(),
            &mut id,
        );
    }
    format!("bim-wallpaper-{id}")
}
