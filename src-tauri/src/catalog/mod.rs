//! The projects Mango can install: its own list, published in its repository and read from there
//! so that new projects come without updating Mango, and the one a player may add to it.

use crate::config::{
    added_catalog_cache_path, catalog_cache_path, catalog_status_path, write_atomic,
};
use crate::models::{CatalogItem, CatalogItemStatus, CatalogResponse};
use crate::system::Os;
use chrono::Utc;
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

mod sanitize;
mod remote;
mod status;
mod builtin;
mod current;
mod lookup;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use self::sanitize::*;
#[allow(unused_imports)]
use self::remote::*;
#[allow(unused_imports)]
use self::status::*;
#[allow(unused_imports)]
use self::builtin::*;
#[allow(unused_imports)]
use self::current::*;
pub use self::current::{current, offered, open, refresh};
pub use self::lookup::{cover_by_n64_id, find_by_name, find_by_name_and_platform, find_by_repo};
pub use self::sanitize::{is_safe_folder_name, is_valid_accent, is_valid_repo};
pub use self::status::check_catalog_status;
pub(crate) use self::status::{
    github_latest_stable, interpret_latest_redirect, parse_release_feed, percent_decode,
    read_body_prefix, FeedRelease, LatestRelease,
};
#[cfg(test)]
pub use self::builtin::builtin_catalog;

/// Mango's catalog, as its repository publishes it: the file this build has in it.
const OFFICIAL_URL: &str =
    "https://raw.githubusercontent.com/therealshulgin/mango/main/catalog.json";
/// A copy younger than this is not downloaded again, unless the player asks.
const REFRESH_AFTER: Duration = Duration::from_secs(6 * 3600);

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
/// Far above today's 300: a list cut short by an older Mango would lose its last projects.
const MAX_CATALOG_ITEMS: usize = 2000;
/// A project's availability is checked again after this long (or on a manual refresh).
const STATUS_TTL_SECS: i64 = 12 * 3600;
const STATUS_CONCURRENCY: usize = 6;
/// Enough of a GitHub releases feed to read its newest entry; the rest is release notes.
const FEED_PREFIX_BYTES: usize = 64 * 1024;

/// A catalog as it is served, or as Mango caches it. Read with `T = serde_json::Value`, so that
/// its entries are checked one by one.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteCatalogEnvelope<T = CatalogItem> {
    #[serde(default)]
    updated_at: Option<String>,
    /// The address a kept copy was downloaded from: never served for another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    items: Vec<T>,
    /// The projects of consoles Mango 0.7.0 does not know: it reads `items` alone, and never shows
    /// a project it could not handle.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    more_items: Vec<T>,
    /// The projects Mango 0.8.1 could not set up (FaceShip, whose release is its setup program alone):
    /// it reads `items` and `more_items` alone, and never shows them.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    newer_items: Vec<T>,
    /// A copy kept as published, every list apart. One kept by Mango 0.8.1 put together the lists it
    /// read, and holds no `newer_items`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    kept_whole: bool,
}

impl<T> RemoteCatalogEnvelope<T> {
    fn all(self) -> Vec<T> {
        self.items.into_iter().chain(self.more_items).chain(self.newer_items).collect()
    }
}

const INVALID_CATALOG: &str = "CATALOG_INVALID";
