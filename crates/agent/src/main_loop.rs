//! Agent main loop: the only place that performs I/O for the state machine.

use crate::command::{Action, Command, MediaRepair, StartSpec, apply, key_for_label};
use crate::ipc_server;
use crate::job::{KillJob, create_kill_job};
use crate::spawn::{Child, SpawnRequest, spawn_renderer};
use crate::state::{AgentState, monitor_label};
use crate::tray::Tray;
use crate::{autostart, single_instance};
use bim_core::cache;
use bim_core::config_store::ConfigStore;
use bim_core::fit::Fit;
use bim_core::library::{self, FfmpegTools};
use bim_core::types::FpsCap;
use bim_ipc::{Event, MonitorDto, decode, read_frame};
use bim_win::monitors::{MonitorRect, MonitorWatcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use uuid::Uuid;

const TICK: Duration = Duration::from_secs(1);
const MONITOR_POLL: Duration = Duration::from_secs(5);
const GPU_POLL: Duration = Duration::from_secs(30);
const LOOP_SLEEP: Duration = Duration::from_millis(50);

pub fn run(cfg_dir: PathBuf, agent_exe: PathBuf) -> i32 {
    let log_path = agent_log_path();
    log(&log_path, "agent start");

    // One agent per session. The handle stays alive for the whole run.
    let Some(_mutex) = single_instance::acquire(ipc_server::session_id()) else {
        log(&log_path, "another agent already owns this session; exiting");
        return single_instance::SECOND_INSTANCE_EXIT_CODE;
    };

    let (mut state, warning) = AgentState::load(&cfg_dir);
    if let Some(warning) = warning {
        log(&log_path, &warning);
    }
    state.gpus = bim_win::gpu::enumerate();

    // Keep the Run entry in sync with the saved setting, unless running with a
    // portable/explicit config dir (tests, throwaway profiles).
    let want_autostart = state.config.settings.start_with_windows;
    let portable = std::env::var_os("BIM_CONFIG_DIR").is_some();
    if !portable {
        sync_autostart(&agent_exe, want_autostart, &log_path);
    }

    let (tx, rx) = channel::<Command>();
    let pipe = ipc_server::pipe_name();
    let server = match ipc_server::start_server(&pipe, tx.clone()) {
        Ok(handle) => {
            log(&log_path, &format!("listening on {pipe}"));
            Some(handle)
        }
        Err(error) => {
            log(&log_path, &format!("cannot bind {pipe}: {error}"));
            None
        }
    };

    let job = match create_kill_job() {
        Ok(job) => job,
        Err(error) => {
            log(&log_path, &format!("cannot create kill job: {error}"));
            return 2;
        }
    };

    let tray = Tray::install();
    if tray.is_none() {
        log(&log_path, "tray icon unavailable; running headless");
    }

    let mut runtime = Runtime {
        state,
        cfg_dir,
        job,
        children: HashMap::new(),
        tx: tx.clone(),
        registry: crate::clients::ClientRegistry::new(),
        renderer_exe: renderer_path(&agent_exe),
        agent_exe: agent_exe.clone(),
        portable,
        keeper: None,
        tools: library::discover_tools(),
        log_path,
        cache_jobs: HashSet::new(),
        probe_cache: HashMap::new(),
    };

    runtime.prune_cache("startup");
    runtime.repair_media();

    // Protocol: `keep_agent_alive` (default on) + not portable -> agent launches
    // a keeper watching itself; `!portable` matches autostart gating.
    if !portable && runtime.state.config.settings.keep_agent_alive {
        runtime.start_keeper();
    }

    let _ = tx.send(Command::MonitorsChanged(snapshot_monitors()));

    let mut last_tick = Instant::now();
    let mut last_monitor_poll = Instant::now();
    let mut last_gpu_poll = Instant::now();

    loop {
        while let Ok(command) = rx.try_recv() {
            // Protocol-3 subscription: register + replay, don't feed `apply`.
            if let Command::Subscribe { sink, .. } = &command {
                runtime.registry.register(sink.clone());
                let _ = sink.send(bim_ipc::Event::StateChanged(runtime.state.to_dto()));
                continue;
            }
            if let Command::CacheDone { target, .. } = &command {
                runtime.cache_jobs.remove(target);
            }
            let out = apply(&mut runtime.state, command);
            let needs_rescan = out.needs_rescan;
            if runtime.execute(out.actions).is_some() {
                runtime.shutdown();
                drop(server);
                return 0;
            }
            if needs_rescan {
                rescan_library(&runtime.state, &tx);
            }
        }

        for (label, code) in runtime.reap() {
            let monitor = key_for_label(&runtime.state, &label);
            // A dead child whose file is gone is "missing", not a crash.
            let missing = code != Some(0)
                && crate::command::wallpaper_path_for(&runtime.state, &monitor)
                    .is_some_and(|path| !path.exists());
            let command = if missing {
                Command::MissingFile { monitor }
            } else {
                Command::RendererExited { monitor, code, now: Instant::now() }
            };
            let _ = tx.send(command);
        }

        if last_tick.elapsed() >= TICK {
            last_tick = Instant::now();
            let out = apply(
                &mut runtime.state,
                Command::Tick {
                    now: Instant::now(),
                },
            );
            let needs_rescan = out.needs_rescan;
            if runtime.execute(out.actions).is_some() {
                runtime.shutdown();
                drop(server);
                return 0;
            }
            if needs_rescan {
                rescan_library(&runtime.state, &tx);
            }
        }

        if last_monitor_poll.elapsed() >= MONITOR_POLL {
            last_monitor_poll = Instant::now();
            let monitors = snapshot_monitors();
            if monitors != runtime.state.monitors {
                let _ = tx.send(Command::MonitorsChanged(monitors));
            }
        }

        if last_gpu_poll.elapsed() >= GPU_POLL {
            last_gpu_poll = Instant::now();
            let gpus = bim_win::gpu::enumerate();
            if gpus != runtime.state.gpus {
                let _ = tx.send(Command::GpusChanged(gpus));
            }
        }

        if let Some(tray) = &tray {
            for command in tray.pump(runtime.state.config.settings.spanning, runtime.state.config.settings.language) {
                let _ = tx.send(command);
            }
        }

        std::thread::sleep(LOOP_SLEEP);
    }
}

struct Runtime {
    state: AgentState,
    cfg_dir: PathBuf,
    job: KillJob,
    children: HashMap<String, Child>,
    tx: Sender<Command>,
    registry: crate::clients::ClientRegistry,
    renderer_exe: PathBuf,
    agent_exe: PathBuf,
    portable: bool,
    keeper: Option<std::process::Child>,
    tools: FfmpegTools,
    log_path: PathBuf,
    /// Cache files currently being transcoded (one job per target).
    cache_jobs: HashSet<PathBuf>,
    /// ffprobe results keyed by `cache::key` (path + size + mtime).
    probe_cache: HashMap<String, Option<cache::SourceInfo>>,
}

impl Runtime {
    /// Perform the I/O an action asks for. `Some(code)` means "exit now".
    fn execute(&mut self, actions: Vec<Action>) -> Option<i32> {
        for action in actions {
            match action {
                Action::StartRenderers(specs) => {
                    for spec in specs {
                        self.start(spec);
                    }
                }
                Action::StopRenderer(monitor) => self.stop(&monitor_label(&monitor)),
                Action::SetPaused(paused) => {
                    for child in self.children.values() {
                        child.set_paused(paused);
                    }
                }
                Action::Persist => {
                    if let Err(error) = ConfigStore::new(&self.cfg_dir).save(&self.state.config) {
                        log(&self.log_path, &format!("cannot save config: {error}"));
                    }
                    if !self.portable {
                        sync_autostart(
                            &self.agent_exe,
                            self.state.config.settings.start_with_windows,
                            &self.log_path,
                        );
                        if self.state.config.settings.keep_agent_alive {
                            self.start_keeper();
                        } else {
                            self.stop_keeper();
                        }
                    }
                }
                Action::Broadcast(events) => {
                    for event in &events {
                        log_event(&self.log_path, event);
                    }
                    self.registry.broadcast(&events);
                }
                Action::Reply(channel, event) => {
                    // `apply` records; the main loop performs the send.
                    let _ = channel.send(event);
                }
                Action::Import { paths, reply } => self.import(paths, reply),
                Action::ReadLogs { tail_lines, reply } => self.read_logs(tail_lines, reply),
                Action::ClearCache => {
                    let (files, bytes) = cache::clear(&self.state.cache_dir);
                    log(
                        &self.log_path,
                        &format!(
                            "downscale cache cleared files={files} freed_mb={}",
                            bytes / 1_048_576
                        ),
                    );
                }
                Action::PruneCache => self.prune_cache("library"),
                Action::Log(message) => log(&self.log_path, &message),
                Action::Exit => return Some(0),
            }
        }
        None
    }

    fn start(&mut self, spec: StartSpec) {
        let label = monitor_label(&spec.monitor);
        // A file that vanished between planning and spawning is missing, not a crash.
        if !spec.path.exists() {
            log(
                &self.log_path,
                &format!("wallpaper missing monitor={label} file={}", spec.path.display()),
            );
            let _ = self.tx.send(Command::MissingFile { monitor: spec.monitor });
            return;
        }
        let playback = self.playback_path(&spec);
        let request = SpawnRequest {
            exe: self.renderer_exe.clone(),
            args: renderer_args(&self.state, &spec, &playback),
        };
        match spawn_renderer(&self.job, &request, &spec.instance) {
            Ok(child) => {
                log(
                    &self.log_path,
                    &format!("renderer pid={} monitor={label}", child.pid),
                );
                if let Some(status) = self
                    .state
                    .renderers
                    .iter_mut()
                    .find(|status| status.monitor == label)
                {
                    status.pid = Some(child.pid);
                    status.state = bim_ipc::RendererStateDto::Running;
                }
                self.children.insert(label, child);
                self.watch_metrics(&spec);
            }
            Err(error) => {
                log(&self.log_path, &format!("cannot start renderer: {error}"));
                let _ = self.tx.send(Command::RendererExited {
                    monitor: spec.monitor,
                    code: Some(2),
                    now: Instant::now(),
                });
            }
        }
    }

    /// The file this renderer should play: a screen-sized cache when one is
    /// ready, otherwise the source plus a background transcode job.
    fn playback_path(&mut self, spec: &StartSpec) -> PathBuf {
        let settings = &self.state.config.settings;
        let fit = settings.fit;
        if !settings.downscale_cache || fit == Fit::Original {
            return spec.path.clone();
        }

        let Some(key) = cache::key(&spec.path) else {
            return spec.path.clone();
        };
        let info = match self.probe_cache.get(&key) {
            Some(info) => *info,
            None => {
                let info = self
                    .tools
                    .ffprobe
                    .as_deref()
                    .and_then(|probe| cache::probe(probe, &spec.path));
                self.probe_cache.insert(key.clone(), info);
                info
            }
        };
        let Some(info) = info else {
            return spec.path.clone();
        };
        // An unknown duration could be a feature-length file, so only copy what
        // we know is short enough to be worth transcoding.
        let cacheable = info
            .duration_secs
            .is_some_and(|seconds| seconds > 0.0 && seconds <= cache::MAX_CACHE_SECONDS);
        if !cacheable {
            return spec.path.clone();
        }

        let rect = (spec.rect.w.max(0) as u32, spec.rect.h.max(0) as u32);
        let Some(plan) = cache::plan((info.width, info.height), rect, fit) else {
            return spec.path.clone();
        };
        let target = cache::cache_path(&self.state.cache_dir, &key, &plan);
        if cache::is_ready(&target) {
            log(
                &self.log_path,
                &format!("downscale cache using {}", target.display()),
            );
            return target;
        }

        let Some(ffmpeg) = self.tools.ffmpeg.clone() else {
            return spec.path.clone();
        };
        if !self.cache_jobs.insert(target.clone()) {
            // A job for this exact target is already running.
            return spec.path.clone();
        }
        let source = spec.path.clone();
        let tx = self.tx.clone();
        log(
            &self.log_path,
            &format!(
                "downscale cache building {} -> {} ({}x{})",
                source.display(),
                target.display(),
                plan.width,
                plan.height
            ),
        );
        let job_target = target;
        std::thread::spawn(move || {
            let (ok, detail) = match cache::ensure(&ffmpeg, &source, &job_target, &plan) {
                Ok(()) => (true, String::new()),
                Err(error) => (false, error.to_string()),
            };
            let _ = tx.send(Command::CacheDone {
                source,
                target: job_target,
                ok,
                detail,
            });
        });
        spec.path.clone()
    }

    /// Delete cache files whose source is no longer in the library. With the
    /// setting off, anything left behind (a copy that finished late, or a file
    /// a renderer still held open) is removed too.
    fn prune_cache(&mut self, reason: &str) {
        let (what, files, bytes) = if self.state.config.settings.downscale_cache {
            let keep: HashSet<String> = self
                .state
                .config
                .library
                .iter()
                .filter_map(|wallpaper| cache::key(&wallpaper.path))
                .collect();
            let (files, bytes) = cache::prune(&self.state.cache_dir, &keep);
            ("pruned", files, bytes)
        } else {
            let (files, bytes) = cache::clear(&self.state.cache_dir);
            ("cleared", files, bytes)
        };
        if files > 0 {
            log(
                &self.log_path,
                &format!(
                    "downscale cache {what} ({reason}) files={files} freed_mb={}",
                    bytes / 1_048_576
                ),
            );
        }
    }

    /// Imports made while ffmpeg could not be found have no thumbnail (the
    /// video path is stored instead) and no duration. Rebuild them once, off
    /// the main loop, so existing libraries heal after the installer is fixed.
    fn repair_media(&self) {
        if self.tools.ffmpeg.is_none() && self.tools.ffprobe.is_none() {
            return;
        }
        let todo: Vec<(Uuid, PathBuf)> = self
            .state
            .config
            .library
            .iter()
            .filter(|wallpaper| !wallpaper.missing)
            .filter(|wallpaper| library::needs_thumb(wallpaper) || wallpaper.duration_ms.is_none())
            .map(|wallpaper| (wallpaper.id, wallpaper.path.clone()))
            .collect();
        if todo.is_empty() {
            return;
        }
        log(
            &self.log_path,
            &format!("repairing media for {} wallpaper(s)", todo.len()),
        );
        let tools = self.tools.clone();
        let thumbs_dir = self.state.thumbs_dir.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for (id, path) in todo {
                let (thumb, duration_ms) = library::refresh_media(&tools, id, &path, &thumbs_dir);
                if thumb.is_none() && duration_ms.is_none() {
                    continue;
                }
                let item = MediaRepair {
                    id,
                    thumb,
                    duration_ms,
                };
                let _ = tx.send(Command::MediaRepaired(item));
            }
        });
    }

    fn stop(&mut self, label: &str) {
        if let Some(mut child) = self.children.remove(label) {
            let _ = child.process.kill();
            let _ = child.process.wait();
            log(&self.log_path, &format!("renderer stopped monitor={label}"));
        }
    }

    fn reap(&mut self) -> Vec<(String, Option<i32>)> {
        let mut dead = Vec::new();
        let mut finished = Vec::new();
        for (label, child) in self.children.iter_mut() {
            if !child.is_alive() {
                let code = child
                    .process
                    .try_wait()
                    .ok()
                    .flatten()
                    .and_then(|status| status.code());
                dead.push((label.clone(), code));
                finished.push(label.clone());
            }
        }
        for label in finished {
            self.children.remove(&label);
        }
        dead
    }

    fn watch_metrics(&self, spec: &StartSpec) {
        let pipe = renderer_pipe_name(&spec.instance);
        let monitor = spec.monitor.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut connection = loop {
                match bim_ipc::PipeClient::connect(&pipe, Duration::from_millis(500)) {
                    Ok(connection) => break connection,
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    Err(_) => return,
                }
            };
            loop {
                let Ok(bytes) = read_frame(&mut connection) else {
                    return;
                };
                let Ok(event) = decode::<Event>(&bytes) else {
                    continue;
                };
                match event {
                    Event::Metrics(batch) => {
                        for entry in batch {
                            if tx
                                .send(Command::RendererMetrics {
                                    monitor: monitor.clone(),
                                    snapshot: entry.snapshot,
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                    Event::Error { detail } => {
                        let _ = tx.send(Command::Log(format!("renderer: {detail}")));
                    }
                    _ => {}
                }
            }
        });
    }

    fn import(&mut self, paths: Vec<PathBuf>, reply: Sender<Event>) {
        // ffmpeg probing can take seconds per file; it must not stall
        // renderer supervision or the tray. The GUI polls for the result.
        let _ = reply.send(Event::StateChanged(self.state.to_dto()));
        let tx = self.tx.clone();
        let thumbs_dir = self.state.thumbs_dir.clone();
        let tools = self.tools.clone();
        std::thread::spawn(move || {
            let mut wallpapers = Vec::new();
            let mut errors = Vec::new();
            for path in paths {
                match library::import(&path, &thumbs_dir, &tools) {
                    Ok(wallpaper) => wallpapers.push(wallpaper),
                    Err(error) => errors.push(format!("{}: {error}", path.display())),
                }
            }
            let _ = tx.send(Command::Imported { wallpapers, errors });
        });
    }

    fn read_logs(&self, tail_lines: u32, reply: Sender<Event>) {
        let count = tail_lines as usize;
        let mut lines = bim_core::logfile::tail(&self.log_path, count);
        let renderer_log = self.log_path.with_file_name("renderer.log");
        lines.extend(bim_core::logfile::tail(&renderer_log, count));
        let _ = reply.send(Event::Logs { lines });
    }

    fn shutdown(&mut self) {
        let labels: Vec<String> = self.children.keys().cloned().collect();
        for label in labels {
            self.stop(&label);
        }
        log(&self.log_path, "agent stop");
    }

    /// Single-flight; never starts a second keeper; missing keeper is not fatal.
    fn start_keeper(&mut self) {
        // Drop an already-finished keeper handle before re-checking.
        if let Some(child) = &mut self.keeper
            && child.try_wait().ok().flatten().is_some()
        {
            self.keeper = None;
        }
        if self.keeper.is_some() {
            return;
        }
        let keeper_exe = self.agent_exe.with_file_name("keeper.exe");
        if !keeper_exe.exists() {
            log(
                &self.log_path,
                &format!("keeper not found at {}; running without it", keeper_exe.display()),
            );
            return;
        }
        let mut command = std::process::Command::new(&keeper_exe);
        command
            .arg("--pid")
            .arg(std::process::id().to_string())
            .arg("--exe")
            .arg(&self.agent_exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match command.spawn() {
            Ok(child) => {
                log(&self.log_path, &format!("keeper started pid={}", child.id()));
                self.keeper = Some(child);
            }
            Err(error) => log(&self.log_path, &format!("cannot start keeper: {error}")),
        }
    }

    fn stop_keeper(&mut self) {
        if let Some(mut child) = self.keeper.take() {
            let _ = child.kill();
            let _ = child.wait();
            log(&self.log_path, "keeper stopped");
        }
    }
}

/// Re-scan library file existence (I/O belongs here, not in `apply`) and feed
/// `Command::LibraryRescanned`. `apply` returns `needs_rescan`.
fn rescan_library(state: &crate::state::AgentState, tx: &Sender<Command>) {
    let entries = state
        .config
        .library
        .iter()
        .map(|wallpaper| (wallpaper.id, wallpaper.path.exists()))
        .collect();
    let _ = tx.send(Command::LibraryRescanned(entries));
}

fn snapshot_monitors() -> Vec<MonitorDto> {
    MonitorWatcher::new()
        .snapshot()
        .into_iter()
        .map(to_dto)
        .collect()
}

fn to_dto(monitor: MonitorRect) -> MonitorDto {
    MonitorDto {
        key: monitor.key,
        x: monitor.rect.x,
        y: monitor.rect.y,
        w: monitor.rect.w,
        h: monitor.rect.h,
        dpi: monitor.dpi,
    }
}

fn sync_autostart(exe: &Path, want: bool, log_path: &Path) {
    if autostart::is_enabled() == want {
        return;
    }
    if let Err(error) = autostart::set_enabled(exe, want) {
        log(log_path, &format!("cannot update autostart: {error}"));
    }
}

fn renderer_path(agent_exe: &Path) -> PathBuf {
    if let Some(path) = std::env::var_os("BIM_RENDERER") {
        return PathBuf::from(path);
    }
    agent_exe
        .parent()
        .map(|dir| dir.join("renderer.exe"))
        .unwrap_or_else(|| PathBuf::from("renderer.exe"))
}

fn renderer_pipe_name(instance: &str) -> String {
    format!("bim-renderer-{instance}")
}

fn renderer_args(state: &AgentState, spec: &StartSpec, playback: &Path) -> Vec<String> {
    let settings = &state.config.settings;
    let video = spec.video.sanitized();
    let mut args = vec![
        "--file".to_string(),
        playback.display().to_string(),
        "--fps".to_string(),
        fps_arg(settings.fps_cap).to_string(),
        "--fit".to_string(),
        fit_arg(settings.fit).to_string(),
        "--rect".to_string(),
        format!(
            "{},{},{},{}",
            spec.rect.x, spec.rect.y, spec.rect.w, spec.rect.h
        ),
        "--pipe".to_string(),
        renderer_pipe_name(&spec.instance),
        // The renderer keeps its own policy (battery/fullscreen/lock) and
        // honours the agent's pause event on top of it.
        flag(settings.pause_on_battery, "pause-on-battery"),
        flag(settings.pause_on_fullscreen, "pause-on-fullscreen"),
        flag(settings.pause_on_lock, "pause-on-lock"),
        flag(settings.pause_on_minimized, "pause-on-minimized"),
        flag(settings.pause_on_screen_off, "pause-on-screen-off"),
    ];
    args.extend([
        flag(video.muted, "muted"),
        "--brightness".to_string(), video.brightness.to_string(),
        "--contrast".to_string(), video.contrast.to_string(),
        "--saturation".to_string(), video.saturation.to_string(),
        "--hue".to_string(), video.hue.to_string(),
        "--gamma".to_string(), video.gamma.to_string(),
        "--speed".to_string(), format!("{:.6}", video.speed),
    ]);
    if let Some(gpu) = &spec.gpu {
        args.extend([
            "--gpu-luid".to_string(),
            gpu.luid.to_string(),
            "--gpu-name".to_string(),
            gpu.name.clone(),
        ]);
    }
    args
}

fn flag(enabled: bool, name: &str) -> String {
    if enabled {
        format!("--{name}")
    } else {
        format!("--no-{name}")
    }
}

fn fps_arg(cap: FpsCap) -> u8 {
    match cap {
        FpsCap::Fps30 => 30,
        FpsCap::Fps60 => 60,
        FpsCap::Source => 0,
    }
}

fn fit_arg(fit: Fit) -> &'static str {
    match fit {
        Fit::Cover => "cover",
        Fit::Contain => "contain",
        Fit::Stretch => "stretch",
        Fit::Original => "original",
    }
}

fn log_event(path: &Path, event: &Event) {
    match event {
        Event::RendererCrashed {
            monitor,
            attempt,
            blacklisted,
        } => log(
            path,
            &format!("renderer crashed monitor={monitor} attempt={attempt} blacklisted={blacklisted}"),
        ),
        Event::MonitorChanged(monitors) => {
            log(path, &format!("monitors changed count={}", monitors.len()));
        }
        Event::Error { detail } => log(path, &format!("error: {detail}")),
        _ => {}
    }
}

pub fn agent_log_path() -> PathBuf {
    if let Some(dir) = std::env::var_os("BIM_LOG_DIR") {
        return PathBuf::from(dir).join("agent.log");
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("BIMWallpaper").join("logs").join("agent.log")
}

fn log(path: &Path, message: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    bim_core::logfile::append(path, &format!("{stamp} {message}"));
}

#[cfg(test)]
mod tests {
    use super::renderer_args;
    use crate::command::StartSpec;
    use crate::desired::Rect;
    use crate::state::AgentState;
    use bim_core::monitor::MonitorKey;
    use bim_core::types::{GpuSelection, VideoSettings};
    use std::path::{Path, PathBuf};

    fn spec(gpu: Option<GpuSelection>) -> StartSpec {
        StartSpec {
            monitor: MonitorKey {
                edid: None,
                device_id: None,
                device_name: r"\\.\DISPLAY1".into(),
                adapter_luid: 0,
            },
            rect: Rect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            path: PathBuf::from(r"C:\v\a.mp4"),
            instance: "test".into(),
            video: VideoSettings::default(),
            gpu,
        }
    }

    fn pair(args: &[String], flag: &str) -> Option<String> {
        args.windows(2)
            .find(|window| window[0] == flag)
            .map(|window| window[1].clone())
    }

    #[test]
    fn renderer_args_include_the_selected_gpu_and_omit_it_for_auto() {
        let state = AgentState::default();
        let auto = renderer_args(&state, &spec(None), Path::new(r"C:\v\a.mp4"));
        assert!(!auto.iter().any(|arg| arg == "--gpu-luid"));
        assert!(!auto.iter().any(|arg| arg == "--gpu-name"));

        let gpu = GpuSelection {
            luid: 0x0000_0001_0000_0002,
            name: "NVIDIA GeForce RTX 4070".into(),
        };
        let selected = renderer_args(&state, &spec(Some(gpu)), Path::new(r"C:\v\a.mp4"));
        assert_eq!(pair(&selected, "--gpu-luid").as_deref(), Some("4294967298"));
        assert_eq!(
            pair(&selected, "--gpu-name").as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
    }

    #[test]
    fn renderer_args_play_the_cached_file_when_one_is_ready() {
        let state = AgentState::default();
        let args = renderer_args(
            &state,
            &spec(None),
            Path::new(r"C:\cache\abc-cover-2560x1600.mp4"),
        );
        assert_eq!(
            pair(&args, "--file").as_deref(),
            Some(r"C:\cache\abc-cover-2560x1600.mp4")
        );
    }
}









