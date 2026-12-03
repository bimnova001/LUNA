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
    loop {
        let Ok(mut conn) = server.accept(Duration::from_millis(500)) else {
            continue;
        };
        let Ok(bytes) = read_frame(&mut conn) else {
            continue;
        };
        let Ok(request) = decode::<Request>(&bytes) else {
            let _ = write_frame(
                &mut conn,
                &encode(&Event::Error {
                    detail: "malformed request".to_string(),
                }),
            );
            continue;
        };

        let (reply_tx, reply_rx) = std::sync::mpsc::channel();
        if tx
            .send(Command::FromPipe {
                request,
                reply: reply_tx,
            })
            .is_err()
        {
            return;
        }
        match reply_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(event) => {
                let _ = write_frame(&mut conn, &encode(&event));
            }
            Err(_) => {
                let _ = write_frame(
                    &mut conn,
                    &encode(&Event::Error {
                        detail: "agent did not answer in time".to_string(),
                    }),
                );
            }
        }
    }
}
