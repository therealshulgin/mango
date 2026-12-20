//! A game's .ini settings, global graphics settings and the DLSS / FSR runtime vault.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{
    ApplyGraphicsResult, DllInfo, Dlss5ImportResult, Dlss5Status, GameEntry, GameGraphicsPreview,
    GlobalGraphicsConfig, GraphicsFailure, RuntimeDeployResult, RuntimeOverview,
};
use crate::{config, enhancements, graphics, ini_editor, runtimes};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn read_ini(
    state: State<'_, AppState>,
    path: String,
) -> Result<HashMap<String, String>, String> {
    let target = ensure_registered_ini_path(&state, &path)?;
    tokio::task::spawn_blocking(move || ini_editor::read_ini_map(&target))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn write_ini(
    state: State<'_, AppState>,
    path: String,
    updates: HashMap<String, String>,
) -> Result<(), String> {
    let target = ensure_registered_ini_path(&state, &path)?;
    tokio::task::spawn_blocking(move || ini_editor::write_ini_updates(&target, &updates))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn inspect_runtimes(state: State<'_, AppState>) -> Result<RuntimeOverview, String> {
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || runtimes::inspect_overview(&snapshot))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_runtime_dll(file_path: String) -> Result<DllInfo, String> {
    tokio::task::spawn_blocking(move || runtimes::import_dll_to_vault(Path::new(&file_path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_runtimes_from_library(state: State<'_, AppState>) -> Result<usize, String> {
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || runtimes::harvest_newest_from_library(&snapshot))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn deploy_runtimes_to_game(
    state: State<'_, AppState>,
    game_id: String,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<usize, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        runtimes::deploy_to_game(&game, include_dlss, include_dlssg, include_fsr)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn deploy_runtimes_all(
    state: State<'_, AppState>,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<RuntimeDeployResult, String> {
    let snapshot = lock_recover(&state.library).clone();
    let running_ids: HashSet<String> = lock_recover(&state.running).keys().cloned().collect();
    let busy_ids: HashSet<String> = lock_recover(busy_set()).clone();

    let eligible: Vec<GameEntry> = snapshot
        .into_iter()
        .filter(|g| !running_ids.contains(&g.id) && !busy_ids.contains(&g.id))
        .collect();

    tokio::task::spawn_blocking(move || {
        runtimes::deploy_to_all(&eligible, include_dlss, include_dlssg, include_fsr)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Takes a modified DLSS or FSR DLL the player brought out of the vault and of the games, each with the DLL it had before.
#[tauri::command]
pub async fn give_back_original_runtime(state: State<'_, AppState>, name: String) -> Result<usize, String> {
    let snapshot = lock_recover(&state.library).clone();
    let running_ids: HashSet<String> = lock_recover(&state.running).keys().cloned().collect();
    let busy_ids: HashSet<String> = lock_recover(busy_set()).clone();
    let idle: Vec<GameEntry> = snapshot.into_iter().filter(|g| !running_ids.contains(&g.id) && !busy_ids.contains(&g.id)).collect();
    tokio::task::spawn_blocking(move || runtimes::give_back_originals(&idle, &name)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn inspect_dlss5() -> Result<Dlss5Status, String> {
    tokio::task::spawn_blocking(enhancements::dlss5::inspect_status)
        .await
        .map_err(|e| e.to_string())
}

/// Switches an add-on of the DLSS 5 vault on or off, for the games started after.
#[tauri::command]
pub async fn set_dlss5_addon(id: String, enabled: bool) -> Result<Dlss5Status, String> {
    tokio::task::spawn_blocking(move || enhancements::dlss5::set_addon_enabled(&id, enabled))
        .await
        .map_err(|e| e.to_string())?
}

/// Sets how strongly DLSS 5 changes the picture, in every emulator, for the games started after. Not while one runs:
/// its settings, kept at its end, would take the place of these.
#[tauri::command]
pub async fn set_dlss5_level(state: State<'_, AppState>, level: String) -> Result<Dlss5Status, String> {
    let _at_rest = vault_at_rest(&state).await?;
    tokio::task::spawn_blocking(move || enhancements::dlss5::set_level(&level))
        .await
        .map_err(|e| e.to_string())?
}

fn an_emulator_runs(state: &AppState) -> bool {
    let running = lock_recover(&state.running);
    let lib = lock_recover(&state.library);
    lib.iter().any(|g| crate::emulation::library::is_emulated(g) && running.contains_key(&g.id))
}

/// The DLSS 5 vault, for a change of it, with no game near it as long as this is held. One being made ready, running, or
/// put away would get half of the change, and write its own settings over it as it ends: refused at once then, never
/// waited for (G-5, I-8).
async fn vault_at_rest(state: &AppState) -> Result<(Vec<GameOpGuard>, tokio::sync::MutexGuard<'static, ()>), String> {
    let in_use = || "DLSS5_VAULT_IN_USE".to_string();
    let mut engines = Vec::new();
    for engine in ["cemu", "dolphin", "eden", "gopher64", "lichii"] {
        engines.push(acquire_game_op(&format!("__engine__:{engine}")).map_err(|_| in_use())?);
    }
    if an_emulator_runs(state) {
        return Err(in_use());
    }
    Ok((engines, crate::emulation::ENGINE_LOCK.lock().await))
}

/// Takes what the player brings into the DLSS 5 vault, all of it together. Not while a game has the vault's files.
#[tauri::command]
pub async fn import_dlss5(state: State<'_, AppState>, paths: Vec<String>) -> Result<Dlss5ImportResult, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if paths.iter().any(|path| crate::emulation::switch_ini::is_unc_path(path)) {
        return Err("NETWORK_PATH".into());
    }
    let _at_rest = vault_at_rest(&state).await?;
    tokio::task::spawn_blocking(move || enhancements::dlss5::import_from_paths(&paths))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clear_dlss5_vault(state: State<'_, AppState>) -> Result<Dlss5Status, String> {
    let _at_rest = vault_at_rest(&state).await?;
    tokio::task::spawn_blocking(enhancements::dlss5::clear_vault)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn preview_global_graphics(
    state: State<'_, AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<Vec<GameGraphicsPreview>, String> {
    let cfg = match override_cfg {
        Some(c) => c,
        None => lock_recover(&state.config).global_graphics.clone(),
    };
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || graphics::preview_for_library(&snapshot, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn apply_global_graphics_all(
    app: AppHandle,
    state: State<'_, AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<ApplyGraphicsResult, String> {
    let cfg = if let Some(c) = override_cfg {
        let mut state_cfg = lock_recover(&state.config);
        let mut updated_cfg = state_cfg.clone();
        updated_cfg.global_graphics = c.clone();
        config::save_config(&updated_cfg)?;
        *state_cfg = updated_cfg;
        c
    } else {
        lock_recover(&state.config).global_graphics.clone()
    };
    let snapshot = lock_recover(&state.library).clone();
    let mut res = tokio::task::spawn_blocking(move || graphics::apply_to_library(&snapshot, &cfg))
        .await
        .map_err(|e| e.to_string())?;
    // The emulators installed get them too, and the player is told of one that could not, as of a game (EMU-02)
    let failed = crate::emulation::apply_settings_to_installed(&app, None).await.failed;
    res.errors.extend(failed.into_iter().map(|(engine, error)| GraphicsFailure { name: engine.to_string(), error }));
    Ok(res)
}

/// The game's own files follow at once, unless it is on: its sheet shows what it will start with.
#[tauri::command]
pub async fn set_game_use_global_graphics(
    state: State<'_, AppState>,
    game_id: String,
    enabled: bool,
) -> Result<Vec<GameEntry>, String> {
    let (game, lib) = state.change_library(|lib| {
        let entry = lib.iter_mut().find(|g| g.id == game_id);
        Ok(entry.map(|entry| {
            entry.use_global_graphics = enabled;
            entry.clone()
        }))
    })?;
    let plays = lock_recover(&state.running).contains_key(&game_id);
    if let Some(game) = game.filter(|_| !plays) {
        let graphics = lock_recover(&state.config).global_graphics.clone();
        tokio::task::spawn_blocking(move || graphics::apply_to_game(&game, &graphics)).await.map_err(|e| e.to_string())??;
    }
    Ok(lib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// G-5, I-8: the DLSS 5 vault is not changed while a game is made ready, plays or is put away: refused at once.
    #[tokio::test]
    async fn the_vault_changes_at_rest_only() {
        let state = AppState {
            config: Mutex::new(crate::config::default_config()),
            library: Mutex::new(Vec::new()),
            running: Arc::new(Mutex::new(HashMap::new())),
        };
        let starting = acquire_game_op("__engine__:eden").unwrap();
        assert_eq!(vault_at_rest(&state).await.err().as_deref(), Some("DLSS5_VAULT_IN_USE"));
        drop(starting);
        let held = vault_at_rest(&state).await.unwrap();
        // And no game starts meanwhile
        assert_eq!(acquire_game_op("__engine__:lichii").err().as_deref(), Some("GAME_BUSY"));
        drop(held);
        assert!(acquire_game_op("__engine__:lichii").is_ok());
    }
}
