//! Stopping a game: asked as by the cross of its window, so that it writes its save, then forced
//! to when it does not answer. The prepare programs, which have no save, are forced to at once.

use super::{lock_recover, AppState};
use crate::emulation::library::{is_emulated, WIIU};
use crate::models::GameEntry;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// Ends a game and the programs it started, without asking them.
#[cfg(windows)]
pub(crate) async fn force_to_close(pid: u32) -> Result<(), String> {
    let mut tk = tokio::process::Command::new(crate::system::tool("taskkill.exe"));
    tk.kill_on_drop(true).args(["/PID", &pid.to_string(), "/T", "/F"]).creation_flags(0x08000000);
    let out = tk.output().await.map_err(|_| "STOP_REFUSED".to_string())?;
    // 128: there is no such program any more. One that hangs as it leaves is refused: it is ended without it
    match out.status.success() || out.status.code() == Some(128) || crate::close::end_now(pid) {
        true => Ok(()),
        false => Err(stop_failure(&out.stderr)),
    }
}

/// Ends a game and the programs it started, without asking them.
#[cfg(not(windows))]
pub(crate) async fn force_to_close(pid: u32) -> Result<(), String> {
    match crate::close::force_to_close(pid) {
        true => Ok(()),
        false => Err("STOP_REFUSED".into()),
    }
}

/// How long a game asked to close has to write its save, before it is forced to: 1.5 s cut a save
/// short on a slow disk, and lost it (R2-EXEC-07).
const CLOSE_GRACE: Duration = Duration::from_secs(15);

/// Cemu leaves in less than a second and has nothing to write then: its games keep their saves as they go.
/// Once in a while it hangs instead, on a picture that does not move any more.
const CEMU_GRACE: Duration = Duration::from_secs(5);

fn grace_of(state: &AppState, game_id: &str) -> Duration {
    let on_cemu = |game: &GameEntry| game.id == game_id && is_emulated(game) && game.platform == WIIU.platform;
    if lock_recover(&state.library).iter().any(on_cemu) { CEMU_GRACE } else { CLOSE_GRACE }
}

/// An emulator DLSS 5 ran in does not leave once its window is closed: NVIDIA's runtime holds it some fifteen seconds,
/// then it crashes. Its saves and settings are written as its window goes. Seen in the five emulators: its windows are
/// destroyed, then it does nothing at all. In that state for this long, it is over.
#[cfg(windows)]
const HELD: Duration = Duration::from_secs(3);
/// The processor time a program that does nothing may still take meanwhile.
#[cfg(windows)]
const NOTHING: Duration = Duration::from_millis(60);

/// Since when a program that had shown a window has none left and does nothing, and the processor time it had taken
/// then. One whose window is only hidden is alive, and one at work may be writing a save (G-6).
#[cfg(windows)]
#[derive(Default)]
struct Held {
    shown: bool,
    since: Option<(Instant, Duration)>,
}

#[cfg(windows)]
impl Held {
    /// Looked at now and then: whether it has been so for `HELD`.
    fn is_over(&mut self, there: crate::close::Presence, now: Instant) -> bool {
        self.shown |= there.shown;
        if !self.shown || there.window {
            self.since = None;
            return false;
        }
        match self.since {
            Some((since, cpu)) if there.cpu.saturating_sub(cpu) <= NOTHING => now.duration_since(since) >= HELD,
            _ => {
                self.since = Some((now, there.cpu));
                false
            }
        }
    }
}

/// Waits for the end of an emulator DLSS 5 runs in, however it is left: ended once nothing is left of it but what
/// NVIDIA's runtime holds. `ending` is told before: what ends it is Mango, not a fault.
#[cfg(windows)]
pub(super) async fn until_over(
    child: &mut tokio::process::Child,
    pid: u32,
    ending: impl FnOnce(),
) -> std::io::Result<std::process::ExitStatus> {
    let mut held = Held::default();
    loop {
        tokio::select! {
            status = child.wait() => return status,
            () = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
        if held.is_over(crate::close::presence(pid), Instant::now()) {
            ending();
            let _ = force_to_close(pid).await;
            return child.wait().await;
        }
    }
}

/// Asked to close again after this long (the interface has said by then that the game is closing),
/// it is forced to at once. Sooner, it is a double click.
const FORCE_AFTER: Duration = Duration::from_millis(1500);

pub async fn stop_game_process(app: &AppHandle, game_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let target = {
        let mut running = lock_recover(&state.running);
        running.get_mut(game_id).map(|r| {
            let asked = r.asked_to_close;
            if r.pid != 0 && asked.is_none() {
                r.asked_to_close = Some(Instant::now());
            }
            (r.pid, r.elevated, asked)
        })
    };
    let Some((pid, elevated, asked)) = target else {
        return Err("NOT_RUNNING".into());
    };
    // Only Windows starts a game as administrator
    #[cfg(not(windows))]
    let _ = elevated;
    if pid == 0 {
        return Err("GAME_STARTING".into());
    }
    if asked.is_some_and(|at| at.elapsed() < FORCE_AFTER) {
        return Ok(());
    }

    // Started as administrator: UIPI blocks an unelevated `WM_CLOSE`, so an elevated helper asks
    // the game's windows to close first and waits for it to write its save before forcing (R2-EXEC-07).
    // A second Stop after `FORCE_AFTER` forces immediately.
    #[cfg(windows)]
    if elevated {
        let res = if asked.is_none() {
            super::elevated::close_elevated(&state, game_id, pid, grace_of(&state, game_id)).await
        } else {
            super::elevated::kill_elevated(&state, game_id, pid).await
        };
        if asked.is_none() && res.as_ref().is_err_and(|e| e == "UAC_CANCELLED") {
            if let Some(r) = lock_recover(&state.running).get_mut(game_id) {
                r.asked_to_close = None;
            }
        }
        return res;
    }

    // 1. Asked as by its own cross, so that it writes its save and its settings
    if asked.is_none() && crate::close::ask_to_close(pid) {
        let until = Instant::now() + grace_of(&state, game_id);
        while Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if !lock_recover(&state.running).contains_key(game_id) {
                return Ok(());
            }
        }
    }

    // 2. Forced to, with the programs it started
    let forced = force_to_close(pid).await;
    if forced.is_ok() || !lock_recover(&state.running).contains_key(game_id) {
        return Ok(());
    }
    forced
}

/// Why a game could not be stopped: what the system said, on one line, or nothing to add.
#[cfg(windows)]
pub(super) fn stop_failure(stderr: &[u8]) -> String {
    let said = String::from_utf8_lossy(stderr).trim().replace(['\r', '\n'], " ");
    if said.is_empty() {
        "STOP_REFUSED".into()
    } else {
        format!("STOP_FAILED|{}", said)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The window of an emulator comes a while after it starts, goes and comes back as the game takes the screen, then
    /// goes for good. It is over once nothing is left of it: neither a window, shown or put away, nor any work (G-6).
    #[test]
    fn an_emulator_is_over_once_it_has_no_window_left_and_does_nothing() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let there = |shown: bool, window: bool, cpu: u64| crate::close::Presence { shown, window, cpu: Duration::from_millis(cpu) };
        let mut held = Held::default();
        assert!(!held.is_over(there(false, false, 10), at(0)) && !held.is_over(there(false, false, 10), at(60_000)), "not shown yet: it loads");
        assert!(!held.is_over(there(true, true, 9_000), at(61_000)));
        assert!(!held.is_over(there(false, false, 9_000), at(62_000)) && !held.is_over(there(false, false, 9_000), at(64_500)));
        assert!(!held.is_over(there(true, true, 9_100), at(64_900)), "back, full screen");
        // Put away by another program, or a game that goes on without a window: alive
        for ms in (70_000..80_000).step_by(500) {
            assert!(!held.is_over(there(false, true, 9_100), at(ms)), "hidden");
        }
        for (n, ms) in (80_000..90_000).step_by(500).enumerate() {
            assert!(!held.is_over(there(false, false, 10_000 + 100 * n as u64), at(ms)), "at work");
        }
        assert!(!held.is_over(there(false, false, 20_000), at(90_000)) && !held.is_over(there(false, false, 20_010), at(92_900)));
        assert!(held.is_over(there(false, false, 20_010), at(93_000)));
    }
}
