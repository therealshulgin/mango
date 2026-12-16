//! What differs between Windows and Linux, in one place: the programs each one starts, the rights
//! of a file, a folder opened in the file manager, the environment a program gets.

#[cfg(windows)]
#[path = "windows.rs"]
mod here;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod here;

pub(crate) use here::*;

/// A system whose builds Mango knows how to tell among the files of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    Windows,
    Linux,
}

/// What the tests share to run on both systems.
#[cfg(test)]
pub(crate) mod test_kit {
    /// The first bytes of a program of this system.
    pub(crate) const PROGRAM: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF\x02\x01\x01\0\0\0\0\0" };

    /// The file a program called `name` is in: `game.exe`, or `game`.
    pub(crate) fn exe(name: &str) -> String {
        if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
    }

    /// A path written for Windows, as this system has it: `F:\ROMS\a.z64` is `/f/ROMS/a.z64` on Linux.
    pub(crate) fn native(path: &str) -> String {
        if cfg!(windows) {
            return path.to_string();
        }
        let slashed = path.replace('\\', "/");
        match slashed.split_once(":/") {
            Some((letter, rest)) if letter.len() == 1 => format!("/{}/{rest}", letter.to_lowercase()),
            _ => slashed,
        }
    }
}

impl Os {
    pub(crate) const HERE: Os = if cfg!(windows) { Os::Windows } else { Os::Linux };
}

/// Returns `true` when `vars` describe a SteamOS / Gamescope Game Mode session (where minimizing
/// the launcher window breaks compositor focus handoff).
pub(crate) fn is_gamescope_env(vars: &[(String, String)]) -> bool {
    vars.iter().any(|(k, v)| {
        (k == "GAMESCOPE_WAYLAND_DISPLAY" && !v.trim().is_empty())
            || (k == "XDG_CURRENT_DESKTOP" && v.to_ascii_lowercase().contains("gamescope"))
            || (k == "SteamGamepadUI" && v.trim() == "1")
    })
}

/// Returns `true` when running on a Steam Deck (either Game Mode or Desktop Mode).
pub(crate) fn is_steam_deck_env(vars: &[(String, String)]) -> bool {
    is_gamescope_env(vars)
        || vars
            .iter()
            .any(|(k, v)| (k == "SteamDeck" && v.trim() == "1") || (k == "STEAMOS" && v.trim() == "1"))
}

pub(crate) fn in_gamescope() -> bool {
    let vars: Vec<(String, String)> = std::env::vars().collect();
    is_gamescope_env(&vars)
}

pub(crate) fn is_steam_deck() -> bool {
    let vars: Vec<(String, String)> = std::env::vars().collect();
    is_steam_deck_env(&vars)
}

/// Cross-platform hold-duration state machine for `-` + `+` / Select + Start quit combos.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Debug, Default)]
pub(crate) struct QuitHold {
    since: Option<std::time::Instant>,
    fired: bool,
}

#[cfg_attr(windows, allow(dead_code))]
impl QuitHold {
    /// Advances the timer. Fires once when `both` remains true continuously for `threshold`,
    /// resetting once both buttons are released.
    pub(crate) fn tick(
        &mut self,
        both: bool,
        now: std::time::Instant,
        threshold: std::time::Duration,
    ) -> bool {
        if !both {
            self.since = None;
            self.fired = false;
            return false;
        }
        if self.fired {
            return false;
        }
        let started = *self.since.get_or_insert(now);
        if now.duration_since(started) >= threshold {
            self.fired = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod gamescope_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn gamescope_and_steam_deck_environments_are_detected() {
        assert!(!is_gamescope_env(&[]));
        assert!(is_gamescope_env(&[("GAMESCOPE_WAYLAND_DISPLAY".into(), "gamescope-0".into())]));
        assert!(is_gamescope_env(&[("XDG_CURRENT_DESKTOP".into(), "gamescope".into())]));
        assert!(is_gamescope_env(&[("SteamGamepadUI".into(), "1".into())]));
        assert!(is_steam_deck_env(&[("SteamDeck".into(), "1".into())]));
        assert!(!is_gamescope_env(&[("SteamDeck".into(), "1".into())]));
    }

    #[test]
    fn quit_hold_fires_once_after_threshold_and_resets_on_release() {
        let mut hold = QuitHold::default();
        let t0 = Instant::now();
        let th = Duration::from_millis(600);
        assert!(!hold.tick(true, t0, th));
        assert!(!hold.tick(true, t0 + Duration::from_millis(400), th));
        assert!(hold.tick(true, t0 + Duration::from_millis(650), th));
        // Still held: never fires a second time
        assert!(!hold.tick(true, t0 + Duration::from_millis(1200), th));
        // Released then held again: fires again
        assert!(!hold.tick(false, t0 + Duration::from_millis(1300), th));
        assert!(!hold.tick(true, t0 + Duration::from_millis(1400), th));
        assert!(hold.tick(true, t0 + Duration::from_millis(2050), th));
    }
}
