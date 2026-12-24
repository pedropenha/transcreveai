//! Quitting without losing what a page has not stored yet.

use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// Tells the pages to store what is pending (the open note's text).
const CLOSING_EVENT: &str = "app://closing";

/// A local write takes a few milliseconds; the user never waits longer than
/// this for the app to quit.
const SAVE_GRACE: Duration = Duration::from_millis(400);

/// Quit after the pages had the time to store their text.
pub(crate) fn quit_after_saving(app: &AppHandle) {
    if let Err(e) = app.emit(CLOSING_EVENT, ()) {
        log::warn!("Failed to emit {CLOSING_EVENT}: {e}");
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SAVE_GRACE);
        app.exit(0);
    });
}
