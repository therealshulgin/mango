//! Covers and icons: eShop, SteamGridDB and local files.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{AutoFetchResult, GameEntry, SteamGridAsset, SteamGridGame};
use crate::{artwork, config};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn sgdb_search_games(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SteamGridGame>, String> {
    let key = lock_recover(&state.config).steamgriddb_api_key.clone();
    artwork::sgdb_search(&key, &query).await
}

#[tauri::command]
pub async fn sgdb_get_artwork(
    state: State<'_, AppState>,
    sgdb_game_id: u64,
) -> Result<Vec<SteamGridAsset>, String> {
    let key = lock_recover(&state.config).steamgriddb_api_key.clone();
    artwork::sgdb_get_assets(&key, sgdb_game_id).await
}

#[tauri::command]
pub async fn apply_artwork_url(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    url: String,
) -> Result<GameEntry, String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }

    let (cover, icon) = artwork::download_artwork(&game_id, &url).await?;
    let updated = {
        let mut lib = lock_recover(&state.library);
        let entry = lib
            .iter_mut()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        let cloned = entry.clone();
        config::save_library(&lib)?;
        cloned
    };
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
pub async fn nintendo_search_artwork(
    query: String,
    platform: Option<String>,
) -> Result<Vec<SteamGridAsset>, String> {
    artwork::nintendo_search_artwork(&query, platform.as_deref()).await
}

#[tauri::command]
pub async fn auto_fetch_missing_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
    provider: Option<String>,
) -> Result<AutoFetchResult, String> {
    let provider_str = provider.unwrap_or_else(|| "auto".into());
    let api_key = lock_recover(&state.config)
        .steamgriddb_api_key
        .trim()
        .to_string();

    if provider_str == "steamgriddb" && api_key.is_empty() {
        return Err("NO_API_KEY".into());
    }

    let snapshot = lock_recover(&state.library).clone();
    let targets: Vec<GameEntry> = tokio::task::spawn_blocking(move || {
        snapshot
            .into_iter()
            .filter(|g| {
                if g.hidden || !artwork::is_safe_game_id(&g.id) {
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
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?;

    if targets.is_empty() {
        let lib = lock_recover(&state.library).clone();
        return Ok(AutoFetchResult {
            library: lib,
            updated_count: 0,
            failed: Vec::new(),
        });
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for game in targets {
        let key = api_key.clone();
        let prov = provider_str.clone();
        let sem_clone = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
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
        let mut lib = lock_recover(&state.library);
        for entry in lib.iter_mut() {
            if let Some((cover, icon)) = fetched.remove(&entry.id) {
                entry.cover_path = Some(cover);
                entry.icon_path = Some(icon);
            }
        }
        config::save_library(&lib)?;
        lib.clone()
    };

    sync_asset_scope(&app, &library);
    Ok(AutoFetchResult {
        library,
        updated_count,
        failed,
    })
}

#[tauri::command]
pub async fn apply_artwork_file(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    file_path: String,
) -> Result<GameEntry, String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }

    let gid = game_id.clone();
    let (cover, icon) = tokio::task::spawn_blocking(move || {
        artwork::import_local_artwork(&gid, Path::new(&file_path))
    })
    .await
    .map_err(|e| e.to_string())??;

    let updated = {
        let mut lib = lock_recover(&state.library);
        let entry = lib
            .iter_mut()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        let cloned = entry.clone();
        config::save_library(&lib)?;
        cloned
    };
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
pub async fn read_image_data_url(
    state: State<'_, AppState>,
    path: String,
) -> Result<String, String> {
    let allowed_path = ensure_allowed_image_path(&state, &path)?;
    tokio::task::spawn_blocking(move || artwork::read_image_as_data_url(&allowed_path))
        .await
        .map_err(|e| e.to_string())?
}
