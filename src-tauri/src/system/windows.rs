//! Windows: a program is known by its extension, and a folder opens in the Explorer.

use std::path::{Path, PathBuf};
use std::process::Command;

/// This system, as a manifest names it (`"os": ["windows"]`).
pub(crate) const NAME: &str = "windows";

/// Of the programs a manifest gives for every system, one this system starts.
pub(crate) fn starts(name: &str) -> bool {
    let lc = name.to_lowercase();
    lc.ends_with(".exe") || lc.ends_with(".cmd") || lc.ends_with(".bat")
}

/// A native binary executable (never a shell script or UNC share), suitable for custom emulators.
pub(crate) fn is_native_binary(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\") || text.starts_with("//") {
        return false;
    }
    if matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(p))
            if matches!(
                p.kind(),
                std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..)
            )
    ) {
        return false;
    }
    is_program(path)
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

/// Asks whether to try again, before Mango has a window of its own.
pub(crate) fn ask_again(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL, MB_SETFOREGROUND};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Mango"));
    // SAFETY: two texts that end with a zero and outlive the call
    let answer = unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) };
    answer == IDRETRY
}

/// Opens a folder in the file manager, whose path it is given as the player would write it.
pub(crate) fn open_folder(dir: &Path) -> std::io::Result<()> {
    let text = dir.to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\") {
        Some(share) if share.starts_with(r"UNC\") => format!(r"\\{}", &share[4..]),
        Some(local) => local.to_string(),
        None => text.into_owned(),
    };
    Command::new(tool("explorer.exe")).arg(plain).spawn().map(|_| ())
}

/// One of Windows' own programs, where Windows keeps it. By its name alone, one beside `Mango.exe`
/// would be started in its place: in the downloads folder, for one.
pub(crate) fn tool(name: &str) -> PathBuf {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    match name {
        "explorer.exe" => windows.join(name),
        "powershell.exe" => windows.join(r"System32\WindowsPowerShell\v1.0").join(name),
        _ => windows.join("System32").join(name),
    }
}

/// Windows PowerShell can inherit incompatible modules from a PowerShell 7 parent.
/// For signature checks and installation, use its own built-in cmdlets.
pub(crate) fn system_powershell() -> Command {
    let exe = tool("powershell.exe");
    let mut command = Command::new(&exe);
    command.env("PSModulePath", exe.with_file_name("Modules"));
    command.args(["-NoProfile", "-NonInteractive", "-Command"]);
    command
}

/// Arguments on one line, for a program or a `.cmd` to find them as they are: `CommandLineToArgvW`'s
/// rules (backslashes doubled before a quote or the closing one), and quotes around what a command
/// file would take for itself (`Tom & Jerry.z64`).
pub(crate) fn one_line(args: &[String]) -> String {
    args.iter().map(|arg| quoted(arg)).collect::<Vec<_>>().join(" ")
}

fn quoted(arg: &str) -> String {
    let clean: String = arg.chars().filter(|&c| !matches!(c, '\r' | '\n' | '\0')).collect();
    if !clean.is_empty()
        && !clean.contains([
            ' ', '\t', '\u{b}', '"', '&', '|', '<', '>', '^', '(', ')', ',', ';', '=', '%', '!',
        ])
    {
        return clean;
    }
    let mut out = String::with_capacity(clean.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for c in clean.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_programs_are_started_from_where_windows_keeps_them() {
        for name in ["powershell.exe", "taskkill.exe", "explorer.exe"] {
            let path = tool(name);
            assert!(path.is_absolute() && path.is_file(), "{}", path.display());
        }
    }

    #[test]
    fn signature_and_setup_cmdlets_come_from_windows_powershell() {
        use std::os::windows::process::CommandExt;
        let out = system_powershell()
            .arg(r#"$ErrorActionPreference = 'Stop'
                foreach ($name in 'Get-AuthenticodeSignature','Start-Process') {
                    $module = (Get-Command $name -CommandType Cmdlet).Module
                    if ($module.Path -notlike "$PSHOME\Modules\*") { exit 1 }
                }"#)
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn arguments_are_found_as_they_were_given() {
        use std::os::windows::process::CommandExt;
        let args = [
            "--fullscreen", r"C:\My games\", r#"say "hi""#, r"a\\b", "", "Tom & Jerry (Europe).z64", "a&b", "x=1;y,2", r#"\""#,
        ]
        .map(String::from);
        // Through a command file too, which passes them on
        let dir = std::env::temp_dir().join(format!("mango-args-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("echo.cmd");
        let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $args | ForEach-Object { '<' + $_ + '>' }";
        std::fs::write(dir.join("echo.ps1"), script).unwrap();
        let told = |line: &str, through_cmd: bool| {
            let ps = format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", dir.join("echo.ps1").display());
            std::fs::write(&file, format!("@\"{}\" {ps} %*\r\n", tool("powershell.exe").display())).unwrap();
            let mut command = match through_cmd {
                true => Command::new(tool("cmd.exe")),
                false => Command::new(tool("powershell.exe")),
            };
            match through_cmd {
                true => command.raw_arg(format!("/d /c \"\"{}\" {line}\"", file.display())),
                false => command.raw_arg(format!("{ps} {line}")),
            };
            let out = command.creation_flags(0x08000000).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.lines().map(|l| l.trim_start_matches('<').trim_end_matches('>').to_string()).collect::<Vec<_>>()
        };
        assert_eq!(told(&one_line(&args), false), args);
        let plain = ["--fullscreen", "Tom & Jerry (Europe).z64", "a&b", "x=1;y,2"].map(String::from);
        assert_eq!(told(&one_line(&plain), true), plain);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
