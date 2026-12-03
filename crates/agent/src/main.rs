#![windows_subsystem = "windows"]

//! gent.exe: background owner of renderers and config.

use std::path::PathBuf;

fn main() {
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
    std::process::exit(bim_agent::main_loop::run(cfg_dir, exe));
}

