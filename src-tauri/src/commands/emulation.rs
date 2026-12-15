//! The emulators, as the settings and the games ask for them.

use crate::guards::lock_recover;
use crate::launcher::AppState;
use crate::models::{EmulatorSettingsConfig, EmulatorStatus, GameEntry};
use crate::{config, emulation};
use serde_json::Value;
use tauri::{AppHandle, State};

/// Installs a console's emulator when the player turns it on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(app: AppHandle, console: String) -> Result<(), String> {
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    let progress = format!("engine-{}", pin.id);
    emulation::install_engine(&app, &progress, pin.name, pin).await?;
    emulation::check_runtime(pin)?;
    // It may be made for a more recent Linux than this one: said now, not at the first game
    #[cfg(not(windows))]
    emulation::gopher64::list_controllers(&emulation::engine::exe_path(pin)).await?;
    Ok(())
}

/// Installs the Visual C++ runtime a console's emulator needs, once the player agreed to.
#[cfg(windows)]
#[tauri::command]
pub async fn install_vcredist(app: AppHandle, engine: String) -> Result<(), String> {
    let pin = [&emulation::engine::DOLPHIN].into_iter().find(|pin| pin.name == engine);
    let pin = pin.ok_or_else(|| format!("EMU_ENGINE_FAILED|{engine}"))?;
    emulation::vcredist::install(&app, pin.vc_runtime).await
}

/// Live status of every supported emulator engine (installed, version, keys/firmware, config path).
#[tauri::command]
pub async fn get_emulator_statuses() -> Result<Vec<EmulatorStatus>, String> {
    tokio::task::spawn_blocking(emulation::list_emulator_statuses)
        .await
        .map_err(|e| e.to_string())
}

/// Saves Mango's emulator settings to `config.json` and immediately applies them to the on-disk
/// config files of every installed emulator (or `console` when specified).
#[tauri::command]
pub async fn save_emulator_settings(
    state: State<'_, AppState>,
    settings: EmulatorSettingsConfig,
    console: Option<String>,
) -> Result<Vec<String>, String> {
    let updated_cfg = {
        let mut cfg = lock_recover(&state.config);
        let mut next = cfg.clone();
        next.emulator_settings = settings;
        config::save_config(&next)?;
        *cfg = next.clone();
        next
    };
    emulation::apply_settings_to_installed(&updated_cfg, console.as_deref()).await
}

/// Saves per-game emulator setting overrides on a library entry (pass `None` to reset to global).
#[tauri::command]
pub fn set_game_emulator_overrides(
    state: State<AppState>,
    game_id: String,
    overrides: Option<Value>,
) -> Result<Vec<GameEntry>, String> {
    let cleaned = match overrides {
        Some(Value::Object(map)) if map.is_empty() => None,
        other => other,
    };
    let mut lib = lock_recover(&state.library);
    let entry = lib
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or("GAME_NOT_FOUND")?;
    entry.emulator_overrides = cleaned;
    config::save_library(&lib)?;
    Ok(lib.clone())
}

/// Auto-syncs Switch keys & firmware into installed Switch 1 (Eden) / Switch 2 (Lichii) engines
/// from configured dump folders and existing emulator installations, then returns refreshed statuses.
#[tauri::command]
pub async fn sync_switch_keys(state: State<'_, AppState>) -> Result<Vec<EmulatorStatus>, String> {
    let dump_dirs = lock_recover(&state.config).dump_dirs.clone();
    tokio::task::spawn_blocking(move || {
        #[cfg(windows)]
        {
            for (pin, prefer) in [(&emulation::engine::LICHII, "lichii"), (&emulation::engine::EDEN, "eden")] {
                let dir = emulation::engine::engine_dir(pin);
                if dir.is_dir() {
                    let user = dir.join("user");
                    emulation::switch_ini::sync_keys_and_firmware(&user, &dump_dirs, prefer);
                }
            }
        }
        #[cfg(not(windows))]
        let _ = dump_dirs;
        emulation::list_emulator_statuses()
    })
    .await
    .map_err(|e| e.to_string())
}
