//! The agent's pipe server must forward a request to the main loop and write
//! the answer back to the client.

use bim_agent::command::Command;
use bim_ipc::{
    AgentStateDto, Event, PipeClient, Request, decode, read_frame, write_frame,
};
use std::time::Duration;

#[test]
fn ipc_server_forwards_request_to_the_main_loop() {
    let name = format!("bim-agent-test-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let _handle = bim_agent::ipc_server::start_server(&name, tx).expect("start");

    let worker = std::thread::spawn(move || match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Command::FromPipe { request, reply }) => {
            assert!(matches!(request, Request::GetState));
            reply
                .send(Event::StateChanged(AgentStateDto::default()))
                .expect("send reply");
        }
        Ok(other) => panic!("unexpected command: {other:?}"),
        Err(error) => panic!("no command reached the main loop: {error}"),
    });

    let reply =
        bim_ipc::client::request(&name, &Request::GetState, Duration::from_secs(3)).expect("reply");
    assert!(matches!(reply, Event::StateChanged(_)));
    worker.join().expect("worker");
}

#[test]
fn malformed_frame_gets_an_error_reply() {
    let name = format!("bim-agent-bad-{}", std::process::id());
    let (tx, _rx) = std::sync::mpsc::channel();
    let _handle = bim_agent::ipc_server::start_server(&name, tx).expect("start");

    let mut conn = PipeClient::connect(&name, Duration::from_secs(3)).expect("connect");
    write_frame(&mut conn, b"not json").expect("write");
    let event: Event = decode(&read_frame(&mut conn).expect("read")).expect("decode");
    assert!(matches!(event, Event::Error { .. }), "got {event:?}");
}

#[test]
fn server_survives_a_client_that_hangs_up() {
    let name = format!("bim-agent-drop-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let _handle = bim_agent::ipc_server::start_server(&name, tx).expect("start");

    // Connect and leave without writing anything.
    drop(PipeClient::connect(&name, Duration::from_secs(3)).expect("connect"));
    // A real request afterwards must still be served.
    let worker = std::thread::spawn(move || {
        if let Ok(Command::FromPipe { reply, .. }) = rx.recv_timeout(Duration::from_secs(5)) {
            let _ = reply.send(Event::StateChanged(AgentStateDto::default()));
        }
    });
    let reply =
        bim_ipc::client::request(&name, &Request::GetState, Duration::from_secs(5)).expect("reply");
    assert!(matches!(reply, Event::StateChanged(_)));
    worker.join().expect("worker");
}

#[test]
fn server_survives_a_client_that_connects_and_never_writes() {
    let name = format!("bim-agent-hang-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let _handle = bim_agent::ipc_server::start_server(&name, tx).expect("start");

    // Connect and stay silent, holding the connection open.
    let _silent = PipeClient::connect(&name, Duration::from_secs(3)).expect("connect");

    // A second client must still be served on another instance.
    let worker = std::thread::spawn(move || {
        if let Ok(Command::FromPipe { reply, .. }) = rx.recv_timeout(Duration::from_secs(5)) {
            let _ = reply.send(Event::StateChanged(AgentStateDto::default()));
        }
    });
    let reply =
        bim_ipc::client::request(&name, &Request::GetState, Duration::from_secs(5)).expect("reply");
    assert!(matches!(reply, Event::StateChanged(_)));
    worker.join().expect("worker");
}

#[test]
fn pipe_name_is_session_scoped() {
    assert!(bim_agent::ipc_server::pipe_name().starts_with("bim-wallpaper-"));
}

