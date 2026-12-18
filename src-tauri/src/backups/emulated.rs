//! An emulated game's saves, among every other game's in the emulator's folders: found, and put back without touching the others.

use super::*;

/// An emulated game's saves sit in the emulator's folder, next to every other ROM's: its
/// backups only take the files named after its ROM (`<NAME>-<SHA-256>.<eep|sra|fla|mpk>`).
/// `None` for any other game, whose saves folder is its own.
pub(crate) fn rom_hash(game: &GameEntry) -> Result<Option<String>, String> {
    // An SNES or NES game's saves folder is its own (`emulation::ares::saves_dir`)
    if game.adapter != AdapterKind::Emulated || game.platform != crate::emulation::library::PLATFORM {
        return Ok(None);
    }
    let rom = game.rom.as_ref().ok_or("NO_SAVES_DIR")?;
    if let Some(hash) = &rom.sha256 {
        return Ok(Some(hash.clone()));
    }
    crate::emulation::rom::sha256_z64(Path::new(&rom.path))
        .map(Some)
        .ok_or_else(|| format!("EMU_ROM_MISSING|{}", rom.path))
}

/// For emulated Switch 1 / Switch 2 games whose `saves_dir` is the shared NAND save root
/// (`.../nand/user/save/0000000000000000`), returns the uppercase 16-hex Title ID so backups and
/// restores strictly isolate this title without touching any other game's NAND saves.
pub(crate) fn switch_save_title_id(game: &GameEntry) -> Result<Option<String>, String> {
    if game.adapter != AdapterKind::Emulated
        || (game.platform != "Switch" && game.platform != "Switch 2")
    {
        return Ok(None);
    }
    let code = game
        .rom
        .as_ref()
        .map(|r| r.game_code.trim())
        .filter(|c| c.len() == 16 && c.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("NO_SAVES_DIR")?;
    Ok(Some(code.to_ascii_uppercase()))
}

/// Returns every `<profile_or_device_uuid>/<title_id>` folder belonging strictly to `title_id`
/// under a shared Switch NAND save root (`0000000000000000`).
pub(crate) fn switch_title_save_dirs(saves_dir: &Path, title_id: &str) -> Vec<(String, String, PathBuf)> {
    let Ok(profiles) = fs::read_dir(saves_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for prof in profiles.flatten() {
        let Ok(pft) = prof.file_type() else {
            continue;
        };
        if !pft.is_dir() || pft.is_symlink() {
            continue;
        }
        let Some(prof_name) = prof.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if prof_name.starts_with('.') {
            continue;
        }
        let Ok(titles) = fs::read_dir(prof.path()) else {
            continue;
        };
        for tid_entry in titles.flatten() {
            let Ok(tft) = tid_entry.file_type() else {
                continue;
            };
            if !tft.is_dir() || tft.is_symlink() {
                continue;
            }
            let Some(tid_name) = tid_entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if tid_name.eq_ignore_ascii_case(title_id) {
                out.push((prof_name.clone(), tid_name, tid_entry.path()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    out
}

/// A user's folder in a Switch NAND save root: 32 hex digits, but not the device's own (all zeros),
/// whose name is the same on every device.
fn is_switch_user(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit()) && name.bytes().any(|b| b != b'0')
}

/// The users with saves in a Switch NAND save root, of any game.
fn switch_users(saves_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(saves_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|name| is_switch_user(name))
        .collect()
}

/// The files of one ROM in an emulator's saves folder.
pub(crate) fn rom_save_files(dir: &Path, hash: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    crate::emulation::rom::save_files(names.iter().map(String::as_str), hash)
        .into_iter()
        .map(|name| dir.join(name))
        .collect()
}

/// Restores an emulated Switch 1 / Switch 2 game's saves inside the shared NAND save root
/// (`.../nand/user/save/0000000000000000`): strictly replaces only `<profile_uuid>/<title_id>`
/// folders matching this title, refusing cross-title archives and never touching any other game.
pub(super) fn restore_switch_saves(
    game: &GameEntry,
    zip_path: &Path,
    saves_dir: &Path,
    title_id: &str,
) -> Result<Vec<SaveBackupInfo>, String> {
    let saves_parent = saves_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("SAVES_DIR_INVALID")?;
    let saves_name = saves_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or("SAVES_DIR_INVALID")?;

    fs::create_dir_all(saves_dir).map_err(|e| e.to_string())?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging = saves_parent.join(format!(".{saves_name}.restore-staging-{nonce}"));
    if let Err(e) = extract_backup_to_staging(zip_path, &staging, RESTORABLE) {
        remove_dir_clean(&staging);
        return Err(e);
    }

    // Validate that staging strictly holds `<profile_uuid>/<title_id>` folders for THIS title only
    let mut staged_targets: Vec<(String, String, PathBuf)> = Vec::new();
    let mut valid_layout = true;
    if let Ok(profiles) = fs::read_dir(&staging) {
        for prof in profiles.flatten() {
            let Ok(pft) = prof.file_type() else {
                valid_layout = false;
                break;
            };
            if !pft.is_dir() || pft.is_symlink() {
                valid_layout = false;
                break;
            }
            let Some(prof_name) = prof.file_name().to_str().map(str::to_string) else {
                valid_layout = false;
                break;
            };
            let Ok(titles) = fs::read_dir(prof.path()) else {
                valid_layout = false;
                break;
            };
            for tid_entry in titles.flatten() {
                let Ok(tft) = tid_entry.file_type() else {
                    valid_layout = false;
                    break;
                };
                let Some(tid_name) = tid_entry.file_name().to_str().map(str::to_string) else {
                    valid_layout = false;
                    break;
                };
                if !tft.is_dir() || tft.is_symlink() || !tid_name.eq_ignore_ascii_case(title_id) {
                    valid_layout = false;
                    break;
                }
                staged_targets.push((prof_name.clone(), tid_name, tid_entry.path()));
            }
            if !valid_layout {
                break;
            }
        }
    } else {
        valid_layout = false;
    }

    if !valid_layout || staged_targets.is_empty() {
        remove_dir_clean(&staging);
        return Err("BACKUP_OTHER_ROM".into());
    }

    // A save made on another device sits under that device's user: Eden and Lichii give their first
    // user a random id. Put back under it, the game here never found it, and the save it played here
    // was taken away. It goes under the one user of this device; with none or several, nothing changes
    let users_here = switch_users(saves_dir);
    let here = |prof: &str| users_here.iter().find(|user| user.eq_ignore_ascii_case(prof)).cloned();
    let strangers = staged_targets.iter().any(|(prof, _, _)| is_switch_user(prof) && here(prof).is_none());
    let staged_users = staged_targets.iter().filter(|(prof, _, _)| is_switch_user(prof)).count();
    let only_user_here = match (strangers, staged_users, users_here.as_slice()) {
        (false, _, _) => None,
        (true, 1, [only]) => Some(only.clone()),
        _ => {
            remove_dir_clean(&staging);
            return Err("SWITCH_SAVE_OTHER_USER".into());
        }
    };
    let destination = |prof: &str| match (&only_user_here, is_switch_user(prof)) {
        (Some(user), true) => user.clone(),
        _ => here(prof).unwrap_or_else(|| prof.to_string()),
    };

    // Only the folders the archive brings are replaced: another user's save of this game stays
    let current_targets: Vec<(String, String, PathBuf)> = switch_title_save_dirs(saves_dir, title_id)
        .into_iter()
        .filter(|(prof, _, _)| {
            staged_targets.iter().any(|(staged, _, _)| destination(staged).eq_ignore_ascii_case(prof))
        })
        .collect();
    if current_targets.iter().any(|(_, _, p)| has_any_files(p)) {
        if let Err(e) = create_save_backup(game, Some("pre-restore"), true) {
            remove_dir_clean(&staging);
            return Err(format!("RESTORE_SAFETY_BACKUP_FAILED|{e}"));
        }
    }

    let aside = saves_parent.join(format!(".{saves_name}.restore-old-{nonce}"));
    let mut moved_aside: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut placed_new: Vec<(PathBuf, PathBuf)> = Vec::new();

    let rollback = |placed: &[(PathBuf, PathBuf)], old: &[(PathBuf, PathBuf)]| {
        for (dst, src) in placed.iter().rev() {
            let _ = retrying(|| fs::rename(dst, src));
        }
        for (saved_aside, orig) in old.iter().rev() {
            let _ = retrying(|| fs::rename(saved_aside, orig));
        }
    };

    // 1. Move all existing `<profile_uuid>/<title_id>` folders of THIS title aside (leaving every
    //    other game's `<other_tid>` folder completely untouched)
    for (prof_name, tid_name, orig_path) in &current_targets {
        let aside_parent = aside.join(prof_name);
        if let Err(e) = fs::create_dir_all(&aside_parent) {
            rollback(&placed_new, &moved_aside);
            remove_dir_clean(&aside);
            remove_dir_clean(&staging);
            return Err(format!("SAVES_RESTORE_FAILED|{e}"));
        }
        let aside_dst = aside_parent.join(tid_name);
        if let Err(e) = retrying(|| fs::rename(orig_path, &aside_dst)) {
            rollback(&placed_new, &moved_aside);
            remove_dir_clean(&aside);
            remove_dir_clean(&staging);
            return Err(format!("SAVES_IN_USE|{e}"));
        }
        moved_aside.push((aside_dst, orig_path.clone()));
    }

    // 2. Move staged `<profile_uuid>/<title_id>` folders into place under `saves_dir`
    for (prof_name, tid_name, staged_path) in &staged_targets {
        let prof_dir = saves_dir.join(destination(prof_name));
        if let Err(e) = fs::create_dir_all(&prof_dir) {
            rollback(&placed_new, &moved_aside);
            remove_dir_clean(&aside);
            remove_dir_clean(&staging);
            return Err(format!("SAVES_RESTORE_FAILED|{e}"));
        }
        let dst = prof_dir.join(tid_name);
        if let Err(e) = retrying(|| fs::rename(staged_path, &dst)) {
            rollback(&placed_new, &moved_aside);
            remove_dir_clean(&aside);
            remove_dir_clean(&staging);
            return Err(format!("SAVES_RESTORE_FAILED|{e}"));
        }
        placed_new.push((dst, staged_path.clone()));
    }

    remove_dir_clean(&aside);
    remove_dir_clean(&staging);
    Ok(list_save_backups(game))
}

/// Restores an emulated game's saves in the emulator's shared folder: only the files of its own
/// ROM are replaced, the other games' saves next to them are left as they are.
pub(super) fn restore_rom_saves(
    game: &GameEntry,
    zip_path: &Path,
    saves_dir: &Path,
    hash: &str,
) -> Result<Vec<SaveBackupInfo>, String> {
    fs::create_dir_all(saves_dir).map_err(|e| e.to_string())?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging = saves_dir.join(format!(".restore-staging-{nonce}"));
    if let Err(e) = extract_backup_to_staging(zip_path, &staging, RESTORABLE) {
        remove_dir_clean(&staging);
        return Err(e);
    }
    // Anything in the archive that is not this ROM's save is ignored
    let restored = rom_save_files(&staging, hash);
    if restored.is_empty() {
        // Made with another dump of the game, whose saves have other names
        remove_dir_clean(&staging);
        return Err("BACKUP_OTHER_ROM".into());
    }

    let current = rom_save_files(saves_dir, hash);
    if !current.is_empty() {
        if let Err(e) = create_save_backup(game, Some("pre-restore"), true) {
            remove_dir_clean(&staging);
            return Err(format!("RESTORE_SAFETY_BACKUP_FAILED|{}", e));
        }
    }
    let aside = saves_dir.join(format!(".restore-old-{nonce}"));
    let swapped = swap_files(&current, &restored, saves_dir, &aside);
    remove_dir_clean(&staging);
    swapped.map_err(|e| {
        let code = if held_open(&e) { "SAVES_IN_USE" } else { "SAVES_RESTORE_FAILED" };
        format!("{code}|{e}")
    })?;
    Ok(list_save_backups(game))
}

/// Puts the files of `new` in `dir`, in the place of the `current` ones: all of them, or none. On
/// one disk each file only changes name, which needs no room. Whatever stops it, the current ones
/// go back from `aside`, where they waited.
pub(super) fn swap_files(
    current: &[PathBuf],
    new: &[PathBuf],
    dir: &Path,
    aside: &Path,
) -> std::io::Result<()> {
    fs::create_dir(aside)?;
    let mut moved: Vec<(&PathBuf, PathBuf)> = Vec::new();
    let moves = current.iter().map(|f| (f, aside)).chain(new.iter().map(|f| (f, dir)));
    for (from, folder) in moves {
        let to = folder.join(from.file_name().unwrap_or_default());
        if let Err(e) = retrying(|| fs::rename(from, &to)) {
            for (was, is) in moved.iter().rev() {
                let _ = fs::rename(is, was);
            }
            // Only when it is empty: a save that could not go back stays there
            let _ = fs::remove_dir(aside);
            return Err(e);
        }
        moved.push((from, to));
    }
    remove_dir_clean(aside);
    Ok(())
}

