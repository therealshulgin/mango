//! What one session of a Switch game changes for itself (its mods turned off, docked or not), put back after the game, even after a crash.

use super::*;

/// Crash-safe snapshot of temporary Switch session mutations (`disable_mods` and/or one-shot
/// `switch_docked` override) persisted to disk before modifying `qt-config.ini` so a crash or
/// sudden power loss never leaves mods disabled or docked mode altered permanently.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SwitchSessionRestore {
    pub ini_path: std::path::PathBuf,
    pub title_id: Option<u64>,
    pub previous_disabled: Option<Vec<String>>,
    pub previous_docked: Option<String>,
}

pub(crate) fn pending_switch_restore_path() -> std::path::PathBuf {
    crate::config::app_data_dir().join("pending-switch-addons-restore.json")
}

/// `use_docked_mode` as Eden and Lichii read it: a `ConsoleMode` number, 1 docked, 0 handheld.
/// They read "true" or "false" with `std::stoll`, which fails, and fall back to docked.
pub(super) fn docked_mode_value(docked: bool) -> &'static str {
    if docked { "1" } else { "0" }
}

/// Applies `restore` back onto its `qt-config.ini` using safe read-modify-write (`load_for_write`).
pub fn apply_switch_restore(restore: &SwitchSessionRestore) -> Result<(), String> {
    let mut ini = switch_ini::QtIni::load_for_write(&restore.ini_path)?;
    if let (Some(tid), Some(prev)) = (restore.title_id, &restore.previous_disabled) {
        switch_ini::set_disabled_addons_for_title(&mut ini, tid, prev.clone());
    }
    if let Some(docked) = &restore.previous_docked {
        // A journal written by an earlier 0.8.1 build holds "true" or "false"
        let docked = match docked.as_str() {
            "true" => docked_mode_value(true),
            "false" => docked_mode_value(false),
            number => number,
        };
        ini.set_global("System", "use_docked_mode", docked);
    }
    write_atomic(&restore.ini_path, ini.render().as_bytes())
}

/// Replays and deletes any pending Switch session restore journal left behind by an abrupt crash.
pub fn replay_pending_switch_restore_at(journal_path: &Path) {
    let Ok(bytes) = std::fs::read(journal_path) else {
        return;
    };
    match serde_json::from_slice::<SwitchSessionRestore>(&bytes) {
        Ok(restore) => {
            if apply_switch_restore(&restore).is_ok() {
                let _ = std::fs::remove_file(journal_path);
            }
        }
        Err(_) => {
            let _ = std::fs::remove_file(journal_path);
        }
    }
}

pub fn replay_pending_switch_restore() {
    replay_pending_switch_restore_at(&pending_switch_restore_path());
}

/// Restores a Switch session snapshot under `ENGINE_LOCK` on a blocking thread and clears the journal.
pub async fn restore_switch_session(restore: SwitchSessionRestore) {
    let _engine = ENGINE_LOCK.lock().await;
    let journal = pending_switch_restore_path();
    let _ = tokio::task::spawn_blocking(move || {
        if apply_switch_restore(&restore).is_ok() {
            let _ = std::fs::remove_file(&journal);
        }
    })
    .await;
}

/// Temporarily adds every active mod folder name under `<user>/load/<GAME_CODE_UPPER>` (+ `"SDMC"`)
/// to `[DisabledAddOns]` for a single "launch without mods" session, returning `(tid, prev_list)`.
pub(super) fn apply_session_disable_switch_mods(
    ini: &mut switch_ini::QtIni,
    user: &Path,
    game_code: &str,
) -> Result<(u64, Vec<String>), String> {
    let code_upper = game_code.trim().to_ascii_uppercase();
    let tid = u64::from_str_radix(&code_upper, 16)
        .ok()
        .filter(|&n| n != 0)
        .ok_or_else(|| "INVALID_REQUEST".to_string())?;
    let prev = switch_ini::get_disabled_addons(ini, tid);
    let mut next = prev.clone();
    let mods_root = user.join("load").join(&code_upper);
    if let Ok(entries) = std::fs::read_dir(&mods_root) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.is_empty() && !name.starts_with('.') && !next.iter().any(|s| s == &name) {
                next.push(name);
            }
        }
    }
    if !next.iter().any(|s| s == "SDMC") {
        next.push("SDMC".into());
    }
    switch_ini::set_disabled_addons_for_title(ini, tid, next);
    Ok((tid, prev))
}

pub(super) fn persist_switch_restore_journal(
    journal_path: &Path,
    restore: &SwitchSessionRestore,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(restore).map_err(|e| e.to_string())?;
    write_atomic(journal_path, &bytes)
}

