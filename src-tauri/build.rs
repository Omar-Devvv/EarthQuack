fn main() {
    // Declaring the app's commands here makes Tauri generate one permission per
    // command. A command is only callable from a window whose capability file
    // grants it (see capabilities/main.json), instead of being open to all.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_map",
            "get_snapshot",
            "set_feed",
            "refresh_now",
            "open_event",
        ]),
    ))
    .expect("failed to run tauri-build");
}
