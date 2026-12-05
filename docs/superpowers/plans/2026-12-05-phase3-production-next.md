# Next session — LUNA production finish

State entering session: `main` `67eff69`, clean, pushed `origin/main`, `cargo test --workspace` 125/0, `clippy -D warnings`, `vite`, `cargo tauri build`, production installer **bundling** agent+renderer+keeper+libmpv+ffmpeg+license (option A) produced `LUNA_0.1.0_x64_en-US.msi` + `LUNA_0.1.0_x64-setup.exe`. NOT verified installed; NOT LGPL; `apply()` not 100% pure; no-second-keeper out; GUI Task3/4 partial. Perf not regressed (renderer ~225MB/~160VRAM/fps30; agent ~12.3MB; `gui.exe`→0; no dialog/leak).

Open each item in a fresh session; re-run `cargo test --workspace` + `clippy -D warnings` + `vite build` + relevant smoke before claiming.

## Hard order
1. **LGPL libmpv first** (production blocker). `tools/fetch-mpv.ps1 -Lgpl` (or vendor LGPLv2.1+ `libmpv-2.dll`); verify not GPL; `-MpvDir`. 
2. **Production installer verify**. `pwsh tools/build-installer.ps1 -MpvDir <LGPL>`; install MSI/NSIS on a **clean Windows**; launch `LUNA`; `agent`+`renderer`+`keeper`+mpv+ffmpeg found; wallpaper + tray + no dialog; `smoke-gui`/`run`; no leftovers; `gui.exe`→0; measured RSS re-record. 
3. **`apply()` purity** (separate careful TDD session). `apply -> ApplyOut{actions,replies,needs_rescan}`; `send_reply` no side effect; `Action::Reply(Sender,Event)`; `main_loop::execute` sends; move `path.exists()` rescan to `main_loop` + `Command::LibraryRescanned`; `serve_one`; migrate ~50 tests; re-run full suite + review. 
4. **GUI Task3/4 remainder**. `SetSettings` merge; reset; `thumb`/`duration_ms`/`crash_count`/`key`; `fit`; `errors.*`; `restart-on-change`; no hardcoded English; `Pause/Resume`; spanning edge; `keep_agent_alive`/`start_with_windows` UI; `connected`. 
5. **no-second-keeper-on-revival**. named `Local\bim-keeper-armed-<session>`; single-flight; test. 
6. **`single_instance→0` decision**. 
7. **Final production verify**. full `#[ignore]`d + `smoke-gui` + `smoke-*` + `MessageBoxW=0` + RSS→0 + no-leftovers + LGPL + README production + re-run; then honest `finishing-a-development-branch`.

## Keep
No silently reducing spec/budget. No claims without output. `apply()` stays working+tested until Task 3 lands green. Perf budgets unchanged.
