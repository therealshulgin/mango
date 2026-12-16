use crate::config::backups_dir;
use crate::guards::{held_open, retrying};
use crate::models::{AdapterKind, GameEntry, SaveBackupInfo};
use chrono::{DateTime, Local, Utc};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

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

/// An emulated game's saves sit in the emulator's folder, next to every other ROM's: its
/// backups only take the files named after its ROM (`<NAME>-<SHA-256>.<eep|sra|fla|mpk>`).
/// `None` for any other game, whose saves folder is its own.
fn rom_hash(game: &GameEntry) -> Result<Option<String>, String> {
    // An SNES game's saves folder is its own (`emulation::ares::saves_dir`)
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

fn write_backup_zip_within(
    game: &GameEntry,
    zip_path: &Path,
    limits: Limits,
) -> Result<(), String> {
    let saves_str = game
        .saves_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("NO_SAVES_DIR")?;
    let saves_dir = Path::new(saves_str);

    let rom_files = rom_hash(game)?.map(|hash| rom_save_files(saves_dir, &hash));
    let switch_tid = switch_save_title_id(game)?;

    let entries = if let Some(tid) = &switch_tid {
        let dirs = switch_title_save_dirs(saves_dir, tid);
        let has_files = dirs.iter().any(|(_, _, p)| has_any_files(p));
        if !has_files {
            return Err("NO_SAVE_FILES".into());
        }
        let mut all = Vec::new();
        for (prof, tid_name, dir) in dirs {
            for mut entry in backup_entries(&dir, None)? {
                entry.name = format!("{prof}/{tid_name}/{}", entry.name);
                all.push(entry);
            }
        }
        if all.is_empty() {
            return Err("NO_SAVE_FILES".into());
        }
        all
    } else {
        let roots = if rom_files.is_none() {
            save_roots(game, saves_dir)
        } else {
            vec![saves_dir.to_path_buf()]
        };
        let empty = match &rom_files {
            Some(files) => files.is_empty(),
            None if roots.len() > 1 => !has_any_in_roots(&roots),
            None => !has_any_files(saves_dir),
        };
        if empty {
            return Err("NO_SAVE_FILES".into());
        }
        // Listed before anything is written. A folder that cannot be read stops the backup: it was
        // left out, and the backup said it was made
        if rom_files.is_none() && roots.len() > 1 {
            multi_backup_entries(&roots)?
        } else {
            backup_entries(saves_dir, rom_files.as_deref())?
        }
    };
    if entries.len() > limits.files {
        return Err(format!("BACKUP_TOO_MANY_FILES|{}", limits.files));
    }

    let out_dir = zip_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("PATH_INVALID|{}", zip_path.display()))?;
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let tmp_zip = out_dir.join(format!(
        ".{}.mango.tmp",
        uuid::Uuid::new_v4().simple()
    ));

    let write_res = (|| -> Result<(), String> {
        let file = fs::File::create(&tmp_zip).map_err(|e| e.to_string())?;
        let mut zip_writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let mut written: u64 = 0;
        for entry in &entries {
            if entry.folder {
                zip_writer
                    .add_directory(entry.name.as_str(), options)
                    .map_err(|e| e.to_string())?;
                continue;
            }
            zip_writer
                .start_file(entry.name.as_str(), options)
                .map_err(|e| e.to_string())?;
            let file = fs::File::open(&entry.path).map_err(|e| e.to_string())?;
            let left = limits.bytes.saturating_sub(written);
            let n = std::io::copy(&mut file.take(left.saturating_add(1)), &mut zip_writer)
                .map_err(|e| e.to_string())?;
            written = written.saturating_add(n);
            if written > limits.bytes {
                return Err("BACKUP_TOO_LARGE".into());
            }
        }

        let out_file = zip_writer.finish().map_err(|e| e.to_string())?;
        let _ = out_file.sync_all();
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_zip);
        return Err(e);
    }

    if let Err(e) = retrying(|| fs::rename(&tmp_zip, zip_path)) {
        let _ = fs::remove_file(&tmp_zip);
        return Err(e.to_string());
    }
    Ok(())
}

fn create_backup_within(
    game: &GameEntry,
    label: Option<&str>,
    auto_created: bool,
    limits: Limits,
) -> Result<SaveBackupInfo, String> {
    let out_dir = game_backups_dir(&game.id);
    let stamp = Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let kind = if auto_created { "auto" } else { "manual" };
    let clean_label =
        sanitize_label(label.unwrap_or(if auto_created { "auto" } else { "backup" }));
    let zip_path = unique_backup_path(&out_dir, &stamp, kind, &clean_label);
    write_backup_zip_within(game, &zip_path, limits)?;
    parse_backup_info(&zip_path).ok_or_else(|| "BACKUP_UNREADABLE".into())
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

fn extract_backup_to_staging(zip_path: &Path, staging_dir: &Path, limits: Limits) -> Result<(), String> {
    fs::create_dir_all(staging_dir).map_err(|e| e.to_string())?;
    let mut file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    // Counted from its end before the zip crate builds a record for each entry it declares, as
    // for releases (NET-11)
    let declared = crate::updater::declared_zip_entries(&mut file)?;
    if declared > limits.files as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", limits.files));
    }
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("ZIP_UNREADABLE|{}", e))?;
    // The zip crate goes on to an earlier end record when the last ones cannot be read
    if archive.len() > limits.files {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", limits.files));
    }

    let mut total_written: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_symlink() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err("ZIP_UNSAFE_PATH".into());
        };
        let out_path = staging_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let remaining = limits.bytes.saturating_sub(total_written);
            let mut limited = entry.take(remaining.saturating_add(1));
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
            total_written = total_written.saturating_add(n);
            if total_written > limits.bytes {
                return Err("ZIP_TOO_LARGE".into());
            }
        }
    }
    Ok(())
}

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

fn root_name_key(name: &std::ffi::OsStr) -> String {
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
fn is_multi_root_staging(staging_dir: &Path, roots: &[PathBuf]) -> bool {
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
fn restore_multi_roots(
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

/// Restores an emulated Switch 1 / Switch 2 game's saves inside the shared NAND save root
/// (`.../nand/user/save/0000000000000000`): strictly replaces only `<profile_uuid>/<title_id>`
/// folders matching this title, refusing cross-title archives and never touching any other game.
fn restore_switch_saves(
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

    let current_targets = switch_title_save_dirs(saves_dir, title_id);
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
        let prof_dir = saves_dir.join(prof_name);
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
fn restore_rom_saves(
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
fn swap_files(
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

pub fn delete_save_backup(
    game: &GameEntry,
    backup_path: &Path,
) -> Result<Vec<SaveBackupInfo>, String> {
    let target_zip = ensure_inside_game_backups(game, backup_path)?;
    fs::remove_file(&target_zip).map_err(|e| format!("DELETE_FAILED|{}|{}", target_zip.display(), e))?;
    Ok(list_save_backups(game))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RomRef;

    const SHA: &str = "C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572";

    fn emulated(saves_dir: &Path, sha256: Option<&str>) -> GameEntry {
        let mut game = crate::emulation::library::entry_for(
            Path::new(r"C:\ROMS\Super Mario 64 (Europe).n64"),
            &crate::emulation::rom::RomHeader {
                internal_name: "SUPER MARIO 64".into(),
                crc1: 1,
                crc2: 2,
                game_code: "NSMP".into(),
            },
            "",
        );
        game.saves_dir = Some(saves_dir.to_string_lossy().into_owned());
        game.rom = Some(RomRef {
            path: r"C:\ROMS\Super Mario 64 (Europe).n64".into(),
            game_code: "NSMP".into(),
            sha256: sha256.map(String::from),
            ..Default::default()
        });
        game
    }

    #[test]
    fn an_emulated_game_s_backup_holds_only_its_rom_s_saves() {
        let dir = std::env::temp_dir().join(format!("mango-rom-saves-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mine = dir.join(format!("SUPER MARIO 64-{SHA}.eep"));
        fs::write(&mine, b"mario").unwrap();
        fs::write(dir.join("THE LEGEND OF ZELDA-74F9266F.sra"), b"zelda").unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();

        let game = emulated(&dir, Some(SHA));
        assert_eq!(rom_hash(&game).unwrap().as_deref(), Some(SHA));
        assert_eq!(rom_save_files(&dir, SHA), vec![mine]);
        // Another ROM's saves never count as this game's
        assert!(rom_save_files(&dir, "00").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_made_with_another_dump_of_the_rom_restores_nothing() {
        // gopher64 names the saves after the whole ROM, Mango's game after its header: patched or
        // dumped again, a ROM is the same game with other saves. They were deleted, and the
        // restore announced as done
        let dir = std::env::temp_dir().join(format!("mango-other-dump-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("saves");
        fs::create_dir_all(&saves).unwrap();
        let other = "A".repeat(64);
        let archive = dir.join("backup.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let name = format!("SUPER MARIO 64-{other}.eep");
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, b"30 hours").unwrap();
        zip.finish().unwrap();
        let mine = saves.join(format!("SUPER MARIO 64-{SHA}.eep"));
        fs::write(&mine, b"now").unwrap();

        let game = emulated(&saves, Some(SHA));
        let refused = restore_rom_saves(&game, &archive, &saves, SHA).unwrap_err();
        assert_eq!(refused, "BACKUP_OTHER_ROM");
        assert_eq!(fs::read(&mine).unwrap(), b"now");
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 1, "nothing left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A backup of Super Mario 64 made earlier: its cartridge save and its memory card.
    fn earlier_backup(dir: &Path) -> PathBuf {
        let archive = dir.join("backup.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for ext in ["eep", "mpk"] {
            let name = format!("SUPER MARIO 64-{SHA}.{ext}");
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, b"earlier").unwrap();
        }
        zip.finish().unwrap();
        archive
    }

    #[test]
    fn a_restore_that_fails_leaves_the_current_saves() {
        // The disk full, a file held by another program: the saves had been deleted before the
        // others were copied, and the player was left with a part of each
        let dir = std::env::temp_dir().join(format!("mango-restore-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("saves");
        fs::create_dir_all(&saves).unwrap();
        let archive = earlier_backup(&dir);
        let save = |ext: &str| saves.join(format!("SUPER MARIO 64-{SHA}.{ext}"));
        let game = emulated(&saves, Some(SHA));
        let restore = || restore_rom_saves(&game, &archive, &saves, SHA);

        // The second file cannot take its place: a folder is there
        fs::write(save("eep"), b"now").unwrap();
        fs::create_dir(save("mpk")).unwrap();
        assert!(restore().is_err());
        assert_eq!(fs::read(save("eep")).unwrap(), b"now");
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");

        // The second file is held, by the emulator for instance
        fs::remove_dir(save("mpk")).unwrap();
        fs::write(save("mpk"), b"now").unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new().read(true).share_mode(1).open(save("mpk")).unwrap();
            assert!(restore().unwrap_err().starts_with("SAVES_IN_USE|"));
            drop(held);
            for ext in ["eep", "mpk"] {
                assert_eq!(fs::read(save(ext)).unwrap(), b"now", "{ext}");
            }
            assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");
        }

        // Nothing in the way any more
        restore().unwrap();
        for ext in ["eep", "mpk"] {
            assert_eq!(fs::read(save(ext)).unwrap(), b"earlier", "{ext}");
        }
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_recomp_s_saves_are_restored_whole_or_not_at_all() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("mango-restore-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("save");
        fs::create_dir_all(saves.join("slots")).unwrap();
        let (one, two) = (saves.join("slots").join("1.sav"), saves.join("2.sav"));
        fs::write(&one, b"earlier").unwrap();
        let mut game = emulated(&saves, None);
        game.adapter = AdapterKind::RecompManifest;
        game.rom = None;
        game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
        let backup = PathBuf::from(create_save_backup(&game, None, false).unwrap().path);
        fs::write(&one, b"now").unwrap();
        fs::write(&two, b"now").unwrap();

        // Held by the game
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&two).unwrap();
        let refused = restore_save_backup(&game, &backup).unwrap_err();
        assert!(refused.starts_with("SAVES_IN_USE|"), "{refused}");
        drop(held);
        assert_eq!((fs::read(&one).unwrap(), fs::read(&two).unwrap()), (b"now".into(), b"now".into()));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing left behind");

        restore_save_backup(&game, &backup).unwrap();
        assert_eq!(fs::read(&one).unwrap(), b"earlier");
        assert!(!two.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing left behind");
        let _ = fs::remove_dir_all(game_backups_dir(&game.id));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_backup_that_cannot_read_a_folder_fails() {
        use std::os::windows::fs::OpenOptionsExt;
        // The folder was left out, and the backup said it was made
        let dir = std::env::temp_dir().join(format!("mango-unread-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("saves");
        fs::create_dir_all(saves.join("slots")).unwrap();
        fs::write(saves.join("1.sav"), b"one").unwrap();
        fs::write(saves.join("slots").join("2.sav"), b"two").unwrap();
        let mut game = emulated(&saves, None);
        game.adapter = AdapterKind::RecompManifest;
        game.rom = None;
        game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
        // Held by a program that shares it with nobody: it cannot be listed
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS, to open a folder
            .open(saves.join("slots"))
            .unwrap();
        let refused = create_save_backup(&game, None, false);
        drop(held);
        let refused = refused.map(|b| b.filename).unwrap_err();
        assert!(refused.starts_with("FOLDER_UNREADABLE|"), "{refused}");
        assert!(list_save_backups(&game).is_empty(), "no backup said to be made");
        let _ = fs::remove_dir_all(game_backups_dir(&game.id));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_is_made_only_if_it_can_be_restored() {
        // 25,001 files were backed up, then refused by the restore: what one takes, the other does
        let dir = std::env::temp_dir().join(format!("mango-limits-{}", uuid::Uuid::new_v4()));
        let saves = dir.join("saves");
        fs::create_dir_all(saves.join("slots")).unwrap();
        fs::create_dir_all(saves.join("empty")).unwrap();
        for (rel, text) in [("a.sav", "aaa"), ("b.sav", "bbb"), ("slots/c.sav", "ccc")] {
            fs::write(saves.join(rel), text).unwrap();
        }
        let mut game = emulated(&saves, None);
        game.adapter = AdapterKind::RecompManifest;
        game.rom = None;
        game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
        // Three files and an empty folder, nine bytes
        let just = Limits { files: 4, bytes: 9 };
        let made = create_backup_within(&game, None, false, just).unwrap();
        extract_backup_to_staging(Path::new(&made.path), &dir.join("staging"), just).unwrap();
        let few = Limits { files: 3, ..just };
        assert_eq!(create_backup_within(&game, None, false, few).map(|b| b.filename).unwrap_err(), "BACKUP_TOO_MANY_FILES|3");
        let small = Limits { bytes: 8, ..just };
        assert_eq!(create_backup_within(&game, None, false, small).map(|b| b.filename).unwrap_err(), "BACKUP_TOO_LARGE");
        assert_eq!(list_save_backups(&game).len(), 1, "only the first one");
        let _ = fs::remove_dir_all(game_backups_dir(&game.id));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_s_note_keeps_its_accents() {
        assert_eq!(sanitize_label("Après le château"), "Après-le-château");
        assert_eq!(sanitize_label(r" a\b/c:d*e? "), "a_b_c_d_e");
        assert_eq!(sanitize_label("../.."), "snapshot");
        let dir = std::env::temp_dir().join(format!("mango-note-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = unique_backup_path(&dir, "20261211-160000-000", "manual", &sanitize_label("Après le château"));
        fs::write(&path, b"zip").unwrap();
        assert_eq!(parse_backup_info(&path).unwrap().label, "Après le château");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recomp_keeps_its_whole_saves_folder() {
        let mut game = emulated(Path::new(r"C:\saves"), None);
        game.adapter = AdapterKind::RecompManifest;
        assert_eq!(rom_hash(&game).unwrap(), None);
    }

    #[test]
    fn a_backup_s_entry_count_is_read_before_its_directory() {
        // As for releases (NET-11): the zip crate built a record for each entry declared
        let dir = std::env::temp_dir().join(format!("mango-backup-zip-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        // An end record declaring 25,001 entries, with no directory behind it
        let mut zip = vec![7u8; 100];
        zip.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        zip.extend_from_slice(&25_001u16.to_le_bytes());
        zip.extend_from_slice(&25_001u16.to_le_bytes());
        zip.extend_from_slice(&[0; 10]);
        let archive = dir.join("backup.zip");
        fs::write(&archive, &zip).unwrap();
        let refused = extract_backup_to_staging(&archive, &dir.join("staging"), RESTORABLE).unwrap_err();
        assert_eq!(refused, "ZIP_TOO_MANY_FILES|25000");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backups_follow_a_game_to_its_new_id() {
        let root = std::env::temp_dir().join(format!("mango-adopt-{}", uuid::Uuid::new_v4()));
        for (id, name) in [("game-old", "1.zip"), ("game-old", "2.zip"), ("game-new", "2.zip")] {
            fs::create_dir_all(root.join(id)).unwrap();
            fs::write(root.join(id).join(name), id).unwrap();
        }
        adopt_in(&root, "game-old", "game-new");
        let read = |name: &str| fs::read_to_string(root.join(name)).ok();
        assert_eq!(read("game-new/1.zip").as_deref(), Some("game-old"));
        // Never over another one, which keeps its name
        assert_eq!(read("game-new/2.zip").as_deref(), Some("game-new"));
        assert_eq!(read("game-old/2.zip").as_deref(), Some("game-old"));
        adopt_in(&root, "game-none", "game-empty");
        assert!(!root.join("game-empty").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_emulated_game_without_its_rom_says_so() {
        let game = emulated(Path::new(r"C:\saves"), None);
        let err = rom_hash(&game).unwrap_err();
        assert!(err.starts_with("EMU_ROM_MISSING|"), "{err}");
    }

    #[test]
    fn multi_folder_saves_like_savage_wind_are_backed_up_and_restored_atomically() {
        // R2-DATA-03: Savage Wind declares save, save-profiles and save_profile.txt beside each other
        let root = std::env::temp_dir().join(format!("mango-multi-saves-{}", uuid::Uuid::new_v4()));
        let game_dir = root.join("Savage Wind");
        let put = |rel: &str, text: &str| {
            let p = game_dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        let exe_name = crate::system::test_kit::exe("savagewind");
        put(&exe_name, std::str::from_utf8(crate::system::test_kit::PROGRAM).unwrap_or("MZ"));
        put("save/slot0.sav", "default-v1");
        put("save-profiles/Lea/slot0.sav", "lea-120h");
        put("save_profile.txt", "Lea");
        put(
            "recomplauncher.json",
            &serde_json::json!({
                "format": 1,
                "repo": "Revivedx/SavageWindRecomp",
                "start": { "program": [exe_name] },
                "saves": ["{install}/save", "{install}/save-profiles", "{install}/save_profile.txt"]
            })
            .to_string(),
        );

        let entry = crate::scanner::scan_single_folder(&game_dir).unwrap();
        assert_eq!(entry.saves_dir.as_deref(), Some(game_dir.join("save").to_string_lossy().as_ref()));
        assert_eq!(entry.extra_saves_paths.len(), 2);

        let made = create_save_backup(&entry, Some("before-ganon"), false).unwrap();
        let archive = zip::ZipArchive::new(fs::File::open(&made.path).unwrap()).unwrap();
        let mut names: Vec<String> = archive.file_names().map(String::from).collect();
        names.sort();
        assert_eq!(
            names,
            ["save-profiles/Lea/slot0.sav", "save/slot0.sav", "save_profile.txt"]
        );
        drop(archive);

        // Mutate all three locations, then restore atomically
        put("save/slot0.sav", "default-v2");
        put("save-profiles/Lea/slot0.sav", "lea-corrupted");
        put("save_profile.txt", "Default");

        // Rollback check on Windows: if one extra save file is held open, nothing changes
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(game_dir.join("save-profiles/Lea/slot0.sav"))
                .unwrap();
            let err = restore_save_backup(&entry, Path::new(&made.path)).unwrap_err();
            assert!(err.starts_with("SAVES_IN_USE|"), "{err}");
            drop(held);
            assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "default-v2");
            assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-corrupted");
            assert_eq!(fs::read_to_string(game_dir.join("save_profile.txt")).unwrap(), "Default");
        }

        restore_save_backup(&entry, Path::new(&made.path)).unwrap();
        assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "default-v1");
        assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-120h");
        assert_eq!(fs::read_to_string(game_dir.join("save_profile.txt")).unwrap(), "Lea");

        // Older flat backup (pre-0.7.7) still restores cleanly into `save/` without touching siblings
        let legacy_zip = game_backups_dir(&entry.id).join("20261201-000000-000_manual_legacy.zip");
        {
            let mut zw = zip::ZipWriter::new(fs::File::create(&legacy_zip).unwrap());
            zw.start_file("slot0.sav", SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zw, b"legacy-flat").unwrap();
            zw.finish().unwrap();
        }
        restore_save_backup(&entry, &legacy_zip).unwrap();
        assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "legacy-flat");
        assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-120h");

        let _ = fs::remove_dir_all(game_backups_dir(&entry.id));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn switch_nand_backups_and_restores_are_isolated_by_title_id() {
        // BLUE-BE-01: Two Switch 2 games share the same portable NAND save root; backing up or
        // restoring Title A must never capture, alter, or delete Title B's saves.
        let root = std::env::temp_dir().join(format!("mango-sw2-saves-{}", uuid::Uuid::new_v4()));
        let nand_root = root.join("user/nand/user/save/0000000000000000");
        let profile = "11223344556677889900AABBCCDDEEFF";
        let device = "00000000000000000000000000000000";
        let tid_a = "040074A01BF12000";
        let tid_b = "0400C3F00006E000";

        let put = |rel: &str, bytes: &[u8]| {
            let p = nand_root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, bytes).unwrap();
        };
        put(&format!("{profile}/{tid_a}/save.dat"), b"dkb-v1");
        put(&format!("{device}/{tid_a}/device.bin"), b"dkb-dev-v1");
        put(&format!("{profile}/{tid_b}/kart.dat"), b"mkw-v1");
        put(&format!("{device}/{tid_b}/kart_dev.bin"), b"mkw-dev-v1");

        let mk_sw2 = |id: &str, tid: &str| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "name": id,
                "platform": "Switch 2",
                "adapter": "emulated",
                "install_dir": root,
                "data_dir": root.join("user"),
                "exe_path": root.join("lichii.exe"),
                "launch_args": [],
                "launch_env": {},
                "saves_dir": nand_root,
                "accent_color": "#E60012",
                "playtime_seconds": 0,
                "settings_schema": [],
                "prepare_args": [],
                "manual": false,
                "hidden": false,
                "rom": {
                    "path": root.join(format!("{tid}.nsp")),
                    "game_code": tid,
                    "crc32": "",
                    "sha1": "",
                    "sha256": ""
                }
            }))
            .unwrap()
        };

        let game_a = mk_sw2("sw2-test-dkb", tid_a);
        let game_b = mk_sw2("sw2-test-mkw", tid_b);

        let backup_a = create_save_backup(&game_a, Some("before-boss"), false).unwrap();
        let archive = zip::ZipArchive::new(fs::File::open(&backup_a.path).unwrap()).unwrap();
        let mut entries: Vec<String> = archive.file_names().map(String::from).collect();
        entries.sort();
        assert_eq!(
            entries,
            vec![
                format!("{device}/{tid_a}/device.bin"),
                format!("{profile}/{tid_a}/save.dat"),
            ]
        );
        drop(archive);

        // Mutate both titles after backup
        put(&format!("{profile}/{tid_a}/save.dat"), b"dkb-v2");
        put(&format!("{device}/{tid_a}/device.bin"), b"dkb-dev-v2");
        put(&format!("{profile}/{tid_b}/kart.dat"), b"mkw-v2-progress");
        put(&format!("{device}/{tid_b}/kart_dev.bin"), b"mkw-dev-v2");

        // Restoring Game A reverts only Game A; Game B stays bit-for-bit untouched
        restore_save_backup(&game_a, Path::new(&backup_a.path)).unwrap();
        assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_a}/save.dat"))).unwrap(), b"dkb-v1");
        assert_eq!(fs::read(nand_root.join(format!("{device}/{tid_a}/device.bin"))).unwrap(), b"dkb-dev-v1");
        assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_b}/kart.dat"))).unwrap(), b"mkw-v2-progress");
        assert_eq!(fs::read(nand_root.join(format!("{device}/{tid_b}/kart_dev.bin"))).unwrap(), b"mkw-dev-v2");

        // Cross-game backup path is refused by folder confinement AND cross-title archive is
        // rejected with BACKUP_OTHER_ROM without touching Game B.
        let err_path = restore_save_backup(&game_b, Path::new(&backup_a.path)).unwrap_err();
        assert_eq!(err_path, "BACKUP_PATH_REFUSED");
        let err_tid = restore_from_verified_zip(&game_b, Path::new(&backup_a.path)).unwrap_err();
        assert_eq!(err_tid, "BACKUP_OTHER_ROM");
        assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_b}/kart.dat"))).unwrap(), b"mkw-v2-progress");

        let _ = fs::remove_dir_all(game_backups_dir(&game_a.id));
        let _ = fs::remove_dir_all(game_backups_dir(&game_b.id));
        let _ = fs::remove_dir_all(&root);
    }
}
