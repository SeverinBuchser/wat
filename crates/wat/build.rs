fn main() {
    println!("cargo:rerun-if-changed=icons/tray.png"); // include_image! embeds it, but cargo doesn't track that
    tauri_build::build()
}
