//! Asks a game to close on Linux, with the signal a session sends its programs when it ends. SDL,
//! which nearly every recomp is made with, takes it for the cross of the window: the game writes
//! its save, then ends.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

/// A program running, as `/proc/<pid>/stat` tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Process {
    pid: u32,
    parent: u32,
    group: u32,
    /// When it started, in the system's own count.
    born: u64,
}

/// Asks the game, and the programs it started, to close. False when there is nobody to ask.
pub fn ask_to_close(pid: u32) -> bool {
    let running = running();
    let game = game_of(pid, &running);
    let waits_for = |pid: u32| {
        (runs_a_script(pid) || is_gamescope_wrapper(pid))
            && game.iter().any(|child| running[child].parent == pid)
    };
    // A script or Gamescope wrapper that waits for its game ends with it: ended before, the game
    // would be torn down or taken for over while still flushing its save.
    let asked = game.iter().copied().filter(|&pid| !waits_for(pid) && !is_appimage_runtime(pid));
    send(asked, libc::SIGTERM)
}

/// True while any child or process-group descendant of `root` is still alive on Linux.
pub fn has_descendants(pid: u32) -> bool {
    if pid <= 1 {
        return false;
    }
    let running = running();
    !game_of(pid, &running).is_empty()
}

/// Ends the game, and the programs it started, without asking. The runtime of its AppImage leaves by
/// itself after them, its files put away; alone, it is still unpacking them, and is ended too.
pub fn force_to_close(pid: u32) -> bool {
    let (runtime, game): (Vec<u32>, Vec<u32>) =
        game_of(pid, &running()).into_iter().partition(|&pid| is_appimage_runtime(pid));
    send(game.into_iter(), libc::SIGKILL) || send(runtime.into_iter(), libc::SIGKILL)
}

fn send(to: impl Iterator<Item = u32>, signal: i32) -> bool {
    let mut sent = false;
    for pid in to.filter(|&pid| pid > 1) {
        // SAFETY: a program's number and a signal; one that ended meanwhile only makes it fail
        sent |= unsafe { libc::kill(pid as i32, signal) } == 0;
    }
    sent
}

/// The program a process runs, whatever name it goes by.
fn program_of(pid: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The runtime of an AppImage keeps its files there for the game, and leaves after it: ended
/// first, it would take them away while the game writes its save.
fn is_appimage_runtime(pid: u32) -> bool {
    program_of(pid).is_some_and(|exe| exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage")))
}

/// True when `pid` is a `gamescope` compositor wrapper around the actual game process.
fn is_gamescope_wrapper(pid: u32) -> bool {
    program_of(pid)
        .and_then(|exe| exe.file_name().map(|n| n.to_string_lossy().into_owned()))
        .is_some_and(|name| name == "gamescope")
}

/// A script goes by its own name (`Run.sh`): the shell that reads it is told by its program.
fn runs_a_script(pid: u32) -> bool {
    let name = program_of(pid).and_then(|exe| exe.file_name().map(|n| n.to_string_lossy().into_owned()));
    name.is_some_and(|name| {
        ["sh", "bash", "dash", "zsh", "busybox"].contains(&name.as_str()) || name.starts_with("python")
    })
}

/// Every program running, by its number.
fn running() -> HashMap<u32, Process> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|e| parse(&fs::read_to_string(e.path().join("stat")).ok()?))
        .map(|process| (process.pid, process))
        .collect()
}

/// `1234 (My game (x)) S 1200 1234 ...`: a name may hold spaces and brackets, the last one closes it.
/// `None` for a program that is over, and only waits for its parent to ask: a signal "reached" it, and
/// the runtime of an AppImage still unpacking was never ended.
fn parse(stat: &str) -> Option<Process> {
    let (pid, rest) = stat.split_once(" (")?;
    let (_name, rest) = rest.rsplit_once(") ")?;
    // From the state, the third field: the parent is the 4th, the group the 5th, the start the 22nd
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if matches!(fields.first(), Some(&"Z" | &"X" | &"x")) {
        return None;
    }
    let number = |field: usize| fields.get(field - 3)?.parse::<u64>().ok();
    Some(Process {
        pid: pid.trim().parse().ok()?,
        parent: number(4)? as u32,
        group: number(5)? as u32,
        born: number(22)?,
    })
}

/// `root` and the programs it started, theirs included, and those of the group Mango gave it,
/// whose parent may have ended. A number given again to another program is not followed: a child is
/// never older than its parent.
fn game_of(root: u32, running: &HashMap<u32, Process>) -> HashSet<u32> {
    let mut tree: HashSet<u32> = running.values().filter(|p| p.group == root).map(|p| p.pid).collect();
    if running.contains_key(&root) {
        tree.insert(root);
    }
    let mut left: Vec<u32> = tree.iter().copied().collect();
    while let Some(parent) = left.pop() {
        for child in running.values().filter(|p| p.parent == parent && p.born >= running[&parent].born) {
            if tree.insert(child.pid) {
                left.push(child.pid);
            }
        }
    }
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn a_program_is_read_whatever_its_name() {
        let stat = "4242 (My game (x) 2) S 4000 4100 4100 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 987654 1000 2\n";
        assert_eq!(
            parse(stat),
            Some(Process { pid: 4242, parent: 4000, group: 4100, born: 987_654 })
        );
        assert_eq!(parse("nonsense"), None);
        // Over, and waiting for its parent to ask: no signal does anything to it
        assert_eq!(parse(&stat.replace(") S ", ") Z ")), None);
    }

    #[test]
    fn a_game_is_its_programs_and_no_other() {
        let process = |pid, parent, group, born| (pid, Process { pid, parent, group, born });
        let running = HashMap::from([
            process(1, 0, 1, 0),
            process(10, 1, 10, 50),   // Mango
            process(20, 10, 20, 100), // the game's launcher
            process(21, 20, 20, 110), // the game
            process(22, 21, 22, 120), // a program of it, in a group of its own
            process(23, 1, 20, 130),  // one whose parent ended
            process(24, 20, 24, 90),  // older than its parent: its number was another's
            process(30, 10, 30, 100), // another game
        ]);
        let mut game: Vec<u32> = game_of(20, &running).into_iter().collect();
        game.sort();
        assert_eq!(game, [20, 21, 22, 23]);
        assert!(game_of(99, &running).is_empty());
    }

    /// Ended within a few seconds.
    fn ended(child: &mut Child) -> Option<std::process::ExitStatus> {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok(Some(status)) = child.try_wait() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        None
    }

    /// The system's shell, under another name. Copied by another program: while a file is written here, a
    /// program another test starts holds it open for a moment, and Linux runs no file held open to write.
    fn shell_named(name: &std::path::Path) {
        assert!(Command::new("cp").arg("/bin/bash").arg(name).status().unwrap().success());
    }

    fn started(script: &str) -> Child {
        let child = Command::new("sh").args(["-c", script]).process_group(0).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        child
    }

    #[test]
    fn a_game_has_the_time_to_write_its_save() {
        let dir = std::env::temp_dir().join(format!("mango-close-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        // A start script that waits for its game, which saves when it is asked to close: a shell
        // under a game's name
        let (game, save) = (dir.join("game"), dir.join("save"));
        shell_named(&game);
        fs::write(
            dir.join("play"),
            format!("trap 'sleep 0.5; echo saved > \"{}\"; exit 0' TERM\nwhile :; do sleep 0.1; done\n", save.display()),
        )
        .unwrap();
        let run = dir.join("Run.sh");
        fs::write(&run, format!("#!/bin/sh\n'{}' '{}'\nexit 7\n", game.display(), dir.join("play").display())).unwrap();
        crate::system::let_run(&run);
        // Written here: the time it is let go
        std::thread::sleep(Duration::from_millis(200));
        let mut script = Command::new(&run).process_group(0).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        assert!(ask_to_close(script.id()));
        let status = ended(&mut script);
        let saved = fs::read_to_string(&save).unwrap_or_default();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(saved.trim(), "saved");
        assert_eq!(status.and_then(|s| s.code()), Some(7), "the script ended by itself, after the game");
        assert!(!ask_to_close(script.id()), "nobody left to ask");
    }

    #[test]
    fn a_game_that_does_not_answer_is_ended() {
        let mut deaf = started("trap '' TERM; while :; do sleep 0.1; done");
        ask_to_close(deaf.id());
        std::thread::sleep(Duration::from_millis(300));
        assert!(deaf.try_wait().unwrap().is_none(), "still there");
        assert!(force_to_close(deaf.id()));
        assert!(ended(&mut deaf).is_some());
    }

    #[test]
    fn an_appimage_still_unpacking_itself_can_be_ended() {
        let dir = std::env::temp_dir().join(format!("mango-unpacking-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        // A shell that waits by itself, for a line nobody writes: Ubuntu's own `sleep` no longer runs under
        // another name
        let file = dir.join("Game-1.0-x86_64.AppImage");
        shell_named(&file);
        let mut runtime = Command::new(&file).args(["-c", "read line"]).stdin(Stdio::piped()).process_group(0).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(runtime.try_wait().unwrap().is_none(), "it runs");
        assert!(!ask_to_close(runtime.id()), "its files would go before the game");
        assert!(force_to_close(runtime.id()) && ended(&mut runtime).is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
