# Contributing to LUNA

Thanks for helping improve LUNA. Keep changes small, honest, and easy to review. LUNA is a Windows desktop video wallpaper engine; safety against crashes, panic dialogs, runaway resource use, data loss, and accidental secret disclosure matter as much as the feature itself.

Read [`agent.md`](agent.md), [`README.md`](README.md), [`PRODUCTION.md`](PRODUCTION.md), and [`CHANGELOG.md`](CHANGELOG.md) first when relevant. `agent.md` is ignored by Git in this repository but can be read locally. Current source and tests are the final authority.

## Before you start

1. Check `git status`. Do not overwrite, restore, delete, reformat, commit, or clean up another person's work.
2. Pick one focused change. Separate unrelated fixes, refactors, formatting, version bumps, packaging, and dependency upgrades.
3. Find the existing test, renderer, GUI, or packaging path that owns the change. Reuse its patterns and naming.
4. State what will change, which files will change, which tests will prove it, and what will remain unverified.
5. Check `PROTOCOL_VERSION`, version locations, schema version, `UpgradeCode`, `apply()`, renderer lifecycle, and pause behavior when touching those areas.

If a requirement is ambiguous and different readings lead to different work or harm, ask one short question. Otherwise make a reasonable documented choice and move on.

## What LUNA requires

- **No user-path panic.** Do not add `unwrap`, `expect`, `panic!`, `todo!`, `unreachable!`, unchecked indexing, or unchecked conversion when user-controlled input, files, config, registry, monitor state, IPC, renderer output, or external process output can trigger failure. Return a safe result, clamp, skip, log, or recover without taking down `agent`, `renderer`, `keeper`, or `gui`.
- **No dialogs or crashes.** Never call `MessageBox`, `MessageBoxW`, WER, crash dialog, error popup, `dialog`, or anything that asks the user about an internal error. LUNA runs hidden. No `CREATE_CONSOLE`; spawned processes use `CREATE_NO_WINDOW`. Preserve `suppress_error_dialogs` / `suppress_windows_error_dialogs`. Log sanitized, non-secret details instead.
- **No memory growth.** Keep allocations bounded; don't add caches, logs, queues, renderer restarts, per-frame allocation, retained video data, or per-video data that grows without limit. Per-video `VideoSettings` is fixed-size per wallpaper, not unbounded per-frame state. Report measurements for renderer/media changes; don't claim no growth without evidence.
- **`apply()` stays pure.** `bim_agent::command::apply` returns `ApplyOut`; it must not read/write disk, registry, files, child processes, named pipes, network, or IPC; it must not send on a channel. It records `Action::Reply`; `main_loop::execute` performs I/O and feeds results back as `Command`s. The existing `Instant::now()` and `Uuid::new_v4()` inside `apply()` are documented imperfect determinism; don't add new nondeterminism or I/O.
- **Renderer restart only when required.** Per-video change restarts only matching renderer when `AppliedSpec` changed. Pause/resume doesn't restart. Paused renderers aren't restarted. Don't restart all renderers for unrelated settings. Keep `PauseReason::Minimized` / `PauseMask.minimized` / `pause_on_minimized` compatibility no-op; `[Minimized]` isn't emitted. Pause-on-fullscreen must keep scanning any covering app, incl. UWP + Chromium, any z-order; DWM-cloaked/shell/IME/own-process/invisible/tool/non-activating windows are excluded. Don't regress `is_screen_covered`, `covers_fullscreen`, `any_covers`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `DWMWA_CLOAKED`, `IsZoomed`, `rcWork`, `rcMonitor`, `COVER_TOLERANCE_PX=16`.
- **Preserve protocol + schema.** `PROTOCOL_VERSION = 3`. Additive changes don't bump it. Do not rename `Event::StateChanged`. Keep `encode -> Result`, `MAX_FRAME`, malformed input → `Event::Error`, no panic. `SetWallpaperVideo`, `VideoSettings`, per-video persistence, and current GUI state must remain backward compatible; legacy wallpaper without `video` uses defaults. Check `SetSettings` partial merge, invalid patches don't reset, `serde(default)`, `SCHEMA_VERSION`, `CONFIG_FILE`, `.bak`, atomic writes. A protocol or schema change needs explicit scope + migration + compatibility tests + approval.
- **No secrets.** Never commit passwords, tokens, API keys, registry secrets, user content, logs, `.env`, generated build artifacts, `.superpowers/`, `review/`, `agent.md`, `review`, or machine-specific output. Logs are not automatically scrubbed; inspect before sharing. No telemetry.
- **No test weakening.** Do not delete/disable tests, change assertions to match buggy output, change test data to make checks pass, replace real tests with mocks just to go green, or mark failure as environmental without evidence. If a test is wrong, prove intended behavior, fix it openly, explain why; don't rewrite a requirement someone else owns without asking. Real checks must measure the work.
- **Preserve current work.** No `git clean`, `git reset --hard`, forced checkout, force-push, deletion, overwrite, broad formatting, or `cargo fmt` on an already noisy checkout. Restore only files you changed. Never stage `agent.md`, `review/`, `.superpowers/`, `target/`, `vendor/`, `node_modules`, generated `dist`, `binaries`, `resources`, `tauri.production.json`, logs, or build artifacts. `agent.md`, `review/` are local; `review/` contains user content. `.gitignore` having entries doesn't make it safe to delete existing files.
- **Style + clarity.** Match surrounding Rust/Svelte/TypeScript style. No hidden failures. No secret in comments. No unnecessary abstraction. Update all affected call sites. Keep menu + main theme rules; per-video UI doesn't break `luna`, `dark`, `custom`, transparency/blur. Keep TH + EN i18n when adding GUI copy. Update English + Thai README when user-facing behavior changes. No AI-slop filler.

## Development setup (Windows)

Requirements: Windows 10 1903+/Windows 11 x64, current stable Rust with `rustfmt` + `clippy`, `x86_64-pc-windows-msvc`, Node.js with npm, PowerShell, WebView2 Evergreen, `libmpv-2.dll`, optional `ffmpeg`/`ffprobe`, a real Windows desktop for ignored tests.

```powershell
git clone https://github.com/bimnova001/LUNA.git
cd LUNA
git status

# Local dev only. Default `fetch-mpv.ps1` grabs GPL libmpv; NEVER publish it.
pwsh tools/fetch-mpv.ps1

cargo check --workspace
```

For local renderer testing set `BIM_MPV_DIR` to a directory containing `libmpv-2.dll`, or `BIM_MPV_DIR=vendor\mpv\dev` for local-only testing. `BIM_MPV_DIR`. `BIM_RENDERER`, `BIM_CONFIG_DIR`, `BIM_LOG_DIR`, `BIM_MPV_OPTS` are development/runtime knobs, not secrets. `tools\run.ps1`. `C:\ffmpeg\bin`. Real shipped builds require LGPLv2.1+ libmpv, not GPL.

```powershell
pwsh tools/run.ps1
```

Logs default `%LOCALAPPDATA%\BIMWallpaper\logs`; `BIM_LOG_DIR`. Config `%APPDATA%\BIMWallpaper`; `BIM_CONFIG_DIR`. Thumbs `%LOCALAPPDATA%\BIMWallpaper\thumbs`. Do not put test data in user config unless you restore it. Review which files `renderer`, `agent`, `keeper`, `gui`, tests, packaging will modify.

## Required test-driven development

For any feature, bugfix, refactor, renderer change, pause change, IPC change, GUI change, logging change, or packaging change, use **red → green → refactor**:

1. Add or update a focused test that reproduces the required behavior or current bug.
2. Run it. **Verify it fails for the right reason before implementing.**
3. Implement the smallest change.
4. Run the focused test; verify it passes.
5. Run related tests, then the full suite. Run full verification before claiming done.
6. Add regression coverage for boundary values, invalid/corrupt/legacy input, empty query, unknown ID, clamps, no restart, no panic, no I/O, muted/unmuted, speed/color, `NaN`, `inf`, `-100`, `100`, `0.25`, `4`, missing file, stale config, renderer restart, pause/resume, spanning, matching vs unrelated renderer, `PROTOCOL_VERSION`, `apply()` purity, Windows-only conditions, real libmpv, real WebView2, packaging, or migration where relevant.
7. Docs-only changes don't need Rust tests, but verify rendered Markdown, local links, examples, claims, spelling, Thai + English accuracy, version, `git diff`. Say tests were not run if not run.

Do not make a test pass by changing what it checks. A test that passes before the implementation exists is finding a bad test. Run full tests after a green focused test; any red test in full output, including one not caused by your change, must be reported by name.

## Full verification

Run from repository root unless noted.

```powershell
cargo fmt                                            # only on a clean or explicitly isolated checkout; avoid unrelated reformat
cargo fmt --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings   # warnings are errors
cargo test -p bim_core
cargo test -p bim_agent
cargo test -p bim_ipc
cargo test -p bim_renderer
cargo test -p bim_renderer unmuted_per_video_adjustments_start -- --ignored
cargo test -p bim_renderer uses_hardware_decoding -- --ignored
cargo test -p bim_renderer --features simulate-device-loss   # if relevant
cargo test --workspace -- --ignored --test-threads=1       # real desktop + real libmpv; restarts Explorer
cargo build --locked
cargo build --release -p bim_agent -p bim_renderer -p bim_keeper
```

```powershell
cd crates\gui
npm ci
npm run build
node --test ui\src\*.test.ts
npm run dev
npm run preview
node --test ui\src\theme.test.ts
node --test ui\src\wallpaperSettings.test.ts
node --test ui\src\wallpaperSearch.test.ts
```

On PowerShell, `node --test ui\src\*.test.ts` uses shell glob expansion only in shells that expand it; `node --test ui/src/*.test.ts` in docs assumes your shell expands it. The project uses `node --test`; check output counts. `npm run build`. `npm test` if added. `git diff --check`. Return to repository root for `git diff`, `git status`, `git diff --cached`, and `git diff HEAD^ HEAD` when reviewing a commit.

The `#[ignore]`d suite needs real Windows + libmpv + Explorer + display, not headless CI. `unmuted_per_video_adjustments_start` proves renderer construction with unmuted per-video settings against real libmpv, not audible output. `uses_hardware_decoding`. No screenshots/video/audio output means not visually verified. Real Windows WebView2, transparency, `backdrop-filter`, `color-mix`, `windowEffects`, actual per-video visual output/audio output/speed output, hardware decode output, pause on real fullscreen, WorkerW attach, Explorer restart, monitor hot-plug, screen-off/lock/battery, MSI clean install/upgrade/downgrade/uninstall, LGPL linkage/corresponding source, signing, WebView2 bootstrapper, LGPL/legal review, memory + performance + soak remain separately unverified until actually run. Don't infer runtime from `cargo check`.

## `renderer`, `agent`, `keeper`, `gui` conventions

### Renderer

`renderer.exe`, `crates/renderer`, `Player`, `PlayerConfig`, `VideoSettings`, `renderer_args`, `StartSpec`, `AppliedSpec`, `DesiredRenderer`, `Fit`, `FpsCap`, `fps_cap`, `muted`, `brightness`, `contrast`, `saturation`, `hue`, `gamma`, `speed`. libmpv `wid`, `vo=gpu-next`, `gpu-api=d3d11`, `hwdec=d3d11va`, `mute`, `audio`, `speed`, `panscan`, `keepaspect`, `video-unscaled`, `vf=fps`, `loop-file=inf`, `swapchain-depth=1`, `vd-lavc-threads=2`, `cache=no`, `demuxer-thread=no`, `audio=no`, `audio=auto`, `muted`. `Player::new`, `set_pause`, `command`, `poll`. Frame pacing uses `fps_cap` `30`, `60`, `Source→0`; fit `cover`, `contain`, `stretch`, `original`. Per-video color -100..100; `speed` 0.25..4.0; `muted`; `brightness`; `contrast`; `saturation`; `hue`; `gamma`. `renderer` `cli`, `app`, `mpv`, `policy`, `pause_event`, `desktop`, `metrics`, `logger`. No assuming `GpuPresenter` is called by `app::run`. WorkerW `SHELLDLL_DefView`, `BimWallpaper`, `Progman`, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, `HWND_BOTTOM`. `BIM_MPV_OPTS`.

### Agent

`agent.exe`, `bim_agent`, `ApplyOut`, `Command`, `Action`, `Reply`, `Persist`, `Broadcast`, `StopRenderer`, `StartRenderers`, `SetPaused`, `Recover`, `RemoveWallpaper`, `ImportVideos`, `Assign`, `SetSpanning`, `SetSettings`, `SetWallpaperVideo`, `Pause`, `Resume`, `GetState`, `GetMetrics`, `GetLogs`, `Shutdown`. `VideoSettings`, `Wallpaper`, `AppConfig`, `Assignment`, `SpanSettings`, `MonitorKey`, `EdidId`, `MonitorDto`, `RendererStatusDto`, `RendererStateDto`, `RendererMetrics`, `MetricsSnapshot`, `AgentState`. `reconcile`, `changed`, `merge_json`, `plan`, `playable`, `BLACKLIST_AFTER=3`, `RestartPolicy`, `1s/2s/5s/10s/30s`, `MAX_ATTEMPTS=5`, `WINDOW=600`, `MissingFile`, `LibraryRescanned`, `Recover`. `RendererExited`, `RendererMetrics`, `MissingFile`, `MonitorsChanged`, `Imported`, `Tick`. `spawn_renderer`, `renderer_args`, `fps_arg`, `fit_arg`, `flag`, `pause-on-*`. `renderer` start spec `video`. `pause_on_minimized`, `pause_on_battery`, `pause_on_fullscreen`, `pause_on_lock`, `pause_on_screen_off`. `renderer` receives per-video values, global fit/fps/pause. `start_with_windows`, `keep_agent_alive`. `single_instance`, `autostart`, `tray`, `i18n`. `CREATE_NO_WINDOW`, `KillJob`. `PipeServer`.

### Keeper + GUI

`keeper.exe`, `bim_keeper`, `RestartBudget`, no-second-keeper, `CREATE_NO_WINDOW`. `gui.exe`, `bim_gui`, LUNA Tauri 2 + Svelte 5, `App.svelte`, `i18n`, `theme`, `store`, `agent_request`, `agent_state`, `agent_hello`, `read_thumb`, `agent://*`, `request`. Per-video `muted`, `brightness`, `contrast`, `saturation`, `hue`, `gamma`, `speed`, `reset`, `sanitizedVideo`, `filterWallpapers`, `wallpaperQuery`, `shownLibrary`, `SetWallpaperVideo`. Search `title` + `path`, trimmed case-insensitive, original order, clear, no mutation. GUI holds no authoritative state. `read_thumb` sandbox. No `MessageBox`. Theme uses `applyTheme`, `customProperties`, `luna`, `dark`, `custom`, `surface`, `transparencyPct`, `blurPct`, `clampPct`, `MAX_BLUR_PX`, `localStorage`, `luna.theme`. Don't claim verified.

### IPC + core

`bim_ipc`, `Request`, `Event`, `encode`, `decode`, `MAX_FRAME`, `PipeServer`, `PipeClient`, `PipeConn`, `ClientKind`. `Length-prefixed JSON`, little-endian u32, `PROTOCOL_VERSION=3`, session pipe `\\.\pipe\bim-wallpaper-<session>`, renderer pipe `\\.\pipe\bim-renderer-<instance>`, pause `Local\bim-pause-<instance>`. `bim_core`, `ConfigStore`, `AppConfig`, `Settings`, `SCHEMA_VERSION`, `Fit`, `FpsCap`, `Language`, `library`, `content_hash`, `insert`, `remove`, `set_missing`, `mark_missing`, `reset_crash`, `bump_crash`, `FfmpegTools`, `logfile`. No secrets.

## Logging policy (end users + contributors)

Logs are local; no telemetry; no secrets intentionally logged; no automatic secret scrubbing. Paths, wallpaper titles, renderer errors, panic details, and configuration problems can appear. Inspect logs before sharing.

### Log files + locations

```text
%LOCALAPPDATA%\BIMWallpaper\logs\agent.log
%LOCALAPPDATA%\BIMWallpaper\logs\renderer.log
%LOCALAPPDATA%\BIMWallpaper\logs\keeper.log
%LOCALAPPDATA%\BIMWallpaper\logs\gui.log
```

`BIM_LOG_DIR` can replace the directory. `agent.log`, `renderer.log`, `keeper.log`, `gui.log`. `*.log`. Shared renderer log means multiple renderers append to `renderer.log`; no strict inter-process lock. No `retention_days`. No time-based retention. No unbounded append under ordinary size-rotation operation.

### Bounded size + retention

`bim_core::logfile`:

```rust
pub fn append(path: &Path, line: &str)
pub fn append_with_policy(path: &Path, line: &str, max_bytes: u64, keep: usize)
pub fn tail(path: &Path, n: usize) -> Vec<String>
pub const DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024; // 5 MiB per active file
pub const DEFAULT_KEEP: usize = 3;                  // x.log.1 ..= x.log.3
```

- `append` uses `DEFAULT_MAX_BYTES` + `DEFAULT_KEEP`.
- Before append, if current size + incoming line + newline would exceed `max_bytes`, `rotate_if_needed` rotates.
- Active file + up to `keep` rotated files: `x.log`, `x.log.1`, `x.log.2`, `x.log.3`. Default **4 files per log stream**, not per renderer.
- Steady state per log stream is approximately `(keep + 1) * DEFAULT_MAX_BYTES` = **20 MiB**, i.e. 5 MiB active + 15 MiB backups. Four processes have four streams; shared `renderer.log` is one stream shared by renderer processes, not a per-renderer log. `renderer.log` + `agent.log` + `keeper.log` + `gui.log` can each have their own 20 MiB.
- `renderer.log`, `agent.log`, `keeper.log`, `gui.log`. `renderer.log` is shared, not `renderer.log.1` per renderer name. `renderer.log.1`, `renderer.log.2`, `renderer.log.3`.
- Oldest `x.log.keep` is removed; `x.log.keep+1`, higher `x.log.N`, stale `.N`, `.1`, `.2`, `.3`, `.4`, etc. are pruned on rotation. `prune_stale`. `rename_best_effort`. Rotation only happens on append. Size cap applies to active + backups; already existing extra files are pruned when a rotation occurs.
- `max_bytes == 0` disables rotation for `append_with_policy`, which can grow; production `append` uses 5 MiB. `keep == 0` truncates active on rotation and removes backups; production uses 3. `max_bytes == 0`, `keep`. (`max_bytes` can't accidentally cause panic.)
- `keep=0`. `x.log.1`.

### Honest limits

- Size-based rotation, not daily/weekly age retention. Logs can remain at current content indefinitely if no new lines trigger rotation; disk usage doesn't shrink merely because time passes.
- Disk usage can exceed `(keep + 1) * max_bytes` temporarily or in unusual cases: currently `current==0` allows an individual first line to exceed `max_bytes`, individual incoming lines can exceed cap, multiple renderer processes race, Windows rename/locking fails, stale files cannot be removed, `BIM_MPV_OPTS`/external tools produce output outside LUNA logs, or logs were already oversized. Rotation is best-effort; no data loss guarantee, no no-lost-line guarantee, no full inter-process lock, no fsync requirement. `tail` reads only needed trailing lines + rotated fallback. Failed log writes are dropped, never shown.
- No secrets scrubbing. Don't commit `*.log`, `*.log.N`, logs in `review/`, `%LOCALAPPDATA%`, `%APPDATA%`, `target`, `vendor`, or temp output. Redact secrets before sharing logs.

### Metrics volume + reduction

Renderer metrics append periodic `metrics` lines. `BIM_METRICS_EVERY_SECS` default **5** seconds, clamped to at least **1**, `metrics_every`. Set `BIM_METRICS_EVERY_SECS=30` or higher to reduce log growth; setting `1` increases volume. `BIM_METRICS_EVERY_SECS`. `GetLogs{tail_lines}` reads `agent.log` + `renderer.log`. `renderer` metric fields `rss_mb`, `vram_mb`, `fps`, `uptime_s`, `pos_s`.

### Cleanup

Normal users don't need to delete logs. If disk space is tight, close LUNA, inspect/copy what you need, then remove `*.log`, `*.log.1`, `*.log.2`, `*.log.3`, `*.log.N`, `*.log.*` under `%LOCALAPPDATA%\BIMWallpaper\logs` or `$env:BIM_LOG_DIR`. Rotation will recreate logs. Removing logs doesn't affect wallpaper/config but can destroy diagnostic history. Never ask users to delete other apps' files.

### When reporting bugs

Include `agent.log`, `renderer.log`, `keeper.log`, `gui.log`, relevant `.1`/`.2`/`.3`, version `0.1.3`, Windows version, reproduction, expected vs actual. Use `GetLogs`. Redact secrets, local usernames, document names, wallpaper paths, registry details. Don't attach `review/`, `agent.md`, generated artifacts. `renderer` output `libmpv unavailable`, `EXIT_FATAL`, `EXIT_NO_MONITORS`.

## Packaging + release

Version source `Cargo.toml`, `Cargo.lock`, `crates/gui/tauri.conf.json`, `crates/gui/tauri.production.json`, `crates/gui/package.json`, `crates/gui/package-lock.json`, `crates/gui/wix/main.wxs`, `tools/build-installer.ps1`. Current version `0.1.3`. Update `CHANGELOG`. `PROTOCOL_VERSION` is separate.

```powershell
pwsh tools/fetch-mpv.ps1 -Lgpl          # documented LGPLv2.1+ libmpv; not proof of no-GPL linkage
pwsh tools/build-installer.ps1 -MpvDir vendor\mpv-lgpl\dev
pwsh tools/build-installer.ps1 -MpvDir vendor\mpv-lgpl\dev -FfmpegDir C:\ffmpeg\bin -Version 0.1.3
```

Artifacts `target\release\bundle\msi\LUNA_<version>_x64_en-US.msi`, `target\release\bundle\nsis\LUNA_<version>_x64-setup.exe`. Current `LUNA_0.1.3_x64_en-US.msi`, `LUNA_0.1.3_x64-setup.exe`. Bundled agent + renderer + keeper + gui + `libmpv-2.dll`, `resources`, ffmpeg, ffprobe, licenses. `resources/libmpv-2.dll`. `embed-resource`.

- Do not publish GPL `vendor\mpv`, `-DevGpl`, `-SkipMpv`, or default `fetch-mpv.ps1` output. LGPLv2.1+ libmpv dynamic library; ship `LICENSES/LGPL-2.1.txt`, `LICENSES/NOTICE-MPV.md`, `LICENSE`, `PRODUCTION`, licenses + corresponding source + legal review. `Test-MpvLgplMarker` is best-effort, not proof. `ffmpeg` provenance + license + source not automatically verified.
- `MajorUpgrade`, `UpgradeCode`, `AllowDowngrades`, version must increase for upgrades; no version regression testing means verify clean machine. User config + `%APPDATA%`, `%LOCALAPPDATA%`, autostart `BIMWallpaper`, `HKCU Run`, install-dir preservation, uninstall behavior. No code signing claimed. WebView2 + `DownloadAndInvokeBootstrapper`.
- `renderer`, `agent`, `keeper`, `gui`. `CREATE_NO_WINDOW`, `suppress_error_dialogs`, `windows_subsystem` where present; renderer has no `windows_subsystem` attribute in source but is spawned `CREATE_NO_WINDOW`. No generated `target`, `binaries`, `resources`, `node_modules`, `dist`, `tauri.production`. `Cargo.lock` is committed; include it only for intentional version/dependency changes. `review`, `review/`, `agent.md` not.
- Release notes in `CHANGELOG`. `renderer`/protocol/docs changes include impact. No push, tag, release, force-push, publish, GitHub Release, MSI upload, merge, worktree removal, or discard unless explicitly asked.

## Documentation + review checklist

### Docs
- `README.md`, `readme-th.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `PRODUCTION.md`, `agent.md`. `docs/architecture`, `docs/flowchart`, `docs/superpowers`.
- Keep claims honest. Don't say tested, verified, fixed, pushed, released, transparent, no-lost-line, LGPL, MSI, memory, speed, audio, pixels, or real output unless evidence exists in this session. Say what wasn't run.
- No claim `cargo fmt` run if only `git diff`. No claim `node --test` without output. No claim screenshots if can't view. No claim real Windows WebView2.
- Update version + docs + i18n + tests when user-facing.

### Review
```markdown
## Review
- Requirements covered:
- Files changed:
- Tests added:
- Commands run + results:
- Commands not run + why:
- Runtime verified:
- Runtime not verified:
- Security / no secrets:
- No panic / no dialog:
- `apply()` pure:
- `PROTOCOL_VERSION`:
- per-video + search:
- renderer restart + pause:
- logs:
- packaging + version:
- accidental changes removed:
- user work preserved:
```

Fresh review across correctness, readability, architecture, security, performance, hidden failures, tests, actual output, version, docs, unrelated changes. Fix critical + required before completion; record optional/minor honestly. Final `git diff`, `git status`, `git diff --check`, verification output, no secrets, no `agent.md`, `review/`, `.superpowers/`, `target`, `vendor`, `node_modules`, generated output.

## Questions?

Open an issue or pull request with a minimal reproduction, what you expected, what happened, logs with secrets removed, version, Windows details, and verification already run. Keep reports concise, honest, and reproducible. Do not claim a check passed unless its output was read. `review/` local scratch is not the project's committed review history.
