# LUNA usable app (not perfect purity, not claimed production) — pragmatic plan

> **For agentic workers:** use superpowers:executing-plans. Checkboxes.

**Goal:** A reliably buildable, runnable, usable LUNA app end-to-end, without pretending `apply()`-purity / no-second-keeper / published production are guaranteed.

**Architecture:** unchanged. Keep `apply()` **working + tested** (pure *almost*); **not** a blocker for usability. Don't touch risky `apply` restructure in this plan.

**Tech Stack:** Rust + Tauri 2 + Svelte5/Vite/TS, libmpv-2.dll (dev GPL; LGPL release note), ffmpeg/ffprobe, WebView2, Windows 10 1903+/11, MIT.

**Spec:** `docs/superpowers/specs/2026-12-03-phase3-luna-gui-design.md`. Related: `docs/superpowers/plans/2026-12-04-phase3-production.md` (Task1/2 explicitly OUT).

## Global Constraints

- no crash / no leak / no dialog / no silent unwrap on user paths; log. `suppress_error_dialogs`+panic hook.
- `cargo test --workspace`, `clippy -D warnings`, `vite build`, `cargo build`, `#[ignore]`d + GUI smoke green. No claims without output.
- `PROTOCOL_VERSION=3`, `LUNA`, `assets/luna.svg`, `main`. Don't rename `bim_*`.
- honesty: "usable app" ≠ "apply-pure" ≠ "published production".

## Review Focus

1. fresh clone → `npm i && npm run build` + `cargo build` + fetch mpv → `agent`+`gui`+`renderer`+`keeper` runs, wallpaper + tray + no dialog. 
2. user picks a video (file dialog / drag-drop) + assigns + spanning + settings → works, persisted. 
3. agent down / renderer crash / `GaveUp` / `Recover` → GUI reflects, reconnect, no dup. 
4. `gui.exe` closed → agent keeps playing, no `gui.exe`. 
5. no leftover processes.

---

### Task 1: `tools/run.ps1` + fresh-clone pipeline + README "how to run" + verify
- [ ] `pwsh tools/fetch-mpv.ps1`; `npm i`+`npm run build` in `crates/gui`; `cargo build --workspace`; `tools/run.ps1`: start `agent`(+`gui`), `BIM_RENDERER`, `BIM_CONFIG_DIR`, `BIM_LOG_DIR`, check `ffmpeg`, no dialog; verify `agent`+`gui`+`renderer`+`keeper`. 

### Task 2: GUI real video import (tauri-plugin-dialog + drag-drop)
- [ ] `tauri-plugin-dialog`, capability `dialog:allow-open`, `*.mp4/*.mkv/*.webm/*.mov`, replace `window.prompt`, optional `plugin-store`. 

### Task 3: GUI Status metrics + recover + connection robustness
- [ ] `GetMetrics`, `agent://metrics`, `fps/rss_bytes/vram_bytes/uptime_secs`, restart notice, `Recover`, `connected`, reconnect; no hardcoded English. 

### Task 4: GUI completeness + i18n + settings
- [ ] `thumb`,`duration`,`crash_count`, monitor `key`, `fit` labels, `reset`, restart-on-change, `errors.*`/`tray.*`, `SetSettings` merge, spanning pick + toggle, `keep_agent_alive`, `start_with_windows`. 

### Task 5: package usable build + LGPL + honest release
- [ ] `tauri icon assets/luna.svg`, `bundle.active=true`, `identifier`, `cargo-tauri`, ship `libmpv-2.dll`(**LGPLv2.1+; GPL dev only not publish**) + ffmpeg or document; `cargo tauri build` OR document manual run if blocked; say blocked not fake. 

### Task 6: full verification + README + ledger
- [ ] full suite + `#[ignore]`d + `vite` + `cargo build` + `tools/smoke-gui.ps1` + `tools/run.ps1`; README "usable now / known gaps"; **OUT: `apply()` purity, no-second-keeper, published production**.

## Explicitly out (not blocking "usable app")
- `apply()` 100% pure restructure (works+tested; separate careful session).
- no-second-keeper-on-revival hardening (rare; single-flight exists).
- production installer guarantee + LGPL mpv acquisition (Task 5 honest blocker).
