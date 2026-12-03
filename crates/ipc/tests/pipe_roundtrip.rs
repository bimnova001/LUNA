use bim_ipc::{
    ClientKind, Event, PROTOCOL_VERSION, PipeClient, PipeServer, Request, decode, encode, read_frame, write_frame,
};
use std::time::Duration;

#[test]
fn client_and_server_exchange_frames() {
    let name = format!("bim-test-roundtrip-{}", std::process::id());
    let server = PipeServer::bind(&name).expect("bind");

    let worker = std::thread::spawn(move || {
        let mut conn = server.accept(Duration::from_secs(5)).expect("accept");
        let request: Request = decode(&read_frame(&mut conn).expect("read")).expect("decode");
        assert!(matches!(request, Request::Hello { pid: 42, .. }));
        write_frame(&mut conn, &encode(&Event::Ready { version: "test".into() }).unwrap()).expect("write");
    });

    let mut client = PipeClient::connect(&name, Duration::from_secs(5)).expect("connect");
    write_frame(&mut client, &encode(&Request::Hello { pid: 42, kind: ClientKind::Gui, protocol: PROTOCOL_VERSION }).unwrap()).expect("write");
    let event: Event = decode(&read_frame(&mut client).expect("read")).expect("decode");

    assert!(matches!(event, Event::Ready { .. }));
    worker.join().expect("worker");
}

#[test]
fn accept_times_out_without_client() {
    let name = format!("bim-test-timeout-{}", std::process::id());
    let server = PipeServer::bind(&name).expect("bind");
    let err = server
        .accept(Duration::from_millis(200))
        .expect_err("must time out");
    assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
}


