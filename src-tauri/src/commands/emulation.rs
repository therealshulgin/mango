//! The emulators, as the settings and the games ask for them.

use crate::guards::lock_recover;
use crate::launcher::AppState;
use crate::models::{
    EmulatorSettingsConfig, EmulatorStatus, GameEntry, LichiiReleaseInfo, LinuxEnvironment,
};
use crate::{config, emulation};
use serde_json::Value;
use tauri::{AppHandle, State};

/// Installs a console's emulator when the player turns it on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(app: AppHandle, console: String) -> Result<(), String> {
    #[cfg(not(windows))]
    if console == "Switch 2" {
        emulation::engine::update_lichii_latest(&app).await?;
        return Ok(());
    }
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    let progress = format!("engine-{}", pin.id);
    emulation::install_engine(&app, &progress, pin.name, pin).await?;
    emulation::check_runtime(pin)?;
    // It may be made for a more recent Linux than this one: said now, not at the first game
    #[cfg(not(windows))]
    if console == "N64" {
        emulation::gopher64::list_controllers(&emulation::engine::exe_path(pin)).await?;
    }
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
    let cfg = lock_recover(&state.config).clone();
    tokio::task::spawn_blocking(move || {
        for (pin, custom_raw, prefer) in [
            (
                &emulation::engine::LICHII,
                cfg.emulator_settings.lichii.custom_exe.as_deref(),
                "lichii",
            ),
            (
                &emulation::engine::EDEN,
                cfg.emulator_settings.eden.custom_exe.as_deref(),
                "eden",
            ),
        ] {
            let dir = emulation::engine::engine_dir(pin);
            let custom = emulation::engine::resolve_custom_exe(custom_raw);
            if custom.is_some() || dir.is_dir() {
                let user = emulation::custom_or_managed_switch_user(custom.as_deref(), &dir);
                emulation::switch_ini::sync_keys_and_firmware(&user, &cfg.dump_dirs, prefer);
            }
        }
        emulation::list_emulator_statuses()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Checks `zortos293/Lichii` public GitHub releases for a newer Switch 2 build.
#[tauri::command]
pub async fn check_lichii_update() -> Result<LichiiReleaseInfo, String> {
    emulation::engine::check_lichii_latest().await
}

/// Checks public upstream GitHub releases for any GitHub-hosted emulator (`Switch 2`, `Wii U`, `N64`, `SNES`).
#[tauri::command]
pub async fn check_emulator_update(console: String) -> Result<LichiiReleaseInfo, String> {
    emulation::engine::check_engine_latest(&console).await
}

/// Returns per-game disk footprint (game/ROM, saves, mods, and shader cache).
#[tauri::command]
pub async fn get_game_storage_info(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<crate::models::GameStorageInfo, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || emulation::cache::inspect_game_storage(&game))
        .await
        .map_err(|e| e.to_string())
}

/// Purges only the per-game shader cache files/folders for `game_id` (refused while running).
#[tauri::command]
pub async fn clear_game_shader_cache(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<u64, String> {
    if lock_recover(&state.running).contains_key(&game_id) {
        return Err("GAME_RUNNING".into());
    }
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || emulation::cache::clear_shader_cache(&game))
        .await
        .map_err(|e| e.to_string())?
}

/// Downloads and installs the latest Lichii build from GitHub, preserving `user/` saves/keys/firmware.
#[tauri::command]
pub async fn update_lichii_engine(app: AppHandle) -> Result<LichiiReleaseInfo, String> {
    emulation::engine::update_lichii_latest(&app).await
}

/// Creates (if missing) and opens the Switch keys or firmware folder for `console` in the system file manager.
#[tauri::command]
pub fn open_emulator_folder(
    state: State<AppState>,
    console: String,
    kind: String,
) -> Result<(), String> {
    let cfg = lock_recover(&state.config);
    let (pin, custom_raw) = match console.as_str() {
        "Switch 2" => (
            &emulation::engine::LICHII,
            cfg.emulator_settings.lichii.custom_exe.as_deref(),
        ),
        "Switch" => (
            &emulation::engine::EDEN,
            cfg.emulator_settings.eden.custom_exe.as_deref(),
        ),
        _ => return Err(format!("EMU_ENGINE_FAILED|{console}")),
    };
    let dir = emulation::engine::engine_dir(pin);
    let custom = emulation::engine::resolve_custom_exe(custom_raw);
    let user = emulation::custom_or_managed_switch_user(custom.as_deref(), &dir);
    let target = match kind.as_str() {
        "keys" => emulation::switch_ini::keys_dir(&user),
        "firmware" => emulation::switch_ini::firmware_dir(&user),
        _ => user,
    };
    std::fs::create_dir_all(&target)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", target.display(), e))?;
    crate::system::open_folder(&target)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", target.display(), e))
}

/// Reports Linux/Steam Deck session state (Gamescope, Steam Deck, installed Steam Proton tools).
#[tauri::command]
pub async fn get_linux_environment() -> Result<LinuxEnvironment, String> {
    tokio::task::spawn_blocking(|| LinuxEnvironment {
        in_gamescope: crate::system::in_gamescope(),
        is_steam_deck: crate::system::is_steam_deck(),
        protons: crate::launcher::proton::detect_protons(),
    })
    .await
    .map_err(|e| e.to_string())
}
