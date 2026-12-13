//! Gives a game the front of the screen once its window shows.
//!
//! Windows lets a program Mango started come to the front, unless the player touched the mouse or
//! the keyboard in Mango while the game loaded: its window then opens behind Mango, or before it
//! without the keyboard, which Mango keeps. Mango, still in front, has the right to hand it over.
//! A player who went to another program meanwhile is left there.

use crate::close::with_children;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, WM_NULL,
};

/// A game may take this long to show its window: an emulator reads its game first.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
/// Its window may be made again, or grow to the whole screen, for a moment after it shows: the front
/// went back to Mango, once, as Dolphin did.
const SETTLES: Duration = Duration::from_secs(4);
const TRIES: u32 = 15;

/// Who has the front of the screen, as the game's window shows.
#[derive(Debug, PartialEq, Eq)]
enum Front {
    /// Nobody, for the moment between two windows.
    Nobody,
    Mango,
    Game,
    Other,
}

fn front_of(foreground: Option<u32>, mango: u32, game: &HashSet<u32>) -> Front {
    match foreground {
        None => Front::Nobody,
        Some(pid) if pid == mango => Front::Mango,
        Some(pid) if game.contains(&pid) => Front::Game,
        Some(_) => Front::Other,
    }
}

/// The program that owns `window`, if there is one.
fn owner(window: HWND) -> Option<u32> {
    if window.is_null() {
        return None;
    }
    let mut pid = 0;
    // SAFETY: a window's number; one closed meanwhile only makes the call fail
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (pid != 0).then_some(pid)
}

/// The biggest window `game` shows.
fn window_of(game: &HashSet<u32>) -> Option<HWND> {
    shown_by(game).into_iter().max_by_key(|&(area, _)| area).map(|(_, window)| window)
}

/// The windows `game` shows, each with its size: not its console, nor one too small to play in.
fn shown_by(game: &HashSet<u32>) -> Vec<(i64, HWND)> {
    struct Search<'a> {
        game: &'a HashSet<u32>,
        found: Vec<(i64, HWND)>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the `Search` below, alive while `EnumWindows` runs
        let search = unsafe { &mut *(search as *mut Search) };
        // SAFETY: a window Windows just named, and a rectangle to fill in
        unsafe {
            let shown = IsWindowVisible(window) != 0 && IsIconic(window) == 0;
            let mut rect: RECT = std::mem::zeroed();
            if shown
                && owner(window).is_some_and(|pid| search.game.contains(&pid))
                && !crate::close::is_console(window)
                && GetWindowRect(window, &mut rect) != 0
            {
                let area = i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top);
                if area >= 200 * 150 {
                    search.found.push((area, window));
                }
            }
        }
        1
    }
    let mut search = Search { game, found: Vec::new() };
    // SAFETY: `look` gets back the pointer given here, and nothing keeps it
    unsafe { EnumWindows(Some(look), &mut search as *mut Search as LPARAM) };
    search.found
}

/// Sends an empty message to the window of the game `pid`, found in `window` from one call to the
/// next. Windows takes a full-screen game whose window gets no message for a few seconds for one
/// that is over: every 7 seconds, it put the taskbar over an ares game for a frame. ares reads its
/// controllers without any message, so it got none while nobody touched the mouse.
pub fn keep_full_screen(window: &mut Option<HWND>, pid: u32) {
    // SAFETY: a question about a window that may be gone
    let known = window.filter(|&w| unsafe { IsWindow(w) } != 0);
    *window = known.or_else(|| window_of(&with_children(pid)));
    if let Some(w) = *window {
        // SAFETY: WM_NULL does nothing in any window
        unsafe { PostMessageW(w, WM_NULL, 0, 0) };
    }
}

/// How many windows the game `pid` shows, its console and the smallest left out.
pub fn windows_shown(pid: u32) -> usize {
    shown_by(&with_children(pid)).len()
}

/// Once the window of the game `pid` started shows, gives it the front if Mango still has it, and
/// again if Mango gets it back while the window settles.
pub fn hand_over(pid: u32) {
    std::thread::spawn(move || {
        let mango = std::process::id();
        let started = Instant::now();
        let mut shown: Option<Instant> = None;
        let mut tries = 0;
        while shown.map_or(started.elapsed() < WAIT, |at| at.elapsed() < SETTLES) {
            std::thread::sleep(POLL);
            let game = with_children(pid);
            let Some(window) = window_of(&game) else {
                continue;
            };
            shown.get_or_insert_with(Instant::now);
            // SAFETY: a question with no argument
            let foreground = owner(unsafe { GetForegroundWindow() });
            match front_of(foreground, mango, &game) {
                Front::Nobody | Front::Game => continue,
                Front::Other => return,
                Front::Mango if tries >= TRIES => return,
                Front::Mango => {
                    tries += 1;
                    // SAFETY: the game's own window; Mango, in front, may give its place
                    unsafe {
                        BringWindowToTop(window);
                        SetForegroundWindow(window);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mango_gives_its_place() {
        let game = HashSet::from([40, 41]);
        assert_eq!(front_of(Some(7), 7, &game), Front::Mango);
        assert_eq!(front_of(Some(41), 7, &game), Front::Game); // the game a launcher started
        assert_eq!(front_of(Some(99), 7, &game), Front::Other); // the player went elsewhere
        assert_eq!(front_of(None, 7, &game), Front::Nobody);
    }

    #[test]
    fn a_program_without_a_window_shows_none() {
        use std::os::windows::process::CommandExt;
        let mut quiet = std::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 3 127.0.0.1 >NUL"])
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(window_of(&with_children(quiet.id())).is_none());
        let _ = quiet.kill();
        let _ = quiet.wait();
    }
}
