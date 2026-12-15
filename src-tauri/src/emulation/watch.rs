//! What Mango looks after while a game plays: Minus and Plus held together quit it. For its emulators,
//! Escape too, where they do not see to it; the taskbar stays behind them; and one that cannot start its
//! game does not stay there, unseen.

use super::engine::{EnginePin, CEMU, EDEN, LICHII};
use super::quit_combo::{Combo, Pads, HELD, PRESSED};
use crate::front;
use crate::guards::lock_recover;
use crate::launcher::{force_to_close, stop_game_process, AppState};
use std::time::{Duration, Instant};
use tauri::Manager;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};

const POLL: Duration = Duration::from_millis(16);
/// Often enough for buttons held longer, in a recomp.
const SLOW_POLL: Duration = Duration::from_millis(50);
/// Controllers plugged in during the game are found again this often.
const RESCAN: Duration = Duration::from_secs(2);
/// The game's window is looked at this often. The empty message it gets then keeps the taskbar behind.
const LOOK: Duration = Duration::from_secs(1);

/// An emulator that shows nothing this long after it was started has no game to show.
const SILENT: Duration = Duration::from_secs(40);
/// A second window, beside the game's as it starts, is a question or an error: nobody answers it with
/// a controller. Windows open and close as a game starts, never for this long.
const ASKING: Duration = Duration::from_secs(3);
const STARTING: Duration = Duration::from_secs(60);

/// Tells from its windows, counted each time Mango looks, that an emulator could not start its game.
#[derive(Default)]
struct Start {
    seen: bool,
    asking_since: Option<Duration>,
}

impl Start {
    /// `windows` are shown `after` this long.
    fn failed(&mut self, windows: usize, after: Duration) -> bool {
        self.seen |= windows > 0;
        if after > STARTING {
            return false;
        }
        if windows < 2 {
            self.asking_since = None;
            return !self.seen && after > SILENT;
        }
        after - *self.asking_since.get_or_insert(after) >= ASKING
    }
}

/// Escape pressed in the game `pid`. Cemu leaves full screen with it, and shows its menus.
fn escape_in(pid: u32) -> bool {
    // SAFETY: a question about a key
    let pressed = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } < 0;
    pressed && front::has_the_front(pid)
}

/// Looks after `game_id`, which `engine` plays, or a recomp without one, until it ends.
pub fn watch(app: tauri::AppHandle, game_id: String, engine: Option<&'static EnginePin>) {
    std::thread::spawn(move || {
        let mut pads = Pads::default();
        let mut combo = Combo::new(if engine.is_some() { PRESSED } else { HELD });
        let mut start = Start::default();
        let (mut scanned, mut looked) = (None::<Instant>, None::<Instant>);
        let mut window = None;
        loop {
            let running = lock_recover(&app.state::<AppState>().running).get(&game_id).map(|r| (r.pid, r.started_at, r.elevated));
            // Windows would ask for an administrator, which no controller answers
            let Some((pid, started, false)) = running else {
                break;
            };
            if let Some(engine) = engine.filter(|_| pid != 0 && looked.is_none_or(|at| at.elapsed() >= LOOK)) {
                looked = Some(Instant::now());
                front::keep_full_screen(&mut window, pid);
                // Switch emulators compile shaders and spawn brief Vulkan probes on startup,
                // so never kill them prematurely based on window count.
                let skip_start_check = engine.id == LICHII.id || engine.id == EDEN.id;
                if !skip_start_check && start.failed(front::windows_shown(pid), started.elapsed()) {
                    if let Some(r) = lock_recover(&app.state::<AppState>().running).get_mut(&game_id) {
                        r.failed = Some(format!("EMU_GAME_FAILED|{}", engine.name));
                    }
                    let _ = tauri::async_runtime::block_on(force_to_close(pid));
                    break;
                }
            }
            if scanned.is_none_or(|at| at.elapsed() >= RESCAN) {
                pads.rescan();
                scanned = Some(Instant::now());
            }
            let escape = engine.is_some_and(|engine| engine.id == CEMU.id) && pid != 0 && escape_in(pid);
            let pressed_for = combo.held(pads.both(), front::in_front(), Instant::now());
            // The controllers may be at another game's, left in front of this one
            if escape || pressed_for.is_some_and(|program| front::is_of(program, pid)) {
                let (app, id) = (app.clone(), game_id.clone());
                tauri::async_runtime::spawn(async move {
                    let _ = stop_game_process(&app, &id).await;
                });
                break;
            }
            std::thread::sleep(if engine.is_some() { POLL } else { SLOW_POLL });
        }
        pads.close();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emulator_that_cannot_start_its_game_is_told() {
        let seconds = Duration::from_secs;
        // Its window shows, then nothing is wrong, however long the game lasts
        let mut start = Start::default();
        assert!(!start.failed(0, seconds(2)) && !start.failed(1, seconds(3)) && !start.failed(1, seconds(90)));
        // Its window went for a moment, between two
        assert!(!start.failed(0, seconds(45)));
        // Nothing ever shown
        let mut start = Start::default();
        assert!(!start.failed(0, seconds(30)) && start.failed(0, seconds(41)));
        // A question beside the game's window, for a moment, then for good
        let mut start = Start::default();
        assert!(!start.failed(2, seconds(4)) && !start.failed(1, seconds(5)));
        assert!(!start.failed(2, seconds(6)) && !start.failed(2, seconds(8)) && start.failed(2, seconds(9)));
        // Once the game has started, the player is there to see it
        let mut start = Start::default();
        assert!(!start.failed(2, seconds(61)) && !start.failed(2, seconds(70)));
    }
}
