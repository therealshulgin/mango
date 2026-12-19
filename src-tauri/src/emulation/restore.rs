//! What one session of a Switch game changes for itself (its mods turned off, docked or not, Lichii's frame generation off beside DLSS 5), put back after the game, even after a crash.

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
    /// The emulator's program: while it runs, the settings are its own, and it writes them back as it closes
    #[serde(default)]
    pub exe: Option<std::path::PathBuf>,
    /// Lichii's `Renderer/frame_gen` as the player's settings give it, off for a game with DLSS 5
    #[serde(default)]
    pub previous_frame_gen: Option<String>,
}

/// The one journal of the builds before, for every emulator: still read, never written.
pub(crate) fn pending_switch_restore_path() -> std::path::PathBuf {
    crate::config::app_data_dir().join("pending-switch-addons-restore.json")
}

/// The journal of the session played with the settings `ini_path`: one per emulator, so that a game of one
/// never puts back, nor takes away, what a game of the other left to put back.
pub(crate) fn journal_for(ini_path: &Path) -> std::path::PathBuf {
    let key = ini_path.to_string_lossy().replace('\\', "/").to_lowercase();
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    crate::config::app_data_dir().join(format!("pending-switch-restore-{hash:016x}.json"))
}

/// Whether the program `exe` runs now.
#[cfg(windows)]
fn runs_now(exe: &Path) -> bool {
    let plain = |path: &str| path.replace('/', "\\").to_lowercase();
    let wanted = plain(&exe.to_string_lossy());
    let Some(name) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return false;
    };
    some_program_is(|file| file.to_lowercase() == name, |path| plain(path) == wanted)
}

/// Whether a program of the folder `dir`, or of one below, runs now.
#[cfg(windows)]
pub(crate) fn runs_from(dir: &Path) -> bool {
    let plain = |path: &str| path.replace('/', "\\").to_lowercase();
    let mut within = plain(&crate::enhancements::dlss5::strip_windows_verbatim(dir));
    if !within.ends_with('\\') {
        within.push('\\');
    }
    some_program_is(|_| true, |path| plain(path).starts_with(&within))
}

#[cfg(not(windows))]
pub(crate) fn runs_from(_dir: &Path) -> bool {
    false
}

/// Looks at the programs running: their file's name first, then, for those it suits, their whole path.
#[cfg(windows)]
fn some_program_is(named: impl Fn(&str) -> bool, at: impl Fn(&str) -> bool) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut found = false;
    // SAFETY: a snapshot closed below, entries whose size is set as asked, handles closed after use, and a
    // buffer given with its length
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more && !found {
            let file = String::from_utf16_lossy(entry.szExeFile.split(|&c| c == 0).next().unwrap_or(&[]));
            if named(&file) {
                let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut path = [0u16; 2048];
                    let mut len = path.len() as u32;
                    if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len) != 0 {
                        found = at(&String::from_utf16_lossy(&path[..len as usize]));
                    }
                    CloseHandle(process);
                }
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

/// Whether the program `exe` runs now: an AppImage counts by its own file, which its runtime runs.
#[cfg(not(windows))]
fn runs_now(exe: &Path) -> bool {
    let wanted = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .any(|e| std::fs::read_link(e.path().join("exe")).is_ok_and(|program| program == wanted))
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
    if let Some(frame_gen) = restore.previous_frame_gen.as_deref().filter(|v| matches!(*v, "true" | "false")) {
        ini.set_global("Renderer", "frame_gen", frame_gen);
    }
    write_atomic(&restore.ini_path, ini.render().as_bytes())
}

/// Replays and deletes any pending Switch session restore journal left behind by an abrupt crash. One whose
/// emulator still runs (Mango ended before it) waits: put back now, the emulator would write its own settings
/// over it as it closes, and the mods would stay off.
pub fn replay_pending_switch_restore_at(journal_path: &Path) {
    let Ok(bytes) = std::fs::read(journal_path) else {
        return;
    };
    match serde_json::from_slice::<SwitchSessionRestore>(&bytes) {
        Ok(restore) if restore.exe.as_deref().is_some_and(runs_now) => {}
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

/// Every journal left: that of the builds before, and one per emulator.
pub fn replay_pending_switch_restore() {
    replay_pending_switch_restore_at(&pending_switch_restore_path());
    let Ok(entries) = std::fs::read_dir(crate::config::app_data_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("pending-switch-restore-") && name.ends_with(".json") {
            replay_pending_switch_restore_at(&entry.path());
        }
    }
}

/// Lichii's frame generation, cut for a game DLSS 5 was about to run in, given back before it starts: DLSS 5 does not run
/// after all (G-8). What is left to put back after the game, if anything.
pub(super) fn give_back_frame_gen(restore: Option<SwitchSessionRestore>) -> Option<SwitchSessionRestore> {
    let mut restore = restore?;
    if restore.previous_frame_gen.is_none() {
        return Some(restore);
    }
    let alone = SwitchSessionRestore { title_id: None, previous_disabled: None, previous_docked: None, ..restore.clone() };
    if apply_switch_restore(&alone).is_err() {
        return Some(restore);
    }
    restore.previous_frame_gen = None;
    let journal = journal_for(&restore.ini_path);
    if restore.previous_disabled.is_none() && restore.previous_docked.is_none() {
        let _ = std::fs::remove_file(journal);
        return None;
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&restore) {
        let _ = write_atomic(&journal, &bytes);
    }
    Some(restore)
}

/// Restores a Switch session snapshot under `ENGINE_LOCK` on a blocking thread and clears the journal.
pub async fn restore_switch_session(restore: SwitchSessionRestore) {
    let _engine = ENGINE_LOCK.lock().await;
    let journal = journal_for(&restore.ini_path);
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

