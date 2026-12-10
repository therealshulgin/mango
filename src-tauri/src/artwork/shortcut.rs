//! Desktop shortcuts to a game, with its HD icon.

use super::*;

/// Quotes one argument following the `CommandLineToArgvW` rules (backslashes doubled only
/// before a quote or the closing quote).
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat('\\').take(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat('\\').take(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat('\\').take(backslashes * 2));
    out.push('"');
    out
}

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

/// Static script: every dynamic value is read from the environment, never spliced into code.
/// A shortcut of the same name that starts another program (another project of the same game,
/// an emulator) is never replaced: the name with a short id is used instead. Every field is
/// rewritten, so nothing of an older shortcut survives. Prints the path it saved.
const SHORTCUT_SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
    $ws = New-Object -ComObject WScript.Shell; \
    $lnk = $env:MANGO_LNK; \
    if ((Test-Path -LiteralPath $lnk) -and ($ws.CreateShortcut($lnk).TargetPath -ne $env:MANGO_TARGET)) { $lnk = $env:MANGO_LNK_ALT }; \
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
    let shortcut_name = safe_shortcut_name(&game.name);
    let lnk_path = desktop.join(format!("{}.lnk", shortcut_name));
    // Used when a shortcut of that name already starts something else
    let short_id: String = {
        let chars: Vec<char> = game.id.chars().collect();
        chars[chars.len().saturating_sub(6)..].iter().collect()
    };
    let alt_path = desktop.join(format!("{} ({}).lnk", shortcut_name, short_id));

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

    let exe = Path::new(&game.exe_path);
    let working_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| game.data_dir.clone());

    let args_str = game
        .launch_args
        .iter()
        .map(|a| quote_windows_arg(a))
        .collect::<Vec<_>>()
        .join(" ");

    let mut ps = Command::new("powershell.exe");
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
    .env(
        "MANGO_ICON",
        icon_location
            .filter(|ico| Path::new(ico).is_file())
            .unwrap_or_default(),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        ps.creation_flags(0x08000000);
    }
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
