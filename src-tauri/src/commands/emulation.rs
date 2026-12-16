//! The emulators, as the settings and the games ask for them.

use crate::guards::{ensure_game_and_engine_idle, lock_recover};
use crate::launcher::AppState;
use crate::models::{
    CemuGraphicPacksResponse, DumpVerifyResult, EmulatorSettingsConfig, EmulatorStatus, GameEntry,
    LichiiReleaseInfo, LinuxEnvironment, OrphanSwitchAddon, ProtonTestResult, SwitchAddonState,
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
        let mut ini = emulation::switch_ini::QtIni::load_or_empty(&cfg_path);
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

fn verify_dump_on_disk(platform: &str, path: &std::path::Path) -> DumpVerifyResult {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    if !path.exists() {
        return DumpVerifyResult {
            ok: false,
            size_bytes: 0,
            sha256: None,
            format: "missing".into(),
            detail: "missing".into(),
        };
    }

    if path.is_dir() {
        let has_npdm = path.join("exefs").join("main.npdm").is_file();
        let has_romfs = path.join("romfs").is_dir();
        let ok = has_npdm || has_romfs;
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

    let Ok(meta) = std::fs::metadata(path) else {
        return DumpVerifyResult {
            ok: false,
            size_bytes: 0,
            sha256: None,
            format: "file".into(),
            detail: "read_failed".into(),
        };
    };
    let size_bytes = meta.len();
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

    let (header_ok, format) = match platform {
        "Switch" | "Switch 2" => {
            if h.starts_with(b"PFS0") {
                (true, "NSP")
            } else if h.len() >= 0x104 && &h[0x100..0x104] == b"HEAD" {
                (true, "XCI")
            } else if h.starts_with(b"HFS0") {
                (true, "HFS0")
            } else if ext == "nsz" || ext == "xcz" {
                (h.starts_with(b"PFS0") || h.len() >= 0x104, "NSZ/XCZ")
            } else {
                (false, "Switch")
            }
        }
        "Wii U" => {
            let ok = ext == "wua" || ext == "wux" || ext == "wud" || h.starts_with(b"WUX0");
            (ok && size_bytes >= 64, "Wii U")
        }
        "GameCube" | "Wii" => {
            if h.starts_with(b"RVZ\x01") {
                (true, "RVZ")
            } else if h.starts_with(b"WBFS") {
                (true, "WBFS")
            } else if h.starts_with(&[0x01, 0xC0, 0x0B, 0xB1]) {
                (true, "GCZ")
            } else if h.len() >= 0x20
                && (&h[0x1C..0x20] == &[0xC2, 0x33, 0x9F, 0x3D]
                    || &h[0x18..0x1C] == &[0x5D, 0x1C, 0x9E, 0xA3])
            {
                (true, "ISO")
            } else {
                (ext == "zip" || ext == "7z", "Disc")
            }
        }
        "N64" => {
            let n64_magic = matches!(
                h.get(..4),
                Some([0x80, 0x37, 0x12, 0x40] | [0x37, 0x80, 0x40, 0x12] | [0x40, 0x12, 0x37, 0x80])
            );
            (n64_magic || h.starts_with(b"PK\x03\x04") || h.starts_with(b"7z\xBC\xAF"), "N64")
        }
        "SNES" => (size_bytes >= 512, "SNES"),
        _ => (true, "ROM"),
    };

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
        ok: header_ok,
        size_bytes,
        sha256: Some(hex),
        format: format.into(),
        detail: if header_ok { "valid".into() } else { "invalid_header".into() },
    }
}

/// Verifies an emulated game's dump file (presence, console header magic, streaming SHA-256)
/// and caches the computed SHA-256 on `game.rom.sha256` in `library.json`.
#[tauri::command]
pub async fn verify_game_dump(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<DumpVerifyResult, String> {
    let (platform, rom_path) = {
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        let rom = game.rom.as_ref().ok_or("EMU_ROM_MISSING")?;
        (game.platform.clone(), PathBuf::from(&rom.path))
    };

    let result = tokio::task::spawn_blocking(move || verify_dump_on_disk(&platform, &rom_path))
        .await
        .map_err(|e| e.to_string())?;

    if let Some(hash) = &result.sha256 {
        let mut lib = lock_recover(&state.library);
        if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
            if let Some(rom) = entry.rom.as_mut() {
                rom.sha256 = Some(hash.clone());
                let _ = config::save_library(&lib);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(bad.sha256.as_deref().map(str::len), Some(64));

        let extracted = dir.join("sw2-extracted");
        std::fs::create_dir_all(extracted.join("exefs")).unwrap();
        std::fs::write(extracted.join("exefs/main.npdm"), b"META").unwrap();
        let ext_res = verify_dump_on_disk("Switch 2", &extracted);
        assert!(ext_res.ok);
        assert_eq!(ext_res.format, "extracted");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
