//! The play time of a game that is on, noted every minute: should Mango end before the game does (Windows
//! shut down, a power cut), it is counted the next time Mango starts.

use crate::models::GameEntry;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(60);

fn folder() -> PathBuf {
    crate::config::app_data_dir().join("playing")
}

fn note(dir: &Path, game_id: &str, seconds: u64) {
    if crate::artwork::is_safe_game_id(game_id) {
        let _ = crate::config::write_atomic(&dir.join(game_id), seconds.to_string().as_bytes());
    }
}

/// Notes how long `game_id` has been on, until it is dropped.
pub(super) async fn keep_noting(game_id: String, since: Instant) {
    loop {
        tokio::time::sleep(EVERY).await;
        note(&folder(), &game_id, since.elapsed().as_secs());
    }
}

/// The game ended under Mango's eyes, its play time counted whole.
pub(super) fn forget(game_id: &str) {
    if crate::artwork::is_safe_game_id(game_id) {
        let _ = fs::remove_file(folder().join(game_id));
    }
}

/// The game's play time is counted and saved: no note is written any more, and the last one goes.
pub(super) async fn done(noting: tokio::task::JoinHandle<()>, game_id: &str) {
    noting.abort();
    // Stopped for good: a note being written as it was told to stop is not left behind
    let _ = noting.await;
    forget(game_id);
}

/// Counts what was noted for games Mango did not see the end of.
pub fn count_what_was_noted(library: &mut Vec<GameEntry>) {
    count_in(&folder(), library, crate::config::save_library);
}

/// A note goes once the library that counts it is saved, not before: the disk may refuse it (FIC-05). One
/// of a game the library does not hold waits for it to come back, a season at most.
fn count_in(dir: &Path, library: &mut Vec<GameEntry>, save: impl FnOnce(&[GameEntry]) -> Result<(), String>) {
    const A_SEASON: Duration = Duration::from_secs(90 * 24 * 3600);
    let Ok(notes) = fs::read_dir(dir) else {
        return;
    };
    let mut with = library.clone();
    let mut counted = Vec::new();
    for note in notes.flatten() {
        let id = note.file_name().to_string_lossy().into_owned();
        let Some(game) = with.iter_mut().find(|game| game.id == id) else {
            let age = note.metadata().and_then(|about| about.modified()).ok().and_then(|at| at.elapsed().ok());
            if age.is_some_and(|age| age > A_SEASON) {
                let _ = fs::remove_file(note.path());
            }
            continue;
        };
        if let Some(seconds) = fs::read_to_string(note.path()).ok().and_then(|text| text.trim().parse::<u64>().ok()) {
            game.playtime_seconds = game.playtime_seconds.saturating_add(seconds);
        }
        counted.push(note.path());
    }
    if counted.is_empty() || save(&with).is_err() {
        return;
    }
    *library = with;
    for note in counted {
        // Once only: a note that stays would be counted at every start
        if crate::guards::retrying(|| fs::remove_file(&note)).is_err() {
            let _ = fs::write(&note, "0");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: &str, played: u64) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "platform": "Switch", "adapter": "manual", "install_dir": "", "data_dir": "",
            "exe_path": "", "launch_args": [], "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": played,
            "settings_schema": [], "prepare_args": [], "manual": true, "hidden": false,
        }))
        .unwrap()
    }

    #[test]
    fn a_game_mango_did_not_see_the_end_of_keeps_its_play_time() {
        let dir = std::env::temp_dir().join(format!("mango-played-{}", uuid::Uuid::new_v4()));
        let mut library = vec![game("manual-one", 3600), game("manual-two", 10)];
        let saved = |_: &[GameEntry]| Ok(());
        count_in(&dir, &mut library, |_| panic!("nothing noted, not even the folder"));

        // Noted again and again: the last time is the one
        note(&dir, "manual-one", 60);
        note(&dir, "manual-one", 120);
        note(&dir, "manual-gone", 600);
        fs::write(dir.join("manual-two"), "cut sh").unwrap();
        // A disk that is full, or a library another program holds: counted the next time (FIC-05)
        count_in(&dir, &mut library, |_| Err("FILE_WRITE_FAILED".into()));
        assert_eq!(library[0].playtime_seconds, 3600);
        count_in(&dir, &mut library, saved);
        assert_eq!([library[0].playtime_seconds, library[1].playtime_seconds], [3720, 10]);
        // Counted once
        count_in(&dir, &mut library, |_| panic!("counted again"));
        assert_eq!(library[0].playtime_seconds, 3720);

        // A game out of the library that day finds its time when it comes back
        library.push(game("manual-gone", 5));
        count_in(&dir, &mut library, saved);
        assert_eq!(library[2].playtime_seconds, 605);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_game_s_last_note_goes_as_soon_as_its_time_is_counted() {
        let id = format!("manual-{}", uuid::Uuid::new_v4().simple());
        // Noted at its 59th minute, then the game ended and its hour was counted and saved
        note(&folder(), &id, 3540);
        let noting = tokio::spawn(keep_noting(id.clone(), Instant::now()));
        done(noting, &id).await;
        // Mango closed now, while the saves are sent: no note is left to be counted again
        assert!(!folder().join(&id).exists());
    }

    #[test]
    fn a_note_never_leaves_its_folder() {
        let dir = std::env::temp_dir().join(format!("mango-played-{}", uuid::Uuid::new_v4()));
        note(&dir, r"..\outside", 60);
        note(&dir, "../outside", 60);
        assert!(!dir.parent().unwrap().join("outside").exists());
    }
}
