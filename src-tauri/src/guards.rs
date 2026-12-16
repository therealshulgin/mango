//! What the commands share: one operation at a time per game, and the checks that keep every
//! path the interface sends inside the folders Mango manages.

use crate::config;
use crate::launcher::AppState;
use crate::models::GameEntry;
use crate::scanner::{path_key, path_within};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use tauri::{AppHandle, Manager};

pub(crate) const NETWORK_CONCURRENCY: usize = 4;

/// True when Windows refuses a file or a folder because a program has it open.
pub(crate) fn held_open(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32 | 33)) // access denied, sharing or lock violation
}

/// Retries a rename or a delete that Windows blocks for a moment, when an antivirus, the indexer or
/// a backup has just opened a freshly extracted file. Without it, an antivirus reading the files
/// made a whole extraction fail, and each attempt start over.
pub(crate) fn retrying(mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match op() {
            Err(e) if held_open(&e) && tries < 5 => tries += 1,
            done => return done,
        }
        std::thread::sleep(std::time::Duration::from_millis(150 * tries));
    }
}

/// True for a name Windows keeps for a device of its own (`NUL`, `com1.txt`): no file can have it.
pub(crate) fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim().to_ascii_uppercase();
    let numbered = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
}

pub(crate) static BUSY_GAMES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

pub(crate) fn busy_set() -> &'static Mutex<HashSet<String>> {
    BUSY_GAMES.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) struct GameOpGuard {
    key: String,
}

impl Drop for GameOpGuard {
    fn drop(&mut self) {
        lock_recover(busy_set()).remove(&self.key);
    }
}

pub(crate) fn acquire_game_op(key: &str) -> Result<GameOpGuard, String> {
    let mut set = lock_recover(busy_set());
    if !set.insert(key.to_string()) {
        return Err("GAME_BUSY".into());
    }
    Ok(GameOpGuard {
        key: key.to_string(),
    })
}

pub(crate) fn ensure_not_running_and_lock_op(state: &AppState, game_id: &str) -> Result<GameOpGuard, String> {
    if lock_recover(&state.running).contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    let guard = acquire_game_op(game_id)?;
    // Re-check after reserving the op slot to close any race with `launch_game`
    if lock_recover(&state.running).contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    Ok(guard)
}

/// Resolves `path` via OS `canonicalize` on its deepest existing ancestor, rejecting `..` in
/// any non-existent trailing segments so confinement checks remain symlink- and traversal-safe.
pub(crate) fn resolve_canonical_or_missing(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    let mut cur = path;
    let mut missing: Vec<OsString> = Vec::new();
    while !cur.exists() {
        // A link that leads to nothing yet: nobody knows where what is written there would go
        if cur.is_symlink() {
            return None;
        }
        let name = cur.file_name()?;
        missing.push(name.to_os_string());
        cur = cur.parent()?;
    }
    let mut resolved = std::fs::canonicalize(cur).ok()?;
    for seg in missing.into_iter().rev() {
        resolved.push(seg);
    }
    Some(resolved)
}

/// Whether `candidate` is `root` or lies in it, whatever the case on Windows.
pub(crate) fn path_starts_with_ci(candidate: &Path, root: &Path) -> bool {
    if cfg!(not(windows)) {
        return candidate.starts_with(root);
    }
    let mut cand_it = candidate.components();
    for root_comp in root.components() {
        let Some(cand_comp) = cand_it.next() else {
            return false;
        };
        if !cand_comp
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&root_comp.as_os_str().to_string_lossy())
        {
            return false;
        }
    }
    true
}

pub(crate) fn path_equals_ci(a: &Path, b: &Path) -> bool {
    path_starts_with_ci(a, b) && path_starts_with_ci(b, a)
}

/// Registers Mango's artwork/icon cache directories and each game's active cover/icon file
/// in Tauri's runtime `asset://` scope (handles both `%APPDATA%` and portable `data/` mode).
pub(crate) fn sync_asset_scope(app: &AppHandle, games: &[GameEntry]) {
    let scope = app.asset_protocol_scope();
    let _ = scope.allow_directory(config::artwork_dir(), true);
    let _ = scope.allow_directory(config::icons_dir(), true);
    for g in games {
        for maybe in [&g.cover_path, &g.icon_path] {
            if let Some(p) = maybe {
                let path = Path::new(p);
                if path.is_file() {
                    let _ = scope.allow_file(path);
                }
            }
        }
    }
}

pub(crate) fn ensure_registered_ini_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let target = resolve_canonical_or_missing(Path::new(raw_path)).ok_or("PATH_NOT_ALLOWED")?;
    let lib = lock_recover(&state.library);
    let allowed = lib.iter().any(|g| {
        g.ini_path
            .as_deref()
            .and_then(|ini| resolve_canonical_or_missing(Path::new(ini)))
            .map(|reg| path_equals_ci(&target, &reg))
            .unwrap_or(false)
    });
    // A settings file itself, wherever a link in its place leads
    if allowed && crate::ini_editor::is_ini_like(&target) {
        Ok(target)
    } else {
        Err("PATH_NOT_ALLOWED".into())
    }
}

pub(crate) fn ensure_allowed_folder_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let raw = Path::new(raw_path);
    let mut roots: Vec<PathBuf> = vec![config::app_data_dir()];
    if let Some(local) = dirs::data_local_dir() {
        roots.push(local.join("RecompLauncher"));
    }
    let cfg_snapshot = {
        let cfg = lock_recover(&state.config);
        if !cfg.default_install_dir.trim().is_empty() {
            roots.push(PathBuf::from(&cfg.default_install_dir));
        }
        for d in &cfg.scan_dirs {
            if !d.trim().is_empty() {
                roots.push(PathBuf::from(d));
            }
        }
        for d in &cfg.dump_dirs {
            if !d.trim().is_empty() {
                roots.push(PathBuf::from(d));
            }
        }
        cfg.clone()
    };
    {
        let lib = lock_recover(&state.library);
        for g in lib.iter() {
            roots.push(PathBuf::from(&g.install_dir));
            roots.push(PathBuf::from(&g.data_dir));
            for opt in [&g.saves_dir, &g.mods_dir, &g.logs_dir] {
                if let Some(p) = opt {
                    if !p.trim().is_empty() {
                        roots.push(PathBuf::from(p));
                    }
                }
            }
        }
        roots.extend(crate::screenshots::screenshot_dirs(&cfg_snapshot, &lib));
    }

    // By its name first: to look at a folder of another PC, Windows signs in there
    roots.retain(|root| path_within(raw, root) || path_key(raw) == path_key(root));
    if roots.is_empty() || raw.exists() && !raw.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let target = resolve_canonical_or_missing(raw).ok_or("PATH_NOT_ALLOWED")?;
    let allowed = roots
        .iter()
        .filter_map(|r| resolve_canonical_or_missing(r))
        .any(|canon_root| path_starts_with_ci(&target, &canon_root));

    if allowed {
        Ok(target)
    } else {
        Err("PATH_NOT_ALLOWED".into())
    }
}

pub(crate) fn ensure_allowed_image_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let raw = Path::new(raw_path);
    let mut folders = vec![config::artwork_dir(), config::icons_dir()];
    folders.retain(|dir| path_within(raw, dir));
    let mut registered = false;
    // By its name first, as the library writes it: the disk is read for what is allowed alone, and
    // never with the library held. Two thousand games took seconds, and everything waited
    if folders.is_empty() {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let key = path_key(raw);
        let is_it = |image: &String| image == raw_path || path_key(Path::new(image)) == key;
        registered = lib.iter().flat_map(|g| [&g.cover_path, &g.icon_path]).flatten().any(is_it);
        let dirs = lib.iter().flat_map(|g| [&g.install_dir, &g.data_dir]).map(Path::new);
        folders.extend(dirs.filter(|dir| path_within(raw, dir)).map(Path::to_path_buf));
        let shot_dirs = crate::screenshots::screenshot_dirs(&cfg, &lib);
        folders.extend(shot_dirs.into_iter().filter(|dir| path_within(raw, dir)));
    }
    if !registered && folders.is_empty() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if !raw.is_file() {
        return Err("FILE_NOT_FOUND".into());
    }
    let target = std::fs::canonicalize(raw).map_err(|_| "PATH_NOT_ALLOWED".to_string())?;
    let real = |dir: &PathBuf| std::fs::canonicalize(dir).ok();
    if registered || folders.iter().filter_map(real).any(|dir| path_starts_with_ci(&target, &dir)) {
        Ok(target)
    } else {
        Err("PATH_NOT_ALLOWED".into())
    }
}

/// A program of the game's own folders, which the player may pick to start it.
pub(crate) fn is_allowed_game_executable(exe: &Path, install_dir: &str, data_dir: &str) -> bool {
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    // On Linux a program has any name: what it holds tells
    if !exe.is_file() || !crate::system::starts(&name) || cfg!(not(windows)) && !crate::system::is_program(exe) {
        return false;
    }
    let Ok(canon_exe) = std::fs::canonicalize(exe) else {
        return false;
    };
    [install_dir, data_dir]
        .iter()
        .filter(|d| !d.trim().is_empty())
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|root| path_starts_with_ci(&canon_exe, &root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_kit::{exe, PROGRAM};

    #[test]
    fn the_names_windows_keeps_are_told_from_the_others() {
        for name in ["CON", "nul.txt", "Com1", "lpt9.tar.gz", "CONOUT$", "aux .zip"] {
            assert!(is_device_name(name), "{name}");
        }
        for name in ["Conker", "com10", "COM", "lpt", "Nul Games", "game.con", "COMÉ"] {
            assert!(!is_device_name(name), "{name}");
        }
    }

    #[test]
    fn only_the_images_of_the_library_s_games_are_shown() {
        let root = std::env::temp_dir().join(format!("mango-images-{}", uuid::Uuid::new_v4()));
        let game = root.join("Game");
        std::fs::create_dir_all(game.join("art")).unwrap();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let image = |path: PathBuf| {
            std::fs::write(&path, b"an image").unwrap();
            text(path)
        };
        let (icon, inside) = (image(game.join("icon.png")), image(game.join("art").join("box.png")));
        let (cover, other) = (image(root.join("cover.png")), image(root.join("other.png")));
        let entry = serde_json::json!({
            "id": "game", "name": "Game", "platform": "Switch", "adapter": "manual", "install_dir": text(game.clone()),
            "data_dir": "", "exe_path": "", "launch_args": [], "launch_env": {}, "accent_color": "#FF6B4A",
            "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": true, "hidden": false,
            "cover_path": cover, "icon_path": icon,
        });
        let state = AppState {
            config: Mutex::new(config::default_config()),
            library: Mutex::new(vec![serde_json::from_value(entry).unwrap()]),
            running: Default::default(),
        };
        let shown = |path: &str| ensure_allowed_image_path(&state, path).is_ok();
        assert!(shown(&cover) && shown(&icon) && shown(&inside));
        assert!(shown(&text(root.join("Game").join("..").join("cover.png"))), "the same one, written another way");
        assert!(!shown(&other) && !shown(&text(game.join("..").join("other.png"))) && !shown(&text(root.join("gone.png"))));

        let opened = |path: &Path| ensure_allowed_folder_path(&state, &path.to_string_lossy()).is_ok();
        assert!(opened(&game) && opened(&game.join("art")) && opened(&game.join("not there yet")));
        assert!(!opened(&root) && !opened(&game.join("..")) && !opened(&game.join("icon.png")));
        // Nothing is asked of another PC: it would be signed in to, and takes seconds to fail
        #[cfg(windows)]
        {
            let from = std::time::Instant::now();
            for path in [r"\\203.0.113.1\share\box.png", r"\\?\UNC\203.0.113.1\share\box.png", "//203.0.113.1/share/box.png"] {
                assert!(!shown(path) && !opened(Path::new(path)));
            }
            assert!(from.elapsed() < std::time::Duration::from_millis(500));
        }
        // A link that leads to nothing yet is no folder of the game's
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(root.join("elsewhere"), game.join("later")).unwrap();
            assert!(!opened(&game.join("later")) && resolve_canonical_or_missing(&game.join("later/a")).is_none());
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_game_s_program_is_picked_in_its_own_folder() {
        let root = std::env::temp_dir().join(format!("mango-guards-{}", uuid::Uuid::new_v4()));
        let game = root.join("Game");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        for path in [game.join("bin").join(exe("game")), root.join(exe("other"))] {
            std::fs::write(path, PROGRAM).unwrap();
        }
        std::fs::write(game.join("readme.txt"), b"read me").unwrap();
        let allowed = |path: &Path| is_allowed_game_executable(path, &game.to_string_lossy(), "");
        assert!(allowed(&game.join("bin").join(exe("game"))));
        assert!(!allowed(&game.join("readme.txt")), "no program");
        assert!(!allowed(&game.join(exe("gone"))), "not there");
        assert!(!allowed(&root.join(exe("other"))), "another folder's");
        assert!(!allowed(&game.join("..").join(exe("other"))), "another folder's, by a way round");
        #[cfg(not(windows))]
        {
            std::fs::write(game.join("play.sh"), b"#!/bin/sh\n").unwrap();
            std::fs::write(game.join("setup.exe"), b"MZ").unwrap();
            assert!(allowed(&game.join("play.sh")) && !allowed(&game.join("setup.exe")));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
