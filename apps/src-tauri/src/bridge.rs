//! Telling a page something: the page listens with `window.addEventListener("phoenix-native", ...)`
//! (see `web/lib/native.ts`).

use serde_json::Value;
use tauri::{AppHandle, Manager};

/// Send an event to one window's page ("main" or "overlay").
pub fn emit(app: &AppHandle, window: &str, detail: Value) {
    let Some(w) = app.get_webview_window(window) else {
        return;
    };
    // JSON is valid JavaScript, so the payload can't break out of the call.
    let js = format!(
        "window.dispatchEvent(new CustomEvent('phoenix-native', {{ detail: {} }}));",
        detail
    );
    let _ = w.eval(&js);
}
