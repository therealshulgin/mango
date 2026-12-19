//! The preparations going on. One may take all the processor for an hour, and one that starts by
//! itself after an update is not always welcome: the player can stop it. It ends with Mango too,
//! rather than go on with nothing to show for it, once the player is asked.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// A preparation, by the game it builds.
struct Builder {
    game_id: String,
    /// The program it runs now: none before the first one, nor between two.
    pid: Option<u32>,
    stopped: bool,
}

static RUNNING: Mutex<Vec<Builder>> = Mutex::new(Vec::new());
/// The player has been told that closing Mango ends the preparation.
static WARNED: AtomicBool = AtomicBool::new(false);

fn running() -> MutexGuard<'static, Vec<Builder>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Held as long as a game is prepared, whatever programs that takes.
pub(super) struct Preparing {
    game_id: String,
    /// The game's own build runs: the time it has left is told. Not for Mango's steps before it,
    /// whose time says nothing of the build's.
    timed: AtomicBool,
    /// How long the build took the last time it went through, in seconds: 0 when it never did
    took_before: AtomicU64,
}

impl Preparing {
    pub(super) fn start(game_id: &str) -> Self {
        running().push(Builder { game_id: game_id.to_string(), pid: None, stopped: false });
        WARNED.store(false, Ordering::SeqCst);
        Preparing { game_id: game_id.to_string(), timed: AtomicBool::new(false), took_before: AtomicU64::new(0) }
    }

    pub(super) fn game_id(&self) -> &str {
        &self.game_id
    }

    /// The game's own build begins: from now on the time it has left is told, from how long it took
    /// the last time it went through.
    pub(super) fn time_the_build(&self, took_before: Option<u64>) {
        self.took_before.store(took_before.unwrap_or(0), Ordering::SeqCst);
        self.timed.store(true, Ordering::SeqCst);
    }

    /// Whether the time left is told, and how long the build took last time.
    pub(super) fn timing(&self) -> (bool, Option<u64>) {
        let before = self.took_before.load(Ordering::SeqCst);
        (self.timed.load(Ordering::SeqCst), (before > 0).then_some(before))
    }

    /// The program it runs from now on, none once it has ended: its number may then be another's.
    pub(super) fn runs(&self, pid: Option<u32>) {
        if let Some(builder) = running().iter_mut().find(|b| b.game_id == self.game_id) {
            builder.pid = pid;
        }
    }

    /// Whether the player stopped it.
    pub(super) fn stopped(&self) -> bool {
        running().iter().any(|b| b.game_id == self.game_id && b.stopped)
    }
}

impl Drop for Preparing {
    fn drop(&mut self) {
        running().retain(|b| b.game_id != self.game_id);
    }
}

/// Ends the preparation of `game_id`: its program and those it started, or before the next one. Its
/// game stays to prepare.
pub async fn stop_preparing(game_id: &str) -> Result<(), String> {
    let pid = {
        let mut running = running();
        let builder = running.iter_mut().find(|b| b.game_id == game_id).ok_or("NOT_RUNNING")?;
        builder.stopped = true;
        builder.pid
    };
    match pid {
        Some(pid) => crate::launcher::force_to_close(pid).await,
        None => Ok(()),
    }
}

/// A preparation is going on.
pub fn is_preparing() -> bool {
    !running().is_empty()
}

/// Whether Mango stays open for a preparation, the player to be asked. Once: closed again, it closes.
pub fn holds_mango_open() -> bool {
    is_preparing() && !WARNED.swap(true, Ordering::SeqCst)
}

/// The player let the preparation go on.
pub fn keep_preparing() {
    WARNED.store(false, Ordering::SeqCst);
}

/// Ends every preparation, as Mango closes.
pub fn stop_all() {
    // One between two programs starts no other (P-16)
    let left: Vec<u32> = running()
        .iter_mut()
        .filter_map(|builder| {
            builder.stopped = true;
            builder.pid
        })
        .collect();
    for pid in left {
        let _ = tauri::async_runtime::block_on(crate::launcher::force_to_close(pid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tokio::process::Command;

    #[tokio::test]
    async fn a_preparation_stops_with_the_programs_it_started() {
        // A script that waits for its compiler, as builders do
        let mut command = match cfg!(windows) {
            true => Command::new("cmd"),
            false => Command::new("sh"),
        };
        match cfg!(windows) {
            true => command.args(["/C", "ping -n 30 127.0.0.1 >nul & exit 0"]),
            false => command.args(["-c", "sleep 30; exit 0"]),
        };
        let mut child = command.kill_on_drop(true).spawn().unwrap();
        let game = format!("game-{}", uuid::Uuid::new_v4().simple());
        let builder = Preparing::start(&game);
        builder.runs(child.id());
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!builder.stopped());
        // Mango closed meanwhile: it asks once, and again if the player chose to wait
        assert!(is_preparing() && holds_mango_open() && !holds_mango_open());
        keep_preparing();
        assert!(holds_mango_open());

        let started = Instant::now();
        stop_preparing(&game).await.unwrap();
        let status = tokio::time::timeout(Duration::from_secs(10), child.wait()).await.expect("ended").unwrap();
        assert!(builder.stopped() && !status.success(), "{status}");
        assert!(started.elapsed() < Duration::from_secs(10));
        drop(builder);
        assert_eq!(stop_preparing(&game).await, Err("NOT_RUNNING".to_string()));

        // Between two programs, while files are put in place: it stops there, and Mango asks too
        let builder = Preparing::start(&game);
        assert!(is_preparing() && !builder.stopped());
        assert_eq!(stop_preparing(&game).await, Ok(()));
        assert!(builder.stopped());
    }
}
