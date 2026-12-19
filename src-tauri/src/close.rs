//! Asks a game to close, as the cross of its window does: it writes its save, then ends.
//!
//! `taskkill` without `/F` was there for that, but it gives up as soon as one program of the tree
//! has no window (a console host, a crash handler): nothing was asked of the game, and it was
//! killed in the middle of a save.

use std::collections::HashSet;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HWND, INVALID_HANDLE_VALUE, LPARAM, RECT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};

/// Asks every window of the game, or of a program it started, to close. False when it has none:
/// there is nobody to ask. Its console is left alone: closing one ends the game on the spot.
pub fn ask_to_close(pid: u32) -> bool {
    struct Search {
        game: HashSet<u32>,
        asked: bool,
    }
    unsafe extern "system" fn ask(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the `Search` below, alive while `EnumWindows` runs
        let search = unsafe { &mut *(search as *mut Search) };
        let mut owner = 0;
        // SAFETY: a window Windows just named; one closed meanwhile only makes the calls fail
        unsafe {
            GetWindowThreadProcessId(window, &mut owner);
            if search.game.contains(&owner) && IsWindowVisible(window) != 0 && !is_console(window) {
                search.asked |= PostMessageW(window, WM_CLOSE, 0, 0) != 0;
            }
        }
        1
    }
    let mut search = Search { game: with_children(pid), asked: false };
    // SAFETY: `ask` gets back the pointer given here, and nothing keeps it
    unsafe { EnumWindows(Some(ask), &mut search as *mut Search as LPARAM) };
    search.asked
}

/// Ends one program on the spot. `taskkill` gives up on one that is leaving already and hangs there: it says that no
/// such program runs.
pub(crate) fn end_now(pid: u32) -> bool {
    // SAFETY: a handle closed below
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if process.is_null() {
            return false;
        }
        let ended = TerminateProcess(process, 1) != 0;
        CloseHandle(process);
        ended
    }
}

/// What there is of a program, the ones it started with it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Presence {
    /// It shows a window, its console aside. A minimized one counts.
    pub shown: bool,
    /// It has a window, shown or not: one put away by a tray or a virtual desktops tool is only hidden.
    pub window: bool,
    /// The processor time it took since it started.
    pub cpu: std::time::Duration,
}

pub(crate) fn presence(pid: u32) -> Presence {
    let programs = with_children(pid);
    let (shown, window) = windows_of(&programs);
    Presence { shown, window, cpu: programs.iter().filter_map(|&pid| cpu_time(pid)).sum() }
}

/// Whether these programs show a window, and whether they have one at all: those Windows gives each program for its
/// own use (an input method's) have no size.
fn windows_of(programs: &HashSet<u32>) -> (bool, bool) {
    struct Search<'a> {
        programs: &'a HashSet<u32>,
        shown: bool,
        any: bool,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the `Search` below, alive while `EnumWindows` runs
        let search = unsafe { &mut *(search as *mut Search) };
        let mut owner = 0;
        // SAFETY: a window Windows just named; one closed meanwhile only makes the calls fail, and a rectangle to fill
        unsafe {
            GetWindowThreadProcessId(window, &mut owner);
            if !search.programs.contains(&owner) || is_console(window) {
                return 1;
            }
            let mut place: RECT = std::mem::zeroed();
            let sized = GetWindowRect(window, &mut place) != 0 && place.right - place.left > 1 && place.bottom - place.top > 1;
            let shown = IsWindowVisible(window) != 0;
            search.shown |= shown;
            search.any |= shown || sized;
        }
        1
    }
    let mut search = Search { programs, shown: false, any: false };
    // SAFETY: `look` gets back the pointer given here, and nothing keeps it
    unsafe { EnumWindows(Some(look), &mut search as *mut Search as LPARAM) };
    (search.shown, search.any)
}

/// A recomp may log in a console beside its window.
pub(crate) fn is_console(window: HWND) -> bool {
    let mut name = [0u16; 32];
    // SAFETY: a buffer given with its length; the name is cut to it
    let len = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..len.max(0) as usize]) == "ConsoleWindowClass"
}

/// `root` and the programs it started, theirs included. Windows gives the number of a program that
/// ended to another one: a child is always younger than its parent.
pub(crate) fn with_children(root: u32) -> HashSet<u32> {
    let parents = parents();
    let mut tree = HashSet::from([root]);
    let mut left = vec![root];
    while let Some(parent) = left.pop() {
        let born = started_at(parent);
        for &(child, _) in parents.iter().filter(|&&(_, p)| p == parent) {
            if started_at(child) >= born && born.is_some() && tree.insert(child) {
                left.push(child);
            }
        }
    }
    tree
}

/// Every program running, with the one that started it.
fn parents() -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    // SAFETY: a snapshot closed below, and an entry whose size is set as asked
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    found
}

/// The processor time a program took since it started.
fn cpu_time(pid: u32) -> Option<std::time::Duration> {
    // SAFETY: a handle closed below, and four times to fill in
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let [mut born, mut ended, mut kernel, mut user]: [FILETIME; 4] = std::mem::zeroed();
        let read = GetProcessTimes(process, &mut born, &mut ended, &mut kernel, &mut user) != 0;
        CloseHandle(process);
        let hundreds_of_ns = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        read.then(|| std::time::Duration::from_nanos((hundreds_of_ns(kernel) + hundreds_of_ns(user)).saturating_mul(100)))
    }
}

/// When a program started, in Windows' own count.
fn started_at(pid: u32) -> Option<u64> {
    // SAFETY: a handle closed below, and four times to fill in
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let [mut born, mut ended, mut kernel, mut user]: [FILETIME; 4] = std::mem::zeroed();
        let read = GetProcessTimes(process, &mut born, &mut ended, &mut kernel, &mut user) != 0;
        CloseHandle(process);
        read.then_some(u64::from(born.dwHighDateTime) << 32 | u64::from(born.dwLowDateTime))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn the_programs_a_game_started_are_its_own() {
        // A launcher that opens the game: the window is the game's, not the launcher's
        let mut launcher = std::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 20 127.0.0.1 >NUL"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let mut tree = HashSet::new();
        for _ in 0..50 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            tree = with_children(launcher.id());
            if tree.len() >= 2 {
                break;
            }
        }
        assert!(tree.contains(&launcher.id()) && tree.len() >= 2, "{tree:?}");
        assert!(!tree.contains(&std::process::id()), "never the one that started it");
        // None of them has a window: nobody to ask
        assert!(!ask_to_close(launcher.id()));
        let there = presence(launcher.id());
        assert!(!there.shown && !there.window, "{there:?}");
        for pid in tree {
            assert!(end_now(pid), "ended on the spot");
        }
        assert!(!launcher.wait().unwrap().success());
    }
}
