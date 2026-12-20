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
    /// When that attempt ended, in Unix seconds: files that say the game is built and are later were made by
    /// something else since, the project's own setup or another launcher (P-3)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<u64>,
    /// The folder a `.nup` is unpacked in, while it is: gigabytes nobody would know of, cut short
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unpacking: Option<String>,
    /// Whether it was unfinished before the attempt going on, and when that one had ended
    #[serde(skip)]
    before: Option<(bool, Option<u64>)>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// By game, read from its file the first time.
static KEPT: Mutex<Option<HashMap<String, Kept>>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::config::app_data_dir().join("preparations.json")
}

fn kept() -> MutexGuard<'static, Option<HashMap<String, Kept>>> {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        // Out of reach for now: looked for again the next time, and not written over
        let Some(mut all) = read() else {
            return kept;
        };
        // Cut short as Mango ended, its builder with it: nothing of it is later than now
        let mut cut = all.values_mut().filter(|kept| kept.unfinished && kept.ended.is_none()).peekable();
        if cut.peek().is_some() {
            cut.for_each(|kept| kept.ended = Some(now()));
            write(&all);
        }
        *kept = Some(all);
    }
    kept
}

/// What the file holds, `None` while another program keeps it. A damaged one is kept aside before it is written
/// again: taken for empty, it would let a build left unfinished pass for one that went through.
fn read() -> Option<HashMap<String, Kept>> {
    use crate::own_files::{read_json, set_aside, Held};
    let path = file();
    let (Held::Whole(values, _) | Held::FromCopy(values, _)) = read_json(&path).ok()? else {
        return Some(HashMap::new());
    };
    let (all, whole) = builds_in(values);
    if !whole {
        set_aside(&path);
    }
    Some(all)
}

/// Build by build: one that cannot be read costs none of the others (FIC-07). Then, whether all of them could.
fn builds_in(values: serde_json::Value) -> (HashMap<String, Kept>, bool) {
    crate::own_files::mend(values, &serde_json::json!({})).unwrap_or_default()
}

/// Changes what is kept of `game_id`, written down at once. A note lost costs an estimate, at worst
/// a game shown as still to prepare.
fn change(game_id: &str, how: impl FnOnce(&mut Kept)) {
    let mut kept = kept();
    let Some(all) = kept.as_mut() else {
        return;
    };
    let entry = all.entry(game_id.to_string()).or_default();
    how(entry);
    if *entry == Kept::default() {
        all.remove(game_id);
    }
    write(all);
}

fn write(all: &HashMap<String, Kept>) {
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
    change(game_id, |kept| {
        kept.before = Some((kept.unfinished, kept.ended));
        (kept.unfinished, kept.ended) = (true, None);
    });
}

/// It failed or was stopped, its game half built. Nothing to note of one whose program never started.
pub(super) fn fell_short(game_id: &str) {
    change(game_id, |kept| {
        if kept.before.take().is_some() {
            (kept.unfinished, kept.ended) = (true, Some(now()));
        }
    });
}

/// The builder of `game_id` went through, in `seconds`.
pub(super) fn went_through(game_id: &str, seconds: u64) {
    change(game_id, |kept| {
        (kept.unfinished, kept.ended, kept.before) = (false, None, None);
        kept.seconds = Some(seconds.max(1));
    });
}

/// The builder of `game_id` failed or was stopped before it touched its game: it is as the build before left it,
/// unfinished when that one was (P-2).
pub(super) fn left_as_it_was(game_id: &str) {
    change(game_id, |kept| {
        if let Some(before) = kept.before.take() {
            (kept.unfinished, kept.ended) = before;
        }
    });
}

/// Whether the last build of `game_id` began and never went through: stopped, failed, or cut short. Not once it was
/// built since by something else: `built`, the files that say so, are later then (P-3).
pub(crate) fn left_unfinished(game_id: &str, built: &[std::path::PathBuf]) -> bool {
    let kept = of(game_id);
    let later_than = |end: u64| {
        let made = |path: &std::path::PathBuf| std::fs::metadata(path).ok().and_then(|meta| meta.modified().ok());
        let made: Option<Vec<_>> = built.iter().map(made).collect();
        // A file system keeps a time to two seconds at worst
        let latest = made.and_then(|made| made.into_iter().max()).and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        latest.is_some_and(|at| at.as_secs() > end + 2)
    };
    kept.unfinished && !kept.ended.is_some_and(later_than)
}

/// The game `from` is known as `to` from now on (P-14).
pub(crate) fn adopt(from: &str, to: &str) {
    let had = of(from);
    if from != to && had != Kept::default() {
        change(to, |kept| *kept = had);
        change(from, |kept| *kept = Kept::default());
    }
}

/// The folder a `.nup` is being unpacked in for `game_id`, or none any more.
pub(super) fn unpacks_in(game_id: &str, folder: Option<&std::path::Path>) {
    change(game_id, |kept| kept.unpacking = folder.map(|folder| folder.to_string_lossy().into_owned()));
}

/// The folders unpacking was cut short in, as Mango ended.
pub(super) fn cut_unpackings() -> Vec<(String, std::path::PathBuf)> {
    let kept = kept();
    let all = kept.iter().flatten();
    all.filter_map(|(id, kept)| Some((id.clone(), kept.unpacking.as_ref()?.into()))).collect()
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
    fn one_build_that_cannot_be_read_costs_none_of_the_others() {
        // FIC-07: the game whose build was cut short passed for built
        let values = serde_json::json!({ "game-a": { "unfinished": true, "seconds": 600 }, "game-b": { "unfinished": null, "seconds": 120 }, "game-c": 3 });
        let (all, whole) = builds_in(values);
        assert!(!whole && all["game-a"].unfinished);
        assert_eq!((all["game-a"].seconds, all["game-b"].seconds), (Some(600), Some(120)));
        assert!(builds_in(serde_json::json!({})).1);
        assert!(!builds_in(serde_json::json!([1])).1);
    }

    #[test]
    fn a_build_that_never_went_through_is_remembered() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        let unfinished = |game: &str| left_unfinished(game, &[]);
        assert!(!unfinished(&game) && last_took(&game).is_none());
        began(&game);
        assert!(unfinished(&game));
        went_through(&game, 1520);
        assert!(!unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));

        // Failed before it touched anything: as it was
        began(&game);
        left_as_it_was(&game);
        assert!(!unfinished(&game));

        // Begun again and stopped: unfinished, and the time of the last one that went through stays
        began(&game);
        assert!(unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));
        // Read again from its file, as Mango starts
        *KEPT.lock().unwrap() = None;
        assert!(unfinished(&game));
        assert_eq!(last_took(&game), Some(1520));

        // P-2: another try that touches nothing, or whose program does not even start, does not make it whole
        began(&game);
        left_as_it_was(&game);
        assert!(unfinished(&game));
        left_as_it_was(&game);
        assert!(unfinished(&game));

        // P-14: known by another id, it is the same game
        let other = format!("{game}-moved");
        adopt(&game, &other);
        assert!(unfinished(&other) && !unfinished(&game) && last_took(&other) == Some(1520));
        adopt(&other, &game);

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
        assert!(left_unfinished(&game, &[]), "read with the mark of UTF-8");
        change(&game, |kept| *kept = Kept::default());
    }

    /// P-3, I-1: built since by the project's own setup, a game whose preparation failed in Mango plays.
    #[test]
    fn a_game_built_elsewhere_since_is_not_unfinished() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        let dir = std::env::temp_dir().join(format!("mango-built-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let built = [dir.join("game.exe"), dir.join("assets.bin")];
        let at = |path: &std::path::Path, seconds_ago: i64| {
            std::fs::write(path, b"x").unwrap();
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs((now() as i64 - seconds_ago) as u64);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
        };
        at(&built[0], 100);
        at(&built[1], 100);
        began(&game);
        assert!(left_unfinished(&game, &built), "its builder may be at work");
        fell_short(&game);
        assert!(left_unfinished(&game, &built), "what the cut build left");
        change(&game, |kept| kept.ended = Some(now() - 60));
        at(&built[0], 10);
        assert!(!left_unfinished(&game, &built), "made since");
        std::fs::remove_file(&built[1]).unwrap();
        assert!(left_unfinished(&game, &built), "not all of it");
        change(&game, |kept| *kept = Kept::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
