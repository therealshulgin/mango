//! The emulated N64 games of the library: one entry per ROM found in the dump folders.

use super::engine::{self, GOPHER64};
use super::gopher64;
use super::rom::{self, RomHeader};
use crate::models::{AdapterKind, GameEntry, MangoConfig, RomRef};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const PLATFORM: &str = "N64";
/// The N64 red, as on the N64 recomps.
const ACCENT: &str = "#E4000F";

pub fn is_emulated(game: &GameEntry) -> bool {
    game.adapter == AdapterKind::Emulated
}

/// The whole library scan: recomps from the scan folders, then, with emulation on, the ROMs of
/// the dump folders.
pub fn scan_with_roms(config: &MangoConfig, existing: &[GameEntry]) -> Vec<GameEntry> {
    let mut library = crate::scanner::scan_and_merge(&config.scan_dirs, existing);
    if config.emulates(PLATFORM) {
        let found = find_roms(&config.dump_dirs);
        let engine_exe = engine::exe_path(&GOPHER64).to_string_lossy().into_owned();
        refresh(&mut library, found, &engine_exe);
        leave_with_their_folder(&mut library, &config.dump_dirs);
        crate::scanner::sort_library(&mut library);
    }
    library
}

/// The N64 ROMs of the dump folders with their headers, one per dump (the same ROM twice keeps
/// its first path, in path order).
pub fn find_roms(dump_dirs: &[String]) -> Vec<(PathBuf, RomHeader)> {
    let mut paths = crate::dumps::n64_roms(dump_dirs);
    paths.sort();
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter_map(|path| rom::read_header(&path).map(|header| (path, header)))
        .filter(|(_, header)| seen.insert(header.game_id()))
        .collect()
}

/// A new library entry for one ROM.
pub fn entry_for(path: &Path, header: &RomHeader, engine_exe: &str) -> GameEntry {
    let path_text = path.to_string_lossy().into_owned();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = rom::display_name(&file_name);
    // gopher64 keeps every ROM's saves in one folder of its own, next to its exe
    let engine_data = Path::new(engine_exe)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|dir| dir.join("portable_data"));
    GameEntry {
        id: header.game_id(),
        name: if title.is_empty() { header.internal_name.clone() } else { title },
        platform: PLATFORM.into(),
        adapter: AdapterKind::Emulated,
        install_dir: path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        data_dir: engine_data
            .as_ref()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default(),
        exe_path: engine_exe.to_string(),
        launch_args: gopher64::launch_args(&path_text, true),
        launch_env: HashMap::new(),
        repo: None,
        installed_version: None,
        game_version: None,
        ini_path: None,
        saves_dir: engine_data
            .as_ref()
            .map(|d| d.join("data").join("saves").to_string_lossy().into_owned()),
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: ACCENT.into(),
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        manual: false,
        hidden: false,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: Some(RomRef {
            path: path_text,
            game_code: header.game_code.clone(),
            sha256: None,
        }),
    }
}

/// Brings the library's emulated games in line with the ROMs found now. A ROM still there keeps
/// its play time, cover and choices, even moved or renamed (its id comes from its header). A
/// ROM no longer found leaves, unless its drive is unplugged or the player made something of the
/// game (played, renamed, hidden): it then waits, offline, as a recomp without its files does.
pub fn refresh(library: &mut Vec<GameEntry>, found: Vec<(PathBuf, RomHeader)>, engine_exe: &str) {
    let found_ids: HashSet<String> = found.iter().map(|(_, h)| h.game_id()).collect();
    for (path, header) in &found {
        // Another file with the same header does not take the place of the one that was played
        let played = library
            .iter()
            .find(|g| g.id == header.game_id() && g.last_played.is_some())
            .and_then(|g| g.rom.as_ref())
            .map(|r| PathBuf::from(&r.path))
            .filter(|p| p != path && rom::read_header(p).is_some_and(|h| h == *header));
        let fresh = entry_for(played.as_ref().unwrap_or(path), header, engine_exe);
        let fresh_path = fresh.rom.as_ref().map(|r| r.path.clone()).unwrap_or_default();
        match library.iter_mut().find(|g| g.id == fresh.id) {
            Some(prev) => {
                let same_file = prev.rom.as_ref().is_some_and(|r| r.path == fresh_path);
                let sha256 = if same_file {
                    prev.rom.as_ref().and_then(|r| r.sha256.clone())
                } else {
                    None
                };
                prev.adapter = AdapterKind::Emulated;
                prev.platform = PLATFORM.into();
                prev.install_dir = fresh.install_dir.clone();
                prev.data_dir = fresh.data_dir.clone();
                prev.saves_dir = fresh.saves_dir.clone();
                prev.exe_path = fresh.exe_path.clone();
                prev.launch_args = fresh.launch_args.clone();
                prev.offline = false;
                prev.missing_files = false;
                prev.rom = fresh.rom.clone().map(|r| RomRef { sha256, ..r });
            }
            None => library.push(fresh),
        }
    }
    library.retain_mut(|game| {
        if !is_emulated(game) || found_ids.contains(&game.id) {
            return true;
        }
        let Some(path) = game.rom.as_ref().map(|r| PathBuf::from(&r.path)) else {
            return false;
        };
        // Its file may be there, out of the walk's reach this time
        game.offline = !path.is_file();
        // Moved, or its folder renamed: the scan at launch comes before the new folder can be given,
        // and the play time went with the game. An untouched one comes back as it was
        let touched = game.playtime_seconds > 0 || game.manual || game.hidden;
        !game.offline || touched || !drive_present(&path)
    });
}

/// A dump folder taken out of the settings takes its ROMs with it: they stayed in the library, to
/// be taken out one by one. A game that was played or changed stays, for the player to decide.
fn leave_with_their_folder(library: &mut Vec<GameEntry>, dump_dirs: &[String]) {
    library.retain(|game| {
        let Some(rom) = game.rom.as_ref().filter(|_| is_emulated(game)) else {
            return true;
        };
        let within = |dir: &String| crate::scanner::path_within(Path::new(&rom.path), Path::new(dir));
        game.playtime_seconds > 0 || game.manual || dump_dirs.iter().any(within)
    });
}

fn drive_present(path: &Path) -> bool {
    path.ancestors().last().is_some_and(|root| root.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(crc1: u32, code: &str) -> RomHeader {
        RomHeader {
            internal_name: "TEST GAME".into(),
            crc1,
            crc2: 0x1234_5678,
            game_code: code.into(),
        }
    }

    #[test]
    fn a_rom_becomes_an_n64_game_with_a_readable_name() {
        let path = Path::new(r"F:\ROMS N64\Legend of Zelda, The - Ocarina of Time (Europe) (En,Fr,De).n64");
        let entry = entry_for(path, &header(0xEC70_83B8, "NZLP"), r"C:\engine\gopher64.exe");
        assert_eq!(entry.id, "n64-ec7083b812345678");
        assert_eq!(entry.name, "The Legend of Zelda: Ocarina of Time");
        assert_eq!(entry.platform, "N64");
        assert_eq!(entry.adapter, AdapterKind::Emulated);
        assert_eq!(entry.install_dir, r"F:\ROMS N64");
        assert_eq!(entry.launch_args.last().map(String::as_str), Some(path.to_str().unwrap()));
        assert_eq!(entry.rom.unwrap().game_code, "NZLP");
    }

    #[test]
    fn a_rom_that_moves_keeps_its_play_time() {
        let engine = r"C:\engine\gopher64.exe";
        let old = PathBuf::from(r"C:\old\Game (Europe).z64");
        let mut library = vec![entry_for(&old, &header(1, "NGMP"), engine)];
        library[0].playtime_seconds = 3600;
        library[0].cover_path = Some("cover.png".into());
        library[0].rom.as_mut().unwrap().sha256 = Some("ABC".into());

        let new = std::env::temp_dir().join("Game (Europe).z64");
        refresh(&mut library, vec![(new.clone(), header(1, "NGMP"))], engine);
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].playtime_seconds, 3600);
        assert_eq!(library[0].cover_path.as_deref(), Some("cover.png"));
        let rom = library[0].rom.as_ref().unwrap();
        assert_eq!(rom.path, new.to_string_lossy());
        // Another file: its hash is computed again
        assert_eq!(rom.sha256, None);
    }

    #[test]
    fn a_game_keeps_the_file_it_was_played_from() {
        // A translation put next to its original often keeps its header: first in path order, it took
        // the original's place, and the game started without its saves
        let dir = std::env::temp_dir().join(format!("mango-two-dumps-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut rom = vec![0u8; 0x1000];
        rom[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        rom[0x13] = 7;
        let [original, translation] =
            ["Zelda (Europe).z64", "Zelda (Europe) [T+Fre].z64"].map(|name| dir.join(name));
        for path in [&original, &translation] {
            std::fs::write(path, &rom).unwrap();
        }
        let found = |path: &Path| vec![(path.to_path_buf(), rom::read_header(path).unwrap())];
        let played_from = |library: &[GameEntry]| library[0].launch_args.last().cloned().unwrap();
        let mut library = Vec::new();
        refresh(&mut library, found(&original), "");
        library[0].last_played = Some("2026-12-01T20:00:00+00:00".into());

        refresh(&mut library, found(&translation), "");
        assert_eq!(played_from(&library), original.to_string_lossy());
        // Once the original is gone, the other file is the game
        std::fs::remove_file(&original).unwrap();
        refresh(&mut library, found(&translation), "");
        assert_eq!(played_from(&library), translation.to_string_lossy());
        assert_eq!(library.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rom_gone_leaves_unless_its_drive_is_unplugged() {
        let engine = r"C:\engine\gopher64.exe";
        let gone = std::env::temp_dir().join("mango-no-such-rom (Europe).z64");
        let Some(free) = ('D'..='Z').rev().find(|l| !Path::new(&format!("{l}:\\")).exists()) else {
            return;
        };
        let unplugged = PathBuf::from(format!(r"{free}:\ROMS\Unplugged (Europe).z64"));
        let mut library = vec![
            entry_for(&gone, &header(1, "NAAP"), engine),
            entry_for(&unplugged, &header(2, "NBBP"), engine),
        ];
        refresh(&mut library, Vec::new(), engine);
        assert_eq!(library.len(), 1, "the deleted ROM leaves the library");
        assert_eq!(library[0].id, entry_for(&unplugged, &header(2, "NBBP"), engine).id);
        assert!(library[0].offline);
    }

    #[test]
    fn a_played_rom_waits_for_its_folder() {
        // Its folder renamed, or its drive letter given to another disk: the scan at launch comes
        // before the new folder can be given, and it deleted the game with its play time
        let dir = std::env::temp_dir().join(format!("mango-roms-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("kept")).unwrap();
        let rom = |folder: &str, n: u32| dir.join(folder).join(format!("Game {n} (Europe).z64"));
        let mut library: Vec<GameEntry> =
            (1..=4).map(|n| entry_for(&rom("old", n), &header(n, "NGMP"), "")).collect();
        library[0].playtime_seconds = 3600;
        library[1].name = "My title".into();
        library[1].manual = true;
        // The third one was never touched. The fourth left a folder that is still there
        library[3].playtime_seconds = 7200;
        library[3].rom.as_mut().unwrap().path = rom("kept", 4).to_string_lossy().into_owned();

        refresh(&mut library, Vec::new(), "");
        let kept: Vec<(&str, bool)> = library.iter().map(|g| (g.name.as_str(), g.offline)).collect();
        assert_eq!(kept, [("Game 1", true), ("My title", true), ("Game 4", true)]);

        // The new folder given
        let found = (1..=4).map(|n| (rom("new", n), header(n, "NGMP"))).collect();
        refresh(&mut library, found, "");
        let back: Vec<(&str, u64, bool)> =
            library.iter().map(|g| (g.name.as_str(), g.playtime_seconds, g.offline)).collect();
        assert_eq!(
            back,
            [("Game 1", 3600, false), ("My title", 0, false), ("Game 4", 7200, false), ("Game 3", 0, false)]
        );

        // There again, but out of the walk's reach: no longer offline
        library[0].offline = true;
        library[0].rom.as_mut().unwrap().path = rom("kept", 1).to_string_lossy().into_owned();
        std::fs::write(rom("kept", 1), b"rom").unwrap();
        refresh(&mut library, Vec::new(), "");
        assert!(!library[0].offline);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_dump_folder_taken_out_takes_its_roms_with_it() {
        let rom = |dir: &str, n: u32| entry_for(&Path::new(dir).join(format!("{n}.z64")), &header(n, "NGMP"), "");
        let mut recomp = rom(r"D:\Out", 5);
        recomp.adapter = AdapterKind::RecompManifest;
        recomp.rom = None;
        let mut library = vec![rom(r"D:\Out", 1), rom(r"D:\Out\sub", 2), rom(r"D:\In", 3), rom(r"D:\Out", 4), recomp];
        library[1].playtime_seconds = 60;
        library[3].hidden = true;
        leave_with_their_folder(&mut library, &[r"d:\in\".to_string()]);
        let names: Vec<&str> = library.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["2", "3", "5"]);
    }

    #[test]
    fn recomps_are_left_alone() {
        let mut recomp = entry_for(Path::new(r"C:\x.z64"), &header(9, "NXXP"), "");
        recomp.adapter = AdapterKind::RecompManifest;
        recomp.id = "game-1".into();
        let mut library = vec![recomp];
        refresh(&mut library, Vec::new(), "");
        assert_eq!(library.len(), 1);
    }
}
