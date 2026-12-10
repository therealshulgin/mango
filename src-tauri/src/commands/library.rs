//! Settings, the library and the folders it is scanned from.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{AdapterKind, AddManualGameRequest, DiscoveredFolder, GameEntry, MangoConfig};
use crate::{catalog, config, net, scanner};
use std::collections::HashMap;
use std::path::Path;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_config(state: State<AppState>) -> Result<MangoConfig, String> {
    Ok(lock_recover(&state.config).clone())
}

#[tauri::command]
pub fn save_config(state: State<AppState>, new_config: MangoConfig) -> Result<MangoConfig, String> {
    let trimmed_url = new_config.catalog_url.trim();
    if !trimmed_url.is_empty() {
        net::check_https_url(trimmed_url)?;
    }
    let mut cfg = lock_recover(&state.config);
    config::save_config(&new_config)?;
    *cfg = new_config.clone();
    Ok(new_config)
}

#[tauri::command]
pub fn get_library(state: State<AppState>) -> Result<Vec<GameEntry>, String> {
    Ok(lock_recover(&state.library).clone())
}

#[tauri::command]
pub async fn scan_library(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<GameEntry>, String> {
    let config = lock_recover(&state.config).clone();
    let snapshot = lock_recover(&state.library).clone();

    let (scanned, snapshot) = tokio::task::spawn_blocking(move || {
        let scanned = crate::emulation::library::scan_with_roms(&config, &snapshot);
        (scanned, snapshot)
    })
    .await
    .map_err(|e| e.to_string())?;

    let final_lib = {
        let mut lib = lock_recover(&state.library);
        // What other commands wrote while the disk was walked stays (an install, a game hidden,
        // removed or played...)
        let merged = scanner::reconcile_scan(scanned, &snapshot, &lib);
        config::save_library(&merged)?;
        *lib = merged.clone();
        merged
    };

    sync_asset_scope(&app, &final_lib);
    Ok(final_lib)
}

#[tauri::command]
pub async fn add_manual_game(
    app: AppHandle,
    state: State<'_, AppState>,
    req: AddManualGameRequest,
) -> Result<Vec<GameEntry>, String> {
    let clean_repo = match req.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if catalog::is_valid_repo(r) => Some(r.to_string()),
        Some(_) => return Err("Invalid repository format (expected owner/repo).".into()),
        None => None,
    };

    let install_dir_trimmed = req.install_dir.trim().to_string();
    let exe_trimmed = req.exe_path.trim().to_string();
    if !exe_trimmed.is_empty() {
        let exe_p = Path::new(&exe_trimmed);
        if !exe_p.is_file() {
            return Err(format!("Executable not found: {}", exe_trimmed));
        }
    }

    // A folder Mango does not recognise has nothing but its names to tell its console (a bare
    // N64 port: a program, no manifest), unless one is picked in the window (UI-03)
    let (guessed_accent, guessed_platform) = manual_console(&req, clean_repo.as_deref());
    let req_clone = req.clone();
    let mut entry = tokio::task::spawn_blocking(move || {
        let dir = Path::new(req_clone.install_dir.trim());
        scanner::scan_single_folder(dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .unwrap_or_else(|| GameEntry {
        id: format!("manual-{}", uuid::Uuid::new_v4()),
        name: req.name.clone(),
        platform: guessed_platform,
        adapter: AdapterKind::Manual,
        install_dir: install_dir_trimmed.clone(),
        data_dir: install_dir_trimmed.clone(),
        exe_path: exe_trimmed.clone(),
        launch_args: req.launch_args.clone(),
        launch_env: HashMap::new(),
        repo: clean_repo.clone(),
        installed_version: None,
        game_version: None,
        ini_path: None,
        saves_dir: None,
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: guessed_accent,
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        manual: true,
        hidden: false,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
    });

    if !req.name.trim().is_empty() {
        entry.name = req.name.trim().chars().take(160).collect();
    }
    if !exe_trimmed.is_empty() {
        entry.exe_path = exe_trimmed;
    }
    if !req.launch_args.is_empty() {
        entry.launch_args = req.launch_args;
    }
    if clean_repo.is_some() {
        entry.repo = clean_repo;
    }
    if let Some(ini) = req.ini_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(canon_ini) = resolve_canonical_or_missing(Path::new(ini)) {
            let inside = [&entry.install_dir, &entry.data_dir]
                .iter()
                .filter_map(|d| resolve_canonical_or_missing(Path::new(d)))
                .any(|root| path_starts_with_ci(&canon_ini, &root));
            if inside {
                entry.ini_path = Some(ini.to_string());
            }
        }
    }
    if let Some(ac) = req.accent_color.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if catalog::is_valid_accent(ac) {
            entry.accent_color = ac.to_string();
        }
    }
    if !req.platform.trim().is_empty() {
        entry.platform = req.platform.trim().chars().take(40).collect();
    }
    entry.manual = true;

    let out = {
        let mut lib = lock_recover(&state.library);
        upsert_manual_entry(&mut lib, entry);
        config::save_library(&lib)?;
        lib.clone()
    };
    sync_asset_scope(&app, &out);
    Ok(out)
}

/// Accent and console of a folder added by hand that Mango does not recognise: those its name,
/// its folder's or its program's tell (the catalog's, an N64 port's "64"...), Switch 2 otherwise.
fn manual_console(req: &AddManualGameRequest, repo: Option<&str>) -> (String, String) {
    let last_part = |path: &str, stem: bool| {
        let path = Path::new(path.trim());
        let part = if stem { path.file_stem() } else { path.file_name() };
        part.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let folder = last_part(&req.install_dir, false);
    let program = last_part(&req.exe_path, true);
    scanner::infer_accent_and_platform_from_names(repo, &[req.name.trim(), &folder, &program])
}

/// Re-adding a folder Mango already tracks keeps the player's own data (play time, last session,
/// artwork, graphics opt-out) and shows the game again, while the name, executable and arguments
/// typed in the dialog still win.
pub fn upsert_manual_entry(lib: &mut Vec<GameEntry>, entry: GameEntry) {
    if let Some(existing) = lib.iter_mut().find(|g| g.id == entry.id) {
        // Not manual for the merge, so that the values just typed are the ones kept
        let prev = GameEntry {
            manual: false,
            ..existing.clone()
        };
        // The dialog's repository too, which merge_one would replace by the catalog's
        let repo = entry.repo.clone();
        let mut merged = scanner::merge_one(entry, Some(prev));
        merged.repo = repo;
        merged.manual = true;
        merged.hidden = false;
        *existing = merged;
    } else {
        lib.push(entry);
    }
}

#[tauri::command]
pub fn update_game_metadata(state: State<AppState>, game: GameEntry) -> Result<Vec<GameEntry>, String> {
    let clean_repo = match game.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if catalog::is_valid_repo(r) => Some(r.to_string()),
        Some(_) => return Err("Invalid repository format (expected owner/repo).".into()),
        None => None,
    };

    let mut lib = lock_recover(&state.library);
    let slot = lib
        .iter_mut()
        .find(|g| g.id == game.id)
        .ok_or("Jeu introuvable")?;

    // Only patch user-editable presentation & launch fields; filesystem roots and prepare
    // pipelines stay anchored to the scanned installation.
    let trimmed_name = game.name.trim();
    if !trimmed_name.is_empty() {
        slot.name = trimmed_name.chars().take(160).collect();
    }
    let trimmed_exe = game.exe_path.trim();
    if !trimmed_exe.is_empty() && trimmed_exe != slot.exe_path {
        if !is_allowed_game_executable(Path::new(trimmed_exe), &slot.install_dir, &slot.data_dir) {
            return Err("PATH_NOT_ALLOWED".into());
        }
        slot.exe_path = trimmed_exe.to_string();
    }
    slot.launch_args = game
        .launch_args
        .into_iter()
        .take(64)
        .map(|a| a.chars().take(1024).collect())
        .collect();
    slot.repo = clean_repo;
    if !game.platform.trim().is_empty() {
        slot.platform = game.platform.trim().chars().take(40).collect();
    }
    if catalog::is_valid_accent(game.accent_color.trim()) {
        slot.accent_color = game.accent_color.trim().to_string();
    }
    slot.hidden = game.hidden;
    slot.use_global_graphics = game.use_global_graphics;
    slot.manual = true;
    // A program picked by hand may repair a game whose files were missing, or not
    scanner::refresh_presence(slot);

    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
pub fn remove_game(state: State<AppState>, game_id: String) -> Result<Vec<GameEntry>, String> {
    if lock_recover(&state.running).contains_key(&game_id) {
        return Err("GAME_RUNNING".into());
    }
    if is_game_busy(&game_id) {
        return Err("GAME_BUSY".into());
    }
    let mut lib = lock_recover(&state.library);
    lib.retain(|g| g.id != game_id);
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
pub async fn discover_recomp_folders(
    state: State<'_, AppState>,
) -> Result<Vec<DiscoveredFolder>, String> {
    let existing = lock_recover(&state.config).scan_dirs.clone();
    tokio::task::spawn_blocking(move || scanner::discover_recomp_folders(&existing))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn re_adding_a_tracked_folder_keeps_the_player_s_data() {
        // EXEC-03: play time, last session, artwork and graphics opt-out used to be reset
        let dir = std::env::temp_dir().join(format!("mango-manual-{}", uuid::Uuid::new_v4()));
        let game_dir = dir.join("Donkey Kong Bananza");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("dkb.exe"), b"MZ").unwrap();
        let cover = dir.join("cover.png");
        std::fs::write(&cover, b"png").unwrap();

        let mut tracked = scanner::scan_single_folder(&game_dir).unwrap();
        tracked.playtime_seconds = 36_000;
        tracked.last_played = Some("2026-12-01T20:00:00+00:00".into());
        tracked.cover_path = Some(cover.to_string_lossy().to_string());
        tracked.use_global_graphics = false;
        tracked.hidden = true;
        let mut lib = vec![tracked.clone()];

        // The same folder, added again with a name, arguments and a repository typed in the dialog
        let mut typed = scanner::scan_single_folder(&game_dir).unwrap();
        typed.name = "DKB".into();
        typed.launch_args = vec!["--fullscreen".into()];
        typed.repo = Some("someone/dkb-fork".into());
        typed.manual = true;
        upsert_manual_entry(&mut lib, typed);

        assert_eq!(lib.len(), 1);
        let g = &lib[0];
        assert_eq!(g.name, "DKB");
        assert_eq!(g.launch_args, vec!["--fullscreen".to_string()]);
        assert_eq!(g.repo.as_deref(), Some("someone/dkb-fork"));
        assert_eq!(g.playtime_seconds, 36_000);
        assert_eq!(g.last_played, tracked.last_played);
        assert_eq!(g.cover_path, tracked.cover_path);
        assert!(!g.use_global_graphics && g.manual && !g.hidden);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
