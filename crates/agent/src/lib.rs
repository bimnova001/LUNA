//! Agent library: pure state machine plus the Win32 shell around it.

pub mod autostart;
pub mod backoff;
pub mod clients;
pub mod command;
pub mod desired;
pub mod i18n;
pub mod ipc_server;
pub mod job;
pub mod main_loop;
pub mod single_instance;
pub mod spawn;
pub mod state;
pub mod tray;

