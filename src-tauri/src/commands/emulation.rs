//! The emulators, as the settings and the games ask for them.

use crate::guards::{ensure_game_and_engine_idle, lock_recover};
use crate::launcher::AppState;
use crate::models::{
    CemuGraphicPacksResponse, EmulatorSettingsConfig, EmulatorStatus, GameEntry, LichiiReleaseInfo,
    LinuxEnvironment, OrphanSwitchAddon, ProtonTestResult,
};
use crate::{config, emulation};
use serde_json::Value;
use std::path::PathBuf;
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
    {
        let mut lib = lock_recover(&state.library);
        if emulation::refresh_switch_library_paths(&mut lib, &updated_cfg) {
            let _ = config::save_library(&lib);
        }
    }
    emulation::apply_settings_to_installed(&updated_cfg, console.as_deref()).await
}

/// Saves per-game emulator setting overrides on a library entry (pass `None` to reset to global).
#[tauri::command]
pub fn set_game_emulator_overrides(
    state: State<AppState>,
    game_id: String,
    overrides: Option<Value>,
) -> Result<Vec<GameEntry>, String> {
    let cleaned = emulation::sanitize_emulator_overrides(overrides);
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
        for (console_name, pin, custom_raw, prefer) in [
            (
                "Switch 2",
                &emulation::engine::LICHII,
                cfg.emulator_settings.lichii.custom_exe.as_deref(),
                "lichii",
            ),
            (
                "Switch",
                &emulation::engine::EDEN,
                cfg.emulator_settings.eden.custom_exe.as_deref(),
                "eden",
            ),
        ] {
            let dir = emulation::engine::engine_dir(pin);
            let custom = emulation::engine::resolve_custom_exe(custom_raw);
            if custom.is_some() || dir.is_dir() {
                let user = emulation::switch_user_dir(console_name, custom.as_deref(), &dir);
                emulation::switch_ini::sync_keys_and_firmware(&user, &cfg.dump_dirs, prefer);
            }
        }
        emulation::list_emulator_statuses()
    })
    .await
    .map_err(|e| e.to_string())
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

/// Purges only the per-game shader cache files/folders for `game_id` (refused while running or busy).
#[tauri::command]
pub async fn clear_game_shader_cache(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<u64, String> {
    let _op_guards = crate::guards::ensure_game_and_engine_idle(&state, &game_id)?;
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
    let user = emulation::switch_user_dir(&console, custom.as_deref(), &dir);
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

fn switch_target_user_dir(
    cfg: &crate::models::MangoConfig,
    console: &str,
) -> Result<(PathBuf, Option<PathBuf>), String> {
    let (primary, sibling) = match console {
        "Switch 2" => (
            (
                "Switch 2",
                &emulation::engine::LICHII,
                cfg.emulator_settings.lichii.custom_exe.as_deref(),
            ),
            (
                "Switch",
                &emulation::engine::EDEN,
                cfg.emulator_settings.eden.custom_exe.as_deref(),
            ),
        ),
        "Switch" => (
            (
                "Switch",
                &emulation::engine::EDEN,
                cfg.emulator_settings.eden.custom_exe.as_deref(),
            ),
            (
                "Switch 2",
                &emulation::engine::LICHII,
                cfg.emulator_settings.lichii.custom_exe.as_deref(),
            ),
        ),
        _ => return Err(format!("EMU_ENGINE_FAILED|{console}")),
    };
    let p_dir = emulation::engine::engine_dir(primary.1);
    let p_custom = emulation::engine::resolve_custom_exe(primary.2);
    let p_user = emulation::switch_user_dir(primary.0, p_custom.as_deref(), &p_dir);

    let s_dir = emulation::engine::engine_dir(sibling.1);
    let s_custom = emulation::engine::resolve_custom_exe(sibling.2);
    let s_user = (s_custom.is_some() || s_dir.is_dir())
        .then(|| emulation::switch_user_dir(sibling.0, s_custom.as_deref(), &s_dir));
    Ok((p_user, s_user))
}

fn ensure_no_switch_running(state: &AppState) -> Result<(), String> {
    let switch_ids: Vec<String> = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .filter(|g| {
                g.adapter == crate::models::AdapterKind::Emulated
                    && (g.platform == "Switch" || g.platform == "Switch 2")
            })
            .map(|g| g.id.clone())
            .collect()
    };
    let running = lock_recover(&state.running);
    if switch_ids.iter().any(|id| running.contains_key(id)) {
        return Err("GAME_RUNNING".into());
    }
    Ok(())
}

/// Imports a player-selected `prod.keys` (or `title.keys`) file into the selected Switch emulator
/// and mirrors it to the sibling Switch engine if installed and missing keys.
#[tauri::command]
pub async fn import_switch_keys(
    state: State<'_, AppState>,
    console: String,
    source_path: String,
) -> Result<Vec<EmulatorStatus>, String> {
    ensure_no_switch_running(&state)?;
    let _lock = emulation::ENGINE_LOCK.lock().await;
    let cfg = lock_recover(&state.config).clone();
    let (primary_user, sibling_user) = switch_target_user_dir(&cfg, &console)?;
    let src = PathBuf::from(source_path);
    tokio::task::spawn_blocking(move || {
        emulation::switch_ini::import_keys_file(&src, &primary_user)?;
        if let Some(sib) = sibling_user {
            if !emulation::switch_ini::has_keys(&sib) {
                let _ = emulation::switch_ini::import_keys_file(&src, &sib);
            }
        }
        Ok::<Vec<EmulatorStatus>, String>(emulation::list_emulator_statuses())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Imports a Switch firmware `.zip` archive or `.nca` directory into the selected Switch emulator.
#[tauri::command]
pub async fn import_switch_firmware(
    state: State<'_, AppState>,
    console: String,
    source_path: String,
) -> Result<Vec<EmulatorStatus>, String> {
    ensure_no_switch_running(&state)?;
    let _lock = emulation::ENGINE_LOCK.lock().await;
    let cfg = lock_recover(&state.config).clone();
    let (primary_user, _) = switch_target_user_dir(&cfg, &console)?;
    let src = PathBuf::from(source_path);
    tokio::task::spawn_blocking(move || {
        emulation::switch_ini::import_firmware_source(&src, &primary_user)?;
        Ok::<Vec<EmulatorStatus>, String>(emulation::list_emulator_statuses())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lists all Cemu Graphic Packs matching the Wii U game's Title ID.
#[tauri::command]
pub async fn list_cemu_graphic_packs(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<CemuGraphicPacksResponse, String> {
    let title_id = {
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        game.rom
            .as_ref()
            .map(|r| r.game_code.clone())
            .filter(|s| !s.is_empty())
            .ok_or("INVALID_REQUEST")?
    };
    tokio::task::spawn_blocking(move || {
        let (cfg_dir, data_dir) = emulation::cemu_dirs();
        emulation::cemu::list_graphic_packs_in(&cfg_dir, &data_dir, &title_id)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Toggles one Cemu Graphic Pack inside Cemu's `settings.xml` while the Wii U engine is idle.
#[tauri::command]
pub async fn set_cemu_graphic_pack_enabled(
    state: State<'_, AppState>,
    game_id: String,
    filename: String,
    enabled: bool,
) -> Result<CemuGraphicPacksResponse, String> {
    let (game, _guards) = ensure_game_and_engine_idle(&state, &game_id)?;
    let title_id = game
        .rom
        .as_ref()
        .map(|r| r.game_code.clone())
        .filter(|s| !s.is_empty())
        .ok_or("INVALID_REQUEST")?;
    let _lock = emulation::ENGINE_LOCK.lock().await;
    tokio::task::spawn_blocking(move || {
        let (cfg_dir, data_dir) = emulation::cemu_dirs();
        emulation::cemu::set_graphic_pack_enabled_in(
            &cfg_dir,
            &data_dir,
            &title_id,
            &filename,
            enabled,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Scans configured dump folders for Switch 1 / Switch 2 Update or DLC dumps missing their base game.
#[tauri::command]
pub async fn list_orphan_switch_addons(
    state: State<'_, AppState>,
) -> Result<Vec<OrphanSwitchAddon>, String> {
    let dump_dirs = lock_recover(&state.config).dump_dirs.clone();
    tokio::task::spawn_blocking(move || emulation::library::find_orphan_switch_addons(&dump_dirs))
        .await
        .map_err(|e| e.to_string())
}

/// Diagnostic dry-check verifying Proton readiness for a Windows-only recomp on Linux / Steam Deck.
#[tauri::command]
pub async fn test_proton_launch(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<ProtonTestResult, String> {
    let (exe_path, preferred) = {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        (PathBuf::from(&game.exe_path), cfg.proton_path)
    };
    tokio::task::spawn_blocking(move || {
        let is_pe = crate::launcher::proton::is_windows_pe(&exe_path);
        let prefix = crate::launcher::proton::prefix_dir(&config::app_data_dir(), &game_id);
        let protons = crate::launcher::proton::detect_protons();
        let picked = crate::launcher::proton::pick_runtime(preferred.as_deref(), &protons);
        if !exe_path.is_file() {
            return ProtonTestResult {
                ok: false,
                is_windows_pe: is_pe,
                runtime_name: picked.as_ref().map(|r| r.name.clone()),
                runtime_path: picked.as_ref().map(|r| r.proton_script.clone()),
                prefix_dir: prefix.to_string_lossy().into_owned(),
                detail: "executable_missing".into(),
            };
        }
        if !is_pe {
            return ProtonTestResult {
                ok: true,
                is_windows_pe: false,
                runtime_name: picked.as_ref().map(|r| r.name.clone()),
                runtime_path: picked.as_ref().map(|r| r.proton_script.clone()),
                prefix_dir: prefix.to_string_lossy().into_owned(),
                detail: "native_binary".into(),
            };
        }
        let Some(rt) = picked else {
            return ProtonTestResult {
                ok: false,
                is_windows_pe: true,
                runtime_name: None,
                runtime_path: None,
                prefix_dir: prefix.to_string_lossy().into_owned(),
                detail: "proton_not_found".into(),
            };
        };
        let script_exists = PathBuf::from(&rt.proton_script).is_file();
        let prefix_writable = std::fs::create_dir_all(&prefix).is_ok();
        ProtonTestResult {
            ok: script_exists && prefix_writable,
            is_windows_pe: true,
            runtime_name: Some(rt.name),
            runtime_path: Some(rt.proton_script),
            prefix_dir: prefix.to_string_lossy().into_owned(),
            detail: if !script_exists {
                "proton_script_missing".into()
            } else if !prefix_writable {
                "prefix_not_writable".into()
            } else {
                "ready".into()
            },
        }
    })
    .await
    .map_err(|e| e.to_string())
}
