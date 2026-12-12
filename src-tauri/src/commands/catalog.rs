//! The catalog and the status of its projects.

use crate::catalog;
use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{CatalogItemStatus, CatalogResponse};
use std::collections::HashMap;
use tauri::State;

/// The catalog as it stands, without waiting for the network.
#[tauri::command]
pub fn get_catalog() -> CatalogResponse {
    catalog::offered()
}

/// The same, read again where it is published: at most every few hours unless forced.
#[tauri::command]
pub async fn fetch_catalog(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<CatalogResponse, String> {
    let added_url = lock_recover(&state.config).catalog_url.clone();
    catalog::refresh(&added_url, force_refresh).await;
    Ok(catalog::offered())
}

#[tauri::command]
pub async fn check_catalog_status(force: bool) -> Result<HashMap<String, CatalogItemStatus>, String> {
    Ok(catalog::check_catalog_status(&catalog::offered().items, force).await)
}
