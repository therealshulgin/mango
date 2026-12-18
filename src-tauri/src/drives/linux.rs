//! The disks of a Linux PC: the player's home, and the folders the other disks are mounted on (an
//! SD card on `/run/media/deck/Games`).

use super::first_choice;
use crate::models::InstallDrive;
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The file systems of real disks: not those the system keeps in memory or makes up.
const DISKS: [&str; 15] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "bcachefs", "zfs", "jfs", "ntfs", "ntfs3", "fuseblk",
    "exfat", "vfat", "msdos",
];

/// Folders of the system, whatever disk they are on. The home folder is offered for itself.
const SYSTEM: [&str; 15] = [
    "/boot", "/dev", "/efi", "/esp", "/etc", "/home", "/nix", "/opt", "/proc", "/root", "/snap", "/sys",
    "/tmp", "/usr", "/var",
];

/// The folders disks are mounted on in `mounts`, as `/proc/self/mounts` tells them.
fn mounted(mounts: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let (_device, folder, kind) = (fields.next()?, fields.next()?, fields.next()?);
            DISKS.contains(&kind).then(|| PathBuf::from(unescaped(folder)))
        })
        .filter(|folder| folder != Path::new("/") && !SYSTEM.iter().any(|dir| folder.starts_with(dir)))
        .filter(|folder| !folder.starts_with("/run") || folder.starts_with("/run/media"))
        .collect();
    folders.sort();
    folders.dedup();
    folders
}

/// `/run/media/deck/Mes\040jeux`: spaces, tabs and backslashes are written as octal numbers.
fn unescaped(text: &str) -> std::ffi::OsString {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let octal = bytes.get(i + 1..i + 4).filter(|o| bytes[i] == b'\\' && o.iter().all(|b| (b'0'..=b'7').contains(b)));
        match octal {
            Some(o) => {
                out.push(o.iter().fold(0u8, |n, b| n.wrapping_mul(8).wrapping_add(b - b'0')));
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    OsStr::from_bytes(&out).to_os_string()
}

/// The folder the external disk holding `path` is mounted on. `None` for what is on the system's own
/// disk.
pub(crate) fn mount_folder(path: &Path) -> Option<PathBuf> {
    folder_of_disk(&mounts(), path)
}

fn folder_of_disk(mounts: &str, path: &Path) -> Option<PathBuf> {
    // There now: where it is, which systems do not all choose alike (`/media/usb`)
    let here = mounted(mounts).into_iter().filter(|folder| path.starts_with(folder));
    if let Some(folder) = here.max_by_key(|folder| folder.as_os_str().len()) {
        return Some(folder);
    }
    // Unplugged: where desktops and SteamOS mount them
    for (root, below) in [("/run/media", 2), ("/media", 2), ("/mnt", 1)] {
        if let Ok(inside) = path.strip_prefix(root) {
            let names: PathBuf = inside.components().take(below).collect();
            return (!names.as_os_str().is_empty()).then(|| Path::new(root).join(names));
        }
    }
    None
}

/// Bytes the player can still write on the disk of `folder`, and bytes in all.
fn room(folder: &Path) -> Option<(u64, u64)> {
    let folder = CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: a zero-terminated string and a structure to fill in, both outliving the call
    let disk = unsafe {
        let mut disk: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(folder.as_ptr(), &mut disk) == 0).then_some(disk)?
    };
    let block = disk.f_frsize as u64;
    Some((disk.f_bavail as u64 * block, disk.f_blocks as u64 * block))
}

/// Bytes the player can still write on the disk of `folder`, and bytes in all: the folder, or the
/// first of those it is in that is there.
pub fn room_of(folder: &Path) -> Option<(u64, u64)> {
    room(folder.ancestors().find(|f| f.is_dir())?)
}

fn mounts() -> String {
    std::fs::read_to_string("/proc/self/mounts").unwrap_or_default()
}

/// The disks a search for games goes through, besides the home folder.
pub(crate) fn searched() -> Vec<PathBuf> {
    mounted(&mounts())
}

/// The disks games can be installed on, one of them to offer first: the home folder's, then the
/// others the player may write on.
pub(crate) fn install_drives() -> Vec<InstallDrive> {
    let home = crate::config::default_install_dir();
    let disk = |folder: &Path, games: PathBuf, label: String| {
        let (free_bytes, total_bytes) = room(folder)?;
        Some(InstallDrive {
            letter: folder.to_string_lossy().into_owned(),
            label,
            free_bytes,
            total_bytes,
            folder: games.to_string_lossy().into_owned(),
            suggested: false,
        })
    };
    let home_folder = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let mut drives: Vec<InstallDrive> = disk(&home_folder, home.clone(), String::new()).into_iter().collect();
    for folder in searched().into_iter().filter(|folder| may_write(folder)) {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        drives.extend(disk(&folder, folder.join("Games").join("Mango"), name));
    }
    if let Some(first) = first_choice(&drives, &home.to_string_lossy()) {
        drives[first].suggested = true;
    }
    drives
}

fn may_write(folder: &Path) -> bool {
    CString::new(folder.as_os_str().as_bytes())
        // SAFETY: a zero-terminated string that outlives the call
        .is_ok_and(|folder| unsafe { libc::access(folder.as_ptr(), libc::W_OK) } == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_disks_games_can_go_on_are_kept() {
        let mounts = "/dev/nvme0n1p4 / btrfs ro,relatime 0 0\n\
            /dev/nvme0n1p8 /home ext4 rw 0 0\n\
            proc /proc proc rw 0 0\n\
            tmpfs /run tmpfs rw 0 0\n\
            /dev/nvme0n1p1 /esp vfat rw 0 0\n\
            /dev/mmcblk0p1 /run/media/deck/Mes\\040jeux ext4 rw 0 0\n\
            /dev/sda1 /mnt/games ntfs3 rw 0 0\n\
            /dev/loop3 /snap/core/1 squashfs ro 0 0\n\
            /dev/sdb1 /data xfs rw 0 0\n\
            portal /run/user/1000/doc fuse.portal rw 0 0\n";
        assert_eq!(mounted(mounts), ["/data", "/mnt/games", "/run/media/deck/Mes jeux"].map(PathBuf::from));
    }

    #[test]
    fn a_path_tells_the_external_disk_it_is_on() {
        let on = |mounts: &str, path: &str| {
            folder_of_disk(mounts, Path::new(path)).map(|f| f.to_string_lossy().into_owned())
        };
        let folder = |path: &str| on("", path);
        assert_eq!(folder("/run/media/deck/SD/Games/x").as_deref(), Some("/run/media/deck/SD"));
        assert_eq!(folder("/media/player/USB/x").as_deref(), Some("/media/player/USB"));
        assert_eq!(folder("/mnt/games/x/y").as_deref(), Some("/mnt/games"));
        assert_eq!(folder("/home/player/Games/x"), None);
        assert_eq!(folder("/mnt"), None);
        // Plugged in, wherever the system put it
        let mounts = "/dev/sdb1 /media/usb vfat rw 0 0\n/dev/mmcblk0p1 /run/media/mmcblk0p1 ext4 rw 0 0\n\
            /dev/sdc1 /data xfs rw 0 0\n";
        assert_eq!(on(mounts, "/media/usb/Games/x").as_deref(), Some("/media/usb"));
        assert_eq!(on(mounts, "/run/media/mmcblk0p1/Games/x").as_deref(), Some("/run/media/mmcblk0p1"));
        assert_eq!(on(mounts, "/data/Games/x").as_deref(), Some("/data"));
        assert_eq!(on(mounts, "/media/player/USB/x").as_deref(), Some("/media/player/USB"));
        assert_eq!(on(mounts, "/home/player/Games/x"), None);
    }

    #[test]
    fn the_home_disk_is_offered_with_its_room() {
        let drives = install_drives();
        let home = dirs::home_dir().unwrap();
        let disk = drives.iter().find(|d| d.letter == home.to_string_lossy()).expect("the home folder's disk");
        assert!(disk.total_bytes > 0 && disk.free_bytes <= disk.total_bytes);
        assert_eq!(drives.iter().filter(|d| d.suggested).count(), 1);
        for drive in &drives {
            assert!(Path::new(&drive.folder).starts_with(&drive.letter), "{} -> {}", drive.letter, drive.folder);
        }
    }
}
