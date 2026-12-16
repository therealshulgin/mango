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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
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
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        backups::delete_save_backup(&game, Path::new(&backup_path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_save_sync_status(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<crate::models::SaveSyncStatus, String> {
    let sync_dir = lock_recover(&state.config).save_sync_dir.clone();
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        let root = sync_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(Path::new);
        crate::save_sync::inspect_sync_status(&game, root)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn push_save_sync(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<crate::models::SaveSyncStatus, String> {
    let sync_dir = lock_recover(&state.config)
        .save_sync_dir
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or("SYNC_DIR_NOT_SET")?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        crate::save_sync::push_game_saves(&game, Path::new(&sync_dir))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn pull_save_sync(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<crate::models::SaveSyncStatus, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let sync_dir = lock_recover(&state.config)
        .save_sync_dir
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or("SYNC_DIR_NOT_SET")?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        crate::save_sync::pull_game_saves(&game, Path::new(&sync_dir))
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
        return Err("GAME_NOT_FOUND".into());
    }
    let dir = backups::game_backups_dir(&game_id);
    if !dir.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    crate::system::open_folder(&dir).map_err(|e| e.to_string())
}
