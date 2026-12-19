//! Games kept in an archive, as collections often are, one `.zip` or `.7z` a game: the one game file it
//! holds is known by its name and read from there. An archive of several games is left alone.

use super::discs::{read_any_disc, DISC_EXTENSIONS};
use super::*;
use crate::updater::declared_zip_entries;
use serde::{Deserialize, Serialize};
use sevenz_rust2::{ArchiveReader, EntryDecision, Password};
use std::io::{self, BufReader, Write};
use std::sync::{Mutex, MutexGuard};

pub(crate) const ARCHIVE_EXTENSIONS: [&str; 2] = ["zip", "7z"];
/// What a ROM is called in an archive, `.rom` and `.bin` left out: too many files are.
const N64_IN_ARCHIVES: [&str; 3] = ["z64", "n64", "v64"];
const SNES_IN_ARCHIVES: [&str; 2] = ["sfc", "smc"];
const NES_IN_ARCHIVES: [&str; 1] = ["nes"];
/// More than a game comes with, pictures and notes included. One that says it holds millions of files would
/// take the memory before it is read.
const MAX_FILES: u64 = 10_000;
/// What opening a `.7z` may take of the memory, in kilobytes: its dictionary, for the most part. A disc's is a
/// gigabyte at most; a small archive's, the 256 MB of 7-Zip's strongest level and what goes with it (N-8).
const MAX_MEMORY_KB: usize = 1 << 20;
const SMALL_MEMORY_KB: usize = 288 << 10;
/// What a small archive is, there: a cartridge's.
const SMALL_ARCHIVE: u64 = 64 * 1024 * 1024;
/// What may come before the game in the block of a `.7z`, which has to be unpacked to reach it: notes and
/// pictures, never this much.
const MAX_AHEAD: u64 = 256 * 1024 * 1024;

fn extension_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default()
}

pub(crate) fn is_archive(path: &Path) -> bool {
    ARCHIVE_EXTENSIONS.contains(&extension_of(&path.to_string_lossy()).as_str())
}

/// A game file by its name: never a folder, nor what a Mac adds beside each file (`__MACOSX/._Zelda.sfc`).
fn names_a_game(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let ext = extension_of(file);
    let ext = ext.as_str();
    !file.starts_with("._")
        && (N64_IN_ARCHIVES.contains(&ext) || SNES_IN_ARCHIVES.contains(&ext) || NES_IN_ARCHIVES.contains(&ext) || DISC_EXTENSIONS.contains(&ext))
}

/// A game's file, alone or in its archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GameFile {
    path: PathBuf,
    /// Its name in the archive, when it is in one.
    inside: Option<String>,
    /// What it is called after: `n64`, `sfc`, `iso`.
    pub(crate) ext: String,
    pub(crate) size: u64,
    /// As its archive gives it.
    pub(crate) crc32: Option<u32>,
}

impl GameFile {
    /// The file at `path`, or the only game file of the archive there: `None` when it holds none, or several
    /// (a collection, a hack with its original).
    pub(crate) fn at(path: &Path) -> Option<Self> {
        let found = |name: &str, size, crc32, inside| GameFile { path: path.to_path_buf(), inside, ext: extension_of(name), size, crc32 };
        if !is_archive(path) {
            let size = std::fs::metadata(path).ok().filter(|meta| meta.is_file())?.len();
            return Some(found(&path.to_string_lossy(), size, None, None));
        }
        if is_zip(path) {
            let mut zip = open_zip(path).ok()?;
            let mut games = (0..zip.len()).filter(|&i| zip.name_for_index(i).is_some_and(names_a_game));
            let (first, second) = (games.next()?, games.next());
            if second.is_some() {
                return None;
            }
            let entry = zip.by_index_raw(first).ok()?;
            return Some(found(entry.name(), entry.size(), Some(entry.crc32()), Some(entry.name().to_string())));
        }
        let reader = open_7z(path).ok()?;
        let archive = reader.archive();
        let mut games = archive.files.iter().enumerate().filter(|(_, f)| f.has_stream() && !f.is_directory() && names_a_game(f.name()));
        let ((index, first), second) = (games.next()?, games.next());
        let crc32 = first.has_crc.then_some(first.crc as u32);
        (second.is_none() && ahead_of(archive, index) <= MAX_AHEAD)
            .then(|| found(first.name(), first.size(), crc32, Some(first.name().to_string())))
    }

    /// Gives what it holds to `read`, from its start; with `whole`, all of it, then checked.
    fn read_with(&self, whole: bool, read: &mut dyn FnMut(&mut dyn Read) -> io::Result<()>) -> io::Result<()> {
        let Some(name) = &self.inside else {
            return read(&mut BufReader::new(File::open(&self.path)?));
        };
        if is_zip(&self.path) {
            let mut zip = open_zip(&self.path)?;
            let mut entry = zip.by_name(name).map_err(io::Error::other)?;
            return read(&mut entry);
        }
        let mut archive = open_7z(&self.path)?;
        if !whole {
            archive.set_thread_count(1);
        }
        let beside = packed_with(archive.archive(), name);
        let mut done = None;
        let walked = archive.for_each_entries_with_decision(|entry, content| {
            if done.is_some() {
                return Ok(EntryDecision::Stop);
            }
            // The blocks it is not in are left packed: what they hold is nothing to it, damaged or not (N-9)
            if entry.has_stream() && !beside.contains(entry.name()) {
                return Ok(EntryDecision::SkipBlock);
            }
            // What comes before it in its own has to be unpacked to reach it
            if entry.name() != name {
                return Ok(EntryDecision::Continue);
            }
            done = Some(read(content));
            Ok(if whole { EntryDecision::Continue } else { EntryDecision::Stop })
        });
        match done {
            Some(Ok(())) => walked.map_err(io::Error::other),
            Some(failed) => failed,
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Its first `len` bytes, or all of them when it is shorter.
    pub(crate) fn start(&self, len: u64) -> Option<Vec<u8>> {
        let mut head = Vec::with_capacity(len.min(self.size) as usize);
        self.read_with(false, &mut |content| content.take(len).read_to_end(&mut head).map(|_| ())).ok()?;
        Some(head)
    }

    /// All of it, checked: `None` when it does not read to its end, or is no longer what its archive says of it.
    pub(crate) fn all(&self) -> Option<Vec<u8>> {
        let data = self.start(self.size).filter(|data| data.len() as u64 == self.size)?;
        self.crc32.is_none_or(|crc| crate::recomp_setup::crc32(&data) == crc).then_some(data)
    }

    /// Copies it whole to `to`, saying how much is done as it goes. Never more than its archive says it
    /// holds: one that unpacks to more would fill the disk first.
    pub(crate) fn copy_to(&self, to: &mut dyn Write, said: &mut dyn FnMut(u64)) -> io::Result<()> {
        let mut copied = 0u64;
        let mut chunk = vec![0u8; 1 << 20];
        let size = self.size;
        self.read_with(true, &mut |content| {
            let mut content = content.take(size.saturating_add(1));
            loop {
                let n = content.read(&mut chunk)?;
                if n == 0 {
                    return Ok(());
                }
                copied += n as u64;
                if copied > size {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                to.write_all(&chunk[..n])?;
                said(copied);
            }
        })?;
        match copied == self.size {
            true => Ok(()),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

/// What has to be unpacked before the file `index` of a `.7z`, in its block.
fn ahead_of(archive: &sevenz_rust2::Archive, index: usize) -> u64 {
    let map = &archive.stream_map;
    let Some(first) = map.file_block_index.get(index).copied().flatten().and_then(|block| map.block_first_file_index.get(block)) else {
        return 0;
    };
    archive.files.get(*first..index).unwrap_or_default().iter().filter(|f| f.has_stream()).map(|f| f.size()).fold(0, u64::saturating_add)
}

/// The names of the files packed in the same block of a `.7z` as `name`, its own with them.
fn packed_with(archive: &sevenz_rust2::Archive, name: &str) -> HashSet<String> {
    let block_of = |index: usize| archive.stream_map.file_block_index.get(index).copied().flatten();
    let block = archive.files.iter().position(|f| f.has_stream() && f.name() == name).and_then(block_of);
    let with_it = |index: usize| block.is_some() && block_of(index) == block;
    archive.files.iter().enumerate().filter(|(index, _)| with_it(*index)).map(|(_, f)| f.name().to_string()).collect()
}

/// A file that opens and reads. One that does not may hold a game all the same, on a disk asleep or unplugged, in
/// the cloud, or held by another program.
pub(crate) fn readable(path: &Path) -> bool {
    File::open(path).and_then(|mut file| file.read(&mut [0u8; 1])).is_ok()
}

fn is_zip(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

fn open_zip(path: &Path) -> io::Result<zip::ZipArchive<BufReader<File>>> {
    let mut file = File::open(path)?;
    if declared_zip_entries(&mut file).map_err(io::Error::other)? > MAX_FILES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    zip::ZipArchive::new(BufReader::new(file)).map_err(io::Error::other)
}

fn open_7z(path: &Path) -> io::Result<ArchiveReader<BufReader<File>>> {
    let file = File::open(path)?;
    let memory = match file.metadata()?.len() <= SMALL_ARCHIVE {
        true => SMALL_MEMORY_KB,
        false => MAX_MEMORY_KB,
    };
    let reader = ArchiveReader::new_with_memory_limit(BufReader::new(file), Password::empty(), memory).map_err(io::Error::other)?;
    match reader.archive().files.len() as u64 > MAX_FILES {
        true => Err(io::ErrorKind::InvalidData.into()),
        false => Ok(reader),
    }
}

/// The console the archive at `path` holds a game of, by the name of its game file; for a disc, by what the
/// disc says: other consoles share its formats.
fn look_into(path: &Path) -> Option<&'static str> {
    let game = GameFile::at(path)?;
    match game.ext.as_str() {
        ext if N64_IN_ARCHIVES.contains(&ext) => Some("N64"),
        ext if SNES_IN_ARCHIVES.contains(&ext) => Some("SNES"),
        ext if NES_IN_ARCHIVES.contains(&ext) => Some("NES"),
        _ => read_any_disc(path).map(|d| d.console.platform()),
    }
}

/// The console of each archive of the dump folders, kept between sessions: the two thousand zips of a
/// collection take a hard disk 13 s to open, their sizes and dates a moment.
#[derive(Default, Serialize, Deserialize)]
struct Known {
    /// Size, date, and console: nothing for an archive without a game, or with several.
    files: HashMap<String, (u64, u64, String)>,
    /// The `KNOWS` of the Mango that wrote it: missing for those before the NES.
    #[serde(default)]
    knows: u32,
    #[serde(skip)]
    changed: bool,
}

/// What `look_into` can tell: once it knows more, an archive it found nothing in is opened again
/// (2: the NES, whose zips Mango 0.8.1 had seen as holding nothing).
const KNOWS: u32 = 2;

/// Past this many, what was known is forgotten: the folders have changed more than once.
const MAX_KNOWN: usize = 50_000;

impl Known {
    fn add(&mut self, path: String, (size, modified): (u64, u64), console: &str) {
        if self.files.len() >= MAX_KNOWN {
            self.files.clear();
        }
        self.files.insert(path, (size, modified, console.to_string()));
        self.changed = true;
    }

    fn get(&self, path: &str, (size, modified): (u64, u64)) -> Option<&str> {
        self.files.get(path).filter(|known| (known.0, known.1) == (size, modified)).map(|known| known.2.as_str())
    }
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn known_path() -> PathBuf {
    crate::config::app_data_dir().join("archives.json")
}

/// What is known, read from the disk the first time.
fn known() -> MutexGuard<'static, Option<Known>> {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known.get_or_insert_with(|| {
        let read = std::fs::read(known_path()).ok();
        let mut known: Known = read.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        known.catch_up();
        known
    });
    known
}

impl Known {
    /// What was written by a Mango that knew less: the archives it found nothing in, and that may hold
    /// what it did not know, are opened again (2: an NES ROM, so a small archive).
    fn catch_up(&mut self) {
        if self.knows < KNOWS {
            let small = crate::emulation::nes::MAX_PACKED_SIZE;
            self.files.retain(|_, (size, _, console)| !console.is_empty() || *size > small);
            self.knows = KNOWS;
            self.changed = true;
        }
    }
}

/// The console the archive `path`, of this size and date, holds a game of. Opened only when it is new, or
/// changed, and when `open` says so.
pub(super) fn console_of(path: &Path, stamp: (u64, u64), open: bool) -> Option<String> {
    let key = path.to_string_lossy();
    let console = known().as_ref().and_then(|known| known.get(&key, stamp)).map(str::to_string);
    let console = console.or_else(|| {
        let console = open.then(|| look_into(path))?;
        // Not read this time: opened again the next, never taken for an archive without a game (N-2)
        if console.is_none() && !readable(path) {
            return None;
        }
        let console = console.unwrap_or_default();
        if let Some(known) = known().as_mut() {
            known.add(key.into_owned(), stamp, console);
        }
        Some(console.to_string())
    });
    console.filter(|console| !console.is_empty())
}

/// What the library knows of its own archives: not one of them is opened to be told apart.
pub(crate) fn learn<'a>(games: impl Iterator<Item = (&'a str, (u64, u64), &'a str)>) {
    let mut known = known();
    let Some(known) = known.as_mut() else {
        return;
    };
    for (path, stamp, console) in games.filter(|(path, stamp, _)| stamp.0 > 0 && is_archive(Path::new(path))) {
        if known.get(path, stamp).is_none() {
            known.add(path.to_string(), stamp, console);
        }
    }
}

/// Keeps what was learned for the next session: tried again the next time when the disk refuses it.
pub(crate) fn keep() {
    let mut known = known();
    if let Some(known) = known.as_mut().filter(|known| known.changed) {
        let written = serde_json::to_vec(known).map_err(|e| e.to_string()).and_then(|text| crate::config::write_atomic(&known_path(), &text));
        known.changed = written.is_err();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter};

    pub(crate) fn zipped(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// A `.7z` of these files, in one block when `solid`, as 7-Zip makes them.
    pub(crate) fn sevenzipped(path: &Path, files: &[(&str, &[u8])], solid: bool) {
        let mut archive = ArchiveWriter::create(path).unwrap();
        if solid {
            let entries = files.iter().map(|(name, _)| ArchiveEntry::new_file(name)).collect();
            let contents = files.iter().map(|(_, data)| sevenz_rust2::SourceReader::new(*data)).collect();
            archive.push_archive_entries(entries, contents).unwrap();
        } else {
            for (name, data) in files {
                archive.push_archive_entry(ArchiveEntry::new_file(name), Some(*data)).unwrap();
            }
        }
        archive.finish().unwrap();
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-archives-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn whole(game: &GameFile) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        game.copy_to(&mut out, &mut |_| {}).map(|()| out)
    }

    /// Bytes that do not pack well, as a game's.
    fn rom(len: usize) -> Vec<u8> {
        let mut seed = 0x9e37_79b9u32;
        (0..len).map(|_| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as u8 }).collect()
    }

    #[test]
    fn the_game_of_an_archive_is_read_from_there() {
        let dir = temp_dir();
        let data = rom(700_000);
        let files: [(&str, &[u8]); 3] = [("Notes/read me.txt", b"hello"), ("Zelda (Europe).Z64", &data), ("cover.png", b"png")];
        zipped(&dir.join("a.zip"), &files);
        sevenzipped(&dir.join("b.7z"), &files, true);
        sevenzipped(&dir.join("c.7z"), &files, false);
        for name in ["a.zip", "b.7z", "c.7z"] {
            let game = GameFile::at(&dir.join(name)).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((game.ext.as_str(), game.size, game.inside.as_deref()), ("z64", 700_000, Some("Zelda (Europe).Z64")), "{name}");
            assert_eq!(game.start(64).unwrap(), data[..64], "{name}");
            assert_eq!(game.start(10_000_000).unwrap(), data, "{name}");
            assert!(whole(&game).unwrap() == data, "{name}");
            assert_eq!(game.crc32, Some(crate::recomp_setup::crc32(&data)), "{name}");
        }
        // A file alone is its own
        std::fs::write(dir.join("d.n64"), &data).unwrap();
        let alone = GameFile::at(&dir.join("d.n64")).unwrap();
        assert_eq!((alone.ext.as_str(), alone.size, alone.start(16).unwrap()), ("n64", 700_000, data[..16].to_vec()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_archive_of_several_games_or_of_none_is_left_alone() {
        let dir = temp_dir();
        let (a, b) = (dir.join("a.zip"), dir.join("b.7z"));
        zipped(&a, &[("one.sfc", b"1"), ("two.smc", b"2")]);
        sevenzipped(&b, &[("one.z64", b"1"), ("two.iso", b"2")], false);
        assert_eq!((GameFile::at(&a), GameFile::at(&b)), (None, None));
        zipped(&a, &[("readme.txt", b"1"), ("data.bin", b"2")]);
        sevenzipped(&b, &[("readme.txt", b"1")], false);
        assert_eq!((GameFile::at(&a), GameFile::at(&b)), (None, None));
        // What a Mac puts beside the game is no second one
        zipped(&a, &[("Zelda.sfc", b"rom"), ("__MACOSX/._Zelda.sfc", b"mac")]);
        assert_eq!(GameFile::at(&a).unwrap().inside.as_deref(), Some("Zelda.sfc"));
        // Not archives at all
        std::fs::write(&a, b"PK\x03\x04 cut short").unwrap();
        std::fs::write(&b, b"7z\xBC\xAF\x27\x1C cut short").unwrap();
        assert_eq!((GameFile::at(&a), GameFile::at(&b)), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_archive_is_never_taken_for_whole() {
        let dir = temp_dir();
        let data = rom(60_000);
        let path = dir.join("game.7z");
        let mut seed = 7u32;
        let mut next = |below: usize| { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as usize % below };
        for pack in [true, false] {
            match pack {
                true => sevenzipped(&path, &[("Zelda.z64", &data)], false),
                false => zipped(&path, &[("Zelda.z64", &data)]),
            }
            let sound = std::fs::read(&path).unwrap();
            let damaged = dir.join(if pack { "damaged.7z" } else { "damaged.zip" });
            for round in 0..400 {
                let mut bytes = sound.clone();
                match round % 4 {
                    0 => bytes.truncate(next(sound.len())),
                    // Its list of files is at the end, its signature at the start
                    1 => { let at = sound.len() - 1 - next(120.min(sound.len() - 1)); bytes[at] ^= 1 << next(8); }
                    2 => { let at = next(40); bytes[at] ^= 1 << next(8); }
                    _ => { let at = next(sound.len()); bytes[at] = next(256) as u8; }
                }
                std::fs::write(&damaged, &bytes).unwrap();
                // Nothing here may stop Mango, whatever the file says: a panic would
                if let Some(out) = GameFile::at(&damaged).filter(|game| game.size < 1 << 20).and_then(|game| whole(&game).ok()) {
                    assert!(out == data, "round {round}: damaged, and given as whole");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_archive_is_opened_once() {
        let dir = temp_dir();
        let path = dir.join("game.zip");
        zipped(&path, &[("Zelda.z64", b"rom")]);
        assert_eq!(console_of(&path, (10, 1), false), None, "not opened yet");
        assert_eq!(console_of(&path, (10, 1), true).as_deref(), Some("N64"));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(console_of(&path, (10, 1), true).as_deref(), Some("N64"), "known by its size and date");
        assert_eq!(console_of(&path, (10, 2), true), None, "changed since");
        // N-2: one that was not there to be read, its disk unplugged, is opened again once it is
        zipped(&path, &[("Zelda.z64", b"rom")]);
        assert_eq!(console_of(&path, (10, 2), true).as_deref(), Some("N64"));
        zipped(&path, &[("readme.txt", b"1")]);
        assert_eq!(console_of(&path, (10, 3), true), None, "nothing in it");
        assert_eq!(known().as_ref().and_then(|known| known.get(&path.to_string_lossy(), (10, 3)).map(str::to_string)).as_deref(), Some(""), "and that is kept");
        // The library's own are not opened at all
        let other = dir.join("other.7z");
        learn([(other.to_string_lossy().as_ref(), (5, 5), "SNES")].into_iter());
        assert_eq!(console_of(&other, (5, 5), true).as_deref(), Some("SNES"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RN-01 (E-4): an archive that unpacks to more than it says is never
    /// written past what it says.
    #[test]
    fn what_an_archive_holds_is_never_copied_past_its_size() {
        let dir = temp_dir();
        let data = rom(70_000);
        let path = dir.join("game.zip");
        zipped(&path, &[("Zelda.z64", &data)]);
        let mut game = GameFile::at(&path).unwrap();
        game.size = 50_000;
        let mut out = Vec::new();
        assert!(game.copy_to(&mut out, &mut |_| {}).is_err());
        assert!(out.len() <= 50_000, "{} written", out.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// N-9: what the other blocks of a `.7z` hold is neither unpacked nor checked to reach the game.
    #[test]
    fn the_other_blocks_of_a_7z_are_left_packed() {
        let dir = temp_dir();
        let path = dir.join("game.7z");
        let (other, data) = (rom(50_000), rom(60_000));
        sevenzipped(&path, &[("manual.pdf", &other), ("Zelda.z64", &data), ("cover.png", &other)], false);
        let mut bytes = std::fs::read(&path).unwrap();
        // In the manual's block, the first one, past the signature
        bytes[32 + 20_000] ^= 0xFF;
        std::fs::write(&path, &bytes).unwrap();
        let game = GameFile::at(&path).unwrap();
        assert_eq!(game.start(16).as_deref(), Some(&data[..16]));
        assert!(game.all().is_some_and(|all| all == data) && whole(&game).unwrap() == data);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// N-12: a game read whole is checked against what its archive says of it.
    #[test]
    fn a_damaged_game_is_never_read_as_whole() {
        let dir = temp_dir();
        let path = dir.join("game.zip");
        let data = rom(9_000);
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.start_file("Game.nes", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        zip.write_all(&data).unwrap();
        zip.finish().unwrap();
        assert!(GameFile::at(&path).unwrap().all().is_some_and(|all| all == data));
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.windows(16).position(|w| *w == data[4_000..4_016]).unwrap();
        bytes[at] ^= 0xFF;
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(GameFile::at(&path).unwrap().all(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RN-01: what has to be unpacked before a game in its block of a `.7z` is counted, and only that.
    #[test]
    fn what_comes_before_a_game_in_a_7z_is_counted() {
        let dir = temp_dir();
        let (filler, game) = (vec![0u8; 300_000], rom(1000));
        let ahead = |path: &Path, name: &str| {
            let reader = open_7z(path).unwrap();
            let index = reader.archive().files.iter().position(|f| f.name() == name).unwrap();
            ahead_of(reader.archive(), index)
        };
        let (solid, apart) = (dir.join("solid.7z"), dir.join("apart.7z"));
        sevenzipped(&solid, &[("filler.bin", &filler), ("notes.txt", b"hello"), ("Zelda.z64", &game)], true);
        sevenzipped(&apart, &[("filler.bin", &filler), ("Zelda.z64", &game)], false);
        assert_eq!(ahead(&solid, "Zelda.z64"), 300_005);
        assert_eq!(ahead(&solid, "filler.bin"), 0);
        assert_eq!(ahead(&apart, "Zelda.z64"), 0, "a block of its own");
        assert!(GameFile::at(&solid).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_nes_zip_is_an_nes_game() {
        let dir = temp_dir();
        let path = dir.join("Duck Hunt (World).zip");
        zipped(&path, &[("Duck Hunt (World).nes", b"NES\x1Arom")]);
        assert_eq!(look_into(&path), Some("NES"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_mango_before_the_nes_found_nothing_in_is_opened_again() {
        // As Mango 0.8.1 wrote it: an NES zip held nothing, an SNES one its game
        let mut known: Known =
            serde_json::from_str(r#"{"files":{"a.zip":[10,1,""],"b.zip":[20,2,""],"c.zip":[30,3,"SNES"]}}"#).unwrap();
        // E-3: too big for an NES ROM, it is not opened again
        known.files.get_mut("b.zip").unwrap().0 = crate::emulation::nes::MAX_PACKED_SIZE + 1;
        let big = (crate::emulation::nes::MAX_PACKED_SIZE + 1, 2);
        known.catch_up();
        assert_eq!(known.get("a.zip", (10, 1)), None, "to be opened again");
        assert_eq!(known.get("b.zip", big), Some(""), "a disc's archive, nothing in it all the same");
        assert_eq!(known.get("c.zip", (30, 3)), Some("SNES"));
        assert!(known.changed && known.knows == KNOWS);
        // Once caught up, nothing is forgotten any more
        known.add("a.zip".into(), (10, 1), "");
        known.catch_up();
        assert_eq!(known.get("a.zip", (10, 1)), Some(""));
    }
}
