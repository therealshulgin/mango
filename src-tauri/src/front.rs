//! Gives a game the front of the screen once its window shows.
//!
//! Windows lets a program Mango started come to the front, unless the player touched the mouse or
//! the keyboard in Mango while the game loaded: its window then opens behind Mango, or before it
//! without the keyboard, which Mango keeps. A notification that passes in front as the game opens has
//! the same effect. Mango, still in front, hands it over. A player who went to another program
//! meanwhile, or came back to Mango, is left there.
//!
//! Started by a game's shortcut, Mango has no window (`backstage`): the game takes the place of whoever was
//! in front then, the desktop or another launcher.

use crate::close::with_children;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_MOUSE, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RBUTTON, VK_RWIN, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindowAsync, SW_RESTORE, WM_NULL,
};

/// A game may take this long to show its window: an emulator reads its game first.
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
/// Its window may be made again, or grow to the whole screen, for a moment after it shows: looked at
/// closely then, and now and then while the game loads. The front went back to Mango, once with Dolphin
/// and once with Cemu.
const SETTLES: Duration = Duration::from_secs(4);
const LOADS: Duration = Duration::from_secs(30);
const NOW_AND_THEN: Duration = Duration::from_millis(500);
/// Mango got the front back as many times: it is meant to have it.
const TIMES: u32 = 15;

/// Who has the front of the screen, as the game's window shows.
#[derive(Debug, PartialEq, Eq)]
enum Front {
    /// Nobody, for the moment between two windows.
    Nobody,
    /// The one the game was started from, whose place it takes.
    Starter,
    Game,
    Other,
}

/// `starter` is Mango, or who was in front when a shortcut was used: nobody, for the desktop.
fn front_of(foreground: Option<u32>, starter: Option<u32>, game: &HashSet<u32>) -> Front {
    match foreground {
        Some(pid) if game.contains(&pid) => Front::Game,
        front if front == starter => Front::Starter,
        None => Front::Nobody,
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

/// Which of these programs shows the biggest window.
pub fn shown_owner(programs: &HashSet<u32>) -> Option<u32> {
    owner(window_of(programs)?)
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

/// A window of `game` the player put away in the taskbar.
fn put_away_by(game: &HashSet<u32>) -> Option<HWND> {
    struct Search<'a> {
        game: &'a HashSet<u32>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the `Search` below, alive while `EnumWindows` runs
        let search = unsafe { &mut *(search as *mut Search) };
        // SAFETY: questions about a window Windows just named
        let away = unsafe { IsWindowVisible(window) != 0 && IsIconic(window) != 0 };
        if away && owner(window).is_some_and(|pid| search.game.contains(&pid)) && !crate::close::is_console(window) {
            search.found = Some(window);
        }
        BOOL::from(search.found.is_none())
    }
    let mut search = Search { game, found: None };
    // SAFETY: `look` gets back the pointer given here, and nothing keeps it
    unsafe { EnumWindows(Some(look), &mut search as *mut Search as LPARAM) };
    search.found
}

/// How many windows the game `pid` shows, its console and the smallest left out.
pub fn windows_shown(pid: u32) -> usize {
    shown_by(&with_children(pid)).len()
}

/// True while the game `pid` has the keyboard.
pub fn has_the_front(pid: u32) -> bool {
    in_front().is_some_and(|front| is_of(front, pid))
}

/// The program in front, when there is one. Windows' own taskbar, switcher and Game Bar are none: they pass
/// in front of what the player is at.
pub fn in_front() -> Option<u32> {
    // SAFETY: questions with no argument
    let (front, shell) = unsafe { (GetForegroundWindow(), GetShellWindow()) };
    owner(front).filter(|&program| owner(shell) != Some(program))
}

/// `program` is the game `pid`, or one it started.
pub fn is_of(program: u32, pid: u32) -> bool {
    program == pid || with_children(pid).contains(&program)
}

/// The player clicked, or pressed what leads to another window, since this was last asked.
fn player_moved() -> bool {
    let keys = [VK_LBUTTON, VK_RBUTTON, VK_MENU, VK_TAB, VK_LWIN, VK_RWIN];
    // Every key is asked about: each answer tells what happened since the one before
    // SAFETY: questions about keys
    let pressed = keys.map(|key| unsafe { GetAsyncKeyState(i32::from(key)) } & (0x8001_u16 as i16) != 0);
    pressed.contains(&true)
}

/// Windows lets the program that had the last key or click choose who is in front, and no other, its own
/// window in front or not. After a game played from the keyboard that program is gone, and a controller
/// gives none: the next game stayed behind Mango. A mouse that moves by nothing makes it Mango.
fn take_the_last_input() {
    // SAFETY: one input, of numbers, its size given
    unsafe {
        let mut nothing: INPUT = std::mem::zeroed();
        nothing.r#type = INPUT_MOUSE;
        SendInput(1, &nothing, size_of::<INPUT>() as i32);
    }
}

/// Puts `window` in front of the others. Mango may do so while it has the front, or the last input.
fn give_the_front(window: HWND) -> bool {
    take_the_last_input();
    // SAFETY: a window's number; one closed meanwhile only makes the calls fail
    unsafe {
        BringWindowToTop(window);
        SetForegroundWindow(window) != 0
    }
}

/// Brings the game `pid`, already on, back to the front: its shortcut was used again.
pub fn bring(pid: u32) {
    let game = with_children(pid);
    let Some(window) = window_of(&game).or_else(|| put_away_by(&game)) else {
        return;
    };
    // SAFETY: as above
    if unsafe { IsIconic(window) } != 0 {
        unsafe { ShowWindowAsync(window, SW_RESTORE) };
    }
    give_the_front(window);
}

/// Lets the game `pid` just started come to the front, gives it the front once its window shows if Mango
/// still has it, and again if Mango gets it back while the game loads, unless the player went there.
pub fn hand_over(pid: u32) {
    let starter = match crate::backstage::is_unseen() {
        true => in_front(),
        false => Some(std::process::id()),
    };
    if in_front() == starter {
        take_the_last_input();
        // SAFETY: a program's number; one that is gone only makes the call fail
        unsafe { AllowSetForegroundWindow(pid) };
    }
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut shown: Option<Instant> = None;
        let mut times = 0;
        while shown.map_or(started.elapsed() < WAIT, |at| at.elapsed() < LOADS) {
            let settled = shown.is_some_and(|at| at.elapsed() > SETTLES);
            std::thread::sleep(if settled { NOW_AND_THEN } else { POLL });
            let game = with_children(pid);
            let Some(window) = window_of(&game) else {
                continue;
            };
            let moved = player_moved();
            if shown.is_none() {
                // What started the game was pressed before
                shown = Some(Instant::now());
            } else if moved {
                return;
            }
            match front_of(in_front(), starter, &game) {
                Front::Nobody | Front::Game | Front::Other => continue,
                Front::Starter if times >= TIMES => return,
                Front::Starter => times += u32::from(give_the_front(window)),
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
        let front = |foreground| front_of(foreground, Some(7), &game);
        assert_eq!(front(Some(7)), Front::Starter);
        assert_eq!(front(Some(41)), Front::Game); // the game a launcher started
        assert_eq!(front(Some(99)), Front::Other); // the player went elsewhere
        assert_eq!(front(None), Front::Nobody);
    }

    #[test]
    fn a_shortcut_s_game_takes_the_place_of_who_was_in_front() {
        let game = HashSet::from([40, 41]);
        // The desktop, where Windows' own shell is nobody
        assert_eq!(front_of(None, None, &game), Front::Starter);
        assert_eq!(front_of(Some(40), None, &game), Front::Game);
        assert_eq!(front_of(Some(99), None, &game), Front::Other); // the player went elsewhere
        // Another launcher
        assert_eq!(front_of(Some(99), Some(99), &game), Front::Starter);
        assert_eq!(front_of(None, Some(99), &game), Front::Nobody);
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
