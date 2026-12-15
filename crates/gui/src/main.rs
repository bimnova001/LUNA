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
        .invoke_handler(tauri::generate_handler![
            agent_request,
            agent_state,
            agent_hello,
            read_thumb,
            open_graphics_settings
        ])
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

/// Open Windows' per-app graphics settings so users can choose a GPU for a
/// game. LUNA's own GPU picker only affects wallpaper renderers.
#[tauri::command]
fn open_graphics_settings() -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:display-advancedgraphics")
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Read a thumbnail JPEG from the thumbs dir and return a `data:` URL.
///
/// Avoids relying on Tauri's asset protocol: no extra feature/permission and no
/// scope issues. Only files under `%LOCALAPPDATA%\BIMWallpaper\thumbs` are read.
#[tauri::command]
async fn read_thumb(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || read_thumb_blocking(&path))
        .await
        .map_err(|e| e.to_string())?
}

fn read_thumb_blocking(path: &str) -> Result<String, String> {
    let thumbs_root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("BIMWallpaper")
        .join("thumbs");
    let root = std::fs::canonicalize(&thumbs_root).unwrap_or(thumbs_root);
    let target = std::fs::canonicalize(PathBuf::from(path)).map_err(|e| e.to_string())?;
    if !target.starts_with(&root) {
        return Err("thumbnail path outside thumbs dir".into());
    }
    let data = std::fs::read(&target).map_err(|e| e.to_string())?;
    let mime = match target.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        _ => "image/jpeg",
    };
    Ok(format!("data:{mime};base64,{}", base64_encode(&data)))
}

/// Minimal standard-alphabet base64 (no padding omission), no extra crate.
fn base64_encode(data: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[(n >> 18 & 63) as usize] as char);
        out.push(TBL[(n >> 12 & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
    }
    out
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




#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_encode_matches_reference() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn read_thumb_rejects_path_outside_thumbs_dir() {
        // A path that is not under the thumbs root must be rejected.
        let res = read_thumb_blocking("C:\\Windows\\System32\\drivers\\etc\\hosts");
        assert!(res.is_err());
    }
}
