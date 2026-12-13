//! The one dump of its game an SNES recomp was built from: found in the dump folders by its CRC-32,
//! checked as the project will, and put beside its exe.

use super::*;

const ROM_EXTENSIONS: [&str; 2] = ["sfc", "smc"];

/// A catalog's ROM Mango can act on: a name for the player, a plain file name for the project's
/// folder, a CRC-32, and a SHA-256 if any.
pub fn is_sound(rom: &RomWanted) -> bool {
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    !rom.name.trim().is_empty()
        && rom.name.chars().count() <= 200
        && is_plain_rom_name(&rom.file)
        && hex(&rom.crc32, 8)
        && rom.sha256.as_deref().is_none_or(|s| hex(s, 64))
}

/// A file name of the project's folder, never a path: `zelda.sfc`, `Super Metroid (Japan, USA).sfc`.
fn is_plain_rom_name(file: &str) -> bool {
    (1..=120).contains(&file.len())
        && !file.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !file.chars().any(char::is_control)
        && !file.starts_with('.')
        && !file.ends_with([' ', '.'])
        && Path::new(file)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ROM_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// CRC-32 as zip files and No-Intro give it.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &b| CRC_TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8))
}

/// A ROM without the 512 bytes old copiers put in front of it.
pub fn headerless(data: &[u8]) -> &[u8] {
    if data.len() % 1024 == 512 {
        &data[512..]
    } else {
        data
    }
}

fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// `rom`, without a copier header, is the dump `wanted` names.
pub fn is_wanted(rom: &[u8], wanted: &RomWanted) -> bool {
    format!("{:08x}", crc32(rom)).eq_ignore_ascii_case(&wanted.crc32)
        && wanted.sha256.as_deref().is_none_or(|s| sha256_hex(rom).eq_ignore_ascii_case(s))
}

fn is_zip(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// Bigger than any SNES ROM with its copier header: never read.
const MAX_ROM: u64 = crate::emulation::snes::MAX_ROM_SIZE + 512;

/// The ROM a dump file holds, without a copier header: a `.sfc`, a `.smc`, or a `.zip` of one.
fn rom_in(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let data = if is_zip(path) {
        let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
        let index = crate::emulation::snes::zipped_rom(&mut archive)?;
        let entry = archive.by_index(index).ok()?;
        if entry.size() > MAX_ROM {
            return None;
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry.take(MAX_ROM).read_to_end(&mut data).ok()?;
        data
    } else {
        if file.metadata().ok()?.len() > MAX_ROM {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAX_ROM).read_to_end(&mut data).ok()?;
        data
    };
    Some(headerless(&data).to_vec())
}

/// The CRC-32 of the ROM a dump file holds. A zip tells it without being unpacked, unless its ROM
/// carries a copier header.
fn crc_in(path: &Path) -> Option<u32> {
    if is_zip(path) {
        let file = std::fs::File::open(path).ok()?;
        let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
        let index = crate::emulation::snes::zipped_rom(&mut archive)?;
        let entry = archive.by_index_raw(index).ok()?;
        if entry.size() % 1024 != 512 {
            return Some(entry.crc32());
        }
    }
    rom_in(path).map(|rom| crc32(&rom))
}

/// What each file of the dump folders was found to hold, kept between sessions: the 1,847 zips of
/// a collection take 13 s to read on a hard disk, their sizes and dates a moment.
#[derive(Default, Serialize, Deserialize)]
struct Index {
    files: HashMap<String, Known>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Known {
    size: u64,
    modified: u64,
    /// `None` for a file that holds no ROM.
    crc32: Option<u32>,
}

/// One search at a time: two at once would each write the index.
static SEARCH: Mutex<()> = Mutex::new(());

fn index_path() -> PathBuf {
    crate::config::app_data_dir().join("rom-index.json")
}

fn load_index(path: &Path) -> Index {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_index(path: &Path, index: &Index) {
    let Ok(bytes) = serde_json::to_vec(index) else {
        return;
    };
    let part = path.with_extension("json.part");
    if std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path)).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

fn stamp(path: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    (meta.len(), modified)
}

/// The dump `wanted` names among `files`, by the CRC-32 of each (from `index`, or read and kept
/// there), then checked whole.
fn search(wanted: &RomWanted, files: Vec<PathBuf>, index: &mut Index) -> (Option<Vec<u8>>, bool) {
    let Ok(want) = u32::from_str_radix(&wanted.crc32, 16) else {
        return (None, false);
    };
    let mut changed = false;
    let mut seen = HashSet::new();
    for path in files {
        let key = path.to_string_lossy().into_owned();
        let (size, modified) = stamp(&path);
        let crc = match index.files.get(&key) {
            Some(known) if (known.size, known.modified) == (size, modified) => known.crc32,
            _ => {
                let crc32 = crc_in(&path);
                index.files.insert(key.clone(), Known { size, modified, crc32 });
                changed = true;
                crc32
            }
        };
        seen.insert(key);
        if crc == Some(want) {
            if let Some(rom) = rom_in(&path).filter(|rom| is_wanted(rom, wanted)) {
                return (Some(rom), changed);
            }
        }
    }
    // Every file seen: those gone are forgotten
    let before = index.files.len();
    index.files.retain(|key, _| seen.contains(key));
    (None, changed || index.files.len() != before)
}

/// The dump `wanted` names, from the SNES ROMs of the dump folders.
pub fn find(wanted: &RomWanted, dump_dirs: &[String]) -> Option<Vec<u8>> {
    let _one = SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    let path = index_path();
    let mut index = load_index(&path);
    let (found, changed) = search(wanted, crate::dumps::snes_roms(dump_dirs), &mut index);
    if changed {
        save_index(&path, &index);
    }
    found
}

/// Whether the dump `wanted` names is beside the exe already.
pub fn rom_in_place(dir: &Path, wanted: &RomWanted) -> bool {
    std::fs::read(dir.join(&wanted.file)).is_ok_and(|data| is_wanted(headerless(&data), wanted))
}

/// Puts `rom` beside the exe under the name the project looks for. False when it could not.
pub fn put_rom(dir: &Path, wanted: &RomWanted, rom: &[u8]) -> bool {
    if !is_plain_rom_name(&wanted.file) {
        return false;
    }
    let target = dir.join(&wanted.file);
    let part = dir.join(format!("{}.part", wanted.file));
    let written = std::fs::write(&part, rom).and_then(|()| std::fs::rename(&part, &target));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written.is_ok()
}

/// Puts the path of `rom` on the first line of `rom.cfg`, beside the exe.
pub(super) fn name_rom_in_cfg(dir: &Path, rom: &Path) {
    let cfg = dir.join("rom.cfg");
    let path = rom.to_string_lossy();
    let first = std::fs::read_to_string(&cfg)
        .ok()
        .and_then(|text| text.lines().next().map(|line| line.trim().to_string()));
    if first.as_deref() != Some(path.as_ref()) {
        let _ = std::fs::write(&cfg, format!("{path}\n"));
    }
}

/// The ROM beside the exe: there already, or found in the dump folders and put there, with a word
/// for the player. False when it is not there.
pub(super) async fn place_rom(app: &AppHandle, game: &GameEntry, dir: &Path, wanted: RomWanted, dump_dirs: &[String]) -> bool {
    let (in_place, checked) = (dir.to_path_buf(), wanted.clone());
    if tokio::task::spawn_blocking(move || rom_in_place(&in_place, &checked)).await.unwrap_or(false) {
        return true;
    }
    let rom = json!({ "rom": wanted.name });
    emit_progress(app, &game.id, &game.name, "rom", 0.5, ProgressText::key("progress.romSearch"), None, false);
    let (target, dumps) = (dir.to_path_buf(), dump_dirs.to_vec());
    let placed = tokio::task::spawn_blocking(move || {
        find(&wanted, &dumps).is_some_and(|found| put_rom(&target, &wanted, &found))
    })
    .await
    .unwrap_or(false);
    if placed {
        emit_progress(app, &game.id, &game.name, "done", 1.0, ProgressText::with("progress.romFound", rom), None, true);
    } else {
        emit_warning(app, &game.id, &game.name, ProgressText::with("progress.romMissing", rom));
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("mango-recomp-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wanted(rom: &[u8]) -> RomWanted {
        RomWanted {
            name: "Test Game (USA)".into(),
            file: "game.sfc".into(),
            crc32: format!("{:08X}", crc32(rom)),
            sha256: Some(sha256_hex(rom)),
        }
    }

    fn zip_of(path: &Path, inner: &str, data: &[u8]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        zip.start_file(inner, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap();
    }

    fn rom_bytes(seed: u8) -> Vec<u8> {
        (0..0x8000u32).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    #[test]
    fn crc32_is_the_one_of_zip_files() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn a_copier_header_is_left_out() {
        let rom = rom_bytes(1);
        let mut headered = vec![0u8; 512];
        headered.extend_from_slice(&rom);
        assert_eq!(headerless(&headered), &rom[..]);
        assert_eq!(headerless(&rom), &rom[..]);
    }

    #[test]
    fn only_sound_roms_are_taken_from_a_catalog() {
        let good = wanted(&rom_bytes(1));
        assert!(is_sound(&good));
        let without_sha = RomWanted { sha256: None, ..good.clone() };
        assert!(is_sound(&without_sha));
        for file in ["../zelda.sfc", "C:\\zelda.sfc", "sub/zelda.sfc", "zelda.exe", "zelda.ini", ".sfc", "zelda.sfc ", ""] {
            assert!(!is_sound(&RomWanted { file: file.into(), ..good.clone() }), "{file}");
        }
        assert!(is_sound(&RomWanted { file: "Super Metroid (Japan, USA) (En,Ja).sfc".into(), ..good.clone() }));
        assert!(!is_sound(&RomWanted { crc32: "77AAC2F".into(), ..good.clone() }));
        assert!(!is_sound(&RomWanted { crc32: "777AAC2G".into(), ..good.clone() }));
        assert!(!is_sound(&RomWanted { sha256: Some("abc".into()), ..good.clone() }));
        assert!(!is_sound(&RomWanted { name: " ".into(), ..good }));
    }

    #[test]
    fn the_wanted_dump_is_found_zipped_or_not_and_put_beside_the_exe() {
        let dir = TempDir::new();
        let (dumps, game) = (dir.path().join("dumps"), dir.path().join("game"));
        std::fs::create_dir_all(&dumps).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        let (other, rom) = (rom_bytes(2), rom_bytes(1));
        zip_of(&dumps.join("Other (Europe).zip"), "Other (Europe).sfc", &other);
        zip_of(&dumps.join("Test Game (USA).zip"), "Test Game (USA).sfc", &rom);
        let want = wanted(&rom);
        let files = || vec![dumps.join("Other (Europe).zip"), dumps.join("Test Game (USA).zip")];

        let mut index = Index::default();
        let (found, changed) = search(&want, files(), &mut index);
        assert_eq!(found.as_deref(), Some(&rom[..]));
        assert!(changed);
        // Read once: the second search finds it from the index
        assert_eq!(index.files.len(), 2);
        let (again, changed) = search(&want, files(), &mut index);
        assert_eq!(again.as_deref(), Some(&rom[..]));
        assert!(!changed);

        assert!(!rom_in_place(&game, &want));
        assert!(put_rom(&game, &want, &rom));
        assert!(rom_in_place(&game, &want));
        assert!(!game.join("game.sfc.part").exists());

        // A dump with a copier header, outside any zip, is found too
        let loose = dir.path().join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        let mut headered = vec![0u8; 512];
        headered.extend_from_slice(&rom);
        std::fs::write(loose.join("Test Game (USA).smc"), &headered).unwrap();
        let (found, _) = search(&want, vec![loose.join("Test Game (USA).smc")], &mut Index::default());
        assert_eq!(found.as_deref(), Some(&rom[..]));
    }

    #[test]
    fn another_dump_of_the_game_is_not_taken() {
        let dir = TempDir::new();
        let europe = rom_bytes(3);
        zip_of(&dir.path().join("Test Game (Europe).zip"), "Test Game (Europe).sfc", &europe);
        let want = wanted(&rom_bytes(1));
        let mut index = Index::default();
        let (found, _) = search(&want, vec![dir.path().join("Test Game (Europe).zip")], &mut index);
        assert!(found.is_none());
        // The same CRC-32 with another SHA-256 is not it either
        let collision = RomWanted { crc32: format!("{:08x}", crc32(&europe)), ..want };
        let (found, _) = search(&collision, vec![dir.path().join("Test Game (Europe).zip")], &mut index);
        assert!(found.is_none());
    }

    #[test]
    fn files_gone_leave_the_index() {
        let dir = TempDir::new();
        let rom = rom_bytes(1);
        zip_of(&dir.path().join("a.zip"), "a.sfc", &rom);
        let mut index = Index::default();
        index.files.insert("Z:\\gone.zip".into(), Known { size: 1, modified: 1, crc32: Some(1) });
        let (_, changed) = search(&wanted(&rom_bytes(9)), vec![dir.path().join("a.zip")], &mut index);
        assert!(changed);
        assert!(!index.files.contains_key("Z:\\gone.zip"));
        assert_eq!(index.files.len(), 1);
    }

    #[test]
    fn rom_cfg_names_the_rom_put_beside_the_exe() {
        let dir = TempDir::new();
        let rom = dir.path().join("dkc2.sfc");
        name_rom_in_cfg(dir.path(), &rom);
        let text = std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap();
        assert_eq!(text.trim_end(), rom.to_string_lossy());
        // The game rewrites it as it was: left alone
        std::fs::write(dir.path().join("rom.cfg"), format!("{}\r\n", rom.to_string_lossy())).unwrap();
        name_rom_in_cfg(dir.path(), &rom);
        assert!(std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap().ends_with("\r\n"));
    }
}
