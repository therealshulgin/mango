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
pub(crate) fn retrying<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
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

/// Returns a shared operation lock key for emulated games that share an emulator engine/NAND.
pub(crate) fn engine_op_key(game: &GameEntry) -> Option<String> {
    if game.adapter != crate::models::AdapterKind::Emulated {
        return None;
    }
    let engine = match game.platform.as_str() {
        "Switch 2" => "lichii",
        "Switch" => "eden",
        "Wii U" => "cemu",
        "Wii" | "GameCube" => "dolphin",
        "N64" => "gopher64",
        "SNES" | "NES" => "ares",
        _ => return None,
    };
    Some(format!("__engine__:{engine}"))
}

/// Acquires `BUSY_GAMES` on `game_id` AND (for emulated games) on the shared emulator engine key,
/// rejecting the operation with `GAME_RUNNING` if this game or any other game using the same
/// emulated engine is currently running.
pub(crate) fn ensure_game_and_engine_idle(
    state: &AppState,
    game_id: &str,
) -> Result<(GameEntry, Vec<GameOpGuard>), String> {
    let (game, sibling_ids) = {
        let lib = lock_recover(&state.library);
        let game = lib
            .iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?;
        let eng_key = engine_op_key(&game);
        let siblings: Vec<String> = match &eng_key {
            Some(ek) => lib
                .iter()
                .filter(|g| engine_op_key(g).as_deref() == Some(ek.as_str()))
                .map(|g| g.id.clone())
                .collect(),
            None => vec![game.id.clone()],
        };
        (game, siblings)
    };

    let check_running = || -> Result<(), String> {
        let running = lock_recover(&state.running);
        if sibling_ids.iter().any(|id| running.contains_key(id)) {
            return Err("GAME_RUNNING".into());
        }
        Ok(())
    };

    check_running()?;
    let mut guards = Vec::with_capacity(2);
    if let Some(ek) = engine_op_key(&game) {
        guards.push(acquire_game_op(&ek)?);
    }
    guards.push(acquire_game_op(game_id)?);
    check_running()?;
    Ok((game, guards))
}

/// True when `target` is NOT a symlink/reparse point and its canonical path on disk lies strictly
/// inside `root`'s canonical path on disk.
pub(crate) fn stays_in_root_on_disk(target: &Path, root: &Path) -> bool {
    if std::fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink()) {
        return false;
    }
    let Ok(canon_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let Ok(canon_target) = std::fs::canonicalize(target) else {
        return false;
    };
    path_starts_with_ci(&canon_target, &canon_root)
}

/// Allowlist/blocklist filter for environment variable keys originating from scanned game manifests
/// (`start.env` / `prepare.env`). Rejects loader, interpreter, shell, Proton, .NET, and Mango
/// control variables so a manifest cannot hijack Proton Python or elevated PowerShell runners.
pub(crate) fn is_safe_game_env_key(key: &str) -> bool {
    if key.is_empty() || key.len() > 64 {
        return false;
    }
    if !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return false;
    }
    let low = key.to_ascii_lowercase();
    const EXACT_BLOCK: &[&str] = &[
        "path",
        "pathext",
        "comspec",
        "systemroot",
        "windir",
        "psmodulepath",
        "steamappid",
        "steamgameid",
        "home",
        "userprofile",
        "appdata",
        "localappdata",
        "temp",
        "tmp",
        "tmpdir",
        "appdir",
        "ifs",
        "env",
        "bash_env",
        "shell",
        "winedlloverrides",
        "wineloader",
        "wineprefix",
        "winearch",
        "vk_layer_path",
        "vk_add_layer_path",
        "vk_instance_layers",
    ];
    if EXACT_BLOCK.contains(&low.as_str()) {
        return false;
    }
    const PREFIX_BLOCK: &[&str] = &[
        "ld_",
        "dyld_",
        "python",
        "steam_compat_",
        "cor_",
        "coreclr_",
        "dotnet_",
        "appimage",
        "xdg_",
        "mango_",
        "vk_layer_",
        "vk_add_",
        "vk_implicit_",
        "vk_instance_",
        "vk_loader_",
        "vk_icd_",
        "vk_driver_",
        "disable_vk_layer_",
    ];
    !PREFIX_BLOCK.iter().any(|p| low.starts_with(p))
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

/// True when an image file is not a symlink and resides on disk inside Mango's artwork/icons cache
/// or inside the owning game's `install_dir` / `data_dir`.
pub(crate) fn is_confined_game_image(path: &Path, install_dir: &str, data_dir: &str) -> bool {
    if !path.is_file() {
        return false;
    }
    let roots = [
        config::artwork_dir(),
        config::icons_dir(),
        PathBuf::from(install_dir),
        PathBuf::from(data_dir),
    ];
    roots
        .iter()
        .filter(|r| !r.as_os_str().is_empty() && r.is_dir())
        .any(|r| stays_in_root_on_disk(path, r))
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
                if is_confined_game_image(path, &g.install_dir, &g.data_dir) {
                    let _ = scope.allow_file(path);
                }
            }
        }
    }
}

pub(crate) fn ensure_registered_ini_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let target = resolve_canonical_or_missing(Path::new(raw_path)).ok_or("PATH_NOT_ALLOWED")?;
    let lib = lock_recover(&state.library);
    let is_it = |file: &str| resolve_canonical_or_missing(Path::new(file)).is_some_and(|known| path_equals_ci(&target, &known));
    let allowed = lib.iter().any(|g| {
        let others = g.settings_schema.iter().filter_map(|def| def.file.as_deref());
        g.ini_path.as_deref().into_iter().chain(others).any(is_it)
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
    let lib_snapshot = {
        let lib = lock_recover(&state.library);
        for g in lib.iter() {
            if !g.install_dir.trim().is_empty() {
                roots.push(PathBuf::from(&g.install_dir));
            }
            if !g.data_dir.trim().is_empty() {
                roots.push(PathBuf::from(&g.data_dir));
            }
            for opt in [&g.saves_dir, &g.mods_dir, &g.logs_dir] {
                if let Some(p) = opt {
                    if !p.trim().is_empty() {
                        roots.push(PathBuf::from(p));
                    }
                }
            }
        }
        lib.clone()
    };

    // By its name first: check cheap roots before probing disk-backed fallback directories
    roots.retain(|root| path_within(raw, root) || path_key(raw) == path_key(root));

    if roots.is_empty() {
        let mut fallback: Vec<PathBuf> =
            crate::screenshots::screenshot_dirs(&cfg_snapshot, &lib_snapshot);
        if cfg_snapshot.emulates("Wii U")
            || lib_snapshot.iter().any(|g| g.platform == "Wii U")
        {
            let (_, cemu_data) = crate::emulation::cemu_dirs();
            if !cemu_data.as_os_str().is_empty()
                && !std::fs::symlink_metadata(&cemu_data).is_ok_and(|m| m.file_type().is_symlink())
            {
                let packs_dir = cemu_data.join("graphicPacks");
                if !std::fs::symlink_metadata(&packs_dir).is_ok_and(|m| m.file_type().is_symlink()) {
                    fallback.push(packs_dir);
                }
            }
        }
        for g in &lib_snapshot {
            for target in crate::emulation::cache::shader_cache_targets(g) {
                let Ok(meta) = std::fs::symlink_metadata(&target) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    fallback.push(target);
                } else if let Some(parent) = target.parent() {
                    if let Ok(pm) = std::fs::symlink_metadata(parent) {
                        if !pm.file_type().is_symlink() && pm.is_dir() {
                            fallback.push(parent.to_path_buf());
                        }
                    }
                }
            }
        }
        fallback.retain(|root| path_within(raw, root) || path_key(raw) == path_key(root));
        roots = fallback;
    }

    if roots.is_empty() || raw.exists() && !raw.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let target = resolve_canonical_or_missing(raw).ok_or("PATH_NOT_ALLOWED")?;
    let allowed = roots
        .iter()
        .filter(|r| !std::fs::symlink_metadata(r).is_ok_and(|m| m.file_type().is_symlink()))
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
    // By its name first, as the library writes it: the disk is read for what is allowed alone, and
    // never with the library held. Two thousand games took seconds, and everything waited
    let mut deferred_shot_scan: Option<(crate::models::MangoConfig, Vec<GameEntry>)> = None;
    if folders.is_empty() {
        let cfg = lock_recover(&state.config).clone();
        let lib = lock_recover(&state.library);
        let dirs = lib.iter().flat_map(|g| [&g.install_dir, &g.data_dir]).map(Path::new);
        folders.extend(dirs.filter(|dir| path_within(raw, dir)).map(Path::to_path_buf));
        if folders.is_empty() {
            // Only probe screenshot roots after dropping `state.library`
            deferred_shot_scan = Some((cfg, lib.clone()));
        }
    }
    if let Some((cfg, lib)) = deferred_shot_scan {
        let shot_dirs = crate::screenshots::screenshot_dirs(&cfg, &lib);
        folders.extend(shot_dirs.into_iter().filter(|dir| path_within(raw, dir)));
    }
    if folders.is_empty() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if !raw.is_file() {
        return Err("FILE_NOT_FOUND".into());
    }
    if std::fs::symlink_metadata(raw).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let target = std::fs::canonicalize(raw).map_err(|_| "PATH_NOT_ALLOWED".to_string())?;
    let real = |dir: &PathBuf| std::fs::canonicalize(dir).ok();
    if folders.iter().filter_map(real).any(|dir| path_starts_with_ci(&target, &dir)) {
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
        let data = root.join("Data");
        std::fs::create_dir_all(game.join("art")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let image = |path: PathBuf| {
            std::fs::write(&path, b"an image").unwrap();
            text(path)
        };
        let (icon, inside) = (image(game.join("icon.png")), image(game.join("art").join("box.png")));
        let (cover, other) = (image(data.join("cover.png")), image(root.join("other.png")));
        let entry = serde_json::json!({
            "id": "game", "name": "Game", "platform": "Switch", "adapter": "manual", "install_dir": text(game.clone()),
            "data_dir": text(data.clone()), "exe_path": "", "launch_args": [], "launch_env": {}, "accent_color": "#FF6B4A",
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
        // Through a folder that is there: Linux, unlike Windows, does not pass a missing one
        std::fs::create_dir_all(data.join("sub")).unwrap();
        assert!(shown(&text(data.join("sub").join("..").join("cover.png"))), "the same one, written another way");
        assert!(!shown(&other) && !shown(&text(game.join("..").join("other.png"))) && !shown(&text(root.join("gone.png"))));

        // RED-FS-08: Even if a library entry registers an out-of-tree cover_path, it must be refused
        let rogue_entry = serde_json::json!({
            "id": "rogue", "name": "Rogue", "platform": "Switch", "adapter": "manual", "install_dir": text(game.clone()),
            "data_dir": "", "exe_path": "", "launch_args": [], "launch_env": {}, "accent_color": "#FF6B4A",
            "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": true, "hidden": false,
            "cover_path": other,
        });
        let rogue_state = AppState {
            config: Mutex::new(config::default_config()),
            library: Mutex::new(vec![serde_json::from_value(rogue_entry).unwrap()]),
            running: Default::default(),
        };
        assert!(!ensure_allowed_image_path(&rogue_state, &other).is_ok());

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

    #[test]
    fn unsafe_game_env_keys_are_blocked() {
        // BLUE-BE-05: Manifest start.env / prepare.env must never set loader/runtime hijacks
        for blocked in [
            "ld_preload",
            "ld_library_path",
            "pythonpath",
            "steam_compat_data_path",
            "steam_compat_client_install_path",
            "cor_profiler_path",
            "coreclr_profiler",
            "dotnet_startup_hooks",
            "path",
            "comspec",
            "winedlloverrides",
            "vk_layer_path",
            "mango_config_dir",
            "appimage",
            "dyld_insert_libraries",
            "bash_env",
            "bad=key",
            "",
        ] {
            let upper = blocked.to_ascii_uppercase();
            assert!(!is_safe_game_env_key(blocked), "expected {blocked:?} to be blocked");
            assert!(!is_safe_game_env_key(&upper), "expected {upper:?} to be blocked");
        }
        for allowed in [
            "sdl_videodriver",
            "dxvk_hud",
            "mesa_gl_version_override",
            "radv_perftest",
            "game_language",
        ] {
            let upper = allowed.to_ascii_uppercase();
            assert!(is_safe_game_env_key(&upper), "expected {upper:?} to be allowed");
        }
    }

    #[test]
    fn shader_cache_symlink_cannot_escape_allowed_folder_roots() {
        let root = std::env::temp_dir().join(format!("mango-guard-sc-{}", uuid::Uuid::new_v4()));
        let game_data = root.join("lichii-user");
        let outside = root.join("outside-secret");
        std::fs::create_dir_all(game_data.join("shader")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let game = GameEntry {
            id: "sw2-test".into(),
            name: "Test".into(),
            platform: "Switch 2".into(),
            adapter: crate::models::AdapterKind::Emulated,
            install_dir: root.join("dumps").to_string_lossy().into_owned(),
            data_dir: game_data.to_string_lossy().into_owned(),
            exe_path: String::new(),
            launch_args: Vec::new(),
            launch_env: std::collections::HashMap::new(),
            repo: None,
            installed_version: None,
            installed_release_tag: None,
            installed_release_at: None,
            game_version: None,
            ini_path: None,
            saves_dir: None,
            extra_saves_paths: Vec::new(),
            mods_dir: None,
            logs_dir: None,
            cover_path: None,
            icon_path: None,
            accent_color: "#FF6B4A".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: std::collections::HashMap::new(),
            needs_prepare: false,
            prepared_version: None,
            prepare_choice: None,
            last_disc: None,
            manual: false,
            hidden: false,
            favorite: false,
            completion_status: None,
            use_global_graphics: true,
            offline: false,
            missing_files: false,
            rom: Some(crate::models::RomRef {
                path: root.join("dumps/test.nsp").to_string_lossy().into_owned(),
                game_code: "040074A01BF12000".into(),
                sha256: None,
                size: 0,
                modified: 0,
                discs: Vec::new(),
                updates: Vec::new(),
                dlcs: Vec::new(),
                patch_version: None,
            }),
            emulator_overrides: None,
            former_ids: Vec::new(),
        };

        // Empty data_dir must never resolve relative "shader/" against process CWD
        let empty_data_game = GameEntry {
            data_dir: String::new(),
            ..game.clone()
        };
        assert!(crate::emulation::cache::shader_cache_targets(&empty_data_game).is_empty());

        // A symlink placed at the shader cache slot pointing outside must be rejected
        let link_slot = game_data.join("shader").join("040074a01bf12000");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&outside, &link_slot).is_ok();
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&outside, &link_slot).is_ok();
        if linked {
            assert!(
                crate::emulation::cache::shader_cache_targets(&game).is_empty(),
                "symlinked shader cache target must not be reported"
            );
            assert!(!stays_in_root_on_disk(&link_slot, &game_data));
        }

        let state = AppState {
            config: Mutex::new(config::default_config()),
            library: Mutex::new(vec![game]),
            running: std::sync::Arc::new(Mutex::new(std::collections::HashMap::new())),
        };
        assert!(
            ensure_allowed_folder_path(&state, &outside.to_string_lossy()).is_err(),
            "outside folder must never become allowed via shader cache symlink"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
