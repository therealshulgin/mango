//! Closing Mango. With the settings open, what was changed there is kept first. While it prepares a
//! game, which would end with it, the player is asked.

use crate::updater;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::WebviewWindow;

/// The settings are open, with changes that may not be kept yet.
static TO_KEEP: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn settings_to_keep(some: bool) {
    TO_KEEP.store(some, Ordering::SeqCst);
}

/// Whether Mango, asked to close, has settings to keep first. Once: should the page not answer, or
/// refuse one of them, it closes the next time.
pub fn keeps_settings_first() -> bool {
    TO_KEEP.swap(false, Ordering::SeqCst)
}

/// The settings are kept: Mango closes, as it was asked to.
#[tauri::command]
pub fn close_again(window: WebviewWindow) {
    let _ = window.close();
}

/// The player would rather let the preparation end: Mango asks again the next time.
#[tauri::command]
pub fn stay_open() {
    updater::keep_preparing();
}

/// The player closes Mango all the same.
#[tauri::command]
pub fn close_mango(window: WebviewWindow) {
    let _ = window.destroy();
}
