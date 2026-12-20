use crate::config::backups_dir;
use crate::guards::{held_open, retrying};
use crate::models::{AdapterKind, GameEntry, SaveBackupInfo};
use chrono::{DateTime, Local, Utc};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

mod emulated;
mod archive;
mod restore;
pub use self::restore::{restore_save_backup};
pub(crate) use self::emulated::{
    switch_save_title_id, switch_title_save_dirs, rom_save_files, rom_hash,
};
pub(crate) use self::restore::{restore_from_verified_zip};
#[allow(unused_imports)]
use self::emulated::*;
#[allow(unused_imports)]
use self::archive::*;
#[allow(unused_imports)]
use self::restore::*;

const MAX_BACKUP_ZIP_FILES: usize = 25_000;
const MAX_BACKUP_ZIP_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

pub(crate) fn sanitize_game_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "unknown-game".into()
    } else {
        cleaned
    }
}

pub fn game_backups_dir(game_id: &str) -> PathBuf {
    let dir = backups_dir().join(sanitize_game_id(game_id));
    let _ = fs::create_dir_all(&dir);
    dir
}

/// What a Mango cut short left half done: saves on their way from the shared folder, the pictures of a profile.
/// Those begun since this one started stay (FIC-13).
pub fn sweep_leftovers(started: std::time::SystemTime) {
    sweep_in(&backups_dir(), ".sync-pull-", started);
    sweep_in(&crate::config::artwork_dir(), ".mango-profile-stage-", started);
}

fn sweep_in(dir: &Path, start: &str, started: std::time::SystemTime) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(start);
        let before = entry.metadata().and_then(|about| about.modified()).is_ok_and(|made| made < started);
        if ours && before {
            let path = entry.path();
            let _ = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        }
    }
}

/// Gives the backups made under the id `from` to the game that now has the id `to`.
pub fn adopt(from: &str, to: &str) {
    adopt_in(&backups_dir(), from, to);
}

fn adopt_in(root: &Path, from: &str, to: &str) {
    let [old, new] = [from, to].map(|id| root.join(sanitize_game_id(id)));
    let Ok(backups) = fs::read_dir(&old) else {
        return;
    };
    let _ = fs::create_dir_all(&new);
    for backup in backups.flatten() {
        let target = new.join(backup.file_name());
        if !target.exists() {
            let _ = fs::rename(backup.path(), target);
        }
    }
    let _ = fs::remove_dir(&old);
}

fn sanitize_label(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            // Letters of every script: "Après le château" was shown as "Apr_s le ch_teau"
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_whitespace() {
                '-'
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['-', '_']).to_string();
    if trimmed.is_empty() {
        "snapshot".into()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn has_any_files(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    // A folder that cannot be read may hold some: the backup says what stops it
    WalkDir::new(dir).follow_links(false).into_iter().any(|e| match e {
        Ok(e) => !e.path_is_symlink() && e.file_type().is_file(),
        Err(_) => true,
    })
}

/// Every save root of `game`: its primary `saves_dir`, followed by any sibling save folders or
/// files declared beside it in the same parent folder (e.g. Savage Wind's `save-profiles` and
/// `save_profile.txt`).
fn save_roots(game: &GameEntry, saves_dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![saves_dir.to_path_buf()];
    if game.extra_saves_paths.is_empty() {
        return roots;
    }
    let Some(parent) = saves_dir.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return roots;
    };
    let parent_key = crate::scanner::path_key(parent);
    let mut seen = std::collections::HashSet::from([crate::scanner::path_key(saves_dir)]);
    for raw in &game.extra_saves_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        let same_parent = path
            .parent()
            .is_some_and(|p| crate::scanner::path_key(p) == parent_key);
        if same_parent && path.file_name().is_some() && seen.insert(crate::scanner::path_key(&path)) {
            roots.push(path);
        }
    }
    roots
}

fn has_any_in_roots(roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        if fs::symlink_metadata(root).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file()) {
            return true;
        }
        has_any_files(root)
    })
}

/// Lists every entry across multiple sibling save roots, prefixed by each root's folder/file name
/// so the archive mirrors their layout inside the game folder (`save/...`, `save-profiles/...`,
/// `save_profile.txt`).
fn multi_backup_entries(roots: &[PathBuf]) -> Result<Vec<BackupEntry>, String> {
    let mut all = Vec::new();
    for root in roots {
        let Ok(meta) = fs::symlink_metadata(root) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(root_name) = root.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if meta.is_file() {
            all.push(BackupEntry {
                path: root.clone(),
                name: root_name,
                folder: false,
            });
        } else if meta.is_dir() {
            for mut entry in backup_entries(root, None)? {
                entry.name = format!("{}/{}", root_name, entry.name);
                all.push(entry);
            }
        }
    }
    Ok(all)
}

/// What a backup of `saves_dir` holds: an emulated game's own files (`rom_files`), or the whole
/// folder, its empty folders included. One it cannot read is an error, never left out.
fn backup_entries(saves_dir: &Path, rom_files: Option<&[PathBuf]>) -> Result<Vec<BackupEntry>, String> {
    if let Some(files) = rom_files {
        return Ok(files
            .iter()
            .map(|path| BackupEntry {
                path: path.clone(),
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                folder: false,
            })
            .collect());
    }
    let unreadable = |path: &Path, detail: String| format!("FOLDER_UNREADABLE|{}|{}", path.display(), detail);
    let mut entries = Vec::new();
    for entry in WalkDir::new(saves_dir).follow_links(false) {
        let entry = entry.map_err(|e| {
            let detail = e.io_error().map_or_else(|| e.to_string(), |io| io.to_string());
            unreadable(e.path().unwrap_or(saves_dir), detail)
        })?;
        if entry.path_is_symlink() {
            continue;
        }
        let rel = match entry.path().strip_prefix(saves_dir) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        let name = rel.to_string_lossy().replace('\\', "/");
        if entry.file_type().is_dir() {
            let mut inside = fs::read_dir(entry.path()).map_err(|e| unreadable(entry.path(), e.to_string()))?;
            if inside.next().is_none() {
                let name = format!("{}/", name.trim_end_matches('/'));
                entries.push(BackupEntry { path: entry.path().to_path_buf(), name, folder: true });
            }
        } else if entry.file_type().is_file() {
            entries.push(BackupEntry { path: entry.path().to_path_buf(), name, folder: false });
        }
    }
    Ok(entries)
}

fn parse_backup_info(path: &Path) -> Option<SaveBackupInfo> {
    let meta = fs::metadata(path).ok()?;
    let filename = path.file_name()?.to_string_lossy().to_string();
    if filename.len() <= 4 || !filename.to_lowercase().ends_with(".zip") {
        return None;
    }
    let stem = &filename[..filename.len() - 4];
    let parts: Vec<&str> = stem.splitn(3, '_').collect();
    let (auto_created, label) = if parts.len() >= 3 {
        let is_auto = parts[1].eq_ignore_ascii_case("auto");
        (is_auto, parts[2].replace('-', " "))
    } else {
        (false, stem.to_string())
    };

    let created_at = meta
        .modified()
        .ok()
        .map(|m| DateTime::<Utc>::from(m).to_rfc3339())
        .unwrap_or_default();

    Some(SaveBackupInfo {
        id: filename.clone(),
        filename,
        path: path.to_string_lossy().to_string(),
        label,
        created_at,
        size_bytes: meta.len(),
        auto_created,
    })
}

pub fn list_save_backups(game: &GameEntry) -> Vec<SaveBackupInfo> {
    let dir = backups_dir().join(sanitize_game_id(&game.id));
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut items: Vec<SaveBackupInfo> = fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| parse_backup_info(&e.path()))
        .collect();

    items.sort_by(|a, b| b.filename.cmp(&a.filename));
    items
}

fn unique_backup_path(out_dir: &Path, stamp: &str, kind: &str, clean_label: &str) -> PathBuf {
    let primary = out_dir.join(format!("{}_{}_{}.zip", stamp, kind, clean_label));
    if !primary.exists() {
        return primary;
    }
    for seq in 2..1000u32 {
        let candidate = out_dir.join(format!("{}-{}_{}_{}.zip", stamp, seq, kind, clean_label));
        if !candidate.exists() {
            return candidate;
        }
    }
    out_dir.join(format!(
        "{}-{}_{}_{}.zip",
        stamp,
        uuid::Uuid::new_v4().simple(),
        kind,
        clean_label
    ))
}

/// What a restore takes (`extract_backup_to_staging`), and so what a backup may hold: one that
/// could not be restored is never made.
#[derive(Clone, Copy)]
struct Limits {
    files: usize,
    bytes: u64,
}

const RESTORABLE: Limits = Limits { files: MAX_BACKUP_ZIP_FILES, bytes: MAX_BACKUP_ZIP_BYTES };

/// A file of a backup and its name there, or an empty folder it keeps.
struct BackupEntry {
    path: PathBuf,
    name: String,
    folder: bool,
}

pub fn create_save_backup(
    game: &GameEntry,
    label: Option<&str>,
    auto_created: bool,
) -> Result<SaveBackupInfo, String> {
    create_backup_within(game, label, auto_created, RESTORABLE)
}

/// Exports `game`'s saves directly into `dest_zip` (atomically via a sibling temp file) for BYO sync.
pub(crate) fn export_backup_zip(game: &GameEntry, dest_zip: &Path) -> Result<u64, String> {
    write_backup_zip_within(game, dest_zip, RESTORABLE)?;
    fs::metadata(dest_zip)
        .map(|m| m.len())
        .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", dest_zip.display()))
}

fn ensure_inside_game_backups(game: &GameEntry, backup_path: &Path) -> Result<PathBuf, String> {
    let root = game_backups_dir(&game.id)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let target = backup_path
        .canonicalize()
        .map_err(|_| "BACKUP_NOT_FOUND".to_string())?;
    if !target.starts_with(&root) || !target.is_file() {
        return Err("BACKUP_PATH_REFUSED".into());
    }
    Ok(target)
}

fn remove_dir_clean(dir: &Path) {
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if let Ok(meta) = fs::symlink_metadata(entry.path()) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = fs::set_permissions(entry.path(), perms);
            }
        }
    }
    let _ = fs::remove_dir_all(dir);
}

pub fn delete_save_backup(
    game: &GameEntry,
    backup_path: &Path,
) -> Result<Vec<SaveBackupInfo>, String> {
    let target_zip = ensure_inside_game_backups(game, backup_path)?;
    fs::remove_file(&target_zip).map_err(|e| format!("DELETE_FAILED|{}|{}", target_zip.display(), e))?;
    Ok(list_save_backups(game))
}

#[cfg(test)]
mod tests;
