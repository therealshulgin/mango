//! Mango's own updates, as the top bar offers them.

use crate::launcher::AppState;
use crate::self_update::{self, MangoUpdate};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn check_mango_update() -> Result<Option<MangoUpdate>, String> {
    self_update::check().await
}

#[tauri::command]
pub async fn install_mango_update() -> Result<MangoUpdate, String> {
    self_update::install().await
}

/// Starts the new version at once. Never during a game, whose play time Mango is counting, nor a
/// preparation, which would end with Mango.
#[tauri::command]
pub fn restart_mango(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let playing = state.running.lock().map(|running| !running.is_empty()).unwrap_or(true);
    if playing {
        return Err("SELF_UPDATE_GAME_RUNNING".into());
    }
    if crate::updater::is_preparing() {
        return Err("SELF_UPDATE_PREPARING".into());
    }
    self_update::restart(&app)
}
