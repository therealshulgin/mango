//! System checks, game logs and the diagnostic report.

use crate::diagnostics;
use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{GameLogsResponse, SystemDiagnostics};
use tauri::State;

#[tauri::command]
pub async fn get_system_diagnostics() -> Result<SystemDiagnostics, String> {
    tokio::task::spawn_blocking(diagnostics::collect_system_diagnostics)
        .await
        .map_err(|e| e.to_string())
}

/// The makers of the PC's graphics cards: a build option made for one is checked only where it is there.
#[tauri::command]
pub async fn gpu_vendors() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(|| diagnostics::gpu_vendors().into_iter().map(String::from).collect())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn read_game_logs(
    state: State<'_, AppState>,
    game_id: String,
    file_path: Option<String>,
    max_lines: Option<usize>,
) -> Result<GameLogsResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let limit = max_lines.unwrap_or(400);
    tokio::task::spawn_blocking(move || {
        diagnostics::read_game_logs(&game, file_path.as_deref(), limit)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn build_diagnostic_report(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let global_gfx = lock_recover(&state.config).global_graphics.clone();
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || diagnostics::build_diagnostic_report(&game, &global_gfx))
        .await
        .map_err(|e| e.to_string())
}

/// The report of the last operation on a game, when it failed: ready for an issue, it names nobody.
#[tauri::command]
pub async fn failure_report(state: State<'_, AppState>, game_id: String) -> Result<String, String> {
    let failure = crate::updater::last_failure(&game_id).ok_or("NO_FAILURE")?;
    let game = lock_recover(&state.library).iter().find(|g| g.id == game_id).cloned();
    tokio::task::spawn_blocking(move || diagnostics::failure_report(&failure, game.as_ref()))
        .await
        .map_err(|e| e.to_string())
}
