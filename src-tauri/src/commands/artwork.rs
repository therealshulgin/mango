//! Covers and icons: eShop, SteamGridDB and local files, and the thumbnails of the tiles.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{
    ArtworkUpdatedEvent, AutoFetchResult, GameEntry, SteamGridAsset, SteamGridGame,
};
use crate::{artwork, config};
use futures_util::stream::{FuturesUnordered, StreamExt};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::Emitter;
use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, Runtime, State, UriSchemeContext, UriSchemeResponder};

/// Scheme of the thumbnails: `thumb://localhost/<source>?side=<px>`, which the webview on
/// Windows reaches as `http://thumb.localhost/…` (allowed by the CSP in `tauri.conf.json`).
pub const THUMB_SCHEME: &str = "thumb";

/// Serves the thumbnail of a catalog cover (its https URL) or of a library image (its path),
/// read from the cache or made on the spot. A failure answers 404, and the tile shows the full
/// image instead.
pub fn thumbnail_protocol<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = ctx.app_handle().clone();
    let parsed = artwork::parse_thumb_request(request.uri().path(), request.uri().query());
    tauri::async_runtime::spawn(async move {
        let result = match parsed {
            None => Err("INVALID_REQUEST".to_string()),
            Some((source, side)) if source.starts_with("https://") => {
                artwork::remote_thumbnail(&source, side).await
            }
            Some((source, side)) => {
                let allowed = ensure_allowed_image_path(&app.state::<AppState>(), &source);
                match allowed {
                    Ok(path) => artwork::local_thumbnail(path, side).await,
                    Err(e) => Err(e),
                }
            }
        };
        let response = match result {
            Ok(thumb) => Response::builder()
                .header(header::CONTENT_TYPE, thumb.mime)
                .header(header::CACHE_CONTROL, "max-age=604800")
                .body(thumb.bytes),
            Err(_) => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(header::CACHE_CONTROL, "no-store")
                .body(Vec::new()),
        };
        responder.respond(response.unwrap_or_else(|_| {
            let mut failed = Response::new(Vec::new());
            *failed.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
            failed
        }));
    });
}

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
        return Err("GAME_NOT_FOUND".into());
    }

    let (cover, icon) = artwork::download_artwork(&game_id, &url).await?;
    let updated = {
        let mut lib = lock_recover(&state.library);
        let entry = lib
            .iter_mut()
            .find(|g| g.id == game_id)
            .ok_or("GAME_NOT_FOUND")?;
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
                // An icon is enough to show, unless the catalog has the game's own box
                if let Some(ic) = &g.icon_path {
                    if artwork::can_decode_local_image(Path::new(ic))
                        && artwork::catalog_cover(g).is_none()
                    {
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
    let mut tasks = FuturesUnordered::new();
    for game in targets {
        let key = api_key.clone();
        let prov = provider_str.clone();
        let sem_clone = Arc::clone(&sem);
        tasks.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
            // A cover a cut-short search already saved is taken back without the network
            if !force {
                let gid = game.id.clone();
                let saved = tokio::task::spawn_blocking(move || artwork::reuse_saved_cover(&gid))
                    .await
                    .ok()
                    .flatten();
                if let Some(paths) = saved {
                    return (game.id, game.name, Ok(paths));
                }
            }
            let res = artwork::auto_fetch_artwork_for_game(&key, &prov, &game).await;
            (game.id, game.name, res)
        }));
    }

    // Each cover reaches the library and the interface as soon as it is saved, and the library
    // is written every few covers: a long search (hundreds of N64 boxes) shows its progress on
    // the tiles, and closing Mango midway keeps what was found.
    let mut updated_count = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let mut unsaved = 0usize;
    let mut last_save = Instant::now();
    while let Some(joined) = tasks.next().await {
        let Ok((gid, gname, res)) = joined else {
            continue;
        };
        match res {
            Ok((cover, icon)) => {
                {
                    let mut lib = lock_recover(&state.library);
                    if let Some(entry) = lib.iter_mut().find(|g| g.id == gid) {
                        entry.cover_path = Some(cover.clone());
                        entry.icon_path = Some(icon.clone());
                    }
                    unsaved += 1;
                    if unsaved >= 20 || last_save.elapsed() >= Duration::from_secs(3) {
                        let _ = config::save_library(&lib);
                        unsaved = 0;
                        last_save = Instant::now();
                    }
                }
                let _ = app.emit(
                    "artwork-updated",
                    ArtworkUpdatedEvent {
                        game_id: gid,
                        cover_path: cover,
                        icon_path: icon,
                    },
                );
                updated_count += 1;
            }
            Err(_) => failed.push(gname),
        }
    }

    let library = {
        let lib = lock_recover(&state.library);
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
        return Err("GAME_NOT_FOUND".into());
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
            .ok_or("GAME_NOT_FOUND")?;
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
