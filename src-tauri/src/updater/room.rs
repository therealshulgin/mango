//! Whether a preparation has the room it needs on the disks it writes on, before it starts. A builder
//! writes about as much as the game files it is given: two of them once filled a disk to its last
//! byte, and left a game half built behind.

use crate::models::{GameEntry, PrepareInputSpec};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

const GIB: u64 = 1 << 30;
/// What a builder's own tools take, in the system's temporary folder: Python's packages, a toolchain's.
const TOOLS: u64 = 2 * GIB;

/// The room left on a disk a game is prepared on, and what its preparation may take there.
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

/// What a preparation given `files` bytes may write: about as much again, 15 % more for what it unpacks
/// on the way, and its own tools, on one disk.
#[cfg(test)]
fn needed_for(files: u64) -> u64 {
    written_for(files).saturating_add(TOOLS)
}

/// The same without the tools.
fn written_for(files: u64) -> u64 {
    files.saturating_add(files / 100 * 15)
}

/// The bytes of a file, or of a folder and everything in it. The links in a folder are not followed:
/// what they lead to is somewhere else. The one given is: a folder of dumps may be a junction.
pub fn bytes_of(path: &Path) -> u64 {
    bytes_in(path, true)
}

fn bytes_in(path: &Path, given: bool) -> u64 {
    let meta = match given {
        true => std::fs::metadata(path),
        false => std::fs::symlink_metadata(path),
    };
    let Ok(meta) = meta else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| bytes_in(&entry.path(), false)).sum())
        .unwrap_or(0)
}

/// The disk of `folder`, as the player knows it: its letter, or the folder a Linux disk is on.
fn disk_of(folder: &Path) -> String {
    if let Some(Component::Prefix(prefix)) = folder.components().next() {
        return prefix.as_os_str().to_string_lossy().to_uppercase();
    }
    #[cfg(not(windows))]
    if let Some(mounted) = crate::drives::mount_folder(folder).or_else(|| top_of_disk(folder)) {
        return mounted.to_string_lossy().to_string();
    }
    folder.ancestors().last().unwrap_or(folder).to_string_lossy().to_string()
}

/// The folder the system's own disk that holds `folder` is on: `/home` and `/tmp` are disks apart on SteamOS, and
/// passed both for `/` (P-22).
#[cfg(not(windows))]
fn top_of_disk(folder: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let disk = |path: &Path| std::fs::metadata(path).ok().map(|meta| meta.dev());
    let there = folder.ancestors().find(|path| disk(path).is_some())?;
    let same = there.ancestors().take_while(|path| disk(path) == disk(there));
    same.last().map(Path::to_path_buf)
}

/// What a preparation writes, and where: in the game's folder, the files it is given again; beside a
/// `.nup` that is unpacked first, its whole folder (B-1); in the system's temporary
/// folder, its tools.
fn written(game: &GameEntry, inputs: &HashMap<String, String>) -> Vec<(PathBuf, u64)> {
    let install = PathBuf::from(&game.install_dir);
    let given = |spec: &PrepareInputSpec| inputs.get(&spec.id).map(|value| value.trim()).filter(|value| !value.is_empty());
    // An image Mango's Dolphin lays out is written twice: by Dolphin, then by the builder, which copies it
    let laid_out = super::wii_disc::to_lay_out(&game.prepare_inputs, inputs).map_or(0, |(_, image)| bytes_of(&image));
    let files = game.prepare_inputs.iter().filter_map(given).map(|value| bytes_of(Path::new(value))).sum::<u64>();
    let mut written = vec![(install.clone(), written_for(files.saturating_add(laid_out)))];
    for spec in game.prepare_inputs.iter().filter(|spec| spec.accepts_folder) {
        let Some(package) = given(spec).map(Path::new) else {
            continue;
        };
        let is_nup = package.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("nup"));
        if is_nup && package.is_file() && super::nup_folder::will_unpack(&install, package) {
            written.push((package.parent().unwrap_or(package).to_path_buf(), written_for(bytes_of(package))));
        }
    }
    written.push((std::env::temp_dir(), TOOLS));
    written
}

/// The room for preparing `game` with the files the player gave, on each disk it writes on, what goes
/// on the same disk counted together: the first one short of room, else the game's. `None` when the
/// game's disk cannot tell.
pub fn room_for(game: &GameEntry, inputs: &HashMap<String, String>) -> Option<Room> {
    room_on(written(game, inputs))
}

/// The room on the disks of `written`, the first of them the game's.
fn room_on(written: Vec<(PathBuf, u64)>) -> Option<Room> {
    let mut disks: Vec<(String, PathBuf, u64)> = Vec::new();
    for (folder, bytes) in written {
        let disk = disk_of(&folder);
        match disks.iter_mut().find(|(known, ..)| *known == disk) {
            Some((_, _, needed)) => *needed = needed.saturating_add(bytes),
            None => disks.push((disk, folder, bytes)),
        }
    }
    let mut rooms = disks.into_iter().map(|(disk, folder, needed)| {
        crate::drives::room_of(&folder).map(|(free, _)| Room { needed, free, disk })
    });
    let game = rooms.next()??;
    Some(rooms.flatten().find(Room::is_short).filter(|_| !game.is_short()).unwrap_or(game))
}

/// Gigabytes for the player: what is needed rounded up, what is left rounded down.
fn gigabytes(bytes: u64, up: bool) -> u64 {
    if up {
        bytes.div_ceil(GIB)
    } else {
        bytes / GIB
    }
}

/// The coded error a preparation stops with, before it starts, when the room is short. The disk comes
/// last: a Linux one's folder may hold anything (RP-09).
pub fn refusal(room: &Room) -> Option<String> {
    room.is_short().then(|| {
        format!("LOW_SPACE|{}|{}|{}", gigabytes(room.needed, true), gigabytes(room.free, false), room.disk)
    })
}

/// The last of the lines an error is made of: the one it failed on.
fn last_line(said: &str) -> &str {
    said.rsplit(" | ").next().unwrap_or(said)
}

/// Whether a program failed on a full disk, by what it said last: in the words of Python, Rust, the
/// linker and the system, in English or in French, and by the codes of this system (112 is a full disk
/// on Windows, a host down on Linux). A warning before another error is not the one it failed on.
pub(super) fn ran_out_of_room(said: &str) -> bool {
    names_a_full_disk(last_line(said))
}

fn names_a_full_disk(line: &str) -> bool {
    let last = line.to_lowercase();
    let words = [
        "no space left on device",
        "not enough space on the disk",
        "espace insuffisant sur le disque",
        "the disk is full",
        "le disque est plein",
        "aucun espace disponible sur le périphérique",
        "disk quota exceeded",
        "quota de disque dépassé",
        "insufficient disk space",
        "lnk1180",
        "[errno 28]",
        "[errno 122]",
        "error_disk_full",
        "error_handle_disk_full",
    ];
    let codes: &[&str] = if cfg!(windows) {
        &["(os error 112)", "(os error 39)", "[winerror 112]", "[winerror 39]"]
    } else {
        &["(os error 28)", "(os error 122)"]
    };
    words.iter().chain(codes).any(|sign| last.contains(sign))
}

/// The disks of the paths a line names: `D:\Dumps\x.nup`, or `/run/media/deck/x`. A copy names two, what it reads and
/// what it writes.
fn disks_named(line: &str) -> Vec<PathBuf> {
    let bytes = line.as_bytes();
    let windows = (0..bytes.len().saturating_sub(2)).filter(|&at| {
        bytes[at].is_ascii_alphabetic()
            && bytes[at + 1] == b':'
            && matches!(bytes[at + 2], b'\\' | b'/')
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric())
    });
    #[cfg_attr(windows, allow(unused_mut))]
    let mut named: Vec<PathBuf> = windows.map(|at| PathBuf::from(format!("{}:\\", bytes[at] as char))).collect();
    // Between quotes, as Python and the GNU tools write them
    #[cfg(not(windows))]
    for quoted in ["'/", "\"/", "\u{2018}/"] {
        for (at, _) in line.match_indices(quoted) {
            let from = at + line[at..].chars().next().map_or(1, char::len_utf8);
            named.push(line[from..].chars().take_while(|c| !matches!(c, '\'' | '"' | '\u{2019}')).collect::<String>().into());
        }
    }
    named
}

/// Of the disks an error names and of those a preparation wrote on, the one that is full: a disk of its last line,
/// when it is nearly full, else another that is. With none (what filled it has gone since), the only one it names, else
/// the game's. A traceback names the disk of its own script first, a copy the one it reads from (P-6).
fn full_one(error: &str, places: &[PathBuf], room: &dyn Fn(&Path) -> Option<(u64, String)>) -> Option<(u64, String)> {
    let named: Vec<(u64, String)> = disks_named(last_line(error)).iter().filter_map(|disk| room(disk)).collect();
    let fullest = |disks: &mut dyn Iterator<Item = (u64, String)>| disks.filter(|(free, _)| *free < TOOLS).min_by_key(|(free, _)| *free);
    let alone = named.first().filter(|first| named.iter().all(|other| other.1 == first.1)).cloned();
    fullest(&mut named.into_iter())
        .or_else(|| fullest(&mut places.iter().filter_map(|place| room(place))))
        .or(alone)
        .or_else(|| places.first().and_then(|game| room(game)))
}

/// The error of a preparation that filled a disk, as such: the disk and the room left on it. `places`: those it wrote
/// on, the game's folder first, the files given, the temporary folder. Any other error as it is. Said too when a line
/// before the last one names a full disk and one of them is: a build tool has the last word after its compiler (P-6).
pub(super) fn or_disk_full(error: String, places: &[PathBuf]) -> String {
    let room = |place: &Path| Some((crate::drives::room_of(place)?.0, disk_of(place)));
    let full = match ran_out_of_room(&error) {
        true => full_one(&error, places, &room),
        false if error.split(" | ").any(|line| names_a_full_disk(line) && !line.to_lowercase().contains("warning")) => {
            places.iter().filter_map(|place| room(place)).filter(|(free, _)| *free < GIB).min_by_key(|(free, _)| *free)
        }
        false => None,
    };
    match full {
        Some((free, disk)) => format!("DISK_FULL|{}|{}", gigabytes(free, false), disk),
        None => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preparation_wants_its_files_again_and_some_more() {
        // HeyListen's .nup of 23.9 GiB: about 29.4 GiB, as Windows counts them; an N64 ROM: the tools' 2
        assert_eq!(needed_for(25_622_267_860) / GIB, 29);
        assert_eq!(needed_for(8 << 20).div_ceil(GIB), 3);
        assert_eq!(needed_for(0), 2 * GIB);
        assert_eq!(needed_for(u64::MAX), u64::MAX);
    }

    #[test]
    fn short_room_is_said_with_both_sizes_and_its_disk_last() {
        let short = Room { needed: 31 * GIB + 1, free: 12 * GIB + GIB / 2, disk: "I:".into() };
        assert_eq!(refusal(&short).as_deref(), Some("LOW_SPACE|32|12|I:"));
        let enough = Room { needed: 31 * GIB, free: 31 * GIB, disk: "F:".into() };
        assert!(!enough.is_short());
        assert_eq!(refusal(&enough), None);
        // RP-09: a Linux disk's folder with a bar in it stays whole, at the end
        let odd = Room { needed: 31 * GIB, free: GIB, disk: "/run/media/deck/Jeux|Deck".into() };
        assert!(refusal(&odd).unwrap().ends_with("|31|1|/run/media/deck/Jeux|Deck"));
    }

    #[test]
    fn a_full_disk_is_known_by_what_the_builder_said() {
        let mut full = vec![
            "PREPARE_FAILED|OSError: [Errno 28] No space left on device: 'romfs/Scene/x.bin'",
            "PREPARE_FAILED|OSError: [WinError 112] Espace insuffisant sur le disque",
            "PREPARE_FAILED|IOException: There is not enough space on the disk.",
            // RP-05
            "PREPARE_FAILED|io error: Le disque est plein.",
            "PREPARE_FAILED|cp: erreur d'écriture: Aucun espace disponible sur le périphérique",
            "PREPARE_FAILED|OSError: [Errno 122] Disk quota exceeded",
            "PREPARE_FAILED|LINK : fatal error LNK1180: insufficient disk space to complete link",
        ];
        let theirs = if cfg!(windows) {
            ["PREPARE_FAILED|error: failed to write: (os error 112)", "PREPARE_FAILED|io error (os error 39)"]
        } else {
            ["PREPARE_FAILED|io error: No space left on device (os error 28)", "PREPARE_FAILED|write failed (os error 122)"]
        };
        full.extend(theirs);
        for said in full {
            assert!(ran_out_of_room(said), "{said}");
        }
        let others = if cfg!(windows) { "PREPARE_FAILED|out of paper (os error 28)" } else { "PREPARE_FAILED|host down (os error 112)" };
        for said in [
            "PREPARE_EXIT_CODE|28",
            "PREPARE_FAILED|[Errno 2] No such file",
            "PREPARE_FAILED|os error 1120",
            "PREPARE_CANCELLED",
            others,
            // A warning, then the error it failed on
            "PREPARE_FAILED|warning: cache not saved: No space left on device | error: unknown option --dlss",
        ] {
            assert!(!ran_out_of_room(said), "{said}");
        }
    }

    #[test]
    fn a_full_disk_is_the_one_that_filled() {
        let temp = std::env::temp_dir();
        assert_eq!(or_disk_full("PREPARE_EXIT_CODE|1".into(), &[temp.clone()]), "PREPARE_EXIT_CODE|1");
        let full = or_disk_full("PREPARE_FAILED|[Errno 28] No space left on device".into(), &[temp.clone()]);
        let parts: Vec<&str> = full.splitn(3, '|').collect();
        assert_eq!((parts.len(), parts[0], parts[2]), (3, "DISK_FULL", disk_of(&temp).as_str()), "{full}");
        assert!(parts[1].parse::<u64>().is_ok(), "{full}");
        // RP-02: the disk the error names, not the game's
        #[cfg(windows)]
        {
            let named = disks_named(r"OSError: [Errno 28] No space left on device: 'C:\Dumps\HeyListen.partial\x.bin'");
            assert_eq!(named, [PathBuf::from("C:\\")]);
            let full = or_disk_full(r"PREPARE_FAILED|OSError: [Errno 28] No space left on device: 'C:\Dumps\x.bin'".into(), &[PathBuf::from("Z:\\nowhere")]);
            assert!(full.starts_with("DISK_FULL|") && full.ends_with("|C:"), "{full}");
        }
        assert!(disks_named("[Errno 28] No space left on device").is_empty());
    }

    /// P-6: of the disks around an error, the one that is full, never the script's nor the one a copy reads from.
    #[cfg(windows)]
    #[test]
    fn the_full_disk_is_told_from_the_others_named() {
        let room = |place: &Path| {
            let disk = disk_of(place);
            let free = match disk.as_str() { "D:" => 0, "G:" => 3 * GIB, _ => 800 * GIB };
            Some((free, disk))
        };
        let places = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let full = |error: &str, on: &[&str]| full_one(error, &places(on), &room).unwrap().1;
        // Python's last lines: its own library's path first
        let trace = r#"PREPARE_FAILED|File "C:\Python311\Lib\shutil.py", line 200 | fdst_write(buf) | OSError: [Errno 28] No space left on device"#;
        assert_eq!(full(trace, &[r"F:\Games\x", r"D:\Dumps\x.nup"]), "D:");
        assert_eq!(full(trace, &[r"F:\Games\x"]), "F:");
        // What a copy reads, then what it writes
        assert_eq!(full(r"failed to copy E:\a to D:\b: (os error 112)", &[r"F:\Games\x"]), "D:");
        // What filled it has gone since: the only one it names
        assert_eq!(full(r"cannot write G:\a\b.bin (os error 112)", &[r"F:\Games\x"]), "G:");
        assert_eq!(full(r"failed to copy E:\a to G:\b: (os error 112)", &[r"F:\Games\x"]), "F:");
        // A build tool's last word after its compiler's: only told when a disk is full now
        let cargo = "PREPARE_FAILED|error: failed to write x.rlib: No space left on device | error: could not compile x".to_string();
        assert_eq!(or_disk_full(cargo.clone(), &[]), cargo);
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
        // The game's folder is not there yet: the room is the one of the folder it goes in, its tools with it
        let game = root.join("game");
        let room = room_on(vec![(game.clone(), written_for(10_024)), (std::env::temp_dir(), TOOLS)]).expect("the disk of the temporary folder");
        assert_eq!(room.needed, needed_for(10_024));
        assert!(room.free > 0);
        assert!(!room.disk.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// B-6: a folder given that is a junction counts what it leads to.
    #[cfg(windows)]
    #[test]
    fn a_folder_given_as_a_junction_counts_what_it_holds() {
        let root = std::env::temp_dir().join(format!("mango-room-{}", uuid::Uuid::new_v4()));
        let (dump, link) = (root.join("dump"), root.join("link"));
        std::fs::create_dir_all(&dump).unwrap();
        std::fs::write(dump.join("main.nso"), vec![0u8; 3000]).unwrap();
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&dump).output().unwrap();
        assert!(made.status.success());
        assert_eq!(bytes_of(&link), 3000);
        // One inside a folder is not followed
        std::fs::create_dir_all(root.join("outer")).unwrap();
        let inner = root.join("outer").join("link");
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&inner).arg(&dump).output().unwrap();
        assert_eq!(bytes_of(&root.join("outer")), 0);
        let _ = std::fs::remove_dir(&inner);
        let _ = std::fs::remove_dir(&link);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
