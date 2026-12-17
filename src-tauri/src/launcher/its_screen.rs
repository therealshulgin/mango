//! When a game started past its project's own screen has to go through it all the same: what only that
//! screen does is wanted. LAS Recomp builds its game code there, from the player's files. Started with
//! `--play` on code built for another version or other files, it stops at once and asks to be started
//! again, on its screen: Play started it past its screen each time, on the same error.

use crate::models::{AdapterKind, GameEntry};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// What LAS Recomp's last session wrote when its game code is not for these files.
const LAS_CODE_FOR_OTHER_FILES: [&str; 2] = ["was built for another version", "The game code was built for other game files"];

/// True when `game` has to start on its project's screen this time, whatever the player chose.
pub fn wanted(game: &GameEntry) -> bool {
    match game.adapter {
        AdapterKind::LasRecomp => {
            let dir = Path::new(&game.exe_path).parent().unwrap_or(Path::new(&game.data_dir));
            last_words(&dir.join("lasrecomp.log")).is_some_and(|said| LAS_CODE_FOR_OTHER_FILES.iter().any(|told| said.contains(told)))
        }
        _ => false,
    }
}

/// The end of a log, which a long session fills.
fn last_words(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(4096))).ok()?;
    let mut tail = Vec::new();
    file.take(4096).read_to_end(&mut tail).ok()?;
    Some(String::from_utf8_lossy(&tail).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_recomp_goes_through_its_screen_when_its_code_is_for_other_files() {
        let dir = std::env::temp_dir().join(format!("mango-las-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let game: GameEntry = serde_json::from_value(serde_json::json!({
            "id": "game-1", "name": "Link's Awakening", "platform": "Switch", "adapter": "las_recomp",
            "install_dir": dir, "data_dir": dir, "exe_path": dir.join("lasrecomp.exe"), "launch_args": [],
            "launch_env": {}, "accent_color": "#15803d", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap();
        assert!(!wanted(&game), "no log yet");
        // As LAS Recomp 0.6.0 left it on the player's PC
        let log = dir.join("lasrecomp.log");
        std::fs::write(&log, "[info] LAS Recomp v0.6.0\n[game] version 1.1.0\nFATAL: extracted/lasgame.dll was built for another version\n\
            [crash] The game code was built for other game files or another version of LAS Recomp\n").unwrap();
        assert!(wanted(&game));
        // Rebuilt on its screen, it played: its last session says nothing of it, however long it was
        std::fs::write(&log, format!("FATAL: extracted/lasgame.dll was built for another version\n{}[info] playing\n", "x".repeat(10_000))).unwrap();
        assert!(!wanted(&game));
        // Another project does not go by LAS Recomp's log
        std::fs::write(&log, "FATAL: extracted/lasgame.dll was built for another version\n").unwrap();
        assert!(wanted(&game));
        assert!(!wanted(&GameEntry { adapter: AdapterKind::RecompManifest, ..game }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
