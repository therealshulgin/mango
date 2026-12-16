//! Covers and icons: the cover kept for each game and its HD `.ico`, where covers are found
//! online, the light thumbnails shown on the tiles, and the desktop shortcuts.

use crate::config::{artwork_dir, icons_dir};
use crate::models::{GameEntry, SteamGridAsset, SteamGridGame};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use std::borrow::Cow;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

mod boxes;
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
pub use self::boxes::{gamecube_name, wii_name};
pub(crate) use self::images::{decode_image_bytes, open_image_with_bytes, validate_image_bytes, MAX_IMAGE_BYTES};
pub use self::images::{can_decode_local_image, read_image_as_data_url};
pub use self::search::catalog_cover;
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

fn save_cover_as_is(game_id: &str, bytes: &[u8], img: &DynamicImage) -> Result<PathBuf, String> {
    let (ext, contents) = cover_contents(bytes, img)?;
    save_cover_file(game_id, ext, &contents)
}

/// What a cover's file holds, and its extension. A PNG or JPEG is kept as it came, downloaded or
/// picked on the disk: re-encoding it as PNG made it 2 to 5 times heavier, and a
/// photo too heavy for its icon to be read back ("Image file too large"). Other formats become
/// PNG.
fn cover_contents<'a>(
    bytes: &'a [u8],
    img: &DynamicImage,
) -> Result<(&'static str, Cow<'a, [u8]>), String> {
    match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => Ok(("png", Cow::Borrowed(bytes))),
        Ok(ImageFormat::Jpeg) => Ok(("jpg", Cow::Borrowed(bytes))),
        _ => {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, ImageFormat::Png)
                .map_err(|e| format!("IMAGE_ENCODE_FAILED|{}", e))?;
            Ok(("png", Cow::Owned(buf.into_inner())))
        }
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
    crate::config::write_atomic(&cover_path, bytes)?;
    Ok(cover_path)
}

/// Makes the icon from a cover just saved in `dir`, and only then removes the game's older
/// covers. A cover the icon cannot be made from (too big to read back once re-encoded...) is
/// removed instead and the previous one stays: it used to be deleted first, and lost (NET-10).
fn adopt_cover(
    dir: &Path,
    game_id: &str,
    cover: PathBuf,
    make_icon: impl FnOnce(&Path) -> Result<PathBuf, String>,
) -> Result<(String, String), String> {
    let icon = match make_icon(&cover) {
        Ok(icon) => icon,
        Err(e) => {
            let _ = fs::remove_file(&cover);
            return Err(e);
        }
    };
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if entry.path() != cover && is_cover_file_of(&fname, game_id) {
                if let Err(e) = fs::remove_file(entry.path()) {
                    eprintln!("[mango] could not remove old cover {}: {}", fname, e);
                }
            }
        }
    }
    Ok((
        cover.to_string_lossy().to_string(),
        icon.to_string_lossy().to_string(),
    ))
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

/// Imports a local image file as the game's cover (into Mango's cache, a PNG or JPEG as it is)
/// and creates its HD .ico.
pub fn import_local_artwork(game_id: &str, source_path: &Path) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let (bytes, img) = open_image_with_bytes(source_path)?;
    let cover = save_cover_as_is(game_id, &bytes, &img)?;
    adopt_cover(&artwork_dir(), game_id, cover, |c| generate_hd_ico(c, game_id, true))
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
        .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?
        .error_for_status()
        .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?;
    let bytes = crate::net::read_body_limited(resp, MAX_IMAGE_BYTES as usize).await?;

    let gid = game_id.to_string();
    tokio::task::spawn_blocking(move || {
        let img = decode_image_bytes(&bytes)?;
        let cover = save_cover_as_is(&gid, &bytes, &img)?;
        adopt_cover(&artwork_dir(), &gid, cover, |c| generate_hd_ico(c, &gid, true))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_picked_on_the_disk_is_kept_as_it_is() {
        // Re-encoded as PNG, a photo could grow past the size its icon is read back from: the
        // import failed with "Image file too large"
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x * 4) as u8, (y * 5) as u8, 128])
        }));
        let encoded = |format: ImageFormat| {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, format).unwrap();
            buf.into_inner()
        };
        let dir = std::env::temp_dir().join(format!("mango-cover-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let jpeg = encoded(ImageFormat::Jpeg);
        let photo = dir.join("photo.jpg");
        fs::write(&photo, &jpeg).unwrap();
        let (bytes, decoded) = open_image_with_bytes(&photo).unwrap();
        let (ext, contents) = cover_contents(&bytes, &decoded).unwrap();
        assert_eq!((ext, contents.as_ref()), ("jpg", jpeg.as_slice()));
        // A PNG as well; another format becomes a PNG
        let png = encoded(ImageFormat::Png);
        assert_eq!(cover_contents(&png, &img).unwrap(), ("png", Cow::Borrowed(png.as_slice())));
        let bmp = encoded(ImageFormat::Bmp);
        let (ext, contents) = cover_contents(&bmp, &img).unwrap();
        assert_eq!((ext, image::guess_format(&contents).ok()), ("png", Some(ImageFormat::Png)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_previous_cover_stays_until_the_new_one_has_its_icon() {
        // NET-10: a cover too big to read back once re-encoded cost the previous one, and its
        // own file stayed behind
        let dir = std::env::temp_dir().join(format!("mango-covers-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            let path = dir.join(name);
            fs::write(&path, b"png").unwrap();
            path
        };
        let previous = file("game-ab12-1000.png");
        let other_game = file("game-ab12-cd-1000.png");
        let icon = dir.join("game-ab12.ico");

        let refused = file("game-ab12-2000.png");
        let too_big = |_: &Path| Err("Image file too large (max 20 MB)".to_string());
        assert!(adopt_cover(&dir, "game-ab12", refused.clone(), too_big).is_err());
        assert!(previous.is_file() && !refused.is_file());

        let new = file("game-ab12-3000.png");
        let kept = adopt_cover(&dir, "game-ab12", new.clone(), |_| Ok(icon.clone())).unwrap();
        assert_eq!(kept, (new.to_string_lossy().to_string(), icon.to_string_lossy().to_string()));
        assert!(new.is_file() && !previous.is_file() && other_game.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
