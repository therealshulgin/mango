//! Player 1's controller, given in the file each project reads: many of their launchers start on the
//! keyboard.

use super::*;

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
    let Some(text) = settings_text(path) else {
        return;
    };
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
pub(super) async fn give_player_one(setup: Setup, dir: &Path) {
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
        Setup::Sdl2 | Setup::PhaseDistorter | Setup::Nookery | Setup::MeleePc | Setup::PaperCut => {}
        Setup::WindWakerHd | Setup::Nsmbu | Setup::DkrR | Setup::FaceShip => {}
        // It opens every controller, the first one for player 1
        Setup::NesRecomp => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
