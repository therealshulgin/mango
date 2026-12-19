//! The player's own keys and firmware: where each emulator keeps them, and taken from the player's folders.

use super::*;
use std::collections::HashSet;

/// The files the Switch emulators read in `<user>/keys`.
const KEY_FILES: [&str; 4] = ["prod.keys", "title.keys", "console.keys", "key_retail.bin"];
/// A `prod.keys` is a few kilobytes; the `title.keys` of every game there is, a few megabytes. Past this, it is
/// something else.
pub(super) const MAX_KEYS_BYTES: u64 = 16 * 1024 * 1024;

/// Whether `<user_dir>/keys/prod.keys` holds the console's keys: with an empty or garbled file,
/// the emulator would only say so in a window of its own.
pub fn has_keys(user_dir: &Path) -> bool {
    key_names(&keys_dir(user_dir).join("prod.keys")).is_some()
}

/// The names of the keys a `name = value` file holds, or `None` when it holds none: missing,
/// empty, garbled, or too big to be one.
pub(crate) fn key_names(path: &Path) -> Option<HashSet<String>> {
    names_in(&read_bounded_key_file(path, MAX_KEYS_BYTES).ok()?)
}

/// The names of the keys these lines hold. A comment in any encoding does not spoil them (N-5); one in UTF-16,
/// which no emulator reads, holds none.
fn names_in(bytes: &[u8]) -> Option<HashSet<String>> {
    let text = String::from_utf8_lossy(bytes);
    let names: HashSet<String> = text
        .lines()
        .filter_map(|line| {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.starts_with('#') {
                return None;
            }
            let (name, value) = line.split_once('=')?;
            let (name, value) = (name.trim(), value.trim());
            let named = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            (named && !value.is_empty()).then(|| name.to_ascii_lowercase())
        })
        .collect();
    (!names.is_empty()).then_some(names)
}

/// Whether keys by these names should take the place of the file at `target`: it holds none, or
/// they are all of its keys and more (dumped again after a system update). Never fewer keys, nor
/// other ones: those the player imported stay. One that does not read, or is bigger than any, is left alone (N-5).
fn holds_more(target: &Path, found: &HashSet<String>) -> bool {
    match fs::metadata(target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
        Ok(meta) if meta.len() == 0 => return true,
        _ => {}
    }
    let Ok(bytes) = read_bounded_key_file(target, MAX_KEYS_BYTES) else {
        return false;
    };
    names_in(&bytes).is_none_or(|have| have.len() < found.len() && have.is_subset(found))
}

/// Whether the keys file at `source` should take the place of the one at `target`.
pub(crate) fn improves(source: &Path, target: &Path) -> bool {
    key_names(source).is_some_and(|found| holds_more(target, &found))
}

/// Writes `source` over `target` whole: a game starting meanwhile reads the old file or the new
/// one, never half of it.
fn copy_key_file(source: &Path, target: &Path) -> bool {
    read_bounded_key_file(source, MAX_KEYS_BYTES)
        .and_then(|bytes| crate::config::write_atomic(target, &bytes))
        .is_ok()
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

/// Where the player's own Switch emulators keep their data: `%APPDATA%`, and under Linux Ryujinx's `~/.config`
/// and the others' `~/.local/share` (N-11).
pub(crate) fn emulators_data() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = dirs::config_dir().into_iter().chain(dirs::data_dir()).collect();
    roots.dedup();
    roots
}

/// Hands `<user_dir>/keys` the console's keys found in the player's folders, or in a Switch emulator
/// they already use: of each file, the copy holding the most keys (the player's folders first among
/// equals), written over Mango's only when it holds all of its keys and more. Their folders are searched
/// down to their subfolders when `deep` says so (N-6); as a game starts, only for what is nowhere else.
pub fn sync_keys(user_dir: &Path, dump_dirs: &[String], prefer_appdata_dir: &str, deep: bool) {
    sync_keys_from(user_dir, dump_dirs, prefer_appdata_dir, &emulators_data(), deep);
}

pub(super) fn sync_keys_from(
    user_dir: &Path,
    dump_dirs: &[String],
    prefer_appdata_dir: &str,
    emulators: &[PathBuf],
    deep: bool,
) {
    let dest_keys = keys_dir(user_dir);
    let _ = fs::create_dir_all(&dest_keys);

    // The folders the player gave Mango come before the emulators they use
    let given: Vec<PathBuf> = dump_dirs.iter().map(PathBuf::from).filter(|p| p.is_dir()).flat_map(|p| [p.join("keys"), p]).collect();
    let mut theirs: Vec<PathBuf> = Vec::new();
    for appdata in emulators {
        for (folder, sub) in [
            (prefer_appdata_dir, "keys"),
            ("lichii", "keys"),
            ("eden", "keys"),
            ("Ryujinx", "system"),
            ("citron", "keys"),
            ("sudachi", "keys"),
            ("suyu", "keys"),
            ("yuzu", "keys"),
        ] {
            let p = appdata.join(folder).join(sub);
            if !theirs.contains(&p) {
                theirs.push(p);
            }
        }
    }

    // Deeper in the player's folders, looked for once for all the files
    let mut deeper: Option<Vec<PathBuf>> = None;
    for name in KEY_FILES {
        let target = dest_keys.join(name);
        let there = |places: &[PathBuf]| places.iter().map(|p| p.join(name)).filter(|p| p.is_file()).collect::<Vec<_>>();
        let (mut found, of_emulators) = (there(&given), there(&theirs));
        if deep || (found.is_empty() && of_emulators.is_empty()) {
            let nested = deeper.get_or_insert_with(|| crate::dumps::files_named(dump_dirs, &KEY_FILES));
            let named = |path: &&PathBuf| path.file_name().is_some_and(|file| file.eq_ignore_ascii_case(name));
            let more: Vec<PathBuf> = nested.iter().filter(named).filter(|path| !found.contains(path)).cloned().collect();
            found.extend(more);
        }
        found.extend(of_emulators);
        if name == "key_retail.bin" {
            // Not a list of keys, and the same on every console: copied once
            if !target.is_file() {
                if let Some(source) = found.first() {
                    copy_key_file(source, &target);
                }
            }
            continue;
        }
        let mut best: Option<(&PathBuf, HashSet<String>)> = None;
        for source in &found {
            if let Some(names) = key_names(source) {
                if best.as_ref().is_none_or(|(_, held)| names.len() > held.len()) {
                    best = Some((source, names));
                }
            }
        }
        if let Some((source, names)) = best {
            if holds_more(&target, &names) {
                copy_key_file(source, &target);
            }
        }
    }
}

/// Hands `<user_dir>` the console's keys (`sync_keys`) and, when it has none, the firmware NCAs
/// found in `dump_dirs` (recursively, firmware `.zip` archives included) or in an emulator
/// installed in AppData, copied once.
pub fn sync_keys_and_firmware(user_dir: &Path, dump_dirs: &[String], prefer_appdata_dir: &str, deep: bool) {
    sync_keys(user_dir, dump_dirs, prefer_appdata_dir, deep);

    // Firmware NCAs: copy once from existing Lichii/Eden/yuzu NAND or dump folders / firmware zips
    if !has_firmware(user_dir) {
        let dest_fw = firmware_dir(user_dir);
        let mut fw_sources: Vec<PathBuf> = Vec::new();
        for appdata in emulators_data() {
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
    names_in(bytes).is_some()
}

/// Imports a player-selected `prod.keys`, `title.keys`, or `console.keys` file into
/// `dest_user/keys/`, also copying a valid sibling `title.keys` (when Mango has none, or that one
/// holds all of its keys and more) when importing `prod.keys`. Refuses UNC paths, symlinks, arbitrary filenames, and invalid files.
/// Returns `(canonical_target_name, imported_file_count)`.
pub(crate) fn import_keys_file_named(
    source: &Path,
    dest_user: &Path,
) -> Result<(&'static str, usize), String> {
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
        // Its title.keys beside it, when Mango has none or this one holds all of its keys and more
        let dst_title = dst_dir.join("title.keys");
        let linked = fs::symlink_metadata(&dst_title).is_ok_and(|m| m.file_type().is_symlink());
        if let Some(sibling) = source.parent().map(|p| p.join("title.keys")) {
            if let Ok(sm) = fs::symlink_metadata(&sibling) {
                if !linked && !sm.file_type().is_symlink() && sm.is_file() && improves(&sibling, &dst_title) {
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

