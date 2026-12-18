//! What Mango reads from an NES ROM, a `.nes` file or the one such file of an archive: its identity, the
//! CRC-32 of what the cartridge holds (its program and graphics, as No-Intro lists them) and their size.
//! The iNES header in front of every dump only says how much there is: two headers on the same dump are
//! the same game. The header has no title: the game is named after its file, as collections name them.

use crate::dumps::archives::GameFile;
use crate::recomp_setup::crc32;
use std::path::Path;

/// File extension of an NES ROM, alone or in an archive.
pub const ROM_EXTENSIONS: [&str; 1] = ["nes"];
/// "NES" and an end-of-file mark, then the cartridge's board: 16 bytes in all.
const MAGIC: [u8; 4] = *b"NES\x1A";
const HEADER_LEN: usize = 16;
/// What some dumps carry between the header and the program, for the copiers of old.
const TRAINER_LEN: usize = 512;
/// The smallest cartridge holds 8 KB of program.
pub const MIN_ROM_SIZE: u64 = HEADER_LEN as u64 + 0x2000;
/// The biggest, multicarts aside, hold 1 MB.
pub const MAX_ROM_SIZE: u64 = 8 * 1024 * 1024;
/// An archive of one such ROM: it may be smaller than its ROM, never much bigger.
pub const MAX_PACKED_SIZE: u64 = MAX_ROM_SIZE + 0x10_0000;

/// What the iNES header of a dump says follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Board {
    trainer: bool,
    program: u64,
    graphics: u64,
}

/// The board the header at the start of `data` describes: `None` when it is no iNES header, or says there
/// is no program.
fn board_of(data: &[u8]) -> Option<Board> {
    if data.len() < HEADER_LEN || data[..4] != MAGIC {
        return None;
    }
    // NES 2.0 headers give the upper bits of each size in byte 9, or an exponent and a multiplier
    let nes2 = data[7] & 0x0C == 0x08;
    let size = |low: u8, high: u8, unit: u64| -> u64 {
        match (nes2, high) {
            (false, _) => u64::from(low) * unit,
            (true, 0x0F) => {
                let (exponent, multiplier) = (u32::from(low >> 2), u64::from(low & 0x03) * 2 + 1);
                1u64.checked_shl(exponent).map_or(u64::MAX, |power| power.saturating_mul(multiplier))
            }
            (true, _) => (u64::from(high) << 8 | u64::from(low)) * unit,
        }
    };
    let program = size(data[4], data[9] & 0x0F, 0x4000);
    let graphics = size(data[5], data[9] >> 4, 0x2000);
    (program > 0).then_some(Board { trainer: data[6] & 0x04 != 0, program, graphics })
}

/// An NES dump without its iNES header, nor the trainer some carry after it: what No-Intro's CRC-32 is of.
/// `None` when it has no such header, or nothing after it.
pub fn payload(data: &[u8]) -> Option<&[u8]> {
    let board = board_of(data)?;
    let from = HEADER_LEN + if board.trainer { TRAINER_LEN } else { 0 };
    data.get(from..).filter(|rest| !rest.is_empty())
}

/// The same dump with its header and without a trainer: what a program built from the cartridge reads.
pub fn without_trainer(data: &[u8]) -> Option<Vec<u8>> {
    let rest = payload(data)?;
    let mut plain = data[..HEADER_LEN].to_vec();
    plain[6] &= !0x04;
    plain.extend_from_slice(rest);
    Some(plain)
}

/// What the library keeps of an NES ROM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NesHeader {
    /// The CRC-32 and the size of what the cartridge holds: the same dump keeps them when renamed, moved,
    /// zipped or given another header.
    crc: u32,
    size: u64,
}

impl NesHeader {
    /// Library id: stable for a given dump, and safe for file names (`is_safe_game_id`).
    pub fn game_id(&self) -> String {
        format!("nes-{:08x}{:08x}", self.crc, self.size)
    }
}

/// The dump `data`, of `size` bytes, and whether it holds all its header says: `None` when it is no iNES
/// dump, or its program is cut short. Graphics a little short, as some tools leave them, still play.
fn dump_from(data: &[u8], size: u64) -> Option<(NesHeader, bool)> {
    if data.len() as u64 != size {
        return None;
    }
    let board = board_of(data)?;
    let held = payload(data)?;
    let whole = held.len() as u64 >= board.program.saturating_add(board.graphics);
    (held.len() as u64 >= board.program).then(|| (NesHeader { crc: crc32(held), size: held.len() as u64 }, whole))
}

/// An NES ROM file, alone or in an archive: read whole, a megabyte at most for a cartridge.
fn read(path: &Path) -> Option<(NesHeader, bool)> {
    let rom = GameFile::at(path)?;
    if !ROM_EXTENSIONS.contains(&rom.ext.as_str()) || !(MIN_ROM_SIZE..=MAX_ROM_SIZE).contains(&rom.size) {
        return None;
    }
    dump_from(&rom.start(rom.size)?, rom.size)
}

/// The header of an NES ROM file, alone or in an archive, and what it heads.
pub fn read_header(path: &Path) -> Option<NesHeader> {
    read(path).map(|(header, _)| header)
}

/// Whether an NES ROM file holds all its header says: the check of a dump.
pub fn is_whole_dump(path: &Path) -> bool {
    read(path).is_some_and(|(_, whole)| whole)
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

    fn dump(data: &[u8]) -> Option<NesHeader> {
        dump_from(data, data.len() as u64).map(|(header, _)| header)
    }

    fn whole(data: &[u8]) -> bool {
        dump_from(data, data.len() as u64).is_some_and(|(_, whole)| whole)
    }

    #[test]
    fn an_ines_dump_is_read_and_anything_else_is_not() {
        let data = rom(2, 0x78);
        let header = dump(&data).unwrap();
        assert!(header.game_id().starts_with("nes-") && header.game_id().len() == 20);
        assert!(crate::artwork::is_safe_game_id(&header.game_id()));
        // Not an iNES dump
        assert!(dump(&vec![0u8; data.len()]).is_none());
        // A header without any program
        let mut empty = data.clone();
        empty[4] = 0;
        assert!(dump(&empty).is_none());
        // NES 2.0 gives the upper bits of a big program's size in byte 9: 256 banks more, not there
        empty[7] = 0x08;
        empty[9] = 0x01;
        assert!(board_of(&empty).is_some_and(|board| board.program == 0x100 * 0x4000));
        assert!(dump(&empty).is_none(), "4 MB said, 40 KB there");
        // Or an exponent and a multiplier: 2^13 x 1, 8 KB of program
        let mut small = vec![0u8; 16 + 0x2000];
        small[..4].copy_from_slice(b"NES\x1A");
        small[4] = 13 << 2;
        small[7] = 0x08;
        small[9] = 0x0F;
        assert!(dump(&small).is_some());
        assert!(dump(&small[..small.len() - 1]).is_none());
    }

    /// RN-06: a dump whose program is cut short is no game, whatever its header says; one a little
    /// short of its graphics plays, and its check says it is not whole.
    #[test]
    fn a_dump_cut_short_is_no_game() {
        let data = rom(8, 0x78);
        assert!(dump(&data).is_some() && whole(&data));
        let short = &data[..data.len() - 213];
        assert!(dump(short).is_some() && !whole(short), "213 bytes short of its graphics");
        assert!(dump(&data[..16 + 0x4000]).is_none(), "a bank of program out of eight");
        // What an archive says it holds, and does not give
        assert!(dump_from(&data[..16], data.len() as u64).is_none());
        // More than it says, as some dumps have, is the game all the same
        let mut more = data.clone();
        more.extend_from_slice(&[0u8; 0x2000]);
        assert!(dump(&more).is_some());
        // A trainer said and not there
        let mut trained = data[..16].to_vec();
        trained[6] |= 0x04;
        trained.extend_from_slice(&[0u8; 100]);
        assert!(payload(&trained).is_none());
    }

    #[test]
    fn two_games_are_two_ids_and_one_dump_keeps_its_own() {
        let id = |data: &[u8]| dump(data).unwrap().game_id();
        let (a, b) = (rom(2, 0x78), rom(2, 0xA9));
        assert_ne!(id(&a), id(&b));
        assert_eq!(id(&a), id(&a.clone()));
    }

    /// E-1, E-2 and RN-02: a dump is known by its program and graphics, whatever its
    /// header says, and by all of them.
    #[test]
    fn an_nes_game_is_known_by_its_content() {
        let id = |data: &[u8]| dump(data).unwrap().game_id();
        let a = rom(2, 0x78);
        let mut graphics = a.clone();
        graphics[16 + 2 * 0x4000] ^= 0xFF;
        let mut later = a.clone();
        later[16 + 0x2000] ^= 0xFF;
        assert_ne!(id(&a), id(&graphics), "another graphics");
        assert_ne!(id(&a), id(&later), "another program past 8 KB");
        // Another header on the same dump: NES 2.0, the junk old tools left in its last bytes, a trainer
        let mut nes2 = a.clone();
        nes2[7] = 0x08;
        let mut junk = a.clone();
        junk[8..15].copy_from_slice(b"DiskDud");
        let mut trained = a[..16].to_vec();
        trained[6] |= 0x04;
        trained.extend_from_slice(&[0xAA; 512]);
        trained.extend_from_slice(&a[16..]);
        for (other, what) in [(&nes2, "NES 2.0"), (&junk, "junk"), (&trained, "trainer")] {
            assert_eq!(id(&a), id(other), "{what}");
        }
        // The id holds the CRC-32 No-Intro gives the game
        assert!(id(&a).starts_with(&format!("nes-{:08x}", crc32(&a[16..]))));
        // Without its trainer, the dump is the plain one
        assert_eq!(without_trainer(&trained).unwrap(), a);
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
