//! FaceShip, Super Mario Galaxy 2 recompiled for the PC. Its release is its setup program alone, which
//! builds the game on the player's PC from their own copy of it, in `FaceShip` beside it, and keeps a copy
//! of the game's files there for the next release. Mango gives it a manifest: the game asked for (and the
//! Wii's common key, for an encrypted image), the setup run without a window, then the game it built
//! started at once, past its launcher.

use std::path::Path;

/// Its manifest, but for the name of the setup program, which carries the release's version.
const MANIFEST: &str = include_str!("faceship.json");

/// The version in a setup program's name: `FaceShip-Setup-v1.0.1-windows-x64.exe` -> 1, 0, 1.
fn version_of(name: &str) -> Vec<u32> {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_prefix("faceship-setup-v") else {
        return Vec::new();
    };
    let number = rest.split(|c: char| !c.is_ascii_digit() && c != '.').next().unwrap_or_default();
    number.split('.').filter_map(|n| n.parse().ok()).collect()
}

/// The setup program a release laid in `dir`: the newest, when an update left the last one beside it.
pub(super) fn setup_program(dir: &Path) -> Option<String> {
    let names = std::fs::read_dir(dir).ok()?.flatten().filter_map(|entry| entry.file_name().into_string().ok());
    let setups = names.filter(|name| {
        let name = name.to_ascii_lowercase();
        name.starts_with("faceship-setup") && name.ends_with(".exe")
    });
    setups.max_by(|a, b| version_of(a).cmp(&version_of(b)).then_with(|| a.cmp(b)))
}

/// Mango's manifest for the release laid in `dir`, naming its setup program. Nothing without one.
pub(super) fn manifest(dir: &Path) -> Option<String> {
    let program = setup_program(dir)?;
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST).ok()?;
    manifest["prepare"]["program"] = serde_json::json!([program]);
    serde_json::to_string_pretty(&manifest).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn the_manifest_names_the_newest_setup_program() {
        let dir = std::env::temp_dir().join(format!("mango-faceship-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(manifest(&dir), None, "no setup program yet");
        for name in ["FaceShip-Setup-v1.0.1-windows-x64.exe", "FaceShip-Setup-v1.0.10-windows-x64.exe", "FaceShip-Setup-v1.0.9-windows-x64.exe", "notes.txt"] {
            std::fs::write(dir.join(name), "MZ").unwrap();
        }
        let laid: Value = serde_json::from_str(&manifest(&dir).unwrap()).unwrap();
        assert_eq!(laid["prepare"]["program"], json!(["FaceShip-Setup-v1.0.10-windows-x64.exe"]));
        assert_eq!(laid["written_by"], "Mango");
        // Built without a window or a question, into its own folder, which the game is then started from
        let args = laid["prepare"]["args"].as_array().unwrap();
        for wanted in ["setup", "--yes", "--no-start", "--no-shortcuts", "{install}/FaceShip"] {
            assert!(args.iter().any(|a| a == wanted), "{wanted}");
        }
        assert_eq!(laid["start"]["program"], json!(["FaceShip/game/target/release/sb4-game.exe"]));
        // Each part it may fetch is said one way or the other: it refuses both at once
        for option in laid["prepare"]["options"].as_array().unwrap() {
            let (on, off) = (option["args"][0].as_str().unwrap(), option["off"][0].as_str().unwrap());
            assert_eq!(off, on.replacen("--", "--no-", 1));
        }
        assert_eq!(version_of("faceship-setup-v2.1.0-windows-x64.exe"), [2, 1, 0]);
        assert!(version_of("FaceShip.exe").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The game Mango finds in the folder once its manifest is laid: what the wizard asks for, the setup it
    /// runs, the game it starts and where its saves are.
    #[cfg(windows)]
    #[test]
    fn the_game_is_to_build_from_the_players_disc() {
        let dir = std::env::temp_dir().join(format!("mango-faceship-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("FaceShip-Setup-v1.0.1-windows-x64.exe"), "MZ").unwrap();
        std::fs::write(dir.join("recomplauncher.json"), manifest(&dir).unwrap()).unwrap();
        let game = crate::scanner::scan_described_folder(&dir).expect("a game");
        assert!(game.needs_prepare, "nothing built yet");
        assert!(game.prepare_program.as_deref().unwrap().ends_with("FaceShip-Setup-v1.0.1-windows-x64.exe"));
        assert!(Path::new(&game.exe_path).ends_with("FaceShip/game/target/release/sb4-game.exe"));
        let disc = &game.prepare_inputs[0];
        assert!(disc.accepts_file && disc.accepts_folder && !disc.optional);
        let key = &game.prepare_inputs[1];
        assert!(key.optional && key.role == "key");
        // Mango's Dolphin, when installed, reads an encrypted image without it
        assert_eq!(key.spared_by.as_deref(), Some("dolphin"));
        assert_eq!(key.needed_for.get("game").unwrap(), &["wbfs", "iso", "ciso"]);
        let dlss = game.prepare_options.iter().find(|o| o.id == "dlss").unwrap();
        assert!(dlss.default_checked && dlss.gpu.as_deref() == Some("nvidia"));
        assert_eq!((dlss.args.as_slice(), dlss.off_args.as_slice()), (&["--dlss".to_string()][..], &["--no-dlss".to_string()][..]));
        assert!(game.saves_dir.as_deref().unwrap().replace('\\', "/").ends_with("FaceShip/game/nand"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
