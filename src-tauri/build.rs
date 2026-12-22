fn main() {
    println!("cargo:rerun-if-changed=../engine.config.json");
    println!("cargo:rerun-if-changed=../dist");
    tauri_build::build()
}
