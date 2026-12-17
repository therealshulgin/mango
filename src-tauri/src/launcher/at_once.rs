//! Why a game ended as soon as it started, on Windows: its emulator could not start it, or its program
//! ended with an error, often without a window to say it in.

use crate::models::GameEntry;
use std::time::Duration;

/// A game over this soon never started.
const AT_ONCE: Duration = Duration::from_secs(20);

/// Why a game whose program ended after `played`, with `code`, never started, if so. Nothing when
/// Mango asked it to close (`stopped`).
pub(super) fn failure(game: &GameEntry, code: Option<i32>, played: Duration, stopped: bool) -> Option<String> {
    if stopped || played >= AT_ONCE {
        return None;
    }
    if crate::emulation::library::is_emulated(game) {
        return crate::emulation::failure(game, code);
    }
    // A builder asked to play what it has not built ends at once, its reason written where no one
    // reads it: the game looked as if it had not been started
    let code = code.filter(|&code| code != 0)?;
    Some(format!("GAME_FAILED|code {}", written(code)))
}

/// An exit code as Windows writes it: that of a crash in hexadecimal (0xC0000005).
fn written(code: i32) -> String {
    if code < 0 {
        format!("0x{:08X}", code as u32)
    } else {
        code.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_ends_at_once_with_an_error_is_said_to_have_stopped() {
        let game = |adapter: &str, platform: &str| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "game-1", "name": "Game", "platform": platform, "adapter": adapter,
                "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [],
                "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
                "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        let recomp = game("recomp_manifest", "Switch 2");
        let second = Duration::from_secs(1);
        assert_eq!(failure(&recomp, Some(1), second, false).as_deref(), Some("GAME_FAILED|code 1"));
        assert_eq!(failure(&recomp, Some(-1073741819), second, false).as_deref(), Some("GAME_FAILED|code 0xC0000005"));
        // Ended well, played a while, or stopped by Mango: nothing to say
        assert_eq!(failure(&recomp, Some(0), second, false), None);
        assert_eq!(failure(&recomp, None, second, false), None);
        assert_eq!(failure(&recomp, Some(1), Duration::from_secs(60), false), None);
        assert_eq!(failure(&recomp, Some(1), second, true), None);
        // An emulated game says what its emulator could not do, as before
        assert_eq!(failure(&game("emulated", "Wii"), Some(1), second, false).as_deref(), Some("EMU_GAME_FAILED|Dolphin"));
        assert_eq!(failure(&game("emulated", "Wii"), Some(1), second, true), None);
        assert_eq!(failure(&game("emulated", "N64"), Some(1), second, false), None);
    }
}
