//! Settings, the library and the folders it is scanned from.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{AdapterKind, AddManualGameRequest, DiscoveredFolder, GameEntry, MangoConfig};
use crate::{catalog, config, net, scanner, updater};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn get_config(state: State<AppState>) -> Result<MangoConfig, String> {
    Ok(lock_recover(&state.config).clone())
}

#[tauri::command]
pub fn save_config(state: State<AppState>, mut new_config: MangoConfig) -> Result<MangoConfig, String> {
    let trimmed_url = new_config.catalog_url.trim();
    if !trimmed_url.is_empty() {
        net::check_https_url(trimmed_url)?;
    }
    let former = config::former_ids(&lock_recover(&state.library));
    let mut cfg = lock_recover(&state.config);
    // The window may not know yet that a game changed ids
    config::follow_games(&mut new_config, &former);
    // What Mango settled once stays settled, whatever the window sends back
    for done in &cfg.settled {
        if !new_config.settled.contains(done) {
            new_config.settled.push(done.clone());
        }
    }
    config::save_config(&new_config)?;
    net::set_offline_mode(new_config.offline_mode);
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
    recomps_only: Option<bool>,
) -> Result<Vec<GameEntry>, String> {
    let recomps_only = recomps_only.unwrap_or_default();
    let config = lock_recover(&state.config).clone();
    let snapshot = scanner::before_scan(&mut lock_recover(&state.library));

    let (scanned, snapshot) = tokio::task::spawn_blocking(move || {
        let scanned = match recomps_only {
            true => scanner::scan_and_merge(&config.scan_dirs, &snapshot),
            false => crate::emulation::library::scan_with_roms(&config, &snapshot),
        };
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
        crate::artwork::forget(&new_in_their_folders(&lib, &merged));
        *lib = merged.clone();
        merged
    };
    let former = config::former_ids(&final_lib);
    let followed = {
        let mut config = lock_recover(&state.config);
        // Older settings that waited for this scan to know their consoles
        let settled = !recomps_only && config::settle_consoles(&mut config, &final_lib);
        let followed = config::follow_games(&mut config, &former);
        if settled || followed {
            let _ = config::save_config(&config);
        }
        followed.then(|| config.clone())
    };
    if let Some(config) = followed {
        let _ = app.emit("settings-followed", config);
    }
    if !former.is_empty() {
        tokio::task::spawn_blocking(move || crate::sessions::follow_games(&former));
    }

    sync_asset_scope(&app, &final_lib);
    Ok(final_lib)
}

/// The recomps a scan found that the library did not know. A game is known by its folder: another one put there since has
/// a cover of its own to find, and wore the last one's (JAQ-08). None when the library starts over: it may have been lost.
fn new_in_their_folders(before: &[GameEntry], after: &[GameEntry]) -> HashSet<String> {
    let known: HashSet<&String> = before.iter().flat_map(|g| std::iter::once(&g.id).chain(&g.former_ids)).collect();
    let new = |g: &&GameEntry| {
        let recomp = g.rom.is_none() && g.cover_path.is_none() && !before.is_empty();
        recomp && !std::iter::once(&g.id).chain(&g.former_ids).any(|id| known.contains(id))
    };
    after.iter().filter(new).map(|g| g.id.clone()).collect()
}

#[tauri::command]
pub async fn add_manual_game(
    app: AppHandle,
    state: State<'_, AppState>,
    req: AddManualGameRequest,
) -> Result<Vec<GameEntry>, String> {
    let clean_repo = match req.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if catalog::is_valid_repo(r) => Some(r.to_string()),
        Some(r) => return Err(format!("REPO_INVALID|{}", r)),
        None => None,
    };

    let exe_trimmed = req.exe_path.trim().to_string();
    let install_dir = scanner::game_folder(&req.install_dir, &exe_trimmed);
    if !exe_trimmed.is_empty() {
        let exe_p = Path::new(&exe_trimmed);
        if !exe_p.is_file() {
            return Err(format!("EXE_NOT_FOUND|{}", exe_trimmed));
        }
    }

    // A folder Mango does not recognise has nothing but its names to tell its console (a bare
    // N64 port: a program, no manifest), unless one is picked in the window (UI-03)
    let (guessed_accent, guessed_platform) = manual_console(&req, clean_repo.as_deref());
    let scanned_dir = install_dir.clone();
    let mut entry = tokio::task::spawn_blocking(move || {
        scanner::scan_single_folder(&scanned_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .unwrap_or_else(|| GameEntry {
        id: format!("manual-{}", uuid::Uuid::new_v4()),
        name: req.name.clone(),
        platform: guessed_platform,
        adapter: AdapterKind::Manual,
        install_dir: install_dir.to_string_lossy().to_string(),
        data_dir: install_dir.to_string_lossy().to_string(),
        exe_path: exe_trimmed.clone(),
        launch_args: req.launch_args.clone(),
        launch_env: HashMap::new(),
        repo: clean_repo.clone(),
        installed_version: None,
        installed_release_tag: None,
        installed_release_at: None,
        game_version: None,
        ini_path: None,
        saves_dir: None,
        extra_saves_paths: Vec::new(),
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

        looks_built: false,
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        prepare_choice: None,
        last_disc: None,
        manual: true,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
        emulator_overrides: None,
        former_ids: Vec::new(),
    });

    if !req.name.trim().is_empty() {
        entry.name = req.name.trim().chars().take(160).collect();
    }
    if !exe_trimmed.is_empty() {
        if !is_allowed_game_executable(Path::new(&exe_trimmed), &entry.install_dir, &entry.data_dir)
        {
            return Err("PATH_NOT_ALLOWED".into());
        }
        entry.exe_path = exe_trimmed;
    }
    if !req.launch_args.is_empty() {
        entry.launch_args = req
            .launch_args
            .into_iter()
            .take(64)
            .map(|a| a.chars().take(1024).collect())
            .collect();
    } else {
        entry.launch_args = entry
            .launch_args
            .into_iter()
            .take(64)
            .map(|a| a.chars().take(1024).collect())
            .collect();
    }
    if clean_repo.is_some() {
        entry.repo = clean_repo;
    }
    // A folder Mango does not recognise, added without its program: looked for in it, as for an
    // install. With none to start, the game joined the library as one that lost its files
    if entry.exe_path.is_empty() {
        let dir = Path::new(&entry.install_dir);
        let folder = dir.file_name().unwrap_or_default().to_string_lossy();
        let program = updater::find_fallback_exe(dir, &[&entry.name, &folder])
            .ok_or_else(|| format!("EXE_NOT_FOUND|{}", dir.display()))?;
        entry.exe_path = program.to_string_lossy().into_owned();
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
    let clean_platform: String = req
        .platform
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    if !clean_platform.is_empty() {
        entry.platform = clean_platform;
    }
    entry.manual = true;

    let ((), out) = state.change_library(|lib| {
        upsert_manual_entry(lib, entry);
        Ok(())
    })?;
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
        Some(r) => return Err(format!("REPO_INVALID|{}", r)),
        None => None,
    };

    Ok(state.change_library(|lib| patch_game(lib, game, clean_repo))?.1)
}

fn patch_game(lib: &mut [GameEntry], game: GameEntry, clean_repo: Option<String>) -> Result<(), String> {
    let slot = lib
        .iter_mut()
        .find(|g| g.id == game.id)
        .ok_or("GAME_NOT_FOUND")?;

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
    // An emulated game is of the console its file is for, which says what plays it
    if !crate::emulation::library::is_emulated(slot) {
        let clean_platform: String = game
            .platform
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        if !clean_platform.is_empty() {
            slot.platform = clean_platform;
        }
    }
    if catalog::is_valid_accent(game.accent_color.trim()) {
        slot.accent_color = game.accent_color.trim().to_string();
    }
    slot.hidden = game.hidden;
    slot.favorite = game.favorite;
    slot.completion_status = normalize_completion_status(game.completion_status);
    slot.use_global_graphics = game.use_global_graphics;
    slot.manual = true;
    // A program picked by hand may repair a game whose files were missing, or not
    scanner::refresh_presence(slot);
    Ok(())
}

/// Flips a game's favorite star without marking it as manually edited, so future scans keep
/// updating its name, exe, and version automatically.
fn flip_favorite(lib: &mut [GameEntry], game_id: &str) -> Result<bool, String> {
    let slot = lib
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or("GAME_NOT_FOUND")?;
    slot.favorite = !slot.favorite;
    Ok(slot.favorite)
}

fn normalize_completion_status(raw: Option<String>) -> Option<String> {
    let trimmed = raw?.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "backlog" | "playing" | "completed" | "mastered" => Some(trimmed),
        _ => None,
    }
}

fn update_completion_status(
    lib: &mut [GameEntry],
    game_id: &str,
    status: Option<String>,
) -> Result<Option<String>, String> {
    let slot = lib
        .iter_mut()
        .find(|g| g.id == game_id)
        .ok_or("GAME_NOT_FOUND")?;
    let next = normalize_completion_status(status);
    slot.completion_status = next.clone();
    Ok(next)
}

#[tauri::command]
pub fn set_game_completion_status(
    state: State<AppState>,
    game_id: String,
    status: Option<String>,
) -> Result<Vec<GameEntry>, String> {
    Ok(state.change_library(|lib| update_completion_status(lib, &game_id, status))?.1)
}

#[tauri::command]
pub fn toggle_game_favorite(state: State<AppState>, game_id: String) -> Result<Vec<GameEntry>, String> {
    Ok(state.change_library(|lib| flip_favorite(lib, &game_id))?.1)
}

#[tauri::command]
pub fn remove_game(state: State<AppState>, game_id: String) -> Result<Vec<GameEntry>, String> {
    if lock_recover(&state.running).contains_key(&game_id) {
        return Err("GAME_RUNNING".into());
    }
    let _removing = acquire_game_op(&game_id)?;
    let scan_dirs = lock_recover(&state.config).scan_dirs.clone();
    let ((), lib) = state.change_library(|lib| {
        take_out(lib, &game_id, &scan_dirs);
        Ok(())
    })?;
    if !lib.iter().any(|g| g.id == game_id) {
        crate::artwork::forget(&HashSet::from([game_id]));
    }
    Ok(lib)
}

/// Takes a game out of the library. One that the next scan would find again is hidden instead, with
/// its play time: it used to come back, as a new game.
fn take_out(lib: &mut Vec<GameEntry>, game_id: &str, scan_dirs: &[String]) {
    lib.retain_mut(|g| {
        if g.id != game_id {
            return true;
        }
        g.hidden = match &g.rom {
            Some(rom) => {
                let rom = Path::new(&rom.path);
                rom.is_file() || !rom.parent().is_some_and(Path::is_dir)
            }
            None => {
                let dir = Path::new(&g.install_dir);
                let scanned = |d: &String| {
                    let d = Path::new(d);
                    scanner::path_within(dir, d) || scanner::path_key(dir) == scanner::path_key(d)
                };
                scan_dirs.iter().any(scanned) && !scanner::files_missing(g)
            }
        };
        g.hidden
    });
}

/// Puts the games taken out of the library back into it.
#[tauri::command]
pub fn restore_removed_games(state: State<AppState>) -> Result<Vec<GameEntry>, String> {
    let ((), lib) = state.change_library(|lib| {
        lib.iter_mut().for_each(|g| g.hidden = false);
        Ok(())
    })?;
    Ok(lib)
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

#[tauri::command]
pub async fn export_profile(
    state: State<'_, AppState>,
    dest_path: String,
) -> Result<crate::profile_transfer::ProfileExportResult, String> {
    let cfg = lock_recover(&state.config).clone();
    let lib = lock_recover(&state.library).clone();
    let dest = std::path::PathBuf::from(dest_path);
    tokio::task::spawn_blocking(move || {
        crate::profile_transfer::export_profile_to_zip(&cfg, &lib, &dest)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn import_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    src_path: String,
) -> Result<crate::profile_transfer::ProfileImportResult, String> {
    let local_games: Vec<(String, Option<String>)> = lock_recover(&state.library)
        .iter()
        .map(|g| (g.id.clone(), g.repo.clone()))
        .collect();
    let src = std::path::PathBuf::from(src_path);
    let staged = tokio::task::spawn_blocking(move || {
        crate::profile_transfer::stage_profile_from_zip(&src, &local_games)
    })
    .await
    .map_err(|e| e.to_string())??;

    // Merged onto what is live now that the archive is read. Whole or not at all: the library is put back
    // when the settings cannot be written, and the player is told that nothing came in (FIC-06)
    let mut lib_guard = lock_recover(&state.library);
    let mut cfg_guard = lock_recover(&state.config);
    let next_cfg = staged.merge_config(&cfg_guard);
    let (next_lib, matched_games, artworks_count) = staged.commit_library(&lib_guard)?;
    config::save_library(&next_lib)?;
    if let Err(e) = config::save_config(&next_cfg) {
        let _ = config::save_library(&lib_guard);
        return Err(e);
    }
    net::set_offline_mode(next_cfg.offline_mode);
    *lib_guard = next_lib.clone();
    *cfg_guard = next_cfg.clone();
    drop((cfg_guard, lib_guard));
    sync_asset_scope(&app, &next_lib);
    Ok(crate::profile_transfer::ProfileImportResult {
        collections_count: next_cfg.collections.len(),
        presets_count: next_cfg.custom_graphics_presets.len(),
        matched_games,
        artworks_count,
        whole: staged.is_whole(),
        config: next_cfg,
        library: next_lib,
    })
}

/// Returns all locally recorded play sessions from `sessions.json`.
#[tauri::command]
pub async fn list_play_sessions() -> Result<Vec<crate::models::PlaySession>, String> {
    tokio::task::spawn_blocking(crate::sessions::load_sessions)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_kit::{exe, PROGRAM};

    #[test]
    fn another_game_in_the_same_folder_is_a_new_one() {
        // JAQ-08: known by its folder alone, it wore the cover of the one before it
        let dir = std::env::temp_dir().join(format!("mango-new-{}", uuid::Uuid::new_v4()));
        for name in ["Donkey Kong Bananza", "Elsewhere"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            std::fs::write(dir.join(name).join(exe("dkb")), PROGRAM).unwrap();
        }
        let all = scanner::scan_and_merge(&[dir.to_string_lossy().to_string()], &[]);
        assert_eq!(all.len(), 2);
        assert_eq!(new_in_their_folders(&all[..1], &all), HashSet::from([all[1].id.clone()]));
        assert!(new_in_their_folders(&[], &all).is_empty(), "a library that starts over");
        // Renamed, it is the same one
        let mut renamed = all[1].clone();
        renamed.former_ids = vec![all[0].id.clone()];
        assert!(new_in_their_folders(&all[..1], &[renamed]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_taken_out_of_the_library_stays_out() {
        // The scan of the next launch found it again, its play time at zero
        let dir = std::env::temp_dir().join(format!("mango-remove-{}", uuid::Uuid::new_v4()));
        let game_dir = dir.join("Donkey Kong Bananza");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join(exe("dkb")), PROGRAM).unwrap();
        let scan_dirs = vec![dir.to_string_lossy().to_string()];
        let state = |lib: &[GameEntry]| -> Vec<(bool, u64)> {
            lib.iter().map(|g| (g.hidden, g.playtime_seconds)).collect()
        };
        let mut lib = scanner::scan_and_merge(&scan_dirs, &[]);
        lib[0].playtime_seconds = 36_000;
        let shown = lib[0].clone();

        take_out(&mut lib, &shown.id, &scan_dirs);
        assert_eq!(state(&scanner::scan_and_merge(&scan_dirs, &lib)), [(true, 36_000)]);
        // Added again by hand, it comes back with its play time
        upsert_manual_entry(&mut lib, scanner::scan_single_folder(&game_dir).unwrap());
        assert_eq!(state(&lib), [(false, 36_000)]);

        // Nothing finds it again: outside the scanned folders, or its files deleted
        let mut lib = vec![shown.clone()];
        take_out(&mut lib, &shown.id, &[]);
        assert!(lib.is_empty());
        std::fs::remove_file(game_dir.join(exe("dkb"))).unwrap();
        let mut lib = vec![shown.clone()];
        take_out(&mut lib, &shown.id, &scan_dirs);
        assert!(lib.is_empty());

        // A ROM: found again in the dump folders as long as its file is there
        let rom = dir.join("Game (Europe).z64");
        std::fs::write(&rom, b"rom").unwrap();
        let mut game = shown;
        game.adapter = AdapterKind::Emulated;
        game.rom = Some(crate::models::RomRef {
            path: rom.to_string_lossy().to_string(),
            game_code: "NGMP".into(),
            sha256: None,
            ..Default::default()
        });
        let mut lib = vec![game.clone()];
        take_out(&mut lib, &game.id, &[]);
        assert_eq!(state(&lib), [(true, 36_000)]);
        std::fs::remove_file(&rom).unwrap();
        take_out(&mut lib, &game.id, &[]);
        assert!(lib.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn re_adding_a_tracked_folder_keeps_the_player_s_data() {
        // EXEC-03: play time, last session, artwork and graphics opt-out used to be reset
        let dir = std::env::temp_dir().join(format!("mango-manual-{}", uuid::Uuid::new_v4()));
        let game_dir = dir.join("Donkey Kong Bananza");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join(exe("dkb")), PROGRAM).unwrap();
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

    #[test]
    fn toggle_favorite_flips_star_without_marking_manual_and_survives_rescan() {
        let dir = std::env::temp_dir().join(format!("mango-fav-{}", uuid::Uuid::new_v4()));
        let game_dir = dir.join("Donkey Kong Bananza");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join(exe("dkb")), PROGRAM).unwrap();
        let scan_dirs = vec![dir.to_string_lossy().to_string()];

        let mut lib = scanner::scan_and_merge(&scan_dirs, &[]);
        assert_eq!(lib.len(), 1);
        assert!(!lib[0].favorite && !lib[0].manual);

        let id = lib[0].id.clone();
        assert!(flip_favorite(&mut lib, &id).unwrap());
        assert!(lib[0].favorite);
        assert!(!lib[0].manual, "favoriting must not lock automatic scan updates");

        // Rescanning preserves the favorite star
        let rescanned = scanner::scan_and_merge(&scan_dirs, &lib);
        assert!(rescanned[0].favorite);

        assert!(!flip_favorite(&mut lib, &id).unwrap());
        assert!(!lib[0].favorite);
        assert_eq!(flip_favorite(&mut lib, "missing").unwrap_err(), "GAME_NOT_FOUND");

        assert_eq!(
            update_completion_status(&mut lib, &id, Some("playing".into())).unwrap().as_deref(),
            Some("playing")
        );
        assert!(!lib[0].manual);
        let rescanned = scanner::scan_and_merge(&scan_dirs, &lib);
        assert_eq!(rescanned[0].completion_status.as_deref(), Some("playing"));
        assert_eq!(
            update_completion_status(&mut lib, &id, Some("invalid".into())).unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
