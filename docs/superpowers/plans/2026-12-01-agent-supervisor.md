# Agent & Supervisor (Phase 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** สร้าง `agent.exe` ที่ถือ tray icon, config, library, supervisor และ IPC server ให้ GUI (Phase 3) ต่อได้ พร้อม `keeper.exe` ที่ปลุก agent กลับมาเมื่อตาย — โดยผู้ใช้ไม่เห็น dialog error แม้แต่ครั้งเดียว

**Architecture:** agent เป็นโปรเซสเดียวที่ถือ state (single-threaded state machine ใน main loop) รับคำสั่งจาก GUI ผ่าน named pipe และจาก tray ผ่าน Win32 message pump; ทุกคำสั่งไหลเข้า `Command` channel แล้วถูกแปลงเป็น `Vec<Action>` (spawn/kill/persist) ด้วยฟังก์ชัน pure ที่เทสต์ได้ renderer ถูก spawn ใต้ Job Object แบบ kill-on-close

**Tech Stack:** Rust 2024, `windows` crate (Win32: tray, job object, registry, named events), `bim_ipc` (named pipe + JSON framing), `blake3` (import hash), `ffmpeg.exe` (thumbnail/duration)

**Spec:** `docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md` (§5.1 process model, §5.2 IPC, §5.4 crash policy, §6 data model)

## Global Constraints

- `panic = "abort"` + panic hook เขียน log ก่อนตาย; ทุกโปรเซสเรียก `SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX|SEM_NOOPENFILEERRORBOX)` เป็นอย่างแรก
- ห้าม `unwrap()` / `expect()` ในโค้ดที่รันยาว (อนุญาตเฉพาะ startup ที่มี fallback ชัดเจน)
- clippy `-D warnings`; ทุก `unsafe` มี SAFETY comment
- ไม่มี dialog/MessageBox ใด ๆ ในทุกเส้นทาง error — ผิดพลาด = log + สถานะใน GUI
- renderer ตาย → backoff 1s, 2s, 5s, 10s, 30s; ไม่เกิน 5 ครั้งใน 10 นาที; ไฟล์เดิมพัง 3 ครั้ง → blacklist
- agent ตาย → keeper ปลุกภายใน ~1 วิ แต่สัญญา "กลับมาเล่นใน 15 วิ" คือเกณฑ์ผ่าน
- config: `%APPDATA%\BIMWallpaper\config.toml` (+ `.bak`), atomic write ผ่าน `bim_core::config_store`
- งบทรัพยากร: renderer RSS ≤ 260MB, VRAM ≤ 350MB (วัดแล้ว 225/155); agent ≤ 30MB RSS
- โหมดหลายจอเริ่มต้น = renderer เดียวครอบ virtual desktop (spanning-first); โหมดแยกจอเป็น opt-in
- ชื่อ pipe ของ agent: `\\.\pipe\bim-wallpaper-<session_id>`; ของ renderer: `\\.\pipe\bim-renderer-<instance_id>`
- named event สำหรับ pause: `Local\bim-pause-<instance_id>`

## Review Focus

1. **Explorer รีสตาร์ทระหว่าง agent ทำงาน** — renderer ที่ยังมีชีวิตต้อง re-attach เอง ไม่ทำให้ agent เข้าใจว่า "ตาย" แล้ว spawn ซ้ำ (ผีซ้อนผี)
2. **renderer ออกด้วย exit code 0** (จอถูกปิด/ผู้ใช้สั่งหยุด) — ต้องไม่ถูกนับเป็น crash ไม่เข้า backoff ไม่ blacklist
3. **จอสองตัวรุ่นเดียวกัน (EDID ซ้ำ)** — assignment ต้องไม่สลับกันเองและต้องไม่ทำให้ assignment หาย
4. **agent ตายขณะ GUI ต่ออยู่** — GUI ต้องต่อใหม่ได้เองโดยไม่ขึ้น dialog และ state ต้องกลับมาเหมือนเดิม
5. **config ถูกแก้มือจนพังกลางคัน** — agent ต้องเดินต่อด้วย default + log + ป้ายใน GUI ไม่ crash

---

### Task 1: `testkit` โหมดปลอมตัวเป็น renderer

**Files:**
- Modify: `crates/testkit/src/main.rs`
- Test: `crates/testkit/tests/fake_child.rs`

**Interfaces:**
- Produces: `testkit sleep <ms> [--exit <code>] [--crash]` — นอนแล้วจบ; `--crash` = abort; `testkit hang` = นอนไม่จบจนถูก kill

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
// crates/testkit/tests/fake_child.rs
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn sleep_exits_with_requested_code() {
    let started = Instant::now();
    let status = Command::new(env!("CARGO_BIN_EXE_testkit"))
        .args(["sleep", "200", "--exit", "7"])
        .status()
        .expect("run testkit");
    assert_eq!(status.code(), Some(7));
    assert!(started.elapsed() >= Duration::from_millis(150));
}

#[test]
fn hang_does_not_exit_by_itself() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_testkit"))
        .arg("hang")
        .spawn()
        .expect("spawn testkit");
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().expect("try_wait").is_none(), "hang must still run");
    let _ = child.kill();
    let _ = child.wait();
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_testkit --test fake_child`
Expected: FAIL — `sleep` ถูกพิมพ์ออกมาเฉย ๆ แล้ว exit 0 (test ที่คาด 7 ไม่ผ่าน)

- [ ] **Step 3: implement ใน `crates/testkit/src/main.rs`**

`fn main()` อ่าน `std::env::args().skip(1)`:
`sleep <ms> [--exit N] [--crash]` → `thread::sleep(Duration::from_millis(ms))`; ถ้า `--crash` ให้ `std::process::abort()`; แล้ว `std::process::exit(code)` (default 0).
`hang` → loop `thread::sleep(Duration::from_secs(1))`.
ไม่มี arg หรือ arg แปลก → พิมพ์ usage ลง stderr แล้ว exit 2

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_testkit`
Expected: PASS 2 tests

- [ ] **Step 5: commit**

```bash
git add crates/testkit
git commit -m "test(testkit): fake renderer modes for supervisor tests"
```

---

### Task 2: Monitor identity จาก EDID registry

**Files:**
- Modify: `crates/core/src/monitor.rs` (เพิ่มฟังก์ชัน parse registry blob)
- Modify: `crates/renderer/src/monitors.rs:snapshot` (เติม edid + device_id จาก `EnumDisplayDevicesW`)
- Test: `crates/core/src/monitor.rs` (unit), `crates/renderer/tests/monitor_identity.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
  - `pub fn edid_from_registry_blob(bytes: &[u8]) -> Option<EdidId>` — รับ blob จาก value `EDID` (REG_BINARY) ซึ่งมี header `00 FF FF FF FF FF FF 00` เริ่มที่ offset 0
  - `MonitorKey` ยังคงรูปเดิม: `{ edid: Option<EdidId>, device_id: Option<String>, device_name: String, adapter_luid: u64 }`
- Consumes: `parse_edid` (มีแล้วจาก Phase 1)

- [ ] **Step 1: เขียนเทสต์ unit ที่ยังไม่ผ่าน**

```rust
#[test]
fn registry_blob_with_prefix_garbage_is_parsed() {
    // ของจริงบางไดรเวอร์มี byte ขยะ 4 ไบต์ก่อน header
    let mut blob = vec![0xDE, 0xAD, 0xBE, 0xEF];
    blob.extend_from_slice(&EDID_DEL_1080P);
    let id = edid_from_registry_blob(&blob).expect("must find header at offset 4");
    assert_eq!(id.manufacturer, 0x10AC);
    assert_eq!(id.product, 0x41B2);
    assert_eq!(id.serial, 0x0A1B2C3D);
}

#[test]
fn registry_blob_without_header_is_none() {
    assert!(edid_from_registry_blob(&[0u8; 200]).is_none());
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_core edid_from_registry_blob -- --nocapture`
Expected: FAIL — `cannot find function edid_from_registry_blob`

- [ ] **Step 3: implement**

`edid_from_registry_blob`: หา index ของ header 8 ไบต์แรกที่ตรง (`windows(8).position(...)`) แล้วเรียก `parse_edid(&bytes[idx..])`; คืน `None` ถ้าไม่พบหรือข้อมูลไม่พอ

จากนั้นใน `crates/renderer/src/monitors.rs` เพิ่ม `fn monitor_edid(device_name: &str) -> (Option<EdidId>, Option<String>)`:
อ่าน `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY\<id>\<instance>\Device Parameters\EDID` โดย `<id>`/`<instance>` มาจาก `EnumDisplayDevicesW(device_name, 0, &mut dd, 0)` → `dd.DeviceID` (รูปแบบ `MONITOR\DEL41B2\{guid}\0001`); เปิด key ด้วย `RegOpenKeyExW` + อ่านด้วย `RegQueryValueExW`
`snapshot()` เติม `key.edid` และ `key.device_id` จากฟังก์ชันนี้; ถ้าอ่านไม่ได้ให้ปล่อย `None` (ห้าม panic)

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_core` แล้ว `cargo test -p bim_renderer --test monitor_identity -- --ignored`
Expected: unit PASS 2 ตัว; integration PASS และ log แสดงจอจริง ≥ 1 ตัวพร้อม edid หรือ device_id อย่างน้อยหนึ่งอย่าง

- [ ] **Step 5: commit**

```bash
git add crates/core crates/renderer
git commit -m "feat(core): stable monitor identity from EDID registry"
```

---

### Task 3: Library + import (hash, thumbnail, duration)

**Files:**
- Create: `crates/core/src/library.rs`
- Create: `crates/core/src/logfile.rs`
- Modify: `crates/core/src/lib.rs` (เพิ่ม `pub mod library; pub mod logfile;`)
- Modify: `crates/core/Cargo.toml` (เพิ่ม `blake3`)
- Test: `crates/core/src/library.rs` (unit + logfile unit) + `crates/core/tests/import_real_file.rs`

**Interfaces:**
- Produces (ทำงานบน `Vec<Wallpaper>` ตรง ๆ เพื่อไม่ต้องเปลี่ยนชนิด `AppConfig.library` ที่มีอยู่แล้ว):
  - `pub fn insert(wallpapers: &mut Vec<Wallpaper>, w: Wallpaper) -> bool` — `false` ถ้า `import_hash` ซ้ำ
  - `pub fn remove(wallpapers: &mut Vec<Wallpaper>, id: Uuid) -> bool`
  - `pub fn find<'a>(wallpapers: &'a [Wallpaper], id: Uuid) -> Option<&'a Wallpaper>`
  - `pub fn mark_missing(wallpapers: &mut [Wallpaper]) -> Vec<Uuid>` — เซ็ต `missing` ตามการมีอยู่ของไฟล์ คืน id ที่เพิ่งกลายเป็น missing
  - `pub fn bump_crash(wallpapers: &mut [Wallpaper], id: Uuid, blacklist_after: u32) -> bool` — เพิ่ม `crash_count`; คืน `true` เมื่อถึงเกณฑ์และเซ็ต `blacklisted`
  - `pub fn crash_count(wallpapers: &[Wallpaper]) -> u32` — ผลรวม `crash_count`
  - `pub struct FfmpegTools { pub ffmpeg: Option<PathBuf>, pub ffprobe: Option<PathBuf> }`
  - `pub fn discover_tools() -> FfmpegTools` — หาใน `PATH` ก่อน แล้วค่อย `C:\ffmpeg\bin\ffmpeg.exe`
  - `pub fn content_hash(path: &Path) -> std::io::Result<String>` — blake3 ของ (ขนาดไฟล์ + 64KiB แรก + 64KiB สุดท้าย)
  - `pub fn import(path: &Path, thumbs_dir: &Path, tools: &FfmpegTools) -> Result<Wallpaper, ImportError>`
  - `pub enum ImportError { Missing, Unreadable(String), Duplicate }`
  - `pub mod logfile { pub fn append(path: &Path, line: &str); pub fn tail(path: &Path, n: usize) -> Vec<String> }` — ใช้ร่วมกันทั้ง agent/keeper/renderer (Task นี้ย้าย logic จาก `crates/renderer/src/logger.rs` มา แล้วให้ renderer เรียก `logfile::append` ต่อ)
- หมายเหตุ: `import` **อ้างอิงไฟล์เดิม** (copy ไฟล์ไม่ได้) ตาม §6

- [ ] **Step 1: เขียนเทสต์ unit ที่ยังไม่ผ่าน**

```rust
#[test]
fn insert_rejects_duplicate_hash() {
    let mut lib: Vec<Wallpaper> = Vec::new();
    let a = wallpaper_fixture("aaa");
    assert!(insert(&mut lib, a));
    let mut b = wallpaper_fixture("aaa");
    b.id = uuid::Uuid::new_v4();
    assert!(!insert(&mut lib, b), "same import_hash must be rejected");
    assert_eq!(lib.len(), 1);
}

#[test]
fn mark_missing_flags_deleted_files() {
    let dir = tempfile::TempDir::new().unwrap();
    let file = dir.path().join("gone.mp4");
    std::fs::write(&file, b"x").unwrap();
    let mut lib: Vec<Wallpaper> = Vec::new();
    let mut w = wallpaper_fixture("hash1");
    w.path = file.clone();
    insert(&mut lib, w);
    std::fs::remove_file(&file).unwrap();
    let missing = mark_missing(&mut lib);
    assert_eq!(missing.len(), 1);
    assert!(lib[0].missing);
}

#[test]
fn bump_crash_blacklists_on_third_crash() {
    let mut lib: Vec<Wallpaper> = Vec::new();
    let mut w = wallpaper_fixture("h");
    w.id = uuid::Uuid::nil();
    insert(&mut lib, w);
    assert!(!bump_crash(&mut lib, uuid::Uuid::nil(), 3));
    assert!(!bump_crash(&mut lib, uuid::Uuid::nil(), 3));
    assert!(bump_crash(&mut lib, uuid::Uuid::nil(), 3), "third crash blacklists");
    assert!(lib[0].blacklisted);
    assert_eq!(crash_count(&lib), 3);
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_core library`
Expected: FAIL — `unresolved import crate::library`

- [ ] **Step 3: implement library helpers + `content_hash` + `import`**

`import` = `content_hash` → ถ้าไฟล์ไม่มีจริงคืน `Missing` → สร้าง `Uuid::new_v4()`, `title` = file stem, `thumb` = `<thumbs_dir>/<id>.jpg` แล้วเรียก ffmpeg:
`ffmpeg -y -ss 1 -i <path> -frames:v 1 -vf scale=320:-1 <thumb>` ; ถ้า ffmpeg ไม่มี ให้ thumb = path เดิม (placeholder) และไม่ error
`duration_ms` = รัน `ffprobe -v error -show_entries format=duration -of csv=p=0 <path>` แล้วคูณ 1000; parse ไม่ได้ = `None`

- [ ] **Step 4: เขียน integration test กับไฟล์จริง แล้วรันให้ผ่าน**

```rust
// crates/core/tests/import_real_file.rs   (รันด้วย --ignored)
#[test]
#[ignore]
fn imports_mp4_and_makes_a_thumbnail() {
    // ใช้ไฟล์จาก %TEMP%\bim-mpv-test\1080p30.mp4 (สร้างโดยเทสต์ Phase 1)
    // ถ้าไม่มี ให้สั่ง ffmpeg สร้างใหม่ 2 วินาที
    let tools = bim_core::library::discover_tools();
    assert!(tools.ffmpeg.is_some(), "ffmpeg required for this test");
    let dir = tempfile::TempDir::new().unwrap();
    let w = bim_core::library::import(&video, dir.path(), &tools).expect("import");
    assert!(w.duration_ms.unwrap_or(0) > 1000);
    assert!(std::fs::metadata(&w.thumb).unwrap().len() > 0);
}
```

Run: `cargo test -p bim_core --test import_real_file -- --ignored`
Expected: PASS 1

- [ ] **Step 5: commit**

```bash
git add crates/core
git commit -m "feat(core): wallpaper library with hash dedupe and ffmpeg thumbnails"
```

---

### Task 4: IPC protocol v2 + client helper

**Files:**
- Modify: `crates/ipc/src/messages.rs`
- Create: `crates/ipc/src/client.rs`
- Modify: `crates/ipc/src/lib.rs`
- Test: `crates/ipc/tests/agent_protocol.rs`

**Interfaces:**
- Produces (แทนที่ของเดิมใน `messages.rs`; คง `MetricsSnapshot` เดิม):
  - `pub const PROTOCOL_VERSION: u16 = 2;`
  - `pub enum ClientKind { Gui, Cli }`
  - `pub enum Request { Hello { pid: u32, kind: ClientKind, protocol: u16 }, GetState, GetMetrics, ImportVideos { paths: Vec<PathBuf> }, RemoveWallpaper { id: Uuid }, Assign { monitor: MonitorKey, wallpaper: Option<Uuid> }, SetSpanning { wallpaper: Option<Uuid> }, SetSettings { settings: Settings }, Pause, Resume, GetLogs { tail_lines: u32 }, Shutdown }`
  - `pub enum Event { Ready { version: String }, State(AgentStateDto), MonitorChanged(Vec<MonitorDto>), RendererCrashed { monitor: String, attempt: u32, blacklisted: bool }, Metrics(Vec<RendererMetrics>), Logs { lines: Vec<String> }, Error { detail: String } }`
  - DTO ทั้งหมด `Serialize + Deserialize + Clone + Debug + PartialEq + Default` (Default ใช้ในเทสต์): `AgentStateDto { settings, library, assignments, spanning, renderers: Vec<RendererStatusDto>, monitors: Vec<MonitorDto> }`, `MonitorDto { key: MonitorKey, x: i32, y: i32, w: i32, h: i32, dpi: u32 }`, `RendererStatusDto { monitor: String, state: RendererStateDto, pid: Option<u32>, attempt: u32, blacklisted: bool }`, `RendererStateDto { Running, Starting, Stopped, GaveUp }`, `RendererMetrics { monitor: String, snapshot: MetricsSnapshot }`
  - `bim_ipc::client::request(pipe: &str, req: &Request, timeout: Duration) -> Result<Event, ClientError>` — connect → send → recv 1 frame
  - `pub enum ClientError { Connect(String), Io(String), Decode(String) }`
- **Compatibility:** `Event::Ready` เดิมของ renderer เปลี่ยนเป็น `Event::Ready { version }` — ต้องแก้ `crates/renderer/src/app.rs` ให้ส่ง `version` ด้วย (`env!("CARGO_PKG_VERSION")`)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
use bim_core::types::Settings;
use bim_ipc::{client, ClientKind, Event, PipeServer, Request, decode, encode, read_frame, write_frame};
use std::time::Duration;

#[test]
fn client_request_reaches_the_server_and_gets_a_reply() {
    let name = format!("bim-proto-{}", std::process::id());
    let server = PipeServer::bind(&name).expect("bind");
    let worker = std::thread::spawn(move || {
        let mut conn = server.accept(Duration::from_secs(5)).expect("accept");
        let req: Request = decode(&read_frame(&mut conn).unwrap()).unwrap();
        assert!(matches!(req, Request::SetSettings { .. }));
        write_frame(&mut conn, &encode(&Event::Ready { version: "test".into() })).unwrap();
    });

    let reply = client::request(&name, &Request::SetSettings { settings: Settings::default() }, Duration::from_secs(5))
        .expect("reply");
    assert_eq!(reply, Event::Ready { version: "test".into() });
    worker.join().expect("worker");
}

#[test]
fn protocol_version_mismatch_is_representable() {
    let hello = Request::Hello { pid: 1, kind: ClientKind::Gui, protocol: 1 };
    let back: Request = decode(&encode(&hello)).unwrap();
    assert_eq!(back, hello);
}

#[test]
fn request_to_a_dead_pipe_returns_an_error_not_a_panic() {
    let err = client::request("bim-does-not-exist-xyz", &Request::GetState, Duration::from_millis(300));
    assert!(matches!(err, Err(bim_ipc::ClientError::Connect(_))));
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_ipc`
Expected: FAIL — ไม่มี `ClientKind`/`client`

- [ ] **Step 3: implement**

`messages.rs`: แทน enums ตาม Interfaces (`PathBuf`, `Uuid`, `MonitorKey`, `Settings`, `Wallpaper` มาจาก `bim_core` — เพิ่ม `bim_core` เป็น dependency ของ `crates/ipc`)
`client.rs`: `PipeClient::connect` → `write_frame(encode(req))` → `read_frame` → `decode`
`app.rs` ของ renderer: ส่ง `Event::Ready { version: env!("CARGO_PKG_VERSION").to_string() }`

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_ipc` และ `cargo test --workspace`
Expected: PASS ทุกตัว (test เดิมของ ipc ที่อ้าง `Event::Ready` ต้องถูกปรับตาม)

- [ ] **Step 5: commit**

```bash
git add crates/ipc crates/renderer
git commit -m "feat(ipc): agent protocol v2 with typed state DTOs"
```

---

### Task 5: Desired-state planner (pure)

**Files:**
- Create: `crates/agent/src/desired.rs`
- Create: `crates/agent/Cargo.toml`, `crates/agent/src/lib.rs`
- Modify: `Cargo.toml` (workspace members เพิ่ม `crates/agent`)
- Test: `crates/agent/src/desired.rs`

**Interfaces:**
- Produces:
  - `pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }` (ประกาศใน `desired.rs` และใช้ทั้ง agent)
  - `pub struct DesiredRenderer { pub monitor: MonitorKey, pub rect: Rect, pub wallpaper: Option<Uuid>, pub path: Option<PathBuf> }`
  - `pub fn plan(settings: &Settings, monitors: &[MonitorDto], assignments: &[Assignment], span: &SpanSettings, library: &[Wallpaper]) -> Vec<DesiredRenderer>`
- กติกา: `settings.spanning == true` → คืน 1 ตัว ครอบ union ของทุกจอ (`rect`) และใช้ `span.wallpaper`; ถ้าไม่เปิด → 1 ตัวต่อจอตาม `Assignment`
  wallpaper ที่ `blacklisted` หรือ `missing` หรือไม่มีใน library → `wallpaper: None, path: None` (จอดำ)
  จอที่ไม่มี assignment → `wallpaper: None`
  ถ้า EDID ซ้ำกันภายในชุดจอที่ต่ออยู่ (จอรุ่นเดียวกัน, serial 0) → จับคู่ assignment ด้วย `device_name` เท่านั้น; ไม่มีชื่อตรง = จอดำ (ไม่เดา)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
fn spanning_returns_one_renderer_covering_all_monitors() {
    let monitors = vec![mon("D2", -1080, 0, 1080, 1920), mon("D1", 0, 0, 2560, 1440)];
    let settings = Settings { spanning: true, ..Default::default() };
    let span = SpanSettings { wallpaper: None };
    let plan = plan(&settings, &monitors, &[], &span, &[]);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].rect, Rect { x: -1080, y: 0, w: 3640, h: 1920 });
}

#[test]
fn per_monitor_mode_uses_assignments_and_black_fallback() {
    let monitors = vec![mon("D1", 0, 0, 1920, 1080), mon("D2", 1920, 0, 1920, 1080)];
    let settings = Settings { spanning: false, ..Default::default() };
    let mut lib: Vec<Wallpaper> = Vec::new();
    let good = wallpaper("good", false, false);
    let bad = wallpaper("bad", true, false); // blacklisted
    let missing = wallpaper("missing", false, true);
    let ids = (good.id, bad.id, missing.id);
    for w in [good, bad, missing] { bim_core::library::insert(&mut lib, w); }
    let assignments = vec![
        Assignment { monitor: mk("D1"), wallpaper: Some(ids.0) },
        Assignment { monitor: mk("D2"), wallpaper: Some(ids.1) },
    ];
    let plan = plan(&settings, &monitors, &assignments, &SpanSettings::default(), &lib);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[0].wallpaper, Some(ids.0));
    assert_eq!(plan[1].wallpaper, None, "blacklisted wallpaper falls back to black");
}

#[test]
fn duplicate_edid_monitors_still_get_one_renderer_each() {
    // จอสองตัวรุ่นเดียวกัน: EDID ซ้ำ แต่ device_name ต่างกัน → ต้องไม่ยุบเหลือตัวเดียว
    let a = mon("D1", 0, 0, 1920, 1080);
    let mut b = mon("D2", 1920, 0, 1920, 1080);
    b.key.edid = a.key.edid; // EDID เดียวกัน
    let monitors = vec![a.clone(), b.clone()];
    let settings = Settings { spanning: false, ..Default::default() };
    let mut lib: Vec<Wallpaper> = Vec::new();
    let w = wallpaper("same", false, false);
    let id = w.id;
    bim_core::library::insert(&mut lib, w);
    let assignments = vec![
        Assignment { monitor: a.key.clone(), wallpaper: Some(id) },
        Assignment { monitor: b.key.clone(), wallpaper: Some(id) },
    ];
    let plan = plan(&settings, &monitors, &assignments, &SpanSettings::default(), &lib);
    assert_eq!(plan.len(), 2, "each physical monitor needs its own renderer");
    assert!(plan.iter().all(|d| d.wallpaper == Some(id)));
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent desired`
Expected: FAIL — crate ไม่มี

- [ ] **Step 3: implement `plan`**

Union rect คำนวณแบบเดียวกับ `bim_renderer::monitors::virtual_rect` (คัดลอกสูตรมาไว้ใน agent เพื่อไม่ผูก dependency กับ renderer) — ใช้ `min/max` ของ x/x+w, y/y+h

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent`
Expected: PASS 2

- [ ] **Step 5: commit**

```bash
git add crates/agent Cargo.toml
git commit -m "feat(agent): desired-state planner (spanning-first)"
```

---

### Task 6: Backoff policy (pure)

**Files:**
- Create: `crates/agent/src/backoff.rs`
- Test: `crates/agent/src/backoff.rs`

**Interfaces:**
- Produces:
  - `pub struct CrashKind { pub clean: bool }` — `pub fn classify(code: Option<i32>) -> bool` (true = clean) ; `code == Some(0)` หรือ `code == None` (ถูก kill อย่างสุภาพ) = clean
  - `pub struct RestartPolicy { pub attempts: u32, pub first_seen: Instant }` — เก็บในหน่วยความจำต่อ renderer
  - `pub fn next_delay(policy: &mut RestartPolicy, now: Instant) -> Option<Duration>` — คืน `Some(1s/2s/5s/10s/30s)` ตามลำดับ, `None` เมื่อ (a) ครบ 5 ครั้งใน 10 นาที หรือ (b) attempts > 5
  - `pub const MAX_ATTEMPTS: u32 = 5;` `pub const WINDOW: Duration = Duration::from_secs(600);`
- เทสต์ใช้ `Instant` ที่ส่งเข้ามา (ไม่ต้อง sleep จริง)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
fn delays_follow_the_spec_then_give_up() {
    let t0 = Instant::now();
    let mut policy = RestartPolicy::fresh(t0);
    let mut delays = Vec::new();
    for i in 0..5 {
        let at = t0 + Duration::from_secs(i);
        delays.push(next_delay(&mut policy, at).expect("delay"));
    }
    assert_eq!(delays, vec![
        Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(5),
        Duration::from_secs(10), Duration::from_secs(30)
    ]);
    assert!(next_delay(&mut policy, t0 + Duration::from_secs(6)).is_none(), "sixth attempt must give up");
}

#[test]
fn window_expiry_resets_the_budget() {
    let t0 = Instant::now();
    let mut policy = RestartPolicy::fresh(t0);
    for i in 0..5 {
        let _ = next_delay(&mut policy, t0 + Duration::from_secs(i));
    }
    assert!(next_delay(&mut policy, t0 + Duration::from_secs(601)).is_some(), "after 10 minutes the budget resets");
}

#[test]
fn clean_exit_is_not_a_crash() {
    assert!(classify(Some(0)));
    assert!(!classify(Some(2)));
    assert!(classify(None), "killed by us/shell is not a crash loop");
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent backoff`
Expected: FAIL — unresolved

- [ ] **Step 3: implement**

`RestartPolicy::fresh(now)` เก็บ `first_seen = now, attempts = 0`; `next_delay` ถ้า `now - first_seen > WINDOW` → reset `first_seen = now, attempts = 0`; ถ้า `attempts >= MAX_ATTEMPTS` คืน `None`; ไม่งั้น `attempts += 1` แล้วคืน delay ตามตาราง

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent`
Expected: PASS 5 (2 จาก Task 5 + 3 ใหม่)

- [ ] **Step 5: commit**

```bash
git add crates/agent
git commit -m "feat(agent): restart backoff with 10-minute window"
```

---

### Task 7: Job Object + process spawn

**Files:**
- Create: `crates/agent/src/job.rs`
- Create: `crates/agent/src/spawn.rs`
- Test: `crates/agent/tests/job_kill_on_close.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
  - `pub struct KillJob { handle: HANDLE }` + `impl Drop` (ปิด handle = ลูกตายทั้งหมด)
  - `pub fn create_kill_job() -> windows::core::Result<KillJob>`
  - `pub fn assign(job: &KillJob, process: HANDLE) -> windows::core::Result<()>`
  - `pub struct SpawnRequest { pub exe: PathBuf, pub args: Vec<String> }`
  - `pub struct Child { pub pid: u32, pub handle: HANDLE, pub process: std::process::Child }`
  - `pub fn spawn_renderer(job: &KillJob, req: &SpawnRequest, instance: &str) -> Result<Child, SpawnError>`
  - `pub fn is_alive(child: &mut Child) -> bool` — `try_wait()` คืน `None`
- `spawn_renderer` สร้าง named event `Local\bim-pause-<instance>` ด้วย `CreateEventW(manual_reset = true, initial = false)` และส่งต่อชื่อให้ renderer ทาง argument (Task 9 ฝั่ง renderer)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
// ต้องมี interactive session แต่ไม่ต้องมีจอ
#[test]
#[ignore]
fn closing_the_job_kills_the_child() {
    let job = bim_agent::job::create_kill_job().expect("job");
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_testkit"));
    let mut child = bim_agent::spawn::spawn_renderer(
        &job,
        &SpawnRequest { exe, args: vec!["hang".into()] },
        "job-test",
    )
    .expect("spawn");
    assert!(bim_agent::spawn::is_alive(&mut child));
    drop(job); // ปิด job handle → kill-on-close
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !bim_agent::spawn::is_alive(&mut child) { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!bim_agent::spawn::is_alive(&mut child), "child must die with the job");
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent --test job_kill_on_close -- --ignored`
Expected: FAIL — `create_kill_job` ไม่มี

- [ ] **Step 3: implement**

`CreateJobObjectW(None, None)` → `SetInformationJobObject(JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION { BasicLimitInformation.LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE })` → `AssignProcessToJobObject(job, process_handle)`
 spawn ด้วย `std::process::Command` + `CREATE_NO_WINDOW` แล้วเอา handle จาก `OpenProcess(PROCESS_ALL_ACCESS, false, pid)` (เก็บ handle ไว้ `CloseHandle` ใน Drop ของ `Child`)

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent --test job_kill_on_close -- --ignored`
Expected: PASS 1

- [ ] **Step 5: commit**

```bash
git add crates/agent
git commit -m "feat(agent): renderer spawn under kill-on-close job object"
```

---

### Task 8: Command application (state machine, pure)

**Files:**
- Create: `crates/agent/src/state.rs`
- Create: `crates/agent/src/command.rs`
- Test: `crates/agent/src/command.rs`

**Interfaces:**
- Produces:
  - `pub enum Command { FromPipe { request: Request, reply: std::sync::mpsc::Sender<Event> }, Tick, RendererExited { monitor: MonitorKey, code: Option<i32> }, RendererMetrics { monitor: MonitorKey, snapshot: MetricsSnapshot }, MonitorsChanged(Vec<MonitorDto>), TraySetSpanning(bool), TrayPause, TrayResume, TrayQuit }`
  - `pub enum Action { StartRenderers(Vec<StartSpec>), StopRenderer(MonitorKey), SetPaused(bool), Persist, Broadcast(Vec<Event>), Log(String), Exit }`
  - `pub fn crash_count(state: &AgentState) -> u32` — เรียก `bim_core::library::crash_count(&state.config.library)`
  - `impl AgentState { pub fn default() -> Self; pub fn with_config(cfg: AppConfig) -> Self; pub fn load(dir: &Path) -> (Self, Option<String>) }` — `load` ใช้ `ConfigStore::load` และคืน warning ของ `LoadOutcome::Recovered/Defaulted` (Review Focus 5: config พังต้องเดินต่อได้)
  - `pub struct StartSpec { pub monitor: MonitorKey, pub rect: Rect, pub path: PathBuf, pub instance: String }`
  - `pub struct AgentState { pub config: AppConfig, pub renderers: Vec<RendererStatusDto>, pub metrics: std::collections::HashMap<String, MetricsSnapshot>, pub paused: bool, pub started_at: Instant }` — `metrics` คีย์ด้วย `RendererStatusDto::monitor` (string ของ `MonitorKey`)
  - `pub fn apply(state: &mut AgentState, cmd: Command) -> Vec<Action>`
- `apply` **ไม่มี I/O** — การ spawn/หยุดจริงเป็นหน้าที่ main loop ที่แปล `Action`
- กติกาสำคัญ:
  - `RendererExited` ที่ `classify(code) == clean` → `StopRenderer` + ลบ status + **ไม่เพิ่ม crash_count** (Review Focus 2)
  - crash → `bump_crash`; ถ้า blacklisted → `StartRenderers` ที่มี `path` ชี้ wallpaper สำรอง/ไม่มี → `Broadcast(RendererCrashed{blacklisted:true})`
  - `SetSettings`/`Assign`/`SetSpanning`/`ImportVideos`/`RemoveWallpaper` → `Persist` + `StartRenderers` ที่ diff จากของเดิม (stop ที่หายไป, start ที่ใหม่/เปลี่ยน)
  - `Request::Hello` ที่ `protocol != PROTOCOL_VERSION` → `Broadcast(vec![Event::Error { detail }])` (Review Focus: version mismatch ต้องไม่ทำให้ agent ตาย)
  - `Shutdown`/`TrayQuit` → `Exit`
  - `Request::GetState` → `Broadcast(vec![Event::State(dto)])`; `Request::GetMetrics` → `Broadcast(vec![Event::Metrics(...)])`; `Request::GetLogs { tail_lines }` → `Broadcast(vec![Event::Logs { lines }])` (อ่านท้าย log ผ่าน `bim_core::logfile::tail`)
  - `TrayPause`/`TrayResume` → `SetPaused(true/false)` + `Broadcast(Event::State(..))`; `paused == true` ทำให้ `Tick` ไม่ restart renderer ที่เพิ่งตาย (กันการแย่งกับผู้ใช้)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
fn clean_exit_does_not_increase_crash_count() {
    let mut state = AgentState::with_config(config_with_runaway_wallpaper());
    let before = crash_count(&state);
    let _ = apply(&mut state, Command::RendererExited { monitor: mk("D1"), code: Some(0) });
    assert_eq!(crash_count(&state), before, "clean exit must not count as a crash");
}

#[test]
fn third_crash_blacklists_and_restarts_without_that_file() {
    let mut state = AgentState::with_config(config_with_runaway_wallpaper());
    for _ in 0..3 {
        let actions = apply(&mut state, Command::RendererExited { monitor: mk("D1"), code: Some(2) });
        assert!(actions.iter().any(|a| matches!(a, Action::Broadcast(_)) || matches!(a, Action::StartRenderers(_))));
    }
    assert!(state.config.library[0].blacklisted, "third crash must blacklist the file");
    let actions = apply(&mut state, Command::RendererExited { monitor: mk("D1"), code: Some(2) });
    let started = actions.iter().find_map(|a| match a { Action::StartRenderers(s) => Some(s.clone()), _ => None });
    assert!(started.map(|s| s.is_empty()).unwrap_or(true), "blacklisted file must not be restarted");
}

#[test]
fn wrong_protocol_version_gets_an_error_and_keeps_running() {
    let mut state = AgentState::default();
    let (tx, _rx) = std::sync::mpsc::channel();
    let actions = apply(&mut state, Command::FromPipe {
        request: Request::Hello { pid: 1, kind: ClientKind::Gui, protocol: 1 },
        reply: tx,
    });
    assert!(matches!(actions[0], Action::Broadcast(ref events) if matches!(events[0], Event::Error { .. })));
}

#[test]
fn corrupt_config_loads_defaults_with_a_warning() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("config.toml"), b"not toml = =").unwrap();
    let (state, warning) = AgentState::load(dir.path());
    assert!(warning.is_some(), "recovery must be reported, not hidden");
    assert_eq!(state.config.schema, bim_core::config_store::SCHEMA_VERSION);
}

#[test]
fn spanning_toggle_replaces_all_renderers_with_one() {
    let mut state = AgentState::with_config(config_with_two_monitors());
    state.renderers = vec![status("D1"), status("D2")];
    let actions = apply(&mut state, Command::FromPipe {
        request: Request::SetSettings {
            settings: Settings { spanning: true, ..Default::default() },
        },
        reply: tx,
    });
    assert!(actions.iter().any(|a| matches!(a, Action::StopRenderer(_))));
    let started = actions.iter().find_map(|a| match a { Action::StartRenderers(s) => Some(s.len()), _ => None });
    assert_eq!(started, Some(1), "spanning mode runs exactly one renderer");
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent command`
Expected: FAIL — unresolved

- [ ] **Step 3: implement `AgentState` + `apply`**

`apply` เรียก `desired::plan` เพื่อได้รายการที่ต้องการ แล้ว diff กับ `state.renderers` (เทียบด้วย `MonitorKey::matches`) เพื่อสร้าง `StartRenderers`/`StopRenderer`
`ImportVideos` เรียก `library::import` แบบ best-effort ต่อไฟล์ (ไฟล์เสีย = `Log` + ข้าม) — รับ `thumbs_dir` ผ่าน `AgentState`
`Tick` → ถ้า `paused` ปล่อยว่าง; ถ้าไม่ paused และมี renderer ที่ `state != Running` และถึงเวลา retry → `StartRenderers`

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent`
Expected: PASS 9

- [ ] **Step 5: commit**

```bash
git add crates/agent
git commit -m "feat(agent): pure command state machine with crash accounting"
```

---

### Task 9: Renderer — pause event + rect target

**Files:**
- Modify: `crates/renderer/src/cli.rs`
- Modify: `crates/renderer/src/app.rs`
- Modify: `crates/renderer/src/desktop.rs` (รับ `Rect` จากภายนอกได้ — มี `Rect` อยู่แล้ว)
- Test: `crates/renderer/src/cli.rs` (unit), `crates/renderer/tests/pause_event.rs` (`#[ignore]`)

**Interfaces:**
- Produces (args ใหม่):
  - `--pause-event <name>` — ชื่อ named event; renderer เปิดด้วย `OpenEventW(SYNCHRONIZE, name)` แล้วในลูปทุก 20ms: `WaitForSingleObject(handle, 0) == WAIT_OBJECT_0` → `player.set_pause(true)`; หลุด → `set_pause(false)`
  - `--rect x,y,w,h` — ครอบเฉพาะพื้นที่ (ใช้ในโหมดแยกจอ); ไม่ระบุ = virtual desktop (spanning)
- `Args` เพิ่ม `pub pause_event: Option<String>, pub rect: Option<(i32, i32, i32, i32)>`

- [ ] **Step 1: เขียนเทสต์ unit ที่ยังไม่ผ่าน**

```rust
#[test]
fn parses_pause_event_and_rect() {
    let parsed = parse(args(&["--file", "a.mp4", "--rect", "-1080,0,1080,1920", "--pause-event", "Local\\bim-pause-x"])).expect("parse");
    assert_eq!(parsed.rect, Some((-1080, 0, 1080, 1920)));
    assert_eq!(parsed.pause_event.as_deref(), Some("Local\\bim-pause-x"));
}

#[test]
fn malformed_rect_is_rejected() {
    assert!(parse(args(&["--file", "a.mp4", "--rect", "1,2,3"])).is_err());
    assert!(parse(args(&["--file", "a.mp4", "--rect", "a,b,c,d"])).is_err());
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_renderer --lib cli`
Expected: FAIL — ไม่มี field `rect`/`pause_event`

- [ ] **Step 3: implement**

`cli.rs`: parse `--rect` ด้วย `split(',').map(str::parse::<i32>)` ต้องได้ 4 ค่าและ `w > 0 && h > 0` ไม่งั้น error
`app.rs`: ถ้า `args.rect` มีค่า → สร้าง `WallpaperSurface` ด้วย rect นั้น; ไม่งั้นใช้ `virtual_rect(&monitors)`
`app.rs`: เปิด event ครั้งเดียวหลังสร้าง player; ในลูปหลักก่อน `player.poll()` ให้ sync pause state (จำค่า prev เพื่อไม่เรียก `set_pause` ซ้ำทุก 20ms)

- [ ] **Step 4: เขียน integration test แล้วรันให้ผ่าน**

```rust
#[test]
#[ignore]
fn pause_event_freezes_and_resumes_playback() {
    // spawn renderer --file <1080p> --pause-event Local\bim-test-pause --duration 8
    // 1) ปล่อย 2 วิ → time-pos ต้องเดิน (อ่านจาก log metrics? ใช้ time-pos ใน metrics ไม่มี)
    // ใช้วิธี: อ่าน position ผ่าน pipe? ไม่มี → ตรวจด้วย fps จาก metrics: paused แล้ว fps ต้องเป็น 0
    // 2) SetEvent → รอ 2 วิ → metrics.fps == 0
    // 3) ResetEvent → รอ 2 วิ → metrics.fps >= 25
}
```

Run: `cargo test -p bim_renderer --test pause_event -- --ignored`
Expected: PASS 1

- [ ] **Step 5: commit**

```bash
git add crates/renderer
git commit -m "feat(renderer): pause via named event and explicit rect target"
```

---

### Task 10: Keeper watchdog

**Files:**
- Create: `crates/keeper/Cargo.toml`, `crates/keeper/src/lib.rs`, `crates/keeper/src/main.rs`
- Modify: `Cargo.toml` (members)
- Modify: `crates/renderer/src/logger.rs` (delegate ไป `bim_core::logfile`)
- Test: `crates/keeper/tests/restarts_dead_child.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
  - `pub fn wait_for_exit(handle: HANDLE) -> u32` — `WaitForSingleObject(INFINITE)` + `GetExitCodeProcess`
  - `pub struct RestartBudget { pub started: Instant, pub restarts: u32 }` + `pub fn may_restart(&mut self, now: Instant) -> bool` (ไม่เกิน 5 ครั้ง/10 นาที)
  - `keeper` CLI: `keeper.exe --pid <agent_pid> --exe <agent_exe>` → รอ agent ตายแล้ว spawn ใหม่ (args เดิม), ตรวจ budget
- เทสต์ใช้ `testkit sleep 100 --exit 3` เป็นเหยื่อ
- keeper log ไปที่ `%LOCALAPPDATA%\BIMWallpaper\logs\keeper.log` (override ด้วย `BIM_LOG_DIR`) บรรทัดละ event: `watched pid=<n>`, `restarted pid=<n>`, `gave_up restarts=<n>`

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
#[ignore]
fn keeper_respawns_the_watched_child_once() {
    let dir = tempfile::TempDir::new().expect("temp");
    let log = dir.path().join("keeper.log");
    let victim = Command::new(env!("CARGO_BIN_EXE_testkit"))
        .args(["sleep", "300", "--exit", "3"])
        .spawn()
        .expect("spawn victim");
    let pid = victim.id();

    let mut keeper = Command::new(env!("CARGO_BIN_EXE_keeper"))
        .args(["--pid", &pid.to_string(), "--exe", env!("CARGO_BIN_EXE_testkit"),
               "--args", "sleep 6000 --exit 0"])
        .env("BIM_LOG_DIR", dir.path())
        .spawn()
        .expect("spawn keeper");

    // รอให้ victim ตาย (exit 3) แล้ว keeper ต้อง spawn ตัวใหม่
    std::thread::sleep(Duration::from_millis(1500));
    let text = std::fs::read_to_string(&log).expect("keeper log must exist");
    assert_eq!(text.lines().filter(|l| l.starts_with("restarted pid=")).count(), 1,
        "keeper must restart exactly once; log was:\n{text}");
    assert!(text.lines().any(|l| l.starts_with("watched pid=")));

    let _ = keeper.kill();
    let _ = keeper.wait();
}
```

Run ก่อน implement: `cargo test -p bim_keeper --test restarts_dead_child -- --ignored` → FAIL

- [ ] **Step 2: implement `keeper.exe`**

main: `SetErrorMode` → อ่าน args → `OpenProcess(SYNCHRONIZE, pid)` (ถ้าเปิดไม่ได้ = agent ตายไปแล้ว ให้ restart ทันที) → loop: `wait_for_exit` → ถ้า `may_restart` → `Command::new(exe).args(rest).spawn()` แล้ว `OpenProcess` ตัวใหม่; เขียน log ด้วย `bim_core::logfile::append` (ที่ย้ายมาแล้วใน Task 3)

- [ ] **Step 3: รันให้ผ่าน**

Run: `cargo test -p bim_keeper --test restarts_dead_child -- --ignored` และ `cargo test --workspace`
Expected: PASS 1 + workspace เขียว

- [ ] **Step 4: commit**

```bash
git add crates/keeper crates/core crates/renderer Cargo.toml
git commit -m "feat(keeper): watchdog that respawns the agent"
```

---

### Task 11: Agent IPC server + tray + main loop

**Files:**
- Create: `crates/agent/src/ipc_server.rs`
- Create: `crates/agent/src/tray.rs`
- Create: `crates/agent/src/main_loop.rs`
- Create: `crates/agent/src/main.rs`
- Modify: `crates/agent/Cargo.toml` (`[[bin]] name = "agent"`)
- Test: `crates/agent/tests/ipc_roundtrip.rs`

**Interfaces:**
- Produces:
  - `pub fn session_id() -> u32` — `ProcessIdToSessionId(GetCurrentProcessId())`
  - `pub fn pipe_name() -> String` → `bim-wallpaper-<session_id>`
  - `pub fn start_server(name: &str, tx: Sender<Command>) -> std::io::Result<std::thread::JoinHandle<()>>`
    - thread หลักของ server: `PipeServer::accept(500ms)` เป็นลูป; client แต่ละตัวได้ thread ของตัวเอง
    - ต่อ client 1 ตัว: ลูป 50ms — `try_recv` จาก `event_rx` แล้วเขียน event ออกไป (ถ้าเขียนไม่ได้ = client ตาย → ปิด thread), และ `PeekNamedPipe` ถ้ามี request → อ่าน → `tx.send(Command::FromPipe { request, reply })`
    - client ที่ส่ง `Hello` แล้วจะถูกเก็บไว้ใน registry (main loop ถือ `Vec<Sender<Event>>`) เพื่อรับ `Action::Broadcast` ต่อไป (GUI ใช้ทางนี้)
  - `pub struct Tray { hwnd: HWND, icon_added: bool }` + `pub fn install() -> Tray` + `pub fn on_menu(&self, cmd: u16) -> Option<Command>` (menu ids: 1 = Pause, 2 = Resume, 3 = ToggleSpanning, 4 = Quit)
  - `pub fn run(cfg_dir: PathBuf, agent_exe: PathBuf) -> i32`
- main loop: สร้าง hidden window (class `BimAgentTray`) → `Shell_NotifyIconW(NIM_ADD)` → loop:
  `MsgWaitForMultipleObjectsEx(&[], 250ms)` + `PeekMessageW` + drain `rx` + `apply()` + execute actions + `tick()` ทุก 1 วิ (ตรวจ `is_alive` ของ child, อ่าน metrics จาก renderer pipe)
  เมื่อ `apply` คืน `Action::Broadcast(events)`: ส่งให้ทุก client ใน registry และส่งกลับ `reply` ของคำสั่งนั้นด้วย (ถ้ามี)

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
fn ipc_server_forwards_request_to_the_main_loop() {
    let name = format!("bim-agent-test-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let _handle = bim_agent::ipc_server::start_server(&name, tx).expect("start");

    // จำลอง main loop ขั้นต่ำ: รับ command แล้วตอบกลับผ่าน reply sender
    let worker = std::thread::spawn(move || {
        match rx.recv_timeout(Duration::from_secs(5)).expect("command") {
            Command::FromPipe { request, reply } => {
                assert!(matches!(request, Request::GetState));
                reply.send(Event::State(bim_ipc::AgentStateDto::default())).expect("send reply");
            }
            other => panic!("unexpected command: {other:?}"),
        }
    });

    let reply = bim_ipc::client::request(&name, &Request::GetState, Duration::from_secs(3)).expect("reply");
    assert!(matches!(reply, Event::State(_)));
    worker.join().expect("worker");
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent --test ipc_roundtrip`
Expected: FAIL — module ไม่มี

- [ ] **Step 3: implement**

server thread อ่าน request → `tx.send(Command::FromPipe { request, reply })` → main loop ตอบผ่าน `reply`
เพิ่ม `pub fn metrics_watcher(pipe: String, monitor: MonitorKey, tx: Sender<Command>) -> std::thread::JoinHandle<()>` — ต่อเข้า pipe ของ renderer (client), อ่าน frame ไปเรื่อย ๆ; `Event::Metrics` → `tx.send(Command::RendererMetrics { .. })`; อ่านไม่ได้/pipe ปิด → thread จบเงียบ ๆ (main loop รู้จากการที่ process ตายอยู่แล้ว)
tray menu สร้างด้วย `CreatePopupMenu` + `AppendMenuW`; `WM_RBUTTONUP` → `TrackPopupMenu` (ต้อง `SetForegroundWindow` ก่อน ตามข้อกำหนดของ Win32)
`run()`: ถ้า `BIM_CONFIG_DIR` ถูกตั้ง ใช้ค่านั้น ไม่งั้น `%APPDATA%\BIMWallpaper`; โหลด config → `AgentState` → `create_kill_job()` → spawn renderer ตาม `plan()` → เข้า loop
`Shutdown`/`TrayQuit` → หยุด renderer ทุกตัว (drop job), `NIM_DELETE`, `PostQuitMessage(0)`

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent` และ `cargo build -p bim_agent`
Expected: PASS ทั้งหมด

- [ ] **Step 5: commit**

```bash
git add crates/agent
git commit -m "feat(agent): ipc server, tray icon and win32 main loop"
```

---

### Task 12: End-to-end agent smoke + autostart + single instance

**Files:**
- Create: `crates/agent/src/autostart.rs`
- Create: `crates/agent/src/single_instance.rs`
- Modify: `crates/agent/src/main_loop.rs` (เรียกสองตัวนี้ตอน startup)
- Test: `crates/agent/tests/agent_smoke.rs` (`#[ignore]`), `crates/agent/src/autostart.rs` (`#[ignore]`)

**Interfaces:**
- Produces:
  - `pub fn set_enabled(exe: &Path, enabled: bool) -> std::io::Result<()>` — เขียน/ลบ `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `BIMWallpaper`
  - `pub fn is_enabled() -> bool`
  - `pub fn acquire(session: u32) -> Option<HANDLE>` — named mutex `Local\bim-wallpaper-agent-<session>`; `None` = มี agent รันอยู่แล้ว (ตัวใหม่ต้อง exit 0 เงียบ ๆ)
- smoke test: spawn `agent.exe` พร้อม `BIM_CONFIG_DIR` = temp ที่มี config ชี้ wallpaper 1 ไฟล์ → connect pipe → `GetState` → รอ `renderer` erscheint ใน `state.renderers` และมี process จริง → `Shutdown` → assert agent exit 0 และไม่มี process `renderer` ค้าง

- [ ] **Step 1: เขียนเทสต์ที่ยังไม่ผ่าน**

```rust
#[test]
#[ignore]
fn agent_starts_one_renderer_and_shuts_down_cleanly() {
    let dir = tempfile::TempDir::new().unwrap();
    // เขียน config.toml ที่มี library 1 ไฟล์ (1080p จาก %TEMP%\bim-mpv-test) + assignment จอแรก
    std::env::set_var("BIM_CONFIG_DIR", dir.path());
    let mut agent = Command::new(env!("CARGO_BIN_EXE_agent")).spawn().expect("spawn agent");
    let name = format!("bim-wallpaper-{}", bim_agent::ipc_server::session_id());

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut running = 0;
    while Instant::now() < deadline {
        if let Ok(Event::State(state)) = bim_ipc::client::request(&name, &Request::GetState, Duration::from_secs(2)) {
            running = state.renderers.iter().filter(|r| matches!(r.state, RendererStateDto::Running)).count();
            if running >= 1 && state.renderers[0].pid.is_some() { break; }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(running >= 1, "agent must start a renderer for the assigned monitor");

    let _ = bim_ipc::client::request(&name, &Request::Shutdown, Duration::from_secs(2));
    let status = agent.wait().expect("wait");
    assert_eq!(status.code(), Some(0));
    assert!(no_renderer_process_left(), "no renderer may survive the agent");
}

#[test]
#[ignore]
fn second_agent_instance_exits_without_doing_anything() {
    // spawn agent, spawn agent ซ้ำ → ตัวที่สอง exit 0 ภายใน 2 วิ และไม่ทำให้ตัวแรกตาย
}

#[test]
#[ignore]
fn explorer_restart_leaves_exactly_one_renderer_per_monitor() {
    // 1) spawn agent, รอ state.renderers ที่ Running == จำนวนจอ (spanning = 1)
    // 2) taskkill /f /im explorer.exe ; start explorer.exe
    // 3) รอ 10 วิ; GetState ต้องยังได้ renderers จำนวนเดิม ไม่มี Starting ซ้อน
    // 4) นับ process ชื่อ renderer.exe ด้วย tasklist == จำนวนเดิม (ผีซ้อน = FAIL)
    // 5) ตรวจว่า wallpaper surface ยังมี window class "BimWallpaper" (FindWindowW) 1 ตัว
    // 6) Shutdown → agent exit 0
}
```

- [ ] **Step 2: รันให้เห็นว่า fail**

Run: `cargo test -p bim_agent --test agent_smoke -- --ignored`
Expected: FAIL — ยังไม่มี `autostart`/`single_instance` และ agent ไม่ยอมส่ง `Event::State` ให้ client ที่ยังไม่ Hello

- [ ] **Step 3: implement**

`autostart`: `RegCreateKeyExW` + `RegSetValueExW(REG_SZ, "\"<exe>\"")`; ปิด = `RegDeleteValueW`; ถ้า key/value ไม่มีตอนอ่าน ให้คืน `false` ไม่ error
`single_instance`: `CreateMutexW(None, false, "Local\\bim-wallpaper-agent-<session>")` แล้ว `GetLastError() == ERROR_ALREADY_EXISTS` → คืน `None`
`main_loop`: ตรวจ single instance ก่อนสร้าง tray; ถ้า `None` → `return 0`
`GetState` ต้องตอบได้แม้ client ยังไม่ `Hello` (Hello ใช้แค่ตรวจ protocol) — กัน GUI ต่อช้าแล้วได้ error

- [ ] **Step 4: รันให้ผ่าน**

Run: `cargo test -p bim_agent --test agent_smoke -- --ignored --test-threads=1`
Expected: PASS 3

- [ ] **Step 5: commit**

```bash
git add crates/agent
git commit -m "feat(agent): single instance, autostart and end-to-end smoke"
```

---

## Phase 2 Definition of Done

- [ ] `cargo test --workspace` เขียว, `cargo clippy --workspace --all-targets -- -D warnings` สะอาด
- [ ] เทสต์ `#[ignore]` ทั้งหมดรันผ่านบนเดสก์ท็อปจริง: `cargo test --workspace -- --ignored --test-threads=1`
- [ ] ฆ่า `agent.exe` → keeper ปลุกใหม่ → wallpaper กลับมาเล่น **ภายใน 15 วิ** และไม่มี renderer ค้าง
- [ ] ฆ่า `renderer.exe` → agent restart ตาม backoff → กลับมาเล่นภายใน 5 วิ (ครั้งแรก)
- [ ] ไฟล์ที่ทำให้ renderer พัง 3 ครั้ง → ถูก blacklist, จอนั้นดำ + `state.renderers[i].blacklisted == true`, ไม่มี dialog
- [ ] Explorer รีสตาร์ท → wallpaper กลับมาเอง ไม่มี renderer ซ้ำ (ตรวจจำนวน process)
- [ ] `agent.exe` RSS ≤ 30MB ใน condition ปกติ (วัดด้วย `tools/measure.ps1` แบบเดียวกับ renderer)
- [ ] ไม่มี `MessageBox`/dialog ในทุกเส้นทางที่ทดสอบ (ค้นโค้ด: `MessageBoxW` ต้องมี 0 ครั้ง)
