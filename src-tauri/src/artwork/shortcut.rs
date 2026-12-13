//! Desktop shortcuts to a game, with its HD icon: a `.lnk` on Windows, a `.desktop` on Linux.

use super::*;

#[cfg(windows)]
#[path = "shortcut_windows.rs"]
mod here;
#[cfg(not(windows))]
#[path = "shortcut_linux.rs"]
mod here;

pub use here::create_desktop_shortcut;

/// A game's name as a file can carry it.
fn safe_shortcut_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed: String = joined
        .trim_matches(|c: char| c == '.' || c == ' ')
        .chars()
        .take(100)
        .collect();
    if crate::catalog::is_safe_folder_name(&trimmed) {
        trimmed
    } else {
        "Mango Game".into()
    }
}

/// Where the shortcut of `game` goes in `folder`, and the second place, used when a shortcut of that
/// name already starts something else.
fn shortcut_places(game: &GameEntry, folder: &Path, extension: &str) -> (PathBuf, PathBuf) {
    let name = safe_shortcut_name(&game.name);
    let chars: Vec<char> = game.id.chars().collect();
    let short_id: String = chars[chars.len().saturating_sub(6)..].iter().collect();
    let place = |name: String| folder.join(format!("{name}.{extension}"));
    (place(name.clone()), place(format!("{name} ({short_id})")))
}

/// What tells an emulated game from the others its engine plays: its ROM, the last argument. The
/// rest changes with the settings, and between two versions of Mango.
fn rom_of(game: &GameEntry) -> Option<&str> {
    game.rom.as_ref().map(|rom| rom.path.as_str())
}

/// The folder a game starts from.
fn starting_folder(game: &GameEntry) -> String {
    let exe = Path::new(&game.exe_path);
    exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| game.data_dir.clone())
}
