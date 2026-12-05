#![windows_subsystem = "windows"]

//! agent.exe: background owner of renderers and config.

use std::path::PathBuf;

fn main() {
    bim_win::dialogs::suppress_error_dialogs();
    bim_win::dpi::set_per_monitor_dpi();
    let cfg_dir = match std::env::var_os("BIM_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let base = std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            base.join("BIMWallpaper")
        }
    };
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agent.exe"));
    bim_core::logfile::install_panic_hook(bim_agent::main_loop::agent_log_path());
    std::process::exit(bim_agent::main_loop::run(cfg_dir, exe));
}
