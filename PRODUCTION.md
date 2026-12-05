# LUNA production readiness

> Honest status. **Do not publish to other users until every "Not done" below is cleared on a clean
> machine + legal review.** No claim of "100% pure" / "fully LGPL-verified" / "production-signed".

## Build a production installer

```powershell
pwsh tools/fetch-mpv.ps1 -Lgpl                                  # LGPLv2.1+ libmpv-2.dll (best-effort verified, NOT legal proof)
pwsh tools/build-installer.ps1 -MpvDir vendor\mpv-lgpl\dev `
     -FfmpegDir C:\ffmpeg\bin
```

Artifacts: `target\release\bundle\msi\LUNA_0.1.0_x64_en-US.msi`, `target\release\bundle\nsis\LUNA_0.1.0_x64-setup.exe`.

Bundled: `agent.exe`, `renderer.exe`, `keeper.exe`, `gui.exe`, `libmpv-2.dll`, `ffmpeg.exe`,
`ffprobe.exe`, `LICENSE-LUNA`, **`LICENSES/LGPL-2.1.txt`**, **`LICENSES/NOTICE-MPV.md`**.
Dynamic `libmpv-2.dll`; `windows_subsystem=windows`; `suppress_error_dialogs`; `MessageBoxW=0`;
no dialogs/panics on user paths; **no-second-keeper**; `single_instance→0`; `apply()` no I/O side
effects (not 100% pure). Requirements: **Windows 10 1903+/11 x86_64**, **WebView2 Evergreen**.

## Verified in CI / tests

`cargo test --workspace` (incl. `apply()` purity / `SetSettings` merge+reset+invalid /
`no-second-keeper` / `single_instance→0` / blacklist / spanning / `Fit` / `fps`),
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --locked`, `vite build`,
Pester `tools/fetch-mpv.Tests.ps1`. smoke-agent / smoke-assign / renderer-restart / no-leftovers
(on this machine). `MessageBoxW` count 0.

## Not done — blockers before distributing to other users

- [ ] **clean-Windows install + launch + smoke** on a fresh machine (no clean machine here):
  `gui.exe` LUNA starts; agent+renderer+keeper+mpv+ffmpeg found; wallpaper+tray; no dialog;
  `smoke-*`; no-leftovers; `gui.exe`→0 RSS; measured RSS/VRAM re-record; `single_instance` second→0.
- [ ] **smoke-keeper / smoke-blacklist `Wait-State`** not green here (pipe `Pipe hasn't been
  connected yet` / `state never reached...`; agent/keeper logs show conditions reached; root cause
  not fully established). smoke-agent/smoke-assign green.
- [ ] **`#[ignore]`d real-desktop suite** (restarts Explorer) not run on a live session; `smoke-gui`.
- [ ] **LGPL compliance / legal review**: `LGPL-2.1.txt` + `NOTICE-MPV.md` bundled, but **not** a
  legal guarantee; `Test-MpvLgplMarker` is best-effort; **corresponding source offer must be
  honored** (`zhongfly/mpv-winbuild` + `mpv-player/mpv` + recipe/patches + exact tag); **ffmpeg
  provenance + license + source not verified**; ship all notices.
- [ ] **Code signing** (Authenticode) — none here.
- [ ] **Publish artifact** (GitHub Releases etc.) — not pushed; **WebView2 bootstrapper** or
  documented requirement.
- [ ] **`PROTOCOL_VERSION=3`** — `SetSettings` `Value` wire-compatible; not bumped.
- [ ] `apply()` not fully deterministic (`&mut` + `Instant::now` + `Uuid::new_v4`).
- [ ] `needs_rescan` throttle; measured performance re-record.

## Updatable MSI — one installer, update anything

`gui` Tauri WiX emits stable `UpgradeCode`, fresh `ProductCode` (`Id="*"`), `MajorUpgrade` `Schedule="afterInstallInitialize"` `AllowDowngrades="yes"`, `RemoveShortcuts ... NOT UPGRADINGPRODUCTCODE`, previous-install-dir registry search. **Bump version each release** (`tauri.conf.json` `version`, or `build-installer.ps1 -Version 0.1.1`, or `npm`/`cargo` version sync); rebuild the **single** `LUNA_<ver>_x64_en-US.msi`; user just `msiexec /i LUNA_x64.msi` (or double-click) — it removes the old version and installs new (no need to uninstall first). Same-version rebuild also upgrades but version bump is recommended. **User data is NOT in the install dir:** config `%APPDATA%\BIMWallpaper`, logs `%LOCALAPPDATA%\BIMWallpaper\logs`, `HKCU Run BIMWallpaper`, `Local\...` runtime — preserved across upgrade; `start_with_windows`/`keep_agent_alive` persist. libmpv/ffmpeg/licenses re-bundled. **Not verified upgrade-from-prior on clean Windows.**

See `docs/superpowers/plans/2026-12-05-phase3-production-next.md`, `docs/superpowers/specs/`,
`.superpowers/sdd/`, `README.md`, `LICENSES/`.
