//! Tiny file logger: never blocks the render loop, never opens a dialog.

use std::path::PathBuf;
use std::sync::OnceLock;

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

pub fn init() {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = LOG_PATH.set(path);
    log("info", "renderer start");
}

pub fn log_path() -> PathBuf {
    // An explicit log dir wins; the agent passes its own down to renderers.
    if let Some(dir) = std::env::var_os("BIM_LOG_DIR") {
        return PathBuf::from(dir).join("renderer.log");
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BIMWallpaper").join("logs").join("renderer.log")
}

pub fn log(level: &str, message: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!("{stamp} {level} {message}");

    let path = match LOG_PATH.get() {
        Some(path) => path.clone(),
        None => log_path(),
    };
    bim_core::logfile::append(&path, &line);
}

/// Install a panic hook that records the panic instead of letting a debugger
/// dialog appear.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        log("panic", &format!("{payload} at {location}"));
    }));
}

