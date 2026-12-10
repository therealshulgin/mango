use crate::config::{catalog_cache_path, catalog_status_path, write_atomic};
use crate::models::{CatalogItem, CatalogItemStatus, CatalogResponse};
use chrono::Utc;
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::OnceLock;
use std::time::Duration;

mod sanitize;
mod remote;
mod status;
mod builtin;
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
pub use self::sanitize::{is_safe_folder_name, is_valid_accent, is_valid_repo};
pub use self::remote::{export_builtin_catalog_json, fetch_catalog};
pub use self::status::check_catalog_status;
pub(crate) use self::status::{
    github_latest_stable, interpret_latest_redirect, parse_release_feed, percent_decode,
    read_body_prefix, FeedRelease, LatestRelease,
};
pub use self::builtin::{
    builtin_catalog, builtin_cover_by_n64_id, find_builtin_by_name, find_builtin_by_repo,
};

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_CATALOG_ITEMS: usize = 500;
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
    /// The address a cached copy was downloaded from: never served for another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    items: Vec<T>,
}

const INVALID_CATALOG: &str = "CATALOG_INVALID";
