use crate::backups;
use crate::config::{app_data_dir, save_library};
use crate::launcher::AppState;
use crate::models::{AdapterKind, CatalogItem, GameEntry, ProgressEvent, UpdateInfo};
use crate::scanner::{
    files_missing, fill_templates, game_folder, is_allowed_game_path, is_own_folder, merge_one,
    path_key, path_within, prepared_by_the_player, refresh_presence, scan_described_folder,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::Command;

mod names;
mod release;
pub(crate) mod pages;
mod files;
#[cfg(not(windows))]
mod linux_release;
mod prepare;
mod room;
mod history;
mod trail;
mod wii_disc;
#[cfg(windows)]
mod job;
mod again;
mod builder;
mod install;
mod update;
mod reinstall;
mod nup_folder;
#[cfg(test)]
mod tests;
#[cfg(all(test, not(windows)))]
mod linux_tests;

#[allow(unused_imports)]
use self::names::*;
#[allow(unused_imports)]
use self::release::*;
#[allow(unused_imports)]
use self::pages::*;
#[allow(unused_imports)]
use self::files::*;
/// The emulator engines are downloaded like releases.
pub(crate) use self::files::download_file;
/// Mod archives and save backups are counted the same way before they are opened.
pub(crate) use self::files::declared_zip_entries;
pub(crate) use self::names::validate_single_filename;
/// A folder added by hand may have no manifest either.
pub(crate) use self::files::find_fallback_exe;
#[allow(unused_imports)]
use self::prepare::*;
#[allow(unused_imports)]
use self::again::*;
#[allow(unused_imports)]
use self::builder::*;
#[allow(unused_imports)]
use self::install::*;
#[allow(unused_imports)]
use self::update::*;
#[allow(unused_imports)]
use self::reinstall::*;
#[allow(unused_imports)]
use self::nup_folder::*;
pub use self::install::install_catalog_project;
pub(crate) use self::install::INSTALL_MARKER;
pub use self::prepare::{run_prepare_wizard, start_args};
pub use self::room::{room_for, Room};
pub(crate) use self::history::{adopt as adopt_history, left_unfinished};
pub use self::nup_folder::sweep_cut_unpackings;
pub use self::trail::{last_failure, Failure};
pub use self::wii_disc::{spared_inputs, sweep_laid_out};
pub(crate) use self::prepare::waits_for_files;
pub use self::again::{prepare_again, with_last_files};
pub use self::builder::{holds_mango_open, is_preparing, keep_preparing, stop_all, stop_preparing};
pub use self::reinstall::reinstall_game;
pub(crate) use self::reinstall::repo_key;
pub use self::release::{fetch_latest_release, fetch_latest_release_for, InstalledRelease};
pub use self::update::run_game_update;
pub(crate) use self::release::{has_version_number, is_newer_release};
#[cfg(test)]
pub(crate) use self::pages::release_on_pages;
#[cfg(test)]
pub(crate) use self::release::pick_asset_for;
pub(crate) use self::release::up_to_date_info;
pub(crate) use self::release::is_newer;

/// Always removes a temporary `staging/<id>` folder when dropped (success, error, or cancellation), tried
/// again while another program holds one of its files a moment.
struct StagingGuard(PathBuf);

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = crate::guards::retrying(|| fs::remove_dir_all(&self.0));
        }
    }
}

/// What downloads cut short as Mango closed left in its staging folder: a release and what came out of it, gigabytes
/// taken away only when the same game was tried again (P-18). Those begun since Mango started stay.
pub fn sweep_staging(started: std::time::SystemTime) {
    sweep_staging_in(&app_data_dir().join("staging"), started);
}

fn sweep_staging_in(staging: &Path, started: std::time::SystemTime) {
    for entry in fs::read_dir(staging).into_iter().flatten().flatten() {
        let made = entry.metadata().and_then(|meta| meta.created().or_else(|_| meta.modified()));
        if made.is_ok_and(|made| made < started) {
            let path = entry.path();
            let _ = crate::guards::retrying(|| if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) });
        }
    }
}

/// What the progress banner says.
#[derive(Debug, Clone)]
pub(crate) enum ProgressText {
    /// Mango's own words: a `progress.*` key of the interface's dictionary and the values it
    /// names, worded by the interface in the player's language.
    Key(&'static str, serde_json::Map<String, Value>),
    /// Shown as it is: what a game's own tool prints, a label from its manifest.
    Raw(String),
}

impl ProgressText {
    pub(crate) fn key(key: &'static str) -> Self {
        Self::Key(key, serde_json::Map::new())
    }

    /// `values`: a JSON object, `json!({ "dir": ... })`. Numbers are written the way the
    /// player's language writes them.
    pub(crate) fn with(key: &'static str, values: Value) -> Self {
        match values {
            Value::Object(map) => Self::Key(key, map),
            _ => Self::key(key),
        }
    }
}

pub(crate) fn emit_progress(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    stage: &str,
    progress: f64,
    text: ProgressText,
    log_line: Option<String>,
    done: bool,
) {
    emit_text(app, game_id, title, stage, progress, text, log_line, done, false, None);
}

/// How a game's build goes, with the seconds it has left when something tells it.
pub(crate) fn emit_building(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    progress: f64,
    text: ProgressText,
    log_line: Option<String>,
    seconds_left: Option<u64>,
) {
    emit_text(app, game_id, title, "build", progress, text, log_line, false, false, seconds_left);
}

/// The end of an operation that leaves the player something to do, in Mango's own words.
pub(crate) fn emit_warning(app: &AppHandle, game_id: &str, title: &str, text: ProgressText) {
    emit_text(app, game_id, title, "done", 1.0, text, None, true, true, None);
}

#[allow(clippy::too_many_arguments)]
fn emit_text(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    stage: &str,
    progress: f64,
    text: ProgressText,
    log_line: Option<String>,
    done: bool,
    warning: bool,
    seconds_left: Option<u64>,
) {
    // Kept for the report of a failure; an operation that ends needs none
    if let Some(line) = &log_line {
        trail::printed(game_id, line);
    }
    if done {
        trail::ended(game_id);
    }
    let (message, key, values) = match text {
        ProgressText::Key(key, values) => (String::new(), Some(key.to_string()), values),
        ProgressText::Raw(text) => (text, None, serde_json::Map::new()),
    };
    let _ = app.emit(
        "update-progress",
        ProgressEvent {
            game_id: game_id.to_string(),
            title: title.to_string(),
            stage: stage.to_string(),
            progress: progress.clamp(0.0, 1.0),
            message,
            key,
            values,
            log_line,
            done,
            error: None,
            warning,
            seconds_left,
        },
    );
}

/// The end of an operation that failed. A coded error (`CODE|value`) is worded by the interface.
pub(crate) fn emit_failure(app: &AppHandle, game_id: &str, title: &str, error: &str) {
    trail::failed(game_id, title, error);
    let _ = app.emit(
        "update-progress",
        ProgressEvent {
            game_id: game_id.to_string(),
            title: title.to_string(),
            stage: "error".to_string(),
            progress: 1.0,
            message: error.to_string(),
            key: None,
            values: serde_json::Map::new(),
            log_line: None,
            done: true,
            error: Some(error.to_string()),
            warning: false,
            seconds_left: None,
        },
    );
}

fn ensure_game_not_running(app: &AppHandle, game_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let running = state
        .running
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if running.contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    Ok(())
}

/// The game a release just laid in `dir` tells of itself, by its manifest or a known form, as an
/// install, an update, a reinstall or a preparation finds it: nothing for a release without
/// either, whose version and program only the release knows. Mango's marker would pick the
/// program among the files there, the previous release's included.
pub(super) fn release_scan(dir: &Path) -> Option<GameEntry> {
    scan_described_folder(dir)
}

/// Merges a game a release was just laid for into its library entry. `merge_one` keeps the program
/// of an entry added or edited by hand while its file is there, and the one the release `replaced`
/// under another name still is: the old version would go on starting.
fn merge_release(fresh: GameEntry, prev: GameEntry, replaced: bool) -> GameEntry {
    let program = fresh.exe_path.clone();
    let mut merged = merge_one(fresh, Some(prev));
    if replaced {
        merged.exe_path = program;
    }
    merged
}

fn persist_merged_game(
    app: &AppHandle,
    fresh: GameEntry,
    fallback_prev: &GameEntry,
    fallback_version: Option<&str>,
    installed_release: Option<(&str, Option<&str>)>,
    replaced: bool,
) -> Result<GameEntry, String> {
    let state = app.state::<AppState>();
    let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
    let slot_idx = lib.iter().position(|g| g.id == fallback_prev.id);
    let prev = slot_idx
        .map(|i| lib[i].clone())
        .unwrap_or_else(|| fallback_prev.clone());

    let mut merged = merge_release(fresh, prev, replaced);
    merged.id = fallback_prev.id.clone();
    if merged.installed_version.is_none() {
        if let Some(v) = fallback_version {
            merged.installed_version = Some(v.to_string());
        }
    }
    if let Some((tag, at)) = installed_release {
        merged.installed_release_tag = Some(tag.to_string());
        merged.installed_release_at = at
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    }
    refresh_presence(&mut merged);

    if let Some(i) = slot_idx {
        lib[i] = merged.clone();
    } else {
        lib.push(merged.clone());
    }
    save_library(&lib)?;
    Ok(merged)
}
