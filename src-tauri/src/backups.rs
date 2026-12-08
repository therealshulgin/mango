use crate::config::backups_dir;
use crate::models::{GameEntry, SaveBackupInfo};
use chrono::{DateTime, Local, Utc};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

const MAX_BACKUP_ZIP_FILES: usize = 25_000;
const MAX_BACKUP_ZIP_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB

fn sanitize_game_id(raw: &str) -> String {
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

fn sanitize_label(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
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
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
        .any(|e| !e.path_is_symlink() && e.file_type().is_file())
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

pub fn create_save_backup(
    game: &GameEntry,
    label: Option<&str>,
    auto_created: bool,
) -> Result<SaveBackupInfo, String> {
    let saves_str = game
        .saves_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("NO_SAVES_DIR")?;
    let saves_dir = Path::new(saves_str);

    if !has_any_files(saves_dir) {
        return Err("NO_SAVE_FILES".into());
    }

    let out_dir = game_backups_dir(&game.id);
    let stamp = Local::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let kind = if auto_created { "auto" } else { "manual" };
    let clean_label =
        sanitize_label(label.unwrap_or(if auto_created { "auto" } else { "backup" }));
    let zip_path = unique_backup_path(&out_dir, &stamp, kind, &clean_label);
    let tmp_zip = out_dir.join(format!(
        ".{}.mango.tmp",
        uuid::Uuid::new_v4().simple()
    ));

    let write_res = (|| -> Result<(), String> {
        let file = fs::File::create(&tmp_zip).map_err(|e| e.to_string())?;
        let mut zip_writer = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for entry in WalkDir::new(saves_dir).follow_links(false).into_iter().flatten() {
            if entry.path_is_symlink() {
                continue;
            }
            let rel = match entry.path().strip_prefix(saves_dir) {
                Ok(r) if !r.as_os_str().is_empty() => r,
                _ => continue,
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if entry.file_type().is_dir() {
                let is_empty = fs::read_dir(entry.path())
                    .ok()
                    .map(|mut it| it.next().is_none())
                    .unwrap_or(false);
                if is_empty {
                    zip_writer
                        .add_directory(format!("{}/", rel_str.trim_end_matches('/')), options)
                        .map_err(|e| e.to_string())?;
                }
                continue;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            zip_writer
                .start_file(&rel_str, options)
                .map_err(|e| e.to_string())?;
            let mut f = fs::File::open(entry.path()).map_err(|e| e.to_string())?;
            std::io::copy(&mut f, &mut zip_writer).map_err(|e| e.to_string())?;
        }

        let out_file = zip_writer.finish().map_err(|e| e.to_string())?;
        let _ = out_file.sync_all();
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_zip);
        return Err(e);
    }

    if let Err(e) = fs::rename(&tmp_zip, &zip_path) {
        let _ = fs::remove_file(&tmp_zip);
        return Err(e.to_string());
    }

    parse_backup_info(&zip_path).ok_or_else(|| "Échec de lecture du backup créé.".into())
}

fn ensure_inside_game_backups(game: &GameEntry, backup_path: &Path) -> Result<PathBuf, String> {
    let root = game_backups_dir(&game.id)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let target = backup_path
        .canonicalize()
        .map_err(|_| "Fichier de sauvegarde introuvable.".to_string())?;
    if !target.starts_with(&root) || !target.is_file() {
        return Err("Chemin de sauvegarde non autorisé.".into());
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

fn extract_backup_to_staging(zip_path: &Path, staging_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(staging_dir).map_err(|e| e.to_string())?;
    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide : {}", e))?;

    if archive.len() > MAX_BACKUP_ZIP_FILES {
        return Err(format!(
            "Archive de sauvegarde refusée : trop d'entrées ({} > {}).",
            archive.len(),
            MAX_BACKUP_ZIP_FILES
        ));
    }

    let mut total_written: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_symlink() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err("Archive de sauvegarde refusée : chemin relatif non sécurisé.".into());
        };
        let out_path = staging_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let remaining = MAX_BACKUP_ZIP_BYTES.saturating_sub(total_written);
            let mut limited = entry.take(remaining.saturating_add(1));
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
            total_written = total_written.saturating_add(n);
            if total_written > MAX_BACKUP_ZIP_BYTES {
                return Err(
                    "Archive de sauvegarde refusée : taille décompressée maximale dépassée.".into(),
                );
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
    let saves_str = game
        .saves_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("NO_SAVES_DIR")?;
    let saves_dir = Path::new(saves_str);

    let saves_parent = saves_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or("Dossier de sauvegardes invalide (racine de lecteur refusée).")?;
    let saves_name = saves_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or("Nom de dossier de sauvegardes invalide.")?;

    fs::create_dir_all(saves_parent).map_err(|e| e.to_string())?;

    // 1. Extract & validate the entire archive into an adjacent staging folder BEFORE touching saves_dir
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging_dir = saves_parent.join(format!(".{}.restore-staging-{}", saves_name, nonce));
    if let Err(e) = extract_backup_to_staging(&target_zip, &staging_dir) {
        remove_dir_clean(&staging_dir);
        return Err(e);
    }

    // 2. Mandatory pre-restore snapshot: abort immediately if current saves cannot be backed up safely
    if has_any_files(saves_dir) {
        if let Err(e) = create_save_backup(game, Some("pre-restore"), true) {
            remove_dir_clean(&staging_dir);
            return Err(format!(
                "Restauration annulée : impossible de créer le backup de sécurité pre-restore ({})",
                e
            ));
        }
    }

    // 3. Atomic directory swap with automatic rollback if anything fails
    if saves_dir.exists() {
        let old_dir = saves_parent.join(format!(".{}.restore-old-{}", saves_name, nonce));
        if let Err(e) = fs::rename(saves_dir, &old_dir) {
            remove_dir_clean(&staging_dir);
            return Err(format!(
                "Impossible de remplacer le dossier de sauvegardes (ferme le jeu s'il est ouvert) : {}",
                e
            ));
        }
        if let Err(e) = fs::rename(&staging_dir, saves_dir) {
            let _ = fs::rename(&old_dir, saves_dir);
            remove_dir_clean(&staging_dir);
            return Err(format!("Échec de la permutation des sauvegardes : {}", e));
        }
        remove_dir_clean(&old_dir);
    } else if let Err(e) = fs::rename(&staging_dir, saves_dir) {
        remove_dir_clean(&staging_dir);
        return Err(format!("Échec de l'installation des sauvegardes : {}", e));
    }

    Ok(list_save_backups(game))
}

pub fn delete_save_backup(
    game: &GameEntry,
    backup_path: &Path,
) -> Result<Vec<SaveBackupInfo>, String> {
    let target_zip = ensure_inside_game_backups(game, backup_path)?;
    fs::remove_file(&target_zip).map_err(|e| format!("Suppression échouée : {}", e))?;
    Ok(list_save_backups(game))
}
