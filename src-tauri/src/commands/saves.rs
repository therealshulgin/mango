//! Mods and save backups.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{ModListResponse, SaveBackupInfo};
use crate::{artwork, backups, mods};
use std::path::Path;
use tauri::State;

#[tauri::command]
pub async fn list_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::list_game_mods(&game))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn set_mod_enabled(
    state: State<'_, AppState>,
    game_id: String,
    mod_name: String,
    enabled: bool,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::set_mod_enabled(&game, &mod_name, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn reorder_game_mods(
    state: State<'_, AppState>,
    game_id: String,
    ordered_names: Vec<String>,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::reorder_game_mods(&game, ordered_names))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_mod_from_path(
    state: State<'_, AppState>,
    game_id: String,
    source_path: String,
) -> Result<ModListResponse, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::install_mod_from_path(&game, Path::new(&source_path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_game_mod(
    state: State<'_, AppState>,
    game_id: String,
    mod_name: String,
) -> Result<ModListResponse, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::delete_game_mod(&game, &mod_name))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_save_backups(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || backups::list_save_backups(&game))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    label: Option<String>,
) -> Result<SaveBackupInfo, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::create_save_backup(&game, label.as_deref(), false)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn restore_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::restore_save_backup(&game, Path::new(&backup_path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn delete_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::delete_save_backup(&game, Path::new(&backup_path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn open_backups_folder(state: State<AppState>, game_id: String) -> Result<(), String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }
    let dir = backups::game_backups_dir(&game_id);
    if !dir.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
