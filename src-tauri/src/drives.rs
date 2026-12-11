//! The disks of this PC: where games can go, and the room left on each.

use crate::models::InstallDrive;
use std::path::PathBuf;

/// With less room than this, the system disk is not the one offered first if another has more:
/// a prepared Switch game takes tens of gigabytes.
const COMFORTABLE_ROOM: u64 = 100 << 30;

/// What `GetDriveTypeW` answers for an internal or external disk, and for an optical drive.
const FIXED: u32 = 3;
const OPTICAL: u32 = 5;

#[cfg(windows)]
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

#[cfg(not(windows))]
mod system {
    pub fn drive_type(_root: &str) -> u32 {
        0
    }
    pub fn room(_root: &str) -> Option<(u64, u64)> {
        None
    }
    pub fn label(_root: &str) -> String {
        String::new()
    }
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

fn on_drive(folder: &str, letter: &str) -> bool {
    folder.get(..letter.len()).is_some_and(|start| start.eq_ignore_ascii_case(letter))
}

/// The disk of the home folder, unless it runs low while another has more room.
fn first_choice(drives: &[InstallDrive], home: &str) -> Option<usize> {
    let usual = drives.iter().position(|d| on_drive(home, &d.letter));
    let roomiest = (0..drives.len()).max_by_key(|&i| drives[i].free_bytes);
    match usual {
        Some(i) if drives[i].free_bytes >= COMFORTABLE_ROOM => usual,
        _ => roomiest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(letter: &str, free_gb: u64) -> InstallDrive {
        InstallDrive {
            letter: letter.into(),
            label: String::new(),
            free_bytes: free_gb << 30,
            total_bytes: 2048 << 30,
            folder: format!("{letter}\\Games\\Mango"),
            suggested: false,
        }
    }

    #[test]
    fn the_system_disk_comes_first_unless_it_runs_low() {
        let home = r"C:\Users\someone\Games\Mango";
        let first = |drives: &[InstallDrive]| {
            first_choice(drives, home).map(|i| drives[i].letter.clone()).unwrap_or_default()
        };
        // Room enough, even with a bigger disk beside it
        assert_eq!(first(&[drive("C:", 300), drive("D:", 4000)]), "C:");
        // A nearly full system disk: the roomiest one
        assert_eq!(first(&[drive("C:", 27), drive("D:", 600), drive("F:", 2400)]), "F:");
        // Nowhere else to go, or nowhere better
        assert_eq!(first(&[drive("C:", 27)]), "C:");
        assert_eq!(first(&[drive("C:", 27), drive("D:", 3)]), "C:");
        assert_eq!(first(&[]), "");
    }

    #[cfg(windows)]
    #[test]
    fn the_disks_of_this_pc_are_listed_with_their_room() {
        let drives = install_drives();
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let system_disk = drives
            .iter()
            .find(|d| d.letter.eq_ignore_ascii_case(&system_drive))
            .expect("the system disk");
        assert!(system_disk.total_bytes > 0 && system_disk.free_bytes <= system_disk.total_bytes);
        assert_eq!(drives.iter().filter(|d| d.suggested).count(), 1);
        for d in &drives {
            assert!(on_drive(&d.folder, &d.letter), "{} -> {}", d.letter, d.folder);
        }
        assert!(searched().iter().any(|root| on_drive(&root.to_string_lossy(), &system_drive)));
    }
}
