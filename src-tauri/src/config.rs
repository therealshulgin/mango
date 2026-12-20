use crate::models::{AdapterKind, EmulatorSettingsConfig, GameEntry, GlobalGraphicsConfig, MangoConfig};
use crate::own_files::{self, Codes};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The folder of the program the player starts: `Mango.exe`, or Mango's AppImage.
fn own_folder() -> Option<PathBuf> {
    crate::system::own_file().and_then(|file| file.parent().map(Path::to_path_buf))
}

/// Returns `true` when Mango runs in portable mode (`portable.txt` next to its program).
pub fn is_portable_mode() -> bool {
    own_folder().is_some_and(|dir| dir.join("portable.txt").is_file())
}

pub fn app_data_dir() -> PathBuf {
    // The tests keep away from the player's own data
    if cfg!(test) {
        let dir = std::env::temp_dir().join("mango-tests");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    if let Some(dir) = own_folder().filter(|_| is_portable_mode()) {
        let portable_data = dir.join("data");
        let _ = fs::create_dir_all(&portable_data);
        return portable_data;
    }
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Mango");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn artwork_dir() -> PathBuf {
    let dir = app_data_dir().join("artwork");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn icons_dir() -> PathBuf {
    let dir = app_data_dir().join("icons");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Light copies of the covers shown on the tiles (see `artwork::thumbs`).
pub fn thumbs_dir() -> PathBuf {
    let dir = app_data_dir().join("thumbs");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Where Mango keeps the emulators it installs, one folder per engine.
pub fn engines_dir() -> PathBuf {
    app_data_dir().join("engines")
}

/// What each game said the last time it was started, one file a game.
#[cfg(not(windows))]
pub fn game_logs_dir() -> PathBuf {
    let dir = app_data_dir().join("logs");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn runtimes_dir() -> PathBuf {
    let dir = app_data_dir().join("runtimes");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn dlss5_dir() -> PathBuf {
    let dir = app_data_dir().join("dlss5");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn backups_dir() -> PathBuf {
    let dir = app_data_dir().join("backups");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// The copy kept of Mango's published catalog.
pub fn catalog_cache_path() -> PathBuf {
    app_data_dir().join("catalog-cache.json")
}

/// The copy kept of the catalog the player added to it.
pub fn added_catalog_cache_path() -> PathBuf {
    app_data_dir().join("catalog-added-cache.json")
}

pub fn catalog_status_path() -> PathBuf {
    app_data_dir().join("catalog-status.json")
}

fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

fn library_path() -> PathBuf {
    app_data_dir().join("library.json")
}

/// Local play session history (100% local, used by the Activity Log period filter & charts).
pub fn sessions_path() -> PathBuf {
    app_data_dir().join("sessions.json")
}

/// Where new recomps go until the player chooses a folder.
pub fn default_install_dir() -> PathBuf {
    let no_home = if cfg!(windows) { r"C:\" } else { "/" };
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(no_home)).join("Games").join("Mango")
}

/// The interface language of a first launch, after the display language of Windows.
#[cfg(windows)]
fn system_language() -> &'static str {
    // SAFETY: takes nothing, reads a setting of the session
    language_for(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

/// The interface language of a first launch, after the player's locale: the first of these that
/// is set decides, as for any program.
#[cfg(not(windows))]
fn system_language() -> &'static str {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    language_of_locale(&["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set).unwrap_or_default())
}

/// French for a French locale (`fr_FR.UTF-8`, `fr_CA`), English for any other.
#[cfg(not(windows))]
fn language_of_locale(locale: &str) -> &'static str {
    let language = locale.split(['_', '.', '@']).next().unwrap_or("");
    if language.eq_ignore_ascii_case("fr") {
        "fr"
    } else {
        "en"
    }
}

/// French for a French Windows (a `LANGID`: its low 10 bits are the language, the others the
/// country), English for any other.
#[cfg(windows)]
fn language_for(langid: u16) -> &'static str {
    const LANG_FRENCH: u16 = 0x0c;
    if langid & 0x3ff == LANG_FRENCH {
        "fr"
    } else {
        "en"
    }
}

/// Public-ready default config with zero hardcoded user drive letters.
/// Auto-detects RecompLauncher's existing library folder if present on the machine.
pub fn default_config() -> MangoConfig {
    let mut scan_dirs = Vec::new();

    // Auto-seed RecompLauncher's standard folder if the user already has recomps installed there
    if let Some(local) = dirs::data_local_dir() {
        for rel in ["games", "ports"] {
            let candidate = local.join("RecompLauncher").join(rel);
            if candidate.is_dir() {
                scan_dirs.push(candidate.to_string_lossy().to_string());
            }
        }
    }

    MangoConfig {
        scan_dirs,
        default_install_dir: default_install_dir().to_string_lossy().to_string(),
        theme: "dark".to_string(),
        sounds_enabled: true,
        controller_layout: "auto".to_string(),
        controller_glyphs: "auto".to_string(),
        steamgriddb_api_key: String::new(),
        minimize_on_launch: false,
        view_mode: "carousel".to_string(),
        library_sort: "default".to_string(),
        language: system_language().to_string(),
        global_graphics: GlobalGraphicsConfig::starting(),
        emulator_settings: EmulatorSettingsConfig::default(),
        dump_dirs: Vec::new(),
        recomp_consoles: None,
        emulated_consoles: Vec::new(),
        n64_emulation: false,
        catalog_url: String::new(),
        show_unprepared: true,
        direct_play: true,
        setup_done: false,
        mango_auto_update: true,
        use_proton: true,
        proton_path: None,
        collections: Vec::new(),
        save_sync_dir: None,
        save_sync_auto: false,
        custom_graphics_presets: Vec::new(),
        offline_mode: false,
        linux_game_options: std::collections::HashMap::new(),
        settled: Vec::new(),
        later: serde_json::Map::new(),
    }
}

/// The files that name the player's own folders and dumps.
#[cfg_attr(windows, allow(dead_code))]
fn is_private(path: &Path) -> bool {
    const LISTS: [&str; 4] = ["archives.json", "rom-index.json", "nes-rom-index.json", "preparations.json"];
    let in_data = path.parent() == Some(app_data_dir().as_path());
    path == config_path()
        || path == library_path()
        || path == sessions_path()
        || path.parent() == Some(&app_data_dir().join("last-good"))
        || in_data && path.file_name().is_some_and(|name| LISTS.iter().any(|list| name == *list))
}

/// Writes `bytes` to `path` through a unique temporary file in the same directory, flushed to
/// disk and then renamed over the target, so a crash never leaves a truncated file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("PATH_INVALID|{}", path.display()))?;
    // Read by the game or an antivirus at that moment, or not to be written there
    let failed = |e: std::io::Error| {
        let code = if matches!(e.raw_os_error(), Some(32 | 33)) && cfg!(windows) { "FILE_IN_USE" } else { "FILE_WRITE_FAILED" };
        format!("{code}|{}|{}", path.display(), e)
    };
    fs::create_dir_all(parent).map_err(failed)?;
    let fname = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let tmp = parent.join(format!(".{}.tmp-{}", fname, uuid::Uuid::new_v4()));

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Settings, library, session history, and the lists of the player's own dumps and their folders, are
    // private to the player's account on Unix (RN-09)
    #[cfg(not(windows))]
    if is_private(path) {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    let write_result = (|| -> std::io::Result<()> {
        let mut f = options.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(failed(e));
    }

    // Antivirus or indexer handles can briefly block the replace on Windows; retry a few times.
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(40 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.map_or_else(|| format!("PATH_INVALID|{}", path.display()), failed))
}

/// What is asked when one of these files stays out of reach, before there is a window to say it in.
pub fn out_of_reach(error: &str) -> String {
    let mut parts = error.splitn(3, '|').skip(1);
    let (path, detail) = (parts.next().unwrap_or(error), parts.next().unwrap_or_default());
    match system_language() {
        "fr" => format!(
            "Mango n'arrive pas à lire ce fichier :\n{path}\n\n{detail}\n\nUn autre programme le tient peut-être (sauvegarde, antivirus, synchronisation). Sans lui, Mango ne s'ouvre pas, pour ne rien perdre.\n\nRéessayer ?"
        ),
        _ => format!(
            "Mango cannot read this file:\n{path}\n\n{detail}\n\nAnother program may hold it (a backup, an antivirus, a sync). Mango does not open without it, so that nothing is lost.\n\nTry again?"
        ),
    }
}

/// The settings as they were left, or those of a new player. An error when the file is there and stays out
/// of reach: Mango does not start without it, for nothing to take its place.
pub fn load_config() -> Result<MangoConfig, String> {
    const CODES: Codes = Codes { part: "SETTINGS_PART_LOST", copy: "SETTINGS_FROM_COPY", lost: "SETTINGS_LOST" };
    let first = default_config();
    let base = serde_json::to_value(&first).unwrap_or_default();
    let read = own_files::load(&config_path(), &CODES, |values| own_files::mend::<MangoConfig>(values, &base))?;
    let (mut cfg, whole) = read.unwrap_or((first, false));
    for done in settled_before() {
        if !cfg.settled.contains(&done) {
            cfg.settled.push(done);
        }
    }
    if !whole {
        if let Err(e) = save_config(&cfg) {
            eprintln!("[mango] settings not written: {e}");
        }
    }
    Ok(cfg)
}

pub fn save_config(cfg: &MangoConfig) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    write_atomic(&config_path(), json.as_bytes())?;
    if settled_before() != cfg.settled {
        if let Ok(json) = serde_json::to_vec(&cfg.settled) {
            let _ = write_atomic(&settled_path(), &json);
        }
    }
    Ok(())
}

/// What Mango settled once, in a file of its own too: an earlier Mango the player goes back to for a while drops it from
/// the settings, and their choice since would be settled again (I-14).
fn settled_path() -> PathBuf {
    app_data_dir().join("settled.json")
}

fn settled_before() -> Vec<String> {
    fs::read(settled_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Every console Mango knows, as the catalog and the library name them.
pub const CONSOLES: [&str; 8] = ["Switch", "Switch 2", "Wii U", "Wii", "GameCube", "N64", "SNES", "NES"];
/// The consoles a first launch shows. The others are turned on in the settings.
pub const FIRST_CONSOLES: [&str; 2] = ["Switch", "Switch 2"];

/// Lichii translating a game's shaders before its start came with Mango 0.8.2, "always" by default.
/// Mango 0.8.1 had it off and saved it so, before anyone chose: once, it is turned on (B-4 of the fourth
/// review, on the player's word). A player who turns it off since keeps it off. True when the settings
/// changed, to be saved.
pub fn settle_lichii_precache(cfg: &mut MangoConfig) -> bool {
    const SETTLED: &str = "lichii-precache";
    if cfg.settled.iter().any(|done| done == SETTLED) {
        return false;
    }
    cfg.settled.push(SETTLED.into());
    precache_from_081(&mut cfg.emulator_settings);
    true
}

/// The same for settings that come from a Mango before 0.8.2: a profile it exported (I-14).
pub fn precache_from_081(settings: &mut crate::models::EmulatorSettingsConfig) {
    if settings.lichii.precache_shaders == "off" {
        settings.lichii.precache_shaders = "always".into();
    }
}

/// Settings older than the choice of consoles keep what they showed: the Switches, each console
/// whose games the library holds, and the N64, recomps and emulation, if its emulation was on. A
/// first launch gets the Switches only. True when something was settled, to be saved.
pub fn settle_consoles(cfg: &mut MangoConfig, library: &[GameEntry]) -> bool {
    if cfg.recomp_consoles.is_some() {
        return false;
    }
    let mut recomps: Vec<String> = FIRST_CONSOLES.iter().map(|c| c.to_string()).collect();
    let held = library.iter().map(|g| g.platform.as_str());
    for platform in held.chain(cfg.n64_emulation.then_some("N64")) {
        if CONSOLES.contains(&platform) && !recomps.iter().any(|c| c == platform) {
            recomps.push(platform.to_string());
        }
    }
    if cfg.n64_emulation && !cfg.emulates("N64") {
        cfg.emulated_consoles.push("N64".into());
    }
    cfg.recomp_consoles = Some(recomps);
    true
}

/// The NES came with Mango 0.8.2, off until it is turned on. Its recomps passed for another console's before, and
/// showed as such: those of the library stay in sight, once, the player's choice from then on (N-4). True when the
/// settings changed, to be saved.
pub fn settle_nes_recomps(cfg: &mut MangoConfig, library: &[GameEntry]) -> bool {
    const SETTLED: &str = "nes-recomps";
    if cfg.settled.iter().any(|done| done == SETTLED) {
        return false;
    }
    cfg.settled.push(SETTLED.into());
    let Some(shown) = cfg.recomp_consoles.as_mut().filter(|shown| !shown.iter().any(|c| c == "NES")) else {
        return true;
    };
    let is_nes = |game: &GameEntry| {
        let folder = Path::new(&game.install_dir).file_name().unwrap_or_default().to_string_lossy().into_owned();
        crate::scanner::infer_accent_and_platform_from_names(game.repo.as_deref(), &[&game.name, &folder]).1 == "NES"
    };
    let in_sight = |game: &&GameEntry| !crate::emulation::library::is_emulated(game) && shown.contains(&game.platform);
    if library.iter().filter(in_sight).any(is_nes) {
        shown.push("NES".into());
    }
    true
}

/// The ids games had before, each with the one it has now. One another game has since is that game's.
pub fn former_ids(library: &[GameEntry]) -> Vec<(String, String)> {
    let now: std::collections::HashSet<&str> = library.iter().map(|g| g.id.as_str()).collect();
    let before = |game: &GameEntry| {
        let gone = game.former_ids.iter().filter(|id| !now.contains(id.as_str()));
        gone.map(|id| (id.clone(), game.id.clone())).collect::<Vec<_>>()
    };
    library.iter().flat_map(before).collect()
}

/// The player's groups, and the settings they chose for one game, know the games by the ids they have now: a
/// folder renamed took its game out of them (FIC-08). True when something changed, to be saved.
pub fn follow_games(cfg: &mut MangoConfig, former: &[(String, String)]) -> bool {
    let mut changed = false;
    for (from, to) in former {
        for group in &mut cfg.collections {
            let Some(at) = group.game_ids.iter().position(|id| id == from) else {
                continue;
            };
            changed = true;
            if group.game_ids.contains(to) {
                group.game_ids.remove(at);
            } else {
                group.game_ids[at] = to.clone();
            }
        }
        if let Some(options) = cfg.linux_game_options.remove(from) {
            cfg.linux_game_options.entry(to.clone()).or_insert(options);
            changed = true;
        }
    }
    changed
}

/// A game Mango knows nothing of: one read in part takes from it what is missing.
fn blank_game() -> Value {
    serde_json::json!({
        "id": "", "name": "", "platform": FIRST_CONSOLES[1], "adapter": "recomp_manifest",
        "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [], "launch_env": {},
        "accent_color": "#FF6B4A", "playtime_seconds": 0, "settings_schema": [], "prepare_args": [],
        "manual": false, "hidden": false
    })
}

/// A game read in part, once it can be told from the others.
fn known_again(mut game: GameEntry) -> Option<GameEntry> {
    if game.id.is_empty() || game.install_dir.is_empty() {
        return None;
    }
    if game.rom.is_some() {
        game.adapter = AdapterKind::Emulated;
    }
    if game.data_dir.is_empty() {
        game.data_dir = game.install_dir.clone();
    }
    if game.name.is_empty() {
        game.name = Path::new(&game.install_dir).file_name().unwrap_or_default().to_string_lossy().into_owned();
    }
    Some(game)
}

fn read_games(values: Value) -> Option<(Vec<GameEntry>, bool)> {
    let Value::Array(values) = values else {
        return None;
    };
    let blank = blank_game();
    let mut whole = true;
    let games = values.into_iter().filter_map(|value| match own_files::mend::<GameEntry>(value, &blank) {
        Some((game, true)) => Some(game),
        partly => {
            whole = false;
            known_again(partly?.0)
        }
    });
    let games = games.collect();
    Some((games, whole))
}

/// The library as it was left. An error when the file is there and stays out of reach.
pub fn load_library() -> Result<Vec<GameEntry>, String> {
    const CODES: Codes = Codes { part: "LIBRARY_PART_LOST", copy: "LIBRARY_FROM_COPY", lost: "LIBRARY_LOST" };
    let Some((games, whole)) = own_files::load(&library_path(), &CODES, read_games)? else {
        return Ok(Vec::new());
    };
    if !whole {
        if let Err(e) = save_library(&games) {
            eprintln!("[mango] library not written: {e}");
        }
    }
    Ok(games)
}

/// The folders of the library's games, for a Mango started beside the one that is open: it only reads.
pub fn library_folders() -> Vec<PathBuf> {
    let text = own_files::read(&library_path()).ok().flatten().unwrap_or_default();
    let games: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let folders = games.iter().flat_map(|game| ["install_dir", "data_dir"].map(|of| game[of].as_str()));
    folders.flatten().filter(|dir| !dir.trim().is_empty()).map(PathBuf::from).collect()
}

pub fn save_library(games: &[GameEntry]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(games).map_err(|e| e.to_string())?;
    write_atomic(&library_path(), json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_keep_the_consoles_they_showed() {
        use crate::emulation::{library::entry_for, rom::RomHeader};
        use crate::models::AdapterKind;
        let header = RomHeader { internal_name: "GAME".into(), crc1: 1, crc2: 2, game_code: "NGMP".into() };
        let emulated = entry_for(Path::new(r"D:\ROMS\Game (Europe).z64"), &header, "");
        let mut recomp = emulated.clone();
        recomp.adapter = AdapterKind::RecompManifest;
        recomp.rom = None;
        let switches_and = |more: &[&str]| -> Option<Vec<String>> {
            Some(FIRST_CONSOLES.iter().chain(more).map(|c| c.to_string()).collect())
        };

        // N64 recomps in the library: the N64 stays
        let mut cfg: MangoConfig = serde_json::from_str(r#"{ "scan_dirs": [] }"#).unwrap();
        assert!(settle_consoles(&mut cfg, &[recomp.clone()]));
        assert_eq!(cfg.recomp_consoles, switches_and(&["N64"]));
        assert!(cfg.emulated_consoles.is_empty());
        // N64 emulation on, before any recomp: its recomps and its emulation stay
        let mut cfg: MangoConfig = serde_json::from_str(r#"{ "n64_emulation": true }"#).unwrap();
        assert!(settle_consoles(&mut cfg, &[]));
        assert_eq!(cfg.recomp_consoles, switches_and(&["N64"]));
        assert_eq!(cfg.emulated_consoles, ["N64"]);
        assert!(!serde_json::to_string(&cfg).unwrap().contains("n64_emulation"), "read once");
        // Settled once: the player's choice stays
        cfg.recomp_consoles = Some(vec!["Switch 2".into()]);
        assert!(!settle_consoles(&mut cfg, &[recomp, emulated]));
        assert_eq!(cfg.recomp_consoles, Some(vec!["Switch 2".to_string()]));
        // A first launch: the Switches only
        let mut cfg = default_config();
        assert!(settle_consoles(&mut cfg, &[]));
        assert_eq!(cfg.recomp_consoles, switches_and(&[]));
        assert!(cfg.emulated_consoles.is_empty());
    }

    /// N-4: an NES recomp Mango 0.8.1 showed as another console's stays in sight; once only, and nothing more.
    #[test]
    fn the_nes_recomps_of_an_older_library_stay_in_sight() {
        use crate::emulation::{library::entry_for, rom::RomHeader};
        use crate::models::AdapterKind;
        let header = RomHeader { internal_name: "GAME".into(), crc1: 1, crc2: 2, game_code: "NGMP".into() };
        let recomp = |name: &str| GameEntry {
            adapter: AdapterKind::RecompManifest,
            rom: None,
            name: name.into(),
            platform: "Switch 2".into(),
            install_dir: format!(r"D:\Games\{name}"),
            ..entry_for(Path::new(r"D:\ROMS\Game.z64"), &header, "")
        };
        let settings = |consoles: &str| -> MangoConfig { serde_json::from_str(&format!(r#"{{ "recomp_consoles": {consoles} }}"#)).unwrap() };
        let with = |consoles: &str, library: &[GameEntry]| {
            let mut cfg = settings(consoles);
            assert!(settle_nes_recomps(&mut cfg, library) && !settle_nes_recomps(&mut cfg, library));
            assert!(cfg.emulated_consoles.is_empty());
            cfg.recomp_consoles.unwrap().contains(&"NES".to_string())
        };
        let (metroid, odyssey) = (recomp("MetroidNESRecomp"), recomp("Super Mario Odyssey"));
        assert!(with(r#"["Switch", "Switch 2"]"#, &[odyssey.clone(), metroid.clone()]));
        assert!(!with(r#"["Switch", "Switch 2"]"#, &[odyssey]));
        assert!(!with(r#"["Switch", "Switch 2"]"#, &[]), "a first launch");
        assert!(!with(r#"["N64"]"#, &[metroid]), "hidden already");
    }

    /// B-4: the precompilation Mango 0.8.1 saved off, before anyone chose, is turned
    /// on once; turned off since, it stays off.
    #[test]
    fn lichii_precompiles_once_the_settings_of_081_are_read() {
        let saved_by_081 = r#"{ "scan_dirs": [], "emulator_settings": { "lichii": { "precache_shaders": "off" } } }"#;
        let mut cfg: MangoConfig = serde_json::from_str(saved_by_081).unwrap();
        assert_eq!(cfg.emulator_settings.lichii.precache_shaders, "off");
        assert!(settle_lichii_precache(&mut cfg));
        assert_eq!(cfg.emulator_settings.lichii.precache_shaders, "always");
        // Read again after it was saved, the player having turned it off since
        let mut cfg: MangoConfig = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        cfg.emulator_settings.lichii.precache_shaders = "off".into();
        assert!(!settle_lichii_precache(&mut cfg));
        assert_eq!(cfg.emulator_settings.lichii.precache_shaders, "off");
        // Settings older than the option have it on already
        let mut older: MangoConfig = serde_json::from_str(r#"{ "scan_dirs": [] }"#).unwrap();
        assert!(settle_lichii_precache(&mut older));
        assert_eq!(older.emulator_settings.lichii.precache_shaders, "always");
    }

    #[test]
    fn only_a_first_launch_goes_through_the_setup_screens() {
        assert!(!default_config().setup_done);
        // Settings saved before the setup screens existed, whatever else they lack
        let old = r#"{ "scan_dirs": ["D:\\Games"], "theme": "light" }"#;
        let cfg: MangoConfig = serde_json::from_str(old).unwrap();
        assert!(cfg.setup_done);
        assert_eq!(cfg.language, "fr", "the language they were shown in");
        // Closed halfway: the screens come back
        let halfway = serde_json::to_string(&default_config()).unwrap();
        assert!(!serde_json::from_str::<MangoConfig>(&halfway).unwrap().setup_done);
    }

    #[test]
    fn games_fill_the_screen_from_the_start() {
        // A first launch, and settings saved before Mango had graphics settings: borderless full screen
        assert_eq!(default_config().global_graphics.display_mode, "borderless");
        let old: MangoConfig = serde_json::from_str(r#"{ "scan_dirs": [] }"#).unwrap();
        assert_eq!(old.global_graphics.display_mode, "borderless");
        // A choice saved stays, "game" included; the rest is left to each game
        let chosen: MangoConfig = serde_json::from_str(r#"{ "global_graphics": { "display_mode": "game" } }"#).unwrap();
        assert_eq!(chosen.global_graphics.display_mode, "game");
        assert_eq!(GlobalGraphicsConfig::starting().resolution, "game");
        assert_eq!(GlobalGraphicsConfig::default().display_mode, "game", "the neutral one the emulators' tests use");
    }

    #[cfg(windows)]
    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-settings-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn a_settings_file_another_program_holds_is_waited_for_and_never_taken_for_missing() {
        use std::os::windows::fs::OpenOptionsExt;
        let hold = |p: &Path| fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap();
        let dir = folder();
        let path = dir.join("library.json");
        fs::write(&path, "[1]").unwrap();

        // For a moment: it was taken for a missing file, and replaced at the next save
        let file = hold(&path);
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(file);
        });
        assert_eq!(own_files::read(&path).unwrap().as_deref(), Some("[1]"));
        release.join().unwrap();

        // For longer: Mango started without the library, and wrote another over it once it was free (FIC-03)
        let file = hold(&path);
        assert!(own_files::read(&path).unwrap_err().starts_with("FILE_IN_USE|"));
        drop(file);
        assert_eq!(own_files::read(&path).unwrap().as_deref(), Some("[1]"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_setting_that_cannot_be_read_does_not_cost_the_others() {
        // Any one of them put every setting back to its first value, and the setup screens before the player
        let base = serde_json::to_value(default_config()).unwrap();
        let read = |text: &str| own_files::mend::<MangoConfig>(serde_json::from_str(text).unwrap(), &base).unwrap();
        let (cfg, whole) = read(
            r##"{ "scan_dirs": ["D:\\Games"], "default_install_dir": null, "theme": "light", "setup_done": true, "steamgriddb_api_key": "key",
                "global_graphics": { "display_mode": "windowed", "fps_limit": 60 }, "emulator_settings": { "eden": { "resolution": false } },
                "collections": [{ "id": "col-zelda", "name": "Zelda", "color": "#FFFFFF", "game_ids": ["a"] }, { "id": 3 }],
                "linux_game_options": { "a": { "mangohud": true }, "b": 4 } }"##,
        );
        assert!(!whole);
        assert_eq!((cfg.scan_dirs.len(), cfg.theme.as_str(), cfg.setup_done), (1, "light", true));
        assert_eq!(cfg.steamgriddb_api_key, "key");
        assert_eq!(cfg.default_install_dir, default_config().default_install_dir);
        assert_eq!((cfg.global_graphics.display_mode.as_str(), cfg.global_graphics.fps_limit.as_str()), ("windowed", "game"));
        assert_eq!(cfg.collections.len(), 1);
        assert_eq!(cfg.linux_game_options.len(), 1);
        // Older settings, which say nothing of the setup screens, are set up whatever else is wrong in them
        assert!(read(r#"{ "theme": 3 }"#).0.setup_done);
    }

    #[test]
    fn a_game_whose_folder_is_renamed_stays_in_its_groups() {
        let game = |id: &str, former: &[&str]| {
            let mut game: GameEntry = serde_json::from_value(blank_game()).unwrap();
            (game.id, game.former_ids) = (id.into(), former.iter().map(|id| id.to_string()).collect());
            game
        };
        // Renamed twice; and another game came in the first folder since
        let former = former_ids(&[game("now", &["first", "second"]), game("first", &[]), game("alone", &[])]);
        assert_eq!(former, [("second".to_string(), "now".to_string())]);

        let mut cfg: MangoConfig = serde_json::from_str(
            r##"{ "collections": [{ "id": "a", "name": "A", "color": "#FFFFFF", "game_ids": ["alone", "second"] },
                { "id": "b", "name": "B", "color": "#FFFFFF", "game_ids": ["second", "now"] }, { "id": "c", "name": "C", "color": "#FFFFFF", "game_ids": ["first"] }],
                "linux_game_options": { "second": { "mangohud": true } } }"##,
        )
        .unwrap();
        assert!(follow_games(&mut cfg, &former));
        let games: Vec<Vec<String>> = cfg.collections.iter().map(|group| group.game_ids.clone()).collect();
        assert_eq!(games, [vec!["alone", "now"], vec!["now"], vec!["first"]]);
        assert!(cfg.linux_game_options["now"].mangohud && !cfg.linux_game_options.contains_key("second"));
        assert!(!follow_games(&mut cfg, &former));
    }

    #[test]
    fn what_a_later_mango_adds_to_the_settings_survives_this_one() {
        // FIC-14: a player who goes back to an older Mango for a while lost it at the first save
        let text = r#"{ "theme": "light", "cloud": { "address": "https://example.com" }, "recomp_consoles": ["Switch", "3DS"] }"#;
        let cfg: MangoConfig = serde_json::from_str(text).unwrap();
        let saved = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved["cloud"]["address"], "https://example.com");
        assert_eq!(saved["recomp_consoles"][1], "3DS");
    }

    #[test]
    fn one_game_read_in_part_keeps_its_play_time() {
        // FIC-02: a single value that is none, or a kind of game of a later Mango, took the game out of the library
        let folder = crate::system::test_kit::native(r"C:\Games\Odyssey");
        let game = |id: &str, name: Value, favorite: Value, adapter: &str| {
            serde_json::json!({
                "id": id, "name": name, "platform": "Switch", "adapter": adapter, "install_dir": folder, "data_dir": folder,
                "exe_path": "game.exe", "launch_args": ["--fast"], "launch_env": {}, "accent_color": "#123456",
                "playtime_seconds": 7200, "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false, "favorite": favorite
            })
        };
        let values = serde_json::json!([
            game("a", "Odyssey".into(), true.into(), "odyssey_recomp"),
            game("b", "Odyssey".into(), Value::Null, "odyssey_recomp"),
            game("c", "Odyssey".into(), true.into(), "a_later_recomp"),
            game("d", Value::Null, true.into(), "manual"),
            { "name": "No one knows which" },
            null
        ]);
        let (games, whole) = read_games(values).unwrap();
        assert!(!whole);
        assert_eq!(games.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
        assert!(games.iter().all(|g| g.playtime_seconds == 7200 && g.launch_args == ["--fast"] && g.accent_color == "#123456"));
        assert_eq!(games.iter().map(|g| g.favorite).collect::<Vec<_>>(), [true, false, true, true]);
        assert_eq!(games[2].adapter, AdapterKind::RecompManifest, "found again by the next scan for what it is");
        assert_eq!(games[3].name, "Odyssey", "its folder's name, for want of its own");
        assert!(read_games(serde_json::json!({})).is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn a_first_launch_speaks_the_language_of_the_session() {
        for locale in ["fr_FR.UTF-8", "fr_CA", "fr"] {
            assert_eq!(language_of_locale(locale), "fr", "{locale}");
        }
        for locale in ["en_US.UTF-8", "de_DE@euro", "C.UTF-8", "fro", ""] {
            assert_eq!(language_of_locale(locale), "en", "{locale}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_first_launch_speaks_the_language_of_windows() {
        // France, Belgium, Canada
        for langid in [0x040c, 0x080c, 0x0c0c] {
            assert_eq!(language_for(langid), "fr");
        }
        // United States, Germany, Japan, Brazil
        for langid in [0x0409, 0x0407, 0x0411, 0x0416] {
            assert_eq!(language_for(langid), "en");
        }
    }
}
