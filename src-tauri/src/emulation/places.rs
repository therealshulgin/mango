//! Where each emulator keeps its data: Mango's own copy, or the player's.

use super::*;

/// Resolves Cemu's `(config_dir, data_dir)` on the active OS (portable on Windows, XDG or Flatpak on Linux).
pub fn cemu_dirs() -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = engine::engine_dir(&engine::CEMU);
    #[cfg(windows)]
    {
        cemu::config_and_data_dirs(&dir, false)
    }
    #[cfg(not(windows))]
    {
        let is_flatpak = matches!(
            linux_engines::detect_linux_engine(library::WIIU.platform, None, None),
            Some(linux_engines::LinuxEngineCommand::Flatpak { .. })
        );
        cemu::config_and_data_dirs(&dir, is_flatpak)
    }
}

/// Unified Switch `user/` resolver for Lichii & Eden:
/// - For a `custom_exe`, the player's own emulator, the folder it reads itself: its portable
///   `<custom_dir>/user` when there is one, else `%APPDATA%\<app>` under Windows and
///   `~/.local/share/<app>` under Linux (path_util.cpp). Mango never makes it portable: it would
///   no longer see the saves, NAND, mods and settings it has.
/// - Otherwise uses Mango's managed `<engine_dir>/user` (under Linux without one, the player's
///   system binary, as a `custom_exe`).
pub(crate) fn switch_user_dir(
    console: &str,
    custom_exe: Option<&Path>,
    engine_dir: &Path,
) -> std::path::PathBuf {
    let app_name = switch_app_name(console);
    if let Some(exe) = custom_exe {
        if let Some(custom_dir) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
            let portable = custom_dir.join("user");
            // Mango's own copy, which the library gives as its exe, is portable before its first game too
            if portable.is_dir() || custom_dir == engine_dir {
                return portable;
            }
        }
        return dirs::data_dir()
            .map(|d| d.join(app_name))
            .unwrap_or_else(|| engine_dir.join("user"));
    }
    #[cfg(not(windows))]
    {
        let pin = if console == "Switch 2" {
            &engine::LICHII
        } else {
            &engine::EDEN
        };
        let managed_exe = engine::is_installed(pin).then(|| engine::exe_path(pin));
        if managed_exe.is_none() {
            if let Some(linux_engines::LinuxEngineCommand::Binary(sys_exe)) =
                linux_engines::detect_linux_engine(console, None, None)
            {
                return switch_user_dir(console, Some(&sys_exe), engine_dir);
            }
        }
    }
    engine_dir.join("user")
}

/// Resolves the `qt-config.ini` path corresponding to `switch_user_dir`.
pub(crate) fn switch_config_path(
    console: &str,
    custom_exe: Option<&Path>,
    engine_dir: &Path,
) -> std::path::PathBuf {
    let user = switch_user_dir(console, custom_exe, engine_dir);
    // Under Windows the settings are in `<data>/config`, portable or not; under Linux, those of an
    // emulator that is not portable are in its XDG config folder
    if cfg!(windows) || user.file_name().is_some_and(|n| n == "user") {
        return user.join("config").join("qt-config.ini");
    }
    let app_name = switch_app_name(console);
    dirs::config_dir()
        .map(|d| d.join(app_name).join("qt-config.ini"))
        .unwrap_or_else(|| user.join("config").join("qt-config.ini"))
}

/// Updates `exe_path`, `data_dir`, `saves_dir`, `mods_dir` and `logs_dir` on all emulated Switch 1 /
/// Switch 2 entries in `library` when `custom_exe` changes in emulator settings.
pub(crate) fn refresh_switch_library_paths(library: &mut [GameEntry], config: &MangoConfig) -> bool {
    let mut changed = false;
    for g in library.iter_mut() {
        if !library::is_emulated(g) {
            continue;
        }
        let (pin, custom_raw) = match g.platform.as_str() {
            "Switch 2" => (&engine::LICHII, config.emulator_settings.lichii.custom_exe.as_deref()),
            "Switch" => (&engine::EDEN, config.emulator_settings.eden.custom_exe.as_deref()),
            _ => continue,
        };
        let custom = engine::resolve_custom_exe(custom_raw);
        let dir = engine::engine_dir(pin);
        let user = switch_user_dir(&g.platform, custom.as_deref(), &dir);
        let next_exe = custom
            .unwrap_or_else(|| engine::exe_path(pin))
            .to_string_lossy()
            .into_owned();
        let next_data = user.to_string_lossy().into_owned();
        let next_saves = Some(
            user.join("nand")
                .join("user")
                .join("save")
                .join("0000000000000000")
                .to_string_lossy()
                .into_owned(),
        );
        let next_mods = g.rom.as_ref().and_then(|r| {
            let code = r.game_code.trim();
            (code.len() == 16 && code.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| user.join("load").join(code.to_ascii_uppercase()).to_string_lossy().into_owned())
        });
        let next_logs = Some(user.join("log").to_string_lossy().into_owned());
        if g.exe_path != next_exe
            || g.data_dir != next_data
            || g.saves_dir != next_saves
            || g.mods_dir != next_mods
            || g.logs_dir != next_logs
        {
            g.exe_path = next_exe;
            g.data_dir = next_data;
            g.saves_dir = next_saves;
            g.mods_dir = next_mods;
            g.logs_dir = next_logs;
            changed = true;
        }
    }
    changed
}

