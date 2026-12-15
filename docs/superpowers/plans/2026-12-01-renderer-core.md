# Renderer Core (Windows) Implementation Plan — Phase 1

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** สร้าง `renderer.exe` ที่เล่นวิดีโอเป็น wallpaper หลังไอคอนได้จริงทุกจอ (รวมโหมด spanning), รอดจาก Explorer restart / GPU device loss / ไฟล์เสีย, และวัด RAM/VRAM ได้ตรงตามงบ ก่อนลงทุนสร้าง agent/GUI

**Architecture:** Rust workspace 4 crates (`core`, `ipc`, `renderer`, `testkit`). `renderer` ถือ WorkerW attachment + D3D11 swapchain + libmpv (hwdec d3d11va) ในโปรเซสของตัวเอง 1 ตัวต่อจอ หรือ 1 ตัวคลุม virtual desktop เมื่อเปิด spanning. มันคุยกับ agent ในอนาคตผ่าน named pipe (ในเฟสนี้: pipe ไว้ทดสอบเท่านั้น, ยังไม่มี GUI). ทุก failure path เขียน log แล้วจบ — ไม่มี dialog, ไม่มี panic ข้าม FFI

**Tech Stack:** Rust 1.100 (MSVC), `windows` crate (Win32/COM/DXGI/D3D11), `libmpv2` (LGPL libmpv-2.dll), `tracing`, `serde`/`toml`, `tempfile` (dev)

**Spec:** `docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md`

## Global Constraints

- Windows 10 1903+ และ Windows 11, target `x86_64-pc-windows-msvc`
- `[profile.release] panic = "abort"` — ห้าม unwind ข้าม FFI
- ห้าม `unwrap()` / `expect()` ในโค้ดที่รันยาว (อนุญาตเฉพาะ startup ที่มี fallback ชัดเจน)
- `cargo clippy --workspace --all-targets -- -D warnings` ต้องสะอาด; ทุก `unsafe` ต้องมี `// SAFETY:` อธิบาย
- เรียก `SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX)` ก่อนทำงานอื่นในทุก binary
- งบต่อจอ: **RSS ≤ 120MB, VRAM ≤ 350MB**; fps cap ค่าเริ่มต้น **30**
- libmpv ต้องเป็น build **LGPLv2.1+** เท่านั้น (ห้ามแจก build ที่เปิด GPL-only codec)
- config เขียนแบบ atomic (temp → flush → replace) เก็บ `.bak` 1 ชุด
- Error ทุกชนิด → log file เท่านั้น ห้ามมี modal dialog
- ความคิดเห็น/log message ภาษาไทยหรืออังกฤษได้ แต่ชื่อ type/function เป็นอังกฤษ

## Review Focus

ภัยที่ spec กล่าวถึงแต่ไม่มี task ไหนเทสต์ตรง ๆ — แต่ละข้อมีเทสต์ผูกไว้ใน task ที่owns โค้ดแล้ว:

1. **พาธไฟล์ภาษาไทย / อีโมจิ / UNC (`\\nas\share\...`) หรือไฟล์ถูกลบระหว่างเล่น** — ต้องเล่นได้หรือขึ้นจอดำ + log ไม่ใช่ panic/ค้าง
2. **Explorer รีสตาร์ท** — wallpaper ต้องกลับมาเองภายใน 5 วิ (หน้าต่างเดิม ไม่ใช่ process ใหม่)
3. **GPU device loss (ไดรเวอร์รีเซ็ต)** — ต้องสร้าง device ใหม่แล้วเล่นต่อ ไม่ค้างจอดำถาวร
4. **Mixed DPI 125%/150% + จอแนวตั้ง** — หน้าต่างต้องคลุมถูก pixel จริง ไม่เบลอ/ไม่ล้น (สำคัญสุดในโหมด spanning)
5. **ไฟล์ 0 ไบต์ / codec แปลก / 4K60** — ต้องไม่ crash, ไม่กินเกินงบ, แจ้งสถานะใน metrics

---

### Task 1: Workspace + guardrails

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `.gitignore`, `README.md`
- Create: `crates/core/Cargo.toml`, `crates/core/src/lib.rs`
- Create: `crates/ipc/Cargo.toml`, `crates/ipc/src/lib.rs`
- Create: `crates/renderer/Cargo.toml`, `crates/renderer/src/main.rs`
- Create: `crates/testkit/Cargo.toml`, `crates/testkit/src/main.rs`

**Interfaces:**
- Produces: workspace ที่ `cargo check --workspace` ผ่าน, profile ตาม Global Constraints, ชื่อ crate: `bim_core`, `bim_ipc`, `bim_renderer` (bin: `renderer`), `bim_testkit` (bin: `testkit`)

- [ ] **Step 1: เริ่ม git repo และกันไฟล์ขยะ**

```powershell
git init
@"
/target
/vendor
*.pdb
*.log
,.bak
"@ | Out-File -Encoding utf8 .gitignore
```

- [ ] **Step 2: เขียน workspace manifest**

`Cargo.toml` (root): `[workspace] resolver = "3"`, members 4 crates, `[workspace.package] edition = "2024"`, `rust-version = "1.85"`, และ `[workspace.dependencies]` ระบุ: `serde` (derive), `serde_json`, `toml`, `thiserror`, `tracing`, `tracing-subscriber`, `tracing-appender`, `uuid` (v4, serde), `parking_lot`, `tempfile` (dev), `windows` (features: `Win32_Foundation`, `Win32_UI_WindowsAndMessaging`, `Win32_UI_Shell`, `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`, `Win32_Graphics_Direct3D11`, `Win32_Graphics_Gdi`, `Win32_System_Com`, `Win32_System_LibraryLoader`, `Win32_System_Threading`, `Win32_System_ProcessStatus`, `Win32_System_Console`, `Win32_System_SystemInformation`, `Win32_System_Power`, `Win32_System_RemoteDesktop`), `libmpv2`, `anyhow` — เวอร์ชันให้ `cargo add` เลือกล่าสุด แล้ว commit `Cargo.lock` ไว้

Profile:
```toml
[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
```

- [ ] **Step 3: สร้าง crate เปล่า 4 ตัว**

`crates/renderer/src/main.rs` ต้องขึ้นต้นด้วย:
```rust
fn main() {
    bim_renderer::suppress_windows_error_dialogs();
    // ...
}
```
และ `crates/renderer/src/lib.rs` มี:
```rust
pub fn suppress_windows_error_dialogs() {
    unsafe { windows::Win32::UI::WindowsAndMessaging::SetErrorMode(0x0001 | 0x0002 | 0x8000) };
}
```

- [ ] **Step 4: ตรวจว่า build ผ่านและ clippy สะอาด**

Run: `cargo check --workspace` → Expected: `Finished`
Run: `cargo clippy --workspace --all-targets -- -D warnings` → Expected: ไม่มี warning

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "chore: workspace scaffold for renderer core"
```

---

### Task 2: `core` — types, Fit mapping, EDID monitor identity

**Files:**
- Create: `crates/core/src/lib.rs`, `crates/core/src/types.rs`, `crates/core/src/monitor.rs`, `crates/core/src/fit.rs`
- Test: inline `#[cfg(test)] mod tests` ในแต่ละไฟล์

**Interfaces:**
- Consumes: workspace deps
- Produces (ใช้โดย Task 3, 7, 8, 9):
```rust
pub struct EdidId { pub manufacturer: u16, pub product: u16, pub serial: u32 }
pub fn parse_edid(bytes: &[u8]) -> Option<EdidId>;

pub struct MonitorKey { pub edid: Option<EdidId>, pub device_id: Option<String>, pub device_name: String, pub adapter_luid: u64 }
impl MonitorKey { pub fn matches(&self, other: &MonitorKey) -> bool }  // edid ก่อน, แล้ว device_id, แล้ว device_name

pub enum Fit { Cover, Contain, Stretch, Original }
impl Fit { pub fn mpv_args(self) -> Vec<(&'static str, &'static str)> }

pub struct Settings { pub start_with_windows: bool, pub language: Language, pub fps_cap: FpsCap,
    pub pause_on_battery: bool, pub pause_on_fullscreen: bool, pub pause_on_lock: bool,
    pub keep_agent_alive: bool, pub spanning: bool, pub spanning_wallpaper: Option<Uuid>, pub fit: Fit }
impl Default for Settings;  // fps_cap = FpsCap::Fps30, spanning = false, fit = Fit::Cover

pub struct Wallpaper { pub id: Uuid, pub path: PathBuf, pub title: String,
    pub duration_ms: Option<u64>, pub thumb: PathBuf, pub import_hash: String,
    pub crash_count: u32, pub blacklisted: bool, pub missing: bool }
```

- [ ] **Step 1: เขียนเทสต์ EDID + Fit ก่อน**

`monitor.rs` test:
```rust
#[test]
fn parses_manufacturer_product_serial_from_edid() {
    // 128-byte EDID ของจอ Dell fixture (vendor "DEL", product 0x41B2, serial 0x0A1B2C3D)
    let id = parse_edid(&EDID_DEL_1080P).expect("edid");
    assert_eq!(id.manufacturer, 0x10AC);
    assert_eq!(id.product, 0x41B2);
    assert_eq!(id.serial, 0x0A1B2C3D);
}
#[test]
fn rejects_short_or_wrong_header() { assert!(parse_edid(&[0u8; 64]).is_none()); }
```
`fit.rs` test:
```rust
#[test]
fn fit_maps_to_mpv_flags() {
    assert_eq!(Fit::Cover.mpv_args(), vec![("panscan", "1.0")]);
    assert_eq!(Fit::Contain.mpv_args(), vec![("panscan", "0")]);
    assert_eq!(Fit::Stretch.mpv_args(), vec![("keepaspect", "no")]);
    assert_eq!(Fit::Original.mpv_args(), vec![("video-unscaled", "downscale-big")]);
}
#[test]
fn settings_roundtrip_toml_keeps_spanning_false_by_default() {
    let s: Settings = toml::from_str("").unwrap();
    assert!(!s.spanning);
    assert_eq!(s.fps_cap, FpsCap::Fps30);
}
```

- [ ] **Step 2: Run test ให้เห็นว่า fail**

Run: `cargo test -p bim_core` → Expected: FAIL (unresolved `parse_edid`)

- [ ] **Step 3: Implement ตาม signature ด้านบน**

EDID: header `00 FF FF FF FF FF FF 00` ที่ byte 0..8; manufacturer ที่ byte 8..10 (big-endian, 5 bits ต่อตัวอักษร); product ที่ 10..12 (LE u16); serial ที่ 12..16 (LE u32) ถ้าไม่ใช่ 0 ไม่งั้นอ่าน descriptor 0xFF string
`MonitorKey::matches`: ถ้าทั้งคู่มี edid → เทียบ edid; ถ้ามีข้างเดียวหรือไม่ตรง → เทียบ `device_id`; สุดท้ายเทียบ `device_name`
`Settings` ใช้ `#[serde(default)]` ทุกฟิลด์ เพื่อให้ config เก่าโหลดได้

- [ ] **Step 4: Run test ให้ผ่าน**

Run: `cargo test -p bim_core` → Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add crates/core && git commit -m "feat(core): monitor identity, fit mapping, settings types"
```

---

### Task 3: `core` — config store แบบ atomic

**Files:**
- Create: `crates/core/src/config_store.rs`
- Modify: `crates/core/src/lib.rs` (pub use)

**Interfaces:**
- Produces (ใช้โดย Task 9 และ agent ในอนาคต):
```rust
pub struct AppConfig { pub schema: u32, pub settings: Settings, pub library: Vec<Wallpaper>, pub assignments: Vec<Assignment>, pub spanning: SpanSettings }
pub struct Assignment { pub monitor: MonitorKey, pub wallpaper: Option<Uuid> }
pub struct SpanSettings { pub wallpaper: Option<Uuid> }

pub enum LoadOutcome { Loaded(AppConfig), Recovered(AppConfig, LoadProblem), Defaulted(AppConfig, LoadProblem) }
pub struct LoadProblem { pub detail: String }

pub struct ConfigStore { /* dir */ }
impl ConfigStore {
    pub fn new(dir: PathBuf) -> Self;
    pub fn load(&self) -> LoadOutcome;                 // ไม่เคย panic/ไม่เคย error — ตกลงเป็น default
    pub fn save(&self, cfg: &AppConfig) -> std::io::Result<()>;
}
```

- [ ] **Step 1: เขียนเทสต์ (ใช้ `tempfile::TempDir`)**

```rust
#[test]
fn save_then_load_roundtrips() { /* save, load, assert_eq!(settings.fps_cap) */ }

#[test]
fn corrupt_config_recovers_from_bak() {
    // save valid, save again (สร้าง .bak), เขียนขยะทับ config.toml, load -> Recovered
}

#[test]
fn both_files_corrupt_defaults_without_panic() { /* -> Defaulted, ไม่ panic */ }

#[test]
fn save_is_atomic_never_leaves_partial_file() {
    // save 10 รอบติดกัน แล้วอ่าน file — ต้อง deserialize ได้ทุกรอบ
}
```

- [ ] **Step 2: Run → FAIL** `cargo test -p bim_core config_store`

- [ ] **Step 3: Implement**

เขียน `config.toml.tmp` → `File::sync_all()` → `std::fs::rename` ทับ (ถ้ามีอยู่ให้ `ReplaceFileW` หรือ rename สำรอง `.bak` ก่อน) → เก็บ `.bak` 1 ชุด. `load` ไล่: main → `.bak` → default พร้อม `LoadProblem`

- [ ] **Step 4: Run → PASS** `cargo test -p bim_core`

- [ ] **Step 5: Commit**

```bash
git add crates/core && git commit -m "feat(core): atomic config store with .bak recovery"
```

---

### Task 4: `ipc` — framing + named pipe

**Files:**
- Create: `crates/ipc/src/lib.rs`, `frame.rs`, `pipe.rs`, `messages.rs`
- Test: inline + `crates/ipc/tests/pipe_roundtrip.rs`

**Interfaces:**
- Produces:
```rust
pub const MAX_FRAME: usize = 1 << 20;
pub fn write_frame<W: Write>(w: &mut W, payload: &[u8]) -> io::Result<()>;   // u32 LE length + payload
pub fn read_frame<R: Read>(r: &mut R) -> io::Result<Vec<u8>>;                // > MAX_FRAME => io::ErrorKind::InvalidData

pub struct PipeServer; pub struct PipeClient;
impl PipeServer { pub fn bind(name: &str) -> io::Result<Self>; pub fn accept(&self, timeout: Duration) -> io::Result<PipeConn>; }
impl PipeClient { pub fn connect(name: &str, timeout: Duration) -> io::Result<Self>; }
pub struct PipeConn { /* read+write, set_read_timeout */ }

#[derive(Serialize, Deserialize)] pub enum Request { Hello { pid: u32 }, GetState, GetMetrics, Shutdown }
#[derive(Serialize, Deserialize)] pub enum Event { Ready, Metrics(MetricsSnapshot), Error { detail: String } }
pub struct MetricsSnapshot { pub rss_bytes: u64, pub vram_bytes: u64, pub fps: f32, pub uptime_secs: u64 }
```

- [ ] **Step 1: เขียนเทสต์**

```rust
#[test] fn frame_roundtrip() { /* write 3 frames, read 3 frames, compare */ }
#[test] fn frame_over_max_is_invalid_data() { /* header บอก 2MB -> Err InvalidData */ }
#[test] fn truncated_frame_is_unexpected_eof() { /* header 16 bytes แต่มีแค่ 4 */ }
```
`tests/pipe_roundtrip.rs` (Windows integration):
```rust
#[test] fn client_and_server_exchange_frames() { /* bind, spawn accept thread, connect, send Hello, read Event */ }
#[test] fn accept_times_out_without_client() { /* 100ms -> Err WouldBlock */ }
```

- [ ] **Step 2: Run → FAIL**
- [ ] **Step 3: Implement ด้วย `CreateNamedPipeW` / `ConnectNamedPipe` + `OVERLAPPED` (timeout)**
- [ ] **Step 4: Run → PASS** `cargo test -p bim_ipc`
- [ ] **Step 5: Commit** `feat(ipc): length-prefixed frames over named pipe`

---

### Task 5: `renderer` — WorkerW attach + fallback + re-attach

**Files:**
- Create: `crates/renderer/src/desktop.rs`, `crates/renderer/src/window.rs`
- Test: `crates/renderer/tests/desktop_attach.rs` (ทั้งไฟล์ `#[ignore]` — ต้องมี interactive desktop)

**Interfaces:**
- Produces (ใช้โดย Task 6, 7, 9):
```rust
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
pub enum AttachOutcome { Parented(HWND), BottomMost, Failed(String) }
pub fn find_workerw(timeout: Duration) -> Option<HWND>;   // ส่ง 0x052C ให้ Progman ก่อน แล้ว enumerate
pub fn attach(hwnd: HWND, timeout: Duration) -> AttachOutcome;
pub fn attach_state(hwnd: HWND) -> AttachState;           // Attached | Lost
pub fn reattach(hwnd: HWND, timeout: Duration) -> AttachOutcome;
pub fn create_wallpaper_window(rect: Rect) -> Result<HWND>; // WS_POPUP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
```

- [ ] **Step 1: เขียน тест integration**

```rust
#[test] #[ignore]
fn attaches_under_workerw() {
    let hwnd = create_wallpaper_window(Rect { x: 0, y: 0, w: 1920, h: 1080 }).unwrap();
    let out = attach(hwnd, Duration::from_secs(2));
    assert!(matches!(out, AttachOutcome::Parented(_)), "got {out:?}");
    assert_eq!(attach_state(hwnd), AttachState::Attached);
}

#[test] #[ignore]
fn window_survives_explorer_restart() {
    // attach, ฆ่า explorer.exe ด้วย taskkill /f /im explorer.exe
    // รอ 5 วิ (ให้ Windows ปลุก explorer กลับมาเองไม่ได้ -> เปิดใหม่ด้วย std::process::Command)
    // assert reattach() -> Parented และ attach_state == Attached ภายใน 5 วิ
}
```

- [ ] **Step 2: Run → FAIL** `cargo test -p bim_renderer --test desktop_attach -- --ignored`
- [ ] **Step 3: Implement**

`find_workerw`: `FindWindowW("Progman")` → `SendMessageTimeoutW(progman, 0x052C, 0, 0, ...)` → enumerate top-level windows หา `WorkerW` ที่ `FindWindowExW(workerw, None, "SHELLDLL_DefView", None)` เป็น NULL (คือตัวที่อยู่หลัง) — วนทั้ง sibling chain
Fallback: ถ้าไม่เจอใน `timeout` → `SetParent(hwnd, None)` + `SetWindowPos(HWND_BOTTOM)` + `SetWindowLongW(GWL_EXSTYLE, WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)` → `AttachOutcome::BottomMost`
`attach_state`: `IsWindow(parent)` + `GetClassNameW(parent) != "WorkerW"` (สำหรับ fallback ใช้ `IsWindow` + ไม่มีหน้าต่างอื่นคลุม)

- [ ] **Step 4: Run → PASS** (ต้องเห็น wallpaper window อยู่หลังไอคอนจริงบนเครื่อง dev)
- [ ] **Step 5: Commit** `feat(renderer): WorkerW attach with bottom-most fallback and re-attach`

---

### Task 6: `renderer` — D3D11 window + present loop + device-loss recovery

**Files:**
- Create: `crates/renderer/src/gpu.rs`
- Test: `crates/renderer/tests/present.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
```rust
pub struct GpuPresenter { /* device, context, swapchain, hwnd */ }
impl GpuPresenter {
    pub fn new(hwnd: HWND, w: u32, h: u32) -> Result<Self>;
    pub fn present(&mut self) -> PresentStatus;      // Ok | DeviceLost | Fatal(String)
    pub fn reset(&mut self) -> Result<()>;           // ทิ้ง device/swapchain สร้างใหม่
    pub fn vram_usage_bytes(&self) -> u64;           // IDXGIAdapter3::QueryVideoMemoryInfo(LOCAL)
}
```

- [ ] **Step 1: เขียนเทสต์**

```rust
#[test] #[ignore]
fn presents_600_frames_without_device_loss() { /* loop 600, assert PresentStatus::Ok ทุกเฟรม */ }

#[test] #[ignore]
fn recovers_from_simulated_device_loss() {
    // cargo feature "simulate-device-loss": present() คืน DeviceLost หนึ่งครั้ง
    // assert reset() สำเร็จ และ present() กลับเป็น Ok
}
```

- [ ] **Step 2: Run → FAIL**
- [ ] **Step 3: Implement**

`D3D11CreateDevice` (BGRA support, feature level 11_0), `IDXGIFactory2::CreateSwapChainForHwnd` แบบ flip-sequential, `SetMaximumFrameLatency(1)`, `ResizeBuffers` เมื่อ rect เปลี่ยน
`present()`: ถ้า `DXGI_ERROR_DEVICE_REMOVED/RESET` → คืน `DeviceLost` (ห้าม panic)

- [ ] **Step 4: Run → PASS** (วัด VRAM ที่ว่างเปล่า ต้อง < 10MB)
- [ ] **Step 5: Commit** `feat(renderer): D3D11 flip swapchain with device-loss handling`

---

### Task 7: `renderer` — libmpv embed + error paths

**Files:**
- Create: `tools/fetch-mpv.ps1` (ดาวน์โหลด libmpv LGPL build → `vendor/mpv/`, ตรวจ SHA256, แตกไฟล์)
- Create: `crates/renderer/src/player.rs`
- Test: `crates/renderer/tests/mpv_playback.rs` (`#[ignore]`), fixture สร้างด้วย ffmpeg ใน `#[ctor]`-style setup fn

**Interfaces:**
- Produces:
```rust
pub struct PlayerConfig { pub fps_cap: u8, pub fit: Fit, pub muted: bool }
pub struct Player;
impl Player {
    pub fn new(hwnd: HWND, file: &Path, cfg: PlayerConfig) -> Result<Self>;
    pub fn poll(&mut self) -> Vec<PlayerEvent>;   // Loaded | Ended(EndReason) | Warning(String)
    pub fn hwdec(&self) -> Option<String>;        // property "hwdec-current"
    pub fn fps(&self) -> Option<f64>;             // "estimated-vf-fps"
    pub fn position(&self) -> f64;
    pub fn set_pause(&mut self, paused: bool);
    pub fn seek(&mut self, secs: f64);
    pub fn stop(&mut self);
}
pub enum EndReason { Eof, Error(String), Stopped }
```

- [ ] **Step 1: สร้างไฟล์ทดสอบ 3 แบบด้วย ffmpeg**

```powershell
ffmpeg -y -f lavfi -i testsrc2=size=1920x1080:rate=30 -t 6 -c:v libx264 -pix_fmt yuv420p "$env:TEMP\bim_test_1080p.mp4"
ffmpeg -y -f lavfi -i testsrc2=size=3840x2160:rate=60 -t 4 -c:v libx264 -pix_fmt yuv420p "$env:TEMP\bim_test_4k60.mp4"
New-Item -ItemType File "$env:TEMP\bim_test_broken.mp4"
```

- [ ] **Step 2: เขียนเทสต์**

```rust
#[test] #[ignore]
fn uses_hardware_decoding() {
    // new(hwnd, 1080p, fps_cap 30) -> poll จนได้ Loaded -> assert hwdec() == Some("d3d11va")
    // assert fps() >= 25.0
}
#[test] #[ignore]
fn loops_forever() { /* รอ >6 วิ (ไฟล์ 6 วิ) -> ยังไม่ Ended */ }
#[test] #[ignore]
fn broken_file_reports_error_without_panic() {
    // new(broken) -> ภายใน 5 วิ ต้องได้ Ended(Error(_)) และ process ยังอยู่
}
#[test] #[ignore]
fn thai_and_unc_paths_load() {
    // copy ไฟล์ไป "$env:TEMP\ทดสอบวอลเปเปอร์\วิดีโอ ไทย.mp4" -> Loaded
}
```

- [ ] **Step 3: Run → FAIL**
- [ ] **Step 4: Implement**

`mpv_create` → `mpv_set_option_string("wid", hwnd as i64)` , `vo=gpu-next`, `gpu-api=d3d11`, `hwdec=d3d11va`, `loop-file=inf`, `mute=yes`, `no-osc`, `no-input-default-bindings`, `keep-open=no`, `video-sync=display-resample` (ปิด), `vf=fps=<cap>` เมื่อ cap < source
Subscribe `mpv_event_end_file` + property `hwdec-current`/`estimated-vf-fps`
`Player::drop` ต้อง `mpv_terminate_destroy` เสมอ (กัน thread ค้าง)
**ห้าม** เรียก `unwrap` บนผล `mpv_*` — แปลงเป็น `Warning(String)` ลง log

- [ ] **Step 5: Run → PASS** `cargo test -p bim_renderer --test mpv_playback -- --ignored`
- [ ] **Step 6: Commit** `feat(renderer): libmpv embed with hwdec, loop, and error reporting`

---

### Task 8: `renderer` — pause policy, spanning rect, monitor hotplug

**Files:**
- Create: `crates/renderer/src/policy.rs`, `crates/renderer/src/monitors.rs`
- Test: inline unit tests + `crates/renderer/tests/spanning.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
```rust
pub struct SystemSnapshot { pub notification_state: u32, pub ac_online: bool, pub locked: bool, pub session_connected: bool }
pub enum PauseReason { Fullscreen, Battery, Locked, SessionDisconnected }
pub enum PauseAction { None, PauseKeepFrame, Teardown, Resume }
pub fn decide(prev: &[PauseReason], snap: &SystemSnapshot) -> (Vec<PauseReason>, PauseAction);

pub struct MonitorRect { pub key: MonitorKey, pub rect: Rect, pub dpi: u32 }
pub fn virtual_rect(ms: &[MonitorRect]) -> Rect;   // รองรับพิกัดติดลบ
pub struct MonitorWatcher;  // อ่าน topology ปัจจุบัน + WM_DISPLAYCHANGE/WM_DPICHANGED
impl MonitorWatcher { pub fn snapshot(&self) -> Vec<MonitorRect>; }
```

- [ ] **Step 1: เขียนเทสต์ pure**

```rust
#[test] fn battery_tears_down_fullscreen_keeps_frame() {
    let (reasons, act) = decide(&[], &SystemSnapshot { notification_state: 0, ac_online: false, locked: false, session_connected: true });
    assert_eq!(reasons, vec![PauseReason::Battery]);
    assert_eq!(act, PauseAction::Teardown);
    let (_, act2) = decide(&[], &SystemSnapshot { notification_state: QUNS_RUNNING_D3D_FULL_SCREEN, ac_online: true, locked: false, session_connected: true });
    assert_eq!(act2, PauseAction::PauseKeepFrame);
}
#[test] fn resume_when_all_reasons_clear() { /* prev=[Battery] + snap ac_online=true -> Resume */ }
#[test] fn virtual_rect_handles_negative_origin_and_portrait() {    let ms = vec![
        MonitorRect { key: k("\\\\.\\DISPLAY2"), rect: Rect { x: -1080, y: 0, w: 1080, h: 1920 }, dpi: 120 },
        MonitorRect { key: k("\\\\.\\DISPLAY1"), rect: Rect { x: 0, y: 0, w: 2560, h: 1440 }, dpi: 144 },
    ];
    assert_eq!(virtual_rect(&ms), Rect { x: -1080, y: 0, w: 3640, h: 1920 });
}
#[test] #[ignore]
fn window_rect_equals_virtual_rect_in_physical_pixels_at_150_percent() {
    // ตั้งจอ 150% DPI -> สร้าง wallpaper window ด้วย virtual_rect() -> GetWindowRect ต้องเท่ากันเป๊ะ (physical)
    // (พิสูจน์ว่า per-monitor DPI awareness V2 ทำงาน ไม่ถูก Windows scale ทับ)
}
```

- [ ] **Step 2: Run → FAIL**
- [ ] **Step 3: Implement**

`SHQueryUserNotificationState()` → ถ้า `QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE` = Fullscreen; ถ้า `QUNS_BUSY` ไม่นับ
`GetSystemPowerStatus()` → `ac_online`
`WTSRegisterSessionNotification` + `WM_WTSSESSION_CHANGE` → locked/disconnected
`EnumDisplayMonitors` + `GetDpiForMonitor` + EDID จาก registry (`HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\*\*\Device Parameters\EDID`) → `MonitorRect`
ในโหมด spanning: `virtual_rect` เป็นขนาดหน้าต่าง (per-monitor DPI awareness V2)

- [ ] **Step 4: Run → PASS**
- [ ] **Step 5: Commit** `feat(renderer): pause policy, monitor topology, spanning rect`

---

### Task 9: `renderer` CLI + metrics + live pipe + gate report

**Files:**
- Create: `crates/renderer/src/cli.rs`, `crates/renderer/src/metrics.rs`, `crates/renderer/src/app.rs`
- Modify: `crates/renderer/src/main.rs`
- Create: `tools/measure.ps1` (รัน 60 นาที เก็บ CSV + เขียนรายงาน)
- Create: `docs/superpowers/spike/2026-12-01-renderer-measurements.md` (ผลวัดจริง)

**Interfaces:**
- Produces:
```rust
pub struct Args {
    pub pipe: String,            // ชื่อ pipe ที่ agent จะต่อ
    pub file_per_monitor: Vec<(String, PathBuf)>,  // "\\\\.\\DISPLAY1=C:\v\a.mp4"
    pub spanning: Option<PathBuf>,
    pub fps_cap: u8,             // default 30
    pub fit: Fit,                // default Cover
    pub duration_secs: Option<u64>, // สำหรับเทสต์
    #[cfg(feature = "simulate-device-loss")]
    pub simulate_device_loss: bool,
}
pub fn run(args: Args) -> ExitCode;   // 0 ปกติ, 2 usage ผิด, 3 ไม่มีจอ
```
`MetricsSnapshot` ส่งออกทาง pipe ทุก 30 วิ (ใช้ type จาก `bim_ipc`)

- [ ] **Step 1: เขียนเทสต์ end-to-end**

```rust
#[test] #[ignore]
fn runs_60s_within_memory_budget_and_reports_metrics() {
    // spawn renderer.exe --pipe bim-test-metrics --file DISPLAY1=<1080p> --duration 60
    // รอ Event::Ready -> อ่าน Metrics 2 ครั้ง -> assert rss_bytes < 120*1_000_000
    //   assert vram_bytes < 350*1_000_000, fps >= 25
    // assert exit code 0
}
#[test] #[ignore]
fn spanning_covers_virtual_desktop() {
    // --spanning <file> --duration 10 -> GetWindowRect ของ window == virtual_rect
}
#[test] #[ignore]
fn survives_explorer_restart_and_device_loss_flag() {
    // รัน --simulate-device-loss -> metrics ยังไหลต่อ และ fps กลับมา > 20 ภายใน 10 วิ
}
```

- [ ] **Step 2: Run → FAIL**
- [ ] **Step 3: Implement**

main: `suppress_windows_error_dialogs()` → init `tracing` ลง `%APPDATA%\BIMWallpaper\logs\renderer-YYYYMMDD.log` (rolling daily, 7 วัน) → parse args (ผิด = เขียน stderr + exit 2 ไม่มี dialog) → ต่อ pipe แจ้ง `Ready` → วน event loop: policy update, poll mpv, present, metrics timer
metrics: `GetProcessMemoryInfo(WorkingSetSize)` + `GpuPresenter::vram_usage_bytes()`

- [ ] **Step 4: รันวัดจริง 60 นาที**

Run: `pwsh tools/measure.ps1 -Minutes 60 -Out docs/superpowers/spike/metrics.csv`
Expected: ไม่มี renderer ตาย, RSS ช่วงท้ายไม่โตเกิน 5% จากชั่วโมงแรก

- [ ] **Step 5: เขียนรายงานผลวัด (ตัวเลขจริง ไม่ใช่การคาดเดา)**

`docs/superpowers/spike/2026-12-01-renderer-measurements.md` ต้องมี: ค่า RSS/VRAM ต่อจอ (1080p30, 4K30, 4K60), CPU%, hwdec ที่ใช้จริง, ผล Explorer restart, ผล device-loss simulation
**Gate:** ถ้า RSS > 120MB หรือ VRAM > 350MB → หยุด และกลับไปทบทวนดีไซน์กับผู้ใช้ (ห้ามลดสเปกเงียบ ๆ)

- [ ] **Step 6: Commit** `feat(renderer): CLI, metrics, pipe reporting, measurement report`

---

## หลัง Phase 1 (แผนถัดไป)

Phase 1 จบเมื่อ `renderer.exe` ผ่าน gate ที่วัดได้จริง แผนถัดไปแยกเป็น:
- **Phase 2 `agent`** — tray, supervisor, backoff/blacklist, Job Object, keeper restarter, reassign ตาม topology, config/library
- **Phase 3 `gui`** — Tauri 2 (Home/Library/Settings/Diagnostics), วัดงบ 200MB
- **Phase 4 hardening** — soak 72 ชม., chaos suite, installer, uninstall สะอาด
