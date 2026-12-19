//! A game's .ini settings, global graphics settings and the DLSS / FSR runtime vault.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{
    ApplyGraphicsResult, DllInfo, Dlss5ImportResult, Dlss5Status, GameEntry, GameGraphicsPreview,
    GlobalGraphicsConfig, RuntimeDeployResult, RuntimeOverview,
};
use crate::{config, enhancements, graphics, ini_editor, runtimes};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tauri::State;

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
    if an_emulator_runs(&state) {
        return Err("GAME_RUNNING".into());
    }
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    tokio::task::spawn_blocking(move || enhancements::dlss5::set_level(&level))
        .await
        .map_err(|e| e.to_string())?
}

fn an_emulator_runs(state: &AppState) -> bool {
    let running = lock_recover(&state.running);
    let lib = lock_recover(&state.library);
    lib.iter().any(|g| crate::emulation::library::is_emulated(g) && running.contains_key(&g.id))
}

#[tauri::command]
pub async fn import_dlss5_path(path: String) -> Result<Dlss5ImportResult, String> {
    if crate::emulation::switch_ini::is_unc_path(Path::new(&path)) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    tokio::task::spawn_blocking(move || enhancements::dlss5::import_from_path(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn clear_dlss5_vault(state: State<'_, AppState>) -> Result<Dlss5Status, String> {
    if an_emulator_runs(&state) {
        return Err("GAME_RUNNING".into());
    }
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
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
    state: State<'_, AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<ApplyGraphicsResult, String> {
    let (cfg, full_cfg) = if let Some(c) = override_cfg {
        let mut state_cfg = lock_recover(&state.config);
        let mut updated_cfg = state_cfg.clone();
        updated_cfg.global_graphics = c.clone();
        config::save_config(&updated_cfg)?;
        *state_cfg = updated_cfg.clone();
        (c, updated_cfg)
    } else {
        let state_cfg = lock_recover(&state.config).clone();
        (state_cfg.global_graphics.clone(), state_cfg)
    };
    let snapshot = lock_recover(&state.library).clone();
    let res = tokio::task::spawn_blocking(move || graphics::apply_to_library(&snapshot, &cfg))
        .await
        .map_err(|e| e.to_string())?;
    // Also immediately sync installed emulators so global graphics changes reach them on disk
    let _ = crate::emulation::apply_settings_to_installed(&full_cfg, None).await;
    Ok(res)
}

#[tauri::command]
pub fn set_game_use_global_graphics(
    state: State<AppState>,
    game_id: String,
    enabled: bool,
) -> Result<Vec<GameEntry>, String> {
    let mut lib = lock_recover(&state.library);
    if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
        entry.use_global_graphics = enabled;
    }
    config::save_library(&lib)?;
    Ok(lib.clone())
}
