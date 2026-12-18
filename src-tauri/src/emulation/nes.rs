//! What Mango reads from an NES ROM, a `.nes` file or the one such file of an archive: its identity, from
//! the iNES header in front of every dump of a cartridge and the start of its program. The header has no
//! title: the game is named after its file, as collections name them.

use crate::dumps::archives::GameFile;
use std::path::Path;

/// File extension of an NES ROM, alone or in an archive.
pub const ROM_EXTENSIONS: [&str; 1] = ["nes"];
/// "NES" and an end-of-file mark, then the cartridge's board: 16 bytes in all.
const MAGIC: [u8; 4] = *b"NES\x1A";
const HEADER_LEN: u64 = 16;
/// The smallest cartridge holds 16 KB of program.
pub const MIN_ROM_SIZE: u64 = HEADER_LEN + 0x4000;
/// The biggest, multicarts aside, hold 1 MB.
pub const MAX_ROM_SIZE: u64 = 8 * 1024 * 1024;
/// What of the program goes into a game's id: enough to tell two games apart, little to read.
const PROGRAM_READ: u64 = 0x2000;

/// What the library keeps of an NES ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NesHeader {
    /// The header, the start of the program and the ROM's size: the same dump keeps them when renamed,
    /// moved or zipped.
    block: Vec<u8>,
    size: u64,
}

impl NesHeader {
    /// Library id: stable for a given dump, and safe for file names (`is_safe_game_id`).
    pub fn game_id(&self) -> String {
        // FNV-1a over the header, the start of the program and the size
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in self.block.iter().copied().chain(self.size.to_le_bytes()) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("nes-{hash:016x}")
    }
}

/// The header of a ROM whose first bytes are `head`, and whose whole size is `size`: `None` when it is no
/// iNES dump, or holds no program.
fn header_from(head: &[u8], size: u64) -> Option<NesHeader> {
    if head.len() < HEADER_LEN as usize || head[..4] != MAGIC {
        return None;
    }
    // Its program in 16 KB banks; NES 2.0 headers give the upper bits in byte 9
    let nes2 = head[7] & 0x0C == 0x08;
    let banks = u16::from(head[4]) | if nes2 { u16::from(head[9] & 0x0F) << 8 } else { 0 };
    if banks == 0 {
        return None;
    }
    Some(NesHeader { block: head.to_vec(), size })
}

/// The header of an NES ROM file, alone or in an archive.
pub fn read_header(path: &Path) -> Option<NesHeader> {
    let rom = GameFile::at(path)?;
    if !ROM_EXTENSIONS.contains(&rom.ext.as_str()) || !(MIN_ROM_SIZE..=MAX_ROM_SIZE).contains(&rom.size) {
        return None;
    }
    header_from(&rom.start(HEADER_LEN + PROGRAM_READ)?, rom.size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dumps::archives::tests::{sevenzipped, zipped};

    /// An NROM cartridge of `banks` 16 KB banks of program and one 8 KB bank of graphics, its program
    /// starting with `first`.
    pub(crate) fn rom(banks: u8, first: u8) -> Vec<u8> {
        let mut data = vec![0u8; 16 + usize::from(banks) * 0x4000 + 0x2000];
        data[..4].copy_from_slice(b"NES\x1A");
        data[4] = banks;
        data[5] = 1;
        data[16] = first;
        data
    }

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("mango-tests").join(format!("nes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_ines_dump_is_read_and_anything_else_is_not() {
        let data = rom(2, 0x78);
        let header = header_from(&data, data.len() as u64).unwrap();
        assert!(header.game_id().starts_with("nes-") && header.game_id().len() == 20);
        // Not an iNES dump
        assert!(header_from(&vec![0u8; data.len()], data.len() as u64).is_none());
        // A header without any program
        let mut empty = data.clone();
        empty[4] = 0;
        assert!(header_from(&empty, empty.len() as u64).is_none());
        // NES 2.0 gives the upper bits of a big program's size in byte 9
        empty[7] = 0x08;
        empty[9] = 0x01;
        assert!(header_from(&empty, empty.len() as u64).is_some());
    }

    #[test]
    fn two_games_are_two_ids_and_one_dump_keeps_its_own() {
        let id = |data: &[u8]| header_from(data, data.len() as u64).unwrap().game_id();
        let (a, b) = (rom(2, 0x78), rom(2, 0xA9));
        assert_ne!(id(&a), id(&b));
        assert_eq!(id(&a), id(&a.clone()));
    }

    #[test]
    fn a_zipped_rom_is_the_same_game() {
        let dir = temp_dir();
        let data = rom(2, 0x78);
        let plain = dir.join("Duck Hunt (World).nes");
        std::fs::write(&plain, &data).unwrap();
        let (zip, seven, other) = (dir.join("a.zip"), dir.join("b.7z"), dir.join("c.zip"));
        zipped(&zip, &[("Duck Hunt (World).nes", &data)]);
        sevenzipped(&seven, &[("Duck Hunt (World).nes", &data)], false);
        let id = read_header(&plain).unwrap().game_id();
        assert_eq!([&zip, &seven].map(|path| read_header(path).unwrap().game_id()), [id.clone(), id]);
        // An archive of something else, of several ROMs, or of another console's game, is no NES game
        zipped(&other, &[("readme.txt", b"hello")]);
        assert!(read_header(&other).is_none());
        zipped(&other, &[("a.nes", &data), ("b.nes", &data)]);
        assert!(read_header(&other).is_none());
        zipped(&other, &[("a.sfc", &data)]);
        assert!(read_header(&other).is_none());
        // Too small for any cartridge
        let tiny = dir.join("tiny.nes");
        std::fs::write(&tiny, &data[..0x100]).unwrap();
        assert!(read_header(&tiny).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real collection, read only: `MANGO_NES_ROMS=<folder>`, with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_a_real_nes_collection_is_read() {
        let Some(dir) = std::env::var_os("MANGO_NES_ROMS") else {
            return;
        };
        let started = std::time::Instant::now();
        let (mut read, mut missed, mut ids) = (0, Vec::new(), std::collections::HashMap::new());
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|e| ["zip", "7z", "nes"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
                continue;
            }
            match read_header(&path) {
                Some(header) => {
                    read += 1;
                    ids.entry(header.game_id()).or_insert_with(Vec::new).push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
                None => missed.push(path.file_name().unwrap().to_string_lossy().into_owned()),
            }
        }
        let shared: Vec<_> = ids.values().filter(|names| names.len() > 1).collect();
        println!("{read} read, {} missed, {} ids shared, in {:?}", missed.len(), shared.len(), started.elapsed());
        for name in missed.iter().take(20) {
            println!("  missed: {name}");
        }
        for names in shared.iter().take(10) {
            println!("  shared: {names:?}");
        }
    }
}
