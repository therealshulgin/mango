//! Update checks, updates, catalog installs and the prepare wizard.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{DumpCandidate, GameEntry, UpdateInfo};
use crate::{catalog, dumps, updater};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

/// When Mango installed a rolling-tag game before `installed_release_at` existed, the modification
/// time of Mango's own `.mango-install` marker tells when that build was put in place.
fn recorded_release_at(game: &GameEntry) -> Option<String> {
    if game.installed_release_at.is_some() {
        return game.installed_release_at.clone();
    }
    let marker = Path::new(&game.install_dir).join(updater::INSTALL_MARKER);
    let modified = std::fs::metadata(&marker).ok()?.modified().ok()?;
    Some(chrono::DateTime::<chrono::Utc>::from(modified).to_rfc3339())
}

#[tauri::command]
pub async fn check_game_update(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<UpdateInfo, String> {
    let (repo, current, tag, released_at) = {
        let lib = lock_recover(&state.library);
        let g = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
        (
            g.repo
                .clone()
                .ok_or("NO_REPO")?,
            g.installed_version.clone(),
            g.installed_release_tag.clone(),
            recorded_release_at(g),
        )
    };
    let installed = updater::InstalledRelease {
        version: current.as_deref(),
        tag: tag.as_deref(),
        released_at: released_at.as_deref(),
    };
    updater::fetch_latest_release_for(&repo, &installed).await
}

#[tauri::command]
pub async fn check_all_updates(
    state: State<'_, AppState>,
) -> Result<HashMap<String, UpdateInfo>, String> {
    let targets: Vec<(String, String, Option<String>, Option<String>, Option<String>)> = {
        let lib = lock_recover(&state.library);
        // Hidden games are left alone, and an offline one cannot be updated
        lib.iter()
            .filter(|g| !g.hidden && !g.offline)
            .filter_map(|g| {
                g.repo.clone().map(|r| {
                    (
                        g.id.clone(),
                        r,
                        g.installed_version.clone(),
                        g.installed_release_tag.clone(),
                        recorded_release_at(g),
                    )
                })
            })
            .collect()
    };

    let sem = Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for (id, repo, cur, tag, released_at) in targets {
        let sem_clone = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
            let installed = updater::InstalledRelease {
                version: cur.as_deref(),
                tag: tag.as_deref(),
                released_at: released_at.as_deref(),
            };
            // Up to date according to the public release page: no API request. Its anonymous
            // quota (60 an hour) is then left for real updates and installs. Fixed rolling tags
            // (`rolling`, `ci-dev-build`) need their asset date from `expanded_assets` instead.
            if let Some(c) = tag.as_deref().or(cur.as_deref()) {
                if let Some((latest_tag, date)) = catalog::github_latest_stable(&repo).await {
                    if updater::has_version_number(&latest_tag)
                        && !updater::is_newer_release(&installed, &latest_tag, date.as_deref())
                    {
                        return (id, Ok(updater::up_to_date_info(&repo, c, &latest_tag, date)));
                    }
                }
            }
            let res = updater::fetch_latest_release_for(&repo, &installed).await;
            (id, res)
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        results.extend(h.await);
    }
    checked(results)
}

/// What a check of every game found. When not one could be made (offline...), why: an empty answer
/// reads as "all up to date".
fn checked(
    results: Vec<(String, Result<UpdateInfo, String>)>,
) -> Result<HashMap<String, UpdateInfo>, String> {
    let (mut found, mut failed) = (HashMap::new(), None);
    for (id, result) in results {
        match result {
            Ok(info) => {
                found.insert(id, info);
            }
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    match failed {
        Some(e) if found.is_empty() => Err(e),
        _ => Ok(found),
    }
}

#[tauri::command]
pub async fn run_update_pipeline(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let updated = updater::run_game_update(app.clone(), game).await?;
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
pub async fn install_from_catalog(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog_id: String,
    custom_install_dir: Option<String>,
) -> Result<GameEntry, String> {
    let _op_guard = acquire_game_op(&format!("catalog:{}", catalog_id))?;
    let default_install_dir = lock_recover(&state.config).default_install_dir.clone();
    // As the player sees it: read again here, the list could name another repository by now
    let item = catalog::current()
        .items
        .iter()
        .find(|c| c.id == catalog_id)
        .cloned()
        .ok_or("CATALOG_ITEM_NOT_FOUND")?;
    let parent_dir = match custom_install_dir.filter(|s| !s.trim().is_empty()) {
        Some(d) => d,
        None => default_install_dir,
    };
    let entry = updater::install_catalog_project(app.clone(), item, parent_dir).await?;
    sync_asset_scope(&app, std::slice::from_ref(&entry));
    Ok(entry)
}

/// Reinstalls a game whose files went missing: its own repository, into its own folder. The
/// interface only names the game, everything else comes from the library.
#[tauri::command]
pub async fn reinstall_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let reinstalled = updater::reinstall_game(app.clone(), game).await?;
    sync_asset_scope(&app, std::slice::from_ref(&reinstalled));
    Ok(reinstalled)
}

/// The player's files that fit each input of a game's prepare wizard: those of its last
/// preparation, then those found in the dump folders (subfolders included) and, for keys, in the
/// emulators' folders.
#[tauri::command]
pub async fn find_dump_candidates(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<HashMap<String, Vec<DumpCandidate>>, String> {
    let dirs = lock_recover(&state.config).dump_dirs.clone();
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || {
        let found = dumps::find_candidates(
            &game.name,
            Path::new(&game.install_dir),
            &game.prepare_inputs,
            &dirs,
        );
        updater::with_last_files(&game, found)
    })
    .await
    .map_err(|e| e.to_string())
}

/// The inputs of a game's preparation that Mango's engines spare the player now: the Wii's common key,
/// with Dolphin installed. The wizard asks for them as optional.
#[tauri::command]
pub async fn spared_inputs(state: State<'_, AppState>, game_id: String) -> Result<Vec<String>, String> {
    let game = lock_recover(&state.library).iter().find(|g| g.id == game_id).cloned().ok_or("GAME_NOT_FOUND")?;
    tokio::task::spawn_blocking(move || updater::spared_inputs(&game.prepare_inputs))
        .await
        .map_err(|e| e.to_string())
}

/// The room on the disk a game is prepared on, and what preparing it with these files may take:
/// the wizard tells the player before it starts. Nothing when the disk cannot tell.
#[tauri::command]
pub async fn prepare_room(
    state: State<'_, AppState>,
    game_id: String,
    inputs: HashMap<String, String>,
) -> Result<Option<updater::Room>, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || updater::room_for(&game, &inputs))
        .await
        .map_err(|e| e.to_string())
}

/// `room_seen`: the wizard told the player how much room the disk has. Without it, a disk short
/// of room stops the preparation before it starts.
#[tauri::command]
pub async fn run_prepare_wizard(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
    room_seen: Option<bool>,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let updated =
        updater::run_prepare_wizard(app.clone(), game, inputs, option_ids, room_seen.unwrap_or(false), true).await?;
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

/// Prepares a game just updated as it was the last time. Nothing when the wizard has to ask.
#[tauri::command]
pub async fn prepare_again(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Option<GameEntry>, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let prepared = updater::prepare_again(app.clone(), game).await?;
    sync_asset_scope(&app, prepared.as_slice());
    Ok(prepared)
}

/// Stops the preparation of a game, whoever started it.
#[tauri::command]
pub async fn stop_prepare(game_id: String) -> Result<(), String> {
    updater::stop_preparing(&game_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_that_could_not_be_checked_are_not_up_to_date() {
        // Offline, "Check now" answered "All recomps are up to date"
        let found = |id: &str| (id.to_string(), Ok(updater::up_to_date_info("o/r", "v1", "v1", None)));
        let failed = |id: &str, why: &str| (id.to_string(), Err(why.to_string()));
        let offline = checked(vec![failed("a", "DNS_FAILED|github.com"), failed("b", "NO_REPO")]);
        assert_eq!(offline.unwrap_err(), "DNS_FAILED|github.com");
        // One project gone, among others: those are told, and the interface sees it is missing
        let partly = checked(vec![failed("a", "RELEASE_REPO_NOT_FOUND|o/r"), found("b")]).unwrap();
        assert_eq!(partly.keys().collect::<Vec<_>>(), ["b"]);
        assert!(checked(Vec::new()).unwrap().is_empty(), "no game to check");
    }
}
