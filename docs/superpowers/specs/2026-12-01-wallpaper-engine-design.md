# Design: Wallpaper Engine (BIM) — วิดีโอเป็น wallpaper, RAM ต่ำ, ไม่พัง

วันที่: 2026-12-01
สถานะ: รออนุมัติ
ขนาดงาน: project (หลายสัปดาห์) — ดีไซน์ฉบับเต็ม

---

## 1. ปณิธาน และทำไม

สร้างแอป Windows ที่เล่นไฟล์วิดีโอเป็น wallpaper หลังไอคอนเดสก์ท็อป เหมือน Wallpaper Engine
แต่จุดขายคือ **RAM ต่ำ + GUI ที่ดี + ความทนทานระดับเปิดทิ้งไว้เป็นสัปดาห์**

质量标准ที่ผู้ใช้กำหนดชัดเจน (สูงกว่าปกติ):

- ใช้งานได้จริง ไม่ใช่เดโม
- RAM ต่ำ (GUI ปิดแล้วต้องเกือบ 0)
- **ห้าม crash**
- **ห้าม memory leak** (RSS/VRAM ต้องไม่โตขึ้นตามเวลา)
- **ห้ามมี error dialog เด้งใส่ผู้ใช้** — ความผิดพลาดทุกอย่างต้องไปลง log เงียบ ๆ

"ไม่พัง" ในที่นี้ไม่ใช่คุณสมบัติของภาษา แต่เป็นคุณสมบัติของสถาปัตยกรรม: process isolation,
supervisor, panic hook, device-loss recovery, และ soak test ที่วัดได้

---

## 2. Goals / Non-goals / Anti-goals

### Goals (V1)

1. เล่นวิดีโอเป็น wallpaper ได้ทุกจอ พร้อมกัน (multi-monitor, mixed DPI)
2. GUI ภาษาไทย/อังกฤษ ใช้งานง่าย: คลังวิดีโอ, เลือกต่อจอ, ตั้งค่า, หน้าดูสุขภาพระบบ
3. RAM: GUI ปิด = 0, ตัวเล่น ≤ 260MB RSS ต่อเครื่องในโหมดปกติ (วัดจริง 225MB), ไม่โตขึ้นใน 72 ชม.
4. รอดจาก: GPU driver reset (TDR), Explorer รีสตาร์ท, ถอด/เสียบจอ, sleep/resume, ล็อกหน้าจอ, ไฟดับกลางคัน (config เสียไม่ได้)
5. หยุดเล่นอัตโนมัติเมื่อ: เกม fullscreen, ใช้แบตเตอรี่, ล็อกหน้าจอ (ตั้งค่าได้)
6. ติดตั้ง/ถอนได้สะอาด, เปิดพร้อม Windows ได้
7. **โหมดพาดหลายจอ (spanning) แบบ opt-in** — ค่าเริ่มต้นปิด, เปิดใน Settings แล้ววิดีโอเดียวคลุมทุกจอ

### Non-goals (V1)

- เว็บ/HTML wallpaper (WebView2) — เก็บไว้ phase หลัง
- shader/3D wallpaper — โครง renderer เตรียมช่องไว้ แต่ไม่ทำใน V1
- Android/macOS/Linux
- Workshop / แชร์ออนไลน์ / ซื้อขาย
- เสียง wallpaper แบบ "เปิดเมื่อไม่มีแอปอื่นเล่นเสียง" — V1 ปิดเสียงตลอด (ใส่ใน V1.1)
- auto-update
- wallpaper แบบหลายชั้น/ซ้อนทับ/เอฟเฟกต์
- นำเข้าแล้ว copy ไฟล์เข้า library เอง (V1 อ้างอิงไฟล์ที่อยู่เดิม — ไฟล์หาย = ป้าย "missing" ไม่ใช่ crash)
- ในโหมด spanning: ไม่รองรับการกำหนด wallpaper ต่างกันต่อจอ และไม่รองรับ pause แยกจอ (นโยบาย pause เป็นแบบทั้งชุด)

### Anti-goals (ทำแล้วถือว่าล้มเหลว แม้จะทำงานได้)

- ใช้ Electron / WebView2 ใน V1 (RAM 300MB+ ตั้งแต่ยังไม่วาดอะไร)
- ให้ผู้ใช้เห็น dialog error / หน้าจอ crash / console ค้าง
- มีหน้าที่กิน RAM โตขึ้นเรื่อย ๆ เพราะ cache ไม่มีเพดาน
- ต้องลง runtime เพิ่มเองทีหลัง (ต้องเป็นตัวติดตั้งที่พกทุกอย่างมา)
- GUI เปิดค้างไว้ตลอดเพื่อให้ wallpaper ทำงาน

---

## 3. Constraints

- Windows 10 1903+ และ Windows 11, x86_64
- ต้องวาด "หลังไอคอน" ไม่ใช่หน้าต่างลอยทับ:
  - วิธีหลัก: ส่ง `0x052C` ให้ `Progman` → หา `WorkerW` ที่อยู่หลัง `SHELLDLL_DefView` → `SetParent` หน้าต่างเราเข้าไป
  - วิธีสำรอง (ถ้าหา WorkerW ไม่ได้ เช่นไอคอนเดสก์ท็อปถูกปิด): หน้าต่าง `WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE` ปักล่างสุดด้วย `SetWindowPos(HWND_BOTTOM)` + กู้คืนเมื่อมีหน้าต่างอื่นแทรก
- การเข้ารหัสวิดีโอ: H.264 เป็นหลัก, HEVC/VP9/AV1 ตามความสามารถของ mpv ที่พกไป
- License: ใช้ **libmpv แบบ LGPLv2.1+** (ปิดส่วน GPL-only ตอน build) เพื่อให้แจกจ่ายได้ไม่ต้องเปิดโค้ดเรา
- RAM/VRAM เป็นตัวชี้ขาดการเลือกเทคโนโลยี ทุกจุดที่แตะ media ต้องมีตัวเลขวัดจริงยืนยัน ไม่ใช่ความรู้สึก
- เครื่อง dev: Windows, Rust 1.100 (มีอยู่), ffmpeg (มีอยู่ — ใช้ทำ thumbnail ในตอน dev/test)

---

## 4. Approaches ที่พิจารณา

| # | สถาปัตยกรรม | ข้อดี | ข้อเสีย | ผล |
|---|---|---|---|---|
| 1 | **Electron + mpv** | UI เร็ว | RAM 300MB+, binary ~150MB | ตัดทิ้ง — ขัด anti-goal ตรง ๆ |
| 2 | **C# .NET 8 + WPF + libmpv** | GUI เร็วสุด, WorkerW ทำตามได้ทันที, Lively พิสูจน์แล้ว | GUI เปิด ~90–130MB, ต้องพึ่ง .NET runtime (หรือ self-contained +60MB), GC pause ทำให้เฟรมวิดีโอกระตุกได้ | ทางเลือกที่ดี แต่ผู้ใช้เลือก Rust |
| 3 | **C++ Win32 + D3D11 + libmpv + Qt** | เบาสุด, ecosystem media แน่นสุด | GUI สวยต้องใช้ Qt (~100MB) หรือ ImGui (หน้าตาเป็น tool), dev ช้า, memory safety ต้องแบกเอง | ตัดทิ้งตามการตัดสินใจ |
| 4 | **Rust + wgpu/`windows` + libmpv, GUI = Tauri 2** | memory safety, binary เล็ก, GUI สวยด้วย HTML/CSS, ปิด GUI = 0MB, ecosystem Rust กำลังโต | FFI เยอะ (Win32/COM/D3D), tutorial media น้อยกว่า C++, compile ช้า | **เลือก** |
| 5 | Rust + egui (ไม่ใช้ WebView2) | GUI เปิด ~40–60MB (เบากว่า Tauri) | หน้าตา/typography สู้ HTML ไม่ได้, ทำ UI ซับซ้อนช้ากว่า | เก็บเป็นทางเลือกถ้า RAM สำคัญกว่าความสวย |

**GUI ย่อยที่เลือก: Tauri 2** — เพราะ "GUI ดี" เป็นข้อกำหนด และ WebView2 มีอยู่แล้วใน Windows 10/11
(ไม่ต้องแจกเพิ่ม) ตัวเลข RAM ของ WebView2 จะถูกวัดจริงในขั้น prototype ถ้าเกินงบที่รับได้
จะสลับไป egui โดยไม่กระทบสถาปัตยกรรม (GUI เป็นแค่ client ของ IPC)

---

## 5. สถาปัตยกรรมที่选定

### 5.1 Process model (หัวใจของความทนทาน)

```
┌──────────────┐   named pipe (JSON)   ┌─────────────────────────┐
│  gui.exe     │ ────────────────────► │  agent.exe              │
│  (Tauri 2)   │ ◄──────────────────── │  • tray icon            │
│  เปิดเมื่อใช้ │                       │  • IPC server           │
│  ปิด = 0MB    │                       │  • config, library      │
└──────────────┘                       │  • supervisor           │
                                       │  • health monitor       │
                                       └───────┬─────────────────┘
                                               │ spawn + supervise
                          ┌────────────────────┼────────────────────┐
                          ▼                    ▼                    ▼
                   ┌────────────┐       ┌────────────┐       ┌────────────┐
                   │renderer.exe│       │renderer.exe│       │renderer.exe│
                   │  จอ 1      │       │  จอ 2      │       │  จอ 3      │
                   │ libmpv     │       │ libmpv     │       │ libmpv     │
                   │ D3D11      │       │ D3D11      │       │ D3D11      │
                   └────────────┘       └────────────┘       └────────────┘
```

- **gui.exe** — Tauri 2. เปิด/ปิดได้ตลอด. ปิดแล้วไม่มี RAM เหลือ. ไม่ถือ state สำคัญ (state อยู่ที่ agent)
- **agent.exe** — หัวใจ. ถือ tray icon, ถือ config, spawn/supervise renderer, เก็บสถิติ, ให้ IPC
  - ไม่แตะ GPU เลย → ถ้า renderer พัง agent ไม่พัง
- **renderer.exe (1 ตัว/จอ)** — ถือ WorkerW attachment + libmpv + D3D11. ตายได้โดยไม่ลากใคร
  - เหตุผลที่แยกต่อจอ: จอละ independent frame loop, จอเดียวพังไม่ดับทั้งเดสก์ท็อป, และวัด RAM ต่อจอได้ตรง
- **keeper.exe** (โปรเซสจิ๋ว ~3MB, default เปิด) — รอ handle ของ agent ถ้า agent ตายให้ restart เงียบ ๆ
  - ถ้าปิด option นี้ agent ตาย = wallpaper หยุด (ผู้ใช้เลือกเองได้ใน Settings)
- renderer ถูกผูกด้วย **Job Object (kill-on-job-close)** → agent ตาย = renderer ตายตาม
  **ไม่ทำ re-adoption protocol**: agent ที่ถูก keeper ปลุกขึ้นมาจะ spawn renderer ใหม่ทั้งหมด
  (mpv เริ่มใหม่ ~1–2 วิ, มีจอดำสั้น ๆ) — ง่ายกว่ามาก และไม่ต้องมี state machine ซ้อน
  ⇒ สัญญา "กลับมาเล่นใน 5 วิ" ใช้กับ **renderer ตาย**เป็นหลัก; agent ตายยอมให้มี rescue ที่ช้ากว่าได้
- **โหมด spanning (opt-in, ค่าเริ่มต้นปิด):** ไม่ได้ sync หลาย renderer — agent จะ spawn
  **renderer ตัวเดียว** ที่หน้าต่างคลุม virtual desktop ทั้งหมด (union ของทุกจอ) แล้วเล่นวิดีโอเดียวขยายเต็ม
  ⇒ มี playback เดียว จึงไม่มีปัญหาเรื่อง clock/seek drift เลย; สลับโหมด = ฆ่า renderer เก่าแล้ว spawn ใหม่ (~1–3 วิ)

**ทำไมไม่ใช้ libmpv ในโปรเซสเดียวทั้งแอป:** codec ที่พังจากไฟล์เสียจะลากทั้งแอปไปด้วย และโมดูโล่
"ห้าม crash" การแยกโปรเซสคือ安全保障ที่ถูกที่สุด

### 5.2 การคุยกัน (IPC)

- Named pipe ราย agent instance: `\\.\pipe\bim-wallpaper-<sid>`
- Frame: length-prefixed JSON (เริ่มด้วย JSON ล้วน — ง่าย debugging; ค่อยเปลี่ยนเป็น MessagePack ถ้าคอขวด)
- GUI เป็น client อย่างเดียว. agent ไม่เคยพึ่ง GUI
- ข้อความหลัก: `Hello`, `GetState`, `ImportVideos`, `Assign`, `SetSettings`, `Pause/Resume`, `GetMetrics`, `GetLogs`, `Shutdown`
- Event push จาก agent → GUI: `StateChanged`, `MonitorChanged`, `RendererCrashed`, `Metrics`

### 5.3 Renderer (V1: วิดีโอ)

- โหลด `libmpv-2.dll` (LGPL build) ในโปรเซสตัวเอง
- โหมด embed: สร้าง child HWND แล้วใช้ `wid` ของ mpv + `vo=gpu-next`, `gpu-api=d3d11`,
  `hwdec=d3d11va`, `--no-osc --no-input-default-bindings --idle=yes --loop-file=inf --mute=yes`
- ทางเลือกที่พิจารณาแล้วไม่เลือกใน V1: mpv render API (zero-copy ไปยัง swapchain ของเรา)
  — ต้องรอ API D3D11 ของ mpv ที่ยังไม่นิ่ง; `wid` embed คือทางที่พิสูจน์แล้วและเพียงพอ
- เพดานคุณภาพ: `--video-sync=display-resample` ปิด (กินไฟ), จำกัด fps 30/60 ตามการตั้งค่า
- **B ในอนาคต** = เพิ่ม `Source` trait ใน renderer: `MpvSource` (V1) / `WgpuSource` (B)
  ตัว renderer process, supervisor, IPC, GUI ไม่ต้องแก้

**โหมด spanning (ใน Settings, ปิดเป็นค่าเริ่มต้น):**

- renderer รับ mode: `Single { monitor }` หรือ `Span { virtual_rect }`
- โหมด Span: หน้าต่างเดียวขนาด = union ของทุกจอ (physical pixels), attach WorkerW ครั้งเดียว,
  วิดีโอสเกลแบบ Cover เต็ม rect → แต่ละจอเห็นเพียงส่วนของเฟรมเดียวกัน (พฤติกรรมที่ผู้ใช้คาดหวัง)
- ข้อจำกัดที่บอกผู้ใช้ตรง ๆ ในหน้า Settings: กำหนด wallpaper แยกจอไม่ได้, pause เป็นทั้งชุด,
  และจอแนวตั้ง/DPI ต่างกันจะเห็นสัดส่วนภาพไม่เท่ากัน (เป็นธรรมชาติของการพาดภาพเดียว)
- ถ้าสร้างหน้าต่างคลุมทุกจอไม่สำเร็จ → fallback กลับโหมดต่อจอ + log (ไม่มี dialog)

### 5.4 การไม่พัง (Crash & Leak policy) — ข้อกำหนดรายรายการ

| สถานการณ์ | พฤติกรรม |
|---|---|
| panic ในโค้ดเรา | `panic = "abort"` + panic hook เขียน log ก่อนตาย; process ตายเงียบ; supervisor restart |
| renderer ตาย (codec/ไฟล์เสีย) | agent เห็น process exit → backoff restart (1s, 2s, 5s, 10s, สูงสุด 30s, ไม่เกิน 5 ครั้ง/10 นาที) → ถ้าเกิน ให้หยุดจอนั้น + แจ้งใน GUI/log เท่านั้น (ไม่มี dialog) |
| agent ตาย | keeper เห็น handle ปิด → restart agent ภายใน ~1 วิ → agent spawn renderer ใหม่ทั้งหมด (จอดำสั้น ๆ ยอมรับได้) |
| session ตัด (RDP disconnect / สลับผู้ใช้) | pause ทันที (per-renderer) เพราะไม่มีใครเห็น; กลับมาแล้วค่อย resume — multi-session เต็มรูปแบบไม่อยู่ในขอบเขต |
| ไฟล์เดิมทำให้พังซ้ำ | หลัง crash 3 ครั้งจากไฟล์เดียวกัน → blacklist ไฟล์นั้น + ใช้ wallpaper สำรอง/พื้นหลังดำ + log |
| GPU driver reset (DXGI_ERROR_DEVICE_REMOVED) | ทิ้ง device, สร้างใหม่, โหลดไฟล์เดิมต่อจากเวลาที่ค้าง (จำ position) |
| Explorer รีสตาร์ท | ตรวจ `WM_*`/periodic probe ว่า parent ยังอยู่ ถ้าไม่ → re-attach WorkerW ใหม่ (ไม่ restart process) |
| ถอด/เสียบจอ, เปลี่ยน DPI | ฟัง `WM_DISPLAYCHANGE` + `WM_DPICHANGED` → agent reassign/สร้าง-ฆ่า renderer ตาม topology ใหม่ |
| sleep/resume, ล็อกจอ | `WM_POWERBROADCAST` → pause ก่อน, resume หลัง (มี grace 2 วินาที) |
| หน้าต่าง error ของ Windows | `SetErrorMode(SEM_FAILCRITICALERRORS|SEM_NOGPFAULTERRORBOX|SEM_NOOPENFILEERRORBOX)` ทุก process ก่อนทำอะไร |
| ไฟดับตอนเขียน config | atomic write: temp file + `FlushFileBuffers` + `ReplaceFile`; เก็บ `config.bak` 1 ชุด |
| log บวม | rolling รายวัน, เก็บ 7 วัน, เพดาน 50MB, เขียนแบบไม่ block render |
| RAM โต | ทุก renderer รายงาน RSS/VRAM ทุก 30 วิ; agent เตือนใน GUI เมื่อเกิน budget; cache thumbnail มีเพดาน LRU 300MB |

- ไม่มี `unwrap()`/`expect()` ในโค้ดที่รันยาว (อนุญาตเฉพาะตอน startup/config ที่มี fallback)
- clippy `-D warnings` + `unsafe` ต้องมี SAFETY comment ทุกบล็อก

### 5.5 นโยบายทรัพยากร (RAM/CPU/ไฟ)

- **นโยบายการหยุด (ต้องแยกให้ชัด เพราะเป็นสัญญากับผู้ใช้):**

| เหตุ | ทำอะไร | เหตุผล |
|---|---|---|
| เกม fullscreen | **pause decode + คาเฟรมสุดท้ายไว้** (renderer ยังอยู่, CPU/GPU ≈ 0) | resume เร็ว ไม่มีจอดำ; ค่าเริ่มต้นหยุดเฉพาะจอที่มีเกม (ตั้งค่า "หยุดทุกจอ" ได้) |
| ใช้แบตเตอรี่ | **teardown renderer** (คืน RSS/VRAM จริง) | ผู้ใช้คาดหวังประหยัดไฟจริง ไม่ใช่แค่หยุดวาด |
| ล็อกจอ / session ตัด | pause decode (คาเฟรมไว้) | จอดำอยู่แล้ว, resume ทันทีตอนปลดล็อก |
| จอปิด/นอน, หน้าต่างบังทั้งจอ | **ไม่รองรับใน V1** (ทำ best-effort ไม่ได้ฟรี และจะกิน CPU จากการ poll) | บันทึกเป็นข้อจำกัดที่รู้ตัว |

- fps cap: 30 (ค่าเริ่มต้น) / 60 / ตามวิดีโอ
- งบทรัพยากร (ตัวเลขบังคับ, วัดจากของจริง 2026-12-01): **RSS ≤ 260MB, VRAM ≤ 350MB ต่อ renderer 1 ตัว**
  - วัดจริง 1080p30 H.264, `vo=gpu-next` + `hwdec=d3d11va`: **RSS 225MB / VRAM 155MB / 30.0 fps** (ก่อนจูน 240MB)
  - งบ 120MB เดิม **ทำไม่ได้กับ libmpv** (240MB คือ baseline ของ decoder+renderer ไม่ใช่ leak — soak 60 นาทีไม่โต)
  - **โหมดหลายจอเริ่มต้น = renderer เดียวครอบ virtual desktop (spanning)** → หลายจอจ่าย ~225MB ครั้งเดียว ไม่ใช่ ×จำนวนจอ
  - โหมดแยกจอ (wallpaper ต่างกันต่อจอ) เป็น opt-in และ GUI ต้องเตือนเรื่อง RAM
- รองรับ 4K ได้ที่ fps ≤ 30; ถ้าเกินงบ VRAM → decode แบบ downscale อัตโนมัติ + แจ้งใน GUI
- 1 renderer ต่อจอที่ "มีคนดู" เท่านั้น (จอที่ปิดอยู่ = ไม่มี renderer)
- ห้าม cache เฟรมวิดีโอใน RAM (ปล่อย GPU)
- Thumbnail: สร้างครั้งเดียวตอน import ด้วย ffmpeg (หรือ mpv screenshot), เก็บเป็น JPEG 320px

### 5.6 GUI (Tauri 2)

- **งบ RAM ของ GUI ขณะเปิด: ≤ 200MB RSS** (ปิด = 0MB). ถ้า spike วัดได้เกิน 250MB → สลับไป egui
  (GUI เป็นแค่ IPC client จึงสลับได้โดยไม่กระทบ agent/renderer)

หน้าจอ:
1. **Home / Assign** — การ์ดต่อจอ: ชื่อจอ, ความละเอียด, wallpaper ปัจจุบัน, สถานะ (เล่น/หยุด/error), ปุ่มเปลี่ยน
2. **Library** — ตาราง/กริดวิดีโอ พร้อม thumbnail, ความยาว, ขนาดไฟล์, ป้าย "ไฟล์นี้ทำให้พัง" ถ้าเคย crash
   ลากไฟล์ใส่ได้, นำเข้าโฟลเดอร์ทั้งโฟลเดอร์ได้
3. **Settings** — เริ่มพร้อม Windows, หยุดเมื่อใช้แบต, หยุดเมื่อเกม fullscreen, fps cap, ภาษา, keeper on/off,
   **โหมดพาดหลายจอ (spanning)** + เลือกวิดีโอ + คำอธิบายข้อจำกัด (แยกจอไม่ได้, pause ทั้งชุด)
4. **Diagnostics** — fps ต่อจอ, RSS/VRAM ต่อ process, uptime, จำนวน crash/restart, ปุ่ม "คัดลอก log", log viewer (ท้าย 500 บรรทัด)

- UI ภาษาไทยเป็นค่าเริ่มต้น + อังกฤษ
- ธีมมืดค่าเริ่มต้น, ไม่มี modal dialog สำหรับ error — toast + ไปหน้า Diagnostics
- ไม่มี dialog ค้างรอ: ทุกคำสั่ง IPC มี timeout 3 วิ + สถานะ "กำลังเชื่อมต่อ" แทนการค้าง

### 5.7 Workspace layout

```
crates/
  core/       types: MonitorId, Wallpaper, Settings, IPC messages, config (serde)  [ไม่มี unsafe]
  ipc/        named pipe server/client, framing, timeouts
  agent/      main loop, tray, supervisor, health, config store, library
  renderer/   WorkerW attach, D3D11 window, libmpv wrapper, power events
  gui/        Tauri 2 app (frontend = Vite + Svelte หรือ React — ตัดสินตอนลงมือ)
  keeper/     watchdog จิ๋ว
  testkit/    soak test harness, metrics recorder
  ffmpeg-thumb/ (optional helper หรือเรียก ffmpeg.exe ตรง ๆ)
docs/
```

- `windows` crate (official) สำหรับ Win32/COM; `windows-sys` เฉพาะจุดที่ต้องการ
- `tracing` + `tracing-appender` สำหรับ log
- `serde` + `toml` สำหรับ config; `rusqlite` (bundled) สำหรับ library index? — **ไม่ใช้** V1:
  เก็บเป็น JSON ไฟล์เดียว + thumbnail เป็นไฟล์บนดิสก์ (library ไม่ใหญ่, ลด dependency)

---

## 6. Data model (ย่อ)

```rust
struct Settings {
  start_with_windows: bool,
  language: Lang,                // th | en
  fps_cap: FpsCap,               // 30 | 60 | Source
  pause_on_battery: bool,
  pause_on_fullscreen: bool,
  pause_on_lock: bool,
  keep_agent_alive: bool,        // keeper.exe
  spanning: bool,                // false = ต่อจอ (ค่าเริ่มต้น), true = วิดีโอเดียวคลุมทุกจอ
  fit: Fit,                      // Cover | Contain | Stretch | Original
}

struct Wallpaper {
  id: Uuid,
  path: PathBuf,
  title: String,
  duration_ms: Option<u64>,
  thumb: PathBuf,
  import_hash: String,           // กัน import ซ้ำ
  crash_count: u32,              // ใช้ blacklist
  blacklisted: bool,
  missing: bool,                 // ไฟล์ต้นทางหาย/ย้าย (ไม่ใช่ error — แค่ป้ายใน GUI)
}

struct Assignment {
  monitor: MonitorKey,           // ดู MonitorKey ด้านล่าง
  wallpaper: Option<Uuid>,
}

// ใช้เฉพาะโหมด spanning (Settings.spanning = true) — Assignment ต่อจอจะถูกเมิน
struct SpanSettings {
  wallpaper: Option<Uuid>,
}

// ลำดับการระบุตัวจอ (fallback ladder) — index ไม่ใช้เด็ดขาดเพราะสลับได้
struct MonitorKey {
  edid: Option<EdidId>,          // manufacturer + product + serial จาก EDID (ถ้าจอส่งมา)
  device_name: String,           // \\.\DISPLAYn (ใช้เมื่อไม่มี EDID)
  adapter_luid: u64,
}
```

Config path: `%APPDATA%\BIMWallpaper\config.toml`, `library.json`, `thumbs\`, `logs\`

---

## 7. แผนพิสูจน์ว่า "ไม่พัง" (verification)

1. **Prototype spike (ก่อนสร้างจริง):** พิสูจน์ 3 อย่างด้วยโค้ดทิ้ง
   - attach WorkerW ได้และรอดจากการ restart Explorer
   - libmpv embed ใน child HWND ได้ 60fps, decode เป็น hwdec จริง (ตรวจด้วย `mpv --msg-level`)
   - วัด RAM/VRAM จริง: 1 จอ 1080p30 → **วัดได้แล้ว 2026-12-01: RSS 225MB, VRAM 155MB, 30fps, ไม่โตใน 60 นาที**
   Decision (ผู้ใช้อนุมัติ): คง libmpv ไว้ ใช้โหมด spanning เป็นค่าเริ่มต้น และตั้งงบที่ 260MB แทนการเขียน renderer ใหม่ด้วย Media Foundation
2. **Soak test 72 ชม.**: `testkit` เก็บ RSS/VRAM/fps ทุก 10 นาที ลง CSV; เกณฑ์ผ่าน = RSS ไม่โตเกิน 5% ระหว่าง ชม.ที่ 2 กับ ชม.ที่ 72, ไม่มี crash ที่ไม่ถูกกู้
3. **Chaos tests:** kill renderer, kill agent, kill Explorer, ถอดจอจำลอง, GPU reset จำลอง (ถ้าทำได้), เขียน config พร้อมตัดไฟ, ไฟล์วิดีโอเสีย/ศูนย์ไบต์/โคเด็กประหลาด
4. **Definition of done ของ V1:**
   - ไม่มี dialog error เลยในทุก chaos test
   - renderer ตายครั้งแรก (transient) → wallpaper กลับมาเล่น **ภายใน 5 วิ**
   - ความล้มเหลวซ้ำ (ไฟล์เสีย / crash ถี่) → ยอมให้หยุดจอไว้ **แต่ต้อง** ขึ้นป้ายใน GUI + log, ไม่มี dialog
     (**กฎ backoff/blacklist ชนะกฎ 5 วิ เมื่อเกิดซ้ำ** — 5 วิใช้กับความล้มเหลวครั้งแรก/ชั่วคราวเท่านั้น)
   - agent ตาย → กลับมาเล่นภายใน 15 วิ
   - หลังทุกกรณี: ไม่มี process ค้าง, ไม่มีไฟล์ config/log เสียหาย, ไม่มี RAM ค้างคืน

---

## 8. สิ่งที่เหลือให้ผู้สร้างตัดสินเอง

- frontend framework (Svelte/React/Solid) และ design system
- จะเรียก ffmpeg.exe หรือใช้ crate สร้าง thumbnail
- โครงสร้าง IPC message ให้ละเอียด (อยู่ในแผน implement)
- วิธีแพ็กติดตั้ง (WiX/Inno/`cargo-wix`) และตำแหน่งติดตั้ง
- ชื่อผลิตภัณฑ์สุดท้าย (ตอนนี้ใช้ "BIM Wallpaper" ตามชื่อโฟลเดอร์)
- echo cancellation ของ mpv config: ค่าที่ละเอียด (`--demuxer-max-bytes`, cache sizes) จูนตอนวัดจริง

---

## 9. ความเสี่ยงที่รู้ตัว

| ความเสี่ยง | ผลกระทบ | ทางรับมือ |
|---|---|---|
| WorkerW เปลี่ยนพฤติกรรมใน Windows build ใหม่ | wallpaper ไม่ขึ้น | fallback bottom-most window + feature flag + ทดสอบบน Win10/Win11 |
| libmpv LGPL build หายาก / ต้อง build เอง | ขัดเวลาส่ง | เตรียม build script ของ mpv ไว้ตั้งแต่ต้น (หรือใช้ mpv.exe child แทน dll) |
| WebView2 บนเครื่องผู้ใช้ไม่มี | GUI เปิดไม่ได้ | ตรวจตอนติดตั้ง + มี fallback เปิดหน้าเว็บอธิบาย (Tauri มี bootstrapper) |
| HDR/จอผสม DPI ทำให้ภาพเบลอ/ผิดสัดส่วน | ภาพไม่สวย | ตั้ง `awareness = PerMonitorV2`, ทดสอบ 125%/150% |
| spanning บนจอ mixed-DPI/แนวตั้ง ภาพดูแปลก | ผู้ใช้เข้าใจผิดว่าเป็นบั๊ก | เขียนคำอธิบายใน Settings ตรง ๆ + ปุ่ม "ดูตัวอย่างก่อนใช้" (แสดง rect รวม) |
| ไฟล์วิดีโอ 4K กิน VRAM | จออื่นกระตุก | จำกัด resolution ตอน decode (`--vd-lavc-threads`, scale) + เตือนใน GUI |

---

## 10. คำตัดสินที่ตัดเองระหว่าง builder check (ตรวจทับได้)

รายการที่ reviewer ถามแล้วผมเลือกให้ — ไม่ต้องรอผู้ใช้ เว้นแต่จะขัดใจ:

1. **agent ตาย → ไม่ re-adopt renderer** ปล่อยให้ตายตาม Job Object แล้ว spawn ใหม่ (ง่าย, ไม่มี state ค้าง)
2. **งบ GUI = 200MB (เพดาน 250MB)** ถ้าเกินจึงค่อยสลับ egui
3. **spanning = opt-in ใน Settings (ปิดค่าเริ่มต้น)** — ทำเป็น renderer ตัวเดียวคลุม virtual desktop
   ไม่ใช่ sync หลาย renderer; ข้อจำกัดที่ยอมรับ: แยก wallpaper ต่อจอไม่ได้, pause ทั้งชุด,
   จอ mixed-DPI/แนวตั้งเห็นสัดส่วนไม่เท่ากัน
4. **import = อ้างอิงไฟล์เดิม** ไฟล์หายแค่ขึ้นป้าย missing
5. **pause policy** ตามตาราง §5.5 (เกม = คาเฟรม, แบต = teardown, ล็อก = คาเฟรม)
6. **งบ VRAM 350MB/จอ, 4K@30fps รองรับ**
7. **backoff/blacklist ชนะกฎ 5 วิ** เมื่อล้มเหลวซ้ำ
8. **MonitorKey ใช้ EDID ก่อน** แล้ว fallback เป็น device name + adapter LUID
9. **ไม่ทำ occlusion / จอดับ detection ใน V1** (ยอมรับเป็นข้อจำกัด)
10. **เกม fullscreen หยุดเฉพาะจอที่มีเกม** (มี setting ให้หยุดทั้งชุด)
11. **session ตัด/RDP → pause** multi-session เต็มรูปแบบไม่อยู่ในขอบเขต
12. **ไม่มี fallback wallpaper ที่ผู้ใช้เลือก** — จอที่ถูกหยุดเป็นสีดำ + ป้ายใน GUI/tray
