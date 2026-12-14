//! The in-game overlay: a transparent, always-on-top window over your game showing who's talking
//! in voice, mute and deafen buttons, and new DMs and mentions. It loads your server's `/overlay`
//! page, which gets its content from the main window through the app.
//!
//! Press the hotkey (Shift+` by default) to bring it up and click things; press it again and it
//! stays on screen but lets clicks through to the game while a game is running, or hides if not.
//!
//! This works with games in windowed or borderless-fullscreen mode. Exclusive fullscreen games draw
//! straight to the screen and hide every other window; showing over those needs code injected into
//! the game, which Phoenix doesn't do (it's fragile and anti-cheat systems flag it).

use crate::{bridge, settings};
use serde_json::json;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Mode {
    #[default]
    Hidden,
    /// On screen and clickable.
    Interactive,
    /// On screen, clicks go to the game.
    Passive,
}

#[derive(Default)]
pub struct Overlay {
    mode: Mutex<Mode>,
}

/// Make the (hidden) overlay window for this server.
pub fn create(app: &AppHandle, server: &Url) {
    if let Some(old) = app.get_webview_window("overlay") {
        let _ = old.destroy();
    }
    let Ok(url) = server.join("overlay") else {
        return;
    };
    let built = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::External(url))
        .title("Phoenix Connect overlay")
        .transparent(true)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .build();
    let Ok(w) = built else {
        return;
    };
    // Cover the main screen.
    if let Ok(Some(m)) = w.primary_monitor() {
        let _ = w.set_position(*m.position());
        let _ = w.set_size(*m.size());
    }
    let _ = w.set_ignore_cursor_events(true);
    // Some window systems show a window when it's moved or resized; keep it hidden until asked.
    let _ = w.hide();
}

fn set_mode(app: &AppHandle, mode: Mode) {
    let Some(w) = app.get_webview_window("overlay") else {
        return;
    };
    *app.state::<crate::AppState>().overlay.mode.lock().unwrap() = mode;
    match mode {
        Mode::Hidden => {
            let _ = w.hide();
        }
        Mode::Interactive => {
            let _ = w.set_ignore_cursor_events(false);
            let _ = w.show();
            let _ = w.set_focus();
        }
        Mode::Passive => {
            let _ = w.set_ignore_cursor_events(true);
            let _ = w.show();
        }
    }
    bridge::emit(
        app,
        "overlay",
        json!({ "type": "overlay_visible", "visible": mode == Mode::Interactive }),
    );
}

/// What the hotkey does.
pub fn next_mode(current: Mode, game_running: bool) -> Mode {
    match current {
        Mode::Hidden | Mode::Passive => Mode::Interactive,
        Mode::Interactive if game_running => Mode::Passive,
        Mode::Interactive => Mode::Hidden,
    }
}

pub fn toggle(app: &AppHandle) {
    let state = app.state::<crate::AppState>();
    let current = *state.overlay.mode.lock().unwrap();
    let next = next_mode(current, state.games.playing());
    set_mode(app, next);
}

/// Called when games start or stop: a passive overlay goes away with the game.
pub fn games_changed(app: &AppHandle, playing: bool) {
    let state = app.state::<crate::AppState>();
    let mode = *state.overlay.mode.lock().unwrap();
    if !playing && mode == Mode::Passive {
        set_mode(app, Mode::Hidden);
    }
}

pub fn register_hotkey(app: &AppHandle) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let key = settings::load(app).overlay_hotkey;
    let res = app
        .global_shortcut()
        .on_shortcut(key.as_str(), |app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                toggle(app);
            }
        });
    if let Err(e) = res {
        eprintln!("overlay hotkey {key} unavailable: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_cycle() {
        assert_eq!(next_mode(Mode::Hidden, false), Mode::Interactive);
        assert_eq!(next_mode(Mode::Interactive, false), Mode::Hidden);
        assert_eq!(next_mode(Mode::Interactive, true), Mode::Passive);
        assert_eq!(next_mode(Mode::Passive, true), Mode::Interactive);
    }
}
