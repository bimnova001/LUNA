//! Embed the LUNA icon into renderer.exe (Windows Task Manager / Explorer).
fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    let _ = embed_resource::compile("icon.ico", embed_resource::NONE);
}
