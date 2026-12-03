//! Fake child process for supervisor/keeper tests.
//!
//! `testkit sleep <ms> [--exit <code>] [--crash]` — sleeps, then exits (or aborts).
//! `testkit hang` — runs until killed.

use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sleep") => sleep_mode(&args[1..]),
        Some("hang") => hang_mode(),
        _ => {
            eprintln!("usage: testkit sleep <ms> [--exit <code>] [--crash] | testkit hang");
            ExitCode::from(2)
        }
    }
}

fn sleep_mode(args: &[String]) -> ExitCode {
    let Some(ms) = args.first().and_then(|s| s.parse::<u64>().ok()) else {
        eprintln!("testkit sleep: first argument must be milliseconds");
        return ExitCode::from(2);
    };

    let mut code: u8 = 0;
    let mut crash = false;
    let mut rest = args[1..].iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--exit" => match rest.next().and_then(|s| s.parse::<u8>().ok()) {
                Some(value) => code = value,
                None => {
                    eprintln!("testkit sleep: --exit needs a code 0-255");
                    return ExitCode::from(2);
                }
            },
            "--crash" => crash = true,
            // spawn_renderer appends pause wiring; a fake child ignores it.
            "--pause-event" => {
                let _ = rest.next();
            }
            "--no-pause-policy" | "--pause-on-battery" | "--no-pause-on-battery"
            | "--pause-on-fullscreen" | "--no-pause-on-fullscreen" | "--pause-on-lock"
            | "--no-pause-on-lock" => {}
            other => {
                eprintln!("testkit sleep: unknown argument {other}");
                return ExitCode::from(2);
            }
        }
    }

    std::thread::sleep(Duration::from_millis(ms));
    if crash {
        std::process::abort();
    }
    ExitCode::from(code)
}

fn hang_mode() -> ExitCode {
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}
