//! After a game, even one that crashed: what was put beside the emulator taken away, the player's settings kept.

use super::*;

pub(super) fn is_safe_manifest_rel(rel: &str) -> bool {
    let p = Path::new(rel);
    if p.is_absolute() || rel.is_empty() {
        return false;
    }
    p.components()
        .all(|c| matches!(c, Component::Normal(_)))
}

/// A setting kept in the emulator's profile: ReShade's and Deep Fried Chicken's, or an add-on's `.cfg` / `.ini`
/// beside the exe, never one in a folder.
pub(super) fn is_allowed_profile_rel(rel: &str) -> bool {
    let top = !rel.contains('/') && !rel.contains('\\');
    let setting = Path::new(rel)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cfg") || e.eq_ignore_ascii_case("ini"));
    top && (setting || ALLOWED_PROFILE_FILES.iter().any(|allowed| rel.eq_ignore_ascii_case(allowed)))
}

/// The folders a layout made, taken away when nothing else was put in them, the deepest first.
pub(super) fn remove_made_dirs(exe_dir: &Path, made: &[String]) {
    let mut dirs: Vec<&String> = made.iter().filter(|d| is_safe_manifest_rel(d)).collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    for dir in dirs {
        let path = exe_dir.join(dir);
        if path.is_dir() && stays_in_root_on_disk(&path, exe_dir) {
            let _ = fs::remove_dir(&path);
        }
    }
}

/// A session's log, or what was kept of its crash.
fn is_a_record(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    !name.contains(['/', '\\']) && (name.ends_with(".log") || name.ends_with(".dmp"))
}

/// What Deep Fried Chicken wrote of a session beside an emulator, whatever a version of it names it: 7.0 brought a third
/// log, and keeps a file of a crash.
pub(super) fn dfc_records(exe_dir: &Path) -> Vec<String> {
    let names = fs::read_dir(exe_dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    names.filter(|name| name.to_ascii_lowercase().starts_with("deep-fried-chicken") && is_a_record(name)).collect()
}

/// The session's logs, taken to `logs/<emulator>/` in place of the last ones: those it wrote, never a player's
/// file from before, which is only copied. What cannot be taken away is returned.
fn keep_logs(vault: &Path, engine_id: &str, exe_dir: &Path, manifest: &StagedManifest) -> Vec<String> {
    let mut left = Vec::new();
    if manifest.logs.is_empty() {
        return left;
    }
    let dir = vault.join("logs").join(engine_id);
    let _ = fs::remove_dir_all(&dir);
    let others = dfc_records(exe_dir).into_iter().filter(|name| !manifest.logs.iter().any(|l| l.eq_ignore_ascii_case(name)));
    for name in manifest.logs.iter().cloned().chain(others) {
        let name = &name;
        let path = exe_dir.join(name);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !is_a_record(name) || !is_safe_manifest_rel(name) || !meta.is_file() || !stays_in_root_on_disk(&path, exe_dir) {
            continue;
        }
        // Not written since the game started: not the session's
        let written = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        if written.is_some_and(|w| w.as_secs() + 2 < manifest.staged_at) {
            continue;
        }
        let _ = copy_file_atomic(&path, &dir.join(name));
        let before = manifest.logs_before.iter().any(|b| b.eq_ignore_ascii_case(name));
        if !before && retrying(|| fs::remove_file(&path)).is_err() && path.exists() {
            left.push(name.clone());
        }
    }
    left
}

pub(super) fn prune_empty_dirs(root: &Path, exe_dir: &Path) {
    if !root.is_dir() || !stays_in_root_on_disk(root, exe_dir) {
        return;
    }
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        if stays_in_root_on_disk(&d, exe_dir) {
            let _ = fs::remove_dir(&d);
        }
    }
}

/// Saves allowlisted user-edited configs (`ReShade.ini`, `ReShadePreset.ini`,
/// `deep-fried-chicken.cfg`, `dlss5-feed.cfg`) back into `<vault>/profiles/<engine_id>/`
/// and removes ONLY Mango-staged files strictly confined inside `exe_dir`.
/// Returns `true` when every staged file was cleaned cleanly (manifest removed), or `false`
/// when locked files remain tracked in `.mango-dlss5-manifest.json` for later retry.
pub fn cleanup_exe_dir_in(vault: &Path, engine_id: &str, exe_dir: &Path) -> bool {
    if !is_valid_engine_id(engine_id) || !exe_dir.is_dir() {
        return true;
    }
    let manifest_path = exe_dir.join(MANIFEST_FILE);
    let Ok(bytes) = fs::read(&manifest_path) else {
        return true;
    };
    let Ok(mut manifest) = serde_json::from_slice::<StagedManifest>(&bytes) else {
        let _ = fs::remove_file(&manifest_path);
        return true;
    };

    // Never trust `manifest.engine_id` to build a path; always use the caller's validated `engine_id`.
    let profile_dir = vault.join("profiles").join(engine_id);

    let mut profiles_to_save: Vec<String> = Vec::new();
    for rel in manifest
        .profile_files
        .iter()
        .chain(manifest.session_created_profiles.iter())
    {
        if is_safe_manifest_rel(rel) && is_allowed_profile_rel(rel) {
            profiles_to_save.push(rel.clone());
        }
    }
    for rel in &profiles_to_save {
        let src = exe_dir.join(rel);
        if stays_in_root_on_disk(&src, exe_dir) && src.is_file() {
            if let Some(fname) = src.file_name() {
                let _ = copy_file_atomic(&src, &profile_dir.join(fname));
            }
        }
    }

    let mut targets_to_remove: Vec<String> = manifest.staged_files.clone();
    for rel in &manifest.session_created_profiles {
        if is_safe_manifest_rel(rel)
            && is_allowed_profile_rel(rel)
            && !targets_to_remove.iter().any(|existing| existing.eq_ignore_ascii_case(rel))
        {
            targets_to_remove.push(rel.clone());
        }
    }

    let mut remaining = keep_logs(vault, engine_id, exe_dir, &manifest);
    if !manifest.logs.is_empty() {
        note_a_good_run(vault, engine_id);
    }
    for rel in targets_to_remove {
        if !is_safe_manifest_rel(&rel) {
            continue;
        }
        let target = exe_dir.join(&rel);
        if !target.exists() {
            continue;
        }
        if !stays_in_root_on_disk(&target, exe_dir) {
            continue;
        }
        if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file())
            && retrying(|| fs::remove_file(&target)).is_err()
            && target.exists()
        {
            remaining.push(rel);
        }
    }

    remove_made_dirs(exe_dir, &manifest.created_dirs);
    // An earlier Mango's session, which did not say what it made
    if manifest.staged_at == 0 {
        prune_empty_dirs(&exe_dir.join("reshade-shaders"), exe_dir);
    }

    if remaining.is_empty() {
        let _ = fs::remove_file(&manifest_path);
        true
    } else {
        manifest.logs.clear();
        manifest.logs_before.clear();
        manifest.staged_files = remaining;
        manifest.profile_files.retain(|p| {
            manifest
                .staged_files
                .iter()
                .any(|r| r.eq_ignore_ascii_case(p))
        });
        manifest.session_created_profiles.clear();
        if let Ok(updated) = serde_json::to_vec_pretty(&manifest) {
            let _ = write_atomic(&manifest_path, &updated);
        }
        false
    }
}

pub(super) fn load_journal_map(journal_path: &Path) -> BTreeMap<String, Dlss5SessionRestore> {
    let Ok(bytes) = fs::read(journal_path) else {
        return BTreeMap::new();
    };
    if let Ok(map) = serde_json::from_slice::<BTreeMap<String, Dlss5SessionRestore>>(&bytes) {
        return map;
    }
    // Backwards compatibility with an older single-object journal written before map support
    if let Ok(single) = serde_json::from_slice::<Dlss5SessionRestore>(&bytes) {
        let mut map = BTreeMap::new();
        map.insert(single.engine_id.clone(), single);
        return map;
    }
    BTreeMap::new()
}

pub(super) fn save_journal_map(
    journal_path: &Path,
    map: &BTreeMap<String, Dlss5SessionRestore>,
) -> Result<(), String> {
    if map.is_empty() {
        let _ = fs::remove_file(journal_path);
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
    write_atomic(journal_path, &bytes)
}

/// Replays and clears all pending DLSS 5 cleanups left behind by a crash.
pub fn replay_pending_dlss5_cleanup_at(journal_path: &Path) {
    let mut map = load_journal_map(journal_path);
    if map.is_empty() {
        return;
    }
    map.retain(|_, restore| !cleanup_exe_dir_in(&restore.vault_dir, &restore.engine_id, &restore.exe_dir));
    let _ = save_journal_map(journal_path, &map);
}

pub fn replay_pending_dlss5_cleanup() {
    replay_pending_dlss5_cleanup_at(&pending_cleanup_journal_path());
}

/// Cleans up a single emulator's DLSS 5 session under `ENGINE_LOCK` without disturbing other
/// concurrently running emulators in the crash-recovery journal.
pub async fn restore_dlss5_session(restore: Dlss5SessionRestore) {
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    let journal = pending_cleanup_journal_path();
    let _ = tokio::task::spawn_blocking(move || {
        let cleaned = cleanup_exe_dir_in(&restore.vault_dir, &restore.engine_id, &restore.exe_dir);
        if cleaned {
            let mut map = load_journal_map(&journal);
            map.remove(&restore.engine_id);
            let _ = save_journal_map(&journal, &map);
        }
    })
    .await;
}

