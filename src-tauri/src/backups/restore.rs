//! A backup put back: the saves swapped with their staged copy, all of them or none, after a backup of the current ones.

use super::*;

pub fn restore_save_backup(
    game: &GameEntry,
    backup_path: &Path,
) -> Result<Vec<SaveBackupInfo>, String> {
    let target_zip = ensure_inside_game_backups(game, backup_path)?;
    restore_from_verified_zip(game, &target_zip)
}

/// Restores saves atomically from an already-validated backup archive (creating a `pre-restore`
/// local safety backup first whenever local saves exist).
pub(crate) fn restore_from_verified_zip(
    game: &GameEntry,
    target_zip: &Path,
) -> Result<Vec<SaveBackupInfo>, String> {
    let saves_str = game
        .saves_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("NO_SAVES_DIR")?;
    let saves_dir = Path::new(saves_str);

    if let Some(hash) = rom_hash(game)? {
        return restore_rom_saves(game, target_zip, saves_dir, &hash);
    }
    if let Some(tid) = switch_save_title_id(game)? {
        return restore_switch_saves(game, target_zip, saves_dir, &tid);
    }

    let saves_parent = saves_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("SAVES_DIR_INVALID")?;
    let saves_name = saves_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or("SAVES_DIR_INVALID")?;

    fs::create_dir_all(saves_parent).map_err(|e| e.to_string())?;

    // 1. Extract & validate the entire archive into an adjacent staging folder BEFORE touching saves_dir
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging_dir = saves_parent.join(format!(".{}.restore-staging-{}", saves_name, nonce));
    if let Err(e) = extract_backup_to_staging(target_zip, &staging_dir, RESTORABLE) {
        remove_dir_clean(&staging_dir);
        return Err(e);
    }

    let roots = save_roots(game, saves_dir);

    // 2. Mandatory pre-restore snapshot: abort immediately if current saves cannot be backed up safely
    let has_current = if roots.len() > 1 {
        has_any_in_roots(&roots)
    } else {
        has_any_files(saves_dir)
    };
    if has_current {
        if let Err(e) = create_save_backup(game, Some("pre-restore"), true) {
            remove_dir_clean(&staging_dir);
            return Err(format!("RESTORE_SAFETY_BACKUP_FAILED|{}", e));
        }
    }

    // 3. Atomic swap with automatic rollback if anything fails. Multi-root backups hold each root
    // under its own folder/file name; older single-folder backups still restore directly into
    // `saves_dir`.
    if roots.len() > 1 && is_multi_root_staging(&staging_dir, &roots) {
        restore_multi_roots(&staging_dir, saves_parent, &saves_name, &nonce, &roots)?;
        return Ok(list_save_backups(game));
    }

    if saves_dir.exists() {
        let old_dir = saves_parent.join(format!(".{}.restore-old-{}", saves_name, nonce));
        if let Err(e) = retrying(|| fs::rename(saves_dir, &old_dir)) {
            remove_dir_clean(&staging_dir);
            return Err(format!("SAVES_IN_USE|{}", e));
        }
        if let Err(e) = retrying(|| fs::rename(&staging_dir, saves_dir)) {
            let _ = retrying(|| fs::rename(&old_dir, saves_dir));
            remove_dir_clean(&staging_dir);
            return Err(format!("SAVES_RESTORE_FAILED|{}", e));
        }
        remove_dir_clean(&old_dir);
    } else if let Err(e) = retrying(|| fs::rename(&staging_dir, saves_dir)) {
        remove_dir_clean(&staging_dir);
        return Err(format!("SAVES_RESTORE_FAILED|{}", e));
    }

    Ok(list_save_backups(game))
}

pub(super) fn root_name_key(name: &std::ffi::OsStr) -> String {
    let text = name.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// True when `staging_dir` is a multi-root backup: non-empty and every top-level entry names one
/// of `roots`. An older flat backup (e.g. `slot0.sav` at root) returns `false` and restores straight
/// into `saves_dir`.
pub(super) fn is_multi_root_staging(staging_dir: &Path, roots: &[PathBuf]) -> bool {
    let known: std::collections::HashSet<String> = roots
        .iter()
        .filter_map(|r| r.file_name().map(root_name_key))
        .collect();
    let Ok(entries) = fs::read_dir(staging_dir) else {
        return false;
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        count += 1;
        if !known.contains(&root_name_key(&entry.file_name())) {
            return false;
        }
    }
    count > 0
}

/// Atomically swaps every root in `roots` with its staged counterpart: all of them, or none.
pub(super) fn restore_multi_roots(
    staging_dir: &Path,
    saves_parent: &Path,
    saves_name: &str,
    nonce: &str,
    roots: &[PathBuf],
) -> Result<(), String> {
    let aside_dir = saves_parent.join(format!(".{}.restore-old-{}", saves_name, nonce));
    if let Err(e) = fs::create_dir(&aside_dir) {
        remove_dir_clean(staging_dir);
        return Err(format!("SAVES_RESTORE_FAILED|{}", e));
    }
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let rollback = |moved: &[(PathBuf, PathBuf)]| {
        for (was, is) in moved.iter().rev() {
            let _ = retrying(|| fs::rename(is, was));
        }
        let _ = fs::remove_dir(&aside_dir);
        remove_dir_clean(staging_dir);
    };

    for root in roots {
        if !root.exists() {
            continue;
        }
        let Some(name) = root.file_name() else {
            continue;
        };
        let dest = aside_dir.join(name);
        if let Err(e) = retrying(|| fs::rename(root, &dest)) {
            rollback(&moved);
            return Err(format!("SAVES_IN_USE|{}", e));
        }
        moved.push((root.clone(), dest));
    }

    let staged_map: std::collections::HashMap<String, PathBuf> = fs::read_dir(staging_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (root_name_key(&e.file_name()), e.path()))
        .collect();

    for root in roots {
        let Some(name) = root.file_name() else {
            continue;
        };
        let Some(staged) = staged_map.get(&root_name_key(name)) else {
            continue;
        };
        if let Err(e) = retrying(|| fs::rename(staged, root)) {
            rollback(&moved);
            return Err(format!("SAVES_RESTORE_FAILED|{}", e));
        }
        moved.push((staged.clone(), root.clone()));
    }

    remove_dir_clean(&aside_dir);
    remove_dir_clean(staging_dir);
    Ok(())
}

