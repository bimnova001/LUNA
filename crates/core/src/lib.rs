//! Core types shared by agent, renderer and gui. No `unsafe`, no Win32.

pub mod cache;
pub mod config_store;
pub mod fit;
pub mod library;
pub mod logfile;
pub mod monitor;
pub mod types;

pub use fit::Fit;
pub use monitor::{EdidId, MonitorKey, parse_edid};
pub use types::{FpsCap, Language, Settings, Wallpaper};

