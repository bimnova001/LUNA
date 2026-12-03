//! The agent's single-threaded state machine: `Command` in, `Action` out.
//!
//! `apply` never touches the disk, the registry or child processes. The main
//! loop performs the I/O described by the returned actions and feeds results
//! back as new commands.

use crate::backoff::{RestartPolicy, classify, next_delay};
use crate::desired::{DesiredRenderer, Rect, plan};
use crate::state::{AgentState, monitor_label};
use bim_core::config_store::Assignment;
use bim_core::library;
use bim_core::monitor::MonitorKey;
use bim_core::types::Wallpaper;
use bim_ipc::{
    Event, MetricsSnapshot, MonitorDto, PROTOCOL_VERSION, RendererMetrics, RendererStateDto,
    RendererStatusDto, Request,
};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;
use uuid::Uuid;

/// Crashes of the same wallpaper before it is blacklisted (design §5.4).
pub const BLACKLIST_AFTER: u32 = 3;

#[derive(Debug, Clone)]
pub struct StartSpec {
    pub monitor: MonitorKey,
    pub rect: Rect,
    pub path: PathBuf,
    pub instance: String,
}

#[derive(Debug)]
pub enum Command {
    FromPipe {
        request: Request,
        reply: Sender<Event>,
    },
    Tick {
        now: Instant,
    },
    RendererExited {
        monitor: MonitorKey,
        code: Option<i32>,
        now: Instant,
    },
    RendererMetrics {
        monitor: MonitorKey,
        snapshot: MetricsSnapshot,
    },
    MonitorsChanged(Vec<MonitorDto>),
    /// Result of the main loop's `Action::Import`.
    Imported {
        wallpapers: Vec<Wallpaper>,
        errors: Vec<String>,
    },
    /// Internal note from the I/O layer (renderer error, import failure...).
    Log(String),
    TraySetSpanning(bool),
    TrayPause,
    TrayResume,
    TrayQuit,
}

#[derive(Debug)]
pub enum Action {
    StartRenderers(Vec<StartSpec>),
    StopRenderer(MonitorKey),
    SetPaused(bool),
    Persist,
    Broadcast(Vec<Event>),
    Reply(Event),
    /// Import runs in the main loop; the result comes back as `Command::Imported`.
    Import {
        paths: Vec<PathBuf>,
        reply: Sender<Event>,
    },
    ReadLogs {
        tail_lines: u32,
        reply: Sender<Event>,
    },
    Log(String),
    Exit,
}

pub fn crash_count(state: &AgentState) -> u32 {
    library::crash_count(&state.config.library)
}

pub fn apply(state: &mut AgentState, command: Command) -> Vec<Action> {
    match command {
        Command::FromPipe { request, reply } => handle_request(state, request, reply),
        Command::Tick { now } => tick(state, now),
        Command::RendererExited {
            monitor,
            code,
            now,
        } => handle_exit(state, &monitor, code, now),
        Command::RendererMetrics { monitor, snapshot } => {
            let label = monitor_label(&monitor);
            state.metrics.insert(label.clone(), snapshot.clone());
            vec![Action::Broadcast(vec![Event::Metrics(vec![
                RendererMetrics {
                    monitor: label,
                    snapshot,
                },
            ])])]
        }
        Command::MonitorsChanged(monitors) => {
            state.monitors = monitors.clone();
            let mut actions = vec![Action::Broadcast(vec![Event::MonitorChanged(monitors)])];
            actions.extend(reconcile(state, None));
            actions
        }
        Command::Imported { wallpapers, errors } => handle_imported(state, wallpapers, errors),
        Command::Log(message) => vec![Action::Log(message)],
        Command::TraySetSpanning(enabled) => {
            state.config.settings.spanning = enabled;
            let mut actions = vec![Action::Persist];
            actions.extend(reconcile(state, None));
            actions.push(Action::Broadcast(vec![Event::State(state.to_dto())]));
            actions
        }
        Command::TrayPause => set_paused(state, true),
        Command::TrayResume => set_paused(state, false),
        Command::TrayQuit => vec![Action::Exit],
    }
}

fn handle_request(state: &mut AgentState, request: Request, reply: Sender<Event>) -> Vec<Action> {
    match request {
        Request::Hello { protocol, .. } => {
            if protocol != PROTOCOL_VERSION {
                vec![send_reply(
                    reply,
                    Event::Error {
                        detail: format!(
                            "protocol version {protocol} is not supported (agent speaks {PROTOCOL_VERSION})"
                        ),
                    },
                )]
            } else {
                vec![send_reply(reply, ready_event())]
            }
        }
        Request::GetState => vec![send_reply(reply, Event::State(state.to_dto()))],
        Request::GetMetrics => {
            let metrics = state
                .metrics
                .iter()
                .map(|(monitor, snapshot)| RendererMetrics {
                    monitor: monitor.clone(),
                    snapshot: snapshot.clone(),
                })
                .collect();
            vec![send_reply(reply, Event::Metrics(metrics))]
        }
        Request::ImportVideos { paths } => vec![Action::Import { paths, reply }],
        Request::RemoveWallpaper { id } => {
            library::remove(&mut state.config.library, id);
            for assignment in &mut state.config.assignments {
                if assignment.wallpaper == Some(id) {
                    assignment.wallpaper = None;
                }
            }
            if state.config.spanning.wallpaper == Some(id) {
                state.config.spanning.wallpaper = None;
            }
            changed(state, reply)
        }
        Request::Assign { monitor, wallpaper } => {
            match state
                .config
                .assignments
                .iter_mut()
                .find(|existing| existing.monitor.matches(&monitor))
            {
                Some(existing) => existing.wallpaper = wallpaper,
                None => state.config.assignments.push(Assignment {
                    monitor,
                    wallpaper,
                }),
            }
            changed(state, reply)
        }
        Request::SetSpanning { wallpaper } => {
            state.config.spanning.wallpaper = wallpaper;
            state.config.settings.spanning = wallpaper.is_some();
            changed(state, reply)
        }
        Request::SetSettings { settings } => {
            state.config.settings = settings;
            changed(state, reply)
        }
        Request::Pause => {
            let mut actions = set_paused(state, true);
            actions.push(send_reply(reply, Event::State(state.to_dto())));
            actions
        }
        Request::Resume => {
            let mut actions = set_paused(state, false);
            actions.push(send_reply(reply, Event::State(state.to_dto())));
            actions
        }
        Request::GetLogs { tail_lines } => vec![Action::ReadLogs { tail_lines, reply }],
        Request::Shutdown => vec![send_reply(reply, ready_event()), Action::Exit],
    }
}

fn ready_event() -> Event {
    Event::Ready {
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// Answer the requesting client now; the returned action records what was sent.
fn send_reply(channel: Sender<Event>, event: Event) -> Action {
    let _ = channel.send(event.clone());
    Action::Reply(event)
}

/// Persist, re-plan, and answer the requester with the new state.
fn changed(state: &mut AgentState, reply: Sender<Event>) -> Vec<Action> {
    let mut actions = vec![Action::Persist];
    actions.extend(reconcile(state, None));
    actions.push(send_reply(reply, Event::State(state.to_dto())));
    actions
}

fn set_paused(state: &mut AgentState, paused: bool) -> Vec<Action> {
    state.paused = paused;
    vec![
        Action::SetPaused(paused),
        Action::Broadcast(vec![Event::State(state.to_dto())]),
    ]
}

fn handle_imported(
    state: &mut AgentState,
    wallpapers: Vec<Wallpaper>,
    errors: Vec<String>,
) -> Vec<Action> {
    let mut actions = Vec::new();
    for wallpaper in wallpapers {
        if !library::insert(&mut state.config.library, wallpaper) {
            actions.push(Action::Log("import skipped: file already in library".to_string()));
        }
    }
    for error in errors {
        actions.push(Action::Log(format!("import failed: {error}")));
    }
    actions.push(Action::Persist);
    actions.push(Action::Broadcast(vec![Event::State(state.to_dto())]));
    actions
}

fn handle_exit(
    state: &mut AgentState,
    monitor: &MonitorKey,
    code: Option<i32>,
    now: Instant,
) -> Vec<Action> {
    let label = monitor_label(monitor);
    let Some(status) = state
        .renderers
        .iter()
        .find(|renderer| renderer.monitor == label)
        .cloned()
    else {
        return vec![Action::Log(format!(
            "renderer exit reported for unknown monitor {label}"
        ))];
    };

    let mut actions = vec![Action::StopRenderer(monitor.clone())];
    state.renderers.retain(|renderer| renderer.monitor != label);
    state.metrics.remove(&label);

    if classify(code) {
        state.policies.remove(&label);
        state.retry_at.remove(&label);
        return actions;
    }

    let attempt = status.attempt.saturating_add(1);
    let wallpaper_id = assignment_for(state, monitor);
    let blacklisted = wallpaper_id
        .is_some_and(|id| library::bump_crash(&mut state.config.library, id, BLACKLIST_AFTER));

    if blacklisted {
        state.policies.remove(&label);
        state.retry_at.remove(&label);
        state.renderers.push(RendererStatusDto {
            monitor: label.clone(),
            state: RendererStateDto::Stopped,
            pid: None,
            attempt,
            blacklisted: true,
        });
        actions.push(Action::Persist);
        actions.push(Action::Log(format!(
            "wallpaper on {label} blacklisted after {BLACKLIST_AFTER} crashes"
        )));
        actions.push(Action::Broadcast(vec![Event::RendererCrashed {
            monitor: label,
            attempt,
            blacklisted: true,
        }]));
        return actions;
    }

    let policy = state
        .policies
        .entry(label.clone())
        .or_insert_with(|| RestartPolicy::fresh(now));
    match next_delay(policy, now) {
        Some(delay) => {
            state.retry_at.insert(label.clone(), now + delay);
            state.renderers.push(RendererStatusDto {
                monitor: label.clone(),
                state: RendererStateDto::Stopped,
                pid: None,
                attempt,
                blacklisted: false,
            });
            actions.push(Action::Broadcast(vec![Event::RendererCrashed {
                monitor: label,
                attempt,
                blacklisted: false,
            }]));
        }
        None => {
            state.renderers.push(RendererStatusDto {
                monitor: label.clone(),
                state: RendererStateDto::GaveUp,
                pid: None,
                attempt,
                blacklisted: false,
            });
            actions.push(Action::Log(format!(
                "renderer on {label} gave up after 5 restarts in 10 minutes"
            )));
        }
    }
    actions
}

fn tick(state: &mut AgentState, now: Instant) -> Vec<Action> {
    if state.paused {
        return Vec::new();
    }
    let due: Vec<String> = state
        .retry_at
        .iter()
        .filter(|(_, at)| **at <= now)
        .map(|(label, _)| label.clone())
        .collect();

    let mut actions = Vec::new();
    for label in due {
        state.retry_at.remove(&label);
        actions.extend(reconcile(state, Some(&label)));
    }
    actions
}

/// Diff the planned renderer set against the live one.
fn reconcile(state: &mut AgentState, only: Option<&str>) -> Vec<Action> {
    let planned: Vec<DesiredRenderer> = plan(
        &state.config.settings,
        &state.monitors,
        &state.config.assignments,
        &state.config.spanning,
        &state.config.library,
    )
    .into_iter()
    .filter(|entry| {
        only.is_none_or(|label| monitor_label(&entry.monitor) == label)
    })
    .collect();

    let mut actions = Vec::new();

    let stale: Vec<String> = state
        .renderers
        .iter()
        .map(|renderer| renderer.monitor.clone())
        .filter(|label| only.is_none_or(|wanted| wanted == label))
        .filter(|label| {
            !planned
                .iter()
                .any(|entry| &monitor_label(&entry.monitor) == label)
        })
        .collect();
    for label in stale {
        actions.push(Action::StopRenderer(key_for_label(state, &label)));
        state.renderers.retain(|renderer| renderer.monitor != label);
        state.retry_at.remove(&label);
        state.policies.remove(&label);
    }

    if state.paused {
        return actions;
    }

    let mut specs = Vec::new();
    for entry in &planned {
        let label = monitor_label(&entry.monitor);
        let Some(path) = entry.path.clone() else {
            // Nothing playable: no renderer, the desktop shows through.
            if state.renderers.iter().any(|renderer| renderer.monitor == label) {
                actions.push(Action::StopRenderer(key_for_label(state, &label)));
                state.renderers.retain(|renderer| renderer.monitor != label);
            }
            continue;
        };
        let already = state.renderers.iter().any(|renderer| {
            renderer.monitor == label
                && matches!(
                    renderer.state,
                    RendererStateDto::Starting | RendererStateDto::Running
                )
        });
        if already {
            continue;
        }
        let instance = format!("{}-{}", sanitize(&label), Uuid::new_v4().simple());
        specs.push(StartSpec {
            monitor: entry.monitor.clone(),
            rect: entry.rect,
            path,
            instance,
        });
        upsert_status(
            state,
            RendererStatusDto {
                monitor: label.clone(),
                state: RendererStateDto::Starting,
                pid: None,
                attempt: state.policies.get(&label).map_or(0, |policy| policy.attempts),
                blacklisted: false,
            },
        );
        state.retry_at.remove(&label);
    }
    if !specs.is_empty() {
        actions.push(Action::StartRenderers(specs));
    }
    actions
}

fn upsert_status(state: &mut AgentState, status: RendererStatusDto) {
    match state
        .renderers
        .iter_mut()
        .find(|existing| existing.monitor == status.monitor)
    {
        Some(existing) => *existing = status,
        None => state.renderers.push(status),
    }
}

fn assignment_for(state: &AgentState, monitor: &MonitorKey) -> Option<Uuid> {
    state
        .config
        .assignments
        .iter()
        .find(|assignment| assignment.monitor.matches(monitor))
        .and_then(|assignment| assignment.wallpaper)
        .or_else(|| {
            state
                .config
                .settings
                .spanning
                .then_some(state.config.spanning.wallpaper)
                .flatten()
        })
}

pub fn key_for_label(state: &AgentState, label: &str) -> MonitorKey {
    state
        .monitors
        .iter()
        .map(|monitor| monitor.key.clone())
        .chain(
            state
                .config
                .assignments
                .iter()
                .map(|assignment| assignment.monitor.clone()),
        )
        .find(|key| monitor_label(key) == label)
        .unwrap_or_else(|| MonitorKey {
            edid: None,
            device_id: None,
            device_name: label.to_string(),
            adapter_luid: 0,
        })
}

fn sanitize(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Action, AgentState, Command, StartSpec, apply, crash_count};
    use crate::desired::Rect;
    use bim_core::config_store::{
        AppConfig, Assignment, SCHEMA_VERSION, SpanSettings,
    };
    use bim_core::monitor::MonitorKey;
    use bim_core::types::{Settings, Wallpaper};
    use bim_ipc::{
        ClientKind, Event, MonitorDto, PROTOCOL_VERSION, RendererStateDto, RendererStatusDto,
        Request,
    };
    use std::path::PathBuf;
    use std::sync::mpsc::{Sender, channel};
    use std::time::{Duration, Instant};
    use uuid::Uuid;

    fn key(name: &str) -> MonitorKey {
        MonitorKey {
            edid: None,
            device_id: None,
            device_name: name.to_string(),
            adapter_luid: 0,
        }
    }

    fn mon(name: &str, x: i32) -> MonitorDto {
        MonitorDto {
            key: key(name),
            x,
            y: 0,
            w: 1920,
            h: 1080,
            dpi: 96,
        }
    }

    fn wallpaper(hash: &str) -> Wallpaper {
        Wallpaper {
            id: Uuid::new_v4(),
            path: PathBuf::from(format!("C:/videos/{hash}.mp4")),
            title: hash.to_string(),
            duration_ms: Some(1_000),
            thumb: PathBuf::from(format!("C:/thumbs/{hash}.jpg")),
            import_hash: hash.to_string(),
            crash_count: 0,
            blacklisted: false,
            missing: false,
        }
    }

    fn status(monitor: &str) -> RendererStatusDto {
        RendererStatusDto {
            monitor: monitor.to_string(),
            state: RendererStateDto::Running,
            pid: Some(42),
            attempt: 0,
            blacklisted: false,
        }
    }

    fn state_two_monitors() -> AgentState {
        let a = wallpaper("a");
        let b = wallpaper("b");
        let mut state = AgentState::with_config(AppConfig {
            schema: SCHEMA_VERSION,
            settings: Settings::default(),
            library: vec![a.clone(), b.clone()],
            assignments: vec![
                Assignment {
                    monitor: key("D1"),
                    wallpaper: Some(a.id),
                },
                Assignment {
                    monitor: key("D2"),
                    wallpaper: Some(b.id),
                },
            ],
            spanning: SpanSettings::default(),
        });
        state.monitors = vec![mon("D1", 0), mon("D2", 1920)];
        state
    }

    fn started(actions: &[Action]) -> Option<Vec<StartSpec>> {
        actions.iter().find_map(|action| match action {
            Action::StartRenderers(specs) => Some(specs.clone()),
            _ => None,
        })
    }

    fn reply_pair() -> (Sender<Event>, std::sync::mpsc::Receiver<Event>) {
        channel()
    }

    #[test]
    fn clean_exit_does_not_increase_crash_count() {
        let mut state = state_two_monitors();
        state.renderers = vec![status("D1")];
        let before = crash_count(&state);

        let actions = apply(
            &mut state,
            Command::RendererExited {
                monitor: key("D1"),
                code: Some(0),
                now: Instant::now(),
            },
        );

        assert_eq!(crash_count(&state), before, "clean exit is not a crash");
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::StopRenderer(_))),
            "the dead child must be reaped"
        );
        assert!(
            state.renderers.iter().all(|r| r.monitor != "D1"),
            "a clean exit leaves no renderer status behind"
        );
    }

    #[test]
    fn third_crash_blacklists_and_restarts_without_that_file() {
        let mut state = state_two_monitors();
        let t0 = Instant::now();
        for i in 0..3 {
            state.renderers = vec![status("D1")];
            let actions = apply(
                &mut state,
                Command::RendererExited {
                    monitor: key("D1"),
                    code: Some(2),
                    now: t0 + Duration::from_secs(i),
                },
            );
            assert!(
                actions
                    .iter()
                    .any(|a| matches!(a, Action::Broadcast(_) | Action::StartRenderers(_))),
                "crash {i} must be reported or retried"
            );
        }

        assert!(
            state.config.library[0].blacklisted,
            "third crash must blacklist the file"
        );
        assert_eq!(state.config.library[0].crash_count, 3);
        let entry = state
            .renderers
            .iter()
            .find(|renderer| renderer.monitor == "D1")
            .expect("a blacklisted monitor keeps a status so the GUI can show it");
        assert!(entry.blacklisted, "the status must carry the blacklist flag");
        assert_eq!(entry.state, RendererStateDto::Stopped);
        assert_eq!(entry.pid, None, "a blacklisted monitor runs nothing");

        let actions = apply(
            &mut state,
            Command::RendererExited {
                monitor: key("D1"),
                code: Some(2),
                now: t0 + Duration::from_secs(3),
            },
        );
        let specs = started(&actions);
        assert!(
            specs.map(|s| s.is_empty()).unwrap_or(true),
            "blacklisted file must not be restarted"
        );
    }

    #[test]
    fn wrong_protocol_version_gets_an_error_and_keeps_running() {
        let mut state = AgentState::default();
        let (tx, rx) = reply_pair();

        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::Hello {
                    pid: 1,
                    kind: ClientKind::Gui,
                    protocol: 1,
                },
                reply: tx,
            },
        );

        assert!(
            matches!(actions.first(), Some(Action::Reply(Event::Error { .. }))),
            "got {actions:?}"
        );
        assert!(matches!(rx.try_recv(), Ok(Event::Error { .. })));
        assert!(!state.paused, "a bad client must not stop the agent");
    }

    #[test]
    fn matching_protocol_version_gets_ready() {
        let mut state = AgentState::default();
        let (tx, rx) = reply_pair();

        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::Hello {
                    pid: 1,
                    kind: ClientKind::Gui,
                    protocol: PROTOCOL_VERSION,
                },
                reply: tx,
            },
        );

        assert!(matches!(actions.first(), Some(Action::Reply(Event::Ready { .. }))));
        assert!(matches!(rx.try_recv(), Ok(Event::Ready { .. })));
    }

    #[test]
    fn corrupt_config_loads_defaults_with_a_warning() {
        let dir = tempfile::TempDir::new().unwrap();
        std::fs::write(dir.path().join("config.toml"), b"not toml = =").unwrap();

        let (state, warning) = AgentState::load(dir.path());

        assert!(warning.is_some(), "recovery must be reported, not hidden");
        assert_eq!(state.config.schema, SCHEMA_VERSION);
    }

    #[test]
    fn spanning_toggle_replaces_all_renderers_with_one() {
        let mut state = state_two_monitors();
        state.renderers = vec![status("D1"), status("D2")];
        // Spanning needs a wallpaper to render; without one there is no renderer.
        state.config.spanning.wallpaper = Some(state.config.library[0].id);
        let (tx, _rx) = reply_pair();

        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::SetSettings {
                    settings: Settings {
                        spanning: true,
                        ..Default::default()
                    },
                },
                reply: tx,
            },
        );

        let stopped = actions
            .iter()
            .filter(|a| matches!(a, Action::StopRenderer(_)))
            .count();
        assert_eq!(stopped, 2, "both per-monitor renderers must stop");
        assert_eq!(started(&actions).map(|s| s.len()), Some(1));
        assert!(state.config.settings.spanning);
        assert!(
            actions.iter().any(|a| matches!(a, Action::Persist)),
            "a settings change must be saved"
        );
    }

    #[test]
    fn monitors_changed_starts_one_renderer_per_monitor() {
        let mut state = state_two_monitors();
        let actions = apply(
            &mut state,
            Command::MonitorsChanged(vec![mon("D1", 0), mon("D2", 1920)]),
        );

        let specs = started(&actions).expect("start action");
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].rect, Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(specs[1].rect.x, 1920);
        assert!(
            specs.iter().all(|s| s.path.extension().is_some_and(|e| e == "mp4")),
            "each renderer gets its assigned file"
        );
        assert_eq!(state.renderers.len(), 2);
        assert!(state.renderers.iter().all(|r| r.state == RendererStateDto::Starting));
    }

    #[test]
    fn pause_then_resume_toggles_and_broadcasts_state() {
        let mut state = state_two_monitors();
        let (tx, _rx) = reply_pair();
        let actions = apply(&mut state, Command::FromPipe { request: Request::Pause, reply: tx });
        assert!(state.paused);
        assert!(actions.iter().any(|a| matches!(a, Action::SetPaused(true))));
        assert!(actions.iter().any(|a| matches!(a, Action::Broadcast(_))));

        let (tx, _rx) = reply_pair();
        let actions = apply(&mut state, Command::FromPipe { request: Request::Resume, reply: tx });
        assert!(!state.paused);
        assert!(actions.iter().any(|a| matches!(a, Action::SetPaused(false))));
        assert!(actions.iter().any(|a| matches!(a, Action::Broadcast(_))));
    }

    #[test]
    fn crash_schedules_a_retry_and_tick_starts_it() {
        let mut state = state_two_monitors();
        let t0 = Instant::now();
        state.renderers = vec![status("D1")];

        apply(
            &mut state,
            Command::RendererExited {
                monitor: key("D1"),
                code: Some(2),
                now: t0,
            },
        );
        assert_eq!(state.renderers[0].state, RendererStateDto::Stopped);

        let too_early = apply(
            &mut state,
            Command::Tick {
                now: t0 + Duration::from_millis(100),
            },
        );
        assert!(started(&too_early).is_none(), "backoff must be respected");

        let due = apply(
            &mut state,
            Command::Tick {
                now: t0 + Duration::from_secs(2),
            },
        );
        let specs = started(&due).expect("retry after the 1s delay");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].monitor.device_name, "D1");
    }

    #[test]
    fn paused_agent_does_not_restart_renderers_on_tick() {
        let mut state = state_two_monitors();
        let t0 = Instant::now();
        state.renderers = vec![status("D1")];
        apply(
            &mut state,
            Command::RendererExited {
                monitor: key("D1"),
                code: Some(2),
                now: t0,
            },
        );
        state.paused = true;

        let actions = apply(
            &mut state,
            Command::Tick {
                now: t0 + Duration::from_secs(60),
            },
        );
        assert!(started(&actions).is_none());
    }

    #[test]
    fn import_request_is_delegated_and_imported_adds_to_library() {
        let mut state = AgentState::default();
        let (tx, _rx) = reply_pair();
        let paths = vec![PathBuf::from("C:/videos/new.mp4")];

        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::ImportVideos { paths: paths.clone() },
                reply: tx,
            },
        );
        assert!(
            actions.iter().any(|a| matches!(a, Action::Import { paths: p, .. } if p == &paths)),
            "import I/O belongs to the main loop"
        );

        let w = wallpaper("new");
        let id = w.id;
        let actions = apply(
            &mut state,
            Command::Imported {
                wallpapers: vec![w],
                errors: Vec::new(),
            },
        );
        assert_eq!(state.config.library.len(), 1);
        assert_eq!(state.config.library[0].id, id);
        assert!(actions.iter().any(|a| matches!(a, Action::Persist)));
    }

    #[test]
    fn remove_wallpaper_persists_and_drops_its_assignment() {
        let mut state = state_two_monitors();
        let id = state.config.library[0].id;
        state.renderers = vec![status("D1")];

        let (tx, _rx) = reply_pair();
        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::RemoveWallpaper { id },
                reply: tx,
            },
        );

        assert_eq!(state.config.library.len(), 1);
        assert!(state.config.assignments[0].wallpaper.is_none());
        assert!(actions.iter().any(|a| matches!(a, Action::Persist)));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, Action::StopRenderer(_))),
            "the renderer showing the removed file must stop"
        );
    }
}






