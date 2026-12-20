//! The emulators, as the settings and the games ask for them.

use crate::guards::{acquire_game_op, ensure_game_and_engine_idle, lock_recover, GameOpGuard};
use crate::launcher::AppState;
use crate::models::{
    AdapterKind, CemuGraphicPacksResponse, DumpVerifyResult, EmulatorSettingsConfig,
    EmulatorStatus, GameEntry, LinuxEnvironment, OrphanSwitchAddon,
    ProtonTestResult, SwitchAddonState,
};
use crate::{config, emulation};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

/// Serializes full-file streaming SHA-256 dump verifications so concurrent clicks cannot saturate disk I/O.
static VERIFY_DUMP_LOCK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Acquires both Switch engine op-locks (`__engine__:eden` then `__engine__:lichii` in canonical
/// alphabetical order), locks `ENGINE_LOCK`, and then asserts that no Switch 1 / Switch 2 game is
/// currently running. Prevents TOCTOU races between launching a game and mutating keys/firmware.
async fn lock_switch_engines_idle<'a>(
    state: &AppState,
) -> Result<(Vec<GameOpGuard>, tokio::sync::MutexGuard<'a, ()>), String> {
    let guards = vec![
        acquire_game_op("__engine__:eden")?,
        acquire_game_op("__engine__:lichii")?,
    ];
    let engine_lock = emulation::ENGINE_LOCK.lock().await;
    ensure_no_switch_running(state)?;
    Ok((guards, engine_lock))
}

/// Installs a console's emulator when the player turns it on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(
    app: AppHandle,
    #[cfg_attr(windows, allow(unused_variables))] state: State<'_, AppState>,
    console: String,
) -> Result<(), String> {
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    // Under Linux only gopher64 is Mango's own: the other emulators are the player's (Flatpak, AppImage or
    // their own program), found as a game starts. Their pins are Windows builds, never downloaded there
    #[cfg(not(windows))]
    if console != emulation::library::PLATFORM {
        let settings = lock_recover(&state.config).emulator_settings.clone();
        let found = tokio::task::spawn_blocking(move || emulation::list_emulator_statuses(&settings))
            .await
            .unwrap_or_default()
            .into_iter()
            .any(|s| s.console == console && s.installed);
        return if found { Ok(()) } else { Err(format!("EMU_LINUX_OWN|{}", pin.name)) };
    }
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
    let pin = emulation::needing_runtime(&engine).ok_or_else(|| format!("EMU_ENGINE_FAILED|{engine}"))?;
    emulation::vcredist::install(&app, pin.vc_runtime).await
}

/// Live status of every supported emulator engine (installed, version, keys/firmware, config path).
/// The keys found in the player's folders are handed to Mango's Switch emulators first: they are
/// there as soon as the folder is set, not only once a game has started.
#[tauri::command]
pub async fn get_emulator_statuses(state: State<'_, AppState>) -> Result<Vec<EmulatorStatus>, String> {
    let cfg = lock_recover(&state.config).clone();
    tokio::task::spawn_blocking(move || {
        emulation::hand_keys_to_own_switch_engines(&cfg.dump_dirs);
        emulation::list_emulator_statuses(&cfg.emulator_settings)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Saves Mango's emulator settings to `config.json` and immediately applies them to the on-disk
/// config files of every installed emulator (or `console` when specified).
#[tauri::command]
pub async fn save_emulator_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: EmulatorSettingsConfig,
    console: Option<String>,
) -> Result<Vec<String>, String> {
    let (updated_cfg, dlss5_again) = {
        let mut cfg = lock_recover(&state.config);
        let mut next = cfg.clone();
        next.emulator_settings = settings;
        config::save_config(&next)?;
        let switched_on = dlss5_switched_on(&cfg.emulator_settings, &next.emulator_settings);
        *cfg = next.clone();
        (next, switched_on)
    };
    for engine in dlss5_again {
        crate::enhancements::dlss5::try_again(engine);
    }
    {
        let mut lib = lock_recover(&state.library);
        if emulation::refresh_switch_library_paths(&mut lib, &updated_cfg) {
            let _ = config::save_library(&lib);
        }
    }
    let handed = emulation::apply_settings_to_installed(&app, console.as_deref()).await;
    handed.failed.into_iter().next().map_or(Ok(handed.consoles), |(_, error)| Err(error))
}

/// Each emulator's DLSS 5 switch.
fn dlss5_switches(s: &EmulatorSettingsConfig) -> [(&'static str, bool); 5] {
    [
        ("eden", s.eden.dlss5),
        ("lichii", s.lichii.dlss5),
        ("dolphin", s.dolphin.dlss5),
        ("cemu", s.cemu.dlss5),
        ("gopher64", s.gopher64.dlss5),
    ]
}

/// The emulators DLSS 5 was off for, and now is on.
fn dlss5_switched_on(before: &EmulatorSettingsConfig, after: &EmulatorSettingsConfig) -> Vec<&'static str> {
    let pairs = dlss5_switches(before).into_iter().zip(dlss5_switches(after));
    pairs.filter(|((_, was_on), (_, is_on))| !was_on && *is_on).map(|((engine, _), _)| engine).collect()
}

/// The emulator of `game`, when DLSS 5 was off for that game and is on with `after`, its own settings to come (I-5).
fn dlss5_on_again_for(game: &GameEntry, after: Option<&Value>, settings: &EmulatorSettingsConfig) -> Option<&'static str> {
    let engine = crate::guards::engine_op_key(game)?;
    let (engine, everywhere) = dlss5_switches(settings).into_iter().find(|(id, _)| engine.ends_with(&format!(":{id}")))?;
    let is_on = |own: Option<&Value>| own.and_then(|own| own.get("dlss5")).and_then(Value::as_bool).unwrap_or(everywhere);
    (!is_on(game.emulator_overrides.as_ref()) && is_on(after)).then_some(engine)
}

/// Saves per-game emulator setting overrides on a library entry (pass `None` to reset to global).
#[tauri::command]
pub fn set_game_emulator_overrides(
    state: State<AppState>,
    game_id: String,
    overrides: Option<Value>,
) -> Result<Vec<GameEntry>, String> {
    let cleaned = emulation::sanitize_emulator_overrides(overrides);
    let settings = lock_recover(&state.config).emulator_settings.clone();
    let (again, lib) = state.change_library(|lib| {
        let entry = lib.iter_mut().find(|g| g.id == game_id).ok_or("GAME_NOT_FOUND")?;
        let again = dlss5_on_again_for(entry, cleaned.as_ref(), &settings);
        entry.emulator_overrides = cleaned;
        Ok(again)
    })?;
    if let Some(engine) = again {
        crate::enhancements::dlss5::try_again(engine);
    }
    Ok(lib)
}

/// Auto-syncs Switch keys & firmware into installed Switch 1 (Eden) / Switch 2 (Lichii) engines
/// from configured dump folders and existing emulator installations, then returns refreshed statuses.
#[tauri::command]
pub async fn sync_switch_keys(state: State<'_, AppState>) -> Result<Vec<EmulatorStatus>, String> {
    let (_guards, _lock) = lock_switch_engines_idle(&state).await?;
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
                emulation::switch_ini::sync_keys_and_firmware(&user, &cfg.dump_dirs, prefer, true);
            }
        }
        emulation::list_emulator_statuses(&cfg.emulator_settings)
    })
    .await
    .map_err(|e| e.to_string())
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

/// Imports a player-selected `prod.keys`, `title.keys`, or `console.keys` file into the selected
/// Switch emulator and mirrors it to the sibling Switch engine if installed and missing that file,
/// or holding fewer of the same keys.
#[tauri::command]
pub async fn import_switch_keys(
    state: State<'_, AppState>,
    console: String,
    source_path: String,
) -> Result<Vec<EmulatorStatus>, String> {
    let src = PathBuf::from(source_path);
    if emulation::switch_ini::is_unc_path(&src) {
        return Err("NETWORK_PATH".into());
    }
    let (_guards, _lock) = lock_switch_engines_idle(&state).await?;
    let cfg = lock_recover(&state.config).clone();
    let (primary_user, sibling_user) = switch_target_user_dir(&cfg, &console)?;
    tokio::task::spawn_blocking(move || {
        let (target_name, _) = emulation::switch_ini::import_keys_file_named(&src, &primary_user)?;
        // The other Switch gets them too when it has none, or when they hold all of its keys and more
        if let Some(sib) = sibling_user {
            if emulation::switch_ini::improves(&src, &emulation::switch_ini::keys_dir(&sib).join(target_name)) {
                let _ = emulation::switch_ini::import_keys_file_named(&src, &sib);
            }
        }
        Ok::<Vec<EmulatorStatus>, String>(emulation::list_emulator_statuses(&cfg.emulator_settings))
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
    let src = PathBuf::from(source_path);
    if emulation::switch_ini::is_unc_path(&src) {
        return Err("NETWORK_PATH".into());
    }
    let (_guards, _lock) = lock_switch_engines_idle(&state).await?;
    let cfg = lock_recover(&state.config).clone();
    let (primary_user, _) = switch_target_user_dir(&cfg, &console)?;
    tokio::task::spawn_blocking(move || {
        emulation::switch_ini::import_firmware_source(&src, &primary_user)?;
        Ok::<Vec<EmulatorStatus>, String>(emulation::list_emulator_statuses(&cfg.emulator_settings))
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
        if game.adapter != AdapterKind::Emulated || game.platform != "Wii U" {
            return Err("INVALID_REQUEST".into());
        }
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
    if game.adapter != AdapterKind::Emulated || game.platform != "Wii U" {
        return Err("INVALID_REQUEST".into());
    }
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
    let (exe_path, preferred, use_proton) = {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        let item = game.repo.as_deref().and_then(crate::catalog::find_by_repo);
        let resolved_exe = item
            .as_ref()
            .and_then(|it| crate::recomp_setup::program(game, it))
            .unwrap_or_else(|| PathBuf::from(&game.exe_path));
        (resolved_exe, cfg.proton_path, cfg.use_proton)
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
        if !use_proton {
            return ProtonTestResult {
                ok: false,
                is_windows_pe: true,
                runtime_name: picked.as_ref().map(|r| r.name.clone()),
                runtime_path: picked.as_ref().map(|r| r.proton_script.clone()),
                prefix_dir: prefix.to_string_lossy().into_owned(),
                detail: "proton_disabled".into(),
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
        // Probe writability without creating an empty `proton-prefixes/<id>` folder on disk
        let probe_dir = if prefix.is_dir() {
            prefix.clone()
        } else if prefix.parent().is_some_and(Path::is_dir) {
            prefix.parent().unwrap().to_path_buf()
        } else {
            config::app_data_dir()
        };
        let probe_file =
            probe_dir.join(format!(".mango-write-probe-{}", uuid::Uuid::new_v4().simple()));
        let prefix_writable = std::fs::write(&probe_file, b"")
            .map(|_| {
                let _ = std::fs::remove_file(&probe_file);
                true
            })
            .unwrap_or(false);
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

fn switch_game_config_and_tid(
    cfg: &crate::models::MangoConfig,
    game: &GameEntry,
) -> Result<(PathBuf, u64), String> {
    let (pin, custom_raw) = match game.platform.as_str() {
        "Switch 2" => (
            &emulation::engine::LICHII,
            cfg.emulator_settings.lichii.custom_exe.as_deref(),
        ),
        "Switch" => (
            &emulation::engine::EDEN,
            cfg.emulator_settings.eden.custom_exe.as_deref(),
        ),
        _ => return Err("INVALID_REQUEST".into()),
    };
    let code = game
        .rom
        .as_ref()
        .map(|r| r.game_code.trim())
        .filter(|s| !s.is_empty())
        .ok_or("INVALID_REQUEST")?;
    let tid = u64::from_str_radix(code, 16)
        .ok()
        .filter(|&n| n != 0)
        .ok_or("INVALID_REQUEST")?;
    let dir = emulation::engine::engine_dir(pin);
    let custom = emulation::engine::resolve_custom_exe(custom_raw);
    let cfg_path = emulation::switch_config_path(&game.platform, custom.as_deref(), &dir);
    Ok((cfg_path, tid))
}

/// Reads whether Switch Update and DLC addons are enabled for `game_id` in `qt-config.ini`.
#[tauri::command]
pub async fn get_switch_addon_state(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<SwitchAddonState, String> {
    let (cfg_path, tid) = {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        switch_game_config_and_tid(&cfg, game)?
    };
    tokio::task::spawn_blocking(move || {
        let ini = emulation::switch_ini::QtIni::load_or_empty(&cfg_path);
        let disabled = emulation::switch_ini::get_disabled_addons(&ini, tid);
        SwitchAddonState {
            update_enabled: !disabled.iter().any(|s| s == "Update"),
            dlc_enabled: !disabled.iter().any(|s| s == "DLC"),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Enables or disables Switch `"Update"` or `"DLC"` addons for `game_id` inside `qt-config.ini`
/// without moving or deleting dump files.
#[tauri::command]
pub async fn set_switch_addon_enabled(
    state: State<'_, AppState>,
    game_id: String,
    addon: String,
    enabled: bool,
) -> Result<SwitchAddonState, String> {
    let token = match addon.as_str() {
        "Update" | "update" => "Update",
        "DLC" | "dlc" => "DLC",
        _ => return Err("INVALID_REQUEST".into()),
    };
    let (game, _guards) = ensure_game_and_engine_idle(&state, &game_id)?;
    let cfg = lock_recover(&state.config).clone();
    let (cfg_path, tid) = switch_game_config_and_tid(&cfg, &game)?;
    let _lock = emulation::ENGINE_LOCK.lock().await;
    tokio::task::spawn_blocking(move || {
        let mut ini = emulation::switch_ini::QtIni::load_for_write(&cfg_path)?;
        emulation::switch_ini::set_disabled_addon(&mut ini, tid, token, !enabled);
        config::write_atomic(&cfg_path, ini.render().as_bytes())?;
        let disabled = emulation::switch_ini::get_disabled_addons(&ini, tid);
        Ok::<SwitchAddonState, String>(SwitchAddonState {
            update_enabled: !disabled.iter().any(|s| s == "Update"),
            dlc_enabled: !disabled.iter().any(|s| s == "DLC"),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whether a cartridge's game, when it is in an archive, unpacks to what the archive says of it (N-12).
fn packed_whole(path: &std::path::Path) -> bool {
    use crate::dumps::archives::{is_archive, GameFile};
    !is_archive(path) || GameFile::at(path).is_some_and(|game| game.all().is_some())
}

fn verify_dump_on_disk(platform: &str, path: &std::path::Path) -> DumpVerifyResult {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let Ok(link_meta) = std::fs::symlink_metadata(path) else {
        return DumpVerifyResult {
            ok: false,
            size_bytes: 0,
            sha256: None,
            format: "missing".into(),
            detail: "missing".into(),
        };
    };
    if link_meta.file_type().is_symlink() {
        return DumpVerifyResult {
            ok: false,
            size_bytes: 0,
            sha256: None,
            format: "symlink".into(),
            detail: "read_failed".into(),
        };
    }

    if link_meta.is_dir() {
        let ok = match platform {
            "Switch" | "Switch 2" => {
                crate::dumps::npdm_program_id(path).is_some()
                    || path.join("exefs").join("main.npdm").is_file()
                    || path.join("romfs").is_dir()
            }
            "Wii U" => crate::dumps::wiiu::folder_title(path).is_some(),
            _ => false,
        };
        let size_bytes: u64 = walkdir::WalkDir::new(path)
            .follow_links(false)
            .into_iter()
            .take(20_000)
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum();
        return DumpVerifyResult {
            ok,
            size_bytes,
            sha256: None,
            format: "extracted".into(),
            detail: if ok { "valid_extracted".into() } else { "invalid_header".into() },
        };
    }

    let size_bytes = link_meta.len();
    if size_bytes == 0 {
        return DumpVerifyResult {
            ok: false,
            size_bytes: 0,
            sha256: None,
            format: "file".into(),
            detail: "empty".into(),
        };
    }

    let Ok(mut file) = std::fs::File::open(path) else {
        return DumpVerifyResult {
            ok: false,
            size_bytes,
            sha256: None,
            format: "file".into(),
            detail: "read_failed".into(),
        };
    };
    let mut head = [0u8; 0x200];
    let n_head = file.read(&mut head).unwrap_or(0);
    let h = &head[..n_head];
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_zip = h.starts_with(b"PK\x03\x04");
    let is_7z = h.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]);

    let (header_ok, format) = match platform {
        "Switch" | "Switch 2" => match ext.as_str() {
            "nsp" => (h.starts_with(b"PFS0"), "NSP"),
            "nsz" => (h.starts_with(b"PFS0"), "NSZ"),
            "xci" => (h.len() >= 0x104 && &h[0x100..0x104] == b"HEAD", "XCI"),
            "xcz" => (h.len() >= 0x104 && &h[0x100..0x104] == b"HEAD", "XCZ"),
            "nup" => (crate::nup::title_ids(path).is_some(), "NUP"),
            "nx" => (h.starts_with(b"NX"), "NX"),
            _ => {
                if h.starts_with(b"PFS0") {
                    (true, "NSP")
                } else if h.len() >= 0x104 && &h[0x100..0x104] == b"HEAD" {
                    (true, "XCI")
                } else if h.starts_with(b"HFS0") {
                    (true, "HFS0")
                } else {
                    (false, "Switch")
                }
            }
        },
        "Wii U" => match ext.as_str() {
            "wua" => (
                crate::dumps::wiiu::archive_titles(path).is_some_and(|t| !t.is_empty()),
                "WUA",
            ),
            "wux" => (h.starts_with(b"WUX0"), "WUX"),
            "wud" => (size_bytes >= 0x10000, "WUD"),
            "rpx" => (
                crate::dumps::wiiu::game_folder(path)
                    .and_then(crate::dumps::wiiu::folder_title)
                    .is_some(),
                "RPX",
            ),
            _ => (false, "Wii U"),
        },
        "GameCube" | "Wii" => {
            if h.starts_with(b"RVZ\x01") {
                (true, "RVZ")
            } else if h.starts_with(b"WIA\x01") {
                (true, "WIA")
            } else if h.starts_with(b"WBFS") {
                (true, "WBFS")
            } else if h.starts_with(b"CISO") {
                (true, "CISO")
            } else if h.starts_with(&[0x01, 0xC0, 0x0B, 0xB1]) {
                (true, "GCZ")
            } else if h.len() >= 0x20
                && (&h[0x1C..0x20] == &[0xC2, 0x33, 0x9F, 0x3D]
                    || &h[0x18..0x1C] == &[0x5D, 0x1C, 0x9E, 0xA3])
            {
                (true, "ISO")
            } else if is_zip || is_7z {
                (crate::dumps::discs::read_any_disc(path).is_some(), "Archive")
            } else {
                (false, "Disc")
            }
        }
        "N64" => {
            let n64_magic = matches!(
                h.get(..4),
                Some([0x80, 0x37, 0x12, 0x40] | [0x37, 0x80, 0x40, 0x12] | [0x40, 0x12, 0x37, 0x80])
            );
            (n64_magic || ((is_zip || is_7z) && emulation::rom::read_header(path).is_some() && packed_whole(path)), "N64")
        }
        "SNES" => (emulation::snes::read_header(path).is_some() && packed_whole(path), "SNES"),
        "NES" => (emulation::nes::is_whole_dump(path), "NES"),
        _ => (size_bytes > 0, "ROM"),
    };

    if !header_ok {
        return DumpVerifyResult {
            ok: false,
            size_bytes,
            sha256: None,
            format: format.into(),
            detail: "invalid_header".into(),
        };
    }

    // Stream SHA-256 hash of the entire file (reusing the already-read header chunk)
    let mut hasher = Sha256::new();
    hasher.update(h);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => {
                return DumpVerifyResult {
                    ok: false,
                    size_bytes,
                    sha256: None,
                    format: format.into(),
                    detail: "read_failed".into(),
                };
            }
        }
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }

    DumpVerifyResult {
        ok: true,
        size_bytes,
        sha256: Some(hex),
        format: format.into(),
        detail: "valid".into(),
    }
}

/// What the library keeps of a dump just verified, in `RomRef::sha256`. Gopher64 names an N64 game's
/// saves after the SHA-256 of its ROM in .z64 order, which is not the file's own for a .v64, a .n64
/// or an archive: kept, the file's left the game's backups and shared saves without any save. Those
/// take the right one from the ROM.
fn hash_to_keep(platform: &str, verified: &DumpVerifyResult) -> Option<String> {
    verified.sha256.clone().filter(|_| verified.ok && platform != emulation::library::PLATFORM)
}

/// Verifies an emulated game's dump file (presence, console header magic, streaming SHA-256)
/// and caches the computed SHA-256 on `game.rom.sha256` in `library.json`.
#[tauri::command]
pub async fn verify_game_dump(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<DumpVerifyResult, String> {
    let _op_guard = acquire_game_op(&game_id)?;
    let _permit = VERIFY_DUMP_LOCK
        .try_acquire()
        .map_err(|_| "GAME_BUSY".to_string())?;

    let (platform, rom_path, snapshot, dump_dirs) = {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        if game.adapter != AdapterKind::Emulated {
            return Err("INVALID_REQUEST".into());
        }
        let rom = game.rom.as_ref().ok_or("EMU_ROM_MISSING")?;
        (
            game.platform.clone(),
            PathBuf::from(&rom.path),
            (rom.path.clone(), rom.size, rom.modified),
            cfg.dump_dirs,
        )
    };

    // Enforce confinement to configured dump folders (allowing user-configured NAS/UNC dump dirs
    // while blocking symlink escapes and arbitrary paths from tampered library.json entries).
    let matching_roots: Vec<PathBuf> = dump_dirs
        .iter()
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .filter(|root| crate::scanner::path_within(&rom_path, root))
        .collect();
    if matching_roots.is_empty() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if let Ok(meta) = std::fs::symlink_metadata(&rom_path) {
        if meta.file_type().is_symlink() {
            return Err("PATH_NOT_ALLOWED".into());
        }
        if !matching_roots
            .iter()
            .any(|root| crate::guards::stays_in_root_on_disk(&rom_path, root))
        {
            return Err("PATH_NOT_ALLOWED".into());
        }
    }

    let result = tokio::task::spawn_blocking(move || {
        let verified = verify_dump_on_disk(&platform, &rom_path);
        let kept = hash_to_keep(&platform, &verified);
        (verified, kept)
    })
    .await
    .map_err(|e| e.to_string())?;
    let (result, kept) = result;

    if result.ok {
        if let Some(hash) = &kept {
            let mut lib = lock_recover(&state.library);
            if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
                if let Some(rom) = entry.rom.as_mut() {
                    if (rom.path.as_str(), rom.size, rom.modified)
                        == (snapshot.0.as_str(), snapshot.1, snapshot.2)
                    {
                        rom.sha256 = Some(hash.clone());
                        let _ = config::save_library(&lib);
                    }
                }
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// I-5, G-9: DLSS 5 off everywhere, switched off then on again for one game, is tried again in its emulator.
    #[test]
    fn dlss5_switched_on_again_for_one_game_is_tried_again() {
        let mut settings = EmulatorSettingsConfig::default();
        settings.eden.dlss5 = false;
        let game = |platform: &str, own: Option<Value>| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "g", "name": "G", "platform": platform, "adapter": "emulated", "install_dir": "", "data_dir": "", "exe_path": "",
                "launch_args": [], "launch_env": {}, "accent_color": "#000000", "playtime_seconds": 0, "settings_schema": [],
                "prepare_args": [], "manual": false, "hidden": false, "emulator_overrides": own,
            }))
            .unwrap()
        };
        let (on, off) = (serde_json::json!({ "dlss5": true }), serde_json::json!({ "dlss5": false }));
        assert_eq!(dlss5_on_again_for(&game("Switch", Some(off.clone())), Some(&on), &settings), Some("eden"));
        assert_eq!(dlss5_on_again_for(&game("Switch", None), Some(&on), &settings), Some("eden"));
        assert_eq!(dlss5_on_again_for(&game("Switch", Some(on.clone())), Some(&on), &settings), None, "on already");
        assert_eq!(dlss5_on_again_for(&game("Switch", Some(on.clone())), None, &settings), None);
        settings.eden.dlss5 = true;
        assert_eq!(dlss5_on_again_for(&game("Switch", Some(off)), None, &settings), Some("eden"), "back to the setting of all");
        assert_eq!(dlss5_on_again_for(&game("SNES", None), Some(&on), &settings), None, "ares has none");
    }

    #[test]
    fn verifying_an_n64_dump_keeps_the_saves_found() {
        // A .v64 ROM, its bytes swapped two by two, as in many collections
        let dir = std::env::temp_dir().join(format!("mango-verify-v64-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("gopher64/portable_data/data/saves");
        std::fs::create_dir_all(&saves).unwrap();
        let mut z64 = vec![0u8; 0x2000];
        z64[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        z64[0x20..0x2D].copy_from_slice(b"SUPER MARIO64");
        let v64: Vec<u8> = z64.chunks_exact(2).flat_map(|pair| [pair[1], pair[0]]).collect();
        let rom = dir.join("Super Mario 64 (Europe).v64");
        std::fs::write(&rom, &v64).unwrap();
        let named_after = emulation::rom::sha256_z64(&rom).unwrap();
        std::fs::write(saves.join(format!("SUPER MARIO64-{named_after}.eep")), b"120 stars").unwrap();

        let verified = verify_dump_on_disk("N64", &rom);
        assert!(verified.ok && verified.sha256.is_some());
        let id = format!("n64-{}", &uuid::Uuid::new_v4().simple().to_string()[..16]);
        let game: GameEntry = serde_json::from_value(serde_json::json!({
            "id": id, "name": "Super Mario 64", "platform": "N64", "adapter": "emulated",
            "install_dir": dir.join("gopher64"), "data_dir": dir.join("gopher64"), "exe_path": "",
            "launch_args": [], "launch_env": {}, "saves_dir": saves, "accent_color": "#E4000F",
            "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            "rom": { "path": rom, "game_code": "NSME", "sha256": hash_to_keep("N64", &verified) },
        }))
        .unwrap();
        let backup = crate::backups::create_save_backup(&game, None, false).map(|_| ());
        // Another console's dump keeps the file's own
        let gamecube = verify_dump_on_disk("GameCube", &rom);
        let _ = std::fs::remove_dir_all(crate::backups::game_backups_dir(&id));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(backup, Ok(()), "the save named after the ROM is still found");
        assert_eq!(hash_to_keep("GameCube", &verified), verified.sha256);
        assert_eq!(hash_to_keep("GameCube", &gamecube), None, "not a disc: nothing kept");
    }

    #[test]
    fn verify_dump_validates_headers_and_computes_sha256() {
        let dir = std::env::temp_dir().join(format!("mango-verify-dump-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let nsp = dir.join("game.nsp");
        std::fs::write(&nsp, b"PFS0\0\0\0\0\0\0\0\0\0\0\0\0payload").unwrap();
        let res = verify_dump_on_disk("Switch", &nsp);
        assert!(res.ok);
        assert_eq!(res.format, "NSP");
        assert_eq!(res.sha256.as_deref().map(str::len), Some(64));

        let corrupt = dir.join("bad.nsp");
        std::fs::write(&corrupt, b"garbage-bytes-not-pfs0").unwrap();
        let bad = verify_dump_on_disk("Switch", &corrupt);
        assert!(!bad.ok);
        assert_eq!(bad.detail, "invalid_header");
        assert!(bad.sha256.is_none());

        let extracted = dir.join("sw2-extracted");
        std::fs::create_dir_all(extracted.join("exefs")).unwrap();
        std::fs::write(extracted.join("exefs/main.npdm"), b"META").unwrap();
        let ext_res = verify_dump_on_disk("Switch 2", &extracted);
        assert!(ext_res.ok);
        assert_eq!(ext_res.format, "extracted");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn verify_dump_rejects_zeroed_nsz_xcz_wua_and_accepts_nup_nx_rpx_wia_ciso() {
        let dir = std::env::temp_dir().join(format!("mango-verify-formats-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // Zeroed .nsz / .xcz / .wua / .snes must all be rejected WITHOUT wasting SHA-256
        for (platform, fname) in [
            ("Switch", "zero.nsz"),
            ("Switch", "zero.xcz"),
            ("Wii U", "zero.wua"),
            ("Wii U", "zero.wux"),
            ("GameCube", "zero.zip"),
            ("SNES", "zero.sfc"),
        ] {
            let p = dir.join(fname);
            std::fs::write(&p, vec![0u8; 512]).unwrap();
            let res = verify_dump_on_disk(platform, &p);
            assert!(!res.ok, "{platform}/{fname} should be rejected");
            assert!(res.sha256.is_none(), "invalid header should skip sha256");
        }

        // Valid XCZ header at offset 0x100
        let xcz = dir.join("valid.xcz");
        let mut xci_bytes = vec![0u8; 0x200];
        xci_bytes[0x100..0x104].copy_from_slice(b"HEAD");
        std::fs::write(&xcz, &xci_bytes).unwrap();
        assert!(verify_dump_on_disk("Switch", &xcz).ok);

        // Valid NX container magic
        let nx = dir.join("game.nx");
        std::fs::write(&nx, b"NX\x00\x01payload").unwrap();
        let nx_res = verify_dump_on_disk("Switch 2", &nx);
        assert!(nx_res.ok && nx_res.format == "NX");

        // Valid Wii U extracted RPX inside code/ with valid app.xml
        let wiiu_game = dir.join("wiiu-title");
        std::fs::create_dir_all(wiiu_game.join("code")).unwrap();
        std::fs::write(
            wiiu_game.join("code/app.xml"),
            "<app><title_id type=\"hexBinary\">00050000101C9500</title_id></app>",
        )
        .unwrap();
        let rpx = wiiu_game.join("code/game.rpx");
        std::fs::write(&rpx, b"\x7fELF").unwrap();
        let rpx_res = verify_dump_on_disk("Wii U", &rpx);
        assert!(rpx_res.ok && rpx_res.format == "RPX");

        // Valid Dolphin WIA and CISO headers
        let wia = dir.join("disc.wia");
        std::fs::write(&wia, b"WIA\x01rest").unwrap();
        assert!(verify_dump_on_disk("Wii", &wia).ok);
        let ciso = dir.join("disc.ciso");
        std::fs::write(&ciso, b"CISOrest").unwrap();
        assert!(verify_dump_on_disk("GameCube", &ciso).ok);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
