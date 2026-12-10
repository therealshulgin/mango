//! Whether a game of the library can be played right now and, when it cannot, why: its drive is
//! unplugged, or its files are missing while the drive is there.

use super::*;

/// True when the game can start as it is: its program is there, or it waits to be prepared and
/// the program that prepares it is there.
pub fn is_playable(game: &GameEntry) -> bool {
    Path::new(&game.exe_path).is_file()
        || (game.needs_prepare
            && game
                .prepare_program
                .as_deref()
                .is_some_and(|p| Path::new(p).is_file()))
}

/// True when the game cannot start although its drive is there: files were deleted or put in
/// quarantine by an antivirus, and a reinstall would put them back. A game whose folder went
/// away with the folder holding it counts as a drive not there (another disk got its letter, a
/// volume is not mounted).
pub fn files_missing(game: &GameEntry) -> bool {
    let install = Path::new(&game.install_dir);
    let parent_gone = install.parent().is_some_and(|parent| !parent.is_dir());
    !is_playable(game)
        && drive_root_exists(&game.exe_path)
        && (install.is_dir() || (game.manual && !parent_gone))
}

/// Sets `offline` and `missing_files` from what is on the disk now, for a game found in its
/// folder or just installed there.
pub fn refresh_presence(game: &mut GameEntry) {
    game.offline = !is_playable(game);
    game.missing_files = game.offline && files_missing(game);
}
