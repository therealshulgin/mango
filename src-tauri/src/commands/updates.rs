//! Update checks, updates, catalog installs and the prepare wizard.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{DumpCandidate, GameEntry, UpdateInfo};
use crate::{catalog, dumps, updater};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn check_game_update(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<UpdateInfo, String> {
    let (repo, current) = {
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
        )
    };
    updater::fetch_latest_release(&repo, current.as_deref()).await
}

#[tauri::command]
pub async fn check_all_updates(
    state: State<'_, AppState>,
) -> Result<HashMap<String, UpdateInfo>, String> {
    let targets: Vec<(String, String, Option<String>)> = {
        let lib = lock_recover(&state.library);
        // Hidden games are left alone, and an offline one cannot be updated
        lib.iter()
            .filter(|g| !g.hidden && !g.offline)
            .filter_map(|g| {
                g.repo
                    .clone()
                    .map(|r| (g.id.clone(), r, g.installed_version.clone()))
            })
            .collect()
    };

    let sem = Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for (id, repo, cur) in targets {
        let sem_clone = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
            // Up to date according to the public release page: no API request. Its anonymous
            // quota (60 an hour) is then left for real updates and installs
            if let Some(c) = cur.as_deref() {
                if let Some((tag, date)) = catalog::github_latest_stable(&repo).await {
                    if !updater::is_newer(Some(c), &tag) {
                        return (id, Ok(updater::up_to_date_info(&repo, c, &tag, date)));
                    }
                }
            }
            let res = updater::fetch_latest_release(&repo, cur.as_deref()).await;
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

#[tauri::command]
pub async fn run_prepare_wizard(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    let updated = updater::run_prepare_wizard(app.clone(), game, inputs, option_ids).await?;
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
