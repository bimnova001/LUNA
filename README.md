# BIM Wallpaper

วิดีโอเป็น wallpaper หลังไอคอนเดสก์ท็อป — RAM ต่ำ, ไม่ crash, ไม่มี dialog error.

- ดีไซน์: `docs/superpowers/specs/2026-12-01-wallpaper-engine-design.md`
- แผน Phase 1: `docs/superpowers/plans/2026-12-01-renderer-core.md`

## Build

```powershell
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Integration tests ที่ต้องมี desktop จริงจะถูก `#[ignore]`:

```powershell
cargo test -p bim_renderer -- --ignored
```
