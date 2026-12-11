//! The catalog compiled into Mango: its first one, and the one it falls back on.

use super::*;

/// It lives in `catalog.json` at the root of the repository, the very file that is published.
pub(super) const BUILTIN_CATALOG_JSON: &str = include_str!("../../../catalog.json");

/// The built-in projects, and when their list last changed.
pub(super) fn builtin() -> &'static (Vec<CatalogItem>, Option<String>) {
    static BUILTIN: OnceLock<(Vec<CatalogItem>, Option<String>)> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        parse_catalog_json(BUILTIN_CATALOG_JSON).unwrap_or_else(|e| {
            eprintln!("[mango] built-in catalog.json is invalid: {}", e);
            (Vec::new(), None)
        })
    })
}

#[cfg(test)]
pub fn builtin_catalog() -> Vec<CatalogItem> {
    builtin().0.clone()
}
