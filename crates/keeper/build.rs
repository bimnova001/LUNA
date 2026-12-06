//! Embed the LUNA icon into keeper.exe (Windows Task Manager / Explorer).
fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    let _ = embed_resource::compile("icon.ico", embed_resource::NONE);
}
