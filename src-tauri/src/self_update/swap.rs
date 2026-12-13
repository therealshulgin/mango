//! Mango's exe, or its AppImage, and the new one, side by side. Windows lets a running exe be
//! renamed, not deleted: the old one moves aside as `<exe>.old`, and goes at the next start.
//! Linux replaces it in one step, Mango running on from the file it started from.

#[cfg(windows)]
use crate::guards::retrying;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Where the new exe is downloaded: beside the old one, so that a rename puts it in place.
pub(super) fn download_path(exe: &Path) -> PathBuf {
    beside(exe, ".new")
}

/// Where the replaced exe waits for the next start, on Windows.
pub(super) fn old_path(exe: &Path) -> PathBuf {
    beside(exe, ".old")
}

fn probe_path(exe: &Path) -> PathBuf {
    beside(exe, ".probe")
}

/// Whether Mango may write beside its exe, which a folder such as Program Files refuses.
pub(super) fn can_write_beside(exe: &Path) -> bool {
    let probe = probe_path(exe);
    let _ = fs::remove_file(&probe);
    let made = OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    let _ = fs::remove_file(&probe);
    made
}

/// Puts the downloaded AppImage in place of `exe`, with the rights it had: a download has no right
/// to be started. In one step: cut short, there is always a Mango to start.
#[cfg(not(windows))]
pub(super) fn replace(exe: &Path, downloaded: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::metadata(exe) {
        let _ = fs::set_permissions(downloaded, meta.permissions());
    }
    fs::rename(downloaded, exe).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", exe.display(), e))
}

/// Puts the downloaded exe in place of `exe`, the old one kept as `<exe>.old` until the next
/// start. On failure, `exe` is left as it was. An antivirus reads a new program as soon as it is
/// written: each step waits for it to let go, the way back above all.
#[cfg(windows)]
pub(super) fn replace(exe: &Path, downloaded: &Path) -> Result<(), String> {
    let old = old_path(exe);
    match retrying(|| fs::remove_file(&old)) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            return Err(format!("DELETE_FAILED|{}|{}", old.display(), e));
        }
        _ => {}
    }
    retrying(|| fs::rename(exe, &old)).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", exe.display(), e))?;
    if let Err(e) = retrying(|| fs::rename(downloaded, exe)) {
        let _ = retrying(|| fs::rename(&old, exe));
        return Err(format!("FILE_WRITE_FAILED|{}|{}", exe.display(), e));
    }
    Ok(())
}

/// What an update left beside the exe: a download it did not finish, and the old exe, whose
/// process may take a moment to end after a restart.
pub(super) fn clean_leftovers(exe: &Path) {
    for path in [download_path(exe), probe_path(exe)] {
        let _ = fs::remove_file(path);
    }
    let old = old_path(exe);
    for _ in 0..20 {
        match fs::remove_file(&old) {
            Err(e) if e.kind() != ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(500)),
            _ => return,
        }
    }
}
