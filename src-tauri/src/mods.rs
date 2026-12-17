use crate::guards::{held_open, is_device_name, retrying};
use crate::ini_editor;
use crate::models::{AdapterKind, GameEntry, ModItem, ModListResponse};
use crate::scanner::path_within;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const MAX_MOD_ZIP_FILES: usize = 25_000;
const MAX_MOD_ZIP_BYTES: u64 = 8 * 1024 * 1024 * 1024; // 8 GiB

pub fn resolve_mods_dir(game: &GameEntry) -> Option<PathBuf> {
    if let Some(m) = &game.mods_dir {
        if !m.trim().is_empty() {
            return Some(PathBuf::from(m));
        }
    }
    if matches!(
        game.adapter,
        AdapterKind::TotkRecomp | AdapterKind::DkbRecomp | AdapterKind::MkwRecomp
    ) {
        return Some(Path::new(&game.data_dir).join("mods"));
    }
    let fallback = Path::new(&game.data_dir).join("mods");
    if fallback.is_dir() {
        return Some(fallback);
    }
    None
}

/// Returns `(order_key, disabled_key, separator)` for recomps that natively track mod order & disable list in INI.
fn ini_mod_keys(adapter: &AdapterKind) -> Option<(&'static str, &'static str, &'static str)> {
    match adapter {
        AdapterKind::TotkRecomp => Some(("mods/mods_order", "mods/mods_disabled", "|")),
        AdapterKind::DkbRecomp => Some(("files/mods_order", "files/mods_disabled", ",")),
        _ => None,
    }
}

fn ini_mod_spec(game: &GameEntry) -> Option<(&'static str, &'static str, &'static str)> {
    game.ini_path.as_ref()?;
    ini_mod_keys(&game.adapter)
}

/// A mod's name as those lists can hold it. Their separator would cut it in two, and a `#` or a
/// `;` after a space starts a comment: the rest of the list was lost.
fn listable_name(name: &str, adapter: &AdapterKind) -> String {
    let comment = |(i, c): (usize, char)| matches!(c, '#' | ';') && name[..i].ends_with(char::is_whitespace);
    match ini_mod_keys(adapter) {
        Some((_, _, separator)) if name.contains(separator) || name.char_indices().any(comment) => {
            let said = name.replace('#', "").replace(separator, " - ").replace(';', " - ");
            said.split_whitespace().collect::<Vec<_>>().join(" ")
        }
        _ => name.to_string(),
    }
}

fn validate_mod_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || name != trimmed
        || trimmed.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
        || is_device_name(trimmed)
    {
        return Err("MOD_NAME_INVALID".into());
    }
    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err("MOD_NAME_INVALID".into()),
    }
}

/// The name a mod is installed under, checked: the one it has, as its game's list can hold it.
fn normalize_install_mod_name(raw: &str, adapter: &AdapterKind) -> Result<String, String> {
    let cleaned = listable_name(raw.trim().trim_end_matches(['.', ' ']), adapter);
    validate_mod_name(&cleaned)?;
    Ok(cleaned)
}

/// Clears read-only file flags on Windows before deleting a directory tree.
fn remove_dir_clean(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if let Ok(meta) = fs::symlink_metadata(entry.path()) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = fs::set_permissions(entry.path(), perms);
            }
        }
    }
    fs::remove_dir_all(dir).map_err(|e| format!("DELETE_FAILED|{}|{}", dir.display(), e))
}

/// Why a mod's folder could not be moved.
fn not_moved(dir: &Path, e: std::io::Error) -> String {
    let code = if held_open(&e) { "FILE_IN_USE" } else { "FILE_WRITE_FAILED" };
    format!("{code}|{}|{e}", dir.display())
}

/// A name beside a mod's folder, out of the list of mods.
fn aside(dir: &Path) -> PathBuf {
    dir.with_file_name(format!(".mango-old-{}", uuid::Uuid::new_v4()))
}

/// Deletes a mod, or nothing of it: Windows does not move a folder while the game has one of its
/// files open, and only one that was moved is deleted.
fn delete_mod_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let old = aside(dir);
    fs::rename(dir, &old).map_err(|e| not_moved(dir, e))?;
    remove_dir_clean(&old)
}

/// Puts `ready`, a whole folder of the same disk, in the place of the mod `target`. The one there
/// before is only deleted then, and goes back if this fails.
fn replace_mod(ready: &Path, target: &Path) -> Result<(), String> {
    let old = aside(target);
    let replaces = target.exists();
    if replaces {
        fs::rename(target, &old).map_err(|e| not_moved(target, e))?;
    }
    if let Err(e) = retrying(|| fs::rename(ready, target)) {
        if replaces {
            let _ = fs::rename(&old, target);
        }
        return Err(not_moved(target, e));
    }
    if replaces {
        let _ = remove_dir_clean(&old);
    }
    Ok(())
}

fn dir_stats(dir: &Path) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if entry.path_is_symlink() {
            continue;
        }
        if entry.file_type().is_file() {
            files += 1;
            if let Ok(m) = entry.metadata() {
                size += m.len();
            }
        }
    }
    (size, files)
}

fn split_ini_list(raw: &str, sep: &str) -> Vec<String> {
    raw.split(sep)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn list_subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        out.push((name.to_string(), p));
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

/// Renames a mod's folder that its game's list could not hold, before that list is written.
fn ensure_ini_safe_mod_folder(
    mods_dir: &Path,
    adapter: &AdapterKind,
    mod_name: &str,
) -> Result<String, String> {
    if listable_name(mod_name, adapter) == mod_name {
        return Ok(mod_name.to_string());
    }
    let safe = normalize_install_mod_name(mod_name, adapter)?;
    let old_path = mods_dir.join(mod_name);
    let new_path = mods_dir.join(&safe);
    if old_path.is_dir() {
        if new_path.exists() {
            return Err(format!("MOD_COMMA_CLASH|{}|{}", safe, mod_name));
        }
        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("MOD_RENAME_FAILED|{}", e))?;
    }
    Ok(safe)
}

fn disabled_mods_dir(game: &GameEntry, mods_dir: &Path) -> PathBuf {
    // Emulators scan their mod/texture trees recursively, so disabled mods must sit completely
    // outside the scanned root to remain invisible to the engine.
    if game.adapter == AdapterKind::Emulated {
        // Dolphin's `HiresTextures` walks ALL of `User/Load/Textures/` recursively for `<GAME_ID>`
        // folders, so disabled GameCube/Wii packs must live under `User/Load/.mango-disabled-textures/<GAME_ID>`.
        if matches!(game.platform.as_str(), "GameCube" | "Wii") {
            if let (Some(load_dir), Some(leaf)) =
                (mods_dir.parent().and_then(Path::parent), mods_dir.file_name())
            {
                return load_dir.join(".mango-disabled-textures").join(leaf);
            }
        }
        if let (Some(parent), Some(leaf)) = (mods_dir.parent(), mods_dir.file_name()) {
            return parent.join(".mango-disabled").join(leaf);
        }
    }
    mods_dir.join(".disabled")
}

fn is_switch_title_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn has_switch_mod_payload(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        (e.file_type().is_ok_and(|t| t.is_dir())
            && matches!(name.as_str(), "romfs" | "exefs" | "cheats" | "exefs_patches"))
            || name.ends_with(".pchtxt")
            || name.ends_with(".ips")
    })
}

fn check_switch_tid_match(found_tid: &str, expected_tid: Option<&str>) -> Result<(), String> {
    if let Some(expected) = expected_tid.filter(|t| is_switch_title_id(t)) {
        if !found_tid.eq_ignore_ascii_case(expected) {
            return Err("MOD_FORMAT".into());
        }
    }
    Ok(())
}

/// Unwraps Atmosphere / Title-ID packaged Switch mod folders or archives:
/// - `atmosphere/contents/<16-hex-id>/{romfs,exefs,cheats}`
/// - `contents/<16-hex-id>/{romfs,exefs,cheats}`
/// - `<16-hex-id>/{romfs,exefs,cheats}`
/// - `<ModName>/{atmosphere/contents,contents}/<16-hex-id>/...` or `<ModName>/<16-hex-id>/...`
/// Returns `Ok(Some((payload_dir, optional_mod_name)))` when unwrapped, `Err("MOD_FORMAT")` if a
/// Title ID is present and explicitly targets a different game.
fn unwrap_switch_atmosphere(
    dir: &Path,
    expected_tid: Option<&str>,
) -> Result<Option<(PathBuf, Option<String>)>, String> {
    let unwrap_contents = |contents_dir: &Path| -> Result<Option<PathBuf>, String> {
        let title_dirs: Vec<PathBuf> = fs::read_dir(contents_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        if title_dirs.len() != 1 || !title_dirs[0].is_dir() {
            return Ok(None);
        }
        let Some(tid) = title_dirs[0].file_name().and_then(|n| n.to_str()) else {
            return Ok(None);
        };
        if !is_switch_title_id(tid) {
            return Ok(None);
        }
        check_switch_tid_match(tid, expected_tid)?;
        Ok(Some(title_dirs[0].clone()))
    };

    let unwrap_layer = |layer: &Path| -> Result<Option<PathBuf>, String> {
        let entries: Vec<PathBuf> = fs::read_dir(layer)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        if entries.len() != 1 || !entries[0].is_dir() {
            return Ok(None);
        }
        let Some(first_raw) = entries[0].file_name().and_then(|n| n.to_str()) else {
            return Ok(None);
        };
        let first_lc = first_raw.to_ascii_lowercase();
        if first_lc == "atmosphere" {
            let sub: Vec<PathBuf> = fs::read_dir(&entries[0])
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .collect();
            if sub.len() == 1
                && sub[0].is_dir()
                && sub[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("contents"))
            {
                return unwrap_contents(&sub[0]);
            }
            return Ok(None);
        }
        if first_lc == "contents" {
            return unwrap_contents(&entries[0]);
        }
        if is_switch_title_id(first_raw) && has_switch_mod_payload(&entries[0]) {
            check_switch_tid_match(first_raw, expected_tid)?;
            return Ok(Some(entries[0].clone()));
        }
        Ok(None)
    };

    // Case 1: direct `atmosphere/contents/<TID>`, `contents/<TID>`, or `<TID>/{romfs,exefs,cheats}`
    if let Some(found) = unwrap_layer(dir)? {
        return Ok(Some((found, None)));
    }

    // Case 2: `<ModName>/{atmosphere/contents,contents,<TID>}/...`
    let top: Vec<PathBuf> = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    if top.len() == 1 && top[0].is_dir() {
        let wrapper_name = top[0]
            .file_name()
            .and_then(|n| n.to_str())
            .map(String::from);
        if let Some(found) = unwrap_layer(&top[0])? {
            return Ok(Some((found, wrapper_name)));
        }
    }

    // Case 3: the folder passed directly (`source.is_dir()`) is itself named `<TID>` or `atmosphere`
    if let Some(leaf) = dir.file_name().and_then(|n| n.to_str()) {
        if is_switch_title_id(leaf) && has_switch_mod_payload(dir) {
            check_switch_tid_match(leaf, expected_tid)?;
            return Ok(Some((dir.to_path_buf(), None)));
        }
    }

    Ok(None)
}

pub fn list_game_mods(game: &GameEntry) -> Result<ModListResponse, String> {
    let Some(mods_dir) = resolve_mods_dir(game) else {
        return Ok(ModListResponse {
            mods_dir: None,
            uses_ini_order: false,
            mods: Vec::new(),
        });
    };

    let ini_spec = ini_mod_spec(game);
    let uses_ini_order = ini_spec.is_some();

    let disabled_dir = disabled_mods_dir(game, &mods_dir);
    if !mods_dir.is_dir() && !disabled_dir.is_dir() {
        return Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order,
            mods: Vec::new(),
        });
    }

    if let Some((order_key, disabled_key, sep)) = ini_spec {
        let ini_path = Path::new(game.ini_path.as_deref().unwrap_or(""));
        let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
        let order_list = ini_map
            .get(&order_key.to_lowercase())
            .map(|s| split_ini_list(s, sep))
            .unwrap_or_default();
        let disabled_set: HashSet<String> = ini_map
            .get(&disabled_key.to_lowercase())
            .map(|s| {
                split_ini_list(s, sep)
                    .into_iter()
                    .map(|x| x.to_lowercase())
                    .collect()
            })
            .unwrap_or_default();

        let mut found_map: HashMap<String, (String, PathBuf)> = HashMap::new();
        for (name, path) in list_subdirs(&mods_dir) {
            found_map.insert(name.to_lowercase(), (name, path));
        }

        let mut ordered: Vec<(String, PathBuf)> = Vec::new();
        for name in order_list {
            if let Some(item) = found_map.remove(&name.to_lowercase()) {
                ordered.push(item);
            }
        }
        let mut remaining: Vec<(String, PathBuf)> = found_map.into_values().collect();
        remaining.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        ordered.extend(remaining);

        let mods = ordered
            .into_iter()
            .enumerate()
            .map(|(idx, (name, path))| {
                let (size_bytes, file_count) = dir_stats(&path);
                let enabled = !disabled_set.contains(&name.to_lowercase());
                ModItem {
                    id: name.clone(),
                    name,
                    path: path.to_string_lossy().to_string(),
                    enabled,
                    priority: idx + 1,
                    size_bytes,
                    file_count,
                }
            })
            .collect();

        Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order: true,
            mods,
        })
    } else {
        // Folder-based toggle via `.disabled/` subfolder
        let mut mods = Vec::new();
        let mut active_names_lc = HashSet::new();
        let mut prio = 1usize;

        for (name, path) in list_subdirs(&mods_dir) {
            let (size_bytes, file_count) = dir_stats(&path);
            active_names_lc.insert(name.to_lowercase());
            mods.push(ModItem {
                id: name.clone(),
                name,
                path: path.to_string_lossy().to_string(),
                enabled: true,
                priority: prio,
                size_bytes,
                file_count,
            });
            prio += 1;
        }

        let disabled_dir = disabled_mods_dir(game, &mods_dir);
        if disabled_dir.is_dir() {
            for (name, path) in list_subdirs(&disabled_dir) {
                if active_names_lc.contains(&name.to_lowercase()) {
                    continue;
                }
                let (size_bytes, file_count) = dir_stats(&path);
                mods.push(ModItem {
                    id: name.clone(),
                    name,
                    path: path.to_string_lossy().to_string(),
                    enabled: false,
                    priority: prio,
                    size_bytes,
                    file_count,
                });
                prio += 1;
            }
        }

        Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order: false,
            mods,
        })
    }
}

pub fn set_mod_enabled(
    game: &GameEntry,
    mod_name: &str,
    enabled: bool,
) -> Result<ModListResponse, String> {
    validate_mod_name(mod_name)?;
    let mods_dir = resolve_mods_dir(game).ok_or("NO_MODS_DIR")?;

    if let Some((_, disabled_key, sep)) = ini_mod_spec(game) {
        let effective_name = ensure_ini_safe_mod_folder(&mods_dir, &game.adapter, mod_name)?;
        let ini_path = Path::new(game.ini_path.as_deref().ok_or("INI_NOT_FOUND")?);
        let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
        let mut disabled = ini_map
            .get(&disabled_key.to_lowercase())
            .map(|s| split_ini_list(s, sep))
            .unwrap_or_default();

        disabled.retain(|x| {
            !x.eq_ignore_ascii_case(mod_name) && !x.eq_ignore_ascii_case(&effective_name)
        });
        if !enabled {
            disabled.push(effective_name);
        }

        let mut updates = HashMap::new();
        updates.insert(disabled_key.to_string(), disabled.join(sep));
        ini_editor::write_ini_updates(ini_path, &updates)?;
    } else {
        let active_path = mods_dir.join(mod_name);
        let disabled_dir = disabled_mods_dir(game, &mods_dir);
        let disabled_path = disabled_dir.join(mod_name);
        if enabled {
            if disabled_path.is_dir() {
                if active_path.exists() {
                    return Err("MOD_NAME_TAKEN".into());
                }
                fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;
                fs::rename(&disabled_path, &active_path)
                    .map_err(|e| format!("MOD_ENABLE_FAILED|{}", e))?;
            }
        } else if active_path.is_dir() {
            fs::create_dir_all(&disabled_dir).map_err(|e| e.to_string())?;
            replace_mod(&active_path, &disabled_path)
                .map_err(|e| format!("MOD_DISABLE_FAILED|{}", e))?;
        }
    }

    list_game_mods(game)
}

pub fn reorder_game_mods(
    game: &GameEntry,
    ordered_names: Vec<String>,
) -> Result<ModListResponse, String> {
    let mods_dir = resolve_mods_dir(game).ok_or("NO_MODS_DIR")?;
    let mut sanitized_names = Vec::with_capacity(ordered_names.len());
    for n in &ordered_names {
        validate_mod_name(n)?;
        sanitized_names.push(ensure_ini_safe_mod_folder(&mods_dir, &game.adapter, n)?);
    }
    let Some((order_key, _, sep)) = ini_mod_spec(game) else {
        return list_game_mods(game);
    };
    let ini_path = Path::new(game.ini_path.as_deref().ok_or("INI_NOT_FOUND")?);
    let mut updates = HashMap::new();
    updates.insert(order_key.to_string(), sanitized_names.join(sep));
    ini_editor::write_ini_updates(ini_path, &updates)?;
    list_game_mods(game)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let mut files = 0usize;
    let mut total_bytes = 0u64;
    for entry in WalkDir::new(src).follow_links(false).into_iter().flatten() {
        if entry.path_is_symlink() {
            continue;
        }
        let rel = match entry.path().strip_prefix(src) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if entry.file_type().is_file() {
            files += 1;
            if files > MAX_MOD_ZIP_FILES {
                return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_MOD_ZIP_FILES));
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            total_bytes = total_bytes.saturating_add(size);
            if total_bytes > MAX_MOD_ZIP_BYTES {
                return Err("ZIP_TOO_LARGE".into());
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(entry.path(), &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn purge_disabled_duplicate(game: &GameEntry, mods_dir: &Path, mod_name: &str) -> Result<(), String> {
    delete_mod_dir(&disabled_mods_dir(game, mods_dir).join(mod_name))
}

pub fn install_mod_from_path(game: &GameEntry, source: &Path) -> Result<ModListResponse, String> {
    let mods_dir = resolve_mods_dir(game).ok_or("NO_MODS_DIR")?;
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    if source.is_dir() {
        let raw_folder_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("MOD_NAME_INVALID")?;
        let is_switch = game.adapter == AdapterKind::Emulated
            && (game.platform == "Switch" || game.platform == "Switch 2");
        let expected_tid = game.rom.as_ref().map(|r| r.game_code.as_str());
        let (copy_src, preferred_name) = if is_switch {
            match unwrap_switch_atmosphere(source, expected_tid)? {
                Some((unwrapped, opt_name)) => (unwrapped, opt_name),
                None => (source.to_path_buf(), None),
            }
        } else {
            (source.to_path_buf(), None)
        };
        let folder_name = normalize_install_mod_name(
            preferred_name.as_deref().unwrap_or(raw_folder_name),
            &game.adapter,
        )?;
        let target = mods_dir.join(&folder_name);

        let src_canon = source.canonicalize().map_err(|e| e.to_string())?;
        if target.exists() {
            if let Ok(dst_canon) = target.canonicalize() {
                if src_canon == dst_canon {
                    return Err("MOD_ALREADY_THERE".into());
                }
            }
        }
        // A folder of this game's own mods (`mods\.disabled\<mod>` or sibling `.mango-disabled`),
        // picked to turn it back on, must not be deleted before being copied (DATA-06)
        for owned_root in [mods_dir.clone(), disabled_mods_dir(game, &mods_dir)] {
            if let Ok(root_canon) = owned_root.canonicalize() {
                if crate::guards::path_starts_with_ci(&src_canon, &root_canon) {
                    return Err("MOD_ALREADY_IN_GAME".into());
                }
            }
        }
        if path_within(&target, source) || path_within(source, &target) {
            return Err("MOD_INTO_ITSELF".into());
        }

        // Copied whole first: the mod there before leaves for one that is ready
        let ready = mods_dir.join(format!(".mango-tmp-{}", uuid::Uuid::new_v4()));
        let placed =
            copy_dir_recursive(&copy_src, &ready).and_then(|()| replace_mod(&ready, &target));
        if placed.is_err() {
            let _ = remove_dir_clean(&ready);
        }
        placed?;
        purge_disabled_duplicate(game, &mods_dir, &folder_name)?;
        return list_game_mods(game);
    }

    if source.is_file() {
        let is_zip = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        if !is_zip {
            return Err("MOD_FORMAT".into());
        }

        let raw_stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mod")
            .trim();
        let stem = normalize_install_mod_name(raw_stem, &game.adapter)?;
        let tmp_dir = mods_dir.join(format!(".mango-tmp-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

        let extract_result = (|| -> Result<(), String> {
            let mut file = fs::File::open(source).map_err(|e| e.to_string())?;
            // Counted from its end before the zip crate builds a record for each entry it
            // declares, as for releases (NET-11)
            let declared = crate::updater::declared_zip_entries(&mut file)?;
            if declared > MAX_MOD_ZIP_FILES as u64 {
                return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_MOD_ZIP_FILES));
            }
            let mut archive =
                zip::ZipArchive::new(file).map_err(|e| format!("ZIP_UNREADABLE|{}", e))?;
            // The zip crate goes on to an earlier end record when the last ones cannot be read
            if archive.len() > MAX_MOD_ZIP_FILES {
                return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_MOD_ZIP_FILES));
            }

            let mut total_written: u64 = 0;
            let mut extracted_files: usize = 0;

            for i in 0..archive.len() {
                let entry = archive.by_index(i).map_err(|e| e.to_string())?;
                if entry.is_symlink() {
                    continue;
                }
                let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                if rel.components().next()
                    == Some(Component::Normal(std::ffi::OsStr::new("__MACOSX")))
                {
                    continue;
                }
                let out_path = tmp_dir.join(rel);
                if entry.is_dir() {
                    fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                } else {
                    if let Some(p) = out_path.parent() {
                        fs::create_dir_all(p).map_err(|e| e.to_string())?;
                    }
                    let remaining = MAX_MOD_ZIP_BYTES.saturating_sub(total_written);
                    let mut limited = entry.take(remaining.saturating_add(1));
                    let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
                    let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
                    total_written = total_written.saturating_add(n);
                    if total_written > MAX_MOD_ZIP_BYTES {
                        return Err("ZIP_TOO_LARGE".into());
                    }
                    extracted_files += 1;
                }
            }

            if extracted_files == 0 {
                return Err("MOD_ZIP_EMPTY".into());
            }

            let top_entries: Vec<PathBuf> = fs::read_dir(&tmp_dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .collect();

            if game.adapter == AdapterKind::Emulated
                && (game.platform == "Switch" || game.platform == "Switch 2")
            {
                let expected_tid = game.rom.as_ref().map(|r| r.game_code.as_str());
                if let Some((unwrapped, opt_name)) = unwrap_switch_atmosphere(&tmp_dir, expected_tid)? {
                    let mod_name = opt_name
                        .as_deref()
                        .and_then(|n| normalize_install_mod_name(n, &game.adapter).ok())
                        .unwrap_or_else(|| stem.clone());
                    let target = mods_dir.join(&mod_name);
                    replace_mod(&unwrapped, &target)?;
                    return purge_disabled_duplicate(game, &mods_dir, &mod_name);
                }
            }

            let raw_content_names = ["romfs", "exefs", "cheats", "contents", "atmosphere"];
            if top_entries.len() == 1 && top_entries[0].is_dir() {
                let raw_inner = top_entries[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&stem);
                if !raw_content_names.contains(&raw_inner.to_lowercase().as_str()) {
                    let inner_name = normalize_install_mod_name(raw_inner, &game.adapter)
                        .unwrap_or_else(|_| stem.clone());
                    let target = mods_dir.join(&inner_name);
                    replace_mod(&top_entries[0], &target)?;
                    return purge_disabled_duplicate(game, &mods_dir, &inner_name);
                }
            }

            replace_mod(&tmp_dir, &mods_dir.join(&stem))?;
            purge_disabled_duplicate(game, &mods_dir, &stem)
        })();

        if tmp_dir.exists() {
            let _ = remove_dir_clean(&tmp_dir);
        }
        extract_result?;
        return list_game_mods(game);
    }

    Err("MOD_SOURCE_NOT_FOUND".into())
}

pub fn delete_game_mod(game: &GameEntry, mod_name: &str) -> Result<ModListResponse, String> {
    validate_mod_name(mod_name)?;
    let mods_dir = resolve_mods_dir(game).ok_or("NO_MODS_DIR")?;

    let active_path = mods_dir.join(mod_name);
    let disabled_path = disabled_mods_dir(game, &mods_dir).join(mod_name);
    if active_path.is_dir() {
        delete_mod_dir(&active_path)?;
    }
    if disabled_path.is_dir() {
        delete_mod_dir(&disabled_path)?;
    }

    // Prune deleted mod from INI lists if applicable
    if let Some((order_key, disabled_key, sep)) = ini_mod_spec(game) {
        if let Some(ini_str) = &game.ini_path {
            let ini_path = Path::new(ini_str);
            if ini_path.is_file() {
                let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
                let mut updates = HashMap::new();
                if let Some(raw_order) = ini_map.get(&order_key.to_lowercase()) {
                    let mut list = split_ini_list(raw_order, sep);
                    list.retain(|x| !x.eq_ignore_ascii_case(mod_name));
                    updates.insert(order_key.to_string(), list.join(sep));
                }
                if let Some(raw_dis) = ini_map.get(&disabled_key.to_lowercase()) {
                    let mut list = split_ini_list(raw_dis, sep);
                    list.retain(|x| !x.eq_ignore_ascii_case(mod_name));
                    updates.insert(disabled_key.to_string(), list.join(sep));
                }
                if !updates.is_empty() {
                    ini_editor::write_ini_updates(ini_path, &updates)?;
                }
            }
        }
    }

    list_game_mods(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game whose mods are in `<root>\game\mods`.
    fn game_in(root: &Path) -> (GameEntry, PathBuf) {
        let game_dir = root.join("game");
        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir).unwrap();
        let game = serde_json::from_value(serde_json::json!({
            "id": "game-1", "name": "Game", "platform": "Switch", "adapter": "recomp_manifest",
            "install_dir": game_dir, "data_dir": game_dir, "exe_path": game_dir.join("game.exe"),
            "launch_args": [], "launch_env": {}, "mods_dir": mods_dir, "accent_color": "#FF6B4A",
            "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": false,
            "hidden": false,
        }))
        .unwrap();
        (game, mods_dir)
    }

    fn temp_root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("mango-mods-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_folder_of_the_game_s_own_mods_is_not_installed_over_itself() {
        // DATA-06: `mods\.disabled\<mod>` picked to install it was deleted before being copied
        let root = temp_root();
        let (game, mods_dir) = game_in(&root);
        let disabled = mods_dir.join(".disabled").join("CoolMod");
        fs::create_dir_all(disabled.join("romfs")).unwrap();
        fs::write(disabled.join("romfs").join("a.bin"), b"aaaa").unwrap();
        fs::write(disabled.join("readme.txt"), b"mod").unwrap();
        assert!(install_mod_from_path(&game, &disabled).is_err());
        assert!(disabled.join("romfs").join("a.bin").is_file());
        assert!(disabled.join("readme.txt").is_file());
        assert!(!mods_dir.join("CoolMod").exists());

        // A new version from elsewhere still replaces it, its disabled copy included
        let download = root.join("Downloads").join("CoolMod");
        fs::create_dir_all(&download).unwrap();
        fs::write(download.join("v2.txt"), b"v2").unwrap();
        install_mod_from_path(&game, &download).unwrap();
        assert!(mods_dir.join("CoolMod").join("v2.txt").is_file());
        assert!(!disabled.exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// CoolMod as it is installed, and its next version elsewhere: a folder, and a ZIP of it.
    #[cfg(windows)]
    fn cool_mod(root: &Path, mods_dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let installed = mods_dir.join("CoolMod");
        fs::create_dir_all(installed.join("romfs")).unwrap();
        fs::write(installed.join("a.txt"), b"v1").unwrap();
        fs::write(installed.join("romfs").join("z.bin"), b"v1").unwrap();
        let next = root.join("Downloads").join("CoolMod");
        fs::create_dir_all(&next).unwrap();
        fs::write(next.join("a.txt"), b"v2").unwrap();
        fs::write(next.join("b.txt"), b"v2").unwrap();
        let archive = root.join("CoolMod.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for file in ["CoolMod/a.txt", "CoolMod/b.txt"] {
            zip.start_file(file, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, b"v2").unwrap();
        }
        zip.finish().unwrap();
        (installed, next, archive)
    }

    #[cfg(windows)]
    #[test]
    fn a_mod_is_replaced_or_deleted_whole_or_not_at_all() {
        // With one of its files held by the game, or one of the new ones that could not be read
        // (the disk full, a drive unplugged), it was left half deleted
        use std::os::windows::fs::OpenOptionsExt;
        let hold = |file: PathBuf, share: u32| {
            fs::OpenOptions::new().read(true).share_mode(share).open(file).unwrap()
        };
        let root = temp_root();
        let (game, mods_dir) = game_in(&root);
        let (installed, next, archive) = cool_mod(&root, &mods_dir);
        let read = |file: &str| fs::read(installed.join(file)).unwrap_or_default();
        let untouched = |what: &str| {
            assert_eq!((read("a.txt"), read("romfs/z.bin")), (b"v1".into(), b"v1".into()), "{what}");
            assert_eq!(fs::read_dir(&mods_dir).unwrap().count(), 1, "{what} leaves nothing behind");
        };

        let held = hold(installed.join("romfs").join("z.bin"), 1);
        for (what, result) in [
            ("a folder", install_mod_from_path(&game, &next)),
            ("a ZIP", install_mod_from_path(&game, &archive)),
            ("deleting", delete_game_mod(&game, "CoolMod")),
        ] {
            let said = result.map(|_| ()).unwrap_err();
            assert!(said.starts_with("FILE_IN_USE|"), "{what}: {said}");
            untouched(what);
        }
        drop(held);

        let unreadable = hold(next.join("b.txt"), 0);
        assert!(install_mod_from_path(&game, &next).is_err());
        untouched("a folder that cannot be read");
        drop(unreadable);

        // Nothing in the way any more: the next version, without the files of the one before
        for source in [&next, &archive] {
            install_mod_from_path(&game, source).unwrap();
            assert_eq!((read("a.txt"), read("b.txt")), (b"v2".into(), b"v2".into()));
            assert!(!installed.join("romfs").exists());
            assert_eq!(fs::read_dir(&mods_dir).unwrap().count(), 1);
        }
        delete_game_mod(&game, "CoolMod").unwrap();
        assert_eq!(fs::read_dir(&mods_dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_mod_whose_name_would_cut_the_list_is_renamed() {
        // "Skin #2" off: the game's list lost it, and every mod after it
        let root = temp_root();
        for (adapter, names, kept) in [
            ("totk_recomp", ["60 FPS", "Skin #2", "Zelda; better", "A, B"], ["60 FPS", "Skin 2", "Zelda; better", "A, B"]),
            ("dkb_recomp", ["60 FPS", "Skin ;2", "C#", "A, B"], ["60 FPS", "Skin - 2", "C#", "A - B"]),
        ] {
            let (mut game, mods_dir) = game_in(&root.join(adapter));
            game.adapter = serde_json::from_value(adapter.into()).unwrap();
            let ini = root.join(adapter).join("game.ini");
            fs::write(&ini, "").unwrap();
            game.ini_path = Some(ini.to_string_lossy().into_owned());
            for name in names {
                fs::create_dir_all(mods_dir.join(name)).unwrap();
            }
            let listed = |mods: ModListResponse| mods.mods.into_iter().map(|m| (m.name, m.enabled)).collect::<Vec<_>>();
            let last_first: Vec<String> = names.iter().rev().map(|n| n.to_string()).collect();
            let shown = listed(reorder_game_mods(&game, last_first).unwrap());
            let wanted: Vec<_> = kept.iter().rev().map(|n| (n.to_string(), true)).collect();
            assert_eq!(shown, wanted, "{adapter}");
            let shown = listed(set_mod_enabled(&game, kept[1], false).unwrap());
            assert!(shown.iter().all(|(name, on)| *on == (name != kept[1])), "{adapter}: {shown:?}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_mod_archive_s_entry_count_is_read_before_its_directory() {
        // As for releases (NET-11): the zip crate built a record for each entry declared
        let root = temp_root();
        let (game, mods_dir) = game_in(&root);
        // An end record declaring 40,001 entries, more than any archive Mango opens, with no directory behind it
        let mut zip = vec![7u8; 100];
        zip.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        zip.extend_from_slice(&40_001u16.to_le_bytes());
        zip.extend_from_slice(&40_001u16.to_le_bytes());
        zip.extend_from_slice(&[0; 10]);
        let archive = root.join("Big mod.zip");
        fs::write(&archive, &zip).unwrap();
        let refused = install_mod_from_path(&game, &archive).unwrap_err();
        assert_eq!(refused, "ZIP_TOO_MANY_FILES|25000");
        assert_eq!(fs::read_dir(&mods_dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn emulated_mods_toggle_outside_engine_scan_tree_and_unwrap_atmosphere_zips() {
        let root = temp_root();
        let mods_dir = root.join("user").join("load").join("010015100B514000");
        fs::create_dir_all(&mods_dir).unwrap();
        let game: GameEntry = serde_json::from_value(serde_json::json!({
            "id": "sw1-010015100b514000", "name": "Super Mario Bros. Wonder", "platform": "Switch",
            "adapter": "emulated", "install_dir": root, "data_dir": root.join("user"),
            "exe_path": root.join("eden.exe"), "launch_args": [], "launch_env": {},
            "mods_dir": mods_dir, "accent_color": "#E60012", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap();

        // Install an Atmosphere-packaged Switch ZIP: atmosphere/contents/<TID>/exefs/60fps.pchtxt
        let archive = root.join("60fps-mod.zip");
        {
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            zip.start_file(
                "atmosphere/contents/010015100B514000/exefs/60fps.pchtxt",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            std::io::Write::write_all(&mut zip, b"@enabled\n0000 0000\n").unwrap();
            zip.finish().unwrap();
        }

        let listed = install_mod_from_path(&game, &archive).unwrap();
        assert_eq!(listed.mods.len(), 1);
        assert_eq!(listed.mods[0].name, "60fps-mod");
        assert!(listed.mods[0].enabled);
        assert!(mods_dir.join("60fps-mod").join("exefs").join("60fps.pchtxt").is_file());

        // Disabling moves the mod OUTSIDE `mods_dir` into sibling `.mango-disabled/<TID>/`
        let off = set_mod_enabled(&game, "60fps-mod", false).unwrap();
        assert_eq!(off.mods.len(), 1);
        assert!(!off.mods[0].enabled);
        assert_eq!(
            fs::read_dir(&mods_dir).unwrap().count(),
            0,
            "disabled emulator mod must not remain inside the engine's scanned mod directory"
        );
        let sibling_disabled = root
            .join("user")
            .join("load")
            .join(".mango-disabled")
            .join("010015100B514000")
            .join("60fps-mod");
        assert!(sibling_disabled.join("exefs").join("60fps.pchtxt").is_file());

        // Re-enabling brings it right back into `mods_dir`
        let on = set_mod_enabled(&game, "60fps-mod", true).unwrap();
        assert_eq!(on.mods.len(), 1);
        assert!(on.mods[0].enabled);
        assert!(mods_dir.join("60fps-mod").join("exefs").join("60fps.pchtxt").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn switch_mods_unwrap_tid_roots_reject_wrong_tid_and_dolphin_disables_outside_textures() {
        // BLUE-BE-05: Two Switch mods using `<TID>/exefs/...` and `<Mod>/atmosphere/contents/<TID>/...`
        // install cleanly without colliding, wrong Title ID is rejected with MOD_FORMAT, and
        // Dolphin disabled packs move to `<user>/Load/.mango-disabled-textures/<GAME_ID>`.
        let root = temp_root();
        let tid = "010015100B514000";
        let mods_dir = root.join("user").join("load").join(tid);
        fs::create_dir_all(&mods_dir).unwrap();
        let sw_game: GameEntry = serde_json::from_value(serde_json::json!({
            "id": "sw1-wonder", "name": "Super Mario Bros. Wonder", "platform": "Switch",
            "adapter": "emulated", "install_dir": root, "data_dir": root.join("user"),
            "exe_path": root.join("eden.exe"), "launch_args": [], "launch_env": {},
            "mods_dir": mods_dir, "accent_color": "#E60012", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            "rom": {
                "path": root.join("wonder.nsp"),
                "game_code": tid,
                "crc32": "", "sha1": "", "sha256": ""
            }
        }))
        .unwrap();

        let make_zip = |name: &str, entry_path: &str, body: &[u8]| {
            let p = root.join(name);
            let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
            z.start_file(entry_path, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, body).unwrap();
            z.finish().unwrap();
            p
        };

        let zip_a = make_zip("PatchA.zip", &format!("{tid}/exefs/patchA.pchtxt"), b"patchA");
        let zip_b = make_zip(
            "PatchB.zip",
            &format!("ModBundle/atmosphere/contents/{tid}/romfs/data.bin"),
            b"patchB",
        );
        let zip_wrong = make_zip(
            "WrongGame.zip",
            "atmosphere/contents/01006A800016E000/exefs/other.pchtxt",
            b"wrong",
        );

        install_mod_from_path(&sw_game, &zip_a).unwrap();
        let listed = install_mod_from_path(&sw_game, &zip_b).unwrap();
        assert_eq!(listed.mods.len(), 2);
        assert!(mods_dir.join("PatchA").join("exefs").join("patchA.pchtxt").is_file());
        assert!(mods_dir.join("ModBundle").join("romfs").join("data.bin").is_file());

        let err = install_mod_from_path(&sw_game, &zip_wrong).unwrap_err();
        assert_eq!(err, "MOD_FORMAT");

        // Dolphin GameCube/Wii texture pack disable moves completely outside `Load/Textures`
        let gc_load = root.join("dolphin/User/Load");
        let gc_mods = gc_load.join("Textures").join("GM4E01");
        fs::create_dir_all(gc_mods.join("HDPack")).unwrap();
        fs::write(gc_mods.join("HDPack").join("tex1.dds"), b"DDS ").unwrap();
        let gc_game: GameEntry = serde_json::from_value(serde_json::json!({
            "id": "gc-gm4e01", "name": "Mario Kart: Double Dash!!", "platform": "GameCube",
            "adapter": "emulated", "install_dir": root, "data_dir": root.join("dolphin/User"),
            "exe_path": root.join("Dolphin.exe"), "launch_args": [], "launch_env": {},
            "mods_dir": gc_mods, "accent_color": "#6366F1", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap();

        let off = set_mod_enabled(&gc_game, "HDPack", false).unwrap();
        assert_eq!(off.mods.len(), 1);
        assert!(!off.mods[0].enabled);
        assert_eq!(fs::read_dir(&gc_mods).unwrap().count(), 0);
        assert!(!gc_load.join("Textures").join(".mango-disabled").exists());
        assert!(gc_load
            .join(".mango-disabled-textures")
            .join("GM4E01")
            .join("HDPack")
            .join("tex1.dds")
            .is_file());

        let on = set_mod_enabled(&gc_game, "HDPack", true).unwrap();
        assert!(on.mods[0].enabled);
        assert!(gc_mods.join("HDPack").join("tex1.dds").is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
