# Changelog

All notable changes to **LUNA** are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- (nothing yet)

## [0.1.7] - 2026-12-15

### Added
- **Downscale cache (on by default).** Large wallpapers are transcoded once with ffmpeg to a copy
  sized for the monitor (`%LOCALAPPDATA%\BIMWallpaper\cache`) and the renderer plays that file. Cover
  fills the screen and crops, contain keeps the source aspect ratio, stretch fills it exactly, and
  `original` is never copied. The copy is made in the background the first time a wallpaper is shown;
  when it is ready the wallpaper reloads itself automatically. On this machine a 4K 30 fps wallpaper
  on a 2560x1600 screen dropped from 542 to **319 MB** private working set, VRAM from 433 to
  **259 MB**, and GPU engine time from ~25% to ~15%. Copies are keyed by source path, size,
  modification time, fit mode and screen size, so changing any of them simply builds a new copy.
  Videos longer than 20 minutes, or whose duration cannot be read, are skipped, and
  `Settings → downscale cache` turns the feature off and deletes every copy.

### Changed
- **Version → 0.1.7.** workspace `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`,
  `crates/gui/tauri.production.json`, `package.json` + lock, `CONTRIBUTING`/`readme-th` version notes.
  `PROTOCOL_VERSION` stays `3`; the IPC schema only gained an optional setting.

### Fixed
- **Thumbnails and durations were missing on every normal install.** Imports made while ffmpeg could
  not be found stored the video path as the thumbnail and no duration, so the wallpaper grid showed a
  broken picture and `—` for the length. The agent now rebuilds both once at startup, off the main
  loop, and the GUI shows a neutral placeholder instead of a broken image while it waits.
- **Bundled ffmpeg/ffprobe were never found.** `discover_tools()` only searched `PATH` and
  `C:\ffmpeg\bin`, so thumbnails, duration and the new cache would stay unavailable on a normal
  install even though the installer ships `resources/ffmpeg.exe`. It now also looks in
  `BIM_FFMPEG_DIR`, next to `agent.exe`, and in `resources/`.

## [0.1.6] - 2026-12-15

### Changed
- **Wallpaper-oriented scaler chain.** The renderer now uses bicubic upscaling, bilinear downscaling, and
  disables linear-light/correct downscaling, sigmoid upscaling, deband, and dither. Desktop-player
  quality presets are overkill for a background and dominated CPU/GPU cost. Measured on this machine
  with a 4K 30 fps H.264 wallpaper on a 2560x1600 screen: renderer private working set 709 → 546 MB
  (-23%), VRAM 557 → 430 MB (-23%), and per-process GPU engine time 56% → 25% (-55%), with no visible
  difference in the wallpaper. `BIM_MPV_OPTS` still overrides every option.
- **Hardware decoding is logged** (`hwdec=d3d11va`, or a warning when CPU decoding is active) so
  support logs show whether the GPU is actually decoding.
- **Version → 0.1.6.** workspace `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`,
  `crates/gui/tauri.production.json`, `package.json` + lock, `CONTRIBUTING`/`readme-th` version notes.
  `PROTOCOL_VERSION` stays `3`; the IPC schema is unchanged.

## [0.1.5] - 2026-12-15

### Fixed
- **Fit → original** now maps to mpv `video-unscaled=downscale-big`: a 4K wallpaper on a smaller
  screen is scaled down instead of overflowing the desktop. If the bundled libmpv rejects the value,
  the renderer logs a warning and falls back to normal fitting.
- **Multi-monitor window bounds.** `desktop::attach` used to resize every wallpaper window to the
  whole virtual desktop at `(0,0)` on attach/re-attach, so on multi-monitor setups a wallpaper could
  extend past its own screen. Attach now keeps the renderer's `--rect` (`attach_at`/`reattach_at`)
  and maps it into the shell parent's client space; `attach`/`reattach` still default to the virtual
  desktop for compatibility.
- **GPU picker scope** is now explicit in the UI: it only chooses the wallpaper adapter, games keep
  their own Windows per-app GPU preference. The settings page links to Windows' graphics settings.
- Fit modes are labelled clearly in Thai/English (cover crops, contain letterboxes, original never
  upscales past the screen).

### Changed
- **Version → 0.1.5.** workspace `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`,
  `crates/gui/tauri.production.json`, `package.json` + lock, `CONTRIBUTING`/`readme-th` version notes.
  `PROTOCOL_VERSION` stays `3`; the IPC schema is unchanged.

## [0.1.4] - 2026-12-14

### Added
- **GPU selection.** Settings → Render GPU (Thai + English; automatic/system default stays the
  default) picks the DXGI adapter used for wallpapers. `bim_win::gpu` enumerates adapters; the agent
  exposes them as additive `AgentStateDto.gpus` (`PROTOCOL_VERSION` stays `3`); the renderer takes
  `--gpu-luid/--gpu-name`, pins libmpv `d3d11-adapter`, creates its D3D11 metrics/presenter device on
  the chosen adapter, and falls back to the default GPU when the saved adapter is gone. A change
  restarts only the affected renderers; the picker refreshes every 30 s (dock/hot-plug).

### Changed
- **Version → 0.1.4.** workspace `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`,
  `crates/gui/tauri.production.json`, `package.json` + lock, WiX `main.wxs`,
  `CONTRIBUTING`/`readme-th` version notes; additive `AgentStateDto.gpus` + renderer
  `--gpu-luid/--gpu-name`.

## [0.1.3] - 2026-12-07

### Added
- **Per-video adjustments.** Persisted independently per wallpaper, with `muted`, `brightness`, `contrast`, `saturation`, `hue`, `gamma`, `speed`, reset; renderer applies libmpv `mute`, `brightness`, `contrast`, `saturation`, `hue`, `gamma`, `speed`; GUI panel per video. Brightness/color `-100..=100`; speed `0.25..=4.0`; safe sanitize/clamp; existing wallpapers default to muted + neutral + `1.0`. Renderer restarts only when a video's applied spec changes; per-video `muted` no longer relies on global `audio=no`.
- **Wallpaper search.** Case-insensitive search over title + path, original order, clear button, TH + EN; per-video settings preserved; supports larger libraries.

### Changed
- **Version → 0.1.3.** workspace `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`, `crates/gui/tauri.production.json`, `package.json` + lock, WiX `main.wxs`; `PROTOCOL_VERSION` stays `3`, additive `Request::SetWallpaperVideo`.
- **IPC** additive `SetWallpaperVideo { id, video }`; `VideoSettings`, `Wallpaper.video`, `AppliedSpec`, `StartSpec`, renderer CLI + `PlayerConfig`; no restart for pause/resume.

## [0.1.2] - 2026-12-06

### Added
- **GUI themes.** LUNA light + **Dark** + **Custom** (CSS-variable, `data-theme`, token overrides, `localStorage` persistence, reset); menu + main fully themed; added menu/panel (`surface`) color.
- **Transparency % + Blur %** for the app background: `transparencyPct`/`blurPct` (0–100, clamped), `color-mix` alpha + `backdrop-filter: blur(...px)`, applied to both main and sidebar/menu on the transparent Tauri window; opt-in; opaque fallback. (`MAX_BLUR_PX=24`.)
- **Embedded LUNA icon** in `agent.exe`, `keeper.exe`, `renderer.exe`, `gui.exe` (`embed-resource` + per-crate `build.rs`; visible in Task Manager / Explorer).
- **Log rotation.** `bim_core::logfile`: size-based rotation (`max_bytes` default 5 MiB + `keep` default 3 `x.log.N`, `keep=0` truncate, retention, no stale files, never-panic, single `write_all`, rename retry, `saturating_add`, prune), **bounded read-from-end `tail` incl. rotated `.1` fallback**, `append`/`tail` signatures preserved; **`BIM_METRICS_EVERY_SECS`** (default 5). Logs no longer grow unbounded.
- **libmpv discovery `<install>/resources`.** `renderer` also searches `resources/libmpv-2.dll`, fixing `libmpv unavailable` exit on a clean MSI install. (`BIM_MPV_DIR`, exe-dir, vendor still supported.)

### Changed
- **Version → 0.1.2.** workspace `Cargo.toml`, `crates/gui/tauri.conf.json`, `crates/gui/package.json`(+lock), WiX `main.wxs`, `build-installer.ps1 -Version`, `Cargo.lock`.
- **WiX `MajorUpgrade`:** `AllowDowngrades="yes"` (+ `AllowSameVersionUpgrades` previously; WiX v3 CNDL0035 incompatible → `AllowDowngrades` single); stable `UpgradeCode`. `0.1.2 < 0.1.10/0.1.14` downgrade allowed; reinstall upgrades; data/config/autostart preserved.
- **Pause-on-fullscreen reworked** (see Fixed).

### Fixed
- **Pause-on-fullscreen not pausing for non-VS Code apps.** `is_screen_covered()` scans **every top-level window in any z-order**, not just foreground. `[Fullscreen]` when any app is maximized (`rcWork`) or true-fullscreen (`rcMonitor`), incl. **UWP `ApplicationFrameWindow`** + **Chromium/Electron**, even with a windowed app on top; resumes when nothing covers.
- **False `[Fullscreen]` when nothing is maximized.** Detection uses **`GetWindowRect` OR `DWMWA_EXTENDED_FRAME_BOUNDS`** (never replace), `IsZoomed`, `IsWindowVisible`, `IsIconic`, ex-style, process filters, `COVER_TOLERANCE_PX=16`; **skip DWM-cloaked windows (`DWMWA_CLOAKED!=0`, e.g. shell `ApplicationFrameWindow`, `DWM_CLOAKED_SHELL`); skip shell (`Progman`/`WorkerW`/`Shell_TrayWnd`/`Button`/`BimWallpaper`), own-pid, invisible, iconic, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, `TextInputHost`, `Windows.UI.Core.CoreWindow` (IME).** Reduced `[Fullscreen] ↔ []` flapping. (UWP ext inset 8px vs `rcWork`, Chromium -9/+9 px.)
- **Pause on minimized removed.** Minimizing an app no longer emits `[Minimized]` / pauses wallpaper. (`PauseReason::Minimized` + `PauseMask.minimized` + `pause_on_minimized` + `--pause-on-minimized` retained for compatibility, not triggered.)
- **Original pause bugs addressed** (review `2026-12-05-pause-*`): maximized UWP/CoreWindow handling, IME false positives, pause-on-minimized, minimized/foreground logic, etc.
- **Themes bugfix.** Custom colors apply to menu (`.app` `var(--bg)`, `.sidebar` `var(--surface)`, `surface`, accent, ink); **transparency % + blur % applied to `.app` AND `.sidebar`** (was only main / `.app transparent`); menu no longer stays opaque. (Verified computed styles.)
- **`libmpv unavailable` on installed MSI** (resources discovery).
- **WiX `MajorUpgrade` `AllowDowngrades` + incompatible-attribute `CNDL0035`.**

### Notes
- `PROTOCOL_VERSION = 3`. `apply()` pure; no dialogs; no panics on user paths.
- `cargo test --workspace` + `cargo clippy -- -D warnings` green (+ `node --test`, `npm run build`). `#[ignore]`d real-desktop/mpv tests run separately.
- **Not verified here:** install/clean-machine + LGPL review; transparent + `windowEffects`/`color-mix`+`backdrop-filter` visually on real Windows + WebView2; multi-renderer no-lost-line full inter-process lock; `wix` downgrade end-to-end.
- `review/` not committed; `.superpowers/` gitignored.

## [0.1.0] - 2026-12-05

### Added
- **LUNA** initial: **video wallpapers behind Windows desktop icons**, Rust + Tauri 2 + **libmpv (`vo=gpu-next`, `gpu-api=d3d11`, `hwdec=d3d11va`)**, no crashes/dialogs, low RAM/VRAM; `MP4/MKV/WebM/MOV`, loop, muted.
- **4 processes:** `gui.exe` (LUNA Tauri 2, no authoritative state), `agent.exe` (only state owner; tray Thai; config; library; monitor identity; pause; single instance; autostart; IPC supervisor; keeper IO), `renderer.exe` (one per monitor; **WorkerW** attach `SHELLDLL_DefView`; `wid`; metrics; restart backoff; kill-on-close job; optional pause event; named `BimWallpaper`), `keeper.exe` watchdog.
- **IPC `PROTOCOL_VERSION`** length-prefixed JSON named pipe `bim-wallpaper-<session>`; requests + `StateChanged`/`Metrics`/etc push; malformed → `Event::Error`, no panic. `apply()` pure.
- **Assign per monitor + spanning**, monitor hot-plug/Explorer recovery, DPI per-monitor-aware.
- **Auto-pause:** battery, fullscreen, lock, (minimized), screen-off; **Pause never restarts**; agent Pause/Resume event.
- **Pause-on-fullscreen** (original narrow/widen iterations), `PauseReason`/`PauseMask`, `SHQueryUserNotificationState`.
- **Crash resilience:** supervisor `1s/2s/5s/10s/30s`, 5/10min, 3-crash blacklist, kill-on-close, `keeper`, `CREATE_NO_WINDOW`, no ghosting/error dialogs; logs `%LOCALAPPDATA%\BIMWallpaper\logs`.
- **Config** `%APPDATA%\BIMWallpaper`, atomic + `.bak`, safe defaults; i18n **Thai + English**; `LUNA`.
- **Phase 0–3 complete**; **MSI + NSIS** `build-installer.ps1`; WiX custom template + `MajorUpgrade`; LGPLv2.1+ libmpv + `fetch-mpv.ps1 -Lgpl` + `PRODUCTION.md` + `LICENSES`.
- **Logging** append-only (`agent.log`/`renderer.log`/`keeper.log`) + panic hook + `GetLogs`.
- **GUI redesign** app-shell, 4px grid, `PROTOCOL`..., `theme` tokens.
- **Docs:** README, `PRODUCTION.md`, `docs/superpowers` specs/plans, **`docs/flowchart` + `docs/architecture`**, `review/`, social preview.

### Known / not verified at 0.1.0
- LGPL linkage not auto-verified; verify install on clean machine; transparent/etc later; (see 0.1.2 + `review/`).

[Unreleased]: https://github.com/bimnova001/LUNA/compare/v0.1.7...HEAD
[0.1.7]: https://github.com/bimnova001/LUNA/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/bimnova001/LUNA/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/bimnova001/LUNA/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/bimnova001/LUNA/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/bimnova001/LUNA/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/bimnova001/LUNA/compare/v0.1.0...v0.1.2
[0.1.0]: https://github.com/bimnova001/LUNA/releases/tag/v0.1.0
