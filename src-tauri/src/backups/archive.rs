//! A backup's archive: written from a game's saves, and read back into a staging folder, within what a restore takes.

use super::*;

pub(super) fn write_backup_zip_within(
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

pub(super) fn create_backup_within(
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
    let made = parse_backup_info(&zip_path).ok_or("BACKUP_UNREADABLE")?;
    if auto_created {
        leave_the_latest(&out_dir);
    }
    Ok(made)
}

/// The copies Mango made by itself of one game's saves, the last ones. The player's own are theirs to delete.
const AUTOMATIC_KEPT: usize = 10;

fn leave_the_latest(dir: &Path) {
    let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut automatic: Vec<SaveBackupInfo> =
        files.filter_map(|path| parse_backup_info(&path)).filter(|copy| copy.auto_created).collect();
    // Named after the day: the latest last
    automatic.sort_by(|a, b| a.filename.cmp(&b.filename));
    let extra = automatic.len().saturating_sub(AUTOMATIC_KEPT);
    for old in &automatic[..extra] {
        let _ = fs::remove_file(dir.join(&old.filename));
    }
}

pub(super) fn extract_backup_to_staging(zip_path: &Path, staging_dir: &Path, limits: Limits) -> Result<(), String> {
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

