//! Closing Mango while it prepares a game. The preparation ends with it: the player is asked first.

use crate::updater;
use tauri::AppHandle;

/// The player would rather let the preparation end: Mango asks again the next time.
#[tauri::command]
pub fn stay_open() {
    updater::keep_preparing();
}

#[tauri::command]
pub fn close_mango(app: AppHandle) {
    app.exit(0);
}
