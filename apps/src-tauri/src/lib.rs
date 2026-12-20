//! Phoenix Connect for desktop (Windows, macOS, Linux) and mobile (Android, iOS).
//!
//! The app is a thin, fast shell around your Phoenix server's web app: on first run it asks for
//! your server's address, then loads that server's `/app` page. On top of the web app it adds what
//! a browser can't do:
//!
//! - **Desktop**: a tray icon, system notifications, an unread badge, `phoenix://` links,
//!   game detection, a local rich presence server for games (Discord's IPC protocol), and an
//!   in-game overlay on Shift+`.
//! - **Mobile**: system notifications, the unread badge and `phoenix://` links.
//!
//! Pages from your server can call the commands below; nothing else on the web can (see
//! `instance.rs`). The page side lives in `web/lib/native.ts`.

mod bridge;
mod instance;
mod settings;

#[cfg(desktop)]
mod games;
#[cfg(desktop)]
mod overlay;
#[cfg(desktop)]
mod rpc;

use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Everything the app keeps while running.
#[derive(Default)]
pub struct AppState {
    /// The overlay's latest content, pushed by the main window.
    pub overlay_state: Mutex<Value>,
    #[cfg(desktop)]
    pub games: games::Games,
    #[cfg(desktop)]
    pub overlay: overlay::Overlay,
}

fn platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "linux"
    }
}

#[tauri::command]
fn native_info(app: AppHandle) -> Value {
    let desktop = cfg!(desktop);
    json!({
        "platform": platform(),
        "version": app.package_info().version.to_string(),
        "desktop": desktop,
        "overlay": desktop,
        "overlay_hotkey": settings::load(&app).overlay_hotkey_label(),
        "game_detection": desktop,
        "rpc": desktop,
    })
}

#[tauri::command]
fn open_external(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let parsed = url::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https" | "mailto") {
        return Err("Only web and mail links can be opened.".into());
    }
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    // Phones (and macOS) ask the person once before the first notification.
    if let Ok(tauri_plugin_notification::PermissionState::Prompt)
    | Ok(tauri_plugin_notification::PermissionState::PromptWithRationale) =
        app.notification().permission_state()
    {
        let _ = app.notification().request_permission();
    }
    let title: String = title.chars().take(100).collect();
    let body: String = body.chars().take(300).collect();
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_badge(app: AppHandle, count: u32) {
    if let Some(w) = app.get_webview_window("main") {
        // Not every platform has badges (Windows doesn't); that's fine.
        let _ = w.set_badge_count((count > 0).then_some(count as i64));
    }
}

#[tauri::command]
fn overlay_push(app: AppHandle, app_state: tauri::State<AppState>, state: Value) {
    *app_state.overlay_state.lock().unwrap() = state.clone();
    bridge::emit(
        &app,
        "overlay",
        json!({ "type": "overlay_state", "state": state }),
    );
}

#[tauri::command]
fn overlay_pull(app_state: tauri::State<AppState>) -> Value {
    app_state.overlay_state.lock().unwrap().clone()
}

#[tauri::command]
fn overlay_action(app: AppHandle, action: String) {
    if action == "mute" || action == "deafen" {
        bridge::emit(
            &app,
            "main",
            json!({ "type": "overlay_action", "action": action }),
        );
    }
}

// Game commands exist everywhere so pages can call them; on phones they do nothing.

#[tauri::command]
fn set_detectable(app: AppHandle, list: Value) {
    #[cfg(desktop)]
    app.state::<AppState>().games.set_detectable(&app, list);
    #[cfg(mobile)]
    let _ = (app, list);
}

#[tauri::command]
fn get_registered_games(app: AppHandle) -> Value {
    #[cfg(desktop)]
    return json!(app.state::<AppState>().games.registered(&app));
    #[cfg(mobile)]
    {
        let _ = app;
        json!([])
    }
}

#[tauri::command]
fn set_registered_games(app: AppHandle, games: Value) {
    #[cfg(desktop)]
    app.state::<AppState>().games.set_registered(&app, games);
    #[cfg(mobile)]
    let _ = (app, games);
}

#[tauri::command]
fn running_games(app: AppHandle) -> Value {
    #[cfg(desktop)]
    return json!(app.state::<AppState>().games.running());
    #[cfg(mobile)]
    {
        let _ = app;
        json!([])
    }
}

#[tauri::command]
fn rescan_games(app: AppHandle) {
    #[cfg(desktop)]
    app.state::<AppState>().games.rescan(&app);
    #[cfg(mobile)]
    let _ = app;
}

#[tauri::command]
fn toggle_overlay(app: AppHandle) {
    #[cfg(desktop)]
    overlay::toggle(&app);
    #[cfg(mobile)]
    let _ = app;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg_attr(mobile, allow(unused_mut))]
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        // A second launch (or a phoenix:// link) focuses the running app instead.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            instance::show_main(app);
            if let Some(link) = argv.iter().find(|a| a.starts_with("phoenix://")) {
                bridge::emit(app, "main", json!({ "type": "deep_link", "url": link }));
            }
        }));
        builder = builder
            .plugin(tauri_plugin_window_state::Builder::new().build())
            .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    }

    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            native_info,
            instance::get_instance,
            instance::set_instance,
            instance::forget_instance,
            open_external,
            notify,
            set_badge,
            set_detectable,
            get_registered_games,
            set_registered_games,
            running_games,
            rescan_games,
            toggle_overlay,
            overlay_push,
            overlay_pull,
            overlay_action,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            instance::create_main_window(&handle)?;

            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let h = handle.clone();
                app.deep_link().on_open_url(move |event| {
                    for url in event.urls() {
                        instance::show_main(&h);
                        bridge::emit(
                            &h,
                            "main",
                            json!({ "type": "deep_link", "url": url.as_str() }),
                        );
                    }
                });
                #[cfg(all(desktop, not(target_os = "macos")))]
                let _ = app.deep_link().register_all();
            }

            #[cfg(desktop)]
            {
                instance::tray(&handle)?;
                overlay::register_hotkey(&handle);
                games::start(&handle);
                rpc::start(&handle);
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Phoenix Connect");
}
