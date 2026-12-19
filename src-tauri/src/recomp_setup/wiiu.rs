//! Wind Waker HD and New Super Mario Bros. U, which build the game on the player's PC from their own
//! dump, in `data` beside their launcher. On Windows, that launcher starts the game and leaves at once:
//! Mango starts the game itself, as the launcher does, to know when it ends and to stop it. On Linux, the
//! launcher becomes the game, which takes its libraries from it: it is started as it is.

use super::*;
use crate::scanner::{path_within, read_text_capped, MAX_MANIFEST_BYTES};

/// Where each keeps the game it built, its saves and its settings.
const DATA: &str = "data";

/// What their setup notes of the game it built, in `data/install.json`: paths are from `data`, but for
/// an extracted game left where the player has it.
#[derive(Deserialize)]
struct Built {
    exe: String,
    game_dir: Option<String>,
    version: Option<String>,
}

/// From this version on, New Super Mario Bros. U is told its folders by its environment: it has no `--game`
/// any more, and its `--save` is the number of a save file. Given the old ones, it ended at once.
const NSMBU_TOLD_BY_ENVIRONMENT: &str = "0.15.0";

/// The game built, and how it starts.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct BuiltGame {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Where it runs.
    pub folder: PathBuf,
}

/// The game that the project in `install` built, when it is there and Mango starts it.
pub(super) fn built_game(setup: Setup, install: &Path) -> Option<BuiltGame> {
    if cfg!(not(windows)) {
        return None;
    }
    let saves = match setup {
        Setup::WindWakerHd => "save",
        Setup::Nsmbu => "nsmbu/save",
        _ => return None,
    };
    let data = install.join(DATA);
    let text = read_text_capped(&data.join("install.json"), MAX_MANIFEST_BYTES)?;
    let built: Built = serde_json::from_str(&text).ok()?;
    let place = |path: &str| data.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
    let program = place(&built.exe);
    // Its own program, never one that this file would name elsewhere
    if built.exe.contains("..") || !path_within(&program, &data) || !crate::system::is_program(&program) {
        return None;
    }
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let (game, saves) = (text(place(built.game_dir.as_deref().unwrap_or("game"))), text(place(saves)));
    let older = |version: &str| {
        crate::updater::has_version_number(version) && crate::updater::is_newer(Some(version), NSMBU_TOLD_BY_ENVIRONMENT)
    };
    let (args, env) = match setup == Setup::Nsmbu && !built.version.as_deref().is_some_and(older) {
        true => (Vec::new(), vec![("NSMBU_GAME_DIR".into(), game), ("NSMBU_SAVE_DIR".into(), saves)]),
        false => (vec!["--game".into(), game, "--save".into(), saves], Vec::new()),
    };
    Some(BuiltGame { program, args, env, folder: data })
}

/// Closed by Mango, it asks nothing: the player did.
pub(super) fn environment(setup: Setup) -> Option<(String, String)> {
    let name = match setup {
        Setup::WindWakerHd => "WWHD_QUIT_PROMPT",
        Setup::Nsmbu => "NSMBU_QUIT_PROMPT",
        _ => return None,
    };
    Some((name.into(), "0".into()))
}

/// What its settings start with, beside what the player chose in the game's own menu: full screen, the
/// player's language, and the GamePad's screen over the TV's for a moment when a menu opens there, not in
/// a window of its own.
pub(super) fn write_first_choices(setup: Setup, install: &Path, full_screen: bool, language: &str) {
    let (file, gamepad) = match setup {
        Setup::WindWakerHd => ("user/settings.ini", "auto"),
        // Its GamePad shows the same picture as the TV
        Setup::Nsmbu => ("nsmbu/settings.ini", "off"),
        _ => return,
    };
    let path = install.join(DATA).join(file.replace('/', std::path::MAIN_SEPARATOR_STR));
    let language = crate::emulation::cemu::console_language(language).to_string();
    let mut choices = vec![("drcMode", gamepad), ("language", language.as_str())];
    if full_screen {
        choices.push(("tvFullScreen", "1"));
    }
    let Some(text) = settings_text(&path).and_then(|text| with_first_choices(&text, &choices)) else {
        return;
    };
    if let Err(e) = crate::config::write_atomic(&path, text.as_bytes()) {
        eprintln!("[mango] first settings not written: {e}");
    }
}

/// A settings file of `key=value` lines with those of `choices` it lacks, or nothing to change.
fn with_first_choices(text: &str, choices: &[(&str, &str)]) -> Option<String> {
    let has = |key: &str| text.lines().any(|line| line.split_once('=').is_some_and(|(k, _)| k.trim() == key));
    let missing: String = choices.iter().filter(|(key, _)| !has(key)).map(|(key, value)| format!("{key}={value}\n")).collect();
    let between = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    (!missing.is_empty()).then(|| format!("{text}{between}{missing}"))
}

/// The manifest of Wind Waker HD, whose releases have none.
const WIND_WAKER_HD: &str = include_str!("wwhd.json");

/// The same, as it is on this system. Only its Windows setup runs without a window: on Linux, its program
/// asks for the dump and builds the game in a window of its own the first time, then plays.
pub(super) fn wind_waker_hd() -> String {
    if cfg!(windows) {
        return WIND_WAKER_HD.to_string();
    }
    let mut manifest: serde_json::Map<String, serde_json::Value> = serde_json::from_str(WIND_WAKER_HD).unwrap_or_default();
    manifest.retain(|key, _| !["inputs", "prepare"].contains(&key.as_str()));
    serde_json::to_string_pretty(&manifest).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-recomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("data").join("bin")).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn the_built_game_is_started_itself() {
        let dir = folder();
        let data = dir.join("data");
        let exe = crate::system::test_kit::exe("wwhd");
        let program = data.join("bin").join(&exe);
        std::fs::write(&program, crate::system::test_kit::PROGRAM).unwrap();
        crate::system::let_run(&program);
        let note = |text: String| std::fs::write(data.join("install.json"), text).unwrap();
        assert_eq!(built_game(Setup::WindWakerHd, &dir), None, "not built yet");

        note(format!(r#"{{"version": "0.6.2", "exe": "bin/{exe}", "game_dir": "game", "portable": true}}"#));
        let built = built_game(Setup::WindWakerHd, &dir).unwrap();
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        assert_eq!((&built.program, &built.folder), (&program, &data));
        assert_eq!(built.args, ["--game".to_string(), text(data.join("game")), "--save".into(), text(data.join("save"))]);
        assert!(built.env.is_empty());
        assert_eq!(built_game(Setup::Sdl2, &dir), None);

        // New Super Mario Bros. U, as its own launcher starts each version
        let (game, saves) = (text(data.join("game")), text(data.join("nsmbu").join("save")));
        for version in ["v0.13.3", "v0.14.0"] {
            note(format!(r#"{{"version": "{version}", "exe": "bin/{exe}", "game_dir": "game"}}"#));
            let mario = built_game(Setup::Nsmbu, &dir).unwrap();
            assert_eq!(mario.args, ["--game", &game, "--save", &saves], "{version}");
            assert!(mario.env.is_empty(), "{version}");
        }
        for version in [r#""version": "v0.15.0", "#, r#""version": "v0.16.0", "#, r#""version": "dev", "#, ""] {
            note(format!(r#"{{{version}"exe": "bin/{exe}", "game_dir": "game"}}"#));
            let mario = built_game(Setup::Nsmbu, &dir).unwrap();
            let told = |name: &str, value: &String| (name.to_string(), value.clone());
            assert_eq!(mario.env, [told("NSMBU_GAME_DIR", &game), told("NSMBU_SAVE_DIR", &saves)], "{version}");
            assert!(mario.args.is_empty(), "{version}");
            assert!(mario.env.iter().all(|(name, _)| crate::guards::is_safe_game_env_key(name)));
        }

        // An extracted game stays where the player has it
        let dump = std::env::temp_dir().join("WWHD dump");
        note(serde_json::json!({ "exe": format!("bin/{exe}"), "game_dir": dump }).to_string());
        assert_eq!(built_game(Setup::WindWakerHd, &dir).unwrap().args[1], text(dump));
        // A program elsewhere is not the one that was built
        for elsewhere in ["../evil.exe", "bin/../../evil.exe", "C:/Windows/System32/cmd.exe", "bin/missing.exe"] {
            note(serde_json::json!({ "exe": elsewhere }).to_string());
            assert_eq!(built_game(Setup::WindWakerHd, &dir), None, "{elsewhere}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_release_without_a_manifest_gets_mangos() {
        let manifest: serde_json::Value = serde_json::from_str(WIND_WAKER_HD).unwrap();
        let repo = manifest["repo"].as_str().unwrap();
        let dir = folder();
        let path = dir.join("recomplauncher.json");
        lay_manifest("someone/else", &dir, None).unwrap();
        assert!(!path.exists());
        lay_manifest(repo, &dir, None).unwrap();
        let laid: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(laid["written_by"] == "Mango" && laid["start"] == manifest["start"] && laid["saves"] == manifest["saves"]);
        // Built by Mango on Windows, in its own window on Linux
        assert_eq!((laid.get("prepare").is_some(), laid.get("inputs").is_some()), (cfg!(windows), cfg!(windows)));
        // Mango's own is written again, as it knows better
        std::fs::write(&path, "{ \"written_by\": \"Mango\" }").unwrap();
        lay_manifest(repo, &dir, None).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"start\""));
        // The project's own, once it has one
        std::fs::write(&path, "{\"name\": \"theirs\"}").unwrap();
        lay_manifest(repo, &dir, None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"name\": \"theirs\"}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_players_choices_come_before_mangos() {
        let dir = folder();
        let file = dir.join("data").join("user").join("settings.ini");
        write_first_choices(Setup::WindWakerHd, &dir, true, "fr");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "drcMode=auto\nlanguage=2\ntvFullScreen=1\n");
        // Its setup wrote a line, the player changed the language and left full screen
        std::fs::write(&file, "code-mods=0\nlanguage=1\ntvFullScreen=0").unwrap();
        write_first_choices(Setup::WindWakerHd, &dir, true, "fr");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "code-mods=0\nlanguage=1\ntvFullScreen=0\ndrcMode=auto\n");
        write_first_choices(Setup::Nsmbu, &dir, false, "en-GB");
        let mario = std::fs::read_to_string(dir.join("data").join("nsmbu").join("settings.ini")).unwrap();
        assert_eq!(mario, "drcMode=off\nlanguage=1\n");
        assert_eq!(with_first_choices(&mario, &[("drcMode", "auto")]), None);
        // One that cannot be read is left alone: these bytes are no text
        std::fs::write(&file, [0xFF, 0xFE, 0x00]).unwrap();
        write_first_choices(Setup::WindWakerHd, &dir, true, "fr");
        assert_eq!(std::fs::read(&file).unwrap(), [0xFF, 0xFE, 0x00]);
        assert!(environment(Setup::Nsmbu).is_some() && environment(Setup::Dkc).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
