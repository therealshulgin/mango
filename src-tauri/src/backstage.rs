//! Mango without a window, there for a game: started by the game's shortcut, or closed while the game was
//! on. It counts the play time, sees to Minus and Plus, and leaves with the last game. There is no page
//! then, so that the memory is the game's: it is made when there is something to see, and when the player
//! starts Mango.

use crate::guards::lock_recover;
use crate::launcher::AppState;
use crate::models::GameEntry;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder};

/// What a game's shortcut tells Mango, before the game's id.
pub const PLAY: &str = "--play";
/// A game that takes longer to start (a disk asleep, its ROM looked for) does not leave the player in front
/// of nothing: Mango's window shows.
const PATIENCE: Duration = Duration::from_secs(8);

static UNSEEN: AtomicBool = AtomicBool::new(false);
/// Games being got ready, which run in a moment.
static STARTING: AtomicUsize = AtomicUsize::new(0);
static WAITING: Mutex<Waiting> = Mutex::new(Waiting { game: None, error: None, note: None, files: Vec::new() });

/// What the page has to settle, told once: there may have been no page when it came.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Waiting {
    /// A game that does not start by itself: what it lacks is said there, and what to do.
    pub game: Option<String>,
    /// Why a game ended as it started.
    pub error: Option<String>,
    /// What the player was told as a game started, in front of it, or in a Mango without its window.
    pub note: Option<String>,
    /// What became of the player's own files: one was damaged, and this is what was kept of it.
    pub files: Vec<String>,
}

pub fn is_unseen() -> bool {
    UNSEEN.load(Ordering::SeqCst)
}

/// The game Mango was started for, by its shortcut.
pub fn asked_for(args: impl IntoIterator<Item = String>) -> Option<String> {
    let mut args = args.into_iter().skip_while(|arg| arg != PLAY).skip(1);
    args.next().filter(|id| crate::artwork::is_safe_game_id(id))
}

/// Where a Mango started for a game leaves word of it, for the one already open.
fn word() -> PathBuf {
    crate::config::app_data_dir().join("play-next")
}

pub fn leave_word(game: &str) {
    let _ = std::fs::write(word(), game);
}

pub fn word_left() -> Option<String> {
    let game = std::fs::read_to_string(word()).ok();
    let _ = std::fs::remove_file(word());
    game.filter(|id| crate::artwork::is_safe_game_id(id))
}

/// Mango starts without a window.
pub fn begin() {
    UNSEEN.store(true, Ordering::SeqCst);
}

pub fn take_waiting() -> Waiting {
    let mut waiting = std::mem::take(&mut *lock_recover(&WAITING));
    waiting.files = crate::own_files::take_notes();
    if waiting.note.is_none() {
        waiting.note = std::fs::read_to_string(note_left()).ok().filter(|note| !note.is_empty() && note.len() <= 500);
        let _ = std::fs::remove_file(note_left());
    }
    waiting
}

/// Where a Mango without its window, gone with its game, leaves a note for the next one with a page.
fn note_left() -> PathBuf {
    crate::config::app_data_dir().join("note-left")
}

/// A note no page was there to show: read the next time there is one. Not worth opening a window after a game (G-10).
pub fn leave_note(note: &str) {
    let _ = std::fs::write(note_left(), note);
}

/// The game a shortcut names, under the id it has now: its folder may have been renamed since (FIC-08).
fn as_known_now(app: &AppHandle, id: String) -> String {
    let state = app.state::<AppState>();
    let former = crate::config::former_ids(&lock_recover(&state.library));
    former.into_iter().find(|(from, _)| *from == id).map_or(id, |(_, now)| now)
}

/// Another Mango was started on the same data: for a game, by its shortcut, or by the player.
pub fn called(app: &AppHandle) {
    let Some(game) = word_left().map(|id| as_known_now(app, id)) else {
        return show(app);
    };
    let on = lock_recover(&app.state::<AppState>().running).get(&game).map(|running| running.pid);
    if let Some(pid) = on {
        #[cfg(windows)]
        crate::front::bring(pid);
        #[cfg(not(windows))]
        let _ = pid;
        return;
    }
    // The game starts from its window, when there is one
    if !is_unseen() {
        show(app);
    }
    tauri::async_runtime::spawn(play(app.clone(), game));
}

/// Whether `game` starts by itself: it is in the library, with its files, needs no preparation, and the
/// shared saves folder has no newer save of it. Started anyway, its old save was played, then sent over
/// the newer one as it closed: the page asks which one to play, as it does from the library.
async fn starts_by_itself(app: &AppHandle, game: &str) -> bool {
    let state = app.state::<AppState>();
    let found = lock_recover(&state.library).iter().find(|g| g.id == game).cloned();
    let sync_dir = lock_recover(&state.config).save_sync_dir.clone();
    // The shared folder may be on a network, or on a disk asleep
    tokio::task::spawn_blocking(move || ready_to_start(found.as_ref(), sync_dir.as_deref()))
        .await
        .unwrap_or(false)
}

fn ready_to_start(game: Option<&GameEntry>, sync_dir: Option<&str>) -> bool {
    game.is_some_and(|g| {
        !g.missing_files
            && !(g.needs_prepare && g.prepare_program.is_some())
            && !crate::save_sync::newer_save_waits(g, sync_dir)
    })
}

/// Starts the game of a shortcut. What stands in its way is for the page to say, and to settle.
pub async fn play(app: AppHandle, game: String) {
    let game = as_known_now(&app, game);
    let starting = Starting::begin();
    let waits = app.clone();
    let patience = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PATIENCE).await;
        speak(&waits);
    });
    let started = match starts_by_itself(&app, &game).await {
        true => crate::commands::play::start_game(app.clone(), app.state::<AppState>(), game.clone(), None).await,
        false => Err(String::new()),
    };
    patience.abort();
    match started {
        Ok(()) => {}
        Err(e) if nothing_to_settle(&e) => {}
        Err(_) => {
            lock_recover(&WAITING).game = Some(game);
            show(&app);
            let _ = app.emit("waiting", ());
        }
    }
    drop(starting);
    leave_with_the_last(&app);
}

/// A game of a shortcut that did not start, with nothing for the page to settle: its shortcut was used
/// twice and it is on its way, or the player said no to Windows, which asked for an administrator. The page
/// would start it again, and Windows ask again.
fn nothing_to_settle(error: &str) -> bool {
    matches!(error, "GAME_BUSY" | "ALREADY_RUNNING" | "UAC_CANCELLED")
}

fn make_window(app: &AppHandle) -> Option<WebviewWindow> {
    let config = app.config().app.windows.first()?;
    WebviewWindowBuilder::from_config(app, config).ok()?.build().ok()
}

/// Puts the window in front, made first if there is none.
pub fn show(app: &AppHandle) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = lock_recover(&ONE_AT_A_TIME);
    UNSEEN.store(false, Ordering::SeqCst);
    match app.get_webview_window("main").or_else(|| make_window(app)) {
        Some(window) => {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        // Nothing to show it with, and nothing to stay for
        None if !has_games(app) => app.exit(1),
        None => UNSEEN.store(true, Ordering::SeqCst),
    }
}

/// There is something to see: the window is made if there is none.
pub fn speak(app: &AppHandle) {
    if is_unseen() {
        show(app);
    }
}

/// Why a game ended as it started, for a page that was not there to hear it.
pub fn tell(app: &AppHandle, error: String) {
    lock_recover(&WAITING).error = Some(error);
    show(app);
}

fn has_games(app: &AppHandle) -> bool {
    STARTING.load(Ordering::SeqCst) > 0 || !lock_recover(&app.state::<AppState>().running).is_empty()
}

/// The player closed Mango. True when it stays for a game, without its window: the play time was lost, and
/// Minus and Plus did nothing any more. What else it was doing ends.
pub fn stays_for_a_game(app: &AppHandle) -> bool {
    let stays = has_games(app);
    if stays {
        UNSEEN.store(true, Ordering::SeqCst);
        crate::updater::stop_all();
    }
    stays
}

/// Held while a game is got ready: Mango does not leave with another one meanwhile.
pub struct Starting;

impl Starting {
    pub fn begin() -> Self {
        STARTING.fetch_add(1, Ordering::SeqCst);
        Starting
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A game ended, or did not start. Mango, there for the games alone, leaves with the last one.
pub fn leave_with_the_last(app: &AppHandle) {
    if is_unseen() && !has_games(app) {
        app.exit(0);
    }
}

/// Once Mango has its window: at once, unless it is there for a game.
pub async fn on_stage() {
    while is_unseen() {
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_names_its_game() {
        let asked = |args: &[&str]| asked_for(args.iter().map(|a| a.to_string()));
        assert_eq!(asked(&["mango.exe", "--play", "n64-a03cf036bcc1c5d2"]).as_deref(), Some("n64-a03cf036bcc1c5d2"));
        assert_eq!(asked(&["mango.exe"]), None);
        assert_eq!(asked(&["mango.exe", "--play"]), None);
        assert_eq!(asked(&["mango.exe", "--after-update", "4242"]), None);
        // Never a path: the id goes into a file
        assert_eq!(asked(&["mango.exe", "--play", r"..\..\library.json"]), None);
    }

    #[test]
    fn word_of_a_game_is_left_for_the_mango_already_open() {
        assert_eq!(word_left(), None);
        leave_word("manual-one");
        assert_eq!(word_left().as_deref(), Some("manual-one"));
        // Told once
        assert_eq!(word_left(), None);
        leave_word("../library.json");
        assert_eq!(word_left(), None);
        assert!(!word().exists());
    }

    #[test]
    fn a_shortcut_leaves_a_newer_shared_save_to_the_page() {
        // Sent by the PC on Monday; the Steam Deck's own save is from last week
        let root = std::env::temp_dir().join(format!("mango-backstage-sync-{}", uuid::Uuid::new_v4()));
        let sync = root.join("Syncthing");
        let id = format!("game-{}", uuid::Uuid::new_v4().simple());
        let game = |device: &str, played: &[u8], age: Duration| -> GameEntry {
            let saves = root.join(device).join("saves");
            std::fs::create_dir_all(&saves).unwrap();
            std::fs::write(saves.join("slot.sav"), played).unwrap();
            let file = std::fs::File::options().write(true).open(saves.join("slot.sav")).unwrap();
            file.set_modified(std::time::SystemTime::now() - age).unwrap();
            serde_json::from_value(serde_json::json!({
                "id": id, "name": "Game", "platform": "Switch 2", "adapter": "recomp_manifest",
                "install_dir": root.join(device), "data_dir": root.join(device), "exe_path": "",
                "launch_args": [], "launch_env": {}, "saves_dir": saves, "accent_color": "#E4000F",
                "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        let deck = game("deck", b"last week", Duration::from_secs(7 * 86_400));
        let pc = game("pc", b"monday", Duration::ZERO);
        let sync_dir = sync.to_str();
        assert!(ready_to_start(Some(&deck), sync_dir), "nothing in the shared folder yet");

        crate::save_sync::push_game_saves(&pc, &sync).unwrap();
        assert!(!ready_to_start(Some(&deck), sync_dir), "the page asks which save to play");
        assert!(ready_to_start(Some(&deck), None), "no shared folder set");
        crate::save_sync::pull_game_saves(&deck, &sync).unwrap();
        assert!(ready_to_start(Some(&deck), sync_dir), "taken: the game starts");
        assert!(!ready_to_start(None, sync_dir), "not in the library");

        let _ = std::fs::remove_dir_all(crate::backups::game_backups_dir(&id));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_waits_for_the_page_is_told_once() {
        lock_recover(&WAITING).error = Some("EMU_GAME_FAILED|Dolphin".into());
        leave_note("DLSS5_ADMINISTRATOR");
        let waiting = take_waiting();
        assert_eq!(waiting.error.as_deref(), Some("EMU_GAME_FAILED|Dolphin"));
        assert_eq!(waiting.note.as_deref(), Some("DLSS5_ADMINISTRATOR"), "left by a Mango gone with its game");
        assert_eq!(take_waiting(), Waiting::default());
    }

    #[test]
    fn a_no_to_windows_is_not_asked_again() {
        assert!(nothing_to_settle("UAC_CANCELLED"), "the page would start it again: a second question");
        assert!(nothing_to_settle("GAME_BUSY") && nothing_to_settle("ALREADY_RUNNING"));
        // What the page says, or settles: what the game lacks, its preparation
        for error in ["", "EXE_NOT_FOUND|C:\\Games\\game.exe", "UAC_TIMEOUT", "ELEVATION_FAILED|script"] {
            assert!(!nothing_to_settle(error), "{error}");
        }
    }
}
