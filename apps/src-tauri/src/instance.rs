//! Which Phoenix server the app talks to, and the main window that shows it.
//!
//! Phoenix is self-hosted, so the app asks for a server address on first run (the picker page in
//! `apps/ui`). After that, the main window loads `https://your-server/app`. Only pages from that
//! address may call the app's commands: they get a capability for that origin at runtime, and the
//! window refuses to navigate anywhere else (other links open in the system browser).

use crate::settings;
use serde::{Deserialize, Serialize};
use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

/// Commands pages from your server may call.
const SERVER_PERMISSIONS: &[&str] = &[
    "allow-native-info",
    "allow-get-instance",
    "allow-forget-instance",
    "allow-open-external",
    "allow-notify",
    "allow-set-badge",
    "allow-set-detectable",
    "allow-get-registered-games",
    "allow-set-registered-games",
    "allow-running-games",
    "allow-rescan-games",
    "allow-toggle-overlay",
    "allow-overlay-push",
    "allow-overlay-pull",
    "allow-overlay-action",
];

#[derive(Serialize, Deserialize)]
struct Saved {
    url: String,
}

/// The server's origin, e.g. `https://chat.example.com`.
pub fn current(app: &AppHandle) -> Option<Url> {
    let saved: Saved = settings::read_json(app, "instance.json")?;
    normalize(&saved.url).ok()
}

/// Accept "chat.example.com", "https://chat.example.com/app" and so on; keep only the origin.
pub fn normalize(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let with_scheme = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = Url::parse(&with_scheme)
        .map_err(|_| "That doesn't look like a web address.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("Use an http:// or https:// address.".into());
    }
    let mut origin = url.clone();
    origin.set_path("/");
    origin.set_query(None);
    origin.set_fragment(None);
    Ok(origin)
}

fn origin_string(url: &Url) -> String {
    url.origin().ascii_serialization()
}

/// The app's own bundled page (the server picker).
fn local_url() -> Url {
    let base = if cfg!(any(target_os = "windows", target_os = "android")) {
        "http://tauri.localhost/index.html"
    } else {
        "tauri://localhost/index.html"
    };
    Url::parse(base).expect("valid url")
}

fn is_local(url: &Url) -> bool {
    matches!(url.scheme(), "tauri" | "asset")
        || url.host_str() == Some("tauri.localhost")
        || url.host_str() == Some("localhost") && url.scheme() == "tauri"
}

/// Let pages from this server use the app's commands.
fn grant(app: &AppHandle, server: &Url) {
    let pattern = format!("{}/*", origin_string(server));
    let mut cap = CapabilityBuilder::new(format!("server-{}", origin_string(server)))
        .remote(pattern)
        .window("main")
        .window("overlay")
        .permission("core:default");
    for p in SERVER_PERMISSIONS {
        cap = cap.permission(*p);
    }
    if let Err(e) = app.add_capability(cap) {
        eprintln!("could not grant the server page access: {e}");
    }
}

pub fn create_main_window(app: &AppHandle) -> tauri::Result<()> {
    let server = current(app);
    if let Some(s) = &server {
        grant(app, s);
    }
    let start = match &server {
        Some(s) => WebviewUrl::External(s.join("app").expect("valid url")),
        None => WebviewUrl::App("index.html".into()),
    };
    let handle = app.clone();
    let builder = WebviewWindowBuilder::new(app, "main", start)
        .title("Phoenix Connect")
        .on_navigation(move |url| {
            // Stay on the bundled page or your server; open anything else in the browser.
            if is_local(url) {
                return true;
            }
            if let Some(s) = current(&handle) {
                if url.origin() == s.origin() {
                    return true;
                }
            }
            if matches!(url.scheme(), "http" | "https" | "mailto") {
                use tauri_plugin_opener::OpenerExt;
                let _ = handle.opener().open_url(url.as_str(), None::<&str>);
            }
            false
        });
    #[cfg(desktop)]
    let builder = builder
        .inner_size(1280.0, 800.0)
        .min_inner_size(400.0, 500.0)
        .resizable(true);
    let window = builder.build()?;

    #[cfg(desktop)]
    {
        let handle = app.clone();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if settings::load(&handle).close_to_tray {
                    api.prevent_close();
                    if let Some(w) = handle.get_webview_window("main") {
                        let _ = w.hide();
                    }
                }
            }
        });
        if let Some(s) = &server {
            crate::overlay::create(app, s);
        }
    }
    #[cfg(mobile)]
    let _ = window;
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        #[cfg(desktop)]
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[tauri::command]
pub fn get_instance(app: AppHandle) -> Option<String> {
    current(&app).map(|u| origin_string(&u))
}

/// Save the server (after the picker page checked it answers) and open it.
#[tauri::command]
pub fn set_instance(app: AppHandle, url: String) -> Result<String, String> {
    let server = normalize(&url)?;
    settings::write_json(
        &app,
        "instance.json",
        &Saved {
            url: origin_string(&server),
        },
    );
    grant(&app, &server);
    if let Some(w) = app.get_webview_window("main") {
        w.navigate(server.join("app").map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    }
    #[cfg(desktop)]
    crate::overlay::create(&app, &server);
    Ok(origin_string(&server))
}

/// Go back to the server picker.
#[tauri::command]
pub fn forget_instance(app: AppHandle) -> Result<(), String> {
    if let Some(p) = settings::path(&app, "instance.json") {
        let _ = std::fs::remove_file(p);
    }
    #[cfg(desktop)]
    if let Some(o) = app.get_webview_window("overlay") {
        let _ = o.destroy();
    }
    if let Some(w) = app.get_webview_window("main") {
        w.navigate(local_url()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The tray icon: open, switch server, quit.
#[cfg(desktop)]
pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let open = MenuItem::with_id(app, "open", "Open Phoenix Connect", true, None::<&str>)?;
    let overlay = MenuItem::with_id(
        app,
        "overlay",
        "Show or hide the game overlay",
        true,
        None::<&str>,
    )?;
    let switch = MenuItem::with_id(app, "switch", "Switch server…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &overlay, &switch, &sep, &quit])?;

    TrayIconBuilder::with_id("phoenix")
        .tooltip("Phoenix Connect")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "overlay" => crate::overlay::toggle(app),
            "switch" => {
                let _ = forget_instance(app.clone());
                show_main(app);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_addresses() {
        assert_eq!(
            normalize("chat.example.com").unwrap().as_str(),
            "https://chat.example.com/"
        );
        assert_eq!(
            normalize(" https://chat.example.com/app?x=1#y ")
                .unwrap()
                .as_str(),
            "https://chat.example.com/"
        );
        assert_eq!(
            normalize("http://192.168.1.5:8000").unwrap().as_str(),
            "http://192.168.1.5:8000/"
        );
        assert!(normalize("ftp://x.test").is_err());
        assert!(normalize("javascript:alert(1)").is_err());
    }
}
