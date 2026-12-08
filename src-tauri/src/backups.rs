use crate::config::backups_dir;
use crate::models::{GameEntry, SaveBackupInfo};
use chrono::{DateTime, Local, Utc};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;

pub fn game_backups_dir(game_id: &str) -> PathBuf {
    let dir = backups_dir().join(game_id);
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
        .into_iter()
        .flatten()
        .any(|e| e.file_type().is_file())
}

fn parse_backup_info(path: &Path) -> Option<SaveBackupInfo> {
    let meta = fs::metadata(path).ok()?;
    let filename = path.file_name()?.to_string_lossy().to_string();
    if !filename.to_lowercase().ends_with(".zip") {
        return None;
    }
    let stem = filename.strip_suffix(".zip").unwrap_or(&filename);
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
    let dir = backups_dir().join(&game.id);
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
    let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
    let kind = if auto_created { "auto" } else { "manual" };
    let clean_label = sanitize_label(label.unwrap_or(if auto_created { "auto" } else { "backup" }));
    let filename = format!("{}_{}_{}.zip", stamp, kind, clean_label);
    let zip_path = out_dir.join(&filename);

    let file = fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut zip_writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut buf = Vec::new();
    for entry in WalkDir::new(saves_dir).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = match entry.path().strip_prefix(saves_dir) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        zip_writer
            .start_file(&rel_str, options)
            .map_err(|e| e.to_string())?;
        buf.clear();
        let mut f = fs::File::open(entry.path()).map_err(|e| e.to_string())?;
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        zip_writer.write_all(&buf).map_err(|e| e.to_string())?;
    }

    zip_writer.finish().map_err(|e| e.to_string())?;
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

    // Always snapshot current saves first so a restore can never lose progress
    if has_any_files(saves_dir) {
        let _ = create_save_backup(game, Some("pre-restore"), true);
    }

    fs::create_dir_all(saves_dir).map_err(|e| e.to_string())?;

    // Clear current contents of saves_dir cleanly before restoring
    if let Ok(entries) = fs::read_dir(saves_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }

    let file = fs::File::open(&target_zip).map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide : {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = saves_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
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
