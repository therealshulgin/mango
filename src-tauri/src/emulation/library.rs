//! The emulated games of the library: one entry per ROM found in the dump folders, for each
//! console whose emulation is on.

use super::engine::{self, ARES, CEMU, DOLPHIN, EDEN, GOPHER64, LICHII};
use super::rom::{self, RomHeader};
use super::{ares, cemu, dolphin, eden, gopher64, lichii, nes, snes, switch_ini};
use crate::dumps::{archives, wiiu};
use crate::models::{AdapterKind, GameEntry, MangoConfig, RomRef};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const PLATFORM: &str = "N64";

/// A console Mango emulates, as its library sees it.
pub struct Console {
    pub platform: &'static str,
    /// Its color, as on its recomps.
    accent: &'static str,
    /// The files of the dump folders that may be its ROMs.
    candidates: fn(&[String]) -> Vec<PathBuf>,
    /// What a file tells of itself: `None` when it is no ROM of this console.
    read: fn(&Path) -> Option<RomId>,
    /// The engine's program.
    engine_exe: fn() -> PathBuf,
    /// Where the engine, from its exe's path, keeps a game's data and saves, and how it starts it.
    files: fn(Option<&Path>, &FoundRom) -> EngineFiles,
}

pub const N64: Console = Console {
    platform: PLATFORM,
    accent: "#E4000F",
    candidates: crate::dumps::n64_roms,
    read: read_n64,
    engine_exe: n64_exe,
    files: n64_files,
};

pub const SNES: Console = Console {
    platform: "SNES",
    accent: "#7C3AED",
    candidates: crate::dumps::snes_roms,
    read: read_snes,
    engine_exe: ares_exe,
    files: snes_files,
};

pub const NES: Console = Console {
    platform: "NES",
    accent: "#D7202F",
    candidates: crate::dumps::nes_roms,
    read: read_nes,
    engine_exe: ares_exe,
    files: nes_files,
};

pub const GAMECUBE: Console = Console {
    platform: "GameCube",
    accent: "#5650A8",
    candidates: crate::dumps::gamecube_discs,
    read: read_gamecube,
    engine_exe: gamecube_exe,
    files: gamecube_files,
};

pub const WII: Console = Console {
    platform: "Wii",
    accent: "#00A9E0",
    candidates: crate::dumps::wii_discs,
    read: read_wii,
    engine_exe: gamecube_exe,
    files: wii_files,
};

pub const WIIU: Console = Console {
    platform: "Wii U",
    accent: "#0099C6",
    candidates: crate::dumps::wiiu_games,
    read: read_wiiu,
    engine_exe: wiiu_exe,
    files: wiiu_files,
};

pub const SWITCH: Console = Console {
    platform: "Switch",
    accent: "#E60012",
    candidates: crate::dumps::switch_candidates,
    read: read_switch1,
    engine_exe: switch1_exe,
    files: switch1_files,
};

pub const SWITCH2: Console = Console {
    platform: "Switch 2",
    accent: "#FF5733",
    candidates: crate::dumps::switch_candidates,
    read: read_switch2,
    engine_exe: switch2_exe,
    files: switch2_files,
};

/// The consoles this system has an engine for (SNES and NES, played by ares, remain Windows-only
/// until upstream publishes official Linux builds).
pub const CONSOLES: &[&Console] = if cfg!(windows) {
    &[&SWITCH2, &SWITCH, &WIIU, &WII, &GAMECUBE, &N64, &SNES, &NES]
} else {
    &[&SWITCH2, &SWITCH, &WIIU, &WII, &GAMECUBE, &N64]
};

/// What the library takes from a ROM's header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RomId {
    /// Stable for a given dump: renamed, moved or zipped, it is the same game.
    pub id: String,
    /// The title the header carries, for a file whose name tells none.
    pub title: String,
    /// What its console calls the game (`RomRef::game_code`).
    pub game_code: String,
    /// The game's name, when a list knows it by its code: better than the file's.
    pub name: Option<String>,
    /// For a game in several discs: 0 for the first, which is the game's.
    pub disc: u8,
}

impl RomId {
    fn n64(header: &RomHeader) -> Self {
        RomId {
            id: header.game_id(),
            title: header.internal_name.clone(),
            game_code: header.game_code.clone(),
            ..RomId::default()
        }
    }
}

fn read_n64(path: &Path) -> Option<RomId> {
    rom::read_header(path).map(|header| RomId::n64(&header))
}

fn read_snes(path: &Path) -> Option<RomId> {
    snes::read_header(path).map(|header| RomId { id: header.game_id(), title: header.title.clone(), ..RomId::default() })
}

/// An NES ROM has no title of its own: the game takes its file's name.
fn read_nes(path: &Path) -> Option<RomId> {
    nes::read_header(path).map(|header| RomId { id: header.game_id(), ..RomId::default() })
}

/// A GameCube disc, whatever its format: both discs of a game in two are the same game.
fn read_gamecube(path: &Path) -> Option<RomId> {
    let disc = crate::dumps::discs::read_disc(path)?;
    Some(RomId {
        id: format!("gc-{}", disc.id.to_lowercase()),
        name: crate::artwork::gamecube_name(&disc.id).map(|name| rom::display_name(&format!("{name}.iso"))),
        title: disc.title,
        game_code: disc.id,
        disc: disc.number,
    })
}

/// A Wii disc (ISO, WBFS, RVZ, WIA, GCZ, CISO): matched to Redump titles by its 4-char game code.
fn read_wii(path: &Path) -> Option<RomId> {
    let disc = crate::dumps::discs::read_wii_disc(path)?;
    Some(RomId {
        id: format!("wii-{}", disc.id.to_lowercase()),
        name: crate::artwork::wii_name(&disc.id).map(|name| rom::display_name(&format!("{name}.iso"))),
        title: disc.title,
        game_code: disc.id,
        disc: disc.number,
    })
}

/// A Wii U game: a `.wua` archive, which may hold its update and its add-ons too, or the program of an
/// extracted one, named after its folder. An update or an add-on alone is no game.
fn read_wiiu(path: &Path) -> Option<RomId> {
    let extracted = wiiu::game_folder(path);
    let titles = match extracted {
        Some(folder) => vec![wiiu::folder_title(folder)?],
        None => wiiu::archive_titles(path)?,
    };
    let game = titles.into_iter().find(|title| title.kind() == Some(wiiu::TitleKind::Game))?;
    Some(RomId {
        id: format!("wiiu-{:08x}", wiiu::game_of(game.id)),
        game_code: format!("{:016X}", game.id),
        name: extracted.and_then(Path::file_name).map(|name| rom::display_name(&format!("{}.wua", name.to_string_lossy()))),
        ..RomId::default()
    })
}

fn n64_exe() -> PathBuf {
    engine::exe_path(&GOPHER64)
}

fn ares_exe() -> PathBuf {
    engine::exe_path(&ARES)
}

fn gamecube_exe() -> PathBuf {
    engine::exe_path(&DOLPHIN)
}

fn wiiu_exe() -> PathBuf {
    engine::exe_path(&CEMU)
}

fn switch1_exe() -> PathBuf {
    engine::exe_path(&EDEN)
}

fn switch2_exe() -> PathBuf {
    engine::exe_path(&LICHII)
}

fn read_switch_gen(path: &Path, expected_gen: u8, prefix: &str) -> Option<RomId> {
    let dump = crate::dumps::read_switch_dump(path)?;
    if dump.generation != expected_gen {
        return None;
    }
    let (id, game_code, name) = if dump.title_id != 0 {
        let tid_hex = format!("{:016X}", dump.title_id);
        let known = switch_ini::known_switch_title(dump.title_id).map(str::to_string);
        (format!("{prefix}-{}", tid_hex.to_ascii_lowercase()), tid_hex, known)
    } else {
        // Stable deterministic ID from filename stem when a bare .xci/.nsp carries no title ID
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let digest = <sha2::Sha256 as sha2::Digest>::digest(stem.as_bytes());
        let short: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        (format!("{prefix}-{short}"), String::new(), None)
    };
    let fallback_name = path
        .file_name()
        .map(|n| rom::switch_display_name(&n.to_string_lossy()))
        .unwrap_or_default();
    let display = name.or_else(|| (!fallback_name.is_empty()).then(|| fallback_name.clone()));
    Some(RomId {
        id,
        title: fallback_name,
        game_code,
        name: display,
        disc: 0,
    })
}

fn read_switch1(path: &Path) -> Option<RomId> {
    read_switch_gen(path, 1, "sw1")
}

fn read_switch2(path: &Path) -> Option<RomId> {
    read_switch_gen(path, 2, "sw2")
}

/// An engine's folders for one game, and the arguments that start it.
pub struct EngineFiles {
    data_dir: Option<PathBuf>,
    saves_dir: Option<PathBuf>,
    mods_dir: Option<PathBuf>,
    launch_args: Vec<String>,
}

fn is_switch_title_id(code: &str) -> bool {
    code.len() == 16 && code.bytes().all(|b| b.is_ascii_hexdigit())
}

/// gopher64 keeps every ROM's saves in one folder of its own, next to its exe.
fn n64_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let data = dir.map(|d| d.join("portable_data"));
    EngineFiles {
        saves_dir: data.as_ref().map(|d| d.join("data").join("saves")),
        data_dir: data,
        mods_dir: None,
        launch_args: gopher64::launch_args(&found.path.to_string_lossy(), true),
    }
}

/// ares gets each game's own saves folder: its backups take it whole.
/// The saves of a game whose id changed, in a folder named after its id beside the others' (ares's): moved
/// to the folder of its new id, when there is none yet. Any other place is the engine's own, left alone.
/// False when another program holds them: the game keeps its id, and they are moved another time (N-10).
fn carry_saves(old: Option<&str>, new: Option<&str>, old_id: &str, new_id: &str) -> bool {
    let (Some(old), Some(new)) = (old.map(Path::new), new.map(Path::new)) else {
        return true;
    };
    let named = |dir: &Path, id: &str| dir.file_name().is_some_and(|name| name == id);
    let to_move = named(old, old_id) && named(new, new_id) && old.parent() == new.parent() && old.is_dir() && !new.exists();
    !to_move || crate::guards::retrying(|| std::fs::rename(old, new)).is_ok()
}

fn ares_files(platform: &str, dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let settings = dir.map(ares::settings_path).unwrap_or_default();
    let saves = dir.map(|d| ares::saves_dir(d, &found.rom.id));
    let rom = found.path.to_string_lossy();
    EngineFiles {
        data_dir: dir.map(Path::to_path_buf),
        launch_args: ares::launch_args(ares::system_of(platform), &rom, &settings, &saves.clone().unwrap_or_default(), true),
        saves_dir: saves,
        mods_dir: None,
    }
}

fn snes_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    ares_files(SNES.platform, dir, found)
}

fn nes_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    ares_files(NES.platform, dir, found)
}

/// Dolphin gets each GameCube game's own memory card, HD texture pack folder, and its discs in order.
fn gamecube_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let user = dir.map(dolphin::user_dir).unwrap_or_default();
    let saves = dir.map(|d| dolphin::saves_dir(d, &found.rom.id));
    let mods = dir.and_then(|d| {
        let code = found.rom.game_code.trim();
        (!code.is_empty()).then(|| dolphin::user_dir(d).join("Load").join("Textures").join(code))
    });
    let discs: Vec<String> = [&found.path].into_iter().chain(&found.discs).map(|p| p.to_string_lossy().into_owned()).collect();
    EngineFiles {
        data_dir: dir.map(Path::to_path_buf),
        launch_args: dolphin::launch_args(&discs, &user, &saves.clone().unwrap_or_default()),
        saves_dir: saves,
        mods_dir: mods,
    }
}

/// Dolphin stores Wii saves inside its portable Wii NAND (`user/Wii/title/00010000/<hex4>/data`)
/// and HD texture packs under `user/Load/Textures/<GAME_ID>`.
fn wii_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let user = dir.map(dolphin::user_dir).unwrap_or_default();
    let saves = dir.map(|d| dolphin::wii_saves_dir(d, &found.rom.game_code));
    let mods = dir.and_then(|d| {
        let code = found.rom.game_code.trim();
        (!code.is_empty()).then(|| dolphin::user_dir(d).join("Load").join("Textures").join(code))
    });
    let discs: Vec<String> = [&found.path].into_iter().chain(&found.discs).map(|p| p.to_string_lossy().into_owned()).collect();
    EngineFiles {
        data_dir: dir.map(Path::to_path_buf),
        launch_args: dolphin::wii_launch_args(&discs, &user, Vec::new()),
        saves_dir: saves,
        mods_dir: mods,
    }
}

/// Cemu keeps per-game saves in MLC storage. `graphicPacks/` is shared globally across all Wii U
/// titles so it is intentionally NOT exposed as a per-game `mods_dir`.
fn wiiu_files(dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    EngineFiles {
        data_dir: dir.map(Path::to_path_buf),
        saves_dir: dir.map(|d| cemu::saves_dir(d, &found.rom.game_code)),
        mods_dir: None,
        launch_args: cemu::launch_args(&found.path.to_string_lossy(), true),
    }
}

fn switch1_files(exe_or_dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let managed = engine::engine_dir(&EDEN);
    let user = match exe_or_dir {
        Some(p) if p.is_file() => super::switch_user_dir("Switch", Some(p), &managed),
        Some(d) => eden::user_dir(d),
        None => super::switch_user_dir("Switch", None, &managed),
    };
    let code = found.rom.game_code.trim();
    let mods = is_switch_title_id(code).then(|| user.join("load").join(code.to_ascii_uppercase()));
    let saves = user
        .join("nand")
        .join("user")
        .join("save")
        .join("0000000000000000");
    EngineFiles {
        data_dir: Some(user),
        saves_dir: Some(saves),
        mods_dir: mods,
        launch_args: eden::launch_args(&found.path.to_string_lossy(), true),
    }
}

fn switch2_files(exe_or_dir: Option<&Path>, found: &FoundRom) -> EngineFiles {
    let managed = engine::engine_dir(&LICHII);
    let user = match exe_or_dir {
        Some(p) if p.is_file() => super::switch_user_dir("Switch 2", Some(p), &managed),
        Some(d) => lichii::user_dir(d),
        None => super::switch_user_dir("Switch 2", None, &managed),
    };
    let code = found.rom.game_code.trim();
    let mods = is_switch_title_id(code).then(|| user.join("load").join(code.to_ascii_uppercase()));
    let saves = user
        .join("nand")
        .join("user")
        .join("save")
        .join("0000000000000000");
    EngineFiles {
        data_dir: Some(user),
        saves_dir: Some(saves),
        mods_dir: mods,
        launch_args: lichii::launch_args(&found.path.to_string_lossy(), true),
    }
}

/// A ROM found in the dump folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundRom {
    pub path: PathBuf,
    pub rom: RomId,
    /// Size and modification time (seconds) of the file as read.
    pub stamp: (u64, u64),
    /// The further discs of a game in several, in their order.
    pub discs: Vec<PathBuf>,
    /// Grouped Switch update dump files (`...800`) belonging to this base game.
    pub updates: Vec<PathBuf>,
    /// Grouped Switch DLC dump files (`...1xxx`) belonging to this base game.
    pub dlcs: Vec<PathBuf>,
    /// Highest patch version detected across the base package and its updates (e.g. "v131072").
    pub patch_version: Option<String>,
}

pub(super) fn stamp_of(path: &Path) -> (u64, u64) {
    std::fs::metadata(path).map(|meta| crate::dumps::stamp_in(&meta)).unwrap_or_default()
}

pub fn is_emulated(game: &GameEntry) -> bool {
    game.adapter == AdapterKind::Emulated
}

/// The whole library scan: recomps from the scan folders, then the ROMs of the dump folders of
/// each console whose emulation is on.
pub fn scan_with_roms(config: &MangoConfig, existing: &[GameEntry]) -> Vec<GameEntry> {
    let mut library = crate::scanner::scan_and_merge(&config.scan_dirs, existing);
    let emulated: Vec<&Console> = CONSOLES.iter().copied().filter(|c| config.emulates(c.platform)).collect();
    if emulated.is_empty() {
        return library;
    }
    let known = library.iter().filter_map(|game| game.rom.as_ref().map(|rom| (rom, game.platform.as_str())));
    archives::learn(known.map(|(rom, platform)| (rom.path.as_str(), (rom.size, rom.modified), platform)));
    for console in emulated {
        let found = find_roms(console, &config.dump_dirs, &library);
        let custom_exe = match console.platform {
            "Switch 2" => engine::resolve_custom_exe(config.emulator_settings.lichii.custom_exe.as_deref()),
            "Switch" => engine::resolve_custom_exe(config.emulator_settings.eden.custom_exe.as_deref()),
            _ => None,
        };
        let engine_exe = custom_exe
            .unwrap_or_else(console.engine_exe)
            .to_string_lossy()
            .into_owned();
        refresh_console(&mut library, console, found, &engine_exe);
    }
    archives::keep();
    leave_with_their_folder(&mut library, &config.dump_dirs);
    crate::scanner::sort_library(&mut library);
    library
}

/// A console's ROMs in the dump folders, one per dump (the same ROM twice keeps its first path,
/// in path order). A file read before and unchanged since is not read again: a thousand zipped
/// ROMs took 40 s to read on a hard disk.
pub fn find_roms(console: &Console, dump_dirs: &[String], library: &[GameEntry]) -> Vec<FoundRom> {
    let read_before: HashMap<&str, (&GameEntry, &RomRef)> = library
        .iter()
        .filter(|g| is_emulated(g) && g.platform == console.platform)
        .filter_map(|g| g.rom.as_ref().filter(|r| r.size > 0).map(|r| (r.path.as_str(), (g, r))))
        .collect();
    let is_switch = console.platform == "Switch" || console.platform == "Switch 2";
    let mut paths = (console.candidates)(dump_dirs);
    paths.sort();
    if is_switch {
        let expected_gen = if console.platform == "Switch 2" { 2 } else { 1 };
        let prefix = if expected_gen == 2 { "sw2" } else { "sw1" };
        let mut bases: Vec<(u64, FoundRom)> = Vec::new();
        let mut updates_by_family: HashMap<u64, Vec<(PathBuf, Option<u32>)>> = HashMap::new();
        let mut dlcs_by_family: HashMap<u64, Vec<PathBuf>> = HashMap::new();

        for path in paths {
            let Some(info) = crate::dumps::classify_switch_dump(&path) else {
                continue;
            };
            if info.generation != expected_gen {
                continue;
            }
            match info.kind {
                crate::dumps::SwitchDumpKind::Base => {
                    let Some(rom) = read_switch_gen(&path, expected_gen, prefix) else {
                        continue;
                    };
                    let stamp = stamp_of(&path);
                    let patch_version = info.version.filter(|&v| v > 0).map(|v| format!("v{v}"));
                    bases.push((
                        info.base_id,
                        FoundRom {
                            path,
                            rom,
                            stamp,
                            discs: Vec::new(),
                            updates: Vec::new(),
                            dlcs: Vec::new(),
                            patch_version,
                        },
                    ));
                }
                crate::dumps::SwitchDumpKind::Update => {
                    if info.base_id != 0 {
                        updates_by_family
                            .entry(info.base_id)
                            .or_default()
                            .push((path, info.version));
                    }
                }
                crate::dumps::SwitchDumpKind::Dlc => {
                    if info.base_id != 0 {
                        dlcs_by_family.entry(info.base_id).or_default().push(path);
                    }
                }
            }
        }

        let mut seen = HashSet::new();
        let mut grouped = Vec::new();
        for (base_id, mut game) in bases {
            if !seen.insert(game.rom.id.clone()) {
                continue;
            }
            if base_id != 0 {
                let mut best_ver = game
                    .patch_version
                    .as_deref()
                    .and_then(|s| s.strip_prefix('v'))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                if let Some(upds) = updates_by_family.get(&base_id) {
                    for (p, v) in upds {
                        game.updates.push(p.clone());
                        if let Some(ver) = *v {
                            best_ver = best_ver.max(ver);
                        }
                    }
                }
                if let Some(dlcs) = dlcs_by_family.get(&base_id) {
                    game.dlcs = dlcs.clone();
                }
                if best_ver > 0 {
                    game.patch_version = Some(format!("v{best_ver}"));
                }
            }
            grouped.push(game);
        }
        return grouped;
    }
    let found = paths
        .into_iter()
        .filter_map(|path| {
            let stamp = stamp_of(&path);
            let key = path.to_string_lossy();
            let unchanged = read_before
                .get(key.as_ref())
                .filter(|(_, r)| (r.size, r.modified) == stamp);
            let rom = match unchanged {
                Some((game, r)) => RomId {
                    id: game.id.clone(),
                    title: game.name.clone(),
                    game_code: r.game_code.clone(),
                    ..RomId::default()
                },
                None => (console.read)(&path)?,
            };
            Some(FoundRom {
                path,
                rom,
                stamp,
                discs: Vec::new(),
                updates: Vec::new(),
                dlcs: Vec::new(),
                patch_version: None,
            })
        })
        .collect();
    with_their_discs(found)
}

/// One game per dump: its first disc, given the others. A second disc alone is no game.
fn with_their_discs(found: Vec<FoundRom>) -> Vec<FoundRom> {
    let (mut games, mut others): (Vec<_>, Vec<_>) = found.into_iter().partition(|f| f.rom.disc == 0);
    let mut seen = HashSet::new();
    games.retain(|game| seen.insert(game.rom.id.clone()));
    others.sort_by_key(|other| other.rom.disc);
    others.dedup_by_key(|other| (other.rom.disc, other.rom.id.clone()));
    for game in &mut games {
        let its_own = others.iter().filter(|other| other.rom.id == game.rom.id);
        game.discs = its_own.map(|other| other.path.clone()).collect();
    }
    games
}

/// A new library entry for one ROM of `console`.
pub fn entry(console: &Console, found: &FoundRom, engine_exe: &str) -> GameEntry {
    let path_text = found.path.to_string_lossy().into_owned();
    let file_name = found
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = found.rom.name.clone().unwrap_or_else(|| rom::display_name(&file_name));
    let engine_ref = if console.platform == "Switch" || console.platform == "Switch 2" {
        let p = Path::new(engine_exe);
        if p.is_file() {
            Some(p)
        } else {
            p.parent().filter(|d| !d.as_os_str().is_empty())
        }
    } else {
        Path::new(engine_exe).parent().filter(|p| !p.as_os_str().is_empty())
    };
    let files = (console.files)(engine_ref, found);
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    GameEntry {
        id: found.rom.id.clone(),
        name: if title.is_empty() { found.rom.title.clone() } else { title },
        platform: console.platform.into(),
        adapter: AdapterKind::Emulated,
        install_dir: found
            .path
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        data_dir: files.data_dir.map(text).unwrap_or_default(),
        exe_path: engine_exe.to_string(),
        launch_args: files.launch_args,
        launch_env: HashMap::new(),
        repo: None,
        installed_version: None,
        installed_release_tag: None,
        installed_release_at: None,
        game_version: found.patch_version.clone(),
        ini_path: None,
        saves_dir: files.saves_dir.map(text),
        extra_saves_paths: Vec::new(),
        mods_dir: files.mods_dir.map(text),
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: console.accent.into(),
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),

        looks_built: false,
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        prepare_choice: None,
        last_disc: None,
        manual: false,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: Some(RomRef {
            path: path_text,
            game_code: found.rom.game_code.clone(),
            sha256: None,
            size: found.stamp.0,
            modified: found.stamp.1,
            discs: found.discs.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            updates: found.updates.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            dlcs: found.dlcs.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            patch_version: found.patch_version.clone(),
        }),
        emulator_overrides: None,
        former_ids: Vec::new(),
    }
}

/// A new library entry for one N64 ROM.
#[cfg(test)]
pub fn entry_for(path: &Path, header: &RomHeader, engine_exe: &str) -> GameEntry {
    let found = FoundRom {
        path: path.to_path_buf(),
        rom: RomId::n64(header),
        stamp: stamp_of(path),
        discs: Vec::new(),
        updates: Vec::new(),
        dlcs: Vec::new(),
        patch_version: None,
    };
    entry(&N64, &found, engine_exe)
}

/// Brings the library's N64 games in line with the ROMs found now (`refresh_console`).
#[cfg(test)]
pub fn refresh(library: &mut Vec<GameEntry>, found: Vec<(PathBuf, RomHeader)>, engine_exe: &str) {
    let found = found
        .into_iter()
        .map(|(path, header)| FoundRom {
            stamp: stamp_of(&path),
            rom: RomId::n64(&header),
            path,
            discs: Vec::new(),
            updates: Vec::new(),
            dlcs: Vec::new(),
            patch_version: None,
        })
        .collect();
    refresh_console(library, &N64, found, engine_exe);
}

/// Brings the library's emulated games of `console` in line with the ROMs found now. A ROM still
/// there keeps its play time, cover and choices, even moved or renamed (its id comes from its
/// header). A ROM no longer found leaves, unless its drive is unplugged or the player made
/// something of the game (played, renamed, hidden): it then waits, offline, as a recomp without its
/// files does. The other consoles' games are left alone.
pub fn refresh_console(library: &mut Vec<GameEntry>, console: &Console, found: Vec<FoundRom>, engine_exe: &str) {
    let is_switch = console.platform == "Switch" || console.platform == "Switch 2";
    let found_ids: HashSet<String> = found.iter().map(|f| f.rom.id.clone()).collect();
    let found_paths: HashSet<String> = found
        .iter()
        .map(|f| crate::scanner::path_key(&f.path))
        .collect();
    // Those whose saves could not follow them to their new id this time
    let mut held: HashSet<String> = HashSet::new();
    for rom in &found {
        // Another file with the same header does not take the place of the one that was played
        let played = library
            .iter()
            .find(|g| g.id == rom.rom.id && g.last_played.is_some())
            .and_then(|g| g.rom.as_ref())
            .map(|r| PathBuf::from(&r.path))
            .filter(|p| *p != rom.path && (console.read)(p).is_some_and(|other| other.id == rom.rom.id));
        let source = match &played {
            Some(path) => FoundRom { path: path.clone(), stamp: stamp_of(path), ..rom.clone() },
            None => rom.clone(),
        };
        let fresh = entry(console, &source, engine_exe);
        let fresh_path = fresh.rom.as_ref().map(|r| r.path.clone()).unwrap_or_default();
        let fresh_key = crate::scanner::path_key(Path::new(&fresh_path));
        let matched_idx = library
            .iter()
            .position(|g| g.id == fresh.id)
            .or_else(|| {
                // Migrate an earlier entry pointing to the exact same ROM file when its identity
                // improves (e.g. a ticketless Switch NSP upgraded from a filename hash to its real
                // Title ID from `.cnmt.xml`). Not the entry of a game found elsewhere now: this is
                // another one put under its old name, which would take its saves (N-1).
                library.iter().position(|g| {
                    is_emulated(g)
                        && g.platform == console.platform
                        && !found_ids.contains(&g.id)
                        && g.rom
                            .as_ref()
                            .is_some_and(|r| crate::scanner::path_key(Path::new(&r.path)) == fresh_key)
                })
            });
        match matched_idx {
            Some(idx) => {
                let prev = &mut library[idx];
                let same_file = prev.rom.as_ref().is_some_and(|r| r.path == fresh_path);
                let sha256 = if same_file {
                    prev.rom.as_ref().and_then(|r| r.sha256.clone())
                } else {
                    None
                };
                // Known by another id now, read better or patched in place: its saves and their backups go
                // with it (RN-02)
                if prev.id != fresh.id {
                    if !carry_saves(prev.saves_dir.as_deref(), fresh.saves_dir.as_deref(), &prev.id, &fresh.id) {
                        held.insert(prev.id.clone());
                        continue;
                    }
                    prev.takes_id(&fresh.id);
                }
                if is_switch && !prev.manual && !fresh.name.is_empty() {
                    prev.name = fresh.name.clone();
                }
                prev.adapter = AdapterKind::Emulated;
                prev.platform = console.platform.into();
                prev.install_dir = fresh.install_dir.clone();
                prev.data_dir = fresh.data_dir.clone();
                prev.saves_dir = fresh.saves_dir.clone();
                prev.mods_dir = fresh.mods_dir.clone();
                prev.exe_path = fresh.exe_path.clone();
                prev.launch_args = fresh.launch_args.clone();
                prev.offline = false;
                prev.missing_files = false;
                if is_switch {
                    prev.game_version = fresh.game_version.clone();
                }
                prev.rom = fresh.rom.clone().map(|r| RomRef { sha256, ..r });
            }
            None => library.push(fresh),
        }
    }
    library.retain_mut(|game| {
        if !is_emulated(game) || game.platform != console.platform || found_ids.contains(&game.id) || held.contains(&game.id) {
            return true;
        }
        let Some(path) = game.rom.as_ref().map(|r| PathBuf::from(&r.path)) else {
            return false;
        };
        // Drop any stale duplicate entry whose ROM file is already claimed by a refreshed entry
        if found_paths.contains(&crate::scanner::path_key(&path)) {
            return false;
        }
        // Its file or extracted dump folder may be there, out of the walk's reach this time
        game.offline = !path.exists();
        // Moved, or its folder renamed: the scan at launch comes before the new folder can be given,
        // and the play time went with the game. An untouched one comes back as it was
        !game.offline || has_choices(game) || !drive_present(&path)
    });
}

/// The player played the game, or chose something for it: it waits for its ROM to come back.
fn has_choices(game: &GameEntry) -> bool {
    game.playtime_seconds > 0
        || game.manual
        || game.hidden
        || game.favorite
        || game.completion_status.is_some()
        || game.emulator_overrides.is_some()
        || !game.use_global_graphics
}

/// A dump folder taken out of the settings takes its ROMs with it: they stayed in the library, to
/// be taken out one by one. A game that was played or changed stays, for the player to decide.
fn leave_with_their_folder(library: &mut Vec<GameEntry>, dump_dirs: &[String]) {
    library.retain(|game| {
        let Some(rom) = game.rom.as_ref().filter(|_| is_emulated(game)) else {
            return true;
        };
        let within = |dir: &String| crate::scanner::path_within(Path::new(&rom.path), Path::new(dir));
        has_choices(game) || dump_dirs.iter().any(within)
    });
}

/// The disk of a ROM is there: on Windows its letter, on Linux the folder it is mounted on.
fn drive_present(path: &Path) -> bool {
    #[cfg(not(windows))]
    if let Some(folder) = crate::drives::mount_folder(path) {
        return folder.is_dir();
    }
    path.ancestors().last().is_some_and(|root| root.exists())
}

/// Scans configured dump folders for Switch 1 / Switch 2 Update or DLC packages whose Base game
/// Title ID is missing, so Mango can surface a soft, non-blocking warning in Settings -> Emulators.
pub fn find_orphan_switch_addons(dump_dirs: &[String]) -> Vec<crate::models::OrphanSwitchAddon> {
    let mut paths = crate::dumps::switch_candidates(dump_dirs);
    paths.sort();

    let norm_title = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };

    let mut present_bases: HashSet<u64> = HashSet::new();
    let mut present_bare_titles: HashSet<String> = HashSet::new();
    let mut addons: Vec<(u8, crate::dumps::SwitchDumpKind, u64, PathBuf)> = Vec::new();

    for path in paths {
        let Some(info) = crate::dumps::classify_switch_dump(&path) else {
            continue;
        };
        match info.kind {
            crate::dumps::SwitchDumpKind::Base => {
                if info.base_id != 0 {
                    present_bases.insert(info.base_id);
                } else if let Some(fname) = path.file_name().map(|n| n.to_string_lossy()) {
                    let key = norm_title(&rom::switch_display_name(&fname));
                    if !key.is_empty() {
                        present_bare_titles.insert(key);
                    }
                }
            }
            crate::dumps::SwitchDumpKind::Update | crate::dumps::SwitchDumpKind::Dlc => {
                addons.push((info.generation, info.kind, info.base_id, path));
            }
        }
    }

    let mut orphans = Vec::new();
    for (generation, kind, base_id, path) in addons {
        if base_id != 0 && present_bases.contains(&base_id) {
            continue;
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let known_title = (base_id != 0)
            .then(|| {
                super::switch_ini::known_switch_title(base_id)
                    .or_else(|| super::switch_ini::known_switch_title(base_id | 1))
                    .map(String::from)
            })
            .flatten();
        // Avoid false positives when the matching base game is a bare `.xci`/`.nx` without a TID
        let addon_name_key = norm_title(&rom::switch_display_name(&file_name));
        if !addon_name_key.is_empty() && present_bare_titles.contains(&addon_name_key) {
            continue;
        }
        if let Some(ref kt) = known_title {
            let kt_key = norm_title(kt);
            if !kt_key.is_empty() && present_bare_titles.contains(&kt_key) {
                continue;
            }
        }
        orphans.push(crate::models::OrphanSwitchAddon {
            platform: if generation == 2 {
                "Switch 2".into()
            } else {
                "Switch".into()
            },
            kind: match kind {
                crate::dumps::SwitchDumpKind::Update => "update".into(),
                _ => "dlc".into(),
            },
            file_name,
            path: path.to_string_lossy().into_owned(),
            base_title_id: if base_id != 0 {
                format!("{base_id:016X}")
            } else {
                String::new()
            },
            known_title,
        });
    }
    orphans.sort_by(|a, b| {
        a.platform
            .cmp(&b.platform)
            .then_with(|| a.base_title_id.cmp(&b.base_title_id))
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    orphans.truncate(100);
    orphans
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-02: a game known by another id keeps its saves, in the folder of its new id; any other
    /// folder is its engine's, left alone.
    #[test]
    fn saves_follow_a_game_to_its_new_id() {
        let root = std::env::temp_dir().join(format!("mango-saves-{}", uuid::Uuid::new_v4()));
        let (old, new) = (root.join("nes-old"), root.join("nes-new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("game.sav"), b"save").unwrap();
        let path = |dir: &Path| dir.to_string_lossy().into_owned();
        assert!(carry_saves(Some(&path(&old)), Some(&path(&new)), "nes-old", "nes-new"));
        assert!(!old.exists() && std::fs::read(new.join("game.sav")).unwrap() == b"save");
        // The new one's own saves are never replaced, and a folder not named after the id is not moved
        std::fs::create_dir_all(&old).unwrap();
        assert!(carry_saves(Some(&path(&old)), Some(&path(&new)), "nes-old", "nes-new"));
        assert!(old.exists());
        let shared = root.join("nand");
        std::fs::create_dir_all(&shared).unwrap();
        assert!(carry_saves(Some(&path(&shared)), Some(&path(&root.join("nes-other"))), "nes-old", "nes-other"));
        assert!(shared.exists());
        // N-10: held by another program, they are said not to have moved
        #[cfg(windows)]
        {
            let held = std::fs::File::create(old.join("held.sav")).unwrap();
            let there = root.join("nes-third");
            assert!(!carry_saves(Some(&path(&old)), Some(&path(&there)), "nes-old", "nes-third") && old.is_dir());
            drop(held);
            assert!(carry_saves(Some(&path(&old)), Some(&path(&there)), "nes-old", "nes-third") && there.is_dir());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    use crate::system::test_kit::native;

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
        let path = native(r"F:\ROMS N64\Legend of Zelda, The - Ocarina of Time (Europe) (En,Fr,De).n64");
        let entry = entry_for(Path::new(&path), &header(0xEC70_83B8, "NZLP"), &native(r"C:\engine\gopher64.exe"));
        assert_eq!(entry.id, "n64-ec7083b812345678");
        assert_eq!(entry.name, "The Legend of Zelda: Ocarina of Time");
        assert_eq!(entry.platform, "N64");
        assert_eq!(entry.adapter, AdapterKind::Emulated);
        assert_eq!(entry.install_dir, native(r"F:\ROMS N64"));
        assert_eq!(entry.launch_args.last(), Some(&path));
        assert_eq!(entry.rom.unwrap().game_code, "NZLP");
    }

    #[test]
    fn a_gamecube_game_is_named_by_its_disc() {
        use crate::dumps::discs::tests::header;
        let dir = std::env::temp_dir().join(format!("mango-discs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let disc = |file: &str, id: &str, number: u8| {
            std::fs::write(dir.join(file), header(id, number, 0, "METAL GEAR SOLID")).unwrap();
        };
        disc("b.iso", "GGSPA4", 0);
        disc("a.iso", "GGSPA4", 1);
        disc("game.rvz", "GMSP01", 0);
        disc("unknown (Europe).gcm", "GZZP99", 0);
        disc("second disc alone.iso", "GKBE01", 1);
        let found = find_roms(&GAMECUBE, &[dir.to_string_lossy().into_owned()], &[]);
        let mut library = Vec::new();
        refresh_console(&mut library, &GAMECUBE, found, &native(r"C:\engines\dolphin\Dolphin.exe"));
        library.sort_by(|a, b| a.name.cmp(&b.name));
        let names: Vec<(&str, &str)> = library.iter().map(|g| (g.id.as_str(), g.name.as_str())).collect();
        assert_eq!(
            names,
            [
                ("gc-ggspa4", "Metal Gear Solid: The Twin Snakes"),
                ("gc-gmsp01", "Super Mario Sunshine"),
                ("gc-gzzp99", "unknown"),
            ]
        );
        // Both discs, the first one first, and a memory card of its own
        let both: Vec<String> = ["b.iso", "a.iso"].iter().map(|f| dir.join(f).to_string_lossy().into_owned()).collect();
        let snakes = &library[0];
        assert_eq!(snakes.rom.as_ref().unwrap().discs, both[1..]);
        assert_eq!(snakes.launch_args.iter().rev().step_by(2).take(2).collect::<Vec<_>>(), [&both[1], &both[0]]);
        assert!(snakes.saves_dir.as_deref().unwrap().ends_with("gc-ggspa4"));
        assert_eq!(snakes.platform, "GameCube");

        // Scanned again, unchanged, then without its second disc
        let found = find_roms(&GAMECUBE, &[dir.to_string_lossy().into_owned()], &library);
        assert_eq!(found.iter().find(|f| f.rom.id == "gc-ggspa4").unwrap().discs, [dir.join("a.iso")]);
        std::fs::remove_file(dir.join("a.iso")).unwrap();
        let found = find_roms(&GAMECUBE, &[dir.to_string_lossy().into_owned()], &library);
        refresh_console(&mut library, &GAMECUBE, found, "");
        assert!(library[0].rom.as_ref().unwrap().discs.is_empty());
        assert_eq!(library.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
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

    /// N-1: another game put under the old name of one that moved does not take its place, nor its saves.
    #[test]
    fn a_game_found_elsewhere_is_not_replaced_by_the_one_under_its_old_name() {
        let dir = std::env::temp_dir();
        let (old, new) = (dir.join("Game.z64"), dir.join("Other folder").join("Game.z64"));
        let mut library = vec![entry_for(&old, &header(1, "NGMP"), "")];
        library[0].playtime_seconds = 3600;
        let id = library[0].id.clone();
        refresh(&mut library, vec![(old.clone(), header(2, "NOTH")), (new.clone(), header(1, "NGMP"))], "");
        let times: Vec<(&str, u64, &str)> = library.iter().map(|g| (g.id.as_str(), g.playtime_seconds, g.rom.as_ref().unwrap().path.as_str())).collect();
        assert_eq!(times.len(), 2);
        assert!(times.contains(&(id.as_str(), 3600, new.to_string_lossy().as_ref())), "{times:?}");
        assert!(times.iter().any(|(other, played, path)| *other != id && *played == 0 && *path == old.to_string_lossy()), "{times:?}");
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
        let unplugged = match cfg!(windows) {
            true => format!(r"{free}:\ROMS\Unplugged (Europe).z64"),
            false => "/run/media/player/no such disk/ROMS/Unplugged (Europe).z64".to_string(),
        };
        let unplugged = PathBuf::from(unplugged);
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
        let rom = |dir: &str, n: u32| entry_for(&Path::new(&native(dir)).join(format!("{n}.z64")), &header(n, "NGMP"), "");
        let mut recomp = rom(r"D:\Out", 5);
        recomp.adapter = AdapterKind::RecompManifest;
        recomp.rom = None;
        let mut library = vec![rom(r"D:\Out", 1), rom(r"D:\Out\sub", 2), rom(r"D:\In", 3), rom(r"D:\Out", 4), recomp];
        library[1].playtime_seconds = 60;
        // Whatever its case on Windows
        leave_with_their_folder(&mut library, &[native(if cfg!(windows) { r"d:\in\" } else { r"D:\In\" })]);
        let names: Vec<&str> = library.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["2", "3", "5"]);
    }

    #[test]
    fn a_rom_the_player_chose_something_for_waits_for_its_folder() {
        // FIC-09: its folder renamed, or taken out of the settings for a while, the game came back as a new one
        let rom = |n: u32| entry_for(&std::env::temp_dir().join("mango-no-such-folder").join(format!("{n}.z64")), &header(n, "NGMP"), "");
        let mut library: Vec<GameEntry> = (1..=6).map(rom).collect();
        library[1].emulator_overrides = Some(serde_json::json!({ "upscale": "4x" }));
        library[2].completion_status = Some("backlog".into());
        library[3].hidden = true;
        library[4].use_global_graphics = false;
        library[5].favorite = true;
        refresh(&mut library, Vec::new(), "");
        let names = |library: &[GameEntry]| library.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&library), ["2", "3", "4", "5", "6"], "nothing was chosen for the first");
        leave_with_their_folder(&mut library, &[]);
        assert_eq!(names(&library), ["2", "3", "4", "5", "6"]);
    }

    #[test]
    fn ticketless_nsp_with_cnmt_xml_upgrades_legacy_entry_in_place() {
        let dir = std::env::temp_dir().join(format!("mango-sw1-cnmt-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let nsp = dir.join("Super Mario Bros Wonder [v0] NSP -CLC.nsp");
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>",
            "<ContentMeta><Type>Application</Type><Id>0x010015100b514000</Id>",
            "<Content><Type>Program</Type><Id>80c9212bec9f9b276ed1db4a55fe0fd6</Id></Content>",
            "<PatchId>0x010015100b514800</PatchId></ContentMeta>"
        );
        let xml_name = b"meta.cnmt.xml\0";
        let mut pfs0 = Vec::new();
        pfs0.extend_from_slice(b"PFS0");
        pfs0.extend_from_slice(&1u32.to_le_bytes());
        pfs0.extend_from_slice(&(xml_name.len() as u32).to_le_bytes());
        pfs0.extend_from_slice(&0u32.to_le_bytes());
        pfs0.extend_from_slice(&0u64.to_le_bytes()); // data_offset
        pfs0.extend_from_slice(&(xml.len() as u64).to_le_bytes()); // file_size
        pfs0.extend_from_slice(&0u32.to_le_bytes()); // name_offset
        pfs0.extend_from_slice(&0u32.to_le_bytes());
        pfs0.extend_from_slice(xml_name);
        pfs0.extend_from_slice(xml.as_bytes());
        std::fs::write(&nsp, &pfs0).unwrap();

        // Simulate an older library.json entry that fell back to a filename hash + raw name
        let stamp = stamp_of(&nsp);
        let mut legacy = entry(
            &SWITCH,
            &FoundRom {
                path: nsp.clone(),
                rom: RomId {
                    id: "sw1-6ab91bec551da7df".into(),
                    title: "Super Mario Bros Wonder [v0] NSP -CLC".into(),
                    game_code: String::new(),
                    name: Some("Super Mario Bros Wonder [v0] NSP -CLC".into()),
                    disc: 0,
                },
                stamp,
                discs: Vec::new(),
                updates: Vec::new(),
                dlcs: Vec::new(),
                patch_version: None,
            },
            r"C:\engines\eden\eden.exe",
        );
        legacy.playtime_seconds = 1800;
        let mut library = vec![legacy];

        let found = find_roms(&SWITCH, &[dir.to_string_lossy().into_owned()], &library);
        refresh_console(&mut library, &SWITCH, found, r"C:\engines\eden\eden.exe");

        assert_eq!(library.len(), 1, "upgraded in place without duplicates");
        assert_eq!(library[0].id, "sw1-010015100b514000");
        assert_eq!(library[0].name, "Super Mario Bros. Wonder");
        assert_eq!(library[0].rom.as_ref().unwrap().game_code, "010015100B514000");
        assert_eq!(library[0].playtime_seconds, 1800);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switch_updates_and_dlcs_group_onto_base_game_without_duplicate_tiles() {
        let dir = std::env::temp_dir().join(format!("mango-sw1-group-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let make_nsp = |filename: &str, files: &[(&str, &[u8])]| {
            let mut names = Vec::new();
            let mut offsets = Vec::new();
            let mut data_off = 0u64;
            let mut entries = Vec::new();
            for (name, body) in files {
                offsets.push(names.len() as u32);
                names.extend_from_slice(name.as_bytes());
                names.push(0);
                entries.push((data_off, body.len() as u64));
                data_off += body.len() as u64;
            }
            let mut pfs0 = Vec::new();
            pfs0.extend_from_slice(b"PFS0");
            pfs0.extend_from_slice(&(files.len() as u32).to_le_bytes());
            pfs0.extend_from_slice(&(names.len() as u32).to_le_bytes());
            pfs0.extend_from_slice(&0u32.to_le_bytes());
            for (idx, (off, sz)) in entries.into_iter().enumerate() {
                pfs0.extend_from_slice(&off.to_le_bytes());
                pfs0.extend_from_slice(&sz.to_le_bytes());
                pfs0.extend_from_slice(&offsets[idx].to_le_bytes());
                pfs0.extend_from_slice(&0u32.to_le_bytes());
            }
            pfs0.extend_from_slice(&names);
            for (_, body) in files {
                pfs0.extend_from_slice(body);
            }
            let p = dir.join(filename);
            std::fs::write(&p, &pfs0).unwrap();
            p
        };

        // Base game + update (0x800) + two DLCs (0x1001, 0x1002) for Breath of the Wild (01007EF00011E000)
        // Also test multi-content NSP with an update .tik AND a ticketless base .cnmt.xml
        let base_xml = b"<ContentMeta><Type>Application</Type><Id>0x01007ef00011e000</Id><Version>0</Version></ContentMeta>";
        let upd_xml = b"<ContentMeta><Type>Patch</Type><Id>0x01007ef00011e800</Id><Version>131072</Version></ContentMeta>";
        let base = make_nsp(
            "BotW [01007EF00011E000][v0].nsp",
            &[
                ("01007ef00011e8000000000000000001.tik", b"tik"),
                ("base.cnmt.xml", base_xml),
            ],
        );
        let upd = make_nsp(
            "BotW Update [01007EF00011E800][v131072].nsp",
            &[("upd.cnmt.xml", upd_xml)],
        );
        let dlc1 = make_nsp(
            "BotW DLC1 [01007EF00011F001].nsp",
            &[("01007ef00011f0010000000000000001.tik", b"tik")],
        );
        let dlc2 = make_nsp(
            "BotW DLC2 [01007EF00011F002].nsp",
            &[("01007ef00011f0020000000000000001.tik", b"tik")],
        );
        // Orphan update for another game with no base dump: must NOT create a tile
        let _orphan_upd = make_nsp(
            "Other Game Update [010015100B514800][v65536].nsp",
            &[("010015100b5148000000000000000001.tik", b"tik")],
        );

        let found = find_roms(&SWITCH, &[dir.to_string_lossy().into_owned()], &[]);
        assert_eq!(found.len(), 1, "only base game creates a library entry");
        assert_eq!(found[0].path, base);
        assert_eq!(found[0].updates, vec![upd.clone()]);
        assert_eq!(found[0].dlcs, vec![dlc1.clone(), dlc2.clone()]);
        assert_eq!(found[0].patch_version.as_deref(), Some("v131072"));

        let mut library = Vec::new();
        refresh_console(&mut library, &SWITCH, found, r"C:\engines\eden\eden.exe");
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].name, "The Legend of Zelda: Breath of the Wild");
        assert_eq!(library[0].game_version.as_deref(), Some("v131072"));
        let r = library[0].rom.as_ref().unwrap();
        assert_eq!(r.updates.len(), 1);
        assert_eq!(r.dlcs.len(), 2);
        assert_eq!(r.patch_version.as_deref(), Some("v131072"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wii_disc_is_discovered_and_named_via_dolphin() {
        use crate::dumps::discs::tests::wii_header;
        let dir = std::env::temp_dir().join(format!("mango-wii-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut wbfs = vec![0u8; 0x200];
        wbfs[..4].copy_from_slice(b"WBFS");
        wbfs[8] = 9;
        wbfs.extend(wii_header("RMGE01", 0, 0, "SUPER MARIO GALAXY"));
        std::fs::write(dir.join("galaxy.wbfs"), wbfs).unwrap();

        let found = find_roms(&WII, &[dir.to_string_lossy().into_owned()], &[]);
        assert_eq!(found.len(), 1);
        let mut library = Vec::new();
        refresh_console(&mut library, &WII, found, &native(r"C:\engines\dolphin\Dolphin.exe"));
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].id, "wii-rmge01");
        assert_eq!(library[0].platform, "Wii");
        assert_eq!(library[0].name, "Super Mario Galaxy");
        assert!(library[0].saves_dir.as_deref().unwrap().contains("524d4745"));
        assert!(library[0].mods_dir.as_deref().unwrap().contains("RMGE01"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refresh_backfills_mods_dir_on_existing_emulated_entry() {
        let dir = std::env::temp_dir().join(format!("mango-sw1-mods-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let nsp = dir.join("Super Mario Bros Wonder [010015100B514000][v0].nsp");
        std::fs::write(&nsp, b"PFS0\0\0\0\0\0\0\0\0\0\0\0\0").unwrap();

        let found = find_roms(&SWITCH, &[dir.to_string_lossy().into_owned()], &[]);
        assert_eq!(found.len(), 1);
        let eden_exe = native(r"C:\engines\eden\eden.exe");

        // Simulate an entry saved by 0.7.8 (before 0.8.0 added mods_dir)
        let mut legacy = entry(&SWITCH, &found[0], &eden_exe);
        legacy.mods_dir = None;
        let mut library = vec![legacy];

        refresh_console(&mut library, &SWITCH, found, &eden_exe);
        assert_eq!(library.len(), 1);
        let mods = library[0].mods_dir.as_deref().unwrap_or("");
        assert!(
            mods.contains("010015100B514000"),
            "expected mods_dir to be backfilled for existing entry, got: {mods:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn find_orphan_switch_addons_reports_only_addons_missing_their_base() {
        let dir = std::env::temp_dir().join(format!("mango-sw-orphans-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let pfs0 = b"PFS0\0\0\0\0\0\0\0\0\0\0\0\0";

        // BotW has both Base + Update -> NOT orphan
        std::fs::write(dir.join("BotW [01007EF00011E000][v0].nsp"), pfs0).unwrap();
        std::fs::write(dir.join("BotW Update [01007EF00011E800][v131072].nsp"), pfs0).unwrap();
        // Wonder Update + DLC have NO Base -> BOTH reported as orphans
        std::fs::write(dir.join("Wonder Update [010015100B514800][v65536].nsp"), pfs0).unwrap();
        std::fs::write(dir.join("Wonder DLC [010015100B515001].nsp"), pfs0).unwrap();

        let orphans = find_orphan_switch_addons(&[dir.to_string_lossy().into_owned()]);
        assert_eq!(orphans.len(), 2, "got {orphans:?}");
        assert!(orphans.iter().all(|o| o.base_title_id == "010015100B514000"));
        assert!(orphans.iter().all(|o| o.platform == "Switch"));
        assert!(orphans
            .iter()
            .all(|o| o.known_title.as_deref() == Some("Super Mario Bros. Wonder")));
        assert!(orphans.iter().any(|o| o.kind == "update"));
        assert!(orphans.iter().any(|o| o.kind == "dlc"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An extracted game (`exefs` + `romfs`) cannot be started by Eden v0.2.1: for a folder it
    /// opens `<folder>/main` (core.cpp, GetGameFileFromPath), and a loose `exefs/main` gets no
    /// RomFS (deconstructed_rom_directory.cpp never sets one). It is not offered to play.
    #[test]
    fn an_extracted_switch_game_is_not_offered_to_play() {
        let dir = std::env::temp_dir().join(format!("mango-sw-extracted-{}", uuid::Uuid::new_v4()));
        let game = dir.join("Zelda TotK (extrait)");
        let exefs = game.join("exefs");
        std::fs::create_dir_all(&exefs).unwrap();
        std::fs::create_dir_all(game.join("romfs")).unwrap();
        // main.npdm: META, then ACI0 at 0x80 with the program ID
        let mut npdm = vec![0u8; 0x100];
        npdm[..4].copy_from_slice(b"META");
        npdm[0x70..0x74].copy_from_slice(&0x80u32.to_le_bytes());
        npdm[0x80..0x84].copy_from_slice(b"ACI0");
        npdm[0x90..0x98].copy_from_slice(&0x0100_F2C0_115B_6000u64.to_le_bytes());
        std::fs::write(exefs.join("main.npdm"), &npdm).unwrap();
        std::fs::write(exefs.join("main"), b"NSO0").unwrap();
        std::fs::write(dir.join("Wonder [010015100B514000][v0].nsp"), b"PFS0\0\0\0\0\0\0\0\0\0\0\0\0").unwrap();
        // It is a game all the same
        assert!(crate::dumps::classify_switch_dump(&game).is_some_and(|info| info.kind == crate::dumps::SwitchDumpKind::Base));

        let found = find_roms(&SWITCH, &[dir.to_string_lossy().into_owned()], &[]);
        let _ = std::fs::remove_dir_all(&dir);
        let paths: Vec<_> = found.iter().map(|rom| rom.path.clone()).collect();
        assert!(!paths.contains(&game), "offered to play: {paths:?}");
        assert_eq!(paths.len(), 1, "the NSP beside it stays: {paths:?}");
    }

    #[test]
    fn orphan_addons_ignore_parent_base_tid_folder_and_resolve_switch2_editions() {
        let dir = std::env::temp_dir().join(format!("mango-sw-orphans-p2-{}", uuid::Uuid::new_v4()));
        let parent_with_base_tid = dir.join("Super Mario Bros Wonder [010015100B514000]");
        std::fs::create_dir_all(&parent_with_base_tid).unwrap();
        let pfs0 = b"PFS0\0\0\0\0\0\0\0\0\0\0\0\0";

        // Update file inside a folder named with the Base TID must STILL be classified as Update (not Base!)
        std::fs::write(
            parent_with_base_tid.join("Update [010015100B514800][v65536].nsp"),
            pfs0,
        )
        .unwrap();
        // Switch 2 Edition Update (family ...000 -> known title registered at ...001)
        std::fs::write(
            dir.join("TotK SW2 Edition Update [0400F2C0115B6800][v65536].nsp"),
            pfs0,
        )
        .unwrap();

        let orphans = find_orphan_switch_addons(&[dir.to_string_lossy().into_owned()]);
        assert_eq!(orphans.len(), 2, "got {orphans:?}");
        let sw1 = orphans.iter().find(|o| o.base_title_id == "010015100B514000").unwrap();
        assert_eq!(sw1.kind, "update");
        let sw2 = orphans.iter().find(|o| o.base_title_id == "0400F2C0115B6000").unwrap();
        assert_eq!(sw2.platform, "Switch 2");
        assert!(
            sw2.known_title
                .as_deref()
                .is_some_and(|n| n.contains("Tears of the Kingdom")),
            "Switch 2 Edition (...001) title should resolve: {:?}",
            sw2.known_title
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
