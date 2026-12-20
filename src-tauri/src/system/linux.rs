//! Linux: a program is known by what it holds and by its rights, not by its name.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

/// This system, as a manifest names it (`"os": ["linux"]`).
pub(crate) const NAME: &str = "linux";

/// Of the programs a manifest gives for every system, one this system starts: what is left once
/// Windows' and macOS' are put aside (`play.sh`, `HeyListen.AppImage`, `TurokRecompiled`).
pub(crate) fn starts(name: &str) -> bool {
    const OTHERS: [&str; 7] = [".exe", ".cmd", ".bat", ".ps1", ".app", ".command", ".dmg"];
    let lc = name.trim().to_lowercase();
    !lc.is_empty() && !OTHERS.iter().any(|ext| lc.ends_with(ext)) && !lc.contains(".app/")
}

/// What a file that can be started is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Program {
    AppImage,
    /// A compiled program.
    Binary,
    /// A shell script: often how a project starts its program, with its own libraries.
    Script,
}

/// What `path` is, when it can be started: its first bytes tell, since a zip made on another
/// system loses the rights. A library (`libSDL2-2.0.so.0`) is compiled too, but starts nothing.
pub(crate) fn program_kind(path: &Path) -> Option<Program> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".so") || name.contains(".so.") || !path.is_file() {
        return None;
    }
    let mut head = [0u8; 11];
    let read = File::open(path).and_then(|mut f| f.read(&mut head)).ok()?;
    match &head[..read] {
        [0x7f, b'E', b'L', b'F', .., b'A', b'I', _] => Some(Program::AppImage),
        [0x7f, b'E', b'L', b'F', ..] if name.ends_with(".appimage") => Some(Program::AppImage),
        [0x7f, b'E', b'L', b'F', ..] => Some(Program::Binary),
        [b'#', b'!', ..] if name.ends_with(".sh") || !name.contains('.') => Some(Program::Script),
        _ => None,
    }
}

/// A program the player could start.
pub(crate) fn is_program(path: &Path) -> bool {
    program_kind(path).is_some()
}

/// A native binary or AppImage (never a shell script), suitable for custom emulators.
pub(crate) fn is_native_binary(path: &Path) -> bool {
    matches!(program_kind(path), Some(Program::Binary | Program::AppImage))
}

/// Whether `path` carries the right to be started.
pub(crate) fn may_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

/// Whether an AppImage cannot show its files through FUSE here, and has to write them to a
/// temporary folder first: in a container, or for one made with an old runtime, which wants the
/// libfuse2 that distributions no longer install.
pub(crate) fn must_unpack_itself(path: &Path) -> bool {
    if program_kind(path) != Some(Program::AppImage) {
        return false;
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let has_tool = std::env::split_paths(&path_var).any(|dir| {
        ["fusermount3", "fusermount"].iter().any(|tool| dir.join(tool).is_file())
    });
    !has_tool || !Path::new("/dev/fuse").exists() || needs_libraries(path) && !has_libfuse2()
}

fn has_libfuse2() -> bool {
    ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib64", "/lib"]
        .iter()
        .any(|dir| Path::new(dir).join("libfuse.so.2").exists())
}

/// A 64-bit program that names the loader of its libraries (a `PT_INTERP` header): the new runtime
/// of AppImages holds all it needs, the old one does not.
fn needs_libraries(path: &Path) -> bool {
    const PT_INTERP: u32 = 3;
    let mut head = Vec::new();
    if File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_err() || head.len() < 64 {
        return false;
    }
    let number = |at: usize, size: usize| {
        head.get(at..at + size).map_or(0, |b| b.iter().rev().fold(0usize, |n, &b| n << 8 | usize::from(b)))
    };
    let (table, size, count) = (number(0x20, 8), number(0x36, 2), number(0x38, 2));
    (0..count.min(64)).any(|i| number(table.saturating_add(i * size), 4) == PT_INTERP as usize)
}

/// The system of the Steam Deck, for which some projects make a build of its own.
pub(crate) fn is_steam_os() -> bool {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    release.lines().any(|line| matches!(line.trim(), "ID=steamos" | "ID=\"steamos\""))
}

/// The name a program of the catalog (`topgear.exe`) goes by on this system.
pub(crate) fn program_name(exe: &str) -> &str {
    match exe.len().checked_sub(4) {
        Some(stem) if exe.is_char_boundary(stem) && exe[stem..].eq_ignore_ascii_case(".exe") => &exe[..stem],
        _ => exe,
    }
}

/// Gives a file the right to be started: a download has none, nor what a zip made on Windows
/// holds. Whoever may read it may start it.
pub(crate) fn let_run(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    let mode = meta.permissions().mode();
    let wanted = mode | ((mode & 0o444) >> 2);
    if wanted != mode {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(wanted));
    }
}

/// The file Mango's own updates replace: its AppImage. Installed another way, it is updated that way.
pub(crate) fn own_update_file() -> Option<PathBuf> {
    let variable = |name| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let (file, dir) = (variable("APPIMAGE")?, variable("APPDIR").filter(|dir| dir.parent().is_some())?);
    // Started from a terminal or a file manager that is an AppImage itself, Mango has its variables
    let exe = std::env::current_exe().ok()?;
    exe.starts_with(fs::canonicalize(&dir).unwrap_or(dir)).then_some(file)
}

/// The file the player starts Mango from: its AppImage, or its program where it is installed.
pub(crate) fn own_file() -> Option<PathBuf> {
    own_update_file().or_else(|| std::env::current_exe().ok())
}

/// With NVIDIA's own driver, WebKit's fast path leaves the window blank or ends it. Set before the
/// window is made, and for Mango alone; what the player set stays.
const NVIDIA_FIXES: [(&str, &str); 2] = [("WEBKIT_DISABLE_DMABUF_RENDERER", "1"), ("__NV_DISABLE_EXPLICIT_SYNC", "1")];

/// Those Mango set itself: no game is given them.
static SET_FOR_THE_WINDOW: OnceLock<Vec<&'static str>> = OnceLock::new();

/// What the window needs of its environment, before anything else is started.
pub(crate) fn prepare_window() {
    if !Path::new("/proc/driver/nvidia/version").exists() {
        return;
    }
    let unset = NVIDIA_FIXES.iter().filter(|(name, _)| std::env::var_os(name).is_none());
    let set = unset.map(|(name, value)| {
        std::env::set_var(name, value);
        *name
    });
    let _ = SET_FOR_THE_WINDOW.set(set.collect());
}

/// Whether WebKit draws the window without the graphics card, by Mango's choice or the player's.
pub(crate) fn plain_window() -> bool {
    ["WEBKIT_DISABLE_DMABUF_RENDERER", "WEBKIT_DISABLE_COMPOSITING_MODE"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty() && value != "0"))
}

/// What Mango's AppImage sets for Mango alone, besides the lists of folders it adds its own to.
const MANGO_ONLY: [&str; 17] = [
    "APPDIR", "APPIMAGE", "ARGV0", "OWD", "GDK_PIXBUF_MODULE_FILE", "GIO_EXTRA_MODULES", "GSETTINGS_SCHEMA_DIR",
    "GST_PLUGIN_PATH", "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SCANNER", "GST_REGISTRY_REUSE_PLUGIN_SCANNER",
    "GTK_DATA_PREFIX", "GTK_EXE_PREFIX", "GTK_IM_MODULE_FILE", "GTK_PATH", "GTK_THEME", "PYTHONDONTWRITEBYTECODE",
];

/// Gives `command` the player's own environment. Mango's AppImage points its libraries and its GTK
/// at its own folder: a game would load those instead of the system's, and fail to start. Nor does
/// it start there: what stays open would keep the AppImage in use after Mango.
pub(crate) fn own_env(command: &mut Command) {
    if command.get_current_dir().is_none() {
        command.current_dir(dirs::home_dir().filter(|home| home.is_dir()).unwrap_or_else(|| "/".into()));
    }
    // Tauri's, for its own window
    command.env_remove("WEBKIT_GST_ALLOWED_URI_PROTOCOLS");
    for name in SET_FOR_THE_WINDOW.get().into_iter().flatten() {
        command.env_remove(name);
    }
    let Some(appdir) = std::env::var_os("APPDIR") else {
        return;
    };
    for (name, value) in without_appdir(std::env::vars_os(), &appdir) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// The variables to change (`Some`) or to take out (`None`) for a program that is not Mango's.
fn without_appdir(
    vars: impl Iterator<Item = (OsString, OsString)>,
    appdir: &OsStr,
) -> Vec<(OsString, Option<OsString>)> {
    let ours = |folder: &Path| folder.starts_with(appdir);
    vars.filter_map(|(name, value)| {
        if MANGO_ONLY.iter().any(|only| name == *only) {
            return Some((name, None));
        }
        let folders: Vec<_> = std::env::split_paths(&value).collect();
        if !folders.iter().any(|f| ours(f)) {
            return None;
        }
        let mut left: Vec<_> = folders.into_iter().filter(|f| !ours(f) && !f.as_os_str().is_empty()).collect();
        // There, the AppImage names the system's folder too, ahead of the player's own list
        if name == "XDG_DATA_DIRS" && left.first().is_some_and(|first| first == Path::new("/usr/share")) {
            left.remove(0);
        }
        let left = std::env::join_paths(left).ok().filter(|l| !l.is_empty());
        Some((name, left))
    })
    .collect()
}

/// Whether a controller is plugged in: the system gives each one a joystick (`js0`).
pub(crate) fn controller_plugged() -> bool {
    has_joystick(&fs::read_to_string("/proc/bus/input/devices").unwrap_or_default())
}

fn has_joystick(devices: &str) -> bool {
    devices
        .lines()
        .filter_map(|line| line.strip_prefix("H: Handlers="))
        .flat_map(str::split_whitespace)
        .any(|handler| handler.strip_prefix("js").is_some_and(|n| n.parse::<u32>().is_ok()))
}

/// Asks whether to try again, before Mango has a window of its own: with what the desktop asks with.
pub(crate) fn ask_again(text: &str) -> bool {
    let ask = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args);
        own_env(&mut command);
        command.status().ok().map(|status| status.success())
    };
    ask("zenity", &["--question", "--no-markup", "--title=Mango", "--text", text])
        .or_else(|| ask("kdialog", &["--title", "Mango", "--warningyesno", text]))
        .unwrap_or_else(|| {
            eprintln!("{text}");
            false
        })
}

/// Opens a folder in the player's file manager.
pub(crate) fn open_folder(dir: &Path) -> std::io::Result<()> {
    open(dir.as_os_str())
}

/// Opens a folder or a page with the program the player uses for it.
pub(crate) fn open(target: &OsStr) -> std::io::Result<()> {
    let mut command = Command::new("xdg-open");
    command.arg(target);
    own_env(&mut command);
    let mut opener = command.spawn()?;
    std::thread::spawn(move || opener.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-system-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_this_system_s_programs_are_kept() {
        for name in ["play.sh", "HeyListen.AppImage", "TurokRecompiled", "AppRun", "usr/bin/penguin", "game/xcx"] {
            assert!(starts(name), "{name}");
        }
        for name in ["HeyListen.exe", "recomplauncher.CMD", "setup.command", "Strikers Recomp.app", "X.app/Contents/MacOS/x", ""] {
            assert!(!starts(name), "{name}");
        }
        assert_eq!(program_name("topgear.exe"), "topgear");
        assert_eq!(program_name("zamn"), "zamn");
        assert_eq!(program_name("é.x"), "é.x");
    }

    #[test]
    fn a_program_is_known_by_what_it_holds() {
        let dir = folder();
        let elf = b"\x7fELF\x02\x01\x01\0\0\0\0\0";
        for (name, bytes, kind) in [
            ("Game", &elf[..], Some(Program::Binary)),
            ("pd.x86_64", &elf[..], Some(Program::Binary)),
            ("Game.AppImage", b"\x7fELF\x02\x01\x01\0AI\x02", Some(Program::AppImage)),
            ("old.appimage", &elf[..], Some(Program::AppImage)),
            ("play.sh", b"#!/bin/sh\n", Some(Program::Script)),
            ("AppRun", b"#!/bin/bash\n", Some(Program::Script)),
            ("install-desktop.py", b"#!/usr/bin/env python3\n", None),
            ("libSDL2-2.0.so.0", &elf[..], None),
            ("mhgugame.so", &elf[..], None),
            ("Game.exe", b"MZ\x90\0", None),
            ("README", b"Read me", None),
            ("empty", b"", None),
        ] {
            let path = dir.join(name);
            fs::write(&path, bytes).unwrap();
            assert_eq!(program_kind(&path), kind, "{name}");
        }
        // A download may not be started until Mango lets it
        let game = dir.join("Game");
        assert!(!may_run(&game));
        let_run(&game);
        assert!(may_run(&game));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_controller_is_told_from_the_other_devices() {
        let keyboard = "N: Name=\"AT Keyboard\"\nH: Handlers=sysrq kbd event0 leds\nB: EV=120013\n";
        let pad = "N: Name=\"Nintendo Co., Ltd. Pro Controller\"\nH: Handlers=event7 js0\nB: EV=20001b\n";
        assert!(!has_joystick(keyboard));
        assert!(has_joystick(&format!("{keyboard}\n{pad}")));
    }

    #[test]
    fn a_game_does_not_get_the_libraries_of_mango_s_appimage() {
        let appdir = "/tmp/.mount_MangoAbc";
        let vars = [
            ("LD_LIBRARY_PATH", "/tmp/.mount_MangoAbc/usr/lib:/tmp/.mount_MangoAbc/usr/lib64:/opt/cuda/lib"),
            ("PATH", "/tmp/.mount_MangoAbc/usr/bin:/usr/local/bin:/usr/bin"),
            ("PYTHONHOME", "/tmp/.mount_MangoAbc/usr"),
            ("APPDIR", appdir),
            ("GTK_THEME", "Adwaita"),
            ("HOME", "/home/player"),
            ("XDG_DATA_DIRS", "/tmp/.mount_MangoAbc/usr/share/:/usr/share:/usr/local/share:/usr/share"),
            ("GDK_BACKEND", "x11"),
            // Another folder whose name only starts the same
            ("OTHER", "/tmp/.mount_MangoAbcdef/lib"),
        ];
        let vars = vars.iter().map(|(n, v)| (OsString::from(n), OsString::from(v)));
        let mut changes = without_appdir(vars, OsStr::new(appdir));
        changes.sort();
        let text = |s: &str| OsString::from(s);
        assert_eq!(
            changes,
            [
                (text("APPDIR"), None),
                (text("GTK_THEME"), None),
                (text("LD_LIBRARY_PATH"), Some(text("/opt/cuda/lib"))),
                (text("PATH"), Some(text("/usr/local/bin:/usr/bin"))),
                (text("PYTHONHOME"), None),
                (text("XDG_DATA_DIRS"), Some(text("/usr/local/share:/usr/share"))),
            ]
        );
    }
}
