//! What Mango sets up before starting a recomp, for the player: the one dump of its game it was built
//! from, the disc it starts on, the controller, and the program that plays it.
//!
//! SNES recomps take one dump of their game and refuse any other. Mango finds it in the dump
//! folders by the CRC-32 its catalog entry gives, checks it as the project will, and puts it
//! beside the exe under the name the project looks for, named in its `rom.cfg` when it reads
//! one: started past its launcher, the game plays at once. Many of their launchers also give
//! player 1 the keyboard; with a controller plugged in, Mango gives it the controller, in the file
//! each project reads (`Setup`).
//!
//! GameCube recomps read their game from its disc, left where it is: Mango finds it by its code and
//! tells the project where it is (`disc`). Wii U ones build the game, then Mango starts it (`wiiu`), as
//! FaceShip, the Wii's Super Mario Galaxy 2 (`faceship`). Mango gives a manifest to the projects whose
//! releases have none (`manifests`).

use crate::ini_editor::{read_ini_map, write_ini_updates};
use crate::models::{CatalogItem, DiscWanted, GameEntry, MangoConfig, RomWanted};
use crate::updater::{emit_progress, emit_warning, ProgressText};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::AppHandle;

mod disc;
mod dkr;
mod faceship;
mod first;
mod manifests;
mod pads;
mod rom;
mod saves;
mod wiiu;

pub use self::disc::is_sound as is_sound_disc;
use self::first::{player_data, write_first_settings};
use self::pads::give_player_one;
pub use self::rom::is_sound;
use self::rom::{name_rom_in_cfg, place_rom};
pub(crate) use self::rom::crc32;
pub use self::saves::{is_place as is_saves_place, known as known_saves};
pub use self::manifests::{lay_manifest, replaced_by};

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
    /// GameCube projects that have no command for full screen, or put a Nintendo controller's buttons by
    /// their letters: their first settings say otherwise.
    Nookery,
    MeleePc,
    PaperCut,
    /// The Wii U's Wind Waker HD, and New Super Mario Bros. U: built by their own setup, then started by
    /// Mango.
    WindWakerHd,
    Nsmbu,
    /// DKR-R: past its screen with `--rom` and the ROM it played last, which it notes in `last-rom.txt`.
    DkrR,
    /// FaceShip, the Wii's Super Mario Galaxy 2: its release is its setup program alone, which builds the
    /// game; Mango gives it a manifest and starts the game it built.
    FaceShip,
    /// The NES recomps of nesrecomp (mstan), on SDL 2 and recomp-ui: the ROM given as the first argument,
    /// its launcher skipped by `NESRECOMP_NO_LAUNCHER` (any other argument ends it at once), full screen in
    /// `config.ini [Display]` beside its program the first time.
    NesRecomp,
}

impl Setup {
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "snesrecomp" => Self::SnesRecomp,
            "dkc" => Self::Dkc,
            "fzerorecomp" => Self::FZeroRecomp,
            "sdl2" => Self::Sdl2,
            "phasedistorter" => Self::PhaseDistorter,
            "nookery" => Self::Nookery,
            "melee-pc" => Self::MeleePc,
            "paper-cut" => Self::PaperCut,
            "wind-waker-hd" => Self::WindWakerHd,
            "nsmbu" => Self::Nsmbu,
            "dkr-r" => Self::DkrR,
            "faceship" => Self::FaceShip,
            "nesrecomp" => Self::NesRecomp,
            _ => return None,
        })
    }

    /// The variable that skips its launcher, where an argument would not do.
    fn launcher_variable(self) -> Option<&'static str> {
        match self {
            Self::Dkc | Self::FZeroRecomp => Some("SNESRECOMP_NO_LAUNCHER"),
            Self::NesRecomp => Some("NESRECOMP_NO_LAUNCHER"),
            _ => None,
        }
    }

    /// SDL 2 reads a Nintendo controller by the letters on its buttons, the SNES B on the right,
    /// unless told to read them by their place.
    fn needs_places(self) -> bool {
        matches!(self, Self::Dkc | Self::Sdl2 | Self::NesRecomp)
    }

    /// It finds its ROM by the path `rom.cfg` holds, beside its exe.
    fn reads_rom_cfg(self) -> bool {
        matches!(self, Self::Dkc | Self::FZeroRecomp)
    }

    /// Past its launcher, it is told of its ROM as its first argument too.
    fn takes_rom_argument(self) -> bool {
        self == Self::NesRecomp
    }

    /// It ends at once on any argument but its ROM: neither the catalog's nor its manifest's are given.
    pub fn takes_only_its_rom(self) -> bool {
        self == Self::NesRecomp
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

/// Where Phase Distorter keeps the EarthBound it imported.
fn earthbound_pack() -> Option<PathBuf> {
    player_data().map(|data| data.join("ebsrc").join("EarthBoundCpp").join("earthbound.ebpak"))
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

/// How a ROM beside its program is told of, which opens it with `fopen` in its own folder: by its path, or
/// by its name alone when the path has letters the system's old code page may not hold (an accented
/// account's name), or when Wine runs it.
fn as_told(rom: &Path, file: &str) -> String {
    let path = rom.to_string_lossy();
    match path.is_ascii() && cfg!(windows) {
        true => path.into_owned(),
        false => file.to_string(),
    }
}

/// The text of a project's settings file, empty when there is none yet. Nothing for one that cannot be
/// read: written again, it would lose what the player chose.
fn settings_text(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then(String::new),
    }
}

/// What a launch takes from the setup.
#[derive(Debug)]
pub struct Prepared {
    /// False when its ROM or its disc is wanted and missing: the project's own screen then asks for it.
    pub ready: bool,
    /// The game's environment, every time.
    pub env: Vec<(String, String)>,
    /// More of it, when the game starts past its launcher.
    pub direct_env: Vec<(String, String)>,
    /// Its ROM, for a program that is told of it then.
    pub rom_arg: Option<String>,
    /// What starts it on its disc or on the game it built, the program that plays it when it is not the
    /// project's own, and where that one runs when it is not beside it.
    pub direct_args: Vec<String>,
    pub direct_program: Option<PathBuf>,
    pub direct_folder: Option<PathBuf>,
    /// The disc it starts on, which the library remembers.
    pub disc: Option<PathBuf>,
    /// What opens the project's own screen, when its program would otherwise start the game at once.
    pub screen_args: Vec<String>,
    /// Its program takes no argument but its ROM, past its launcher.
    pub only_its_rom: bool,
}

impl Prepared {
    pub fn nothing() -> Self {
        Prepared {
            ready: true,
            env: Vec::new(),
            direct_env: Vec::new(),
            rom_arg: None,
            direct_args: Vec::new(),
            direct_program: None,
            direct_folder: None,
            disc: None,
            screen_args: Vec::new(),
            only_its_rom: false,
        }
    }
}

/// What the project starts with in its own settings, the very first time. Before the global graphics are
/// written there: their file passed for the player's, and the rest was left out.
pub fn settle_first(game: &GameEntry, item: &CatalogItem, graphics: &crate::models::GlobalGraphicsConfig) {
    let setup = item.setup.as_deref().and_then(Setup::named);
    let dir = Path::new(&game.exe_path).parent().filter(|dir| dir.is_dir());
    if let (Some(setup), Some(dir)) = (setup, dir) {
        write_first_settings(setup, dir, crate::graphics::full_screen_for(game, graphics));
    }
}

/// Sets up `game`, a project of `item`, before it starts: its controller, then its ROM or its disc,
/// which only a game started `direct`, past the project's own screen, is told of.
pub async fn prepare(app: &AppHandle, game: &GameEntry, item: &CatalogItem, config: &MangoConfig, direct: bool) -> Prepared {
    let mut prepared = Prepared::nothing();
    let Some(dir) = Path::new(&game.exe_path).parent().filter(|d| d.is_dir()).map(Path::to_path_buf) else {
        return prepared;
    };
    let setup = item.setup.as_deref().and_then(Setup::named);
    let full_screen = crate::graphics::full_screen_for(game, &config.global_graphics);
    prepared.only_its_rom = setup.is_some_and(Setup::takes_only_its_rom);
    if let Some(setup) = setup {
        give_player_one(setup, &dir).await;
        if setup.needs_places() {
            prepared.env.push(("SDL_GAMECONTROLLER_USE_BUTTON_LABELS".into(), "0".into()));
        }
        if let Some(variable) = setup.launcher_variable() {
            prepared.direct_env.push((variable.into(), "1".into()));
        }
        prepared.direct_env.extend(wiiu::environment(setup));
        if matches!(setup, Setup::WindWakerHd | Setup::Nsmbu) {
            prepared.screen_args.push("--setup".into());
        }
        if let Some(rom) = (setup == Setup::DkrR).then(dkr::last_rom).flatten() {
            prepared.direct_args = vec!["--rom".into(), rom];
        }
    }
    if let Some((setup, built)) = setup.and_then(|setup| Some((setup, wiiu::built_game(setup, Path::new(&game.install_dir))?))) {
        let language = match config.global_graphics.game_language.as_str() {
            "game" => &config.language,
            chosen => chosen,
        };
        wiiu::write_first_choices(setup, Path::new(&game.install_dir), full_screen == Some(true), language);
        prepared.direct_args = built.args;
        prepared.direct_env.extend(built.env);
        prepared.direct_program = Some(built.program);
        prepared.direct_folder = Some(built.folder);
    }
    if let Some(wanted) = item.disc.as_ref().filter(|_| direct) {
        match disc::look_for(app, game, wanted, &config.dump_dirs).await {
            Some(discs) => {
                let (args, env) = disc::told(wanted, &discs, full_screen);
                prepared.direct_args = args;
                let program = wanted.programs.get(&discs.code).map(|name| dir.join(crate::system::program_name(name)));
                prepared.direct_program = program.filter(|path| crate::system::is_program(path));
                prepared.direct_env.extend(env);
                prepared.disc = Some(discs.first);
            }
            None => prepared.ready = false,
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
            prepared.rom_arg = Some(rom.to_string_lossy().into_owned());
        }
        if setup.is_some_and(Setup::takes_rom_argument) {
            prepared.rom_arg = Some(as_told(&rom, &wanted.file));
        }
        if setup.is_some_and(Setup::reads_rom_cfg) {
            name_rom_in_cfg(&dir, &as_told(&rom, &wanted.file));
        }
        if setup == Some(Setup::PhaseDistorter) && earthbound_pack().is_some_and(|pack| !pack.is_file()) {
            import_rom(Path::new(&game.exe_path), &rom).await;
        }
    }
    prepared
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setups_and_programs_are_mangos_own() {
        for name in ["snesrecomp", "dkc", "fzerorecomp", "sdl2", "phasedistorter", "nookery", "melee-pc", "paper-cut", "wind-waker-hd", "nsmbu", "dkr-r", "faceship", "nesrecomp"] {
            assert!(Setup::named(name).is_some(), "{name}");
        }
        assert!(Setup::named("SNESRECOMP").is_none());
        assert!(Setup::named("anything").is_none());
        assert!(Setup::Dkc.launcher_variable() == Some("SNESRECOMP_NO_LAUNCHER") && Setup::Dkc.needs_places() && Setup::Dkc.reads_rom_cfg());
        assert!(Setup::FZeroRecomp.launcher_variable().is_some() && !Setup::FZeroRecomp.needs_places());
        assert!(Setup::SnesRecomp.launcher_variable().is_none() && !Setup::SnesRecomp.reads_rom_cfg());
        assert!(Setup::Sdl2.needs_places() && Setup::Sdl2.launcher_variable().is_none());
        // An NES recomp ends at once on an argument it does not know: its launcher is skipped by its variable
        let nes = Setup::NesRecomp;
        assert!(nes.launcher_variable() == Some("NESRECOMP_NO_LAUNCHER") && nes.needs_places() && nes.takes_rom_argument());
        assert!(nes.takes_only_its_rom() && !nes.reads_rom_cfg(), "it reads no rom.cfg, only its argument");
        for good in ["DKC2RecompSDL.exe", "Phase Distorter.exe", "zamn.exe", "TOPGEAR.EXE"] {
            assert!(is_plain_exe_name(good), "{good}");
        }
        for bad in ["../zamn.exe", "C:\\zamn.exe", "sub/zamn.exe", "zamn.bat", ".exe", "zamn", "zamn.exe.txt"] {
            assert!(!is_plain_exe_name(bad), "{bad}");
        }
        // R-3: a ROM in a folder with accents is told by its name alone, which its program
        // opens in its own folder
        let file = "Monster Party (USA).nes";
        assert_eq!(as_told(&Path::new("C:/Users/Jérôme/Jeux/Monster Party").join(file), file), file);
        let plain = Path::new("C:/Games/Monster Party").join(file);
        let expected = if cfg!(windows) { plain.to_string_lossy().into_owned() } else { file.to_string() };
        assert_eq!(as_told(&plain, file), expected);
    }
}
