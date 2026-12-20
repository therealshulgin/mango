//! The game a program leaves behind. Some projects' launchers start the game and end at once, and Wind
//! Waker HD starts again as the build its settings ask for: the game seemed over, its time was not counted and
//! nothing could stop it. A program of the game's folder that is left with a window is the game, followed
//! until it ends. One from elsewhere, as the browser a game opened, never is.

use crate::close::with_children;
use crate::front;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};

/// A program that ended before this long was a launcher more than a game: what it started may take as long
/// to show its window.
const LAUNCHER: Duration = Duration::from_secs(20);
const OPENS: Duration = Duration::from_secs(30);
/// One that lasted may leave a crash handler for a moment, or the game that its window started: the player set its
/// options for a while first, and the game takes seconds to show its own (REC-15).
const LEAVES: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(250);

/// A program, whose number goes to no other while this is, even once it has ended.
pub struct Held {
    pid: u32,
    handle: HANDLE,
    can_wait: bool,
}

// SAFETY: a handle is a number that any thread may use
unsafe impl Send for Held {}
// SAFETY: it is only asked questions
unsafe impl Sync for Held {}

impl Held {
    pub fn new(pid: u32) -> Option<Self> {
        // SAFETY: a question about a process, whose handle is closed when this goes.
        // Medium-integrity processes cannot open High-integrity (UAC-elevated) processes with
        // `PROCESS_SYNCHRONIZE`, so fall back to `PROCESS_QUERY_LIMITED_INFORMATION` alone.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if !handle.is_null() {
            return Some(Held { pid, handle, can_wait: true });
        }
        let query_only = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!query_only.is_null()).then_some(Held { pid, handle: query_only, can_wait: false })
    }

    fn running(&self) -> bool {
        if self.can_wait {
            // SAFETY: an open handle with PROCESS_SYNCHRONIZE
            return unsafe { WaitForSingleObject(self.handle, 0) == WAIT_TIMEOUT };
        }
        let mut code: u32 = 0;
        // SAFETY: an open handle with PROCESS_QUERY_LIMITED_INFORMATION
        unsafe { GetExitCodeProcess(self.handle, &mut code) != 0 && code == STILL_ACTIVE as u32 }
    }

    /// How it ended.
    fn code(&self) -> Option<i32> {
        let mut code: u32 = 0;
        // SAFETY: an open handle with PROCESS_QUERY_LIMITED_INFORMATION
        let read = unsafe { GetExitCodeProcess(self.handle, &mut code) };
        (read != 0).then_some(code as i32)
    }

    /// Where its file is.
    fn program(&self) -> Option<PathBuf> {
        let mut path = [0u16; 2048];
        let mut len = path.len() as u32;
        // SAFETY: an open handle, and a buffer given with its length, which comes back as the path's
        let read = unsafe { QueryFullProcessImageNameW(self.handle, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut len) };
        (read != 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..len as usize])))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: closed once
        unsafe { CloseHandle(self.handle) };
    }
}

/// True for a file somewhere in `folder`, whatever its capitals. Nothing is in no folder.
fn inside(file: &Path, folder: &Path) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    folder.is_absolute() && lower(file).starts_with(lower(folder))
}

/// The programs of the game's `folders` that `ended` started, or that those did, and that are still there.
fn left_by(ended: &Held, folders: &[&Path]) -> HashSet<u32> {
    let ours = |file: PathBuf| folders.iter().any(|folder| inside(&file, folder));
    let own = |&pid: &u32| pid != ended.pid && Held::new(pid).and_then(|p| p.program()).is_some_and(ours);
    with_children(ended.pid).into_iter().filter(own).collect()
}

/// The one with a window among those that `ended`, over after it `lived` this long, left behind.
async fn heir_of(ended: &Held, lived: Duration, folders: &[&Path]) -> Option<Held> {
    let wait = if lived < LAUNCHER { OPENS } else { LEAVES };
    let from = Instant::now();
    loop {
        let left = left_by(ended, folders);
        if left.is_empty() || from.elapsed() > wait {
            return None;
        }
        if let Some(heir) = front::shown_owner(&left) {
            return Held::new(heir);
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Follows the game that a program, over after it `lived` this long, left behind, if it did, until it
/// ends, and the one this leaves in its turn. `found` is told the number of each. What is left says how the last
/// one ended, and after how long: the launcher ended well, whatever became of the game (REC-15).
pub async fn follow(mut ended: Held, mut lived: Duration, folders: &[&Path], found: impl Fn(u32)) -> Option<(Option<i32>, Duration)> {
    let mut last = None;
    while let Some(heir) = heir_of(&ended, lived, folders).await {
        found(heir.pid);
        let from = Instant::now();
        while heir.running() {
            tokio::time::sleep(POLL).await;
        }
        last = Some((heir.code(), from.elapsed()));
        (ended, lived) = (heir, from.elapsed());
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    /// A program over at once, held as Mango holds it, which leaves a `ping` behind for a few seconds.
    async fn launcher() -> Held {
        let mut cmd = std::process::Command::new("cmd.exe");
        // 0x08000000: without a console of its own
        cmd.raw_arg("/C start \"\" /B ping -n 8 127.0.0.1 >NUL").creation_flags(0x0800_0000);
        let mut child = tokio::process::Command::from(cmd).spawn().unwrap();
        let held = Held::new(child.id().unwrap()).unwrap();
        // tokio forgets the program as soon as it has ended
        child.wait().await.unwrap();
        held
    }

    fn windows() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap())
    }

    #[tokio::test]
    async fn what_an_ended_program_left_is_found_in_the_games_folder_only() {
        let ended = launcher().await;
        assert!(!ended.running());
        let left = left_by(&ended, &[&windows()]);
        let names: Vec<_> = left.iter().filter_map(|&pid| Held::new(pid)?.program()).collect();
        assert!(names.iter().any(|name| name.to_string_lossy().to_lowercase().ends_with("ping.exe")), "{names:?}");
        assert!(!left.contains(&ended.pid) && !left.contains(&std::process::id()));
        // As the browser a game opened
        assert!(left_by(&ended, &[Path::new("C:\\Games\\Wind Waker HD")]).is_empty());
        // The player may keep what a recomp builds out of its folder
        assert!(!left_by(&ended, &[Path::new("C:\\Games\\Super Mario Odyssey"), &windows()]).is_empty());
        for pid in left {
            let _ = std::process::Command::new("taskkill.exe").args(["/PID", &pid.to_string(), "/F"]).creation_flags(0x0800_0000).output();
        }
    }

    #[tokio::test]
    async fn a_game_that_leaves_nothing_to_play_is_over() {
        // Nothing of its folder is left: over at once, although it did not last
        let from = Instant::now();
        let last = follow(launcher().await, Duration::ZERO, &[Path::new("C:\\Games\\Mario")], |_| panic!("not its own")).await;
        assert!(from.elapsed() < Duration::from_secs(3) && last.is_none());
        // Something is, without a window, as a crash handler: over with it, or after a moment
        let from = Instant::now();
        follow(launcher().await, LAUNCHER, &[&windows()], |_| panic!("it has no window")).await;
        assert!(from.elapsed() >= Duration::from_secs(3) && from.elapsed() < LEAVES + Duration::from_secs(3), "{:?}", from.elapsed());
    }

    #[test]
    fn a_folder_holds_its_files_whatever_their_capitals() {
        let folder = Path::new("F:\\Games\\Wind Waker HD");
        assert!(inside(Path::new("f:\\games\\wind waker hd\\data\\bin\\wwhd.exe"), folder));
        assert!(!inside(Path::new("F:\\Games\\Wind Waker HD 2\\wwhd.exe"), folder));
        assert!(!inside(Path::new("C:\\Program Files\\Mozilla Firefox\\firefox.exe"), folder));
        assert!(!inside(Path::new("C:\\Program Files\\Mozilla Firefox\\firefox.exe"), Path::new("")));
    }
}
