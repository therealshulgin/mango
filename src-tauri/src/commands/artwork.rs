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
    artwork::sgdb_search(&key, &query, None).await
}

#[tauri::command]
pub async fn sgdb_get_artwork(
    state: State<'_, AppState>,
    sgdb_game_id: u64,
) -> Result<Vec<SteamGridAsset>, String> {
    let key = lock_recover(&state.config).steamgriddb_api_key.clone();
    artwork::sgdb_get_assets(&key, sgdb_game_id, None).await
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

    let (cover, icon) = artwork::download_artwork(&game_id, &url, None).await?;
    let (updated, _) = state.change_library(|lib| {
        let entry = lib.iter_mut().find(|g| g.id == game_id).ok_or("GAME_NOT_FOUND")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        Ok(entry.clone())
    })?;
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

/// Searches for the covers the library lacks, or for all of them (`force`). Those found nowhere lately are left out,
/// unless the player asks for them `again`.
#[tauri::command]
pub async fn auto_fetch_missing_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
    provider: Option<String>,
    again: Option<bool>,
) -> Result<AutoFetchResult, String> {
    let provider = provider.unwrap_or_else(|| "auto".into());
    let api_key = lock_recover(&state.config).steamgriddb_api_key.trim().to_string();
    if provider == "steamgriddb" && api_key.is_empty() {
        return Err("NO_API_KEY".into());
    }

    let (snapshot, with_key, again) = (lock_recover(&state.library).clone(), !api_key.is_empty(), force || again.unwrap_or_default());
    let (targets, mut saved, damaged) = tokio::task::spawn_blocking(move || {
        let misses = if again { Default::default() } else { artwork::misses() };
        let lacks = |g: &GameEntry| !g.hidden && artwork::is_safe_game_id(&g.id) && (force || lacks_a_cover(g)) && !artwork::was_missed(&misses, g, with_key);
        // One emptied or cut short is there and shows nothing: the game has none, and its icon shows meanwhile (JAQ-10)
        let is_damaged = |cover: &String| Path::new(cover).is_file() && !artwork::is_whole_image(Path::new(cover));
        let damaged: Vec<String> = snapshot.iter().filter_map(|g| g.cover_path.clone()).filter(is_damaged).collect();
        let targets: Vec<GameEntry> = snapshot.into_iter().filter(lacks).collect();
        // A cover a cut-short search already saved is taken back without the network
        let saved = if force || targets.is_empty() { Default::default() } else { artwork::saved_covers() };
        (targets, saved, damaged)
    })
    .await
    .map_err(|e| e.to_string())?;

    let (room, round) = (Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY)), Arc::new(artwork::Round::default()));
    let mut tasks = FuturesUnordered::new();
    for game in targets {
        // Another search is on it
        let Some(search) = artwork::Search::begin(&game.id, &round) else {
            continue;
        };
        let (key, provider, room, saved) = (api_key.clone(), provider.clone(), Arc::clone(&room), saved.remove(&game.id));
        tasks.push(tokio::spawn(async move {
            let _permit = room.acquire().await;
            let (search, back) = tokio::task::spawn_blocking(move || {
                let back = saved.and_then(|saved| artwork::take_back(&search, &saved));
                (search, back)
            })
            .await
            .ok()?;
            let found = match back {
                Some(paths) => Ok(paths),
                None => artwork::auto_fetch_artwork_for_game(&key, &provider, &game, &search).await,
            };
            Some((game, search, found))
        }));
    }

    // Each cover reaches the library and the interface as soon as it is saved, and the library
    // is written every few covers: a long search (hundreds of N64 boxes) shows its progress on
    // the tiles, and closing Mango midway keeps what was found.
    let (mut found_for, mut failed, mut missed): (Vec<String>, Vec<String>, Vec<GameEntry>) = Default::default();
    let mut unsaved = 0usize;
    let mut last_save = Instant::now();
    if !damaged.is_empty() {
        let mut lib = lock_recover(&state.library);
        for game in lib.iter_mut().filter(|g| g.cover_path.as_ref().is_some_and(|cover| damaged.contains(cover))) {
            game.cover_path = None;
            unsaved += 1;
        }
    }
    while let Some(joined) = tasks.next().await {
        let Ok(Some((game, search, found))) = joined else {
            continue;
        };
        let (cover, icon) = match found {
            Ok(paths) => paths,
            // The player chose one meanwhile: nothing is missing
            Err(_) if search.is_late() => continue,
            Err(_) => {
                failed.push(game.name.clone());
                if !search.is_unanswered() {
                    missed.push(game);
                }
                continue;
            }
        };
        {
            let mut lib = lock_recover(&state.library);
            // Theirs is in place, and what was found here is gone (JAQ-01)
            if search.is_late() {
                continue;
            }
            if let Some(entry) = lib.iter_mut().find(|g| g.id == game.id) {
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
        found_for.push(game.id.clone());
        let _ = app.emit("artwork-updated", ArtworkUpdatedEvent { game_id: game.id, cover_path: cover, icon_path: icon });
    }

    let library = {
        let lib = lock_recover(&state.library);
        if unsaved > 0 {
            config::save_library(&lib)?;
        }
        lib.clone()
    };
    let updated_count = found_for.len();
    if provider == "auto" && (updated_count > 0 || !missed.is_empty()) {
        let _ = tokio::task::spawn_blocking(move || artwork::note_misses(&missed, &found_for, with_key)).await;
    }

    sync_asset_scope(&app, &library);
    Ok(AutoFetchResult {
        library,
        updated_count,
        failed,
    })
}

/// True for a game without a cover to show. Its icon is enough, unless the catalog has the game's own box.
fn lacks_a_cover(game: &GameEntry) -> bool {
    let shows = |path: &Option<String>, fits: fn(&Path) -> bool| path.as_deref().is_some_and(|path| fits(Path::new(path)));
    !shows(&game.cover_path, artwork::is_whole_image) && !(shows(&game.icon_path, artwork::can_decode_local_image) && artwork::catalog_cover(game).is_none())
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

    let (updated, _) = state.change_library(|lib| {
        let entry = lib.iter_mut().find(|g| g.id == game_id).ok_or("GAME_NOT_FOUND")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        Ok(entry.clone())
    })?;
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
