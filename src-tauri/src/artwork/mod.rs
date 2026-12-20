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
mod covers;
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
pub use self::covers::{
    download_artwork, forget, import_local_artwork, misses, note_misses, saved_covers, sweep_orphans, take_back, was_missed, Round, Search,
};
pub(crate) use self::images::{decode_image_bytes, open_image_with_bytes, validate_image_bytes, MAX_IMAGE_BYTES};
pub use self::images::{can_decode_local_image, is_whole_image, read_image_as_data_url};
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
