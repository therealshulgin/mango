//! A game kept in an archive, taken out of it for its engine: ares alone opens a `.zip` by itself, an SNES
//! or an NES one. The last one taken out stays, and starts at once the next time; the one before goes, so
//! that the disk never holds more than one, but while another one is starting or being played.

use super::library;
use crate::dumps::archives::{is_archive, GameFile};
use crate::models::{GameEntry, RomRef};
use crate::updater::{emit_progress, ProgressText};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;

/// From this size on, a disc for the most part, it takes seconds: the player sees it done.
const SHOWN_FROM: u64 = 200 * 1024 * 1024;
/// How often the banner moves.
const EVERY: Duration = Duration::from_millis(200);
/// A game taken out this recently may be on its way to its engine, from another start than this one: it
/// stays, until its game ends (`ended`).
const STARTING: Duration = Duration::from_secs(5 * 60);
/// Touched each time its game is made ready.
const READIED: &str = "readied";
/// How long the last game taken out stays once nothing is played from there: a disc's is gigabytes (N-15).
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn folder() -> PathBuf {
    crate::config::app_data_dir().join("unpacked")
}

/// What its engine cannot open by itself.
fn has_to_come_out(platform: &str, path: &Path) -> bool {
    let by_ares = platform == library::SNES.platform || platform == library::NES.platform;
    let read_as_it_is = by_ares && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
    is_archive(path) && !read_as_it_is
}

/// More than any game of the console holds: an archive that says it holds more is not taken out.
fn biggest(platform: &str) -> u64 {
    const GIB: u64 = 1024 * 1024 * 1024;
    match platform {
        p if p == library::N64.platform => super::rom::MAX_ROM_SIZE,
        p if p == library::SNES.platform => super::snes::MAX_ROM_SIZE + 512,
        p if p == library::NES.platform => super::nes::MAX_ROM_SIZE,
        // A mini DVD; a dual-layer Wii disc
        p if p == library::GAMECUBE.platform => 3 * GIB / 2,
        _ => 9 * GIB,
    }
}

/// `place` marked as being made ready: before anything comes out of its archives, and again before each game,
/// so that another start, on another engine, leaves it alone however long it takes (RT-15).
fn mark_readied(place: &Path) -> std::io::Result<()> {
    fs::create_dir_all(place).and_then(|()| fs::write(place.join(READIED), b"."))
}

/// `place` taken for a start: marked first, then the other folders cleared (unless another game is being
/// played), but one another start has just made ready or is still filling.
fn claim(folder: &Path, place: &Path, keep_existing: bool) {
    let _ = mark_readied(place);
    if keep_existing {
        return;
    }
    for other in fs::read_dir(folder).into_iter().flatten().flatten().filter(|other| other.path() != place) {
        if !just_readied(&other.path()) {
            let _ = fs::remove_dir_all(other.path());
        }
    }
}

/// Where the game at `rom` was taken out, when it was: its folder, for `ended` once it is over.
pub fn place_in_use(rom: &str) -> Option<PathBuf> {
    place_under(&folder(), Path::new(rom))
}

fn place_under(folder: &Path, rom: &Path) -> Option<PathBuf> {
    let first = rom.strip_prefix(folder).ok()?.components().next()?;
    matches!(first, std::path::Component::Normal(_)).then(|| folder.join(first))
}

/// The game played from `place` is over: the next start may clear it at once, however recently it was made ready.
pub fn ended(place: &Path) {
    let _ = fs::remove_file(place.join(READIED));
}

/// Clears what was taken out and has not served for a week, as Mango starts.
pub(super) fn forget_old() {
    forget_older_than(&folder(), KEPT_FOR);
}

fn forget_older_than(folder: &Path, age: Duration) {
    let touched = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    for place in fs::read_dir(folder).into_iter().flatten().flatten().map(|place| place.path()) {
        // Its mark is set as its game is made ready; taken off as it ends, the folder's own date tells when
        let last = touched(&place.join(READIED)).max(touched(&place));
        if last.is_some_and(|when| when.elapsed().is_ok_and(|since| since > age)) {
            let _ = fs::remove_dir_all(&place);
        }
    }
}

/// Whether the folder `place` was made ready for a game a moment ago.
fn just_readied(place: &Path) -> bool {
    let when = fs::metadata(place.join(READIED)).and_then(|meta| meta.modified());
    when.is_ok_and(|when| when.elapsed().map_or(true, |since| since < STARTING))
}

/// Where the game of the archives `files` is taken out: the same place as long as they do not change.
fn place_of(files: &[PathBuf]) -> String {
    // FNV-1a, as the ids of the games
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for file in files {
        let (size, modified) = library::stamp_of(file);
        for byte in format!("{}|{size}|{modified};", file.display()).bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// `rom`, its files as its engine can open them: those in an archive are taken out first.
/// When `keep_existing` is true (another emulated game is running), sibling unpacked folders are
/// left untouched so an active ROM or secondary disc cannot be deleted mid-play.
pub async fn ready(
    app: &AppHandle,
    game: &GameEntry,
    mut rom: RomRef,
    keep_existing: bool,
) -> Result<RomRef, String> {
    let files: Vec<PathBuf> = std::iter::once(&rom.path).chain(&rom.discs).map(PathBuf::from).collect();
    if !files.iter().any(|file| has_to_come_out(&game.platform, file)) {
        return Ok(rom);
    }
    let (app, id, name, platform) = (app.clone(), game.id.clone(), game.name.clone(), game.platform.clone());
    let out = tokio::task::spawn_blocking(move || {
        let said = |part: f64, done: bool| {
            let (stage, text) = if done { ("done", "progress.unpacked") } else { ("extract", "progress.unpacking") };
            emit_progress(&app, &id, &name, stage, part, ProgressText::key(text), None, done);
        };
        let mut shown = false;
        let out = take_out(&folder(), &platform, &files, keep_existing, &mut |part| {
            if !std::mem::replace(&mut shown, true) {
                crate::backstage::speak(&app);
            }
            said(part, false);
        });
        if shown && out.is_ok() {
            said(1.0, true);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut out = out.into_iter().map(|path| path.to_string_lossy().into_owned());
    rom.path = out.next().unwrap_or(rom.path);
    rom.discs = out.collect();
    Ok(rom)
}

/// Takes the game of each archive among `files` out, under `folder`, where it stays alone. Says how far it is
/// when there is much to do.
fn take_out(
    folder: &Path,
    platform: &str,
    files: &[PathBuf],
    keep_existing: bool,
    said: &mut dyn FnMut(f64),
) -> Result<Vec<PathBuf>, String> {
    let place = folder.join(place_of(files));
    let unreadable = |file: &Path| format!("ARCHIVE_UNREADABLE|{}", file.display());
    let mut games = Vec::new();
    for file in files {
        let packed = has_to_come_out(platform, file);
        let game = packed.then(|| GameFile::at(file).filter(|game| game.size <= biggest(platform)).ok_or_else(|| unreadable(file)));
        games.push(game.transpose()?);
    }
    claim(folder, &place, keep_existing);
    let mark = || mark_readied(&place);
    let whole: u64 = games.iter().flatten().map(|game| game.size).sum();
    let mut before = 0;
    let mut out = Vec::new();
    for (rank, (file, game)) in files.iter().zip(&games).enumerate() {
        let Some(game) = game else {
            out.push(file.clone());
            continue;
        };
        // Called as its archive: ares names a save after its game's file
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        let to = place.join(rank.to_string()).join(format!("{name}.{}", game.ext));
        if fs::metadata(&to).map(|meta| meta.len()).ok() != Some(game.size) {
            let _ = mark();
            let (mut last, mut marked) = (Instant::now(), Instant::now());
            copy(game, &to, &mut |copied| {
                // A long one stays marked while it comes out
                if marked.elapsed() >= STARTING / 5 {
                    marked = Instant::now();
                    let _ = mark();
                }
                if whole >= SHOWN_FROM && last.elapsed() >= EVERY {
                    last = Instant::now();
                    said((before + copied) as f64 / whole as f64);
                }
            })
            .map_err(|e| {
                // Nothing left behind: what failed is not kept from being cleared
                let _ = fs::remove_file(place.join(READIED));
                match e {
                    Failed::Reading => unreadable(file),
                    Failed::Writing(e) => format!("FILE_WRITE_FAILED|{}|{e}", to.display()),
                }
            })?;
        }
        before += game.size;
        out.push(to);
    }
    let _ = mark();
    Ok(out)
}

enum Failed {
    Reading,
    /// The disk is full, for the most part.
    Writing(std::io::Error),
}

/// Copies `game` to `to`, which is there only once it is whole.
fn copy(game: &GameFile, to: &Path, said: &mut dyn FnMut(u64)) -> Result<(), Failed> {
    /// Tells a disk that refuses from an archive that does not read.
    struct Out {
        file: fs::File,
        refused: Option<std::io::Error>,
    }
    impl Write for Out {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.file.write(bytes).inspect_err(|e| self.refused = Some(std::io::Error::new(e.kind(), e.to_string())))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }
    let part = to.with_extension("part");
    let made = to.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::File::create(&part));
    let mut out = Out { file: made.map_err(Failed::Writing)?, refused: None };
    let copied = game.copy_to(&mut out, said);
    let refused = out.refused.take();
    drop(out);
    let done = match (copied, refused) {
        (Ok(()), _) => fs::rename(&part, to).map_err(Failed::Writing),
        (Err(_), Some(e)) => Err(Failed::Writing(e)),
        (Err(_), None) => Err(Failed::Reading),
    };
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dumps::archives::tests::{sevenzipped, zipped};

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-unpacked-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn held(folder: &Path) -> usize {
        walkdir::WalkDir::new(folder).into_iter().flatten().filter(|e| e.file_type().is_file()).count()
    }

    #[test]
    fn the_last_game_taken_out_stays_alone() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let (a, b) = (dir.join("Zelda (Europe).zip"), dir.join("Mario.7z"));
        zipped(&a, &[("inside.z64", b"zelda")]);
        sevenzipped(&b, &[("read me.txt", b"hello"), ("inside.n64", b"mario")], true);
        let out = |file: &PathBuf| take_out(&folder, "N64", std::slice::from_ref(file), false, &mut |_| {}).unwrap().remove(0);
        let zelda = out(&a);
        assert_eq!(zelda.file_name().unwrap(), "Zelda (Europe).z64");
        assert_eq!(fs::read(&zelda).unwrap(), b"zelda");
        // Started again: it is there
        fs::write(&zelda, b"ZELDA").unwrap();
        assert_eq!((out(&a), fs::read(&zelda).unwrap()), (zelda.clone(), b"ZELDA".to_vec()));
        // Cut short once, it is taken out again
        fs::write(&zelda, b"ZEL").unwrap();
        assert_eq!(fs::read(out(&a)).unwrap(), b"zelda");
        // RN-05: one another start has just made ready stays
        let mario = out(&b);
        assert_eq!(fs::read(&mario).unwrap(), b"mario");
        assert!(zelda.exists(), "made ready a moment ago");
        let long_ago = std::time::SystemTime::now() - STARTING - Duration::from_secs(60);
        fs::File::options().write(true).open(zelda.parent().unwrap().parent().unwrap().join(READIED)).unwrap().set_modified(long_ago).unwrap();
        out(&b);
        assert!(!zelda.exists());
        assert_eq!(held(&folder), 2, "the game and its mark");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A game that is over no longer keeps its folder: the next start clears it at once, however recently it was made
    /// ready. Where a game was taken out is known from its ROM; a game played from where it is has no such place.
    #[test]
    fn a_game_that_is_over_lets_its_folder_go_at_the_next_start() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let (first, second) = (folder.join("first"), folder.join("second"));
        claim(&folder, &first, false);
        fs::create_dir_all(first.join("0")).unwrap();
        let rom = first.join("0").join("First.n64");
        fs::write(&rom, b"one").unwrap();
        assert_eq!(place_under(&folder, &rom), Some(first.clone()));
        assert_eq!(place_under(&folder, &dir.join("ROMs").join("Game.n64")), None);
        ended(&first);
        claim(&folder, &second, false);
        assert!(!first.exists(), "over: cleared at once");
        assert!(just_readied(&second));
        let _ = fs::remove_dir_all(&dir);
    }

    /// RT-15: a start marks its folder before anything comes out of its archive, so a start on another engine,
    /// meanwhile, leaves it alone; a folder whose mark is older than a start goes.
    #[test]
    fn a_folder_still_being_filled_is_not_cleared_by_another_start() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let (zelda, mario, old) = (folder.join("zelda"), folder.join("mario"), folder.join("old"));
        // Zelda's start has claimed its folder: marked, nothing out yet
        claim(&folder, &zelda, false);
        assert!(just_readied(&zelda), "marked before its game comes out");
        fs::create_dir_all(zelda.join("0")).unwrap();
        fs::write(zelda.join("0").join("Zelda.z64"), b"zel").unwrap();
        // A game left from long ago
        fs::create_dir_all(old.join("0")).unwrap();
        fs::write(old.join("0").join("Old.z64"), b"old").unwrap();
        let long_ago = std::time::SystemTime::now() - STARTING - Duration::from_secs(60);
        fs::write(old.join(READIED), b".").unwrap();
        fs::File::options().write(true).open(old.join(READIED)).unwrap().set_modified(long_ago).unwrap();
        // Mario starts on another engine meanwhile
        claim(&folder, &mario, false);
        assert!(zelda.join("0").join("Zelda.z64").exists(), "still being filled");
        assert!(!old.exists(), "left from long ago");
        assert!(just_readied(&mario));
        // With another game being played, nothing is cleared
        fs::create_dir_all(old.join("0")).unwrap();
        claim(&folder, &mario, true);
        assert!(old.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// N-15: the last game taken out goes once it has not been played for a while.
    #[test]
    fn a_game_taken_out_long_ago_goes() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let (over, playing) = (folder.join("over"), folder.join("playing"));
        for place in [&over, &playing] {
            mark_readied(place).unwrap();
            fs::create_dir_all(place.join("0")).unwrap();
            fs::write(place.join("0").join("Disc.iso"), b"disc").unwrap();
        }
        ended(&over);
        forget_older_than(&folder, Duration::from_secs(3600));
        assert!(over.exists() && playing.exists(), "used a moment ago");
        std::thread::sleep(Duration::from_millis(60));
        mark_readied(&playing).unwrap();
        forget_older_than(&folder, Duration::from_millis(50));
        assert!(!over.exists() && playing.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// RN-01: an archive that says it holds more than any game of its console is not taken out.
    #[test]
    fn an_archive_bigger_than_its_console_s_games_is_not_taken_out() {
        let dir = temp_dir();
        let file = dir.join("Zelda.7z");
        sevenzipped(&file, &[("Zelda.nes", &vec![0u8; (crate::emulation::nes::MAX_ROM_SIZE + 1) as usize])], false);
        let failed = take_out(&dir.join("unpacked"), "NES", std::slice::from_ref(&file), false, &mut |_| {}).unwrap_err();
        assert!(failed.starts_with("ARCHIVE_UNREADABLE|"), "{failed}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_what_an_engine_cannot_open_is_taken_out() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let (zip, loose, packed) = (dir.join("Metroid.zip"), dir.join("disc 1.iso"), dir.join("disc 2.7z"));
        zipped(&zip, &[("Metroid.sfc", b"rom")]);
        fs::write(&loose, b"one").unwrap();
        sevenzipped(&packed, &[("disc 2.iso", b"two")], false);
        let files = [zip.clone(), loose.clone(), packed.clone()];
        assert_eq!(files.each_ref().map(|f| has_to_come_out("SNES", f)), [false, false, true]);
        assert_eq!(files.each_ref().map(|f| has_to_come_out("NES", f)), [false, false, true]);
        assert_eq!(files.each_ref().map(|f| has_to_come_out("N64", f)), [true, false, true]);
        // A game on two discs, one of them packed
        let out = take_out(&folder, "GameCube", &[loose.clone(), packed], false, &mut |_| {}).unwrap();
        assert_eq!(out[0], loose);
        assert_eq!(fs::read(&out[1]).unwrap(), b"two");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_archive_leaves_nothing_behind() {
        let dir = temp_dir();
        let folder = dir.join("unpacked");
        let file = dir.join("Zelda.zip");
        zipped(&file, &[("Zelda.z64", &[7u8; 5000])]);
        let mut bytes = fs::read(&file).unwrap();
        // In what is packed: its list of files still reads
        bytes[45] ^= 0xFF;
        fs::write(&file, &bytes).unwrap();
        let failed = take_out(&folder, "N64", std::slice::from_ref(&file), false, &mut |_| {}).unwrap_err();
        assert!(failed.starts_with("ARCHIVE_UNREADABLE|"), "{failed}");
        assert_eq!(held(&folder), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
