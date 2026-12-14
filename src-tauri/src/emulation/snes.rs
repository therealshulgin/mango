//! What Mango reads from an SNES ROM, a `.sfc` or `.smc` file or the one such file of a `.zip`: its
//! identity and title, from the header the cartridge carries.

use std::io::{Read, Seek};
use std::path::Path;

/// File extensions of an SNES ROM, alone or in a `.zip`.
pub const ROM_EXTENSIONS: [&str; 2] = ["sfc", "smc"];
/// The largest cartridge holds 6 MB (ExHiROM); a copier header adds 512 bytes.
pub const MAX_ROM_SIZE: u64 = 12 * 1024 * 1024;
/// Smaller files are no SNES game: the smallest cartridges hold 128 KB.
pub const MIN_ROM_SIZE: u64 = 0x8000;

/// Where a header may be, from the start of the ROM: LoROM, HiROM, ExHiROM.
const HEADER_AT: [u64; 3] = [0x7FC0, 0xFFC0, 0x40_FFC0];
const HEADER_LEN: usize = 0x20;
/// A copier's header in front of the ROM, when its size is not a whole number of kilobytes.
const COPIER_HEADER: u64 = 512;

/// What the library keeps of an SNES ROM's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnesHeader {
    /// The title the cartridge carries, trimmed: "SUPER MARIOWORLD".
    pub title: String,
    /// The header's 32 bytes and the ROM's size: the same dump keeps them when renamed, moved or zipped.
    block: [u8; HEADER_LEN],
    size: u64,
}

impl SnesHeader {
    /// Library id: stable for a given dump, and safe for file names (`is_safe_game_id`).
    pub fn game_id(&self) -> String {
        // FNV-1a over the header and the size
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in self.block.iter().copied().chain(self.size.to_le_bytes()) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("snes-{hash:016x}")
    }
}

/// How much a header looks like one: its checksum and complement, its map mode, a readable title.
fn score(block: &[u8]) -> i32 {
    let word = |at: usize| u16::from_le_bytes([block[at], block[at + 1]]);
    let mut score = 0;
    if word(0x1C) ^ word(0x1E) == 0xFFFF {
        score += 4;
    }
    // LoROM, HiROM, SA-1, ExHiROM..., slow or fast
    if matches!(block[0x15] & 0xEF, 0x20..=0x25 | 0x2A) {
        score += 2;
    }
    let readable = block[..21].iter().filter(|&&b| (0x20..0x7F).contains(&b) || (0xA1..=0xDF).contains(&b)).count();
    if readable == 21 {
        score += 2;
    }
    score
}

/// The header of a ROM whose first bytes are `head`, and whose whole size is `size`; `tail`, when
/// given, holds the bytes from 0x40FFC0 on, for an ExHiROM.
fn header_from(head: &[u8], tail: Option<&[u8]>, size: u64) -> Option<SnesHeader> {
    let skip = if size % 1024 == COPIER_HEADER { COPIER_HEADER } else { 0 };
    let data_size = size - skip;
    let block_at = |at: u64| -> Option<&[u8]> {
        let start = (skip + at) as usize;
        if at == HEADER_AT[2] {
            return tail.filter(|t| t.len() >= HEADER_LEN).map(|t| &t[..HEADER_LEN]);
        }
        head.get(start..start + HEADER_LEN)
    };
    let (_, block) = HEADER_AT
        .iter()
        .filter(|&&at| at + HEADER_LEN as u64 <= data_size)
        .filter_map(|&at| block_at(at).map(|b| (score(b), b)))
        // The first of the best: a LoROM's header before what its code may hold further on
        .rev()
        .max_by_key(|(score, _)| *score)
        .filter(|(score, _)| *score >= 4)?;
    let title: String = block[..21]
        .iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
        .collect();
    Some(SnesHeader {
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        block: block.try_into().ok()?,
        size: data_size,
    })
}

/// Reads the header from a ROM of `size` bytes, given as a reader from its start.
fn read_from(mut rom: impl Read, size: u64) -> Option<SnesHeader> {
    if !(MIN_ROM_SIZE..=MAX_ROM_SIZE).contains(&size) {
        return None;
    }
    let head_len = (COPIER_HEADER + HEADER_AT[1]) as usize + HEADER_LEN;
    let mut head = Vec::with_capacity(head_len);
    (&mut rom).take(head_len as u64).read_to_end(&mut head).ok()?;
    // An ExHiROM keeps its header past 4 MB
    let tail = if size > HEADER_AT[2] + COPIER_HEADER {
        let skip = if size % 1024 == COPIER_HEADER { COPIER_HEADER } else { 0 };
        let to = skip + HEADER_AT[2] - head.len() as u64;
        std::io::copy(&mut (&mut rom).take(to), &mut std::io::sink()).ok()?;
        let mut tail = Vec::with_capacity(HEADER_LEN);
        rom.take(HEADER_LEN as u64).read_to_end(&mut tail).ok()?;
        Some(tail)
    } else {
        None
    };
    header_from(&head, tail.as_deref(), size)
}

fn has_rom_extension(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ROM_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// The SNES ROM in a `.zip`: its only `.sfc` or `.smc` file. `None` for an archive holding none, or
/// several (a collection, a hack with its original).
pub(crate) fn zipped_rom<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> Option<usize> {
    let mut roms = (0..archive.len()).filter(|&i| {
        archive
            .name_for_index(i)
            .is_some_and(|name| !name.ends_with('/') && has_rom_extension(name))
    });
    let first = roms.next()?;
    roms.next().is_none().then_some(first)
}

/// An archive that may hold a ROM, its pictures and its notes: not one of gigabytes, nor one that says it
/// holds millions of files, for which the zip crate would first take the memory.
pub(crate) fn open_zip(path: &Path) -> Option<zip::ZipArchive<std::io::BufReader<std::fs::File>>> {
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 16 * MAX_ROM_SIZE || crate::updater::declared_zip_entries(&mut file).ok()? > 10_000 {
        return None;
    }
    zip::ZipArchive::new(std::io::BufReader::new(file)).ok()
}

/// A `.zip` holding one SNES ROM, by its name: nothing is unpacked.
pub fn is_rom_zip(path: &Path) -> bool {
    open_zip(path).is_some_and(|mut archive| zipped_rom(&mut archive).is_some())
}

/// The header of an SNES ROM file, zipped or not.
pub fn read_header(path: &Path) -> Option<SnesHeader> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext == "zip" {
        let mut archive = open_zip(path)?;
        let index = zipped_rom(&mut archive)?;
        let rom = archive.by_index(index).ok()?;
        let size = rom.size();
        return read_from(rom, size);
    }
    if !has_rom_extension(&path.to_string_lossy()) {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    read_from(std::io::BufReader::new(file), size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A ROM of `size` bytes with a valid header at `at`.
    fn rom(size: usize, at: usize, title: &str, map_mode: u8) -> Vec<u8> {
        let mut data = vec![0xFFu8; size];
        let mut name = [b' '; 21];
        name[..title.len()].copy_from_slice(title.as_bytes());
        data[at..at + 21].copy_from_slice(&name);
        data[at + 0x15] = map_mode;
        let checksum: u16 = 0x1234;
        data[at + 0x1C..at + 0x1E].copy_from_slice(&(!checksum).to_le_bytes());
        data[at + 0x1E..at + 0x20].copy_from_slice(&checksum.to_le_bytes());
        data
    }

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("mango-tests").join(format!("snes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zipped(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> std::path::PathBuf {
        let path = dir.join(name);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (inner, data) in files {
            zip.start_file(*inner, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn lorom_hirom_and_exhirom_headers_are_found() {
        let lorom = header_from(&rom(0x80000, 0x7FC0, "SUPER MARIOWORLD", 0x20), None, 0x80000).unwrap();
        assert_eq!(lorom.title, "SUPER MARIOWORLD");
        let hirom = rom(0x40_0000, 0xFFC0, "DONKEY KONG COUNTRY", 0x31);
        assert_eq!(header_from(&hirom, None, 0x40_0000).unwrap().title, "DONKEY KONG COUNTRY");
        let exhirom = rom(0x60_0000, 0x40_FFC0, "TALES OF PHANTASIA", 0x35);
        let read = read_from(std::io::Cursor::new(&exhirom), exhirom.len() as u64).unwrap();
        assert_eq!(read.title, "TALES OF PHANTASIA");
        // Not a cartridge's header
        assert!(header_from(&vec![0u8; 0x80000], None, 0x80000).is_none());
    }

    #[test]
    fn a_copier_header_changes_nothing_of_the_game() {
        let plain = rom(0x80000, 0x7FC0, "F-ZERO", 0x20);
        let with_copier = [vec![0u8; 512], plain.clone()].concat();
        let a = read_from(std::io::Cursor::new(&plain), plain.len() as u64).unwrap();
        let b = read_from(std::io::Cursor::new(&with_copier), with_copier.len() as u64).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.game_id(), b.game_id());
        assert!(a.game_id().starts_with("snes-") && a.game_id().len() == 21);
    }

    #[test]
    fn a_zipped_rom_is_the_same_game() {
        let dir = temp_dir();
        let data = rom(0x80000, 0x7FC0, "SUPER METROID", 0x30);
        let plain = dir.join("Super Metroid (Japan, USA) (En,Ja).sfc");
        std::fs::write(&plain, &data).unwrap();
        let zip = zipped(&dir, "Super Metroid (Japan, USA) (En,Ja).zip", &[("Super Metroid (Japan, USA) (En,Ja).sfc", &data)]);
        let (a, b) = (read_header(&plain).unwrap(), read_header(&zip).unwrap());
        assert_eq!(a.game_id(), b.game_id());
        // A zip of something else, or of several ROMs, is no game
        let other = zipped(&dir, "readme.zip", &[("readme.txt", b"hello")]);
        assert!(read_header(&other).is_none());
        let two = zipped(&dir, "two.zip", &[("a.sfc", &data), ("b.smc", &data)]);
        assert!(read_header(&two).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real collection, read only: `MANGO_SNES_ROMS=<folder>`, with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_a_real_snes_collection_is_read() {
        let Some(dir) = std::env::var_os("MANGO_SNES_ROMS") else {
            return;
        };
        let started = std::time::Instant::now();
        let (mut read, mut missed, mut ids) = (0, Vec::new(), std::collections::HashMap::new());
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip") || has_rom_extension(&path.to_string_lossy())) {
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

    #[test]
    fn two_dumps_of_one_game_are_two_games() {
        let usa = rom(0x80000, 0x7FC0, "SUPER MARIOWORLD", 0x20);
        let mut rev1 = usa.clone();
        rev1[0x7FC0 + 0x1B] = 1;
        let id = |data: &[u8]| header_from(data, None, data.len() as u64).unwrap().game_id();
        assert_ne!(id(&usa), id(&rev1));
    }
}
