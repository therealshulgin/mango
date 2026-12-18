//! What Mango keeps of a game's builds: how long the last one took, for the time the next one has
//! left, and one begun that never went through. A builder may write the files that say a game is
//! built before its end: stopped there, or cut short as Mango closed, the game passed for built.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// How long its builder ran, the last time it went through
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seconds: Option<u64>,
    /// Its builder started, and has not gone through since
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unfinished: bool,
}

/// By game, read from its file the first time.
static KEPT: Mutex<Option<HashMap<String, Kept>>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::config::app_data_dir().join("preparations.json")
}

fn kept() -> MutexGuard<'static, Option<HashMap<String, Kept>>> {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        let read = std::fs::read_to_string(file()).ok().and_then(|text| serde_json::from_str(&text).ok());
        *kept = Some(read.unwrap_or_default());
    }
    kept
}

/// Changes what is kept of `game_id`, written down at once. A note lost costs an estimate, at worst
/// a game shown as still to prepare.
fn change(game_id: &str, how: impl FnOnce(&mut Kept)) {
    let mut kept = kept();
    let all = kept.get_or_insert_with(HashMap::new);
    let entry = all.entry(game_id.to_string()).or_default();
    how(entry);
    if *entry == Kept::default() {
        all.remove(game_id);
    }
    if let Ok(json) = serde_json::to_string_pretty(all) {
        let _ = crate::config::write_atomic(&file(), json.as_bytes());
    }
}

fn of(game_id: &str) -> Kept {
    kept().as_ref().and_then(|all| all.get(game_id)).cloned().unwrap_or_default()
}

/// The builder of `game_id` starts.
pub(super) fn began(game_id: &str) {
    change(game_id, |kept| kept.unfinished = true);
}

/// The builder of `game_id` went through, in `seconds`.
pub(super) fn went_through(game_id: &str, seconds: u64) {
    change(game_id, |kept| {
        kept.unfinished = false;
        kept.seconds = Some(seconds.max(1));
    });
}

/// Whether the last build of `game_id` began and never went through: stopped, failed, or cut short.
pub(crate) fn left_unfinished(game_id: &str) -> bool {
    of(game_id).unfinished
}

/// How long the builder of `game_id` ran, the last time it went through.
pub(super) fn last_took(game_id: &str) -> Option<u64> {
    of(game_id).seconds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_that_never_went_through_is_remembered() {
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        assert!(!left_unfinished(&game) && last_took(&game).is_none());
        began(&game);
        assert!(left_unfinished(&game));
        went_through(&game, 1520);
        assert!(!left_unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));

        // Begun again and stopped: unfinished, and the time of the last one that went through stays
        began(&game);
        assert!(left_unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));
        // Read again from its file, as Mango starts
        *KEPT.lock().unwrap() = None;
        assert!(left_unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));

        change(&game, |kept| *kept = Kept::default());
        assert!(!std::fs::read_to_string(file()).unwrap().contains(&game));
    }
}
