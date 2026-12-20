// Every command the pages may call. Tauri makes an `allow-<command>` permission for each; the
// built-in picker page and your Phoenix server's pages are each given only the ones they need.
const COMMANDS: &[&str] = &[
    "native_info",
    "get_instance",
    "set_instance",
    "forget_instance",
    "open_external",
    "notify",
    "set_badge",
    "set_detectable",
    "get_registered_games",
    "set_registered_games",
    "running_games",
    "rescan_games",
    "toggle_overlay",
    "overlay_push",
    "overlay_pull",
    "overlay_action",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
