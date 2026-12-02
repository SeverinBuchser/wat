fn main() {
    // include_image! embeds the menu bar icons, but cargo doesn't track them.
    for icon in ["icons/tray.png", "icons/tray-linux-white.png", "icons/tray-linux-black.png"] {
        println!("cargo:rerun-if-changed={icon}");
    }
    tauri_build::build()
}
