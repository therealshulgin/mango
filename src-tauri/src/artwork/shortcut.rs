//! Desktop shortcuts to a game, with its HD icon: a `.lnk` on Windows, a `.desktop` on Linux.
//!
//! They start Mango, told which game (`backstage`). They used to start the game's own program: no play time
//! was counted, Minus and Plus did nothing, and an emulated game had the controllers of the day the
//! shortcut was made.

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

/// What tells an emulated game from the others its engine plays, in a shortcut made up to Mango 0.7.6:
/// its ROM, among the arguments.
fn rom_of(game: &GameEntry) -> Option<&str> {
    game.rom.as_ref().map(|rom| rom.path.as_str())
}

/// What a shortcut starts: this Mango, and what it is told.
fn start_of(game: &GameEntry) -> Result<(PathBuf, [String; 2]), String> {
    let mango = crate::system::own_file().ok_or("SHORTCUT_FAILED|Mango")?;
    Ok((mango, [crate::backstage::PLAY.to_string(), game.id.clone()]))
}

fn folder_of(program: &Path) -> String {
    program.parent().map(|folder| folder.to_string_lossy().into_owned()).unwrap_or_default()
}
