//! Whether a preparation has the room it needs on the game's disk, before it starts. A builder
//! writes about as much as the game files it is given: two of them once filled a disk to its last
//! byte, and left a game half built behind.

use crate::models::{GameEntry, PrepareInputSpec};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Component, Path};

const GIB: u64 = 1 << 30;

/// The room left on the disk a game is prepared on, and what its preparation may take.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Room {
    /// Bytes the preparation may write.
    pub needed: u64,
    /// Bytes the player can still write there.
    pub free: u64,
    /// The disk, as the player knows it: `I:`, or the folder of a Linux one.
    pub disk: String,
}

impl Room {
    pub fn is_short(&self) -> bool {
        self.free < self.needed
    }
}

/// What a preparation given `files` bytes may write: about as much again, a sixth more for what it
/// unpacks on the way, and some for its own tools.
pub fn needed_for(files: u64) -> u64 {
    files.saturating_add(files / 100 * 15).saturating_add(2 * GIB)
}

/// The bytes of a file, or of a folder and everything in it. Links are not followed: what they
/// lead to is somewhere else.
pub fn bytes_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| bytes_of(&entry.path())).sum())
        .unwrap_or(0)
}

/// The disk of `folder`, as the player knows it: its letter, or the folder a Linux disk is on.
fn disk_of(folder: &Path) -> String {
    if let Some(Component::Prefix(prefix)) = folder.components().next() {
        return prefix.as_os_str().to_string_lossy().to_uppercase();
    }
    #[cfg(not(windows))]
    if let Some(mounted) = crate::drives::mount_folder(folder) {
        return mounted.to_string_lossy().to_string();
    }
    folder.ancestors().last().unwrap_or(folder).to_string_lossy().to_string()
}

/// The room for preparing `game` with the files the player gave. `None` when its disk cannot tell.
pub fn room_for(game: &GameEntry, inputs: &HashMap<String, String>) -> Option<Room> {
    // An image Mango's Dolphin lays out is written once more, for the time of the preparation
    let laid_out = super::wii_disc::to_lay_out(&game.prepare_inputs, inputs).map_or(0, |(_, image)| bytes_of(&image));
    room_in(Path::new(&game.install_dir), &game.prepare_inputs, inputs, laid_out)
}

/// The room in `folder` for a preparation given these inputs, and `more` bytes written on the way.
fn room_in(folder: &Path, specs: &[PrepareInputSpec], inputs: &HashMap<String, String>, more: u64) -> Option<Room> {
    let files = specs
        .iter()
        .filter_map(|spec| inputs.get(&spec.id))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .map(|value| bytes_of(Path::new(value)))
        .sum::<u64>()
        .saturating_add(more);
    let (free, _) = crate::drives::room_of(folder)?;
    Some(Room { needed: needed_for(files), free, disk: disk_of(folder) })
}

/// Gigabytes for the player: what is needed rounded up, what is left rounded down.
fn gigabytes(bytes: u64, up: bool) -> u64 {
    if up {
        bytes.div_ceil(GIB)
    } else {
        bytes / GIB
    }
}

/// The coded error a preparation stops with, before it starts, when the room is short.
pub fn refusal(room: &Room) -> Option<String> {
    room.is_short().then(|| {
        format!("LOW_SPACE|{}|{}|{}", room.disk, gigabytes(room.needed, true), gigabytes(room.free, false))
    })
}

/// Whether a program failed on a full disk, by what it said: in the words of Python, Rust and Windows
/// in English or in French, and by the codes that read the same in every language.
pub(super) fn ran_out_of_room(said: &str) -> bool {
    let said = said.to_lowercase();
    [
        "no space left on device",
        "not enough space on the disk",
        "espace insuffisant sur le disque",
        "[errno 28]",
        "(os error 28)",
        "[winerror 112]",
        "(os error 112)",
        "error_disk_full",
    ]
    .iter()
    .any(|sign| said.contains(sign))
}

/// The error of a preparation that filled the disk of `folder`, as such: the disk and the room left
/// on it. Any other error as it is.
pub(super) fn or_disk_full(error: String, folder: &Path) -> String {
    if !ran_out_of_room(&error) {
        return error;
    }
    match crate::drives::room_of(folder) {
        Some((free, _)) => format!("DISK_FULL|{}|{}", disk_of(folder), gigabytes(free, false)),
        None => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(id: &str) -> PrepareInputSpec {
        PrepareInputSpec {
            id: id.into(),
            label: id.into(),
            role: "game".into(),
            optional: false,
            accepts_file: true,
            accepts_folder: true,
            extensions: vec![],
            needed_for: Default::default(),
            spared_by: None,
        }
    }

    #[test]
    fn a_preparation_wants_its_files_again_and_some_more() {
        // HeyListen's .nup of 23.9 GiB: about 29.4 GiB, as Windows counts them; an N64 ROM: the tools' 2
        assert_eq!(needed_for(25_622_267_860) / GIB, 29);
        assert_eq!(needed_for(8 << 20).div_ceil(GIB), 3);
        assert_eq!(needed_for(0), 2 * GIB);
        assert_eq!(needed_for(u64::MAX), u64::MAX);
    }

    #[test]
    fn short_room_is_said_with_its_disk_and_both_sizes() {
        let short = Room { needed: 31 * GIB + 1, free: 12 * GIB + GIB / 2, disk: "I:".into() };
        assert_eq!(refusal(&short).as_deref(), Some("LOW_SPACE|I:|32|12"));
        let enough = Room { needed: 31 * GIB, free: 31 * GIB, disk: "F:".into() };
        assert!(!enough.is_short());
        assert_eq!(refusal(&enough), None);
    }

    #[test]
    fn a_full_disk_is_known_by_what_the_builder_said() {
        for said in [
            "PREPARE_FAILED|OSError: [Errno 28] No space left on device: 'romfs/Scene/x.bin'",
            "PREPARE_FAILED|error: failed to write: Espace insuffisant sur le disque. (os error 112)",
            "PREPARE_FAILED|OSError: [WinError 112] Espace insuffisant sur le disque",
            "PREPARE_FAILED|IOException: There is not enough space on the disk.",
            "PREPARE_FAILED|io error: No space left on device (os error 28)",
        ] {
            assert!(ran_out_of_room(said), "{said}");
        }
        for said in ["PREPARE_EXIT_CODE|28", "PREPARE_FAILED|[Errno 2] No such file", "PREPARE_FAILED|os error 1120", "PREPARE_CANCELLED"] {
            assert!(!ran_out_of_room(said), "{said}");
        }

        let folder = std::env::temp_dir();
        assert_eq!(or_disk_full("PREPARE_EXIT_CODE|1".into(), &folder), "PREPARE_EXIT_CODE|1");
        let full = or_disk_full("PREPARE_FAILED|[Errno 28] No space left on device".into(), &folder);
        let parts: Vec<&str> = full.split('|').collect();
        assert_eq!((parts.len(), parts[0], parts[1]), (3, "DISK_FULL", disk_of(&folder).as_str()), "{full}");
        assert!(parts[2].parse::<u64>().is_ok(), "{full}");
    }

    #[test]
    fn the_files_given_are_counted_with_all_a_folder_holds() {
        let root = std::env::temp_dir().join(format!("mango-room-{}", uuid::Uuid::new_v4()));
        let dump = root.join("dump");
        std::fs::create_dir_all(dump.join("romfs").join("deep")).unwrap();
        std::fs::write(dump.join("main.nso"), vec![0u8; 3000]).unwrap();
        std::fs::write(dump.join("romfs").join("deep").join("data.bin"), vec![0u8; 7000]).unwrap();
        std::fs::write(root.join("keys.txt"), vec![0u8; 24]).unwrap();
        assert_eq!(bytes_of(&dump), 10_000);
        assert_eq!(bytes_of(&root.join("nothing here")), 0);

        let specs = [input("dump"), input("keys"), input("update")];
        let inputs = HashMap::from([
            ("dump".to_string(), dump.to_string_lossy().to_string()),
            ("keys".to_string(), format!("  {}  ", root.join("keys.txt").to_string_lossy())),
            ("update".to_string(), String::new()),
            ("not an input".to_string(), root.to_string_lossy().to_string()),
        ]);
        // The game's folder is not there yet: the room is the one of the folder it goes in
        let room = room_in(&root.join("game"), &specs, &inputs, 0).expect("the disk of the temporary folder");
        assert_eq!(room.needed, needed_for(10_024));
        // What Dolphin lays out of an image counts once more
        let laid = room_in(&root.join("game"), &specs, &inputs, 10_000).unwrap();
        assert_eq!(laid.needed, needed_for(20_024));
        assert!(room.free > 0);
        assert!(!room.disk.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
