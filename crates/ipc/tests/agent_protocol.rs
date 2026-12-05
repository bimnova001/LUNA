//! Agent protocol v2: typed requests, typed events, and the client helper.

use bim_core::types::Settings;
use bim_ipc::{
    ClientError, ClientKind, Event, PipeServer, Request, decode, encode, read_frame, write_frame,
};
use std::time::Duration;

#[test]
fn client_request_reaches_the_server_and_gets_a_reply() {
    let name = format!("bim-proto-{}", std::process::id());
    let server = PipeServer::bind(&name).expect("bind");
    let worker = std::thread::spawn(move || {
        let mut conn = server.accept(Duration::from_secs(5)).expect("accept");
        let request: Request = decode(&read_frame(&mut conn).unwrap()).unwrap();
        assert!(matches!(request, Request::SetSettings { .. }));
        write_frame(&mut conn, &encode(&Event::Ready { version: "test".into() }).unwrap()).unwrap();
    });

    let reply = bim_ipc::client::request(
        &name,
        &Request::SetSettings {
            settings: serde_json::to_value(Settings::default()).unwrap(),
        },
        Duration::from_secs(5),
    )
    .expect("reply");
    assert_eq!(reply, Event::Ready { version: "test".into() });
    worker.join().expect("worker");
}

#[test]
fn protocol_version_mismatch_is_representable() {
    let hello = Request::Hello {
        pid: 1,
        kind: ClientKind::Gui,
        protocol: 1,
    };
    let back: Request = decode(&encode(&hello).unwrap()).unwrap();
    assert_eq!(back, hello);
}

#[test]
fn request_to_a_dead_pipe_returns_an_error_not_a_panic() {
    let error = bim_ipc::client::request(
        "bim-does-not-exist-xyz",
        &Request::GetState,
        Duration::from_millis(300),
    );
    assert!(matches!(error, Err(ClientError::Connect(_))), "got {error:?}");
}

#[test]
fn state_event_roundtrips_with_library_and_renderers() {
    let mut state = bim_ipc::AgentStateDto::default();
    state.renderers.push(bim_ipc::RendererStatusDto {
        monitor: r"\\.\DISPLAY1".to_string(),
        state: bim_ipc::RendererStateDto::Running,
        pid: Some(4321),
        attempt: 1,
        blacklisted: false,
    });
    state.monitors.push(bim_ipc::MonitorDto {
        key: bim_core::MonitorKey {
            edid: None,
            device_id: None,
            device_name: r"\\.\DISPLAY1".to_string(),
            adapter_luid: 0,
        },
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
        dpi: 96,
    });

    let event = Event::StateChanged(state.clone());
    assert_eq!(decode::<Event>(&encode(&event).unwrap()).unwrap(), event);
}


