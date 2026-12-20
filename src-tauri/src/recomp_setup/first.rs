//! What a project has no command for, written in its own settings before its very first start: full
//! screen, the buttons by their place. Its file is never touched again: from then on, the settings are
//! the player's.

use super::*;

/// Where SDL programs keep what is the player's: `%APPDATA%` on Windows, `~/.local/share` on Linux.
pub(super) fn player_data() -> Option<PathBuf> {
    if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { dirs::data_dir() }
}

/// The settings file of a project in `install`, and what it starts with. `data`: `player_data`. `full_screen`:
/// what the player wants of every game, `None` to leave it to each.
fn first_settings(setup: Setup, install: &Path, data: &Path, full_screen: Option<bool>) -> Option<(PathBuf, &'static str)> {
    let full = full_screen == Some(true);
    Some(match setup {
        // Beside its exe on Windows, where its folder can be written
        Setup::Nookery if full => {
            let folder = if cfg!(windows) { install.to_path_buf() } else { data.join("Nookery") };
            (folder.join("config.json"), "{\n  \"video.windowMode\": 1\n}\n")
        }
        Setup::MeleePc => {
            let text = if full { "fullscreen 1\ncheck_updates 0\n" } else { "check_updates 0\n" };
            (data.join("melee-pc").join("launcher.cfg"), text)
        }
        // It moves A, B, X and Y of a Nintendo controller to their letters, once for each model it has
        // not seen: these are left where the GameCube has them
        Setup::PaperCut => (
            data.join("ttyd").join("bindings").join("printed_letters.ini"),
            "057e_2009=1\n057e_2069=1\n057e_2008=1\n057e_2017=1\n",
        ),
        // FaceShip covers its screen by itself (borderless): told only of a window
        Setup::FaceShip if full_screen == Some(false) => {
            (data.join("sb4-recomp").join("settings.toml"), "[display]\nwindow_mode = \"windowed\"\n")
        }
        // An NES recomp opens a window, and keeps its settings beside its program, an AppImage's included: 1
        // is a borderless full screen, which Mango's Stop closes as a window. What the file leaves out, it
        // takes as its own default
        Setup::NesRecomp if full => (install.join("config.ini"), "[Display]\nFullscreen = 1\n"),
        _ => return None,
    })
}

/// Writes them, when the project has no such file yet. One the player keeps beside its exe
/// (`portable.txt`) is left as they set it, unless its settings are never anywhere else.
pub(super) fn write_first_settings(setup: Setup, install: &Path, full_screen: Option<bool>) {
    let data = player_data();
    let Some((file, text)) = first_settings(setup, install, data.as_deref().unwrap_or(Path::new("")), full_screen) else {
        return;
    };
    let always_beside = setup == Setup::NesRecomp;
    if !always_beside && (data.is_none() || install.join("portable.txt").is_file()) {
        return;
    }
    if file.symlink_metadata().is_ok() || file.parent().is_none_or(|folder| std::fs::create_dir_all(folder).is_err()) {
        return;
    }
    if let Err(e) = std::fs::write(&file, text) {
        eprintln!("[mango] first settings not written in {}: {}", file.display(), e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_starts_in_full_screen_the_first_time() {
        let (install, data) = (Path::new("games/Port"), Path::new("data"));
        let first = |setup: Setup, full_screen: bool| first_settings(setup, install, data, Some(full_screen));
        let (file, text) = first(Setup::Nookery, true).unwrap();
        assert!(file.ends_with("config.json") && serde_json::from_str::<serde_json::Value>(text).unwrap()["video.windowMode"] == 1);
        assert!(first(Setup::Nookery, false).is_none(), "a window is what it opens by itself");
        assert_eq!(first(Setup::MeleePc, false).unwrap().1, "check_updates 0\n");
        assert!(first(Setup::PaperCut, true).unwrap().0.ends_with(Path::new("ttyd/bindings/printed_letters.ini")));
        assert!(first(Setup::Sdl2, true).is_none());
        assert!(first(Setup::FaceShip, true).is_none(), "full screen is what it opens by itself");
        let (file, text) = first(Setup::FaceShip, false).unwrap();
        assert!(file.ends_with(Path::new("sb4-recomp/settings.toml")) && text.contains("window_mode = \"windowed\""));
        // Beside its program on Linux too (RN-12)
        let (file, text) = first(Setup::NesRecomp, true).unwrap();
        assert!(file == install.join("config.ini") && text == "[Display]\nFullscreen = 1\n");
        assert!(first(Setup::NesRecomp, false).is_none(), "a window is what it opens by itself");
        // Left to each game (REC-04)
        for setup in [Setup::Nookery, Setup::FaceShip, Setup::NesRecomp] {
            assert!(first_settings(setup, install, data, None).is_none());
        }
    }

    #[test]
    fn settings_already_there_stay() {
        let install = std::env::temp_dir().join(format!("mango-recomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&install).unwrap();
        // Told to keep everything beside its exe by the player, it is left alone
        std::fs::write(install.join("portable.txt"), "").unwrap();
        write_first_settings(Setup::Nookery, &install, Some(true));
        assert!(!install.join("config.json").exists());
        #[cfg(windows)]
        {
            std::fs::remove_file(install.join("portable.txt")).unwrap();
            write_first_settings(Setup::Nookery, &install, Some(true));
            let config = install.join("config.json");
            assert!(std::fs::read_to_string(&config).unwrap().contains("windowMode"));
            std::fs::write(&config, "{\"video.windowMode\": 0}").unwrap();
            write_first_settings(Setup::Nookery, &install, Some(true));
            assert_eq!(std::fs::read_to_string(&config).unwrap(), "{\"video.windowMode\": 0}");
        }
        // RN-12: an NES recomp's settings are beside it, whatever `portable.txt` says
        std::fs::write(install.join("portable.txt"), "").unwrap();
        write_first_settings(Setup::NesRecomp, &install, Some(true));
        assert_eq!(std::fs::read_to_string(install.join("config.ini")).unwrap(), "[Display]\nFullscreen = 1\n");
        let _ = std::fs::remove_dir_all(&install);
    }
}
