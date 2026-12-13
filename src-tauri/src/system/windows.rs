//! Windows: a program is known by its extension, and a folder opens in the Explorer.

use std::path::Path;
use std::process::Command;

/// This system, as a manifest names it (`"os": ["windows"]`).
pub(crate) const NAME: &str = "windows";

/// Of the programs a manifest gives for every system, one this system starts.
pub(crate) fn starts(name: &str) -> bool {
    let lc = name.to_lowercase();
    lc.ends_with(".exe") || lc.ends_with(".cmd") || lc.ends_with(".bat")
}

/// A program the player could start: never a script of the project's.
pub(crate) fn is_program(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && path.is_file()
}

/// The name a program of the catalog (`topgear.exe`) goes by on this system.
pub(crate) fn program_name(exe: &str) -> &str {
    exe
}

/// SteamOS is a Linux.
pub(crate) fn is_steam_os() -> bool {
    false
}

/// Every file may be started here.
pub(crate) fn let_run(_path: &Path) {}

/// The file Mango's own updates replace.
pub(crate) fn own_update_file() -> Option<std::path::PathBuf> {
    own_file()
}

/// The file the player starts Mango from.
pub(crate) fn own_file() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()
}

/// Mango's environment is the player's.
pub(crate) fn own_env(_command: &mut Command) {}

/// Whether a controller Mango can read is plugged in.
pub(crate) fn controller_plugged() -> bool {
    crate::emulation::quit_combo::plugged()
}

/// Opens a folder in the file manager.
pub(crate) fn open_folder(dir: &Path) -> std::io::Result<()> {
    Command::new("explorer.exe").arg(dir).spawn().map(|_| ())
}
