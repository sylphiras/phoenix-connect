//! App settings kept in the app's config folder (`settings.json`). Not synced; per device.

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The overlay key, in Tauri's shortcut format.
    pub overlay_hotkey: String,
    /// Also answer on Discord's rich presence pipe (`discord-ipc-N`) when Discord isn't running,
    /// so games that only know Discord's protocol show up too.
    pub rpc_discord_compat: bool,
    /// Keep running in the tray when the window is closed.
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            overlay_hotkey: "Shift+Backquote".into(),
            rpc_discord_compat: false,
            close_to_tray: true,
        }
    }
}

impl Settings {
    /// "Shift+Backquote" as people write it: "Shift+`".
    pub fn overlay_hotkey_label(&self) -> String {
        self.overlay_hotkey.replace("Backquote", "`").replace(
            "CommandOrControl",
            if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            },
        )
    }
}

pub fn path(app: &AppHandle, name: &str) -> Option<std::path::PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(name))
}

pub fn read_json<T: for<'de> Deserialize<'de>>(app: &AppHandle, name: &str) -> Option<T> {
    let text = std::fs::read_to_string(path(app, name)?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_json<T: Serialize>(app: &AppHandle, name: &str, value: &T) {
    if let (Some(p), Ok(text)) = (path(app, name), serde_json::to_string_pretty(value)) {
        let _ = std::fs::write(p, text);
    }
}

pub fn load(app: &AppHandle) -> Settings {
    read_json(app, "settings.json").unwrap_or_else(|| {
        let s = Settings::default();
        write_json(app, "settings.json", &s);
        s
    })
}
