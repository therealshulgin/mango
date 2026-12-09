//! The catalog and the status of its projects.

use crate::catalog;
use crate::guards::*;
use crate::launcher::AppState;
use crate::models::{CatalogItem, CatalogItemStatus, CatalogResponse};
use std::collections::HashMap;
use tauri::State;

#[tauri::command]
pub fn get_catalog() -> Vec<CatalogItem> {
    catalog::builtin_catalog()
}

#[tauri::command]
pub async fn fetch_catalog(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<CatalogResponse, String> {
    let url = lock_recover(&state.config).catalog_url.clone();
    Ok(catalog::fetch_catalog(&url, force_refresh).await)
}

#[tauri::command]
pub fn export_catalog_json() -> String {
    catalog::export_builtin_catalog_json()
}

#[tauri::command]
pub async fn check_catalog_status(
    state: State<'_, AppState>,
    force: bool,
) -> Result<HashMap<String, CatalogItemStatus>, String> {
    let url = lock_recover(&state.config).catalog_url.clone();
    let items = catalog::fetch_catalog(&url, false).await.items;
    Ok(catalog::check_catalog_status(&items, force).await)
}
