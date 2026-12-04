fn main() {
    // `cargo test --workspace` must not require `npm run build` first.
    let dist = std::path::Path::new("ui").join("dist");
    if !dist.join("index.html").exists() {
        let _ = std::fs::create_dir_all(&dist);
        let _ = std::fs::write(
            dist.join("index.html"),
            "<!doctype html><html><body></body></html>",
        );
    }
    tauri_build::build();
}
