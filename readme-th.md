# LUNA — วิดีโอวอลเปเปอร์บนเดสก์ท็อป Windows

[English](README.md) · **ภาษาไทย**

<p align="center">
  <img src="assets/luna.svg" width="120" height="120" alt="โลโก้ LUNA" />
</p>

<p align="center">
  <b>ใส่วิดีโอเป็นวอลเปเปอร์หลังไอคอนบนเดสก์ท็อป Windows — RAM ต่ำ, ไม่ค้าง, ไม่มี error dialog.</b>
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-1A2247.svg"></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-000000.svg?logo=rust">
  <img alt="Tauri 2" src="https://img.shields.io/badge/GUI-Tauri%202-24C8DB.svg?logo=tauri">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%201903%2B-0078D6.svg?logo=windows">
  <img alt="libmpv" src="https://img.shields.io/badge/libmpv-D3D11-7A4EAB.svg">
</p>

---

**LUNA** เล่นไฟล์วิดีโอของคุณเป็นวอลเปเปอร์บน Windows desktop *อยู่หลังไอคอน* โดยแทบไม่ใช้ทรัพยากรเพิ่ม.
เขียนใหม่ด้วย **Rust + Tauri 2** ตามหลักเดียวคือ **ไม่ให้ crash, leak memory, หรือแสดง dialog ขึ้นมาเอง**.

> ชื่อเดิม **BIM Wallpaper**. ชื่อ crate, pipe และ environment variable ภายในยังใช้ `bim_*`;
> ชื่อ product/repository คือ **LUNA**.

<!-- video preview -->
<div align="center">
  <video controls muted playsinline width="820" preload="metadata">
    <source src="assets/preview_video.mp4" type="video/mp4">
    <a href="assets/preview_video.mp4">ดาวน์โหลด preview_video.mp4</a>
  </video>
</div>

<!-- GitHub แสดง video attachment แบบ inline เมื่อ URL อยู่บรรทัดของมันเอง -->
https://github.com/user-attachments/assets/de9f954c-4418-4921-9263-0eac72cd73a0

## ทำไมเลือก LUNA

- **วิดีโอเป็นหลัก.** เล่น `.mp4`, `.mkv`, `.webm`, `.mov`. hardware decoding **D3D11VA**,
  `vo=gpu-next`, muted โดยค่าเริ่มต้น, loop ตลอด.
- **น้ำหนักเบา.** renderer ต่อจอ ~225 MB RSS / ~160 MB VRAM และไม่ควรโตขึ้นตามเวลา;
  supervisor ~12 MB RSS; watchdog ~3 MB; GUI ไม่ควรใช้ RAM เมื่อปิด. ตั้ง budget ไว้ใน test.
- **ไม่ crash / ไม่มี dialog.** process หลายตัว, Windows kill-on-close job object,
  restart backoff **1s/2s/5s/10s/30s**, สูงสุด **5 restarts / 10 นาที**,
  blacklist ไฟล์เสียหลัง crash 3 ครั้ง, `keeper.exe` ช่วยเรียก supervisor กลับ (<15 s).
  ไม่ใช้ `MessageBox`, ไม่ใช้ WER; log ลงไฟล์เสมอ.
- **หลายจอ + spanning.** renderer 1 ต่อจอ หรือยืดวิดีโอข้ามทุกจอ (**spanning**, opt-in, default ปิด).
  monitor identity ใช้ EDID; จอที่ EDID ซ้ำแยกด้วยชื่อจอ Windows; รองรับ hot-plug + Explorer restart.
- **เลือก GPU ที่ใช้เรนเดอร์.** เลือกการ์ดจอจริง (**ตั้งค่า → GPU ที่ใช้เรนเดอร์**; ค่าเริ่มต้นคือ
  อัตโนมัติ/การ์ดจอหลัก). agent เป็นคน list DXGI adapters, renderer pin `d3d11-adapter` ของ libmpv
  และสร้าง D3D11 device สำหรับ metrics/presenter บนการ์ดเดียวกัน; ถ้าอัปเดตไดรเวอร์หรือถอด dock
  แล้วการ์ดหาย จะ fallback ไปการ์ดจอหลักแทนจอดำ. **มีผลกับวอลเปเปอร์เท่านั้น** เกม/แอปอื่นใช้
  การตั้งค่า GPU แยกของ Windows (ในหน้าตั้งค่ามีปุ่มเปิดหน้านั้น).
- **โหมดจัดภาพ.** `cover` เต็มจอและครอปส่วนเกิน, `contain` เห็นภาพครบแต่มีแถบดำ, `stretch` ยืดโดย
  ไม่สนอัตราส่วน, `original` คงขนาดพิกเซลเดิมแต่ย่อลงเมื่อวิดีโอใหญ่กว่าจอ (ไม่ล้นออกนอกจอ).
- **ประหยัด RAM และ GPU.** วอลเปเปอร์ใช้ scaler สำหรับภาพพื้นหลัง (bicubic ขยาย, bilinear ย่อ,
  ปิด linear-light/correct downscaling, deband, dither). ทดสอบวิดีโอ 4K บนจอ 2560x1600 ลด RAM ของ
  renderer ~23% และเวลา GPU ~55% โดยภาพที่เห็นไม่ต่าง; ตรวจและ log การถอดรหัสด้วย GPU (`d3d11va`).
- **แคชลดขนาด (downscale cache).** วิดีโอ 4K จะถูกแปลงเป็นไฟล์ขนาดจอครั้งเดียวแล้วเล่นไฟล์นั้น
  (RAM ส่วนตัว 542 → 319 MB, VRAM 433 → 259 MB จากการทดสอบเดิม) สร้างในเบื้องหลังและโหลดใหม่ให้
  อัตโนมัติ เปิดใช้เป็นค่าเริ่มต้น และปิดได้ในหน้าตั้งค่า.
- **ภาพตัวอย่างและความยาว.** ffmpeg ที่แถมมากับตัวติดตั้งสร้างภาพตัวอย่างและอ่านความยาวตอน import
  และซ่อมรายการที่ import ไว้ก่อนหา ffmpeg เจอให้อัตโนมัติ.
- **ตั้งค่าแยกแต่ละ video.** แต่ละวิดีโอมี **ปิดเสียง**, **ความสว่าง**, **contrast**, **ความเข้มสี**,
  **Hue/สี**, **Gamma**, **ความเร็ว** (`-100..=100`, speed `0.25..=4.0`, default `1.0`; reset; persisted).
  **ค้นหา**วิดีโอด้วยชื่อหรือ path, case-insensitive.
- **เลือกวิดีโอต่อจอ + auto-pause.** pause เมื่อใช้แบตเตอรี่, fullscreen/maximized app,
  screen lock, หรือ screen off (ตามที่เปิดใช้); toggle จาก tray; **pause ไม่ restart อะไร**.
- **Pause on fullscreen.** pause เมื่อ **แอปใดๆ cover หน้าจอ** — maximized (`rcWork`) หรือ
  true-fullscreen (`rcMonitor`), รวม UWP / `ApplicationFrameWindow`, Chromium/Electron, ใน **z-order ใดก็ได้**,
  แม้มีหน้าต่างเล็กๆ ซ้อนอยู่บน; ไม่ pause เพราะ app ที่ minimized. เลิก pause เมื่อไม่มีอะไร cover.
  shell/wallpaper, invisible tool/non-activating helper, และ IME (`TextInputHost`, `Windows.UI.Core.CoreWindow`) ไม่ trigger.
- **Pause on minimized no-op.** setting `pause_on_minimized`, `[Minimized]`, `PauseReason::Minimized`,
  `--pause-on-minimized` คงไว้เพื่อ compatibility แต่ไม่ trigger.
- **ภาษาไทย + English.** UI ไทยเป็นค่าเริ่มต้น; มีภาษาอังกฤษ. tray `LUNA`.
- **เรียบร้อย.** config `%APPDATA%\BIMWallpaper`; logs `%LOCALAPPDATA%\BIMWallpaper\logs`
  (`agent.log`, `renderer.log`, `keeper.log`, `gui.log`); thumbnail ที่ import แล้วและไฟล์แคชลดขนาดอยู่ใน
  `%LOCALAPPDATA%\BIMWallpaper\thumbs` และ `...\cache` (`BIM_CACHE_DIR` เปลี่ยนที่เก็บแคชได้);
  atomic writes + `.bak`; config เสีย fallback safe defaults; no telemetry.
- **Log rotation.** `bim_core::logfile`, `DEFAULT_MAX_BYTES=5 MiB`, `DEFAULT_KEEP=3`, `x.log.N`,
  `keep=0`, retention + no-panic + bounded `tail`; `BIM_LOG_DIR`; `BIM_METRICS_EVERY_SECS` default 5 (clamp ≥1).
- **GUI themes.** `luna`, `dark`, `custom`, CSS variables, `data-theme`, `localStorage` key `luna.theme`;
  custom `bg`, `surface`, `accent`, `ink`, ...; menu + main; **transparencyPct / blurPct 0–100**;
  `color-mix`, `backdrop-filter`, `MAX_BLUR_PX=24`, transparent Tauri, opaque fallback. Not visually verified real Windows/WebView2.
- **AGENTS.** `agent.md`, `AGENTS.md` etc ใช้ได้; repo นี้มี `agent.md` สำหรับ AI agent. (ถ้า read repo `agent.md`, ไม่ claim user approved policy.)

## Screenshot

`gui.exe` **LUNA** (Tauri 2):

![LUNA screenshot](assets/luna-screenshot.png)

Flowchart: [docs/flowchart.html](docs/flowchart.html) · [docs/flowchart.png](docs/flowchart.png)
Architecture: [docs/architecture.html](docs/architecture.html) · [docs/architecture.png](docs/architecture.png)

## Download & install

**Prebuilt:** โหลด LUNA MSI (+ NSIS) จาก **[GitHub Releases](https://github.com/bimnova001/LUNA/releases)**.
หรือ build เองแล้ว run `agent.exe`; tray icon จะขึ้น. `gui.exe` LUNA เป็น frontend. ถ้าต้องใช้ agent อย่างเดียวก็ได้.

Production installer (MSI + NSIS) bundle `agent.exe`, `renderer.exe`, `keeper.exe`, `gui.exe`,
LGPLv2.1+ `libmpv-2.dll`, ffmpeg, licenses. Build:

```powershell
pwsh tools/build-installer.ps1 -MpvDir <LGPL-mpv-dir>
```

ใช้ `pwsh tools/build-installer.ps1 -MpvDir D:\wallpaperengine_bim\vendor\mpv-lgpl\dev`.
**ต้อง verify clean Windows install + launch ก่อน publish.** artifact `LUNA_<version>_x64_en-US.msi`.
stable `UpgradeCode`; `MajorUpgrade AllowDowngrades`; `AllowSameVersionUpgrades` ตาม source WiX; user data/config/autostart preserved.

### Requirements

- **Windows 10 1903+ / Windows 11 (x86_64)**
- **WebView2 Evergreen** สำหรับ GUI
- **`libmpv-2.dll`.** shipped build **ต้องใช้ LGPLv2.1+**; ไม่ใช้ GPL build. `pwsh tools/fetch-mpv.ps1 -Lgpl`.
  renderer ค้นหา `BIM_MPV_DIR`, exe-dir, `<install>\resources`, vendor dev; `BIM_MPV_DIR`.
- **ffmpeg / ffprobe** optional สำหรับ thumbnail + duration + downscale cache; ถ้าไม่มี fallback.
  ค้นหา `PATH`, `BIM_FFMPEG_DIR`, exe-dir, `<install>\resources`, `C:\ffmpeg\bin`; ซ่อม thumbnail/duration ที่ขาดให้ตอน start.
- **LGPL legal.** `Test-MpvLgplMarker` best-effort ไม่ใช่ proof; ต้อง verify + ship licenses + legal review + corresponding source.
  default `fetch-mpv.ps1` GPL local testing only; `-DevGpl` / `-SkipMpv` ไม่ publish. `-FfmpegDir`. `-Version`.
- **Clean machine.** production blockers/status ดู `PRODUCTION.md`. no code signing verified.

## Build from source (Windows + PowerShell)

```powershell
# LGPL production source (publishing); dev GPL sandbox ใช้ fetch-mpv.ps1 ไม่ -Lgpl เฉพาะ local
pwsh tools/fetch-mpv.ps1 -Lgpl

cargo check --workspace
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

**Warnings are errors.** Real-desktop + real-mpv suite (single-threaded; restarts Explorer; needs real `libmpv`):

```powershell
cargo test --workspace -- --ignored --test-threads=1
```

ถ้าใช้ dev libmpv local เท่านั้น:

```powershell
pwsh tools/fetch-mpv.ps1    # GPL dev only; อย่า publish
```

GUI:

```powershell
cd crates\gui
npm run build
cd ui\src; node --test   # theme, wallpaperSearch, wallpaperSettings
```

### Build MSI + NSIS

```powershell
pwsh tools/build-installer.ps1 -MpvDir D:\wallpaperengine_bim\vendor\mpv-lgpl\dev
pwsh tools/build-installer.ps1 -MpvDir D:\wallpaperengine_bim\vendor\mpv-lgpl\dev -FfmpegDir C:\ffmpeg\bin
```

### Smoke tests

```powershell
pwsh tools/smoke-agent.ps1        # GetState + Shutdown over named pipe
pwsh tools/smoke-keeper.ps1       # renderer restart + keeper revival + no leftovers
pwsh tools/smoke-assign.ps1       # assigning a different wallpaper restarts that monitor
pwsh tools/smoke-blacklist.ps1    # broken file blacklisted after 3 crashes, desktop shows
pwsh tools/smoke-gui.ps1
pwsh tools/measure-agent.ps1 -Dir <config-dir> -Seconds 60
pwsh tools/measure.ps1 -Video <mp4> -Seconds 60
pwsh tools/soak.ps1
```

## Architecture

Four processes; only `agent.exe` owns state; renderer dumb; `gui.exe` no authoritative state.
Protocol = length-prefixed JSON, **`PROTOCOL_VERSION = 3`**, per-session named pipe
`\\.\pipe\bim-wallpaper-<session>`. `apply()` pure; main-loop I/O. No dialogs/panics. Pause doesn't restart.
**Caveat:** `apply()` no I/O but not 100% pure/deterministic (`Instant::now`, `Uuid::new_v4`); `needs_rescan`; see `PRODUCTION.md`.

![LUNA Architecture](docs/architecture.png)

- **`agent.exe`.** sole state owner; tray; config; library; monitor identity; pause; single instance; autostart; IPC; supervision; keeper. `apply`, `Command`, `Action`, `ApplyOut`, `reconcile`, `desired::plan`. `Pause`, `Resume`, `PauseMask`. `PauseReason`. `Recover`. `Library`. `MonitorKey`. `EdidId`. `autostart`. `tray`.
- **`renderer.exe`.** one per monitor or `spanning`. attach `SHELLDLL_DefView` + `WorkerW`, `BimWallpaper`, `wid`, `vo=gpu-next`, `gpu-api=d3d11`, `hwdec=d3d11va`, `--loop-file=inf --mute=yes`, `swapchain-depth=1`, no cache, `vd-lavc-threads=2`, `video-sync=audio`, no panic. optional `PauseEvent`. `Metrics` + `Ready`. `Fit`, `Fps`. `BIM_MPV_OPTS`.
- **`keeper.exe`.** watchdog; `CREATE_NO_WINDOW`; no-second-keeper `Local\bim-keeper-armed-<session>`; `RestartBudget`. `Local\bim-pause-<instance>`, `Local\bim-wallpaper-agent-<session>`.
- **`gui.exe`.** LUNA Tauri 2; `agent_request`, `agent_state`, `agent_hello`, `read_thumb`; no authoritative state. `agent://*`. i18n. `App.svelte`, `theme.ts`, `i18n.ts`, `store.ts`. `localStorage`. no `theme.json`.
- **`bim_ipc`.** `Request`, `Event`, `encode`, `decode`, `MAX_FRAME`, `PipeServer`, `PipeClient`, `PipeConn`, `ClientKind`. `MAX_FRAME=1MiB`. malformed→`Event::Error`. 
- **`bim_core`.** `ConfigStore`, `SCHEMA_VERSION`, `logfile`, `Fit`, `Fps`, `Library`, `Wallpaper`, `Monitor`, `append`, `append_with_policy`, `tail`, `DEFAULT_MAX_BYTES`, `DEFAULT_KEEP`, `BIM_METRICS_EVERY_SECS`. 
- **`bim_win`.** monitors, `set_per_monitor_dpi`, `suppress_error_dialogs`, `virtual_rect`, `MONITORINFOEX`, `DPI`. 

### Requests (`PROTOCOL_VERSION=3`)

`Hello`, `Subscribe`, `Recover`, `GetState`, `GetMetrics`, `ImportVideos`, `RemoveWallpaper`, `Assign`,
`SetSpanning`, `SetSettings`, `Pause`, `Resume`, `GetLogs`, `Shutdown`.
`SetSpanning`, `SetSettings`, `GetState`, `GetMetrics`, `RendererState`. `Subscribe`. `StateChanged`. 

### Events

`Ready`, `StateChanged`, `MonitorChanged`, `RendererCrashed`, `Metrics`, `Logs`, `Error`.
Protocol v3 push. `StateChanged`, not legacy `State`. `Event::StateChanged`. `RendererCrashed`. `Metrics`. `Logs`. 
`GetState` ไม่ต้อง `Hello`. malformed frame → `Event::Error`, never panic.

## Repository layout

```text
Cargo.toml                 workspace, version 0.1.7, lints, MIT
Cargo.lock
rust-toolchain.toml
agent.md                   detailed guide for other AI agents
README.md                  English
readme-th.md               ภาษาไทย
CHANGELOG.md
PRODUCTION.md
LICENSE
LICENSES/LGPL-2.1.txt
LICENSES/NOTICE-MPV.md
crates/
  agent/                   pure state machine + Win32 shell + tray + keeper IO
  renderer/                WorkerW + libmpv + pause policy + metrics
  keeper/                  watchdog
  gui/                     Tauri 2 + Svelte; WiX MSI; package
  ipc/                     protocol v3 + framed named pipes
  core/                    config + library + cache + logfile + monitor identity
  win/                     shared Win32
  testkit/                 fake child process
docs/architecture.{html,png}
docs/flowchart.{html,png}
docs/superpowers/specs/
docs/superpowers/plans/
tools/                     fetch-mpv, build-installer, smoke, measure, soak, run
assets/                    luna.svg, screenshot, preview video, social preview
review/                    untracked local review; not commit
target/                    build output; ignored
vendor/                    gitignored mpv; vendor/mpv GPL dev; vendor/mpv-lgpl LGPL
```

`.gitignore`; `.superpowers/`; no secrets. user `review/` not touch. 

## ผลการทดสอบ

| ชุดทดสอบ | คำสั่ง | ผล |
|-----------|--------|----|
| Rust ทั้ง workspace | `cargo test --workspace` | **196 ผ่าน**, 0 ไม่ผ่าน |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | ไม่มี warning |
| Build GUI | `npm run build` | ผ่าน |
| เทสต์ GUI | `node --test` ใน `crates/gui/ui/src` | **17 ผ่าน** |
| แคชด้วย ffmpeg จริง | `cargo test -p bim_core --test cache_real -- --ignored` | **2 ผ่าน** (4K → 2560x1600 ใช้ ~15–18 วิ) |
| Real desktop / real mpv | `cargo test --workspace -- --ignored --test-threads=1` | 24 เทสต์ `#[ignore]` รันแยกบนเดสก์ท็อปจริง |

renderer บนเครื่องนี้ วอลเปเปอร์ 4K 30 fps บนจอ 2560x1600 (`cover`, ถอดรหัสด้วย GPU `d3d11va`):

| กำลังเล่น | Working set | Private WS | VRAM | GPU engine |
|-----------|-------------|------------|------|------------|
| ไฟล์ 4K ต้นฉบับ | 583 MB | 542 MB | 433 MB | 24.8% |
| ไฟล์แคชขนาดจอ | 360 MB | 319 MB | 259 MB | ~15% |

การปรับ scaler ใน 0.1.6 บนคลิปเดียวกัน: private WS 709 → 546 MB, VRAM 557 → 430 MB, GPU engine 63.7% → 24.8%.

| process / การรัน | วัดได้ | budget |
|------------------|--------|--------|
| renderer, 30 fps steady (คลิปก่อนหน้า, `renderer.log` `metrics`) | ~214 MB RSS / ~152 MB VRAM | 260 MB RSS / 350 MB VRAM |
| renderer, soak 60 นาที (`soak-result.json`) | 222 → 221 MB RSS, peak 230, โต -1 MB | ไม่โต |
| agent (supervisor) | ~12 MB RSS | |
| keeper (watchdog) | ~3 MB RSS | |
| GUI ตอนปิด | ~0 MB | |

`tools/measure.ps1` วัดใหม่ได้.

## Status

- Phase 0–3 done; `PROTOCOL_VERSION=3`. version `0.1.7`. `apply()` pure-no-I/O with `Instant::now`/`Uuid::new_v4` caveat.
- `cargo test --workspace` + `cargo clippy -D warnings` workflow; GUI `npm run build`; `node --test`. 
- Current project test result in README; `CHANGELOG` 0.1.7. Real-desktop/real-mpv `#[ignore]`, `smoke-*`, `measure`, `soak` run separately.
- RAM measurement from README; not re-measure. **Not verified** transparent real Windows/WebView2, `windowEffects`, `color-mix`, `backdrop-filter`, opaque fallback, multi-renderer no-lost-line, `retention_days`, `theme.json`, raw JSON, `cargo test --ignored` unless run. 
- Current `agent.md` says no claims without evidence. 

## Contributing

ดู [CONTRIBUTING.md](CONTRIBUTING.md) สำหรับ setup, test, กฎโปรเจกต์, packaging, log retention.

1. `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt`; GUI `npm run build`, `node --test`; ignored real-desktop before merging.
2. **No dialogs, no panics on user paths, no memory growth.** measured numbers for media changes.
3. **No error dialogs ever**; log `%LOCALAPPDATA%\BIMWallpaper\logs`.
4. Keep `apply()` pure; I/O only main loop. no I/O in `apply`; report `Instant::now`/`Uuid::new_v4` caveat. 
5. No secrets in commits; `.superpowers/` gitignored; `review/` not committed; don't force push; don't push `review/`. 
6. Version `0.1.7`; `PROTOCOL_VERSION=3`; don't claim verified.
7. Current docs `CHANGELOG`, `PRODUCTION`, `README`, `agent.md`. 

## License

[MIT](LICENSE) © 2026 BIM Nova. libmpv separate library; shipped builds **must** use LGPLv2.1+;
release LGPL + best-effort marker + legal review + licenses + corresponding source; GPL local testing only.
