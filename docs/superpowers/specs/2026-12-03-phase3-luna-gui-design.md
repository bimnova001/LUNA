# Phase 3 — LUNA GUI + push + keeper wiring (approach 2)

Date: 2026-12-03 (answers folded in 2026-12-04)
Status: **approach 2 chosen; 5 open questions answered; awaiting approval of this doc before any code**
Approach chosen by user: **option 2** ("เอา 2")
User addenda: app named **LUNA**; README in English, polished; good **SVG logo**; project is **public**; **"เน้นใช้ได้จริงเลย"** (emphasize it actually works end-to-end).

## 1. Intent and why

Phases 1–2 produced a verified, low-memory, crash-safe renderer + supervisor, reachable only over
a named pipe. Users cannot yet *use* LUNA: no window to pick a video, assign screens, toggle
spanning, or change settings. Phase 3 turns LUNA into a real app while preserving every Phase-1/2
guarantee (no crash, no leak, no dialog, low RAM, agent owns state).

We picked **approach 2** over the smaller "GUI + poll" and the larger "rename everything first":
ship a usable GUI *and* remove the polling workaround that Phase 2 documented, in one coherent
phase, without a big-bang rename.

## 2. Goals

- `gui.exe` (Tauri 2, product name **LUNA**, Thai default + English) that is a pure IPC client.
- **Push**: per-client registry; `StateChanged`, `MonitorChanged`, `RendererCrashed`, `Metrics`
  pushed to **subscribed GUI connections on a dedicated subscription connection**; request/response
  channel unaffected; poll kept as a fallback. **No pushed `Logs`.**
- **keeper wiring**: `agent.exe` launches `keeper.exe` for itself when `keep_agent_alive` is true;
  `keep_agent_alive=false` disables; `Shutdown`/`TrayQuit` still exit 0 and keeper does not revive.
- Library UI: import videos (drag-drop + picker), remove; per-monitor `Assign`; **spanning**
  opt-in toggle + pick (independent); settings (fps cap, fit, pause_on_battery/fullscreen/lock,
  start_with_windows, spanning, language, keep_agent_alive); pause/resume; logs view (`GetLogs`);
  **`Request::Recover`** recoverable from missing/blacklisted/GaveUp; one window.
- **Close LUNA exits `gui.exe` → 0 RAM**; the **agent tray stays**; reopen restarts the GUI. No
  GUI tray. (Chosen over close-to-tray.)
- **"Actually usable"**: builds clean on Windows; `cargo test --workspace` + full `#[ignore]`d
  suite + GUI smoke; **measured numbers** for agent + GUI RSS (GUI closed→0 after exit); no
  dialog; no crash on bad input.
- i18n Thai/English keys; **LUNA** branding; `assets/luna.svg` logo used in GUI + README.
- `tray.*` = the **agent** tray; Phase-3 also makes its labels honor `Settings.language`.
- `Event::State` is renamed **`Event::StateChanged`** and `changed()` also broadcasts under
  protocol **3**; `Action::Persist` (not `Command::Persist`) is where keeper/autostart sync.

## 3. Non-goals (this phase)

- No shader/HTML/WebView2 *wallpaper*; no Workshop/store; no sound; no auto-update; no cloud; no
  Android/macOS/Linux.
- No **full `bim_*`→LUNA rename** (pipe names, env, `%APPDATA%`, crate names). App name only.
  (Deferred; flag to reopen.)
- No new renderer work; no spanning algorithm changes (spanning-first unchanged).
- No persistent GUI-side authoritative state; GUI rebuilds from `GetState` + events.
- **No pushed `Logs`.** No `GaveUp`-clearing beyond `Request::Recover`. No editing config.toml
  from GUI. No GUI tray.
- **LGPL libmpv rebuild** before *publishing binaries*, tracked; README already warns.

## 4. Anti-goals / what would make this fail

- GUI holds authoritative state or writes config.toml directly.
- Push channel duplicates/fights the request/response channel; events out of order; pushes and
  replies sharing one stream.
- GUI leaks memory or blocks agent; agent crash dialogs; GUI crash takes agent down (separate
  process; GUI reconnects). Close→exit leaves no `gui.exe`.
- Breaking Phase-2 IPC silently → **`PROTOCOL_VERSION = 3`**; `Hello` protocol check stays.
- Keeper + `Shutdown` fighting (revive after user quit); two keepers.
- Thai rendering broken; hardcoded English; agent tray not localized.
- `SetSpanning` re-coupling pick with toggle; `SetSpanning{None}` disabling spanning.
- `recover` button that does nothing.
- Claiming "works" without run + measured RSS + green suite.

## 5. Constraints

- Windows 10 1903+/11 x86_64; no extra runtime besides WebView2 (Evergreen); Rust 1.85+; Tauri 2.
- Node 26 + npm 11 present; no `cargo-tauri` CLI (use `npx @tauri-apps/cli` or hand-rolled).
- Offline-friendly core; network only to fetch crates/npm once.
- **No dialogs / no panic / no leak**; reuse `bim_win::dialogs`, panic hook, logfile.
- Keep `apply()` pure; I/O in main loop; `encode -> Result`; `MAX_FRAME`.
- Same-session pipe `bim-wallpaper-<session>`; one agent (mutex).
- Public repo → MIT; no secrets; `.superpowers/` ignored.

## 6. Approaches considered

1. **GUI + poll only** (subset of 2): smallest; leaves known polling cost; rejected.
2. **GUI + push broadcast + keeper (chosen).** Reuses `Action::Broadcast`.
3. **Rename `bim_*`→LUNA first + LGPL + GUI:** orthogonal; deferred.

## 7. Design (approach 2) — calls made

### IPC (`bim_ipc`, `PROTOCOL_VERSION = 3`)
- Events: `Ready`, `StateChanged`, `MonitorChanged`, `RendererCrashed`, `Metrics`, `Logs`, `Error`.
  (`Event::State` renamed `StateChanged` under v3.) `AgentStateDto.paused` already exists.
- Requests: existing + **`Request::Subscribe { kind: ClientKind::Gui }`** + **`Request::Recover { id }`**.
- **Connection model (Q5):** keep request/response *and* a **dedicated persistent subscription
  connection**. On `Subscribe`, answer `Event::Ready`, **replay current `StateChanged`**, then keep
  the connection open in a `ClientRegistry`; pushes (`StateChanged`, `MonitorChanged`,
  `RendererCrashed`, `Metrics`) go **only** to subscribed connections. Request/response connections
  unaffected; **`bim_ipc::client::request` unchanged**; push failure drops that client. `Logs`
  not pushed; use `GetLogs`. `ClientRegistry` synchronization + replay details = builder.
- **`SetSpanning` (Q4):** `Request::SetSpanning { wallpaper }` sets **only** `SpanSettings.wallpaper`
  (pick); it no longer touches `settings.spanning`. Toggle = `SetSettings { spanning }` or
  `TraySetSpanning`. `spanning=true` with no wallpaper = no renderer. `SetSpanning { None }` clears
  pick without disabling. (Protocol change from current coupling; v3.)
- **`Request::Recover { id }` (Q1):** clear `wallpaper.blacklisted`, reset `crash_count=0`, clear
  `wallpaper.missing` and rescan `path.exists()`, clear `retry_at`/`policies`, clear any
  `GaveUp`/`Stopped` renderer for monitors assigned to `id`, `Persist`, `reconcile`, broadcast
  `StateChanged`. `missing` rescan also runs inside `reconcile`. (Addition, v3.)
- `Event::Logs` unchanged `{ lines }`, only as `GetLogs` reply.
- Malformed input → `Event::Error`, never panic; `encode -> Result`; `MAX_FRAME`.

### agent
- `Runtime::execute(Action::Broadcast(events))` → forward to `ClientRegistry` + log. Emit
  `StateChanged` on every state change (the `Action::Broadcast` points already emitting
  `Event::State` + `MonitorChanged`/`RendererCrashed`/`Metrics`); `changed()` also broadcasts.
  `Reply` unaffected. `Event::State`→`StateChanged`.
- **`Event::StateChanged`** uses existing `state.to_dto()`. `apply()` stays pure.
- **keeper launch**: after tray install, if `!portable && settings.keep_agent_alive`, spawn
  `keeper.exe --pid <agent_pid> --exe <agent_exe>`, `CREATE_NO_WINDOW`, env inherited + `BIM_LOG_DIR`;
  **single-flight** (don't start a second; stop on `Shutdown` + kill child; don't restart keeper
  when keeper revives agent; agent knows child pid). `keep_agent_alive=false` → don't spawn; setting
  it `false` later → kill keeper child. `Action::Persist` unaffected.
- `runtime.shutdown()` order: stop renderers → drop pipe → **stop keeper** → exit 0. `Shutdown`/
  `TrayQuit` exit 0; keeper clean-exit no-ops.
- agent tray localized (Thai/English per `Settings.language`, default Thai; rename tooltip `LUNA`).
  Tray label fixes already applied. `tray.*`.
- `portable` (`BIM_CONFIG_DIR.is_some()`) → no autostart sync + no keeper; `start_with_windows`
  via `Action::Persist`→`sync_autostart` unaffected.

### gui (new `crates/gui`, `tauri = "2"`, `tauri-build`, frontend)
- **Tauri 2 + Svelte + Vite + TypeScript**; `gui.exe`, window `LUNA`, window class `LUNA`, app name
  `LUNA`. No GUI tray. (Frontend pinning/`identifier`/`@tauri-apps/cli` vs `cargo-tauri`/icons =
  builder.)
- `@tauri-apps/api` `invoke` thin Rust layer; Rust `bim_ipc::client::request` + a **separate
  `Subscribe` connection** thread emitting Tauri events to webview; no authoritative GUI state;
  refetch on `StateChanged`; reconnect loop on agent loss; **no error dialog**.
- Pages: **Wallpapers** (grid, import, remove, per-monitor pick), **Monitors** (rects, EDID, pick
  target, **spanning opt-in toggle + spanning pick**), **Settings** (all `Settings` + spanning +
  language + start_with_windows + keep_agent_alive + reset), **Logs** (`GetLogs`, no push),
  **Status** (renderers, paused, pid, fps/RSS/VRAM `GetMetrics`, **`Recover`**, no `GaveUp` UI
  beyond status, no blacklisted-as-gave-up confusion).
- **Close → exit `gui.exe`; RSS→0**; agent (tray `LUNA`) stays; reopen restarts; agent tray works
  with GUI closed. Dark + light; **Thai default**; `LUNA`; `assets/luna.svg` → app icon + `<img>`.
- i18n keys `app.*`, `wallpapers.*`, `monitors.*`, `settings.*`, `status.*`, `logs.*`, `tray.*`,
  `errors.*`. `Settings.language` `Language::{Th,En}`; default Thai; persisted. Exact key names =
  builder.

### Naming
- Product `LUNA`, `gui.exe`, window class `LUNA`. Internals remain `bim_*`. No `%APPDATA%\LUNA`;
  no pipe rename; config `%APPDATA%\BIMWallpaper`; logs `%LOCALAPPDATA%\BIMWallpaper\logs`.

## 8. Factual corrections applied to this doc (vs. current code)

- `Event::State` exists, not `Event::StateChanged`; renamed under v3. `PROTOCOL_VERSION=2`→3.
- `Command::Persist` → `Action::Persist`. `Action::Persist` already syncs autostart (`sync_autostart`).
- `Action::Broadcast` currently only **logs**; push added. `changed()` replies only to requester,
  nothing pushed. `Event::Logs` only from `GetLogs`; `Event::Metrics` not broadcast today (already
  produced by agent + renderer, will push to subscribers).
- Keeper spawned by nobody today (`bim_keeper` doc says "GUI starts keeper", smoke script does).
- `SetSpanning` currently `settings.spanning = wallpaper.is_some()` (coupled); decoupled under v3.
- `portable` = `BIM_CONFIG_DIR.is_some()`; `keep_agent_alive` default `true`.
- Agent tray currently hardcoded Thai; tooltip `LUNA` (was `BIM Wallpaper`, now `LUNA`).
- README status/PROTOCOL/event/keeper wording to update when plan lands. `PROTOCOL_VERSION` → 3.

## 9. Phase-3 sizing

~1 project. IPC push + `Recover` + `SetSpanning` decouple + keeper + tray i18n (small);
`crates/gui` Tauri scaffold + pages (bulk); i18n + branding + measured verification.
Brainstorming → this doc → **approval** → `writing-plans`.

## 10. Left to the builder

- Tauri frontend pinning, `@tauri-apps/cli` vs `cargo-tauri`, `tauri.conf.json`, `identifier`
  (`com.bimnova.luna`), icon set from `assets/luna.svg`.
- `ClientRegistry` synchronization; `Subscribe` replay mechanics; push ordering relative to `Reply`
  (single-threaded `apply` order preserved).
- keeper single-flight detection details.
- GUI layout/visuals (frontend-design / ui skill at build time; visual companion next).
- exact i18n key names; `.superpowers` ledger; `README` updates; `SetSpanning`→`SetSettings`
  mapping in UI.

## 11. Verification ("actually usable")

- `cargo test --workspace`, clippy `-D warnings`, full `#[ignore]`d suite (real desktop).
- GUI smoke: spawn agent + gui; `GetState`; import temp mp4; assign; spanning on/off; settings
  persist; `StateChanged`/`MonitorChanged`/`RendererCrashed`/`Metrics` received on subscription;
  `Recover`; kill renderer → event; `Shutdown`; close GUI → `gui.exe` gone.
- **Measured**: agent RSS, `gui.exe` RSS open vs closed→0, renderer unchanged; no dialog; no
  leftovers; repeated runs. Numbers in ledger + README.

## 12. Remaining user decisions (none blocking)

Choices in §7 are my calls unless corrected. Flagged: (a) full `bim_*`→LUNA rename; (b) LGPL
libmpv rebuild before publishing binaries; (c) reopen pushed `Logs`; (d) GUI tray vs close-exit.
