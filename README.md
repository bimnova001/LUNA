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

**Read in Thai:** [readme-th.md](readme-th.md)

**LUNA** plays your video files as a wallpaper on the Windows desktop, *behind* your icons, at
almost no cost. It is a rewrite in **Rust + Tauri 2**, built around one rule: **nothing is allowed
to crash, leak memory, or pop up a dialog.**

> Formerly *BIM Wallpaper*. Internal crate names, pipe names and environment variables are still
> `bim_*`; the product and repository are named **LUNA**.

<!-- video preview -->
<div align="center">
  <video controls muted playsinline width="820" preload="metadata">
    <source src="assets/preview_video.mp4" type="video/mp4">
    <a href="assets/preview_video.mp4">Download preview_video.mp4</a>
  </video>
</div>

<!-- GitHub.com renders an uploaded video attachment as an inline player when its URL is on its own line. -->
https://github.com/user-attachments/assets/de9f954c-4418-4921-9263-0eac72cd73a0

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
- **Choose the render GPU.** Pick which physical GPU renders wallpapers (**Settings → Render
  GPU**; automatic/system default stays the default). The agent lists DXGI adapters, the renderer
  pins libmpv's `d3d11-adapter` and creates its D3D11 metrics/presenter device on the same adapter,
  and a driver update or unplugged dock falls back to the default GPU instead of a black desktop.
  This only affects wallpaper renderers; games keep their Windows per-app GPU preference (the
  settings page links to Windows' graphics settings).
- **Fit modes.** `cover` fills the screen and crops the overflow, `contain` letterboxes the whole
  frame, `stretch` ignores the aspect ratio, and `original` keeps native pixels but downscales when
  the video is larger than the screen (never overflows the desktop).
- **Light on memory and GPU.** Wallpapers use a background-oriented scaler chain (bicubic up,
  bilinear down, no linear-light/correct downscaling, deband, or dither). On a 4K video at
  2560x1600 this cut renderer memory by ~23% and GPU engine time by ~55% with no visible change;
  hardware decoding (`d3d11va`) is verified and logged.
- **Downscale cache.** A 4K wallpaper is transcoded once to a copy sized for the screen and played
  from that (private working set 542 → 319 MB, VRAM 433 → 259 MB on the same 4K test). It is built in
  the background and reloads automatically; the setting is on by default and can be turned off.
- **Thumbnails and lengths.** The bundled ffmpeg makes a frame thumbnail and reads the duration at
  import, and repairs entries imported before it was found.
- **Per-video adjustments.** Every wallpaper has independent **muted**, **brightness**, **contrast**,
  **saturation**, **hue**, **gamma**, **speed** (`-100..=100`, speed `0.25..=4.0`, muted + neutral +
  `1.0` defaults; reset; persisted). Search the library by **title or path** (case-insensitive).
- **Assign + auto-pause.** Pick a different video per monitor. Pause on battery, on fullscreen
  apps/games, or when the session is locked; toggle from the tray. Pause never restarts anything.
  Pause-on-fullscreen pauses when **any** app is covering the screen — maximized (`rcWork`) or
  true-fullscreen (`rcMonitor`), including UWP/`ApplicationFrameWindow` apps — in **any z-order
  position**, even with a small windowed app on top; it resumes when nothing covers the screen.
  Shell/wallpaper windows, invisible tool/non-activating helpers, and the IME (`TextInputHost` /
  `Windows.UI.Core.CoreWindow`) never trigger it.
- **Thai by default.** UI language Thai first; English available. `LUNA` tray icon with a localized
  menu.
- **Tidy.** Config in `%APPDATA%\BIMWallpaper`, logs in `%LOCALAPPDATA%\BIMWallpaper\logs`
  (`agent.log`, `renderer.log`, `keeper.log`), imported thumbnails and downscale copies in
  `%LOCALAPPDATA%\BIMWallpaper\thumbs` and `...\cache` (`BIM_CACHE_DIR` overrides the cache),
  atomic writes with `.bak` recovery, broken config falls back to safe defaults, no telemetry.

## Screenshot

`gui.exe` **LUNA** (Tauri 2):

![LUNA app screenshot](assets/luna-screenshot.png)

Project-parts flowchart (also [docs/flowchart.html](docs/flowchart.html) · exported image [docs/flowchart.png](docs/flowchart.png)):

![LUNA project-parts flowchart](docs/flowchart.png)

## Download & install

**Prebuilt:** download the latest **LUNA MSI** (+ NSIS) from **[GitHub Releases](https://github.com/bimnova001/LUNA/releases)**.

Or build from source (below) and run `agent.exe`; the tray icon appears. A production installer
(MSI + NSIS) bundling agent + renderer + keeper + `gui.exe` + LGPLv2.1+ `libmpv-2.dll` + ffmpeg +
licenses can be built with `pwsh tools/build-installer.ps1 -MpvDir <LGPL-mpv-dir>`; **verify it by
installing and launching on a clean Windows machine before publishing.**
Wallpapers are managed over IPC; `gui.exe` (LUNA, Tauri 2) is the frontend and ships beside the
agent in the installer.

Requirements: **Windows 10 1903+ / Windows 11 (x86_64)**, `libmpv-2.dll` beside the executables
(shipped build **must** vendor an **LGPLv2.1+** build; `pwsh tools/fetch-mpv.ps1 -Lgpl` uses a documented
LGPL source + best-effort marker scan, **not** proof of no-GPL linkage; the default dev fetch grabs a GPL
build — **do not** publish binaries with it), `ffmpeg`/`ffprobe` for thumbnails, durations and the downscale
cache (found on `PATH`, via `BIM_FFMPEG_DIR`, next to `agent.exe`, or in `resources/`; optional, falls back cleanly),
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

### Build the MSI installer

```powershell
# release-build agent + renderer + keeper, stage them + libmpv + ffmpeg + licenses,
# build the frontend, and produce a single Tauri MSI (+ NSIS) under target\release\bundle.
pwsh tools/build-installer.ps1 -MpvDir D:\wallpaperengine_bim\vendor\mpv-lgpl\dev
# LUNA_<version>_x64_en-US.msi  ->  target\release\bundle\msi\
# optional: -Version <semver> (bump for MSI MajorUpgrade; also sets package.json), -FfmpegDir <dir>, -SkipMpv / -DevGpl (local testing only)
```

`tools/build-installer.ps1` is honest about what it does **not** verify: a publishable build needs an
**LGPLv2.1+** `libmpv-2.dll` (`pwsh tools/fetch-mpv.ps1 -Lgpl`; `-MpvDir vendor\mpv-lgpl\dev`, **not** the
GPL sandbox `vendor\mpv\dev` — local testing only); LGPL linkage is **not** auto-verified (legal review
required); and the produced MSI/NSIS **must be installed and launched on a clean Windows machine** before
publishing. MSI upgrades use a stable `UpgradeCode` with `AllowSameVersionUpgrades`/`AllowDowngrades`
(`crates/gui/wix/main.wxs`); user data/config/autostart are preserved. See `PRODUCTION.md`.

## Architecture

Four small processes; only `agent.exe` owns state; renderers are dumb; everything talks a length-
prefixed JSON protocol (`PROTOCOL_VERSION = 3`) over a per-session named pipe.

![LUNA Architecture](docs/architecture.png)

Source: [docs/architecture.html](docs/architecture.html) (also exported [docs/architecture.png](docs/architecture.png)).

- **agent.exe** — tray, config, library, monitor identity, pause, single instance, autostart, IPC.
- **renderer.exe** — attach under `SHELLDLL_DefView`, `wid` embed, `vo=gpu-next`, `gpu-api=d3d11`,
  `hwdec=d3d11va`, `--loop-file=inf --mute=yes`, `swapchain-depth=1`, no cache, 2 decode threads;
  optional named **pause event**; emits `Metrics` + `Ready`.
- **keeper.exe** — one-shot watchdog (Phase 2) / looping supervisor; `CREATE_NO_WINDOW`.
- **gui.exe** — Tauri 2 client; holds no authoritative state (Phase 3).

## IPC (pipe `\\.\pipe\bim-wallpaper-<session>`, `PROTOCOL_VERSION = 3`)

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
  ipc/                     protocol v3 + framed named pipes                     (Phase 2)
  core/                    config store + library + cache + logfile + monitor identity  (Phase 2)
  win/                     shared Win32 (monitors, no-dialog)                   (Phase 2)
  testkit/                 fake child process for supervisor tests              (Phase 2)
assets/luna.svg            LUNA logo (MIT)
docs/architecture.html     LUNA Architecture flowchart (4 processes + IPC + keeper; self-contained)
docs/architecture.png      architecture flowchart exported as image (PNG; inlined in ## Architecture)
docs/flowchart.html        project-parts flowchart (self-contained; open in a browser)
docs/flowchart.png         flowchart exported as image (PNG, diagram-only; also inlined above)
assets/luna-screenshot.png LUNA app screenshot
docs/superpowers/specs/    design docs
docs/superpowers/plans/    Phase 1 + Phase 2 (+ Phase 3) plans
tools/                     fetch-mpv, measure, smoke, soak (PowerShell)
```

## Status

| Phase | What | Status |
|-------|------|--------|
| 0 | spec + stack selection (Tauri 2, libmpv, kill-on-close, supervisor) | done |
| 1 | renderer core: WorkerW + libmpv + D3D11 + pause + metrics + soak (60 min green) | done |
| 2 | `agent.exe` + tray + `keeper.exe` + IPC v3 + library + spanning; reviews; smoke; RSS budgets | done |
| 3 | `gui.exe` LUNA (Tauri 2): library UI, per-monitor assign, spanning, settings, Thai/English, push events, keeper wiring | done |

## Test results

| Suite | Command | Result |
|-------|---------|--------|
| Rust workspace | `cargo test --workspace` | **196 passed**, 0 failed |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| GUI build | `npm run build` | ok |
| GUI unit tests | `node --test` in `crates/gui/ui/src` | **17 passed** |
| Real-ffmpeg cache | `cargo test -p bim_core --test cache_real -- --ignored` | **2 passed** (4K → 2560x1600 copy in ~15–18 s) |
| Real desktop / real mpv | `cargo test --workspace -- --ignored --test-threads=1` | 24 `#[ignore]`d tests, run separately on a real desktop |

Renderer on this machine, 4K 30 fps wallpaper on a 2560x1600 screen (`cover`, hardware decoding `d3d11va`):

| Playing | Working set | Private WS | VRAM | GPU engine |
|---------|-------------|------------|------|------------|
| 4K source | 583 MB | 542 MB | 433 MB | 24.8% |
| Screen-sized cache | 360 MB | 319 MB | 259 MB | ~15% |

The 0.1.6 scaler tuning on the same clip: private WS 709 → 546 MB, VRAM 557 → 430 MB, GPU engine
63.7% → 24.8%.

| Process / run | Measured | Budget |
|---------------|----------|--------|
| renderer, 30 fps steady (earlier clip, `renderer.log` `metrics`) | ~214 MB RSS / ~152 MB VRAM | 260 MB RSS / 350 MB VRAM |
| renderer, 60-min soak (`soak-result.json`) | 222 → 221 MB RSS, peak 230, growth -1 MB | no growth |
| agent supervisor | ~12 MB RSS | |
| keeper watchdog | ~3 MB RSS | |
| GUI when closed | ~0 MB | |

`tools/measure.ps1` re-measures.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, tests, project rules, packaging, and the log-retention policy.

1. `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, run the
   `#[ignore]`d suite on a real desktop before merging. GUI: `cd crates/gui; npm run build;
   cd ui/src; node --test`.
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



