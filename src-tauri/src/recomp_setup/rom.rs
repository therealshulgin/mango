//! The one dump of its game an SNES or NES recomp was built from: found in the dump folders by its
//! CRC-32, checked as the project will, and put beside its exe.

use super::*;
use crate::dumps::archives::{readable, GameFile};

const ROM_EXTENSIONS: [&str; 3] = ["sfc", "smc", "nes"];

/// What a project's ROM is, by the name it wants: an SNES ROM goes beside its exe without the header old
/// copiers added; an NES one keeps its iNES header, which its program reads, and is known by what follows:
/// without that header, it is no dump its program can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Snes,
    Nes,
}

fn kind_of(wanted: &RomWanted) -> Kind {
    if wanted.file.to_ascii_lowercase().ends_with(".nes") { Kind::Nes } else { Kind::Snes }
}

/// The part of a ROM that tells which dump it is, as No-Intro gives its CRC-32: nothing for an NES file
/// without its iNES header.
fn identity(kind: Kind, rom: &[u8]) -> Option<&[u8]> {
    match kind {
        Kind::Snes => Some(headerless(rom)),
        Kind::Nes => crate::emulation::nes::payload(rom),
    }
}

/// A catalog's ROM Mango can act on: a name for the player, a plain file name for the project's
/// folder, a CRC-32, and a SHA-256 and a SHA-1 if any.
pub fn is_sound(rom: &RomWanted) -> bool {
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    !rom.name.trim().is_empty()
        && rom.name.chars().count() <= 200
        && is_plain_rom_name(&rom.file)
        && hex(&rom.crc32, 8)
        && rom.sha256.as_deref().is_none_or(|s| hex(s, 64))
        && rom.sha1.as_deref().is_none_or(|s| hex(s, 40))
}

/// A file name of the project's folder, never a path nor a device: `zelda.sfc`, `Super Metroid (Japan,
/// USA).sfc`.
fn is_plain_rom_name(file: &str) -> bool {
    (1..=120).contains(&file.len())
        && !file.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !file.chars().any(char::is_control)
        && !file.starts_with('.')
        && !file.ends_with([' ', '.'])
        && !crate::guards::is_device_name(file)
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

/// SHA-1, as No-Intro gives each dump's (FIPS 180-4): what tells it from any other of its CRC-32.
fn sha1_hex(data: &[u8]) -> String {
    let mut state: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, word) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*word);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (kept, value) in state.iter_mut().zip([a, b, c, d, e]) {
            *kept = kept.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

/// `rom` is the dump `wanted` names: an SNES ROM with or without a copier header, an NES one with its
/// iNES header, as the file beside the exe holds them.
pub fn is_wanted(rom: &[u8], wanted: &RomWanted) -> bool {
    identity(kind_of(wanted), rom).is_some_and(|rom| {
        format!("{:08x}", crc32(rom)).eq_ignore_ascii_case(&wanted.crc32)
            && wanted.sha256.as_deref().is_none_or(|s| sha256_hex(rom).eq_ignore_ascii_case(s))
            && wanted.sha1.as_deref().is_none_or(|s| sha1_hex(rom).eq_ignore_ascii_case(s))
    })
}

/// A file of this extension is a ROM of this console's: never another console's of the same content.
fn is_of(kind: Kind, ext: &str) -> bool {
    match kind {
        Kind::Snes => crate::emulation::snes::ROM_EXTENSIONS.contains(&ext),
        Kind::Nes => crate::emulation::nes::ROM_EXTENSIONS.contains(&ext),
    }
}

/// Bigger than any ROM of its console, with its header: never read.
fn max_rom(kind: Kind) -> u64 {
    match kind {
        Kind::Snes => crate::emulation::snes::MAX_ROM_SIZE + 512,
        Kind::Nes => crate::emulation::nes::MAX_ROM_SIZE,
    }
}

/// A ROM as it goes beside the exe: an SNES one without a copier header, an NES one with its iNES header
/// and without the trainer some carry, which no recomp reads.
fn as_placed(kind: Kind, data: Vec<u8>) -> Option<Vec<u8>> {
    match kind {
        Kind::Snes => Some(headerless(&data).to_vec()),
        Kind::Nes => crate::emulation::nes::without_trainer(&data),
    }
}

/// The ROM a dump file holds, as it goes beside the exe: a `.sfc` or a `.smc`, a `.nes`, or the one such
/// file of an archive.
fn rom_in(path: &Path, kind: Kind) -> Option<Vec<u8>> {
    let rom = GameFile::at(path).filter(|rom| rom.size <= max_rom(kind) && is_of(kind, &rom.ext))?;
    as_placed(kind, rom.all()?)
}

/// What a dump file holds: the CRC-32 of its ROM, as No-Intro gives it, and the ROM as it goes beside the
/// exe when it had to be read for it. An archive tells the CRC-32 without being unpacked, unless its ROM
/// carries a header: a copier's (SNES), always (NES). `Err` when the file could not be read this time.
fn read_dump(path: &Path, kind: Kind) -> Result<(Option<u32>, Option<Vec<u8>>), ()> {
    let Some(rom) = GameFile::at(path) else {
        return if readable(path) { Ok((None, None)) } else { Err(()) };
    };
    if !is_of(kind, &rom.ext) || rom.size > max_rom(kind) {
        return Ok((None, None));
    }
    if let Some(told) = rom.crc32.filter(|_| kind == Kind::Snes && rom.size % 1024 != 512) {
        return Ok((Some(told), None));
    }
    let data = rom.all().ok_or(())?;
    let crc = identity(kind, &data).map(crc32);
    Ok((crc, as_placed(kind, data)))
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

/// Past this many files, those not seen in a search are forgotten, wherever they are.
const MAX_INDEXED: usize = 50_000;
/// A long search keeps what it read every this many files: stopped, it starts again from there.
const KEPT_EVERY: usize = 200;

/// One index a console: a search forgets the files it no longer sees, which would be the other's.
fn index_path(kind: Kind) -> PathBuf {
    crate::config::app_data_dir().join(match kind {
        Kind::Snes => "rom-index.json",
        Kind::Nes => "nes-rom-index.json",
    })
}

fn load_index(path: &Path) -> Index {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_index(path: &Path, index: &Index) {
    if let Ok(bytes) = serde_json::to_vec(index) {
        let _ = crate::config::write_atomic(path, &bytes);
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
#[cfg(test)]
fn search(wanted: &RomWanted, files: Vec<PathBuf>, index: &mut Index) -> (Option<Vec<u8>>, bool) {
    search_keeping(wanted, files, index, &mut |_| {})
}

/// The same, giving `keep` what it read so far, now and then.
fn search_keeping(wanted: &RomWanted, files: Vec<PathBuf>, index: &mut Index, keep: &mut dyn FnMut(&Index)) -> (Option<Vec<u8>>, bool) {
    let Ok(want) = u32::from_str_radix(&wanted.crc32, 16) else {
        return (None, false);
    };
    let kind = kind_of(wanted);
    let (mut changed, mut read) = (false, 0);
    let mut seen = HashSet::new();
    for path in files {
        let key = path.to_string_lossy().into_owned();
        let (size, modified) = stamp(&path);
        seen.insert(key.clone());
        let known = index.files.get(&key).filter(|known| (known.size, known.modified) == (size, modified));
        let (crc, rom) = match known {
            Some(known) => (known.crc32, None),
            None => {
                // Not read this time: asked again the next, never taken for a file without a ROM
                let Ok((crc32, rom)) = read_dump(&path, kind) else {
                    continue;
                };
                index.files.insert(key, Known { size, modified, crc32 });
                (changed, read) = (true, read + 1);
                if read % KEPT_EVERY == 0 {
                    keep(index);
                }
                (crc32, rom)
            }
        };
        if crc != Some(want) {
            continue;
        }
        if let Some(rom) = rom.or_else(|| rom_in(&path, kind)).filter(|rom| is_wanted(rom, wanted)) {
            return (Some(rom), changed);
        }
    }
    (None, forget_gone(index, &seen) || changed)
}

/// Every file of the dump folders seen: those gone are forgotten, unless their folder is not there at all,
/// on a disk unplugged or a NAS asleep. Whether any was.
fn forget_gone(index: &mut Index, seen: &HashSet<String>) -> bool {
    let before = index.files.len();
    let mut there: HashMap<PathBuf, bool> = HashMap::new();
    index.files.retain(|key, _| {
        let folder = Path::new(key).parent().map(Path::to_path_buf).unwrap_or_default();
        seen.contains(key) || !*there.entry(folder).or_insert_with_key(|folder| folder.is_dir())
    });
    if index.files.len() > MAX_INDEXED {
        index.files.retain(|key, _| seen.contains(key));
    }
    index.files.len() != before
}

/// The dump `wanted` names, from the SNES or NES ROMs of the dump folders.
pub fn find(wanted: &RomWanted, dump_dirs: &[String]) -> Option<Vec<u8>> {
    let _one = SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    let kind = kind_of(wanted);
    let path = index_path(kind);
    let mut index = load_index(&path);
    let candidates = match kind {
        Kind::Snes => crate::dumps::snes_roms(dump_dirs),
        Kind::Nes => crate::dumps::nes_roms(dump_dirs),
    };
    // What the archives of the dump folders hold, learned on the way, is kept for the next time
    crate::dumps::archives::keep();
    let (found, changed) = search_keeping(wanted, candidates, &mut index, &mut |index| save_index(&path, index));
    if changed {
        save_index(&path, &index);
    }
    found
}

/// Whether the dump `wanted` names is beside the exe already: a file the size of a ROM, never more.
pub fn rom_in_place(dir: &Path, wanted: &RomWanted) -> bool {
    if !is_plain_rom_name(&wanted.file) {
        return false;
    }
    let path = dir.join(&wanted.file);
    let fits = std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() <= max_rom(kind_of(wanted)));
    fits && std::fs::read(&path).is_ok_and(|data| is_wanted(&data, wanted))
}

/// Puts `rom` beside the exe under the name the project looks for. What is there under that name, another version or
/// a patched one, is the player's: kept beside, as `<name>.old` (N-13). False when it could not.
pub fn put_rom(dir: &Path, wanted: &RomWanted, rom: &[u8]) -> bool {
    if !is_plain_rom_name(&wanted.file) {
        return false;
    }
    let path = dir.join(&wanted.file);
    let aside = path.exists().then(|| {
        let free = |n: u32| dir.join(if n == 1 { format!("{}.old", wanted.file) } else { format!("{}.old{n}", wanted.file) });
        (1..100).map(free).find(|aside| !aside.exists())
    });
    if let Some(aside) = &aside {
        if !aside.as_ref().is_some_and(|aside| std::fs::rename(&path, aside).is_ok()) {
            return false;
        }
    }
    let put = crate::config::write_atomic(&path, rom).is_ok();
    if let (false, Some(Some(aside))) = (put, &aside) {
        let _ = std::fs::rename(aside, &path);
    }
    put
}

/// Puts `rom` on the first line of `rom.cfg`, beside the exe: a file name, never a path that would not
/// read back as one line.
pub(super) fn name_rom_in_cfg(dir: &Path, rom: &str) {
    if rom.is_empty() || rom.contains(['\n', '\r']) {
        return;
    }
    let cfg = dir.join("rom.cfg");
    let first = std::fs::read_to_string(&cfg)
        .ok()
        .and_then(|text| text.lines().next().map(|line| line.trim().to_string()));
    if first.as_deref() != Some(rom) {
        let _ = crate::config::write_atomic(&cfg, format!("{rom}\n").as_bytes());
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
            sha1: None,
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

    /// RN-14: the SHA-1 No-Intro gives, checked on FIPS 180's own examples.
    #[test]
    fn sha1_is_the_one_no_intro_gives() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
        assert_eq!(sha1_hex(&[b'a'; 1_000_000]), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
        // A dump of the same CRC-32 and another SHA-1 is not the one wanted
        let rom = rom_bytes(1);
        let want = RomWanted { sha256: None, sha1: Some(sha1_hex(&rom)), ..wanted(&rom) };
        assert!(is_sound(&want) && is_wanted(&rom, &want));
        assert!(!is_wanted(&rom, &RomWanted { sha1: Some("0".repeat(40)), ..want.clone() }));
        assert!(!is_sound(&RomWanted { sha1: Some("abc".into()), ..want }));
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
        // N-13: the player's own file under that name stays, beside
        for (n, theirs) in [("game.sfc.old", b"patched one"), ("game.sfc.old2", b"another one")] {
            std::fs::write(game.join("game.sfc"), theirs).unwrap();
            assert!(put_rom(&game, &want, &rom) && rom_in_place(&game, &want));
            assert_eq!(std::fs::read(game.join(n)).unwrap(), theirs);
        }

        // A dump with a copier header, outside any zip, is found too
        let loose = dir.path().join("loose");
        std::fs::create_dir_all(&loose).unwrap();
        let mut headered = vec![0u8; 512];
        headered.extend_from_slice(&rom);
        std::fs::write(loose.join("Test Game (USA).smc"), &headered).unwrap();
        // In a .7z, with the header or without
        use crate::dumps::archives::tests::sevenzipped;
        sevenzipped(&loose.join("a.7z"), &[("Test Game (USA).sfc", &rom)], false);
        sevenzipped(&loose.join("b.7z"), &[("Test Game (USA).smc", &headered)], false);
        for name in ["Test Game (USA).smc", "a.7z", "b.7z"] {
            let (found, _) = search(&want, vec![loose.join(name)], &mut Index::default());
            assert_eq!(found.as_deref(), Some(&rom[..]), "{name}");
        }
    }

    #[test]
    fn an_nes_rom_is_known_without_its_header_and_put_beside_the_exe_with_it() {
        let dir = TempDir::new();
        let (dumps, game) = (dir.path().join("dumps"), dir.path().join("game"));
        std::fs::create_dir_all(&dumps).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        // As No-Intro lists it: the CRC-32 of what follows the iNES header
        let payload = rom_bytes(4);
        let mut nes = b"NES\x1A\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        nes.extend_from_slice(&payload);
        let want = RomWanted {
            name: "Test Game (USA)".into(),
            file: "Test Game (USA).nes".into(),
            crc32: format!("{:08x}", crc32(&payload)),
            sha256: Some(sha256_hex(&payload)),
            sha1: None,
        };
        assert!(is_sound(&want));
        zip_of(&dumps.join("Test Game (USA).zip"), "Test Game (USA).nes", &nes);
        // Another header on the same game (NES 2.0) changes nothing of it
        let mut nes2 = nes.clone();
        nes2[7] = 0x08;
        std::fs::write(dumps.join("Test Game (USA) (NES 2.0).nes"), &nes2).unwrap();
        for (name, whole) in [("Test Game (USA).zip", &nes), ("Test Game (USA) (NES 2.0).nes", &nes2)] {
            let (found, _) = search(&want, vec![dumps.join(name)], &mut Index::default());
            assert_eq!(found.as_ref(), Some(whole), "{name}: the whole file, header and all");
        }
        assert!(put_rom(&game, &want, &nes));
        assert!(rom_in_place(&game, &want));
        assert_eq!(std::fs::read(game.join("Test Game (USA).nes")).unwrap(), nes);
        // An SNES ROM of the same content is not it
        zip_of(&dumps.join("Other.zip"), "Test Game (USA).sfc", &payload);
        let (found, _) = search(&want, vec![dumps.join("Other.zip")], &mut Index::default());
        assert!(found.is_none());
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
        let gone = dir.path().join("gone.zip").to_string_lossy().into_owned();
        index.files.insert(gone.clone(), Known { size: 1, modified: 1, crc32: Some(1) });
        let (_, changed) = search(&wanted(&rom_bytes(9)), vec![dir.path().join("a.zip")], &mut index);
        assert!(changed);
        assert!(!index.files.contains_key(&gone));
        assert_eq!(index.files.len(), 1);
    }

    #[test]
    fn rom_cfg_names_the_rom_put_beside_the_exe() {
        let dir = TempDir::new();
        let rom = dir.path().join("dkc2.sfc").to_string_lossy().into_owned();
        name_rom_in_cfg(dir.path(), &rom);
        let text = std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap();
        assert_eq!(text.trim_end(), rom);
        // The game rewrites it as it was: left alone
        std::fs::write(dir.path().join("rom.cfg"), format!("{rom}\r\n")).unwrap();
        name_rom_in_cfg(dir.path(), &rom);
        assert!(std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap().ends_with("\r\n"));
        // RN-09: never a name on two lines
        name_rom_in_cfg(dir.path(), "Mario.nes\nother");
        assert!(std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap().starts_with(&rom));
        name_rom_in_cfg(dir.path(), "Monster Party (USA).nes");
        assert_eq!(std::fs::read_to_string(dir.path().join("rom.cfg")).unwrap(), "Monster Party (USA).nes\n");
    }

    /// R-2 and RN-04: an NES file without its iNES header is not the dump its program
    /// reads; one with a trainer goes beside the exe without it.
    #[test]
    fn an_nes_file_without_its_header_is_not_the_wanted_dump() {
        let dir = TempDir::new();
        let payload = rom_bytes(5);
        let want = RomWanted {
            name: "Test Game (USA)".into(),
            file: "Test Game (USA).nes".into(),
            crc32: format!("{:08x}", crc32(&payload)),
            sha256: None,
            sha1: None,
        };
        std::fs::write(dir.path().join("Test Game (USA).nes"), &payload).unwrap();
        let (found, _) = search(&want, vec![dir.path().join("Test Game (USA).nes")], &mut Index::default());
        assert!(found.is_none(), "a headerless file was taken for the dump");
        assert!(!rom_in_place(dir.path(), &want), "a headerless file beside the exe was kept");
        // With a trainer: found, and put there without it
        let mut header = b"NES\x1A\x02\x00\x04\x00\x00\x00\x00\x00\x00\x00\x00\x00".to_vec();
        let mut trained = header.clone();
        trained.extend_from_slice(&[0xAA; 512]);
        trained.extend_from_slice(&payload);
        std::fs::write(dir.path().join("trained.nes"), &trained).unwrap();
        let (found, _) = search(&want, vec![dir.path().join("trained.nes")], &mut Index::default());
        header[6] = 0;
        header.extend_from_slice(&payload);
        assert_eq!(found, Some(header));
        // Said to carry a trainer, too short for one
        std::fs::write(dir.path().join("short.nes"), &trained[..100]).unwrap();
        let (found, _) = search(&want, vec![dir.path().join("short.nes")], &mut Index::default());
        assert!(found.is_none());
    }

    /// RN-09: a ROM beside the exe is a file of a ROM's size, under a plain name.
    #[test]
    fn what_is_beside_the_exe_is_read_only_when_it_may_be_the_rom() {
        let dir = TempDir::new();
        let rom = rom_bytes(1);
        for file in ["CON.nes", "nul.sfc", "COM1.nes"] {
            assert!(!is_sound(&RomWanted { file: file.into(), ..wanted(&rom) }), "{file}");
        }
        let big = RomWanted { file: "big.nes".into(), ..wanted(&rom) };
        std::fs::File::create(dir.path().join("big.nes")).unwrap().set_len(crate::emulation::nes::MAX_ROM_SIZE + 1).unwrap();
        assert!(!rom_in_place(dir.path(), &big));
    }

    /// R-5: a file that could not be read is asked again, never noted as holding nothing;
    /// RN-07: the files of a folder that is not there stay in the index.
    #[test]
    fn a_file_not_read_and_a_folder_not_there_are_not_forgotten() {
        let dir = TempDir::new();
        let rom = rom_bytes(1);
        let want = wanted(&rom);
        let gone = dir.path().join("gone.zip");
        let mut index = Index::default();
        let (_, changed) = search(&want, vec![gone.clone()], &mut index);
        assert!(!index.files.contains_key(&*gone.to_string_lossy()), "a file not read is not noted");
        assert!(!changed);
        let unplugged = Path::new("Q:\\unplugged\\Zelda.zip").to_string_lossy().into_owned();
        index.files.insert(unplugged.clone(), Known { size: 1, modified: 1, crc32: Some(1) });
        zip_of(&dir.path().join("a.zip"), "a.sfc", &rom);
        let (found, _) = search(&want, vec![dir.path().join("a.zip")], &mut index);
        assert!(found.is_some());
        let (_, _) = search(&wanted(&rom_bytes(9)), vec![dir.path().join("a.zip")], &mut index);
        assert!(index.files.contains_key(&unplugged), "its disk is not there: kept for when it is");
    }
}
