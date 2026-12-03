//! Agent pipe server: one request per connection, answered by the main loop.

use crate::command::Command;
use bim_ipc::{Event, PipeServer, Request, decode, encode, read_frame, write_frame};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::GetCurrentProcessId;

/// The session id scopes the pipe and mutex to this logged-in user.
pub fn session_id() -> u32 {
    let mut id = 0u32;
    // SAFETY: `id` is valid writable storage for the call.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }.is_err() {
        return 0;
    }
    id
}

pub fn pipe_name() -> String {
    format!("bim-wallpaper-{}", session_id())
}

pub fn start_server(name: &str, tx: Sender<Command>) -> std::io::Result<JoinHandle<()>> {
    let server = PipeServer::bind(name)?;
    Ok(std::thread::spawn(move || serve(server, tx)))
}

fn serve(server: PipeServer, tx: Sender<Command>) {
    let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    loop {
        let Ok(mut conn) = server.accept(Duration::from_millis(500)) else {
            continue;
        };
        // A client that connects and never writes must not block the others.
        if connections.load(std::sync::atomic::Ordering::Relaxed) >= MAX_CONNECTIONS {
            let _ = send_event(
                &mut conn,
                Event::Error {
                    detail: "too many connections".to_string(),
                },
            );
            continue;
        }
        connections.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tx = tx.clone();
        let connections = connections.clone();
        std::thread::spawn(move || {
            let _ = serve_one(conn, &tx);
            connections.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
}

/// Longest one connection may block; the server keeps accepting regardless.
const MAX_CONNECTIONS: usize = 16;

fn serve_one(mut conn: bim_ipc::PipeConn, tx: &Sender<Command>) -> std::io::Result<()> {
    let Ok(bytes) = read_frame(&mut conn) else {
        return Ok(());
    };
    let Ok(request) = decode::<Request>(&bytes) else {
        let _ = send_event(
            &mut conn,
            Event::Error {
                detail: "malformed request".to_string(),
            },
        );
        return Ok(());
    };

    // Protocol 3 persistent subscription: keep this connection and push events.
    if let Request::Subscribe { kind } = request {
        let (event_tx, event_rx) = std::sync::mpsc::channel::<Event>();
        if tx.send(Command::Subscribe { kind, sink: event_tx }).is_err() {
            return Ok(());
        }
        // Ack, then replay current state is done by the main loop on register.
        send_event(
            &mut conn,
            Event::Ready { version: env!("CARGO_PKG_VERSION").to_string() },
        )?;
        while let Ok(event) = event_rx.recv() {
            if send_event(&mut conn, event).is_err() {
                break;
            }
        }
        return Ok(());
    }

    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    if tx
        .send(Command::FromPipe {
            request,
            reply: reply_tx,
        })
        .is_err()
    {
        return Ok(());
    }
    match reply_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(event) => send_event(&mut conn, event)?,
        Err(_) => {
            let _ = send_event(
                &mut conn,
                Event::Error {
                    detail: "agent did not answer in time".to_string(),
                },
            );
        }
    }
    Ok(())
}

fn send_event(conn: &mut bim_ipc::PipeConn, event: Event) -> std::io::Result<()> {
    // Serialization cannot fail for our own DTOs; never emit an empty frame.
    let payload = encode(&event).map_err(|e| std::io::Error::other(e.to_string()))?;
    write_frame(conn, &payload)
}
