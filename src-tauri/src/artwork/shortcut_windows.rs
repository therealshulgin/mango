//! Windows shortcuts (`.lnk`), made by Windows' own scripting host.

use super::*;
use crate::system::{one_line, tool};
use std::os::windows::process::CommandExt;
use std::process::Command;

/// Static script: every dynamic value is read from the environment, never spliced into code.
/// A shortcut of the same name that starts something else is never replaced: the name with a short id
/// is used instead. The game's own is the one that names it to Mango, or, made by an earlier Mango, the
/// one that starts its program, with its ROM for an emulated game: every one of those starts the same
/// `gopher64.exe`, and two N64 games of the same title shared one shortcut before (R2-EXEC-10). Every
/// field is rewritten, so nothing of an older shortcut survives. Prints the path it saved.
const SHORTCUT_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
    $ws = New-Object -ComObject WScript.Shell; \
    $lnk = $env:MANGO_LNK; \
    if (Test-Path -LiteralPath $lnk) { $ex = $ws.CreateShortcut($lnk); \
        $plays = (-not $env:MANGO_ROM) -or ((' ' + $ex.Arguments + ' ').IndexOf(' ' + $env:MANGO_ROM + ' ', [StringComparison]::OrdinalIgnoreCase) -ge 0); \
        $mine = ($ex.Arguments -eq $env:MANGO_ARGS) -or (($ex.TargetPath -eq $env:MANGO_GAME) -and $plays); \
        if (-not $mine) { $lnk = $env:MANGO_LNK_ALT } }; \
    $s = $ws.CreateShortcut($lnk); \
    $s.TargetPath = $env:MANGO_TARGET; \
    $s.WorkingDirectory = $env:MANGO_WORKDIR; \
    $s.Arguments = $env:MANGO_ARGS; \
    $s.IconLocation = $env:MANGO_ICON + ',0'; \
    $s.Save(); \
    [Console]::Out.Write($lnk)";

/// Puts a shortcut to `game` on the desktop, with its HD icon.
pub fn create_desktop_shortcut(game: &GameEntry, rounded_icon: bool) -> Result<String, String> {
    let desktop = dirs::desktop_dir().ok_or("DESKTOP_NOT_FOUND")?;
    let (lnk_path, alt_path) = shortcut_places(game, &desktop, "lnk");

    // Ensure an HD .ico exists (generate from cover_path if available, else existing icon_path)
    let icon_location: Option<String> = if let Some(cover) = &game.cover_path {
        let cp = Path::new(cover);
        if cp.is_file() {
            generate_hd_ico(cp, &game.id, rounded_icon)
                .ok()
                .map(|p| p.to_string_lossy().to_string())
        } else {
            game.icon_path.clone()
        }
    } else {
        game.icon_path.clone()
    };

    let (mango, told) = start_of(game)?;
    // Without a cover, a recomp's program has its icon; an emulator's says nothing of the game
    let program = if game.rom.is_some() { mango.clone() } else { PathBuf::from(&game.exe_path) };
    let icon = icon_location.map(PathBuf::from).filter(|ico| ico.is_file()).unwrap_or(program);

    let mut ps = Command::new(tool("powershell.exe"));
    ps.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        SHORTCUT_SCRIPT,
    ])
    .env("MANGO_LNK", &lnk_path)
    .env("MANGO_LNK_ALT", &alt_path)
    .env("MANGO_TARGET", &mango)
    .env("MANGO_WORKDIR", folder_of(&mango))
    .env("MANGO_ARGS", one_line(&told))
    .env("MANGO_GAME", &game.exe_path)
    .env("MANGO_ROM", rom_of(game).map(|rom| one_line(&[rom.to_string()])).unwrap_or_default())
    .env("MANGO_ICON", &icon);
    ps.creation_flags(0x08000000);
    let output = ps
        .output()
        .map_err(|e| format!("SHORTCUT_FAILED|{}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // On one line: a coded error ends with its line
        return Err(format!("SHORTCUT_FAILED|{}", stderr.trim().replace(['\r', '\n'], " ")));
    }
    let saved = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(if saved.is_empty() {
        lnk_path.to_string_lossy().to_string()
    } else {
        saved
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    const MANGO: &str = r"C:\Mango\Mango.exe";

    /// Makes the shortcut of the game `id`, which `program` plays with `rom`, on a temporary "desktop", and
    /// returns the `.lnk` path it saved.
    fn run_script(lnk: &Path, alt: &Path, id: &str, program: &str, rom: &str) -> String {
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", SHORTCUT_SCRIPT])
            .env("MANGO_LNK", lnk)
            .env("MANGO_LNK_ALT", alt)
            .env("MANGO_TARGET", MANGO)
            .env("MANGO_WORKDIR", lnk.parent().unwrap())
            .env("MANGO_ARGS", format!("--play {id}"))
            .env("MANGO_GAME", program)
            .env("MANGO_ROM", rom)
            .env("MANGO_ICON", MANGO)
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// What a shortcut starts, and with what: as Windows reads it.
    fn read(lnk: &str) -> (String, String) {
        let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LNK); [Console]::Out.Write($s.TargetPath + '|' + $s.Arguments)";
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("LNK", lnk)
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).to_string();
        let (target, args) = said.split_once('|').unwrap();
        (target.to_string(), args.to_string())
    }

    /// As Mango made them up to 0.7.6: straight to the game's program.
    fn earlier(lnk: &Path, program: &str, args: &str) {
        let script = "$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LNK); $s.TargetPath = $env:TO; $s.Arguments = $env:ARGS; $s.Save()";
        let made = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("LNK", lnk)
            .env("TO", program)
            .env("ARGS", args)
            .creation_flags(0x08000000)
            .status()
            .unwrap();
        assert!(made.success() && lnk.is_file());
    }

    /// Two emulated games share `gopher64.exe`; only the ROM in the arguments differs. They must
    /// get two shortcuts, not one overwriting the other (R2-EXEC-10).
    #[test]
    fn two_games_of_one_title_keep_two_shortcuts() {
        let desk = std::env::temp_dir().join(format!("mango-lnk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&desk).unwrap();
        let engine = r"C:\engine\gopher64.exe";
        let lnk = desk.join("Magical Tetris Challenge.lnk");
        let (europe, usa) = (r#""C:\roms\MTC (Europe).z64""#, r#""C:\roms\MTC (USA).z64""#);
        let place = |id: &str| desk.join(format!("Magical Tetris Challenge ({id}).lnk"));
        let make = |id: &str, rom: &str| run_script(&lnk, &place(id), id, engine, rom);
        let first = make("n64-abc111", europe);
        assert_eq!(read(&first), (MANGO.to_string(), "--play n64-abc111".to_string()));
        let second = make("n64-def222", usa);
        assert_ne!(first, second, "the second game must not reuse the first's shortcut");
        assert_eq!(read(&second).1, "--play n64-def222");
        // The same game again: its own is replaced
        assert_eq!(make("n64-abc111", europe), first);
        assert_eq!(fs::read_dir(&desk).unwrap().count(), 2, "two distinct .lnk files");

        // One made by an earlier Mango starts the engine with the game's ROM: replaced, on two discs too
        for args in [format!("--fullscreen {europe}"), europe.to_string(), format!(r#"{europe} -e "C:\roms\Disc 2.iso""#)] {
            earlier(&lnk, engine, &args);
            assert_eq!(make("n64-abc111", europe), first, "{args}");
            assert_eq!(read(&first).1, "--play n64-abc111");
        }
        earlier(&lnk, engine, &format!("--fullscreen {usa}"));
        assert_eq!(make("n64-abc111", europe), place("n64-abc111").to_string_lossy());
        let _ = fs::remove_dir_all(&desk);
    }

    #[test]
    fn a_recomp_s_earlier_shortcut_is_replaced_and_no_other() {
        let desk = std::env::temp_dir().join(format!("mango-lnk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&desk).unwrap();
        let (lnk, other) = (desk.join("Zelda.lnk"), desk.join("Zelda (ab12cd).lnk"));
        let program = r"C:\Games\Zelda\zelda.exe";
        earlier(&lnk, program, "--fullscreen");
        assert_eq!(run_script(&lnk, &other, "game-ab12cd", program, ""), lnk.to_string_lossy());
        // The player's own, to something else
        earlier(&lnk, r"C:\Emulators\other.exe", "");
        assert_eq!(run_script(&lnk, &other, "game-ab12cd", program, ""), other.to_string_lossy());
        assert_eq!(read(&lnk.to_string_lossy()).0, r"C:\Emulators\other.exe");
        let _ = fs::remove_dir_all(&desk);
    }
}
