mod artwork;
mod backups;
mod catalog;
mod config;
mod diagnostics;
mod graphics;
mod ini_editor;
mod launcher;
mod models;
mod mods;
mod runtimes;
mod scanner;
mod updater;

use crate::launcher::AppState;
use crate::models::{
    AdapterKind, AddManualGameRequest, ApplyGraphicsResult, AutoFetchResult, CatalogItem,
    CatalogResponse, DiscoveredFolder, DllInfo, GameEntry, GameGraphicsPreview, GameLogsResponse,
    GlobalGraphicsConfig, MangoConfig, ModListResponse, RuntimeDeployResult, RuntimeOverview,
    SaveBackupInfo, SteamGridAsset, SteamGridGame, SystemDiagnostics, UpdateInfo,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, State};

#[tauri::command]
fn get_config(state: State<AppState>) -> Result<MangoConfig, String> {
    Ok(state.config.lock().map_err(|e| e.to_string())?.clone())
}

#[tauri::command]
fn save_config(state: State<AppState>, new_config: MangoConfig) -> Result<MangoConfig, String> {
    config::save_config(&new_config)?;
    let mut cfg = state.config.lock().map_err(|e| e.to_string())?;
    *cfg = new_config.clone();
    Ok(new_config)
}

#[tauri::command]
fn get_library(state: State<AppState>) -> Result<Vec<GameEntry>, String> {
    Ok(state.library.lock().map_err(|e| e.to_string())?.clone())
}

#[tauri::command]
fn scan_library(state: State<AppState>) -> Result<Vec<GameEntry>, String> {
    let scan_dirs = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .scan_dirs
        .clone();
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    let merged = scanner::scan_and_merge(&scan_dirs, &lib);
    config::save_library(&merged)?;
    *lib = merged.clone();
    Ok(merged)
}

#[tauri::command]
fn add_manual_game(
    state: State<AppState>,
    req: AddManualGameRequest,
) -> Result<Vec<GameEntry>, String> {
    let dir = Path::new(&req.install_dir);
    let mut entry = scanner::scan_single_folder(dir).unwrap_or_else(|| GameEntry {
        id: format!("manual-{}", uuid::Uuid::new_v4()),
        name: req.name.clone(),
        platform: req.platform.clone(),
        adapter: AdapterKind::Manual,
        install_dir: req.install_dir.clone(),
        data_dir: req.install_dir.clone(),
        exe_path: req.exe_path.clone(),
        launch_args: req.launch_args.clone(),
        launch_env: HashMap::new(),
        repo: req.repo.clone(),
        installed_version: None,
        game_version: None,
        ini_path: req.ini_path.clone(),
        saves_dir: None,
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: req.accent_color.clone().unwrap_or_else(|| "#FF6B4A".into()),
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        needs_prepare: false,
        manual: true,
        hidden: false,
        use_global_graphics: true,
        offline: false,
    });

    if !req.name.trim().is_empty() {
        entry.name = req.name.trim().to_string();
    }
    if !req.exe_path.trim().is_empty() {
        entry.exe_path = req.exe_path.trim().to_string();
    }
    if !req.launch_args.is_empty() {
        entry.launch_args = req.launch_args;
    }
    if let Some(r) = req.repo.filter(|s| !s.trim().is_empty()) {
        entry.repo = Some(r);
    }
    if let Some(ini) = req.ini_path.filter(|s| !s.trim().is_empty()) {
        entry.ini_path = Some(ini);
    }
    if let Some(ac) = req.accent_color.filter(|s| !s.trim().is_empty()) {
        entry.accent_color = ac;
    }
    entry.platform = req.platform;
    entry.manual = true;

    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    if let Some(existing) = lib.iter_mut().find(|g| g.id == entry.id) {
        *existing = entry;
    } else {
        lib.push(entry);
    }
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn update_game_metadata(state: State<AppState>, game: GameEntry) -> Result<Vec<GameEntry>, String> {
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    if let Some(slot) = lib.iter_mut().find(|g| g.id == game.id) {
        *slot = game;
    }
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn remove_game(state: State<AppState>, game_id: String) -> Result<Vec<GameEntry>, String> {
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    lib.retain(|g| g.id != game_id);
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn get_running_games(state: State<AppState>) -> Result<Vec<String>, String> {
    let running = state.running.lock().map_err(|e| e.to_string())?;
    Ok(running.keys().cloned().collect())
}

#[tauri::command]
async fn launch_game(app: AppHandle, state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    let (minimize, global_graphics) = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        (cfg.minimize_on_launch, cfg.global_graphics.clone())
    };
    // Apply Mango global graphics overrides automatically right before launching
    let _ = graphics::apply_to_game(&game, &global_graphics);
    launcher::launch_game_process(app, game, minimize).await
}

#[tauri::command]
fn stop_game(app: AppHandle, game_id: String) -> Result<(), String> {
    launcher::stop_game_process(&app, &game_id)
}

#[tauri::command]
fn read_ini(path: String) -> Result<HashMap<String, String>, String> {
    ini_editor::read_ini_map(Path::new(&path))
}

#[tauri::command]
fn write_ini(path: String, updates: HashMap<String, String>) -> Result<(), String> {
    ini_editor::write_ini_updates(Path::new(&path), &updates)
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn check_game_update(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<UpdateInfo, String> {
    let (repo, current) = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        let g = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        (
            g.repo
                .clone()
                .ok_or("Aucun dépôt configuré pour ce jeu")?,
            g.installed_version.clone(),
        )
    };
    updater::fetch_latest_release(&repo, current.as_deref()).await
}

#[tauri::command]
async fn check_all_updates(
    state: State<'_, AppState>,
) -> Result<HashMap<String, UpdateInfo>, String> {
    let targets: Vec<(String, String, Option<String>)> = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .filter_map(|g| {
                g.repo
                    .clone()
                    .map(|r| (g.id.clone(), r, g.installed_version.clone()))
            })
            .collect()
    };

    let mut handles = Vec::new();
    for (id, repo, cur) in targets {
        handles.push(tokio::spawn(async move {
            let res = updater::fetch_latest_release(&repo, cur.as_deref()).await;
            (id, res)
        }));
    }

    let mut out = HashMap::new();
    for h in handles {
        if let Ok((id, Ok(info))) = h.await {
            out.insert(id, info);
        }
    }
    Ok(out)
}

#[tauri::command]
async fn run_update_pipeline(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameEntry, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    updater::run_game_update(app, game).await
}

#[tauri::command]
fn get_catalog() -> Vec<CatalogItem> {
    catalog::builtin_catalog()
}

#[tauri::command]
async fn fetch_catalog(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<CatalogResponse, String> {
    let url = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .catalog_url
        .clone();
    Ok(catalog::fetch_catalog(&url, force_refresh).await)
}

#[tauri::command]
fn export_catalog_json() -> String {
    catalog::export_builtin_catalog_json()
}

#[tauri::command]
async fn discover_recomp_folders(
    state: State<'_, AppState>,
) -> Result<Vec<DiscoveredFolder>, String> {
    let existing = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .scan_dirs
        .clone();
    tokio::task::spawn_blocking(move || scanner::discover_recomp_folders(&existing))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn inspect_runtimes(state: State<AppState>) -> Result<RuntimeOverview, String> {
    let lib = state.library.lock().map_err(|e| e.to_string())?;
    Ok(runtimes::inspect_overview(&lib))
}

#[tauri::command]
fn import_runtime_dll(file_path: String) -> Result<DllInfo, String> {
    runtimes::import_dll_to_vault(Path::new(&file_path))
}

#[tauri::command]
fn sync_runtimes_from_library(state: State<AppState>) -> Result<usize, String> {
    let lib = state.library.lock().map_err(|e| e.to_string())?;
    runtimes::harvest_newest_from_library(&lib)
}

#[tauri::command]
fn deploy_runtimes_to_game(
    state: State<AppState>,
    game_id: String,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<usize, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    runtimes::deploy_to_game(&game, include_dlss, include_dlssg, include_fsr)
}

#[tauri::command]
fn deploy_runtimes_all(
    state: State<AppState>,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<RuntimeDeployResult, String> {
    let lib = state.library.lock().map_err(|e| e.to_string())?;
    Ok(runtimes::deploy_to_all(
        &lib,
        include_dlss,
        include_dlssg,
        include_fsr,
    ))
}

#[tauri::command]
async fn get_system_diagnostics() -> Result<SystemDiagnostics, String> {
    tokio::task::spawn_blocking(diagnostics::collect_system_diagnostics)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn read_game_logs(
    state: State<AppState>,
    game_id: String,
    file_path: Option<String>,
    max_lines: Option<usize>,
) -> Result<GameLogsResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    Ok(diagnostics::read_game_logs(
        &game,
        file_path.as_deref(),
        max_lines.unwrap_or(400),
    ))
}

#[tauri::command]
async fn build_diagnostic_report(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    let global_gfx = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .global_graphics
        .clone();
    tokio::task::spawn_blocking(move || diagnostics::build_diagnostic_report(&game, &global_gfx))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_from_catalog(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog_id: String,
    custom_install_dir: Option<String>,
) -> Result<GameEntry, String> {
    let catalog_url = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .catalog_url
        .clone();
    let cat_resp = catalog::fetch_catalog(&catalog_url, false).await;
    let item = cat_resp
        .items
        .into_iter()
        .find(|c| c.id == catalog_id)
        .ok_or("Project not found in catalog")?;
    let parent_dir = match custom_install_dir.filter(|s| !s.trim().is_empty()) {
        Some(d) => d,
        None => state
            .config
            .lock()
            .map_err(|e| e.to_string())?
            .default_install_dir
            .clone(),
    };
    updater::install_catalog_project(app, item, parent_dir).await
}

#[tauri::command]
async fn sgdb_search_games(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SteamGridGame>, String> {
    let key = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .steamgriddb_api_key
        .clone();
    artwork::sgdb_search(&key, &query).await
}

#[tauri::command]
async fn sgdb_get_artwork(
    state: State<'_, AppState>,
    sgdb_game_id: u64,
) -> Result<Vec<SteamGridAsset>, String> {
    let key = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .steamgriddb_api_key
        .clone();
    artwork::sgdb_get_assets(&key, sgdb_game_id).await
}

#[tauri::command]
async fn apply_artwork_url(
    state: State<'_, AppState>,
    game_id: String,
    url: String,
) -> Result<GameEntry, String> {
    let (cover, icon) = artwork::download_artwork(&game_id, &url).await?;
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    let entry = lib
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or("Jeu introuvable")?;
    entry.cover_path = Some(cover);
    entry.icon_path = Some(icon);
    let updated = entry.clone();
    config::save_library(&lib)?;
    Ok(updated)
}

#[tauri::command]
async fn nintendo_search_artwork(
    query: String,
    platform: Option<String>,
) -> Result<Vec<SteamGridAsset>, String> {
    artwork::nintendo_search_artwork(&query, platform.as_deref()).await
}

#[tauri::command]
async fn auto_fetch_missing_artwork(
    state: State<'_, AppState>,
    force: bool,
    provider: Option<String>,
) -> Result<AutoFetchResult, String> {
    let provider_str = provider.unwrap_or_else(|| "auto".into());
    let api_key = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .steamgriddb_api_key
        .trim()
        .to_string();

    if provider_str == "steamgriddb" && api_key.is_empty() {
        return Err("NO_API_KEY".into());
    }

    let targets: Vec<GameEntry> = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .filter(|g| {
                if g.hidden {
                    return false;
                }
                if force {
                    return true;
                }
                if let Some(c) = &g.cover_path {
                    if Path::new(c).is_file() {
                        return false;
                    }
                }
                if let Some(ic) = &g.icon_path {
                    if artwork::can_decode_local_image(Path::new(ic)) {
                        return false;
                    }
                }
                true
            })
            .cloned()
            .collect()
    };

    if targets.is_empty() {
        let lib = state.library.lock().map_err(|e| e.to_string())?.clone();
        return Ok(AutoFetchResult {
            library: lib,
            updated_count: 0,
            failed: Vec::new(),
        });
    }

    let mut handles = Vec::new();
    for game in targets {
        let key = api_key.clone();
        let prov = provider_str.clone();
        handles.push(tokio::spawn(async move {
            let res = artwork::auto_fetch_artwork_for_game(&key, &prov, &game).await;
            (game.id, game.name, res)
        }));
    }

    let mut fetched: HashMap<String, (String, String)> = HashMap::new();
    let mut failed: Vec<String> = Vec::new();

    for h in handles {
        if let Ok((gid, gname, res)) = h.await {
            match res {
                Ok(paths) => {
                    fetched.insert(gid, paths);
                }
                Err(_) => {
                    failed.push(gname);
                }
            }
        }
    }

    let updated_count = fetched.len();
    let library = {
        let mut lib = state.library.lock().map_err(|e| e.to_string())?;
        for entry in lib.iter_mut() {
            if let Some((cover, icon)) = fetched.remove(&entry.id) {
                entry.cover_path = Some(cover);
                entry.icon_path = Some(icon);
            }
        }
        config::save_library(&lib)?;
        lib.clone()
    };

    Ok(AutoFetchResult {
        library,
        updated_count,
        failed,
    })
}

#[tauri::command]
fn preview_global_graphics(
    state: State<AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<Vec<GameGraphicsPreview>, String> {
    let cfg = match override_cfg {
        Some(c) => c,
        None => state
            .config
            .lock()
            .map_err(|e| e.to_string())?
            .global_graphics
            .clone(),
    };
    let lib = state.library.lock().map_err(|e| e.to_string())?;
    Ok(graphics::preview_for_library(&lib, &cfg))
}

#[tauri::command]
fn apply_global_graphics_all(
    state: State<AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<ApplyGraphicsResult, String> {
    let cfg = if let Some(c) = override_cfg {
        let mut state_cfg = state.config.lock().map_err(|e| e.to_string())?;
        state_cfg.global_graphics = c.clone();
        config::save_config(&state_cfg)?;
        c
    } else {
        state
            .config
            .lock()
            .map_err(|e| e.to_string())?
            .global_graphics
            .clone()
    };
    let lib = state.library.lock().map_err(|e| e.to_string())?;
    Ok(graphics::apply_to_library(&lib, &cfg))
}

#[tauri::command]
fn set_game_use_global_graphics(
    state: State<AppState>,
    game_id: String,
    enabled: bool,
) -> Result<Vec<GameEntry>, String> {
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
        entry.use_global_graphics = enabled;
    }
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn apply_artwork_file(
    state: State<AppState>,
    game_id: String,
    file_path: String,
) -> Result<GameEntry, String> {
    let (cover, icon) = artwork::import_local_artwork(&game_id, Path::new(&file_path))?;
    let mut lib = state.library.lock().map_err(|e| e.to_string())?;
    let entry = lib
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or("Jeu introuvable")?;
    entry.cover_path = Some(cover);
    entry.icon_path = Some(icon);
    let updated = entry.clone();
    config::save_library(&lib)?;
    Ok(updated)
}

#[tauri::command]
fn create_shortcut(
    state: State<AppState>,
    game_id: String,
    rounded_icon: bool,
) -> Result<String, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    artwork::create_desktop_shortcut(&game, rounded_icon)
}

#[tauri::command]
fn read_image_data_url(path: String) -> Result<String, String> {
    artwork::read_image_as_data_url(Path::new(&path))
}

#[tauri::command]
fn list_game_mods(state: State<AppState>, game_id: String) -> Result<ModListResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    mods::list_game_mods(&game)
}

#[tauri::command]
fn set_mod_enabled(
    state: State<AppState>,
    game_id: String,
    mod_name: String,
    enabled: bool,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    mods::set_mod_enabled(&game, &mod_name, enabled)
}

#[tauri::command]
fn reorder_game_mods(
    state: State<AppState>,
    game_id: String,
    ordered_names: Vec<String>,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    mods::reorder_game_mods(&game, ordered_names)
}

#[tauri::command]
async fn install_mod_from_path(
    state: State<'_, AppState>,
    game_id: String,
    source_path: String,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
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
fn delete_game_mod(
    state: State<AppState>,
    game_id: String,
    mod_name: String,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    mods::delete_game_mod(&game, &mod_name)
}

#[tauri::command]
fn list_save_backups(state: State<AppState>, game_id: String) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    Ok(backups::list_save_backups(&game))
}

#[tauri::command]
async fn create_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    label: Option<String>,
) -> Result<SaveBackupInfo, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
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
async fn restore_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || backups::restore_save_backup(&game, Path::new(&backup_path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn delete_save_backup(
    state: State<AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    backups::delete_save_backup(&game, Path::new(&backup_path))
}

#[tauri::command]
fn open_backups_folder(game_id: String) -> Result<(), String> {
    let dir = backups::game_backups_dir(&game_id);
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn run_prepare_wizard(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let game = {
        let lib = state.library.lock().map_err(|e| e.to_string())?;
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    updater::run_prepare_wizard(app, game, inputs, option_ids).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load_config();
    let existing = config::load_library();
    let initial_library = scanner::scan_and_merge(&cfg.scan_dirs, &existing);
    let _ = config::save_library(&initial_library);

    let app_state = AppState {
        config: Mutex::new(cfg),
        library: Mutex::new(initial_library),
        running: Arc::new(Mutex::new(HashMap::new())),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            get_library,
            scan_library,
            add_manual_game,
            update_game_metadata,
            remove_game,
            get_running_games,
            launch_game,
            stop_game,
            read_ini,
            write_ini,
            open_folder,
            check_game_update,
            check_all_updates,
            run_update_pipeline,
            get_catalog,
            fetch_catalog,
            export_catalog_json,
            discover_recomp_folders,
            inspect_runtimes,
            import_runtime_dll,
            sync_runtimes_from_library,
            deploy_runtimes_to_game,
            deploy_runtimes_all,
            get_system_diagnostics,
            read_game_logs,
            build_diagnostic_report,
            install_from_catalog,
            sgdb_search_games,
            sgdb_get_artwork,
            nintendo_search_artwork,
            apply_artwork_url,
            apply_artwork_file,
            auto_fetch_missing_artwork,
            preview_global_graphics,
            apply_global_graphics_all,
            set_game_use_global_graphics,
            create_shortcut,
            read_image_data_url,
            list_game_mods,
            set_mod_enabled,
            reorder_game_mods,
            install_mod_from_path,
            delete_game_mod,
            list_save_backups,
            create_save_backup,
            restore_save_backup,
            delete_save_backup,
            open_backups_folder,
            run_prepare_wizard,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mango");
}
