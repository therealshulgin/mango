//! Covers and icons: the cover kept for each game and its HD `.ico`, where covers are found
//! online, the light thumbnails shown on the tiles, and the desktop shortcuts.

use crate::config::{artwork_dir, icons_dir};
use crate::models::{GameEntry, SteamGridAsset, SteamGridGame};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

mod icon;
mod images;
mod search;
mod shortcut;
mod thumbs;

#[allow(unused_imports)]
use self::icon::*;
#[allow(unused_imports)]
use self::images::*;
#[allow(unused_imports)]
use self::search::*;
#[allow(unused_imports)]
use self::shortcut::*;
pub use self::images::{can_decode_local_image, read_image_as_data_url};
pub use self::search::{auto_fetch_artwork_for_game, nintendo_search_artwork, sgdb_get_assets, sgdb_search};
pub use self::shortcut::create_desktop_shortcut;
pub use self::thumbs::{local_thumbnail, parse_thumb_request, prune_thumbnails, remote_thumbnail};

/// Game ids end up in cache file names; only the formats Mango generates are accepted
/// (`game-<hex>`, `manual-<uuid>`, `cat-<catalog id>`).
pub fn is_safe_game_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ensure_safe_game_id(id: &str) -> Result<(), String> {
    if is_safe_game_id(id) {
        Ok(())
    } else {
        Err("INVALID_GAME_ID".into())
    }
}

/// True for `<game_id>.png` (legacy) and `<game_id>-<millis>.<png|jpg>` cache names only, so
/// that ids sharing a prefix (`cat-totk` / `cat-totk-recomp`) never delete each other's covers.
fn is_cover_file_of(fname: &str, game_id: &str) -> bool {
    if fname == format!("{}.png", game_id) {
        return true;
    }
    fname
        .strip_prefix(game_id)
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|rest| rest.strip_suffix(".png").or_else(|| rest.strip_suffix(".jpg")))
        .map(|stamp| !stamp.is_empty() && stamp.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

fn save_cover_png(game_id: &str, img: &DynamicImage) -> Result<PathBuf, String> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| format!("Failed to save cover: {}", e))?;
    save_cover_file(game_id, "png", buf.get_ref())
}

/// A downloaded PNG or JPEG is kept as it came: re-encoding it as PNG made it 2 to 5 times
/// heavier (HANDOVER-20). Other formats are converted to PNG.
fn save_downloaded_cover(game_id: &str, bytes: &[u8], img: &DynamicImage) -> Result<PathBuf, String> {
    match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => save_cover_file(game_id, "png", bytes),
        Ok(ImageFormat::Jpeg) => save_cover_file(game_id, "jpg", bytes),
        _ => save_cover_png(game_id, img),
    }
}

fn save_cover_file(game_id: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    ensure_safe_game_id(game_id)?;
    let dir = artwork_dir();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let cover_path = dir.join(format!("{}-{}.{}", game_id, stamp, ext));
    crate::config::write_atomic(&cover_path, bytes)
        .map_err(|e| format!("Failed to save cover: {}", e))?;

    // Remove older covers only once the new one is safely on disk
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if entry.path() != cover_path && is_cover_file_of(&fname, game_id) {
                if let Err(e) = fs::remove_file(entry.path()) {
                    eprintln!("[mango] could not remove old cover {}: {}", fname, e);
                }
            }
        }
    }
    Ok(cover_path)
}

/// A cover already in the cache for this game, left by a search that was cut short (Mango
/// closed midway): reused with a fresh icon instead of being downloaded again.
pub fn reuse_saved_cover(game_id: &str) -> Option<(String, String)> {
    if !is_safe_game_id(game_id) {
        return None;
    }
    let newest = fs::read_dir(artwork_dir())
        .ok()?
        .flatten()
        .filter(|e| is_cover_file_of(&e.file_name().to_string_lossy(), game_id))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(modified, _)| *modified)?
        .1;
    if !can_decode_local_image(&newest) {
        return None;
    }
    let ico = generate_hd_ico(&newest, game_id, true).ok()?;
    Some((
        newest.to_string_lossy().to_string(),
        ico.to_string_lossy().to_string(),
    ))
}

/// Imports a local image file as the game's cover (saved as PNG in Mango cache) and creates its HD .ico.
pub fn import_local_artwork(game_id: &str, source_path: &Path) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let img = open_image_robust(source_path)?;
    let cover_path = save_cover_png(game_id, &img)?;
    let ico_path = generate_hd_ico(&cover_path, game_id, true)?;
    Ok((
        cover_path.to_string_lossy().to_string(),
        ico_path.to_string_lossy().to_string(),
    ))
}

/// Downloads an image (public https only, 20 MB max) into Mango artwork cache and generates its HD .ico.
pub async fn download_artwork(game_id: &str, url: &str) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let parsed = crate::net::validate_public_https_url(url).await?;
    let client = crate::net::http_client(30)?;
    let resp = client
        .get(parsed)
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e))?
        .error_for_status()
        .map_err(|e| format!("HTTP error: {}", e))?;
    let bytes = crate::net::read_body_limited(resp, MAX_IMAGE_BYTES as usize).await?;

    let gid = game_id.to_string();
    tokio::task::spawn_blocking(move || {
        let img = decode_image_bytes(&bytes)?;
        let cover_path = save_downloaded_cover(&gid, &bytes, &img)?;
        let ico_path = generate_hd_ico(&cover_path, &gid, true)?;
        Ok((
            cover_path.to_string_lossy().to_string(),
            ico_path.to_string_lossy().to_string(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}
