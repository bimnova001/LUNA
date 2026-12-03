# Phase 3 — LUNA GUI + push + keeper wiring Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add `gui.exe` (LUNA, Tauri 2) as a pure IPC client, with protocol v3 push, `Recover`, decoupled spanning, agent-launched keeper, and localized agent tray — nothing gets built before the ordered steps below.

**Architecture:** `apply()` stays pure; I/O only in agent main loop. GUI holds no authoritative state. Push goes on a **dedicated subscription connection**; request/response connections are unchanged. New `crates/gui` Tauri 2 + Svelte + TypeScript binary `gui.exe`.

**Tech Stack:** Rust 1.85+ (edition 2024), `windows`, `bim_ipc`, `bim_agent`, `bim_keeper`, `bim_core`, `bim_win`, `tauri = 2`, `tauri-build`, `@tauri-apps/api`, Svelte + Vite + TS, Node 26/npm 11, `@tauri-apps/cli`, MIT, `assets/luna.svg`. Windows 10 1903+/11 x86_64; WebView2 Evergreen.

**Spec:** `docs/superpowers/specs/2026-12-03-phase3-luna-gui-design.md`

## Global Constraints

- Windows 10 1903+ / Windows 11, x86_64. No extra runtime besides WebView2 Evergreen. Rust floor 1.85. Tauri 2.
- **No error dialogs ever.** No `MessageBoxW`, no WER UI; every path logs. `bim_win::dialogs::suppress_error_dialogs()` + panic hook + `logfile`. No panic on user input. No crash. No memory leak.
- **`PROTOCOL_VERSION = 3`.** `Hello` protocol check stays; mismatched protocol → `Event::Error`. `encode -> Result`; `MAX_FRAME`; malformed → `Event::Error`.
- **App name `LUNA`.** `gui.exe`, window class `LUNA`, `identifier com.bimnova.luna`, product `LUNA`, tray `LUNA`, `assets/luna.svg`. **Internals stay `bim_*`.** No `%APPDATA%\LUNA` rename; no pipe rename. Config `%APPDATA%\BIMWallpaper`; logs `%LOCALAPPDATA%\BIMWallpaper\logs`.
- **i18n Thai default + English.** `Settings.language` `Language::{Th,En}`; no hardcoded English in GUI; agent tray localized; `tray.*` keys.
- **`apply()` pure.** `Command -> apply -> Vec<Action>`; I/O only in `main_loop`; no `Command::Persist`, it is `Action::Persist`.
- **One agent** per session (`Local\bim-wallpaper-agent-<session>`). Pipe `\\.\pipe\bim-wallpaper-<session>`. `AGENT_CLIENT` `ClientKind::Gui`.
- **`Shutdown`/`TrayQuit` → agent exit 0; keeper does not revive. `keep_agent_alive` default `true`; `!portable` (`BIM_CONFIG_DIR`) disables autostart + keeper. `CREATE_NO_WINDOW`.**
- **`start_with_windows`** via `Action::Persist -> sync_autostart`. `spanning` opt-in off by default. No `MessageBox`.
- **TDD**; `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, full `#[ignore]`d real-desktop suite, **measured RSS** for agent + `gui.exe`, no leftovers. No secrets. `.superpowers/` ignored. **commits frequent**; **no building before design approval** (done).

## Review Focus

The five inputs/failure modes most likely to bite a real user, each pinned by a test in the owning task:

1. **agent down / pipe absent / agent crash while GUI open** → GUI shows disconnected, reconnects, never dialog, agent unaffected. (Task 7 + 14)
2. **agent restart / renderer restart / `GaveUp` / renderer crash while subscribed** → no duplicate or lost `StateChanged`, `RendererCrashed`, `Metrics`; ordering single-threaded; subscription push-failure drops that client; request/response unaffected. (Task 2 + 3 + 14)
3. **spanning on with no spanning wallpaper / `SetSpanning{None}` / `SetSpanning` vs `SetSettings.spanning`** → no renderer, no crash; pick vs toggle decoupled. (Task 3 + 10 + 14)
4. **blacklisted / missing / `GaveUp` wallpaper** → shown, no renderer, `Request::Recover{id}` actually revives; broken file can't blacklist a working wallpaper wrongly. (Task 3 + 12 + 14)
5. **agent already running / `Shutdown` + keeper / GUI closed** → single instance; no second keeper; no revive after clean exit; `gui.exe` closed → 0 RAM; agent keeps playing. (Task 4 + 8 + 14)

---

### Task 1: `bim_ipc` protocol v3 (+ `Subscribe`, `Recover`, `StateChanged`, `SetSpanning` shape)

**Files:**
- Modify: `crates/ipc/src/messages.rs`, `crates/ipc/src/lib.rs`
- Modify: `crates/ipc/tests/agent_protocol.rs`, `crates/ipc/tests/pipe_roundtrip.rs`
- Test: `crates/ipc/src/messages.rs`, `crates/ipc/tests/agent_protocol.rs`

**Interfaces:**
- Consumes: current `Request`, `Event`, `PROTOCOL_VERSION=2`, `encode`, `decode`, `AgentStateDto` (`paused`).
- Produces: `pub const PROTOCOL_VERSION: u16 = 3`; `Request::Subscribe { kind: ClientKind }`; `Request::Recover { id: Uuid }`; `Event::StateChanged(AgentStateDto)` (replaces `Event::State`); `Request::SetSpanning { wallpaper: Option<Uuid> }` unchanged shape (semantics change in agent); `ClientKind::Gui`. `Request`/`Event` serde unchanged otherwise. Keep `encode -> Result<_, serde_json::Error>`.
- NOTE: call sites constructing `Event::State` (`crates/agent`, `crates/ipc`, tests, `smoke-*.ps1` strings) must be updated. No `State` variant remains.

- [ ] **Step 1: Write failing test** — `event_state_changed_roundtrips`, `request_subscribe_recover_roundtrip`, `protocol_version_is_3`, `event_state_is_gone`.
- [ ] **Step 2: Run** `cargo test -p bim_ipc` — **Expected FAIL**.
- [ ] **Step 3: Implement** rename + new variants + version bump.
- [ ] **Step 4: Run** `cargo test -p bim_ipc`, then `cargo test --workspace`, clippy — **PASS** (migrate call sites).
- [ ] **Step 5: Commit** `feat(ipc): protocol v3 StateChanged/Subscribe/Recover`.

### Task 2: agent push registry + persistent subscription + broadcast forwarding

**Files:**
- Modify: `crates/agent/src/ipc_server.rs`, `crates/agent/src/main_loop.rs`, `crates/agent/src/command.rs`
- Create: `crates/agent/src/clients.rs` (or `ipc_server` submodule)
- Test: `crates/agent/src/ipc_server.rs`, `crates/agent/tests/ipc_roundtrip.rs`, `crates/agent/tests/push.rs`

**Interfaces:**
- Consumes: `bim_ipc` Task 1; `PipeServer` `PIPE_UNLIMITED_INSTANCES`; `unsafe impl Send for PipeConn`; `serve_one`.
- Produces: `ClientRegistry` (`register(Sender<Event>) -> ClientId`, `unregister`, `broadcast(Vec<Event>)`, drop-on-failure); `Request::Subscribe` → `Command::Subscribe { kind, sink: Sender<Event> }`; `serve_one` keeps subscription connection open; `Event::Ready` + replay `StateChanged`; `Runtime::execute(Action::Broadcast)` forwards to registry + log; `changed()` also `Action::Broadcast(vec![Event::StateChanged(..)])`.
- No change to `bim_ipc::client::request`; request/response `serve_one` one-shot path preserved; `MAX_CONNECTIONS` counts subscriptions; malformed never panic.

- [ ] **Step 1: Write failing test** — `subscribe_receives_ready_replay_and_pushed_state_changed`; `broadcast_drops_dead_client`; `request_response_still_works_alongside_subscription`; `changed_broadcasts_state_changed`.
- [ ] **Step 2: Run** `cargo test -p bim_agent` — **FAIL**.
- [ ] **Step 3: Implement** registry + `Command::Subscribe` + `execute` forward + `changed` broadcast.
- [ ] **Step 4: Run** `cargo test -p bim_agent`, `cargo test -p bim_ipc`, clippy — **PASS**. Confirm existing `ipc_roundtrip`/`agent_smoke` still green.
- [ ] **Step 5: Commit** `feat(agent): per-client push registry + persistent subscription`.

### Task 3: `Request::Recover`, `SetSpanning` decouple, missing/blacklisted rescan

**Files:**
- Modify: `crates/agent/src/command.rs`, `crates/agent/src/main_loop.rs`, `crates/core/src/library.rs`, `crates/agent/src/desired.rs`
- Test: `crates/agent/src/command.rs`, `crates/core/src/library.rs`, `crates/agent/src/desired.rs`, `crates/agent/tests/agent_smoke.rs`

**Interfaces:**
- Consumes: `library::bump_crash`, `library::set_missing`, `library::mark_missing`, `RendererStateDto::GaveUp`, `applied`, `retry_at`, `policies`.
- Produces: `Request::Recover{id}` → `Command::FromPipe`; `Request::SetSpanning` sets only `SpanSettings.wallpaper`; `library::reset_crash(wallpapers, id)`; `library::set_missing(...,false)`; `reconcile` clears + `Action::Persist`; rescan `path.exists()`.
- `SetSpanning{None}` no longer disables `settings.spanning`. `spanning=true && no wallpaper` → no renderer.

- [ ] **Step 1: Write failing test** — `recover_clears_blacklist_missing_gave_up_and_restarts`, `set_spanning_does_not_touch_spanning_flag`, `set_spanning_none_clears_pick_without_disabling`, `spanning_without_wallpaper_no_renderer`, `missing_rescan_clears_when_file_returns`, `reset_crash_resets_count`.
- [ ] **Step 2: Run** `cargo test -p bim_agent` — **FAIL**.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p bim_agent`, `cargo test -p bim_core`, full `cargo test --workspace`, clippy — **PASS**.
- [ ] **Step 5: Commit** `feat(agent): Recover, decoupled spanning, missing/blacklisted rescan`.

### Task 4: keeper wiring in `agent.exe`

**Files:**
- Modify: `crates/agent/src/main_loop.rs`, `crates/agent/src/state.rs`
- Test: `crates/agent/src/main_loop.rs`, `crates/agent/tests/agent_smoke.rs`

**Interfaces:**
- Consumes: `bim_keeper` binary `keeper.exe`; `CREATE_NO_WINDOW`; `Action::Persist`.
- Produces: `fn start_keeper(agent_exe, agent_pid, log_path) -> Option<u32>`; `Runtime.keeper: Option<Child>`; `keep_agent_alive`; `!portable` gate; single-flight; `Shutdown`/`TrayQuit` stops keeper; order stop renderers → drop pipe → stop keeper → exit 0; `keep_agent_alive=false` kills keeper; not restarted when keeper revives agent; `SetSettings` toggling.
- Requires `keeper.exe` built next to `agent.exe`; missing keeper → log, continue (no dialog).

- [ ] **Step 1: Write failing test** — `keeper_spawned_when_alive`; `no_keeper_when_disabled`; `no_keeper_when_portable`; `shutdown_stops_keeper`; `single_flight`.
- [ ] **Step 2: Run** `cargo test -p bim_agent` — **FAIL**.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p bim_agent`, `cargo test -p bim_keeper`, full suite, clippy; ignored smoke `smoke-keeper` still green; **no revive after `Shutdown`**; no second keeper — **PASS**.
- [ ] **Step 5: Commit** `feat(agent): launch keeper when keep_agent_alive`.

### Task 5: agent tray i18n + `LUNA`

**Files:**
- Modify: `crates/agent/src/tray.rs`, `crates/agent/src/main_loop.rs`
- Modify: `crates/core/src/types.rs` (only if `Language` helpers needed — no API change expected)
- Create: `crates/agent/src/i18n.rs`
- Test: `crates/agent/src/i18n.rs`, `crates/agent/src/tray.rs`

**Interfaces:**
- Produces: `i18n::t(lang, key) -> &'static str`, `Language::{Th,En}`, keys `tray.pause`, `tray.resume`, `tray.toggle_spanning`, `tray.quit`, `tray.tooltip`; Thai default; tooltip `LUNA`; re-read `settings.language` on persist; Thai strings keep the existing fixes.
- Current hardcoded Thai items (`หยุดชั่วคราว`,`เล่นต่อ`,`สลับโหมดต่อจอ`,`ออก`) become keys.

- [ ] **Step 1: Write failing test** — `thai_default_keys`, `english_keys`, `tooltip_luna`, `menu_ids_unchanged`.
- [ ] **Step 2: Run** `cargo test -p bim_agent` — **FAIL**.
- [ ] **Step 3: Implement** `i18n` + wire `Tray::pump`.
- [ ] **Step 4: Run** `cargo test -p bim_agent`, clippy — **PASS**.
- [ ] **Step 5: Commit** `feat(agent): localized tray, LUNA`.

### Task 6: `crates/gui` Tauri 2 scaffold (`gui.exe`, `LUNA`, no dialog, `apply` boundary)

**Files:**
- Create: `crates/gui/Cargo.toml`, `crates/gui/src/main.rs`, `crates/gui/src/lib.rs`, `crates/gui/tauri.conf.json`, `crates/gui/build.rs`, `crates/gui/capabilities/*`
- Create: `crates/gui/ui/*` (Svelte + Vite + TS scaffold; `assets/luna.svg` → `icons/`)
- Modify: `Cargo.toml` workspace members
- Create: `crates/gui/icons/*` (from `assets/luna.svg`, `tauri icon` or `rsvg-convert`; note `magick` not guaranteed)

**Interfaces:**
- Produces: binary `gui.exe`, product `LUNA`, `windows_subsystem="windows"`, `suppress_error_dialogs` + panic hook + logfile `gui.log`, `identifier com.bimnova.luna`, `frontendDist`, `devUrl`, `beforeDevCommand/beforeBuildCommand`. No network needed at runtime.
- `apply()` boundary unchanged in agent. GUI holds no authoritative state.

- [ ] **Step 1:** scaffold + `cargo build -p bim_gui`; `npx @tauri-apps/cli icon assets/luna.svg`; `npm i`; **PASS** builds.
- [ ] **Step 2:** verify window opens named `LUNA`, app id, **no dialog**, `gui.exe` `SetErrorMode`, panic hook, `gui.log`. (manual + `cargo test -p bim_gui`.)
- [ ] **Step 3: Commit** `feat(gui): tauri 2 LUNA scaffold`.

### Task 7: GUI agent client (pipe + `Subscribe` thread + reconnect + Tauri events + rebuild)

**Files:**
- Create: `crates/gui/src/agent.rs`, `crates/gui/src/commands.rs`
- Modify: `crates/gui/src/main.rs`, `crates/gui/ui/*`
- Test: `crates/gui/src/agent.rs`, `crates/gui/tests/*`

**Interfaces:**
- Consumes: `bim_ipc::client::request`, `Request`, `Event`, `PROTOCOL_VERSION`, `ClientKind::Gui`, `PipeClient`, `read_frame`, `decode`.
- Produces: `Agent::request(Request) -> Result<Event,String>` (no dialog); `Subscribe` dedicated connection emitting Tauri events `agent://state-changed`, `agent://monitor-changed`, `agent://renderer-crashed`, `agent://metrics`, `agent://connected`, `agent://disconnected`; `Hello` protocol check; `GetState` rebuild; reconnect loop; `GetLogs`; `Recover`; `SetSpanning`; `SetSettings`. `PROTOCOL_VERSION=3`.
- Request/response + subscription connections are separate; no GUI authoritative state.

- [ ] **Step 1: Write failing test** — `hello_protocol_mismatch_error`, `request_maps_event`, `subscribe_replays_state_changed`, `reconnect_on_agent_loss`, `no_state_on_disconnect`.
- [ ] **Step 2:** `cargo test -p bim_gui` — **FAIL**.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `cargo test -p bim_gui`, full workspace, clippy — **PASS**.
- [ ] **Step 5: Commit** `feat(gui): agent pipe client + push + reconnect`.

### Task 8: GUI shell + i18n Thai/English + navigation + close→exit + `LUNA`

**Files:**
- Modify: `crates/gui/ui/*`, `crates/gui/src/*`
- Create: `crates/gui/ui/src/i18n.*`, `crates/gui/ui/src/*`

**Interfaces:**
- Produces: app shell `LUNA`, nav (Wallpapers/Monitors/Settings/Status/Logs `*.nav` keys), `t()` with `Language::{Th,En}` + `settings.language` + default Thai + persisted via `SetSettings`, `assets/luna.svg` header, `close→exit` (no GUI tray; agent keeps running; `app.exit(0)` no leak), dark/light. No hardcoded English. No dialog.

- [ ] **Step 1:** scaffold shell + `i18n` + `close→exit`; keys `app.*`,`nav.*`,`tray.*`,`errors.*`.
- [ ] **Step 2:** manual + test `thai_default`, `switch_language_persists`, `close_exits`; **PASS**.
- [ ] **Step 3: Commit** `feat(gui): shell + i18n + close→exit`.

### Task 9: Wallpapers page (import / remove / per-monitor assign)

**Files:**
- Create `crates/gui/ui/src/routes/wallpapers.*`
- keys `wallpapers.*`

**Interfaces:**
- Consumes: `ImportVideos`, `RemoveWallpaper`, `Assign`, `GetState`, `StateChanged`, `Recover`, `GetMetrics`.
- Shows library (`title`, `path`, `duration_ms`, `thumb`, `blacklisted`, `missing`, `crash_count`); grid; import (drag-drop + picker `*.mp4/*.mkv/*.webm/*.mov`); `Assign{monitor,wallpaper}`; pick target monitor; currently-playing highlight; no crash on `blacklisted`/`missing`.

- [ ] **Step 1:** failing UI/store test; **Step 2:** run **FAIL**; **Step 3:** implement; **Step 4:** `cargo test -p bim_gui` + manual smoke — **PASS**; **Step 5: Commit** `feat(gui): wallpapers`.

### Task 10: Monitors page + spanning (opt-in toggle + pick, decoupled)

**Files:**
- Create `crates/gui/ui/src/routes/monitors.*`
- keys `monitors.*`

**Interfaces:**
- Consumes: `MonitorDto`, `MonitorKey`, `MonitorChanged`, `Assign`, `SetSpanning`, `SetSettings.spanning`, `TraySetSpanning`-equivalent `SetSettings`, renderers list.
- Shows `key`,`x,y,w,h`,`dpi`, per-monitor pick; **spanning opt-in `settings.spanning`** (toggle → `SetSettings`) + **spanning pick `SpanSettings.wallpaper`** (→ `SetSpanning`, does NOT auto-toggle; `None` clears pick); spanning=no wallpaper→no renderer.

- [ ] **Step 1–4:** TDD as Task 9; **Step 5: Commit** `feat(gui): monitors + spanning`.

### Task 11: Settings page (all `Settings` + reset + language + autostart + keeper)

**Files:**
- Create `crates/gui/ui/src/routes/settings.*`
- keys `settings.*`

**Interfaces:**
- `SetSettings{settings}` full `Settings`: `start_with_windows`, `language`, `fps_cap` (`Fps30|Fps60|Source`→30/60/0), `pause_on_battery`, `pause_on_fullscreen`, `pause_on_lock`, `keep_agent_alive`, `spanning`, `fit` (`Cover|Contain|Stretch|Original`); **Thai/English**; reset to `Settings::default()`; spanning pick → `SetSpanning`; `start_with_windows` persisted (agent syncs HKCU); `keep_agent_alive` → agent keeper; restart-on-change note (agent restarts renderer).
- Round-trip + no dialog; `start_with_windows` not written in portable.

- [ ] **Step 1–4:** TDD; **Step 5: Commit** `feat(gui): settings`.

### Task 12: Status page (renderers + paused + metrics + `Recover` + `GaveUp` + no-dialog)

**Files:**
- Create `crates/gui/ui/src/routes/status.*`
- keys `status.*`

**Interfaces:**
- Consumes: `RendererStatusDto` (`monitor`,`state`,`pid`,`attempt`,`blacklisted`), `RendererStateDto`, `AgentStateDto.paused`, `Metrics`, `RendererCrashed`, `GetMetrics`, `Pause`,`Resume`, `Recover{id}`.
- Shows per-renderer `Starting/Running/Stopped/GaveUp`, `pid`, `attempt`, `blacklisted`, `paused`, `fps`,`rss_bytes`,`vram_bytes`,`uptime_secs`; `Pause`/`Resume`; `Recover` for `blacklisted`/`missing`/`GaveUp`; no `GaveUp` extra UI beyond status; renderer restart notice; no dialog.

- [ ] **Step 1–4:** TDD; **Step 5: Commit** `feat(gui): status + recover`.

### Task 13: Logs page (`GetLogs`, no push)

**Files:**
- Create `crates/gui/ui/src/routes/logs.*`
- keys `logs.*`

**Interfaces:**
- `GetLogs{tail_lines} -> Event::Logs{lines}`; agent.log + renderer.log tail; refresh; no pushed `Logs`; no dialog.

- [ ] **Step 1–4:** TDD; **Step 5: Commit** `feat(gui): logs`.

### Task 14: Phase-3 verification — `gui.exe` smoke + measured RSS + README/status + ledger + commit

**Files:**
- Create `tools/smoke-gui.ps1`, `docs/.../ledger` update (`.superpowers`, gitignored)
- Modify `README.md` (Phase-3 status, `PROTOCOL_VERSION=3`, `Event::StateChanged`, keeper auto, `gui.exe`, `LUNA`, `assets/luna.svg`)

**Interfaces:**
- Reuses `bim_ipc`, agent smoke patterns. No product-code changes.

- [ ] **Step 1:** `cargo test --workspace`, clippy `-D warnings`.
- [ ] **Step 2:** full `cargo test --workspace -- --ignored --test-threads=1` on real desktop.
- [ ] **Step 3:** `tools/smoke-gui.ps1`: spawn agent + `gui.exe`; `GetState`; `Subscribe` `StateChanged`; import temp mp4; `Assign`; spanning on/off; `SetSpanning` pick; settings persist; `RendererCrashed`/`Metrics`; kill renderer → event; `Recover`; `Shutdown`; close `gui.exe`. No dialog; no leftovers (`agent`,`renderer`,`keeper`,`gui`). (agent already running → `Hello`/mutex; GUI closed→agent stays.)
- [ ] **Step 4:** **measure**: agent RSS; `gui.exe` RSS open vs **closed→0** (after exit); renderer unchanged; no `gui.exe`/`keeper` left; record numbers in ledger + README; `MessageBoxW` count 0.
- [ ] **Step 5:** update `README` status + `PROTOCOL_VERSION=3` + events + keeper + `LUNA` + `assets/luna.svg`; **Commit** `feat(gui): phase 3 LUNA smoke + verification + docs`.

---

## Self-review

1. **Spec coverage:** §2/§5/§7/§11 → Tasks 1–14. `Recover`(3,12), `Subscribe`(1,2,7), `SetSpanning`(1,3,10,11), keeper(4,11), `StateChanged`(1,2,7,9-14), tray i18n `LUNA`(5), `close→exit`(8), `assets/luna.svg`(6,8,14), `PROTOCOL_VERSION=3`(1,7,14), Thai default(8,11,14), `apply` pure(1-4), no dialog(6,7,8,9-14), `!portable`(4), `keep_agent_alive`(4,11), `start_with_windows`(3,11), `GaveUp`(3,12), `missing`(3,12), `blacklisted`(3,12), `GetLogs`(13), `fit/fps_cap/pause_*`(11), `CREATE_NO_WINDOW`(4), `MESSAGEBOX=0`(14). **Gap found & added:** README update = Task 14; `gui.log`=Task 6; `identifier`=Task 6; keeper single-flight=Task 4.
2. **Step scan:** each step one action + checkable result; no `TBD`. `Subscribe` replay + ordering detail intentionally "builder" per spec §10. `ClientRegistry` sync noted. No body transcription.
3. **Type consistency:** `PROTOCOL_VERSION=3`, `Event::StateChanged`, `Event::Logs`, `Event::Metrics`, `Request::Subscribe`, `Request::Recover{id}`, `Request::SetSpanning{wallpaper}`, `Request::SetSettings`, `Request::Pause/Resume`, `Request::Shutdown`, `Request::GetLogs`, `Request::GetMetrics`, `AgentStateDto.paused`, `RendererStatusDto`, `RendererStateDto`, `Settings`, `Fit`, `FpsCap`, `Language`, `ClientKind::Gui`, `Action::Persist`, `Command::Subscribe`, `ClientRegistry`, `bim_ipc::client::request` unchanged. (`Event::State` removed in Task 1; migrated.)
4. **Review Focus:** the five lines above each have a test in the owning task.
5. **Proportion:** ~14 compact tasks vs a broad spec; no code transcript.

**Execution note:** no worktree; work on current `main`. After this plan, choose subagent-driven vs inline (already used inline + TDD for Phase 1/2).
