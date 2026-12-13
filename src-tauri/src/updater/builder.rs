//! The prepare programs running now. A preparation may take all the processor for an hour, and one
//! that starts by itself after an update is not always welcome: the player can stop it. It ends
//! with Mango too, rather than go on with nothing to show for it, once the player is asked.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

/// A prepare program, by the game it builds.
struct Builder {
    game_id: String,
    pid: u32,
    stopped: bool,
}

static RUNNING: Mutex<Vec<Builder>> = Mutex::new(Vec::new());
/// The player has been told that closing Mango ends the preparation.
static WARNED: AtomicBool = AtomicBool::new(false);

fn running() -> MutexGuard<'static, Vec<Builder>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Held as long as a prepare program runs.
pub(super) struct Watched {
    pid: u32,
}

impl Watched {
    pub(super) fn new(game_id: &str, pid: u32) -> Self {
        running().push(Builder { game_id: game_id.to_string(), pid, stopped: false });
        WARNED.store(false, Ordering::SeqCst);
        Watched { pid }
    }

    /// Whether the player stopped it.
    pub(super) fn stopped(&self) -> bool {
        running().iter().any(|b| b.pid == self.pid && b.stopped)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        running().retain(|b| b.pid != self.pid);
    }
}

/// Ends the prepare program of `game_id`, and those it started. Its game stays to prepare.
pub async fn stop_preparing(game_id: &str) -> Result<(), String> {
    let pid = {
        let mut running = running();
        let builder = running.iter_mut().find(|b| b.game_id == game_id).ok_or("NOT_RUNNING")?;
        builder.stopped = true;
        builder.pid
    };
    crate::launcher::force_to_close(pid).await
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
    let left: Vec<u32> = running().iter().map(|builder| builder.pid).collect();
    for pid in left {
        let _ = tauri::async_runtime::block_on(crate::launcher::force_to_close(pid));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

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
        let builder = Watched::new(&game, child.id().unwrap());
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
    }
}
