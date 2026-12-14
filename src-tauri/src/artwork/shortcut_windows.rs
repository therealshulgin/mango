//! Windows shortcuts (`.lnk`), made by Windows' own scripting host.

use super::*;
use crate::system::{one_line, tool};
use std::os::windows::process::CommandExt;
use std::process::Command;

/// Static script: every dynamic value is read from the environment, never spliced into code.
/// A shortcut of the same name that starts another program, or the same program with other
/// arguments, is never replaced: the name with a short id is used instead. The arguments matter
/// because every emulated game starts the same `gopher64.exe`, only the ROM differs, so two N64
/// games of the same title shared one shortcut before (R2-EXEC-10). One that plays the same ROM is
/// the game's own, made by an earlier Mango or with other settings. Every field is rewritten, so
/// nothing of an older shortcut survives. Prints the path it saved.
const SHORTCUT_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
    $ws = New-Object -ComObject WScript.Shell; \
    $lnk = $env:MANGO_LNK; \
    if (Test-Path -LiteralPath $lnk) { $ex = $ws.CreateShortcut($lnk); \
        $mine = ($ex.Arguments -eq [string]$env:MANGO_ARGS) -or ($env:MANGO_ROM -and (' ' + $ex.Arguments + ' ').IndexOf(' ' + $env:MANGO_ROM + ' ', [StringComparison]::OrdinalIgnoreCase) -ge 0); \
        if (($ex.TargetPath -ne $env:MANGO_TARGET) -or -not $mine) { $lnk = $env:MANGO_LNK_ALT } }; \
    $s = $ws.CreateShortcut($lnk); \
    $s.TargetPath = $env:MANGO_TARGET; \
    $s.WorkingDirectory = $env:MANGO_WORKDIR; \
    $s.Arguments = [string]$env:MANGO_ARGS; \
    if ($env:MANGO_ICON) { $s.IconLocation = $env:MANGO_ICON + ',0' } else { $s.IconLocation = $env:MANGO_TARGET + ',0' }; \
    $s.Save(); \
    [Console]::Out.Write($lnk)";

/// Creates a Windows Desktop `.lnk` shortcut with HD `.ico`, TargetPath, Arguments, and WorkingDirectory.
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

    let working_dir = starting_folder(game);

    let args_str = one_line(&game.launch_args);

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
    .env("MANGO_TARGET", &game.exe_path)
    .env("MANGO_WORKDIR", &working_dir)
    .env("MANGO_ARGS", &args_str)
    .env("MANGO_ROM", rom_of(game).map(|rom| one_line(&[rom.to_string()])).unwrap_or_default())
    .env(
        "MANGO_ICON",
        icon_location
            .filter(|ico| Path::new(ico).is_file())
            .unwrap_or_default(),
    );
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

    /// Runs `SHORTCUT_SCRIPT` with the given target/args into a temporary "desktop", and returns
    /// the `.lnk` path it saved.
    fn run_script(lnk: &Path, alt: &Path, target: &str, args: &str, rom: &str) -> String {
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", SHORTCUT_SCRIPT])
            .env("MANGO_LNK", lnk)
            .env("MANGO_LNK_ALT", alt)
            .env("MANGO_TARGET", target)
            .env("MANGO_WORKDIR", lnk.parent().unwrap())
            .env("MANGO_ARGS", args)
            .env("MANGO_ROM", rom)
            .env("MANGO_ICON", "")
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// Two emulated games share `gopher64.exe`; only the ROM in the arguments differs. They must
    /// get two shortcuts, not one overwriting the other (R2-EXEC-10).
    #[test]
    fn two_emulated_games_keep_two_shortcuts() {
        let desk = std::env::temp_dir().join(format!("mango-lnk-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&desk).unwrap();
        let target = r"C:\engine\gopher64.exe";
        let lnk = desk.join("Magical Tetris Challenge.lnk");
        let (europe, usa) = (r#""C:\roms\MTC (Europe).z64""#, r#""C:\roms\MTC (USA).z64""#);
        let in_full = |rom: &str| format!("--fullscreen {rom}");
        let first = run_script(&lnk, &desk.join("Magical Tetris Challenge (abc111).lnk"), target, &in_full(europe), europe);
        let second = run_script(&lnk, &desk.join("Magical Tetris Challenge (def222).lnk"), target, &in_full(usa), usa);
        assert_ne!(first, second, "the second game must not reuse the first's shortcut");
        assert!(Path::new(&first).is_file() && Path::new(&second).is_file());
        let count = fs::read_dir(&desk).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "lnk")).count();
        assert_eq!(count, 2, "two distinct .lnk files");

        // The same game again (same target and ROM), in a window since: its own is replaced
        for args in [in_full(europe), europe.to_string()] {
            let again = run_script(&lnk, &desk.join("Magical Tetris Challenge (abc111).lnk"), target, &args, europe);
            assert_eq!(again, first);
        }
        // A game on two discs, whose second one comes last
        let two = format!("{} {}", in_full(europe), r#"-e "C:\roms\MTC (Europe) (Disc 2).z64""#);
        assert_eq!(run_script(&lnk, &desk.join("Magical Tetris Challenge (abc111).lnk"), target, &two, europe), first);
        // A game that is not emulated has its arguments alone to be told by
        let other = run_script(&lnk, &desk.join("Magical Tetris Challenge (abc111).lnk"), target, &in_full(europe), "");
        assert_ne!(other, first);
        let _ = fs::remove_dir_all(&desk);
    }
}
