//! The catalog compiled into Mango: its first one, and the one it falls back on.

use super::*;

/// It lives in `catalog.json` at the root of the repository, the very file that is published.
pub(super) const BUILTIN_CATALOG_JSON: &str = include_str!("../../../catalog.json");

/// The built-in projects, and when their list last changed.
pub(super) fn builtin() -> &'static (Vec<CatalogItem>, Option<String>) {
    static BUILTIN: OnceLock<(Vec<CatalogItem>, Option<String>)> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        // Whole or not at all, as the tests check: `read_items` falls back on this very list
        match serde_json::from_str::<RemoteCatalogEnvelope>(BUILTIN_CATALOG_JSON) {
            Ok(list) => {
                let updated_at = list.updated_at.clone();
                (sanitize_remote_items(list.all()), updated_at)
            }
            Err(e) => {
                eprintln!("[mango] built-in catalog.json is invalid: {}", e);
                (Vec::new(), None)
            }
        }
    })
}

/// The ids of the built-in `newer_items`, which Mango 0.8.1 does not read.
pub(super) fn builtin_newer_ids() -> &'static HashSet<String> {
    static IDS: OnceLock<HashSet<String>> = OnceLock::new();
    IDS.get_or_init(|| {
        let list = serde_json::from_str::<RemoteCatalogEnvelope<serde_json::Value>>(BUILTIN_CATALOG_JSON);
        let ids = list.map(|list| list.newer_items.iter().filter_map(|item| Some(item.get("id")?.as_str()?.to_ascii_lowercase())).collect());
        ids.unwrap_or_default()
    })
}

#[cfg(test)]
pub fn builtin_catalog() -> Vec<CatalogItem> {
    builtin().0.clone()
}
