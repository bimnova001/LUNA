//! Protocol-3 push: a persistent subscription receives `StateChanged`.

use bim_agent::command::Command;
use bim_agent::ipc_server::start_server;
use bim_ipc::{AgentStateDto, ClientKind, Event, PipeClient, Request, decode, encode, read_frame, write_frame};
use std::time::Duration;

#[test]
fn subscribe_receives_ready_then_pushed_state_changed() {
    let name = format!("bim-agent-push-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let _handle = start_server(&name, tx).expect("start");

    // Minimal main loop: register nothing extra; push one StateChanged.
    let worker = std::thread::spawn(move || match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Command::Subscribe { sink, .. }) => {
            let _ = sink.send(Event::StateChanged(AgentStateDto::default()));
        }
        other => panic!("expected Subscribe, got {other:?}"),
    });

    let mut conn = PipeClient::connect(&name, Duration::from_secs(3)).expect("connect");
    let frame = encode(&Request::Subscribe { kind: ClientKind::Gui }).unwrap();
    write_frame(&mut conn, &frame).expect("write subscribe");

    let first: Event = decode(&read_frame(&mut conn).expect("read ready")).expect("decode");
    assert!(matches!(first, Event::Ready { .. }), "got {first:?}");

    let second: Event = decode(&read_frame(&mut conn).expect("read pushed")).expect("decode");
    assert!(matches!(second, Event::StateChanged(_)), "got {second:?}");

    worker.join().expect("worker");
}
