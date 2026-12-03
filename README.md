# LUNA

วิดีโอเป็น wallpaper หลังไอคอนเดสก์ท็อปบน Windows — RAM ต่ำ, ไม่ crash, ไม่มี dialog error.

(เดิมชื่อ BIM Wallpaper; ชื่อ repo และแบรนด์แอปคือ **LUNA** ชื่อ crate/pipe/ไดเรกทอรีภายในยังเป็น `bim_*` เพื่อไม่ให้แตะตัวเชื่อมสถาปัตยกรรมเดิม)

- ดีไซน์: `docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md`
- แผน Phase 1: `docs/superpowers/plans/2026-12-01-renderer-core.md`
- แผน Phase 2: `docs/superpowers/plans/2026-12-01-agent-supervisor.md`

## Build

```powershell
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration tests ที่ต้องมี desktop จริงจะถูก `#[ignore]`:

```powershell
cargo test --workspace -- --ignored --test-threads=1
```

## โครงสร้าง

3 process: `gui` ↔ `agent.exe` (`LUNA agent`) → `renderer.exe` 1 ตัว/จอ + `keeper.exe` ปลุก agent; สร้างภายใต้ชื่อบาร์ `LUNA`.
