<p align="center">
  <img src="assets/luna.svg" width="120" height="120" alt="LUNA logo" />
</p>

<h1 align="center">LUNA</h1>

<p align="center">
  <b>Video wallpapers behind your Windows desktop icons — low RAM, no crashes, no error dialogs.</b>
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-1A2247.svg"></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-000000.svg?logo=rust">
  <img alt="Tauri 2" src="https://img.shields.io/badge/GUI-Tauri%202-24C8DB.svg?logo=tauri">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%201903%2B-0078D6.svg?logo=windows">
  <img alt="libmpv" src="https://img.shields.io/badge/libmpv-D3D11-7A4EAB.svg">
  <img alt="Thai + English" src="https://img.shields.io/badge/i18n-Thai%20%7C%20English-2C7A4B.svg">
</p>

---

**LUNA** plays your video files as a wallpaper on the Windows desktop, *behind* your icons, at
almost no cost. It is a rewrite in **Rust + Tauri 2**, built around one rule: **nothing is allowed
to crash, leak memory, or pop up a dialog.**

> Formerly *BIM Wallpaper*. Internal crate names, pipe names and environment variables are still
> `bim_*`; the product and repository are named **LUNA**.

## Why LUNA

- **Video first.** Any `.mp4`/`.mkv`/`.webm`/`.mov` you already have. Hardware decoding (D3D11VA),
  `vo=gpu-next`, muted by default, loops forever.
- **Feather-light.** A per-monitor renderer is ~225 MB RSS / ~160 MB VRAM and **does not grow over
  time**; the supervisor is ~12 MB RSS; the watchdog is ~3 MB; the GUI costs ~0 MB when closed.
  Budgets are enforced by tests, not hoped for.
- **Crash-proof.** Three separate processes, a Windows *kill-on-close* job object, renderer
  supervision with `1s/2s/5s/10s/30s` restart backoff, 5 restarts per 10 minutes, a 3-crash
  blacklist for broken files, and `keeper.exe` that revives a dead supervisor in <15 s. No
  `MessageBox`, no WER dialogs; everything goes to a log.
- **Multi-monitor + spanning.** One renderer per screen, or one wallpaper stretched across all
  screens (**spanning**, opt-in, off by default). Stable monitor identity from EDID; duplicate
  identical panels are told apart by Windows display name. Monitor hot-plug and Explorer restarts
  recover automatically with no duplicate windows.
- **Assign + auto-pause.** Pick a different video per monitor. Pause on battery, on fullscreen
  apps/games, or when the session is locked; toggle from the tray. Pause never restarts anything.
- **Thai by default.** UI language Thai first; English available. `LUNA` tray icon with a localized
  menu.
- **Tidy.** Config in `%APPDATA%\BIMWallpaper`, logs in `%LOCALAPPDATA%\BIMWallpaper\logs`
  (`agent.log`, `renderer.log`, `keeper.log`), atomic writes with `.bak` recovery, broken config
  falls back to safe defaults, no telemetry.

## Screenshot

gui.exe LUNA (Tauri 2) ships in Phase 3.

## Download & install

Build from source (below) and run `agent.exe`; the tray icon appears. A production installer
(MSI + NSIS) bundling agent + renderer + keeper + `gui.exe` + LGPLv2.1+ `libmpv-2.dll` + ffmpeg +
licenses can be built with `pwsh tools/build-installer.ps1 -MpvDir <LGPL-mpv-dir>`; **verify it by
installing and launching on a clean Windows machine before publishing.**
Wallpapers are managed over IPC; `gui.exe` (LUNA, Tauri 2) ships in Phase 3.

Requirements: **Windows 10 1903+ / Windows 11 (x86_64)**, `libmpv-2.dll` beside the executables
(shipped build **must** vendor an **LGPLv2.1+** build; `pwsh tools/fetch-mpv.ps1 -Lgpl` uses a documented
LGPL source + best-effort marker scan, **not** proof of no-GPL linkage; the default dev fetch grabs a GPL
build — **do not** publish binaries with it), `ffmpeg`/`ffprobe` for import-time thumbnailing (optional; falls back cleanly),
WebView2 (Evergreen) for the GUI.

## Build

```powershell
# dev libmpv (DEV ONLY — GPL; see note above)
pwsh tools/fetch-mpv.ps1

cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Warnings are errors. Run the real-desktop suite (opens real wallpaper windows; restarts Explorer in
one test; run single-threaded):

```powershell
cargo test --workspace -- --ignored --test-threads=1
```

Manual checks (real pipe + real renderer, Thai-friendly output):

```powershell
pwsh tools/smoke-agent.ps1        # GetState + Shutdown over the named pipe
pwsh tools/smoke-keeper.ps1       # renderer restart + keeper revival + no leftovers
pwsh tools/smoke-assign.ps1       # assigning a different wallpaper restarts that monitor
pwsh tools/smoke-blacklist.ps1    # broken file blacklisted after 3 crashes, desktop shows
pwsh tools/measure-agent.ps1 -Dir <config-dir> -Seconds 60   # agent RSS budget
pwsh tools/measure.ps1 -Video <mp4> -Seconds 60              # renderer RSS/VRAM budget
```

## Architecture

Four small processes; only `agent.exe` owns state; renderers are dumb; everything talks a length-
prefixed JSON protocol (`PROTOCOL_VERSION = 2`) over a per-session named pipe.

```
        +---------------+   named pipe (request/response + push)
        |   gui.exe     |  <-------------------------> +-----------------+
        |  LUNA (Tauri2)|                             |   agent.exe     |
        |  RAM ~= 0 when|                             |  LUNA agent     |
        |  closed       |                             |  tray (Thai)    |
        +---------------+                             |  config/library |
                                                      |  supervisor     |
                                                      +-------+---------+
                                                              | spawn + kill-on-close job
                                                              v
                                     +----------------------------------+
                                     |  renderer.exe  (one per monitor) |
                                     |  WorkerW attach + libmpv + D3D11 |
                                     +----------------------------------+
        keeper.exe (~3 MB, opt-in) waits on agent pid; restarts agent on crash (budget 5 / 10 min)
```

- **agent.exe** — tray, config, library, monitor identity, pause, single instance, autostart, IPC.
- **renderer.exe** — attach under `SHELLDLL_DefView`, `wid` embed, `vo=gpu-next`, `gpu-api=d3d11`,
  `hwdec=d3d11va`, `--loop-file=inf --mute=yes`, `swapchain-depth=1`, no cache, 2 decode threads;
  optional named **pause event**; emits `Metrics` + `Ready`.
- **keeper.exe** — one-shot watchdog (Phase 2) / looping supervisor; `CREATE_NO_WINDOW`.
- **gui.exe** — Tauri 2 client; holds no authoritative state (Phase 3).

## IPC (pipe `\\.\pipe\bim-wallpaper-<session>`, `PROTOCOL_VERSION = 2`)

Requests: `Hello`, `GetState`, `GetMetrics`, `ImportVideos`, `RemoveWallpaper`, `Assign`,
`SetSpanning`, `SetSettings`, `Pause`, `Resume`, `GetLogs`, `Shutdown`.
Events: `Ready`, `State`, `MonitorChanged`, `RendererCrashed`, `Metrics`, `Logs`, `Error`, plus
(Phase 3 push) `StateChanged`, `RendererCrashed`, `Metrics`. `GetState` answers without `Hello`.
A malformed frame gets `Event::Error`, never a panic.

## Repository layout

```
Cargo.toml                 workspace (edition 2024, lints, MIT)
crates/
  renderer/                WorkerW + libmpv + D3D11 + pause policy + metrics   (Phase 1)
  agent/                   pure state machine + Win32 shell + tray + keeper IO  (Phase 2)
  keeper/                  watchdog                                             (Phase 2)
  ipc/                     protocol v2 + framed named pipes                     (Phase 2)
  core/                    config store + library + logfile + monitor identity  (Phase 2)
  win/                     shared Win32 (monitors, no-dialog)                   (Phase 2)
  testkit/                 fake child process for supervisor tests              (Phase 2)
assets/luna.svg            LUNA logo (MIT)
docs/superpowers/specs/    design docs
docs/superpowers/plans/    Phase 1 + Phase 2 (+ Phase 3) plans
tools/                     fetch-mpv, measure, smoke, soak (PowerShell)
```

## Status

| Phase | What | Status |
|-------|------|--------|
| 0 | spec + stack selection (Tauri 2, libmpv, kill-on-close, supervisor) | done |
| 1 | renderer core: WorkerW + libmpv + D3D11 + pause + metrics + soak (60 min green) | done |
| 2 | `agent.exe` + tray + `keeper.exe` + IPC v2 + library + spanning; reviews; smoke; RSS budgets | done |
| 3 | `gui.exe` LUNA (Tauri 2): library UI, per-monitor assign, spanning, settings, Thai/English, push events, keeper wiring | in progress |

## Contributing

1. `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, run the
   `#[ignore]`d suite on a real desktop before merging.
2. **No dialogs, no panics on user paths, no memory growth.** Add measured numbers for anything
   that touches media.
3. **No error dialogs ever**; log to `%LOCALAPPDATA%\BIMWallpaper\logs`.
4. Keep `apply()` pure; I/O only in the main loop.
5. No secrets in commits; `.superpowers/` is gitignored.

## License

[MIT](LICENSE) © 2026 BIM Nova. libmpv is a separate library under its own license — release
builds **must** use an LGPLv2.1+ libmpv build; `pwsh tools/fetch-mpv.ps1 -Lgpl` sources one from a
documented LGPL release + best-effort marker scan (**not** proof of no-GPL linkage — verify + ship
licenses + legal review); the default `fetch-mpv.ps1` dev fetch pulls
a GPL build for local testing only.


