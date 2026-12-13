//! Linux shortcuts: desktop entries (`.desktop`), on the desktop when there is one, else in the
//! applications' menu.

use super::*;

/// One argument of an `Exec` line. Inside quotes, `"`, `\``, `$` and `\` take a backslash, which the
/// file writes twice; a `%` would start a field of the desktop's own.
fn quoted(arg: &str) -> String {
    let mut out = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value on its line: line breaks and backslashes are written as the format wants them.
fn line(value: &str) -> String {
    value.replace('\\', "\\\\").replace(['\n', '\r'], " ")
}

fn entry_of(game: &GameEntry, icon: Option<&Path>) -> String {
    let exec: Vec<String> =
        std::iter::once(&game.exe_path).chain(&game.launch_args).map(|part| quoted(part)).collect();
    let mut entry = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\nPath={}\nTerminal=false\nCategories=Game;\n",
        line(&game.name),
        exec.join(" "),
        line(&starting_folder(game)),
    );
    if let Some(icon) = icon {
        entry.push_str(&format!("Icon={}\n", line(&icon.to_string_lossy())));
    }
    entry
}

/// What a desktop entry starts.
fn exec_of(entry: &str) -> Option<&str> {
    entry.lines().find(|line| line.starts_with("Exec="))
}

/// Writes the `entry` of `game` at `place`, or at `other` when the entry there starts something else.
fn write_entry(game: &GameEntry, entry: &str, place: &Path, other: &Path) -> Result<PathBuf, String> {
    let program = format!("Exec={}", quoted(&game.exe_path));
    let plays_it = |exec: &str| rom_of(game).is_some_and(|rom| exec.starts_with(&program) && exec.ends_with(&quoted(rom)));
    let taken = fs::read_to_string(place)
        .is_ok_and(|there| exec_of(&there) != exec_of(entry) && !exec_of(&there).is_some_and(plays_it));
    let path = if taken { other } else { place };
    crate::config::write_atomic(path, entry.as_bytes())?;
    // The desktop starts an entry its owner made a program of
    crate::system::let_run(path);
    Ok(path.to_path_buf())
}

/// Puts a shortcut to `game` on the desktop, with its HD icon.
pub fn create_desktop_shortcut(game: &GameEntry, rounded_icon: bool) -> Result<String, String> {
    let folder = dirs::desktop_dir()
        .filter(|desktop| desktop.is_dir())
        .or_else(|| dirs::data_dir().map(|data| data.join("applications")))
        .ok_or("DESKTOP_NOT_FOUND")?;
    let cover = game.cover_path.as_deref().map(Path::new).filter(|cover| cover.is_file());
    let icon = cover.and_then(|cover| generate_icon(cover, &game.id, rounded_icon).ok());
    let (place, other) = shortcut_places(game, &folder, "desktop");
    write_entry(game, &entry_of(game, icon.as_deref()), &place, &other).map(|path| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, exe: &str, args: &[&str]) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": "game-0123456789abcdef", "name": name, "platform": "N64", "adapter": "recomp_manifest",
            "install_dir": "", "data_dir": "", "exe_path": exe, "launch_args": args, "repo": null,
            "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap()
    }

    #[test]
    fn a_desktop_entry_starts_its_game_whatever_its_path_holds() {
        let entry = entry_of(
            &game("Zelda", "/home/p/Mes jeux/50% \"N64\"/gopher64", &["--fullscreen", "/roms/$x\\y.z64"]),
            Some(Path::new("/home/p/icon.png")),
        );
        let lines: Vec<&str> = entry.lines().collect();
        assert_eq!(lines[0], "[Desktop Entry]");
        assert!(lines.contains(&r#"Exec="/home/p/Mes jeux/50%% \\"N64\\"/gopher64" "--fullscreen" "/roms/\\$x\\\\y.z64""#), "{entry}");
        assert!(lines.contains(&r#"Path=/home/p/Mes jeux/50% "N64""#), "{entry}");
        assert!(lines.contains(&"Icon=/home/p/icon.png") && lines.contains(&"Terminal=false"));
    }

    #[test]
    fn two_games_of_one_name_keep_two_entries() {
        let dir = std::env::temp_dir().join(format!("mango-entry-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let place = |args: &[&str]| {
            let mut game = game("Magical Tetris Challenge", "/engine/gopher64", args);
            game.rom = Some(serde_json::from_value(serde_json::json!({ "path": args.last(), "game_code": "" })).unwrap());
            let (place, other) = shortcut_places(&game, &dir, "desktop");
            write_entry(&game, &entry_of(&game, None), &place, &other).unwrap()
        };
        let (first, second) = (place(&["/roms/a.z64"]), place(&["/roms/b.z64"]));
        assert_ne!(first, second);
        assert!(crate::system::may_run(&first), "the desktop starts it");
        // The same game again, in full screen since: its own entry
        for args in [&["/roms/a.z64"][..], &["--fullscreen", "/roms/a.z64"]] {
            assert_eq!(place(args), first);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
