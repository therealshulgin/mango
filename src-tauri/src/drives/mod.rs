//! The disks of this PC: where games can go, and the room left on each.

use crate::models::InstallDrive;

#[cfg(windows)]
#[path = "windows.rs"]
mod here;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod here;

pub(crate) use here::*;

/// With less room than this, the system disk is not the one offered first if another has more:
/// a prepared Switch game takes tens of gigabytes.
const COMFORTABLE_ROOM: u64 = 100 << 30;

/// Whether `folder` is on the disk called `letter`: `F:`, or the folder of a Linux one.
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
