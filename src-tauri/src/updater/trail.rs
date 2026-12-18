//! What an operation on a game printed, kept until it ends: when it fails, the player may copy a
//! report of it, which names nobody.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard};

/// The lines a report keeps: a builder's last steps, and what it said as it stopped.
const KEPT_LINES: usize = 40;
/// Of each, its start: the report shows 400 characters of a line (RP-07).
const KEPT_CHARS: usize = 2000;

/// An operation that failed: what it was about, its error, and the last lines it printed.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub title: String,
    pub error: String,
    pub lines: Vec<String>,
}

struct Trail {
    game_id: String,
    lines: VecDeque<String>,
    /// How it ended: its title and its error
    failed: Option<(String, String)>,
}

static TRAILS: Mutex<Vec<Trail>> = Mutex::new(Vec::new());

fn trails() -> MutexGuard<'static, Vec<Trail>> {
    TRAILS.lock().unwrap_or_else(|e| e.into_inner())
}

fn trail_of<'a>(trails: &'a mut Vec<Trail>, game_id: &str) -> &'a mut Trail {
    match trails.iter().position(|t| t.game_id == game_id) {
        Some(at) => &mut trails[at],
        None => {
            trails.push(Trail { game_id: game_id.to_string(), lines: VecDeque::new(), failed: None });
            trails.last_mut().expect("just pushed")
        }
    }
}

/// A line an operation on `game_id` printed. After a failure, it begins another one.
pub(super) fn printed(game_id: &str, line: &str) {
    let mut trails = trails();
    let trail = trail_of(&mut trails, game_id);
    if trail.failed.take().is_some() {
        trail.lines.clear();
    }
    if trail.lines.len() == KEPT_LINES {
        trail.lines.pop_front();
    }
    trail.lines.push_back(line.chars().take(KEPT_CHARS).collect());
}

/// The operation on `game_id` failed: kept until another one begins.
pub(super) fn failed(game_id: &str, title: &str, error: &str) {
    let mut trails = trails();
    trail_of(&mut trails, game_id).failed = Some((title.to_string(), error.to_string()));
}

/// The operation on `game_id` went through, or the player stopped it: nothing to report.
pub(super) fn ended(game_id: &str) {
    trails().retain(|t| t.game_id != game_id);
}

/// The last operation on `game_id`, when it failed.
pub fn last_failure(game_id: &str) -> Option<Failure> {
    let trails = trails();
    let trail = trails.iter().find(|t| t.game_id == game_id)?;
    let (title, error) = trail.failed.clone()?;
    Some(Failure { title, error, lines: trail.lines.iter().cloned().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_keeps_the_last_lines_until_another_operation_begins() {
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        for n in 0..50 {
            printed(&game, &format!("line {n}"));
        }
        assert_eq!(last_failure(&game), None);
        failed(&game, "HeyListen", "PREPARE_FAILED|boom");
        let failure = last_failure(&game).expect("kept");
        assert_eq!((failure.title.as_str(), failure.error.as_str()), ("HeyListen", "PREPARE_FAILED|boom"));
        assert_eq!(failure.lines.len(), KEPT_LINES);
        assert_eq!((failure.lines[0].as_str(), failure.lines[39].as_str()), ("line 10", "line 49"));

        // Tried again: the old lines go
        printed(&game, "again");
        assert_eq!(last_failure(&game), None);
        failed(&game, "HeyListen", "PREPARE_EXIT_CODE|1");
        assert_eq!(last_failure(&game).unwrap().lines, ["again"]);
        // Refused before it printed anything: the error alone
        ended(&game);
        failed(&game, "HeyListen", "LOW_SPACE|I:|30|12");
        assert!(last_failure(&game).unwrap().lines.is_empty());
        ended(&game);
        assert_eq!(last_failure(&game), None);
    }

    /// B-7, RP-03 and RU-04: an operation begins with nothing of the one before, and
    /// keeps no line whole past what a report shows.
    #[test]
    fn a_retry_refused_at_once_carries_nothing_of_the_last_one() {
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        printed(&game, "Traceback ... KeyError: 'romfs'");
        failed(&game, "HeyListen", "PREPARE_FAILED|KeyError");
        // What each operation does as it begins
        ended(&game);
        failed(&game, "HeyListen", r"PREPARE_PATH_NOT_FOUND|D:\x.nup|Jeu");
        assert!(last_failure(&game).unwrap().lines.is_empty());
        printed(&game, &"x".repeat(5_000_000));
        failed(&game, "HeyListen", "PREPARE_EXIT_CODE|1");
        assert_eq!(last_failure(&game).unwrap().lines[0].len(), KEPT_CHARS);
        ended(&game);
    }
}
