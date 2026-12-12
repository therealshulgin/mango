//! What Mango sets up in a recomp's folder before starting it, for the player: the one dump of
//! its game it was built from, the controller, and the program that plays it.
//!
//! SNES recomps take one dump of their game and refuse any other. Mango finds it in the dump
//! folders by the CRC-32 its catalog entry gives, checks it as the project will, and puts it
//! beside the exe under the name the project looks for, named in its `rom.cfg` when it reads
//! one: started past its launcher, the game plays at once. Many of their launchers also give
//! player 1 the keyboard; with a controller plugged in, Mango gives it the controller, in the file
//! each project reads (`Setup`).

use crate::ini_editor::{read_ini_map, write_ini_updates};
use crate::models::{CatalogItem, GameEntry, MangoConfig, RomWanted};
use crate::updater::{emit_progress, emit_warning, ProgressText};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::AppHandle;

/// What Mango knows of how a project is set up beyond its ROM, named by its catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setup {
    /// The launcher RetroPortingToolKit's SNES recomps share (snesrecomp and recomp-ui): player 1
    /// in `config.ini [Controller]`, the ROM beside the exe, `--no-launcher` from the catalog.
    SnesRecomp,
    /// Donkey Kong Country 2 and 3: player 1 in `launcher.cfg`, the ROM named in `rom.cfg`, SDL 2.
    Dkc,
    /// F-Zero Recomp, a fork of the same launcher: player 1 in `config.ini [Settings]`, `rom.cfg`.
    FZeroRecomp,
    /// A project on SDL 2, which would read a Nintendo controller by the letters on its buttons.
    Sdl2,
    /// Phase Distorter (EarthBound): imports its ROM once, into the player's AppData.
    PhaseDistorter,
}

impl Setup {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "snesrecomp" => Self::SnesRecomp,
            "dkc" => Self::Dkc,
            "fzerorecomp" => Self::FZeroRecomp,
            "sdl2" => Self::Sdl2,
            "phasedistorter" => Self::PhaseDistorter,
            _ => return None,
        })
    }

    /// Its launcher is skipped by `SNESRECOMP_NO_LAUNCHER`, where an argument would not do.
    fn skipped_by_variable(self) -> bool {
        matches!(self, Self::Dkc | Self::FZeroRecomp)
    }

    /// SDL 2 reads a Nintendo controller by the letters on its buttons, the SNES B on the right,
    /// unless told to read them by their place.
    fn needs_places(self) -> bool {
        matches!(self, Self::Dkc | Self::Sdl2)
    }

    /// It finds its ROM by the path `rom.cfg` holds, beside its exe.
    fn reads_rom_cfg(self) -> bool {
        matches!(self, Self::Dkc | Self::FZeroRecomp)
    }
}

/// A program of the project's folder, never a path: `DKC2RecompSDL.exe`.
pub fn is_plain_exe_name(file: &str) -> bool {
    (5..=120).contains(&file.len())
        && !file.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !file.chars().any(char::is_control)
        && !file.starts_with('.')
        && file.to_ascii_lowercase().ends_with(".exe")
}

/// The program `item` names, in the folder of `game`'s exe, when it is there.
pub fn program(game: &GameEntry, item: &CatalogItem) -> Option<PathBuf> {
    let name = item.exe.as_deref().filter(|e| is_plain_exe_name(e))?;
    let path = Path::new(&game.exe_path).parent()?.join(crate::system::program_name(name));
    crate::system::is_program(&path).then_some(path)
}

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

/// The keys of the shared SNES launcher's `config.ini` to change, given the file's keys and the
/// SDL GUIDs of the controllers plugged in: none plugged in, the keyboard stays.
fn snesrecomp_updates(ini: &HashMap<String, String>, plugged: &[String]) -> HashMap<String, String> {
    if plugged.is_empty() {
        return HashMap::new();
    }
    let source = ini.get("controller/sourcep1").map(|s| s.trim());
    let guid = ini
        .get("controller/guidp1")
        .map(|g| g.trim().to_ascii_lowercase())
        .filter(|g| !g.is_empty());
    // A controller the player picked stays, while it is plugged in
    if source == Some("2") && guid.as_ref().is_none_or(|g| plugged.contains(g)) {
        return HashMap::new();
    }
    // No GUID: any controller, plugged in by USB or by Bluetooth
    HashMap::from([
        ("Controller/SourceP1".to_string(), "2".to_string()),
        ("Controller/GuidP1".to_string(), String::new()),
    ])
}

/// Gives player 1 the controller plugged in, as the project's own SDL3.dll sees it.
async fn snesrecomp_controller(dir: &Path) {
    let Ok(pads) = crate::emulation::sdl::pads(dir).await else {
        return;
    };
    let plugged: Vec<String> = pads
        .iter()
        .filter_map(|pad| pad.device.split('/').next())
        .map(|guid| guid.to_ascii_lowercase())
        .collect();
    let config = dir.join("config.ini");
    let updates = snesrecomp_updates(&read_ini_map(&config).unwrap_or_default(), &plugged);
    if !updates.is_empty() {
        let _ = write_ini_updates(&config, &updates);
    }
}

/// Sets `key=value` in a file of plain `key=value` lines, as DKC writes its `launcher.cfg`: the
/// line in place, or one more. Nothing is written when it holds it already.
fn set_plain_key(path: &Path, key: &str, value: &str) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let wanted = format!("{key}={value}");
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| match line.split_once('=') {
            Some((k, _)) if k.trim().eq_ignore_ascii_case(key) => {
                found = true;
                wanted.clone()
            }
            _ => line.to_string(),
        })
        .collect();
    if !found {
        lines.push(wanted);
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let written = lines.join(newline) + newline;
    if written.trim_end() != text.trim_end() {
        let _ = std::fs::write(path, written);
    }
}

/// Gives player 1 the controller plugged in, in the file each setup reads.
async fn give_player_one(setup: Setup, dir: &Path) {
    match setup {
        Setup::SnesRecomp => snesrecomp_controller(dir).await,
        Setup::Dkc | Setup::FZeroRecomp => {
            let plugged = tokio::task::spawn_blocking(crate::system::controller_plugged).await.unwrap_or(false);
            if !plugged {
                return;
            }
            if setup == Setup::Dkc {
                // The keyboard is player 1 and the first controller player 2, out of the box
                set_plain_key(&dir.join("launcher.cfg"), "Player1Source", "2");
            } else {
                let config = dir.join("config.ini");
                let ini = read_ini_map(&config).unwrap_or_default();
                if ini.get("settings/player1source").map(|s| s.trim()) != Some("2") {
                    let updates = HashMap::from([("Settings/Player1Source".to_string(), "2".to_string())]);
                    let _ = write_ini_updates(&config, &updates);
                }
            }
        }
        Setup::Sdl2 | Setup::PhaseDistorter => {}
    }
}

/// Puts the path of `rom` on the first line of `rom.cfg`, beside the exe.
fn name_rom_in_cfg(dir: &Path, rom: &Path) {
    let cfg = dir.join("rom.cfg");
    let path = rom.to_string_lossy();
    let first = std::fs::read_to_string(&cfg)
        .ok()
        .and_then(|text| text.lines().next().map(|line| line.trim().to_string()));
    if first.as_deref() != Some(path.as_ref()) {
        let _ = std::fs::write(&cfg, format!("{path}\n"));
    }
}

/// Where Phase Distorter keeps the EarthBound it imported: in the player's data folder, as SDL
/// names it.
fn earthbound_pack() -> Option<PathBuf> {
    let data = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { dirs::data_dir() };
    data.map(|data| data.join("ebsrc").join("EarthBoundCpp").join("earthbound.ebpak"))
}

/// Phase Distorter imports its ROM without a window, then leaves: `--import-rom <rom> --import-only`.
async fn import_rom(exe: &Path, rom: &Path) -> bool {
    let mut command = tokio::process::Command::new(exe);
    crate::system::own_env(command.as_std_mut());
    command
        .arg("--import-rom")
        .arg(rom)
        .arg("--import-only")
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    matches!(
        tokio::time::timeout(std::time::Duration::from_secs(120), command.status()).await,
        Ok(Ok(status)) if status.success()
    )
}

/// What a launch takes from the setup.
#[derive(Debug)]
pub struct Prepared {
    /// False when its ROM is wanted and missing: the project's own screen then asks for it.
    pub ready: bool,
    /// The game's environment, every time.
    pub env: Vec<(String, String)>,
    /// More of it, when the game starts past its launcher.
    pub direct_env: Vec<(String, String)>,
    /// What its program is told then, ahead of the catalog's own `play_args`.
    pub direct_args: Vec<String>,
}

impl Prepared {
    pub fn nothing() -> Self {
        Prepared { ready: true, env: Vec::new(), direct_env: Vec::new(), direct_args: Vec::new() }
    }
}

/// Sets up `game`, a project of `item`, before it starts: its controller, then its ROM.
pub async fn prepare(app: &AppHandle, game: &GameEntry, item: &CatalogItem, config: &MangoConfig) -> Prepared {
    let mut prepared = Prepared::nothing();
    let Some(dir) = Path::new(&game.exe_path).parent().filter(|d| d.is_dir()).map(Path::to_path_buf) else {
        return prepared;
    };
    let setup = item.setup.as_deref().and_then(Setup::named);
    if let Some(setup) = setup {
        give_player_one(setup, &dir).await;
        if setup.needs_places() {
            prepared.env.push(("SDL_GAMECONTROLLER_USE_BUTTON_LABELS".into(), "0".into()));
        }
        if setup.skipped_by_variable() {
            prepared.direct_env.push(("SNESRECOMP_NO_LAUNCHER".into(), "1".into()));
        }
    }
    let Some(wanted) = item.rom.clone().filter(is_sound) else {
        return prepared;
    };
    prepared.ready = place_rom(app, game, &dir, wanted.clone(), &config.dump_dirs).await;
    if prepared.ready {
        let rom = dir.join(&wanted.file);
        // Their Linux builds are not all as recent: an early one knows its ROM as its first argument
        // alone, and takes `--no-launcher` for one
        if cfg!(not(windows)) && setup == Some(Setup::SnesRecomp) {
            prepared.direct_args.push(rom.to_string_lossy().into_owned());
        }
        if setup.is_some_and(Setup::reads_rom_cfg) {
            name_rom_in_cfg(&dir, &rom);
        }
        if setup == Some(Setup::PhaseDistorter) && earthbound_pack().is_some_and(|pack| !pack.is_file()) {
            import_rom(Path::new(&game.exe_path), &rom).await;
        }
    }
    prepared
}

/// The ROM beside the exe: there already, or found in the dump folders and put there, with a word
/// for the player. False when it is not there.
async fn place_rom(app: &AppHandle, game: &GameEntry, dir: &Path, wanted: RomWanted, dump_dirs: &[String]) -> bool {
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
    fn the_snes_launcher_gets_the_controller_plugged_in() {
        let plugged = vec!["0300bb977e0500000920000000026803".to_string()];
        let keyboard: HashMap<String, String> = HashMap::from([("controller/sourcep1".into(), "1".into())]);
        let updates = snesrecomp_updates(&keyboard, &plugged);
        assert_eq!(updates.get("Controller/SourceP1").map(String::as_str), Some("2"));
        assert_eq!(updates.get("Controller/GuidP1").map(String::as_str), Some(""));
        // Nothing yet: the same
        assert_eq!(snesrecomp_updates(&HashMap::new(), &plugged).len(), 2);
        // No controller plugged in: the keyboard stays
        assert!(snesrecomp_updates(&keyboard, &[]).is_empty());
        // The controller picked, plugged in: it stays
        let picked = HashMap::from([
            ("controller/sourcep1".to_string(), "2".to_string()),
            ("controller/guidp1".to_string(), "0300BB977E0500000920000000026803".to_string()),
        ]);
        assert!(snesrecomp_updates(&picked, &plugged).is_empty());
        // Picked but unplugged (by USB then, by Bluetooth now): any controller
        let other = vec!["05009b4d7e0500000920000001000000".to_string()];
        assert_eq!(snesrecomp_updates(&picked, &other).len(), 2);
    }

    #[test]
    fn the_launchers_config_keeps_everything_else() {
        let dir = TempDir::new();
        let config = dir.path().join("config.ini");
        std::fs::write(&config, "[General]\r\nSkipLauncher = 0\r\n[Controller]\r\nSourceP1 = 1\r\nGuidP1 = \r\nDeadzoneP1 = 10\r\n").unwrap();
        let updates = snesrecomp_updates(&read_ini_map(&config).unwrap(), &["abc".into()]);
        write_ini_updates(&config, &updates).unwrap();
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(text.contains("SourceP1 = 2"), "{text}");
        assert!(text.contains("SkipLauncher = 0") && text.contains("DeadzoneP1 = 10"), "{text}");
        assert_eq!(text.matches("GuidP1").count(), 1, "{text}");
        // Written before the first start, the file holds only them
        let fresh = dir.path().join("fresh.ini");
        write_ini_updates(&fresh, &snesrecomp_updates(&HashMap::new(), &["abc".into()])).unwrap();
        let text = std::fs::read_to_string(&fresh).unwrap();
        assert!(text.contains("[Controller]") && text.contains("SourceP1 = 2"), "{text}");
    }
    #[test]
    fn dkc_launcher_cfg_gets_player_one_as_it_writes_it() {
        let dir = TempDir::new();
        let cfg = dir.path().join("launcher.cfg");
        // Before the first start, the file holds only it
        set_plain_key(&cfg, "Player1Source", "2");
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "Player1Source=2\n");
        // Written by the game: the line in place, the rest kept, its line ends too
        std::fs::write(&cfg, "Fullscreen=1\r\nPlayer1Source=1\r\nPlayer2Source=2\r\n").unwrap();
        set_plain_key(&cfg, "Player1Source", "2");
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "Fullscreen=1\r\nPlayer1Source=2\r\nPlayer2Source=2\r\n");
        // Held already: not written again
        let before = std::fs::metadata(&cfg).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        set_plain_key(&cfg, "Player1Source", "2");
        assert_eq!(std::fs::metadata(&cfg).unwrap().modified().unwrap(), before);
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

    #[test]
    fn setups_and_programs_are_mangos_own() {
        for name in ["snesrecomp", "dkc", "fzerorecomp", "sdl2", "phasedistorter"] {
            assert!(Setup::named(name).is_some(), "{name}");
        }
        assert!(Setup::named("SNESRECOMP").is_none());
        assert!(Setup::named("anything").is_none());
        assert!(Setup::Dkc.skipped_by_variable() && Setup::Dkc.needs_places() && Setup::Dkc.reads_rom_cfg());
        assert!(Setup::FZeroRecomp.skipped_by_variable() && !Setup::FZeroRecomp.needs_places());
        assert!(!Setup::SnesRecomp.skipped_by_variable() && !Setup::SnesRecomp.reads_rom_cfg());
        assert!(Setup::Sdl2.needs_places() && !Setup::Sdl2.skipped_by_variable());
        for good in ["DKC2RecompSDL.exe", "Phase Distorter.exe", "zamn.exe", "TOPGEAR.EXE"] {
            assert!(is_plain_exe_name(good), "{good}");
        }
        for bad in ["../zamn.exe", "C:\\zamn.exe", "sub/zamn.exe", "zamn.bat", ".exe", "zamn", "zamn.exe.txt"] {
            assert!(!is_plain_exe_name(bad), "{bad}");
        }
    }
}
