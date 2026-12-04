//! GUI agent client: request/response + protocol-3 push. No dialogs, no panics.

use bim_ipc::{Event, PROTOCOL_VERSION, PipeClient, Request, decode, encode, read_frame, write_frame};
use std::time::Duration;

pub const CLIENT_KIND: bim_ipc::ClientKind = bim_ipc::ClientKind::Gui;

pub fn pipe_name() -> String {
    let mut id = 0u32;
    // SAFETY: `id` is valid writable storage; failure yields session 0.
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(
            windows::Win32::System::Threading::GetCurrentProcessId(),
            &mut id,
        );
    }
    format!("bim-wallpaper-{id}")
}

/// One request/response round-trip on a short-lived connection.
pub fn request(req: &Request, timeout: Duration) -> Result<Event, String> {
    let pipe = pipe_name();
    let mut conn = PipeClient::connect(&pipe, timeout).map_err(|e| e.to_string())?;
    let payload = encode(req).map_err(|e| e.to_string())?;
    write_frame(&mut conn, &payload).map_err(|e| e.to_string())?;
    let bytes = read_frame(&mut conn).map_err(|e| e.to_string())?;
    decode(&bytes).map_err(|e| e.to_string())
}

/// `Hello` protocol check; `PROTOCOL_VERSION=3`.
pub fn hello(pid: u32) -> Result<Event, String> {
    request(
        &Request::Hello { pid, kind: CLIENT_KIND, protocol: PROTOCOL_VERSION },
        Duration::from_secs(3),
    )
}

#[allow(dead_code)]
pub fn get_state() -> Result<Event, String> {
    request(&Request::GetState, Duration::from_secs(5))
}

/// Long-lived subscription connection (protocol 3). `emit` is called with
/// `(event_name, json_payload)`. Reconnects forever with backoff; never panics.
pub fn subscribe_loop<F: Fn(&str, serde_json::Value)>(mut emit: F) -> ! {
    let pipe = pipe_name();
    let mut backoff = Duration::from_millis(500);
    loop {
        let _ = subscribe_once(&pipe, &mut emit);
        emit("agent://disconnected", serde_json::json!(null));
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
}

fn subscribe_once<F: Fn(&str, serde_json::Value)>(pipe: &str, emit: &mut F) -> Result<(), String> {
    let mut conn = PipeClient::connect(pipe, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    let payload = encode(&Request::Subscribe { kind: CLIENT_KIND }).map_err(|e| e.to_string())?;
    write_frame(&mut conn, &payload).map_err(|e| e.to_string())?;
    emit("agent://connected", serde_json::json!(null));
    loop {
        let bytes = read_frame(&mut conn).map_err(|e| e.to_string())?;
        let event: Event = decode(&bytes).map_err(|e| e.to_string())?;
        let (name, json) = event_name(&event);
        emit(name, json);
    }
}

fn event_name(event: &Event) -> (&'static str, serde_json::Value) {
    let json = serde_json::to_value(event).unwrap_or(serde_json::json!(null));
    match event {
        Event::StateChanged(_) => ("agent://state-changed", json),
        Event::MonitorChanged(_) => ("agent://monitor-changed", json),
        Event::RendererCrashed { .. } => ("agent://renderer-crashed", json),
        Event::Metrics(_) => ("agent://metrics", json),
        Event::Logs { .. } => ("agent://logs", json),
        Event::Ready { .. } => ("agent://ready", json),
        Event::Error { .. } => ("agent://error", json),
    }
}

