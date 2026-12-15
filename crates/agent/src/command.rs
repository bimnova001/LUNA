//! The agent's single-threaded state machine: `Command` in, `ApplyOut` out.
//!
//! `apply` is pure: it never touches the disk, the registry, child processes,
//! or any IPC channel. It returns `ApplyOut { actions, replies, needs_rescan }`;
//! `send_reply` only records a `(Sender, Event)` pair. The main loop performs
//! all I/O in `main_loop::execute` (including sending replies) and feeds
//! results back as new commands. File-existence rescan of the library is
//! performed by `main_loop`, which feeds `Command::LibraryRescanned`.

use crate::backoff::{RestartPolicy, classify, next_delay};
use crate::desired::{DesiredRenderer, Rect, plan};
use crate::state::{AgentState, AppliedSpec, monitor_label};
use bim_core::config_store::Assignment;
use bim_core::library;
use bim_core::monitor::MonitorKey;
use bim_core::types::{GpuAdapter, GpuSelection, VideoSettings, Wallpaper};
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
    pub video: VideoSettings,
    pub gpu: Option<GpuSelection>,
}

/// One library entry whose thumbnail or duration had to be rebuilt.
#[derive(Debug, Clone)]
pub struct MediaRepair {
    pub id: Uuid,
    pub thumb: Option<PathBuf>,
    pub duration_ms: Option<u64>,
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
    /// The I/O layer found the wallpaper file gone; do not count a crash.
    MissingFile {
        monitor: MonitorKey,
    },
    /// Main loop re-scanned library file existence (no I/O inside `apply`).
    /// Payload: `(wallpaper_id, file_exists)`.
    LibraryRescanned(Vec<(Uuid, bool)>),
    MonitorsChanged(Vec<MonitorDto>),
    /// Main loop re-enumerated DXGI adapters (hot-plug / dock).
    GpusChanged(Vec<GpuAdapter>),
    /// Result of the main loop's `Action::Import`.
    Imported {
        wallpapers: Vec<Wallpaper>,
        errors: Vec<String>,
    },
    /// The main loop finished a background downscale-cache transcode.
    CacheDone {
        /// Original wallpaper file the cache was made for.
        source: PathBuf,
        /// Cached file (used in logs).
        target: PathBuf,
        ok: bool,
        /// ffmpeg error tail; empty on success.
        detail: String,
    },
    /// The main loop rebuilt thumbnails/durations for existing entries.
    MediaRepaired(MediaRepair),
    /// Internal note from the I/O layer (renderer error, import failure...).
    Log(String),
    /// A persistent client asks for pushed events (protocol 3).
    Subscribe {
        kind: bim_ipc::ClientKind,
        sink: Sender<Event>,
    },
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
    /// Reply to one requesting client. Not sent by `apply`;
    /// `main_loop::execute` performs `channel.send(event)`.
    Reply(Sender<Event>, Event),
    /// Import runs in the main loop; the result comes back as `Command::Imported`.
    Import {
        paths: Vec<PathBuf>,
        reply: Sender<Event>,
    },
    ReadLogs {
        tail_lines: u32,
        reply: Sender<Event>,
    },
    /// Delete screen-sized copies (setting turned off / wallpaper removed).
    ClearCache,
    /// Delete copies whose source is no longer in the library.
    PruneCache,
    Log(String),
    Exit,
}

pub fn crash_count(state: &AgentState) -> u32 {
    library::crash_count(&state.config.library)
}

/// Output of the pure `apply`.
#[derive(Debug, Default)]
pub struct ApplyOut {
    /// I/O actions for `main_loop::execute`.
    pub actions: Vec<Action>,
    /// Events recorded as replies to requesting clients (sent by `execute`).
    pub replies: Vec<Event>,
    /// `main_loop` should re-scan library file existence and feed
    /// `Command::LibraryRescanned`.
    pub needs_rescan: bool,
}

impl std::ops::Deref for ApplyOut {
    type Target = Vec<Action>;
    fn deref(&self) -> &Vec<Action> {
        &self.actions
    }
}

pub fn apply(state: &mut AgentState, command: Command) -> ApplyOut {
    let is_rescan = matches!(&command, Command::LibraryRescanned(_));
    let actions = apply_inner(state, command);
    let replies = actions
        .iter()
        .filter_map(|action| match action {
            Action::Reply(_, event) => Some(event.clone()),
            _ => None,
        })
        .collect();
    ApplyOut {
        actions,
        replies,
        needs_rescan: !is_rescan,
    }
}

fn apply_inner(state: &mut AgentState, command: Command) -> Vec<Action> {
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
        Command::MissingFile { monitor } => handle_missing(state, &monitor),
        Command::MonitorsChanged(monitors) => {
            state.monitors = monitors.clone();
            let mut actions = vec![Action::Broadcast(vec![Event::MonitorChanged(monitors)])];
            actions.extend(reconcile(state, None, Instant::now()));
            actions
        }
        Command::GpusChanged(gpus) => {
            state.gpus = gpus;
            // The selection itself did not change; only what the picker lists.
            vec![Action::Broadcast(vec![Event::StateChanged(state.to_dto())])]
        }
        Command::Imported { wallpapers, errors } => handle_imported(state, wallpapers, errors),
        Command::CacheDone {
            source,
            target,
            ok,
            detail,
        } => handle_cache_done(state, source, target, ok, detail),
        Command::MediaRepaired(item) => handle_media_repaired(state, item),
        Command::Log(message) => vec![Action::Log(message)],
        Command::Subscribe { .. } => Vec::new(),
        Command::TraySetSpanning(enabled) => {
            state.config.settings.spanning = enabled;
            let mut actions = vec![Action::Persist];
            actions.extend(reconcile(state, None, Instant::now()));
            actions.push(Action::Broadcast(vec![Event::StateChanged(state.to_dto())]));
            actions
        }
        Command::TrayPause => set_paused(state, true),
        Command::TrayResume => set_paused(state, false),
        Command::TrayQuit => vec![Action::Exit],
        Command::LibraryRescanned(entries) => library_rescanned(state, entries),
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
        Request::GetState => vec![send_reply(reply, Event::StateChanged(state.to_dto()))],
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
        Request::SetWallpaperVideo { id, video } => {
            let video = video.sanitized();
            let Some(wallpaper) = state.config.library.iter_mut().find(|w| w.id == id) else {
                return vec![send_reply(reply, Event::StateChanged(state.to_dto()))];
            };
            if wallpaper.video != video {
                wallpaper.video = video;
                changed(state, reply)
            } else {
                vec![send_reply(reply, Event::StateChanged(state.to_dto()))]
            }
        }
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
            let mut actions = changed(state, reply);
            actions.push(Action::PruneCache);
            actions
        }
        Request::Assign { monitor, wallpaper } => {
            let ambiguous = is_ambiguous_edid(&state.monitors, &monitor);
            match state
                .config
                .assignments
                .iter_mut()
                .find(|existing| {
                    if ambiguous {
                        existing.monitor.device_name == monitor.device_name
                    } else {
                        existing.monitor.matches(&monitor)
                    }
                })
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
            // Pick only; the `settings.spanning` toggle is independent
            // (`SetSettings` / `TraySetSpanning`). `None` clears the pick
            // without disabling spanning.
            state.config.spanning.wallpaper = wallpaper;
            changed(state, reply)
        }
        Request::SetSettings { settings } => {
            // `SetSettings` MERGE: a partial patch keeps current values for
            // omitted fields; sending every field (e.g. reset to defaults)
            // applies all of them. Invalid patches are ignored (no reset).
            let current =
                serde_json::to_value(&state.config.settings).unwrap_or(serde_json::Value::Null);
            let merged = merge_json(current, &settings);
            let cache_was_on = state.config.settings.downscale_cache;
            if let Ok(new_settings) = serde_json::from_value::<bim_core::types::Settings>(merged) {
                state.config.settings = new_settings;
            }
            let mut actions = changed(state, reply);
            if cache_was_on && !state.config.settings.downscale_cache {
                // Run after the restart so no renderer holds the file open.
                actions.push(Action::ClearCache);
            }
            actions
        }
        Request::Pause => {
            let mut actions = set_paused(state, true);
            actions.push(send_reply(reply, Event::StateChanged(state.to_dto())));
            actions
        }
        Request::Resume => {
            let mut actions = set_paused(state, false);
            actions.push(send_reply(reply, Event::StateChanged(state.to_dto())));
            actions
        }
        Request::GetLogs { tail_lines } => vec![Action::ReadLogs { tail_lines, reply }],
        Request::Shutdown => vec![send_reply(reply, ready_event()), Action::Exit],
        // `Subscribe` is handled by the IPC layer on a persistent connection.
        Request::Subscribe { .. } => Vec::new(),
        Request::Recover { id } => recover(state, id, reply),
    }
}

/// `Request::Recover`: clear blacklist/missing/`GaveUp` for `id`, reset crash
/// count, rescan, re-plan, persist, answer + broadcast.
fn recover(state: &mut AgentState, id: Uuid, reply: Sender<Event>) -> Vec<Action> {
    if let Some(wallpaper) = state.config.library.iter_mut().find(|w| w.id == id) {
        library::reset_crash(std::slice::from_mut(wallpaper), id);
        // Clear `missing`; `main_loop` re-scans disk and feeds `LibraryRescanned`.
        wallpaper.missing = false;
    }

    // Which monitor labels can show this wallpaper.
    let mut labels = Vec::new();
    if state.config.settings.spanning && state.config.spanning.wallpaper == Some(id) {
        labels.push(crate::desired::SPANNING_NAME.to_string());
    }
    for monitor in &state.monitors {
        if assignment_for(state, &monitor.key) == Some(id) {
            labels.push(monitor_label(&monitor.key));
        }
    }

    for label in &labels {
        state.retry_at.remove(label);
        state.policies.remove(label);
        state.applied.remove(label);
        state.metrics.remove(label);
    }
    // Drop any terminal renderer for those labels so reconcile can restart.
    state
        .renderers
        .retain(|renderer| !(labels.contains(&renderer.monitor)
            && matches!(renderer.state, RendererStateDto::GaveUp | RendererStateDto::Stopped)));

    let mut actions = vec![Action::Persist];
    actions.extend(reconcile(state, None, Instant::now()));
    let dto = state.to_dto();
    actions.push(send_reply(reply, Event::StateChanged(dto.clone())));
    actions.push(Action::Broadcast(vec![Event::StateChanged(dto)]));
    actions
}

/// Deep-merge `patch` onto `target` (objects merge recursively; scalars and
/// arrays in `patch` replace). Used for `SetSettings` merge semantics.
fn merge_json(mut target: serde_json::Value, patch: &serde_json::Value) -> serde_json::Value {
    match (&mut target, patch) {
        (serde_json::Value::Object(target_map), serde_json::Value::Object(patch_map)) => {
            for (key, value) in patch_map {
                let entry = target_map.entry(key.clone()).or_insert(serde_json::Value::Null);
                *entry = merge_json(entry.take(), value);
            }
            target
        }
        _ => patch.clone(),
    }
}

fn ready_event() -> Event {
    Event::Ready {
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// Record a reply; `apply` stays pure, `main_loop::execute` performs the send.
fn send_reply(channel: Sender<Event>, event: Event) -> Action {
    Action::Reply(channel, event)
}

/// Persist, re-plan, and answer the requester with the new state.
fn changed(state: &mut AgentState, reply: Sender<Event>) -> Vec<Action> {
    let mut actions = vec![Action::Persist];
    actions.extend(reconcile(state, None, Instant::now()));
    let dto = state.to_dto();
    actions.push(send_reply(reply, Event::StateChanged(dto.clone())));
    actions.push(Action::Broadcast(vec![Event::StateChanged(dto)]));
    actions
}

fn set_paused(state: &mut AgentState, paused: bool) -> Vec<Action> {
    state.paused = paused;
    let mut actions = vec![Action::SetPaused(paused)];
    // Leaving pause must re-apply whatever changed while paused.
    if !paused {
        actions.extend(reconcile(state, None, Instant::now()));
    }
    actions.push(Action::Broadcast(vec![Event::StateChanged(state.to_dto())]));
    actions
}

fn handle_missing(state: &mut AgentState, monitor: &MonitorKey) -> Vec<Action> {
    let label = monitor_label(monitor);
    if let Some(id) = assignment_for(state, monitor) {
        library::set_missing(&mut state.config.library, id);
    }
    state.renderers.retain(|renderer| renderer.monitor != label);
    state.metrics.remove(&label);
    state.applied.remove(&label);
    state.policies.remove(&label);
    state.retry_at.remove(&label);
    let mut actions = vec![
        Action::StopRenderer(monitor.clone()),
        Action::Persist,
        Action::Log(format!("wallpaper on {label} is missing; renderer stopped")),
    ];
    actions.push(Action::Broadcast(vec![Event::StateChanged(state.to_dto())]));
    actions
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
    actions.push(Action::Broadcast(vec![Event::StateChanged(state.to_dto())]));
    actions
}

/// A screen-sized copy finished generating. If the wallpaper is on screen,
/// restart that renderer so it starts using the smaller file; memory drops
/// without waiting for the next wallpaper change.
fn handle_media_repaired(state: &mut AgentState, item: MediaRepair) -> Vec<Action> {
    let Some(entry) = state
        .config
        .library
        .iter_mut()
        .find(|wallpaper| wallpaper.id == item.id)
    else {
        return Vec::new();
    };
    let mut changed = false;
    if let Some(thumb) = item.thumb {
        entry.thumb = thumb;
        changed = true;
    }
    if let Some(duration_ms) = item.duration_ms {
        entry.duration_ms = Some(duration_ms);
        changed = true;
    }
    if !changed {
        return Vec::new();
    }
    vec![
        Action::Persist,
        Action::Broadcast(vec![Event::StateChanged(state.to_dto())]),
    ]
}

fn handle_cache_done(
    state: &mut AgentState,
    source: PathBuf,
    target: PathBuf,
    ok: bool,
    detail: String,
) -> Vec<Action> {
    if !ok {
        let suffix = if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        };
        return vec![Action::Log(format!(
            "downscale cache failed file={}{suffix}",
            source.display()
        ))];
    }
    if !state.config.settings.downscale_cache {
        return vec![
            Action::Log(format!(
                "downscale cache ready but setting is off: {}",
                target.display()
            )),
            // The job may have finished after the setting was turned off.
            Action::ClearCache,
        ];
    }
    if state.paused {
        // Renderers stay alive while paused; stopping them here would blank the
        // desktop until the user resumes, and `set_paused(false)` reconciles
        // onto the copy anyway.
        return vec![Action::Log(format!(
            "downscale cache ready while paused; reload deferred: {}",
            target.display()
        ))];
    }
    let labels: Vec<String> = state
        .applied
        .iter()
        .filter(|(_, spec)| spec.path == source)
        .map(|(label, _)| label.clone())
        .collect();
    if labels.is_empty() {
        return vec![Action::Log(format!(
            "downscale cache ready file={}",
            target.display()
        ))];
    }
    let mut actions = vec![Action::Log(format!(
        "downscale cache ready; reloading on {}",
        target.display()
    ))];
    for label in &labels {
        actions.push(Action::StopRenderer(key_for_label(state, label)));
        state
            .renderers
            .retain(|renderer| &renderer.monitor != label);
        state.metrics.remove(label);
        state.applied.remove(label);
    }
    actions.extend(reconcile(state, None, Instant::now()));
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
    state.applied.remove(&label);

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
            actions.push(Action::Persist);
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
            // A subscribed client must learn `GaveUp` without re-polling.
            actions.push(Action::Persist);
            actions.push(Action::Broadcast(vec![Event::RendererCrashed {
                monitor: label.clone(),
                attempt,
                blacklisted: false,
            }]));
            let dto = state.to_dto();
            actions.push(Action::Broadcast(vec![Event::StateChanged(dto)]));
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
        actions.extend(reconcile(state, Some(&label), now));
    }
    actions
}

/// Diff the planned renderer set against the live one.
fn reconcile(state: &mut AgentState, only: Option<&str>, now: Instant) -> Vec<Action> {
    let mut actions = Vec::new();
    // `missing` is updated only by `Command::LibraryRescanned` (main loop does
    // the `path.exists()` I/O); `apply` never touches the filesystem.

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
        state.metrics.remove(&label);
        state.applied.remove(&label);
    }

    if state.paused {
        return actions;
    }

    // What a renderer must match right now; a change here restarts it.
    let fps = state.config.settings.fps_cap;
    let fit = state.config.settings.fit;

    let mut specs = Vec::new();
    for entry in &planned {
        let label = monitor_label(&entry.monitor);
        let Some(path) = entry.path.clone() else {
            // Nothing playable: no renderer, the desktop shows through.
            if state.renderers.iter().any(|renderer| renderer.monitor == label) {
                actions.push(Action::StopRenderer(key_for_label(state, &label)));
                state.renderers.retain(|renderer| renderer.monitor != label);
                state.metrics.remove(&label);
                state.applied.remove(&label);
            }
            continue;
        };
        let s = &state.config.settings;
        let desired = AppliedSpec {
            path: path.clone(),
            rect: entry.rect,
            fps,
            fit,
            pause_on_battery: s.pause_on_battery,
            pause_on_fullscreen: s.pause_on_fullscreen,
            pause_on_lock: s.pause_on_lock,
            pause_on_minimized: s.pause_on_minimized,
            pause_on_screen_off: s.pause_on_screen_off,
            video: entry.video.sanitized(),
            gpu: s.gpu.clone(),
            downscale_cache: s.downscale_cache,
        };
        let running = state.renderers.iter().any(|renderer| {
            renderer.monitor == label
                && matches!(
                    renderer.state,
                    RendererStateDto::Starting | RendererStateDto::Running
                )
        });
        if running {
            if state.applied.get(&label) == Some(&desired) {
                continue;
            }
            // Wallpaper / geometry / fps / fit changed: restart this renderer.
            actions.push(Action::StopRenderer(key_for_label(state, &label)));
            state.renderers.retain(|renderer| renderer.monitor != label);
            state.metrics.remove(&label);
            state.applied.remove(&label);
            // A user-initiated restart starts with a clean restart budget.
            state.policies.remove(&label);
            state.retry_at.remove(&label);
        } else if state
            .renderers
            .iter()
            .any(|renderer| renderer.monitor == label && renderer.state == RendererStateDto::GaveUp)
        {
            // Terminal for this planned renderer until the monitor stops being
            // planned, its wallpaper is removed, or its file is found missing.
            continue;
        }
        if state.retry_at.get(&label).is_some_and(|at| *at > now) {
            // Never restart before the backoff has elapsed.
            continue;
        }
        let instance = format!("{}-{}", sanitize(&label), Uuid::new_v4().simple());
        specs.push(StartSpec {
            monitor: entry.monitor.clone(),
            rect: entry.rect,
            path,
            instance,
            video: desired.video,
            gpu: desired.gpu.clone(),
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
        state.applied.insert(label.clone(), desired);
    }
    if !specs.is_empty() {
        actions.push(Action::StartRenderers(specs));
    }
    actions
}

/// `Command::LibraryRescanned`: apply on-disk existence results (fed by
/// `main_loop`; `apply` itself performs no filesystem I/O), then re-plan.
fn library_rescanned(state: &mut AgentState, entries: Vec<(Uuid, bool)>) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut changed = false;
    for (id, exists) in entries {
        if let Some(wallpaper) = state.config.library.iter_mut().find(|w| w.id == id) {
            let missing = !exists;
            if wallpaper.missing != missing {
                wallpaper.missing = missing;
                changed = true;
            }
        }
    }
    if changed {
        actions.push(Action::Persist);
    }
    actions.extend(reconcile(state, None, Instant::now()));
    if changed {
        actions.push(Action::Broadcast(vec![Event::StateChanged(state.to_dto())]));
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

/// The file a monitor's renderer should be playing, if it has one.
pub fn wallpaper_path_for(state: &AgentState, monitor: &MonitorKey) -> Option<PathBuf> {
    let id = assignment_for(state, monitor)?;
    library::find(&state.config.library, id).map(|wallpaper| wallpaper.path.clone())
}

/// Two identical panels share an EDID; those are told apart by device name,
/// matching what `desired::plan` does when it resolves assignments.
fn same_monitor(monitors: &[MonitorDto], a: &MonitorKey, b: &MonitorKey) -> bool {
    if is_ambiguous_edid(monitors, b) {
        a.device_name == b.device_name
    } else {
        a.matches(b)
    }
}

fn is_ambiguous_edid(monitors: &[MonitorDto], target: &MonitorKey) -> bool {
    target.edid.is_some_and(|edid| {
        monitors
            .iter()
            .filter(|monitor| monitor.key.edid == Some(edid))
            .count()
            > 1
    })
}

pub fn assignment_for(state: &AgentState, monitor: &MonitorKey) -> Option<Uuid> {
    state
        .config
        .assignments
        .iter()
        .find(|assignment| same_monitor(&state.monitors, &assignment.monitor, monitor))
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
    use super::{Action, AgentState, Command, MediaRepair, StartSpec, apply, crash_count};
    use crate::desired::Rect;
    use crate::state::monitor_label;
    use bim_core::config_store::{
        AppConfig, Assignment, SCHEMA_VERSION, SpanSettings,
    };
    use bim_core::monitor::MonitorKey;
    use bim_core::types::{GpuSelection, Settings, VideoSettings, Wallpaper};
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
            video: Default::default(),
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
    fn set_wallpaper_video_persists_clamps_and_restarts_only_matching_renderer() {
        let mut state = state_two_monitors();
        let id = state.config.library[0].id;
        let before_other = state.config.library[1].video;
        state.renderers = vec![status("D1"), status("D2")];
        let base = super::AppliedSpec {
            path: state.config.library[0].path.clone(),
            rect: Rect { x: 0, y: 0, w: 1920, h: 1080 },
            fps: bim_core::types::FpsCap::Fps30,
            fit: bim_core::Fit::Cover,
            pause_on_battery: true,
            pause_on_fullscreen: true,
            pause_on_lock: true,
            pause_on_minimized: true,
            pause_on_screen_off: true,
            video: VideoSettings::default(),
            gpu: None,
            downscale_cache: true,
        };
        state.applied.insert("D1".to_string(), base.clone());
        state.applied.insert(
            "D2".to_string(),
            super::AppliedSpec {
                path: state.config.library[1].path.clone(),
                rect: Rect { x: 1920, y: 0, w: 1920, h: 1080 },
                ..base.clone()
            },
        );
        let (reply, _rx) = reply_pair();
        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::SetWallpaperVideo {
                    id,
                    video: VideoSettings {
                        muted: false,
                        brightness: 999,
                        contrast: -999,
                        saturation: 34,
                        hue: -45,
                        gamma: 50,
                        speed: 99.0,
                    },
                },
                reply,
            },
        );

        let video = state.config.library[0].video;
        assert_eq!(video.brightness, 100);
        assert_eq!(video.contrast, -100);
        assert_eq!(video.saturation, 34);
        assert_eq!(video.hue, -45);
        assert_eq!(video.gamma, 50);
        assert!((video.speed - 4.0).abs() < f64::EPSILON);
        assert!(!video.muted);
        assert_eq!(state.config.library[1].video, before_other);
        let stops: Vec<MonitorKey> = actions
            .iter()
            .filter_map(|a| match a { Action::StopRenderer(key) => Some(key.clone()), _ => None })
            .collect();
        assert_eq!(stops, vec![key("D1")]);
        let specs = started(&actions).expect("restart matching renderer");
        assert!(specs.iter().any(|s| s.monitor == key("D1") && s.video == video));
        assert!(specs.iter().all(|s| s.monitor != key("D2")));
    }

    #[test]
    fn set_wallpaper_video_unknown_id_is_noop() {
        let mut state = state_two_monitors();
        let snapshot = state.config.clone();
        let (reply, _rx) = reply_pair();
        let actions = apply(
            &mut state,
            Command::FromPipe {
                request: Request::SetWallpaperVideo { id: Uuid::new_v4(), video: VideoSettings::default() },
                reply,
            },
        );
        assert_eq!(state.config, snapshot);
        assert!(!actions.iter().any(|a| matches!(a, Action::Persist | Action::StopRenderer(_))));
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
        let (tx, _rx) = reply_pair();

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
            matches!(actions.first(), Some(Action::Reply(_, Event::Error { .. }))),
            "got {actions:?}"
        );
        // `apply` is pure: it records the reply, it does not send it.
        assert!(actions.iter().all(|a| matches!(a, Action::Reply(_, _))));
        assert!(!state.paused, "a bad client must not stop the agent");
    }

    #[test]
    fn matching_protocol_version_gets_ready() {
        let mut state = AgentState::default();
        let (tx, _rx) = reply_pair();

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

        assert!(matches!(actions.first(), Some(Action::Reply(_, Event::Ready { .. }))));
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
                    settings: serde_json::to_value(Settings {
                        spanning: true,
                        ..Default::default()
                    }).unwrap(),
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

    // --- review fixes: changed specs restart, backoff gates, duplicate EDID ---

    fn started_monitors(state: &mut AgentState) {
        let _ = apply(
            state,
            Command::MonitorsChanged(vec![mon("D1", 0), mon("D2", 1920)]),
        );
        // Simulate renderers that are actually up.
        for renderer in state.renderers.iter_mut() {
            renderer.state = RendererStateDto::Running;
            renderer.pid = Some(1);
        }
    }

    fn pipe(request: Request, state: &mut AgentState) -> Vec<Action> {
        let (tx, _rx) = reply_pair();
        apply(state, Command::FromPipe { request, reply: tx }).actions
    }

    #[test]
    fn assigning_a_different_wallpaper_restarts_that_monitor() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);
        let second = state.config.library[1].id;

        let actions = pipe(
            Request::Assign { monitor: key("D1"), wallpaper: Some(second) },
            &mut state,
        );

        let specs = started(&actions).expect("a changed assignment must restart the renderer");
        assert_eq!(specs.len(), 1, "only the changed monitor restarts");
        assert_eq!(specs[0].monitor.device_name, "D1");
        assert!(specs[0].path.ends_with("b.mp4"), "got {:?}", specs[0].path);
        assert!(actions.iter().any(|a| matches!(a, Action::StopRenderer(_))));
        assert!(
            !actions.iter().any(|a| matches!(a, Action::StopRenderer(m) if monitor_label(m) == "D2")),
            "an untouched monitor must keep playing"
        );
    }

    #[test]
    fn re_assigning_the_same_wallpaper_does_not_restart() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);
        let first = state.config.library[0].id;

        let actions = pipe(
            Request::Assign { monitor: key("D1"), wallpaper: Some(first) },
            &mut state,
        );
        assert!(started(&actions).is_none(), "nothing changed, nothing restarts");
    }

    #[test]
    fn changing_fit_restarts_every_renderer() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);

        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::to_value(Settings {
                    fit: bim_core::Fit::Contain,
                    ..Settings::default()
                }).unwrap(),
            },
            &mut state,
        );

        assert_eq!(started(&actions).map(|s| s.len()), Some(2));
    }

    #[test]
    fn changing_gpu_restarts_every_renderer_with_the_new_selection() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);
        let gpu = GpuSelection {
            luid: 0x0000_0001_0000_0002,
            name: "NVIDIA GeForce RTX 4070".into(),
        };

        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::json!({ "gpu": gpu }),
            },
            &mut state,
        );

        assert_eq!(state.config.settings.gpu, Some(gpu.clone()));
        let specs = started(&actions).expect("a GPU change restarts renderers");
        assert_eq!(specs.len(), 2);
        assert!(specs.iter().all(|spec| spec.gpu == Some(gpu.clone())));

        // Re-applying the same choice is a no-op.
        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::json!({ "gpu": state.config.settings.gpu }),
            },
            &mut state,
        );
        assert!(started(&actions).is_none());
    }

    #[test]
    fn changing_fps_restarts_every_renderer() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);

        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::to_value(Settings {
                    fps_cap: bim_core::types::FpsCap::Fps60,
                    ..Settings::default()
                }).unwrap(),
            },
            &mut state,
        );

        assert_eq!(started(&actions).map(|s| s.len()), Some(2));
    }

    #[test]
    fn set_settings_merges_partial_patch_keeping_current_fields() {
        let mut state = state_two_monitors();
        // Baseline non-default current values.
        state.config.settings.pause_on_battery = true;
        state.config.settings.fit = bim_core::Fit::Cover;
        state.config.settings.spanning = false;

        let (tx, _rx) = reply_pair();
        apply(
            &mut state,
            Command::FromPipe {
                // Partial patch: only one field.
                request: Request::SetSettings {
                    settings: serde_json::json!({ "pause_on_battery": false }),
                },
                reply: tx,
            },
        );

        assert!(!state.config.settings.pause_on_battery, "provided field applied");
        assert_eq!(state.config.settings.fit, bim_core::Fit::Cover, "omitted field kept");
        assert!(!state.config.settings.spanning, "omitted field kept");
    }

    #[test]
    fn set_settings_reset_applies_full_defaults() {
        let mut state = state_two_monitors();
        state.config.settings.pause_on_battery = false;
        state.config.settings.fit = bim_core::Fit::Contain;
        state.config.settings.keep_agent_alive = false;

        let (tx, _rx) = reply_pair();
        apply(
            &mut state,
            Command::FromPipe {
                request: Request::SetSettings {
                    settings: serde_json::to_value(bim_core::types::Settings::default()).unwrap(),
                },
                reply: tx,
            },
        );

        assert_eq!(state.config.settings, bim_core::types::Settings::default(), "reset restores defaults");
    }

    #[test]
    fn set_settings_invalid_patch_is_ignored_no_reset() {
        let mut state = state_two_monitors();
        state.config.settings.pause_on_battery = false;
        state.config.settings.fit = bim_core::Fit::Contain;
        let before = state.config.settings.clone();

        for bad in [
            serde_json::json!({ "fit": "not-a-fit" }),
            serde_json::json!({ "fps_cap": "nope" }),
            serde_json::json!({ "pause_on_battery": "yes" }),
            serde_json::json!("not-an-object"),
            serde_json::json!(42),
            serde_json::json!(null),
            serde_json::json!({ "fit": null }),
        ] {
            let (tx, _rx) = reply_pair();
            apply(
                &mut state,
                Command::FromPipe {
                    request: Request::SetSettings { settings: bad },
                    reply: tx,
                },
            );
        }

        assert_eq!(state.config.settings, before, "invalid patch ignored; no reset; current kept");
    }

    #[test]
    fn unrelated_settings_change_keeps_renderers_running() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);

        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::to_value(Settings {
                    start_with_windows: true,
                    ..Settings::default()
                }).unwrap(),
            },
            &mut state,
        );
        assert!(started(&actions).is_none());
        assert!(!actions.iter().any(|a| matches!(a, Action::StopRenderer(_))));
    }

    #[test]
    fn monitor_rect_change_restarts_the_renderer() {
        let mut state = state_two_monitors();
        started_monitors(&mut state);

        let actions = apply(
            &mut state,
            Command::MonitorsChanged(vec![mon("D1", 0), mon("D2", 2560)]),
        );

        let specs = started(&actions).expect("a moved monitor restarts its renderer");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].monitor.device_name, "D2");
        assert_eq!(specs[0].rect.x, 2560);
    }

    #[test]
    fn resume_reconciles_changes_made_while_paused() {
        let mut state = state_two_monitors();
        state.paused = true;

        let actions = apply(
            &mut state,
            Command::MonitorsChanged(vec![mon("D1", 0), mon("D2", 1920)]),
        );
        assert!(started(&actions).is_none(), "paused agents start nothing");

        let actions = pipe(Request::Resume, &mut state);
        assert_eq!(started(&actions).map(|s| s.len()), Some(2), "resume re-applies the plan");
        assert!(!state.paused);
    }

    #[test]
    fn config_changes_do_not_bypass_backoff() {
        let mut state = state_two_monitors();
        state.monitors = vec![mon("D1", 0)];
        let t0 = Instant::now();
        state.renderers = vec![status("D1")];
        apply(
            &mut state,
            Command::RendererExited { monitor: key("D1"), code: Some(2), now: t0 },
        );
        assert_eq!(state.renderers[0].state, RendererStateDto::Stopped);
        // Waiting for the backoff timer; make sure the margin cannot expire.
        state.retry_at.insert("D1".to_string(), t0 + Duration::from_secs(3600));

        let actions = pipe(Request::SetSettings { settings: serde_json::to_value(Settings::default()).unwrap() }, &mut state);
        assert!(started(&actions).is_none(), "backoff must gate config changes");

        let due = apply(&mut state, Command::Tick { now: t0 + Duration::from_secs(7200) });
        assert!(started(&due).is_some(), "after the delay the retry may start");
    }

    #[test]
    fn gave_up_monitor_is_not_restarted_by_a_config_change() {
        let mut state = state_two_monitors();
        state.monitors = vec![mon("D1", 0)];
        state.renderers = vec![RendererStatusDto {
            state: RendererStateDto::GaveUp,
            ..status("D1")
        }];

        let actions = pipe(Request::SetSettings { settings: serde_json::to_value(Settings::default()).unwrap() }, &mut state);
        assert!(started(&actions).is_none());
    }

    fn key_edid(name: &str, edid: u32) -> MonitorKey {
        MonitorKey {
            edid: Some(bim_core::monitor::EdidId { manufacturer: 1, product: 1, serial: edid }),
            device_id: None,
            device_name: name.to_string(),
            adapter_luid: 0,
        }
    }

    fn mon_edid(name: &str, x: i32, edid: u32) -> MonitorDto {
        MonitorDto {
            key: key_edid(name, edid),
            x,
            y: 0,
            w: 1920,
            h: 1080,
            dpi: 96,
        }
    }

    fn duplicate_edid_state() -> AgentState {
        let a = wallpaper("a");
        let b = wallpaper("b");
        let mut state = AgentState::with_config(AppConfig {
            schema: SCHEMA_VERSION,
            settings: Settings::default(),
            library: vec![a.clone(), b.clone()],
            assignments: vec![
                Assignment { monitor: key_edid("D1", 7), wallpaper: Some(a.id) },
                Assignment { monitor: key_edid("D2", 7), wallpaper: Some(b.id) },
            ],
            spanning: SpanSettings::default(),
        });
        state.monitors = vec![mon_edid("D1", 0, 7), mon_edid("D2", 1920, 7)];
        state
    }

    #[test]
    fn duplicate_edid_assign_targets_only_the_named_monitor() {
        let mut state = duplicate_edid_state();
        let a = state.config.library[0].id;
        let b = state.config.library[1].id;

        let actions = pipe(
            Request::Assign { monitor: key_edid("D2", 7), wallpaper: Some(a) },
            &mut state,
        );

        let d1 = state
            .config
            .assignments
            .iter()
            .find(|assignment| assignment.monitor.device_name == "D1")
            .expect("D1 kept its assignment");
        let d2 = state
            .config
            .assignments
            .iter()
            .find(|assignment| assignment.monitor.device_name == "D2")
            .expect("D2 kept its assignment");
        assert_eq!(d1.wallpaper, Some(a), "an identical panel must not be overwritten");
        assert_eq!(d2.wallpaper, Some(a));
        assert_ne!(d1.wallpaper, Some(b));
        assert!(actions.iter().any(|a| matches!(a, Action::Persist)));
    }

    #[test]
    fn duplicate_edid_crash_counts_the_right_wallpaper() {
        let mut state = duplicate_edid_state();
        state.renderers = vec![RendererStatusDto {
            monitor: "D2".to_string(),
            ..status("D2")
        }];

        apply(
            &mut state,
            Command::RendererExited { monitor: key_edid("D2", 7), code: Some(2), now: Instant::now() },
        );

        assert_eq!(state.config.library[0].crash_count, 0, "the other panel's wallpaper is untouched");
        assert_eq!(state.config.library[1].crash_count, 1);
    }

    #[test]
    fn set_spanning_does_not_touch_the_spanning_flag() {
        let mut state = state_two_monitors();
        let id = state.config.library[0].id;
        let (tx, _rx) = reply_pair();
        apply(&mut state, Command::FromPipe { request: Request::SetSpanning { wallpaper: Some(id) }, reply: tx });
        assert!(!state.config.settings.spanning, "pick must not enable spanning");
        assert_eq!(state.config.spanning.wallpaper, Some(id));
    }

    #[test]
    fn set_spanning_none_clears_pick_without_disabling() {
        let mut state = state_two_monitors();
        let id = state.config.library[0].id;
        state.config.settings.spanning = true;
        state.config.spanning.wallpaper = Some(id);
        let (tx, _rx) = reply_pair();
        apply(&mut state, Command::FromPipe { request: Request::SetSpanning { wallpaper: None }, reply: tx });
        assert!(state.config.settings.spanning, "None must not disable spanning");
        assert_eq!(state.config.spanning.wallpaper, None);
    }

    #[test]
    fn spanning_without_wallpaper_has_no_renderer() {
        let mut state = state_two_monitors();
        state.config.settings.spanning = true;
        let actions = apply(&mut state, Command::MonitorsChanged(vec![mon("D1", 0)]));
        assert!(started(&actions).is_none());
    }

    #[test]
    fn recover_clears_blacklist_missing_and_gave_up_and_restarts() {
        let mut state = state_two_monitors();
        state.monitors = vec![mon("D1", 0)];
        let id = state.config.library[0].id;
        state.config.library[0].blacklisted = true;
        state.config.library[0].crash_count = 3;
        state.config.library[0].missing = true;
        state.renderers = vec![RendererStatusDto { state: RendererStateDto::GaveUp, ..status("D1") }];
        let (tx, _rx) = reply_pair();
        let actions = apply(&mut state, Command::FromPipe { request: Request::Recover { id }, reply: tx });
        assert!(!state.config.library[0].blacklisted);
        assert_eq!(state.config.library[0].crash_count, 0);
        assert!(actions.iter().any(|a| matches!(a, Action::Persist)));
        assert!(actions.iter().any(|a| matches!(a, Action::Broadcast(_))));
        assert!(!state.renderers.iter().any(|r| r.state == RendererStateDto::GaveUp));
    }

    #[test]
    fn apply_is_pure_records_reply_without_sending_on_channel() {
        let mut state = AgentState::default();
        let (tx, rx) = reply_pair();

        let out = apply(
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

        // Nothing was sent: `apply` has no side effects on the channel.
        assert!(rx.try_recv().is_err(), "apply must not send; execute sends");
        // Reply is recorded as an action AND in `ApplyOut.replies`.
        assert!(matches!(out.actions.first(), Some(Action::Reply(_, Event::Ready { .. }))));
        assert!(matches!(out.replies.first(), Some(Event::Ready { .. })));
        assert_eq!(out.replies.len(), 1);
    }

    #[test]
    fn library_rescanned_updates_missing_without_touching_disk() {
        let mut state = state_two_monitors();
        let id = state.config.library[0].id;
        state.config.library[0].missing = true;
        state.renderers = vec![status("D1")];

        // Fake path; `apply` must not check the filesystem, only the payload.
        let out = apply(
            &mut state,
            Command::LibraryRescanned(vec![(id, true)]),
        );

        assert!(!state.config.library[0].missing, "exists=true clears missing");
        assert!(out.iter().any(|a| matches!(a, Action::Persist)));
        assert!(!out.needs_rescan, "a rescan result must not request another rescan");
    }

    #[test]
    fn missing_file_stops_the_renderer_without_counting_a_crash() {
        let mut state = state_two_monitors();
        state.monitors = vec![mon("D1", 0)];
        state.renderers = vec![status("D1")];
        let id = state.config.library[0].id;

        let actions = apply(&mut state, Command::MissingFile { monitor: key("D1") });

        assert!(state.config.library[0].missing, "the wallpaper is marked missing");
        assert_eq!(state.config.library[0].crash_count, 0, "a missing file is not a crash");
        assert!(state.config.library[0].id == id);
        assert!(!state.renderers.iter().any(|r| r.monitor == "D1"));
        assert!(actions.iter().any(|a| matches!(a, Action::StopRenderer(_))));
        assert!(actions.iter().any(|a| matches!(a, Action::Persist)));
        // And it must not come back on the next reconcile.
        let restart = pipe(Request::SetSettings { settings: serde_json::to_value(Settings::default()).unwrap() }, &mut state);
        assert!(started(&restart).is_none(), "a missing file is not playable");
    }

    /// Populate `applied` for both monitors the way the main loop does.
    fn applied_state() -> AgentState {
        let mut state = state_two_monitors();
        let monitors = state.monitors.clone();
        let _ = apply(&mut state, Command::MonitorsChanged(monitors));
        assert!(state.applied.contains_key("D1"));
        assert!(state.applied.contains_key("D2"));
        state
    }

    #[test]
    fn cache_ready_reloads_only_the_renderer_playing_that_source() {
        let mut state = applied_state();
        let source = state.config.library[0].path.clone();
        let actions = apply(
            &mut state,
            Command::CacheDone {
                source,
                target: PathBuf::from("C:/cache/a-cover-2560x1600.mp4"),
                ok: true,
                detail: String::new(),
            },
        );

        let stops: Vec<MonitorKey> = actions
            .iter()
            .filter_map(|action| match action {
                Action::StopRenderer(key) => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(stops, vec![key("D1")], "D2 keeps playing");
        let specs = started(&actions).expect("the cached wallpaper reloads");
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].monitor, key("D1"));
        assert_eq!(specs[0].path, state.config.library[0].path);
    }

    #[test]
    fn a_failed_cache_does_not_interrupt_playback() {
        let mut state = applied_state();
        let source = state.config.library[0].path.clone();
        let actions = apply(
            &mut state,
            Command::CacheDone {
                source,
                target: PathBuf::from("C:/cache/a-cover-2560x1600.mp4"),
                ok: false,
                detail: "ffmpeg failed: no such filter".into(),
            },
        );
        assert!(started(&actions).is_none());
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Log(line) if line.contains("downscale cache failed")
        )));
    }

    #[test]
    fn cache_ready_while_paused_does_not_stop_the_wallpaper() {
        let mut state = applied_state();
        let _ = apply(&mut state, Command::TrayPause);
        assert!(state.paused);
        let source = state.config.library[0].path.clone();
        let actions = apply(
            &mut state,
            Command::CacheDone {
                source,
                target: PathBuf::from("C:/cache/a-cover-2560x1600.mp4"),
                ok: true,
                detail: String::new(),
            },
        );

        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::StopRenderer(_))),
            "a paused desktop must not be blanked"
        );
        assert!(started(&actions).is_none(), "nothing restarts while paused");
        assert!(
            state.applied.contains_key("D1"),
            "the paused renderer keeps its applied spec"
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Log(line) if line.contains("deferred")
        )));
    }

    #[test]
    fn cache_ready_after_the_setting_was_turned_off_clears_the_files() {
        let mut state = applied_state();
        state.config.settings.downscale_cache = false;
        let source = state.config.library[0].path.clone();
        let actions = apply(
            &mut state,
            Command::CacheDone {
                source,
                target: PathBuf::from("C:/cache/a-cover-2560x1600.mp4"),
                ok: true,
                detail: String::new(),
            },
        );

        assert!(
            matches!(actions.last(), Some(Action::ClearCache)),
            "a copy finished after the setting went off is deleted again"
        );
        assert!(started(&actions).is_none());
    }

    #[test]
    fn media_repair_fills_in_a_missing_thumbnail_and_duration() {
        let mut state = applied_state();
        let id = state.config.library[0].id;
        state.config.library[0].duration_ms = None;

        let actions = apply(
            &mut state,
            Command::MediaRepaired(MediaRepair {
                id,
                thumb: Some(PathBuf::from("C:/thumbs/a.jpg")),
                duration_ms: Some(24_000),
            }),
        );

        assert_eq!(
            state.config.library[0].thumb,
            PathBuf::from("C:/thumbs/a.jpg")
        );
        assert_eq!(state.config.library[0].duration_ms, Some(24_000));
        assert!(
            actions
                .iter()
                .any(|action| matches!(action, Action::Persist))
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Broadcast(events) if matches!(events.first(), Some(Event::StateChanged(_)))
        )));
    }

    #[test]
    fn turning_the_cache_off_clears_files_and_reloads_from_the_source() {
        let mut state = applied_state();
        let actions = pipe(
            Request::SetSettings {
                settings: serde_json::json!({ "downscale_cache": false }),
            },
            &mut state,
        );
        assert!(!state.config.settings.downscale_cache);
        assert!(
            matches!(actions.last(), Some(Action::ClearCache)),
            "files are deleted after the restart releases them"
        );
        assert!(
            started(&actions).is_some(),
            "renderers reload from the source"
        );
    }
}













