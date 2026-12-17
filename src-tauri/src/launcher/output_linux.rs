//! What a game says as it runs, kept for its diagnostics; and why it ended as soon as it started,
//! which a Windows program may tell in a window of its own and Linux tells nobody.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::time::Duration;
use tokio::process::Command;

/// Ended sooner than this, with an error: the game never started.
const AT_ONCE: Duration = Duration::from_secs(10);

/// Where what `game_id` says is kept, from its last start.
pub fn log_path(game_id: &str) -> Option<PathBuf> {
    crate::artwork::is_safe_game_id(game_id).then(|| crate::config::game_logs_dir().join(format!("{game_id}.log")))
}

/// Has what the game says written there, over what it said the last time.
pub(super) fn keep(command: &mut Command, game_id: &str) {
    let Some(path) = log_path(game_id) else {
        return;
    };
    if let Ok(file) = File::create(path) {
        if let Ok(same) = file.try_clone() {
            command.stdout(file).stderr(same);
        }
    }
}

/// Why a game that ended after `played` never started, if so.
pub(super) fn failure(game_id: &str, status: &std::io::Result<ExitStatus>, played: Duration) -> Option<String> {
    let status = status.as_ref().ok().filter(|status| !status.success() && played < AT_ONCE)?;
    let said = log_path(game_id).map(|path| last_words(&path)).unwrap_or_default();
    Some(reason(&said, status.code()))
}

/// Why the system could not even load a program, from what its loader said: a library it has not, or
/// a program made on a more recent system.
pub fn not_loaded(said: &str) -> Option<String> {
    // "./Game: error while loading shared libraries: libSDL2-2.0.so.0: cannot open shared object file"
    let missing = said.lines().find_map(|line| line.split_once("error while loading shared libraries: "));
    if let Some((_, rest)) = missing {
        return Some(format!("LIBRARY_MISSING|{}", rest.split(':').next().unwrap_or(rest).trim()));
    }
    // "./Game: /lib/libc.so.6: version `GLIBC_2.38' not found (required by ./Game)"
    let wanted = said.lines().filter_map(|line| line.split_once(": version `")?.1.split_once("' not found")).map(|(v, _)| v);
    let numbers = |version: &str| -> Vec<u32> { version.split(['_', '.']).filter_map(|n| n.parse().ok()).collect() };
    // The C library names the system's age better than the others
    let latest = wanted.max_by_key(|version| (version.starts_with("GLIBC_"), numbers(version)))?;
    Some(format!("SYSTEM_TOO_OLD|{}", latest.replacen("GLIBCXX_", "libstdc++ ", 1).replacen("GLIBC_", "glibc ", 1)))
}

fn reason(said: &str, code: Option<i32>) -> String {
    if let Some(not_loaded) = not_loaded(said) {
        return not_loaded;
    }
    let mut lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    // "thread 'main' panicked at src/main.rs:5:9:", then why; what follows is how to look into it
    let panicked = lines.clone().skip_while(|line| !line.contains("panicked at ")).nth(1);
    match panicked.or_else(|| lines.next_back()) {
        Some(line) => format!("GAME_FAILED|{}", line.chars().take(200).collect::<String>()),
        None => format!("GAME_FAILED|{}", code.map_or_else(|| "?".to_string(), |code| code.to_string())),
    }
}

/// Why a program that is there could not be started: "no such file" is then said of the loader it
/// asks for, that of 32-bit programs on a system that has the 64-bit one alone.
pub(super) fn not_started(program: &Path, error: &std::io::Error) -> Option<String> {
    if error.kind() != std::io::ErrorKind::NotFound || !program.is_file() {
        return None;
    }
    let mut head = Vec::new();
    File::open(program).and_then(|file| file.take(4096).read_to_end(&mut head)).ok()?;
    let is_32_bit = head.starts_with(b"\x7fELF\x01");
    let path = head.windows(4).position(|at| at == b"/lib").map(|at| &head[at..])?;
    let loader = path.split(|&byte| byte == 0 || byte == b'\n').next()?;
    let name = String::from_utf8_lossy(loader).rsplit('/').next().unwrap_or_default().trim().to_string();
    Some(format!("LIBRARY_MISSING|{name}{}", if is_32_bit { " (32 bits)" } else { "" }))
}

/// The end of a log, which a game may fill without limit.
fn last_words(path: &Path) -> String {
    use std::io::{Seek, SeekFrom};
    let mut said = Vec::new();
    if let Ok(mut file) = File::open(path) {
        let len = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let _ = file.seek(SeekFrom::Start(len.saturating_sub(8192)));
        let _ = file.take(8192).read_to_end(&mut said);
    }
    String::from_utf8_lossy(&said).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_that_never_started_says_why() {
        let loader = "./SuperMetroid: error while loading shared libraries: libSDL2-2.0.so.0: cannot open shared object file: No such file or directory\n";
        assert_eq!(reason(loader, Some(127)), "LIBRARY_MISSING|libSDL2-2.0.so.0");
        let built_later = "./g: /lib/x86_64-linux-gnu/libstdc++.so.6: version `GLIBCXX_3.4.31' not found (required by ./g)\n\
                           ./g: /lib/x86_64-linux-gnu/libc.so.6: version `GLIBC_2.38' not found (required by ./g)\n\
                           ./g: /lib/x86_64-linux-gnu/libc.so.6: weak version `GLIBC_2.9' not found (required by ./g)\n";
        assert_eq!(reason(built_later, Some(1)), "SYSTEM_TOO_OLD|glibc 2.38");
        assert_eq!(reason(built_later.lines().next().unwrap(), Some(1)), "SYSTEM_TOO_OLD|libstdc++ 3.4.31");
        assert_eq!(reason("loading\nno Vulkan device found\n\n", Some(1)), "GAME_FAILED|no Vulkan device found");
        assert_eq!(reason("", Some(3)), "GAME_FAILED|3");
        let panic = "thread 'main' (7) panicked at src/ui.rs:188:13:\nNo sound output\n\
                     note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\n\
                     thread '<unnamed>' panicked at src/lib.rs:1:1:\nRecvError(())\n";
        assert_eq!(reason(panic, Some(101)), "GAME_FAILED|No sound output");
        assert_eq!(reason("", None), "GAME_FAILED|?");
    }

    #[test]
    fn a_program_for_another_loader_is_told_from_one_that_is_gone() {
        let not_found = || std::io::Error::from(std::io::ErrorKind::NotFound);
        let file = std::env::temp_dir().join(format!("mango-loader-{}", uuid::Uuid::new_v4()));
        assert_eq!(not_started(&file, &not_found()), None);
        fs::write(&file, b"\x7fELF\x01\x01\x01\0\x02\0\x03\0/lib/ld-linux.so.2\0\x04\0\0\0GNU").unwrap();
        assert_eq!(not_started(&file, &not_found()).as_deref(), Some("LIBRARY_MISSING|ld-linux.so.2 (32 bits)"));
        assert_eq!(not_started(&file, &std::io::Error::from(std::io::ErrorKind::PermissionDenied)), None);
        let _ = fs::remove_file(file);
    }

    #[tokio::test]
    async fn what_a_game_says_is_kept_until_its_next_start() {
        let id = format!("game-{}", uuid::Uuid::new_v4().simple());
        let run = |script: &'static str| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            keep(&mut command, &id);
            command
        };
        let status = run("echo one; echo two >&2; exit 4").status().await;
        assert_eq!(failure(&id, &status, Duration::from_secs(1)).as_deref(), Some("GAME_FAILED|two"));
        // Played for a while, or ended well: nothing to say
        assert_eq!(failure(&id, &status, Duration::from_secs(60)), None);
        let status = run("echo three").status().await;
        assert_eq!(failure(&id, &status, Duration::from_secs(1)), None);
        let path = log_path(&id).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "three\n");
        let _ = fs::remove_file(path);
        assert_eq!(log_path("../evil"), None);
    }
}
