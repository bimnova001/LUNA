# Phase 3 production hardening — LUNA production-ready

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:executing-plans (Native, already chosen). Steps use checkbox (`- [ ]`) syntax.

**Goal:** Close the concrete correctness gaps found in review and ship a buildable production artifact, without claiming anything not verified.

**Architecture:** no change. `apply()` pure; I/O in `main_loop`; protocol v3; `gui.exe` pure client. Keep working tree green at every step.

**Tech Stack:** Rust 1.85+/edition2024, Tauri 2, Svelte 5 + Vite + TS, libmpv-2.dll (LGPLv2.1+ release / GPL dev only), ffmpeg/ffprobe, WebView2 Evergreen, Windows 10 1903+/11 x86_64, MIT.

**Spec:** `docs/superpowers/specs/2026-12-03-phase3-luna-gui-design.md` + this plan's honest scope.

## Global Constraints

- No crash, no memory leak, **no error dialog ever**, no silent `unwrap` on user paths; log everything. `suppress_error_dialogs` + panic hook. No `MessageBoxW`.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `vite build`, `cargo build`, full `#[ignore]`d real-desktop suite, `npm` GUI smoke. No claims without output.
- `PROTOCOL_VERSION = 3`, `apply()` pure, `Action::Persist`, `Recover`, `Subscribe`, `StateChanged`, `SetSpanning` decoupled, `keep_agent_alive`, `!portable`.
- `LUNA` app name; `assets/luna.svg`; `main`; don't silently rename `bim_*`. MIT.
- No faking production: LGPL + installer + measured production run are separate tasks with their own evidence; if blocked, say so.

## Review Focus

1. `apply()` receives malformed/partial `SetSettings` + missing file + `GaveUp` + duplicate EDID + agent restart → no crash, no lost `StateChanged`, no renderer dup. 
2. `SetSpanning`/`Recover`/`GaveUp`/`GaveUp`-revival while subscribed → correct events. 
3. keeper: kill agent (not shutdown) + revived agent → exactly one keeper, no revive on clean 0. 
4. GUI agent down + `listen` + `agent://*` → reconnect, no dialog. 
5. production artifact: fresh clone → `npm i`+`vite build`+`cargo build` → run `agent`+`gui`+`renderer`+`keeper`+LGPL mpv → wallpaper + tray + no dialog + no leftover.

---

### Task 1: `apply()` purity

- [ ] `apply(state, command) -> Applied { actions, replies, needs_rescan }`; move `send_reply` emission to `main_loop` via `Action::Reply(Sender<Event>, Event)` (carry channel); `main_loop::execute` sends. 
- [ ] move `path.exists()` rescan out of `apply`: `main_loop` rescans + re-feeds `Command::LibraryRescanned`. 
- [ ] tests: `apply_does_not_touch_fs_or_send` (pass a nonexistent path; no real `reply.send` observed; `Action::Reply` returned). existing suite stays green.

### Task 2: no second keeper on revival + clean-exit

- [ ] named object `Local\bim-keeper-armed-<session>` created by `keeper`, checked by `agent::start_keeper`; on `Shutdown` release; test: agent revived by keeper does NOT spawn a second keeper; agent exits 0 + keeper clean no-op. 

### Task 3: GUI completeness (Tasks 9–12 remainder)

- [ ] Tauri file dialog + drag-drop import `*.mp4/*.mkv/*.webm/*.mov` (`tauri-plugin-dialog` + capability), drop `window.prompt`. 
- [ ] `GetMetrics` `fps/rss_bytes/vram_bytes/uptime_secs` + renderer restart notice; `thumb`,`duration_ms`,`crash_count`, monitor `key`/EDID; `fit` labels; `reset Settings::default`; restart-on-change note; `errors.*`/`tray.*`, remove hardcoded English; `SetSettings` merge not full-replace. 

### Task 4: Task-14 measured production evidence

- [ ] `tools/smoke-gui.ps1` production; `gui.exe`→RSS→0 when closed; agent renderer RSS unchanged; no `MessageBoxW`; no leftovers. 
- [ ] full `cargo test --workspace` + `#[ignore]`d + `vite` + `cargo build` + smoke; record numbers README + ledger. 

### Task 5: LGPL libmpv + packaging (production release)

- [ ] `tools/fetch-mpv.ps1` `-Lgpl` builds/obtains LGPLv2.1+ `libmpv-2.dll`; NOT GPL shinchiro; ship `libmpv-2.dll` + `ffmpeg/ffprobe` (or document); Tauri `bundle.active=true`, real icons (`tauri icon assets/luna.svg`), `identifier com.bimnova.luna`, WebView2. 
- [ ] `cargo tauri build` `LUNA` installer/MSI; smoke installed artifact; license files. **If no LGPL libmpv available in sandbox: stop, say blocked, keep `bundle.active=false` + GPL dev-only note.**

### Task 6: merge round-2 + production verify

- [ ] `feat/phase3-finish` → `main`; full re-run; push. `README` production status.

## Honesty

Production-ready is claimed only after Task 4+5 evidence. If LGPL/packaging/full GUI can't be verified, ship "production-ready **code**, release pending", not "production". 
