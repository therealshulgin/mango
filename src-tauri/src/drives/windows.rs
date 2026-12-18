//! The disks of a Windows PC, by letter.

use super::{first_choice, on_drive};
use crate::models::InstallDrive;
use std::path::{Path, PathBuf};

/// What `GetDriveTypeW` answers for an internal or external disk, and for an optical drive.
const FIXED: u32 = 3;
const OPTICAL: u32 = 5;

mod system {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn drive_type(root: &str) -> u32 {
        let root = wide(root);
        // SAFETY: a zero-terminated string that outlives the call
        unsafe { GetDriveTypeW(root.as_ptr()) }
    }

    /// Bytes this user can still write, and bytes in all.
    pub fn room(root: &str) -> Option<(u64, u64)> {
        let root = wide(root);
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: a zero-terminated string and two numbers that outlive the call; the last
        // pointer may be null
        let ok = unsafe {
            GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut())
        };
        (ok != 0).then_some((free, total))
    }

    pub fn label(root: &str) -> String {
        let root = wide(root);
        let mut name = [0u16; 261];
        // SAFETY: a zero-terminated string, and a buffer given with its length; the details not
        // asked for may be null
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        if ok == 0 {
            return String::new();
        }
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..end]).trim().to_string()
    }
}

/// Bytes the player can still write on the disk of `folder`, and bytes in all: the folder, or the
/// first of those it is in that is there.
pub fn room_of(folder: &Path) -> Option<(u64, u64)> {
    let there = folder.ancestors().find(|f| f.is_dir())?;
    let mut path = there.to_string_lossy().to_string();
    if !path.ends_with('\\') {
        path.push('\\');
    }
    system::room(&path)
}

/// The drives a search for games goes through. Not the optical ones: spinning a disc up only
/// slows it down.
pub fn searched() -> Vec<PathBuf> {
    ('C'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| system::drive_type(root) != OPTICAL)
        .map(PathBuf::from)
        .filter(|root| root.is_dir())
        .collect()
}

/// The disks games can be installed on, by letter, one of them to offer first.
pub fn install_drives() -> Vec<InstallDrive> {
    let home = crate::config::default_install_dir().to_string_lossy().to_string();
    let mut drives: Vec<InstallDrive> = ('A'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| system::drive_type(root) == FIXED)
        .filter_map(|root| {
            let (free_bytes, total_bytes) = system::room(&root)?;
            let letter = root.trim_end_matches('\\').to_string();
            Some(InstallDrive {
                folder: if on_drive(&home, &letter) {
                    home.clone()
                } else {
                    format!("{root}Games\\Mango")
                },
                label: system::label(&root),
                letter,
                free_bytes,
                total_bytes,
                suggested: false,
            })
        })
        .collect();
    if let Some(first) = first_choice(&drives, &home) {
        drives[first].suggested = true;
    }
    drives
}
