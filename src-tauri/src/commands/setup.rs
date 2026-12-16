//! The disks and the folders the first launch offers, and what the player's own hold.

use crate::guards::lock_recover;
use crate::launcher::AppState;
use crate::models::{DiscoveredFolder, DumpFolder, InstallDrive};
use crate::{drives, dumps, scanner};
use std::path::{Path, PathBuf};
use tauri::State;

/// Disks may be asleep: never on the interface's thread.
async fn on_disk<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_install_drives() -> Result<Vec<InstallDrive>, String> {
    on_disk(drives::install_drives).await
}

#[tauri::command]
pub async fn discover_dump_folders() -> Result<Vec<DumpFolder>, String> {
    on_disk(dumps::discover_folders).await
}

/// What is in a folder the player picked for their dumps.
#[tauri::command]
pub async fn inspect_dump_folder(state: State<'_, AppState>, path: PathBuf) -> Result<DumpFolder, String> {
    let known: std::collections::HashMap<PathBuf, String> = lock_recover(&state.library)
        .iter()
        .filter_map(|game| game.rom.as_ref().map(|rom| (PathBuf::from(&rom.path), game.platform.clone())))
        .collect();
    on_disk(move || dumps::dumps_in(&path, &known)).await
}

/// What is in a folder the player picked for the recomps already installed.
#[tauri::command]
pub async fn inspect_recomp_folder(path: PathBuf) -> Result<DiscoveredFolder, String> {
    on_disk(move || scanner::recomps_in(Path::new(&path))).await
}
