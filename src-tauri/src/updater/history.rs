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
        *kept = Some(read());
    }
    kept
}

/// What the file holds. One held a moment by another program (an antivirus, a backup) is read again; one
/// saved again by a text editor has its mark of UTF-8 left out; one that cannot be read at all is kept
/// aside before it is written again: never taken for empty, which would let a build left unfinished pass
/// for one that went through.
fn read() -> HashMap<String, Kept> {
    use std::io::ErrorKind::NotFound;
    let path = file();
    let mut tries = 0;
    let text = loop {
        match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == NotFound => return HashMap::new(),
            Err(_) if tries < 30 => tries += 1,
            read => break read,
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let read = text.ok().and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok());
    read.unwrap_or_else(|| {
        let _ = crate::config::quarantine_corrupt(&path);
        HashMap::new()
    })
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
        if let Err(e) = crate::config::write_atomic(&file(), json.as_bytes()) {
            eprintln!("[mango] preparations not written: {e}");
        }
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

/// The builder of `game_id` failed or was stopped before it touched its game: nothing was left unfinished.
pub(super) fn left_as_it_was(game_id: &str) {
    change(game_id, |kept| kept.unfinished = false);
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

    /// The tests that read the file again from the disk, one at a time: it is the same for all.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    #[test]
    fn a_build_that_never_went_through_is_remembered() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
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

        // Failed before it touched anything: as it was
        left_as_it_was(&game);
        assert!(!left_unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));

        change(&game, |kept| *kept = Kept::default());
        assert!(!std::fs::read_to_string(file()).unwrap().contains(&game));
    }

    /// B-10, RP-01: a file saved again by a text editor is read all the same; one that
    /// cannot be read is kept aside, never taken for empty and written over.
    #[test]
    fn a_history_saved_again_by_an_editor_keeps_its_unfinished_builds() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        began(&game);
        let text = std::fs::read_to_string(file()).unwrap();
        std::fs::write(file(), format!("\u{feff}{text}")).unwrap();
        *KEPT.lock().unwrap() = None;
        assert!(left_unfinished(&game), "read with the mark of UTF-8");
        change(&game, |kept| *kept = Kept::default());
    }
}
