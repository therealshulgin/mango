//! The player's own keys and firmware: where each emulator keeps them, and taken from the player's folders.

use super::*;

/// Checks whether `prod.keys` is present in `<user_dir>/keys/`.
pub fn has_keys(user_dir: &Path) -> bool {
    user_dir.join("keys").join("prod.keys").is_file()
}

/// Folder where Switch decryption keys live (`<user_dir>/keys`).
pub fn keys_dir(user_dir: &Path) -> PathBuf {
    user_dir.join("keys")
}

/// Folder where Switch registered firmware NCAs live (`<user_dir>/nand/system/Contents/registered`).
pub fn firmware_dir(user_dir: &Path) -> PathBuf {
    user_dir
        .join("nand")
        .join("system")
        .join("Contents")
        .join("registered")
}

/// Counts registered firmware entries (`.nca` files or subdirectories) in `<user_dir>/nand/system/Contents/registered/`.
pub fn firmware_count(user_dir: &Path) -> usize {
    fs::read_dir(firmware_dir(user_dir))
        .ok()
        .map(|entries| entries.flatten().count())
        .unwrap_or(0)
}

/// Checks whether at least one firmware `.nca` is registered in `<user_dir>/nand/system/Contents/registered/`.
pub fn has_firmware(user_dir: &Path) -> bool {
    firmware_count(user_dir) > 0
}


/// Auto-syncs missing Switch keys (`prod.keys`, `title.keys`, `console.keys`, `key_retail.bin`)
/// and firmware NCAs into `<user_dir>` from `dump_dirs` (recursively, including firmware `.zip`
/// archives) or existing emulator installs in AppData. Never overwrites existing files.
pub fn sync_keys_and_firmware(user_dir: &Path, dump_dirs: &[String], prefer_appdata_dir: &str) {
    let dest_keys = keys_dir(user_dir);
    let _ = fs::create_dir_all(&dest_keys);

    let key_files = ["prod.keys", "title.keys", "console.keys", "key_retail.bin"];
    let mut key_sources: Vec<PathBuf> = Vec::new();

    if let Some(appdata) = dirs::config_dir() {
        // Preferred emulator's own AppData first (e.g. %APPDATA%\lichii or %APPDATA%\eden)
        key_sources.push(appdata.join(prefer_appdata_dir).join("keys"));
        for (folder, sub) in [
            ("lichii", "keys"),
            ("eden", "keys"),
            ("Ryujinx", "system"),
            ("citron", "keys"),
            ("sudachi", "keys"),
            ("suyu", "keys"),
            ("yuzu", "keys"),
        ] {
            let p = appdata.join(folder).join(sub);
            if !key_sources.contains(&p) {
                key_sources.push(p);
            }
        }
    }
    for dir in dump_dirs {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            key_sources.push(p.clone());
            key_sources.push(p.join("keys"));
        }
    }

    // Collect nested key files in dump_dirs (bounded depth/entry walk) if any key is still missing
    let mut nested_keys: HashMap<String, PathBuf> = HashMap::new();
    for name in key_files {
        let target = dest_keys.join(name);
        if target.is_file() {
            continue;
        }
        let mut copied = false;
        for src_dir in &key_sources {
            let candidate = src_dir.join(name);
            if candidate.is_file() {
                if fs::copy(&candidate, &target).is_ok() {
                    copied = true;
                }
                break;
            }
        }
        if !copied && nested_keys.is_empty() {
            nested_keys = find_keys_in_dump_dirs(dump_dirs, &key_files);
        }
        if !copied {
            if let Some(found) = nested_keys.get(name) {
                let _ = fs::copy(found, &target);
            }
        }
    }

    // Firmware NCAs: copy once from existing Lichii/Eden/yuzu NAND or dump folders / firmware zips
    if !has_firmware(user_dir) {
        let dest_fw = firmware_dir(user_dir);
        let mut fw_sources: Vec<PathBuf> = Vec::new();
        if let Some(appdata) = dirs::config_dir() {
            fw_sources.push(
                appdata
                    .join(prefer_appdata_dir)
                    .join("nand")
                    .join("system")
                    .join("Contents")
                    .join("registered"),
            );
            for folder in ["lichii", "eden", "citron", "sudachi", "suyu", "yuzu"] {
                let p = appdata
                    .join(folder)
                    .join("nand")
                    .join("system")
                    .join("Contents")
                    .join("registered");
                if !fw_sources.contains(&p) {
                    fw_sources.push(p);
                }
            }
        }
        for src in fw_sources {
            if copy_firmware_dir(&src, &dest_fw) {
                return;
            }
        }
        // Fallback: inspect configured dump_dirs for an extracted firmware folder or firmware `.zip`
        sync_firmware_from_dump_dirs(dump_dirs, &dest_fw);
    }
}

pub(super) fn find_keys_in_dump_dirs(dump_dirs: &[String], key_files: &[&str]) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    let mut visited = 0usize;
    for dir in dump_dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).max_depth(4).into_iter().flatten() {
            visited += 1;
            if visited > 5_000 {
                return found;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy();
            for &wanted in key_files {
                if name.eq_ignore_ascii_case(wanted) && !found.contains_key(wanted) {
                    found.insert(wanted.to_string(), entry.path().to_path_buf());
                }
            }
            if found.len() == key_files.len() {
                return found;
            }
        }
    }
    found
}

pub(super) const MAX_FIRMWARE_FILES: usize = 2_000;
pub(super) const MAX_FIRMWARE_SCAN_ENTRIES: usize = 10_000;
pub(super) const MAX_FIRMWARE_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;

/// Copies valid `.nca` files (and HOS `<safe>.nca/00` directories) from `src` into `staging`
/// with strict symlink rejection, Windows device-name filtering, entry/size caps, and fail-closed
/// copy error handling.
pub(super) fn stage_firmware_dir(src: &Path, staging: &Path, require_min: usize) -> bool {
    let Ok(src_meta) = fs::symlink_metadata(src) else {
        return false;
    };
    if src_meta.file_type().is_symlink() || !src_meta.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(src) else {
        return false;
    };
    if fs::create_dir_all(staging).is_err() {
        return false;
    }
    let mut visited = 0usize;
    let mut copied = 0usize;
    let mut total = 0u64;
    let mut seen_lower = std::collections::HashSet::new();

    for entry in entries.flatten() {
        visited += 1;
        if visited > MAX_FIRMWARE_SCAN_ENTRIES {
            return false;
        }
        let p = entry.path();
        let Ok(em) = fs::symlink_metadata(&p) else {
            continue;
        };
        if em.file_type().is_symlink() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().into_owned();
        if !is_safe_nca_filename(&fname) {
            continue;
        }
        if !seen_lower.insert(fname.to_ascii_lowercase()) {
            continue;
        }
        if copied >= MAX_FIRMWARE_FILES {
            return false;
        }
        if em.is_file() {
            if total.saturating_add(em.len()) > MAX_FIRMWARE_TOTAL_BYTES {
                return false;
            }
            let Ok(written) = fs::copy(&p, staging.join(&fname)) else {
                return false;
            };
            if total.saturating_add(written) > MAX_FIRMWARE_TOTAL_BYTES {
                return false;
            }
            total = total.saturating_add(written);
            copied += 1;
        } else if em.is_dir() {
            // HOS registered NAND format: `<hash>.nca/00` regular file inside `<hash>.nca/` folder
            let inner = p.join("00");
            let Ok(im) = fs::symlink_metadata(&inner) else {
                continue;
            };
            if im.file_type().is_symlink() || !im.is_file() {
                continue;
            }
            if total.saturating_add(im.len()) > MAX_FIRMWARE_TOTAL_BYTES {
                return false;
            }
            let dst_sub = staging.join(&fname);
            if fs::create_dir_all(&dst_sub).is_err() {
                return false;
            }
            let Ok(written) = fs::copy(&inner, dst_sub.join("00")) else {
                return false;
            };
            if total.saturating_add(written) > MAX_FIRMWARE_TOTAL_BYTES {
                return false;
            }
            total = total.saturating_add(written);
            copied += 1;
        }
    }
    copied >= require_min
}

/// Atomically swaps a fully populated `staging` folder into `dest_fw`, refusing symlinks and
/// retrying renames on transient Windows file locks.
pub(super) fn swap_staging_into_firmware_dir(staging: &Path, dest_fw: &Path) -> Result<usize, String> {
    let parent = dest_fw
        .parent()
        .ok_or_else(|| format!("PATH_INVALID|{}", dest_fw.display()))?;
    if fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_dir_all(staging);
        return Err("PATH_NOT_ALLOWED".into());
    }
    if fs::symlink_metadata(dest_fw).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_dir_all(staging);
        return Err("PATH_NOT_ALLOWED".into());
    }
    let count = fs::read_dir(staging)
        .ok()
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let aside = parent.join(format!(".fw-old-{nonce}"));
    let had_old = fs::symlink_metadata(dest_fw).is_ok();
    if had_old {
        if let Err(e) = crate::guards::retrying(|| fs::rename(dest_fw, &aside)) {
            let _ = fs::remove_dir_all(staging);
            return Err(format!("FILE_IN_USE|{}|{e}", dest_fw.display()));
        }
    }
    if let Err(e) = crate::guards::retrying(|| fs::rename(staging, dest_fw)) {
        if had_old {
            let _ = crate::guards::retrying(|| fs::rename(&aside, dest_fw));
        }
        let _ = fs::remove_dir_all(staging);
        return Err(format!("FILE_WRITE_FAILED|{}|{e}", dest_fw.display()));
    }
    if had_old {
        let _ = fs::remove_dir_all(&aside);
    }
    Ok(count)
}

pub(super) fn copy_firmware_dir(src: &Path, dest_fw: &Path) -> bool {
    let Some(parent) = dest_fw.parent() else {
        return false;
    };
    if fs::create_dir_all(parent).is_err() {
        return false;
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging = parent.join(format!(".fw-stage-{nonce}"));
    if !stage_firmware_dir(src, &staging, 1) {
        let _ = fs::remove_dir_all(&staging);
        return false;
    }
    swap_staging_into_firmware_dir(&staging, dest_fw).is_ok()
}

pub(super) fn is_safe_nca_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".nca")
        && lower.len() > 4
        && lower.len() <= 128
        && !name.contains(['/', '\\', '\0'])
        && !crate::guards::is_device_name(name)
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub(super) fn looks_like_firmware_dir(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut ncas = 0usize;
    for entry in entries.flatten().take(128) {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(".nca") {
            ncas += 1;
            if ncas >= 20 {
                return true;
            }
        }
    }
    false
}

/// Extracts `.nca` entries from a Switch firmware `.zip` archive into `dest_fw` (strictly
/// flat-named, no path traversal, pre-counted <= 2 000 entries and streamed via `Read::take`
/// bounded to 1 GiB actual written bytes). Fails closed on any entry/copy/cap error so a partial
/// extraction is never reported as success.
pub(crate) fn extract_firmware_zip(zip_path: &Path, dest_fw: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = fs::File::open(zip_path) else {
        return false;
    };
    let Ok(declared) = crate::updater::declared_zip_entries(&mut file) else {
        return false;
    };
    if declared > MAX_FIRMWARE_FILES as u64 {
        return false;
    }
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    if archive.len() > MAX_FIRMWARE_FILES {
        return false;
    }
    let mut nca_indices: Vec<(usize, String)> = Vec::new();
    let mut seen_lower = std::collections::HashSet::new();
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index(i) else {
            return false;
        };
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let Some(fname) = Path::new(entry.name()).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_safe_nca_filename(fname) && seen_lower.insert(fname.to_ascii_lowercase()) {
            nca_indices.push((i, fname.to_string()));
        }
    }
    if nca_indices.len() < 20 {
        return false;
    }
    if fs::create_dir_all(dest_fw).is_err() {
        return false;
    }
    let mut total = 0u64;
    let mut extracted = 0usize;
    let expected = nca_indices.len();
    for (idx, fname) in nca_indices {
        let dst = dest_fw.join(&fname);
        let Ok(mut entry) = archive.by_index(idx) else {
            return false;
        };
        let remaining = MAX_FIRMWARE_TOTAL_BYTES.saturating_sub(total);
        let mut limited = (&mut entry).take(remaining.saturating_add(1));
        let Ok(mut out) = fs::File::create(&dst) else {
            return false;
        };
        match std::io::copy(&mut limited, &mut out) {
            Ok(n) if total.saturating_add(n) <= MAX_FIRMWARE_TOTAL_BYTES => {
                total = total.saturating_add(n);
                extracted += 1;
            }
            _ => {
                drop(out);
                let _ = fs::remove_file(&dst);
                return false;
            }
        }
    }
    extracted == expected && extracted >= 20
}

pub(super) fn firmware_version_key(path: &Path) -> Vec<u32> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut nums = Vec::new();
    let mut cur: Option<u32> = None;
    for ch in name.chars() {
        if let Some(d) = ch.to_digit(10) {
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else if let Some(n) = cur.take() {
            nums.push(n);
        }
    }
    if let Some(n) = cur {
        nums.push(n);
    }
    nums
}

pub(super) fn sync_firmware_from_dump_dirs(dump_dirs: &[String], dest_fw: &Path) {
    let mut visited = 0usize;
    let mut zips: Vec<PathBuf> = Vec::new();
    for dir in dump_dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).max_depth(4).into_iter().flatten() {
            visited += 1;
            if visited > 5_000 {
                break;
            }
            let p = entry.path();
            if entry.file_type().is_dir() && looks_like_firmware_dir(p) {
                if copy_firmware_dir(p, dest_fw) {
                    return;
                }
            } else if entry.file_type().is_file() {
                let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if lower.ends_with(".zip") && (lower.contains("firmware") || lower.contains("fw")) {
                    zips.push(p.to_path_buf());
                }
            }
        }
    }
    // Prefer highest numeric firmware version (e.g. Firmware 20.0.1.zip > Firmware 9.2.0.zip)
    zips.sort_by(|a, b| firmware_version_key(a).cmp(&firmware_version_key(b)).then_with(|| a.cmp(b)));
    let Some(parent) = dest_fw.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    for zip_path in zips.into_iter().rev() {
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let staging = parent.join(format!(".fw-stage-{nonce}"));
        if extract_firmware_zip(&zip_path, &staging)
            && swap_staging_into_firmware_dir(&staging, dest_fw).is_ok()
        {
            return;
        }
        let _ = fs::remove_dir_all(&staging);
    }
}

pub(super) fn read_bounded_key_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = fs::File::open(path)
        .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", path.display()))?;
    if bytes.is_empty() || bytes.len() as u64 > max_bytes {
        return Err("INVALID_REQUEST".into());
    }
    Ok(bytes)
}

pub(super) fn valid_key_file_bytes(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    text.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return false;
        }
        trimmed
            .split_once('=')
            .is_some_and(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
    })
}

/// Imports a player-selected `prod.keys`, `title.keys`, or `console.keys` file into
/// `dest_user/keys/`, also copying a valid sibling `title.keys` (only if not already present)
/// when importing `prod.keys`. Refuses UNC paths, symlinks, arbitrary filenames, and invalid files.
/// Returns `(canonical_target_name, imported_file_count)`.
pub(crate) fn import_keys_file_named(
    source: &Path,
    dest_user: &Path,
) -> Result<(&'static str, usize), String> {
    const MAX_KEYS_BYTES: u64 = 1024 * 1024; // 1 MiB
    if is_unc_path(source) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let meta = fs::symlink_metadata(source).map_err(|_| "FILE_NOT_FOUND".to_string())?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let fname = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "INVALID_REQUEST".to_string())?;
    let target_name: &'static str = if fname.eq_ignore_ascii_case("prod.keys") {
        "prod.keys"
    } else if fname.eq_ignore_ascii_case("title.keys") {
        "title.keys"
    } else if fname.eq_ignore_ascii_case("console.keys") {
        "console.keys"
    } else {
        return Err("INVALID_REQUEST".into());
    };
    let bytes = read_bounded_key_file(source, MAX_KEYS_BYTES)?;
    if !valid_key_file_bytes(&bytes) {
        return Err("INVALID_REQUEST".into());
    }

    let dst_dir = keys_dir(dest_user);
    if fs::symlink_metadata(&dst_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let dst_file = dst_dir.join(target_name);
    if fs::symlink_metadata(&dst_file).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    crate::config::write_atomic(&dst_file, &bytes)?;
    let mut imported = 1usize;

    if target_name == "prod.keys" {
        let dst_title = dst_dir.join("title.keys");
        if fs::symlink_metadata(&dst_title).is_err() {
            if let Some(sibling) = source.parent().map(|p| p.join("title.keys")) {
                if let Ok(sm) = fs::symlink_metadata(&sibling) {
                    if !sm.file_type().is_symlink() && sm.is_file() {
                        if let Ok(title_bytes) = read_bounded_key_file(&sibling, MAX_KEYS_BYTES) {
                            if valid_key_file_bytes(&title_bytes)
                                && crate::config::write_atomic(&dst_title, &title_bytes).is_ok()
                            {
                                imported += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok((target_name, imported))
}

#[cfg(test)]
pub(crate) fn import_keys_file(source: &Path, dest_user: &Path) -> Result<usize, String> {
    import_keys_file_named(source, dest_user).map(|(_, count)| count)
}

/// Imports a Switch firmware `.zip` archive or extracted `.nca` directory into `dest_user`'s
/// registered firmware folder via atomic staging, returning the number of `.nca` files installed.
pub(crate) fn import_firmware_source(source: &Path, dest_user: &Path) -> Result<usize, String> {
    if is_unc_path(source) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let meta = fs::symlink_metadata(source).map_err(|_| "FILE_NOT_FOUND".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("PATH_NOT_ALLOWED".into());
    }

    let dest_fw = firmware_dir(dest_user);
    let parent = dest_fw
        .parent()
        .ok_or_else(|| format!("PATH_INVALID|{}", dest_fw.display()))?;
    if fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    fs::create_dir_all(parent)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", parent.display()))?;

    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging = parent.join(format!(".fw-stage-{nonce}"));
    fs::create_dir_all(&staging)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", staging.display()))?;

    let staged_ok = if meta.is_file() {
        let is_zip = source
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            let _ = fs::remove_dir_all(&staging);
            return Err("ZIP_INVALID".into());
        }
        extract_firmware_zip(source, &staging)
    } else if meta.is_dir() {
        stage_firmware_dir(source, &staging, 20)
    } else {
        false
    };

    if !staged_ok {
        let _ = fs::remove_dir_all(&staging);
        return Err("INVALID_REQUEST".into());
    }

    swap_staging_into_firmware_dir(&staging, &dest_fw)
}

