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
    // 128: there is no such program any more
    match out.status.success() || out.status.code() == Some(128) {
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
