//! Linux system & Flatpak emulator resolution for consoles whose upstream builds ship via
//! Flathub or distro packages (Dolphin for GameCube/Wii, Cemu for Wii U) or custom AppImages
//! (Eden for Switch 1, Lichii for Switch 2).
//!
//! Security note: Cemu 2.6's GitHub Linux AppImage assets were tampered with in May 2026; on Linux
//! Mango therefore never auto-downloads that archive and instead drives the official Flathub
//! Flatpak (`info.cemu.Cemu`) or a system-installed Cemu binary.

#![cfg_attr(windows, allow(dead_code))]

use std::path::{Path, PathBuf};

/// How a Linux emulator binary is invoked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinuxEngineCommand {
    /// Direct binary or AppImage path.
    Binary(PathBuf),
    /// Official Flathub Flatpak (`flatpak run --branch=stable <app_id> ...`).
    Flatpak { flatpak_bin: PathBuf, app_id: &'static str },
}

impl LinuxEngineCommand {
    /// Executable path + prefix arguments placed before the emulator's own CLI flags.
    pub fn split(&self) -> (String, Vec<String>) {
        self.split_with_filesystems(&[])
    }

    /// Executable path + prefix arguments granting Flatpak access to `extra_fs` paths (ROMs, user
    /// config, saves) when launching a Flatpak-packaged emulator.
    pub fn split_with_filesystems(&self, extra_fs: &[&Path]) -> (String, Vec<String>) {
        match self {
            Self::Binary(path) => (path.to_string_lossy().into_owned(), Vec::new()),
            Self::Flatpak { flatpak_bin, app_id } => {
                let mut args = vec!["run".into(), "--branch=stable".into()];
                let mut seen = std::collections::HashSet::new();
                for path in extra_fs {
                    let s = path.to_string_lossy();
                    if !s.is_empty() && seen.insert(s.to_string()) {
                        args.push(format!("--filesystem={s}"));
                    }
                }
                args.push((*app_id).into());
                (flatpak_bin.to_string_lossy().into_owned(), args)
            }
        }
    }
}

/// Official Flathub Flatpak app ID for a console's emulator, if one exists.
pub fn flatpak_id_for(console: &str) -> Option<&'static str> {
    match console {
        "GameCube" | "Wii" => Some("org.DolphinEmu.dolphin-emu"),
        "Wii U" => Some("info.cemu.Cemu"),
        _ => None,
    }
}

/// Candidate PATH executable names for a console's emulator on Linux.
pub fn system_binary_names(console: &str) -> &'static [&'static str] {
    match console {
        "GameCube" | "Wii" => &["dolphin-emu", "dolphin-emu-nogui"],
        "Wii U" => &["Cemu", "cemu"],
        "Switch" => &["eden", "Eden.AppImage"],
        "Switch 2" => &["lichii", "Lichii.AppImage"],
        _ => &[],
    }
}

/// Pure resolver choosing the Linux command for `console`:
/// 1. Validated custom executable (when provided)
/// 2. Managed binary inside Mango's `engines/<id>/` folder
/// 3. System binary found in `path_dirs`
/// 4. Official Flathub Flatpak when `flatpak_bin` is present and `installed_flatpaks` includes it
pub fn resolve_linux_engine(
    console: &str,
    custom_exe: Option<&Path>,
    managed_exe: Option<&Path>,
    path_dirs: &[PathBuf],
    flatpak_bin: Option<&Path>,
    installed_flatpaks: &[String],
) -> Option<LinuxEngineCommand> {
    if let Some(custom) = custom_exe.filter(|p| p.is_file()) {
        return Some(LinuxEngineCommand::Binary(custom.to_path_buf()));
    }
    if let Some(managed) = managed_exe.filter(|p| p.is_file()) {
        return Some(LinuxEngineCommand::Binary(managed.to_path_buf()));
    }
    for name in system_binary_names(console) {
        for dir in path_dirs {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(LinuxEngineCommand::Binary(candidate));
            }
        }
    }
    if let (Some(fp), Some(app_id)) = (flatpak_bin.filter(|p| p.is_file()), flatpak_id_for(console)) {
        if installed_flatpaks.iter().any(|id| id == app_id) {
            return Some(LinuxEngineCommand::Flatpak {
                flatpak_bin: fp.to_path_buf(),
                app_id,
            });
        }
    }
    None
}

/// Resolves a console's Linux emulator against the live host `PATH` and Flatpak installation.
#[cfg(not(windows))]
pub fn detect_linux_engine(
    console: &str,
    custom_exe: Option<&Path>,
    managed_exe: Option<&Path>,
) -> Option<LinuxEngineCommand> {
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let flatpak_bin = path_dirs
        .iter()
        .map(|d| d.join("flatpak"))
        .find(|p| p.is_file());
    let installed_flatpaks = flatpak_bin
        .as_deref()
        .map(listed_flatpaks)
        .unwrap_or_default();
    resolve_linux_engine(
        console,
        custom_exe,
        managed_exe,
        &path_dirs,
        flatpak_bin.as_deref(),
        &installed_flatpaks,
    )
}

/// `flatpak list`, its answer kept a few seconds: asked for every Wii U game of a scan, it was started that
/// many times, a long wait on a Steam Deck with many of them.
#[cfg(not(windows))]
fn listed_flatpaks(flatpak_bin: &Path) -> Vec<String> {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    // Each flatpak program's answer, with when it came
    static KEPT: Mutex<Vec<(PathBuf, Instant, Vec<String>)>> = Mutex::new(Vec::new());
    const FRESH: Duration = Duration::from_secs(10);
    let mut kept = crate::guards::lock_recover(&KEPT);
    if let Some((_, _, list)) = kept.iter().find(|(bin, at, _)| bin == flatpak_bin && at.elapsed() < FRESH) {
        return list.clone();
    }
    let list = list_installed_flatpaks(flatpak_bin);
    kept.retain(|(bin, ..)| bin != flatpak_bin);
    kept.push((flatpak_bin.to_path_buf(), Instant::now(), list.clone()));
    list
}

#[cfg(not(windows))]
fn list_installed_flatpaks(flatpak_bin: &Path) -> Vec<String> {
    let mut cmd = std::process::Command::new(flatpak_bin);
    cmd.args(["list", "--app", "--columns=application"]);
    crate::system::own_env(&mut cmd);
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A scan asks for the Linux engine once for each Wii U game: `flatpak list` runs once for them all.
    #[cfg(not(windows))]
    #[test]
    fn flatpak_is_asked_once_for_a_whole_scan() {
        let root = std::env::temp_dir().join(format!("mango-flatpak-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let (flatpak, asked) = (root.join("flatpak"), root.join("asked"));
        fs::write(&flatpak, format!("#!/bin/sh\necho once >> '{}'\necho info.cemu.Cemu\n", asked.display())).unwrap();
        crate::system::let_run(&flatpak);
        // Written here: the time it is let go
        std::thread::sleep(std::time::Duration::from_millis(200));
        let lists: Vec<Vec<String>> = (0..5).map(|_| listed_flatpaks(&flatpak)).collect();
        let times = fs::read_to_string(&asked).unwrap_or_default().lines().count();
        let _ = fs::remove_dir_all(&root);
        assert!(lists.iter().all(|list| list == &["info.cemu.Cemu"]), "{lists:?}");
        assert_eq!(times, 1);
    }

    #[test]
    fn resolves_custom_managed_system_and_flatpak_engines_in_order() {
        let root = std::env::temp_dir().join(format!("mango-linemu-{}", uuid::Uuid::new_v4()));
        let bin_dir = root.join("bin");
        let custom = root.join("custom-lichii");
        let managed = root.join("managed-lichii");
        let flatpak = bin_dir.join("flatpak");
        let dolphin = bin_dir.join("dolphin-emu");
        fs::create_dir_all(&bin_dir).unwrap();
        for f in [&custom, &managed, &flatpak, &dolphin] {
            fs::write(f, b"bin").unwrap();
        }

        // Custom wins over managed
        let cmd = resolve_linux_engine(
            "Switch 2",
            Some(&custom),
            Some(&managed),
            &[bin_dir.clone()],
            Some(&flatpak),
            &[],
        );
        assert_eq!(cmd, Some(LinuxEngineCommand::Binary(custom.clone())));

        // System binary for GameCube / Wii
        let cmd = resolve_linux_engine(
            "Wii",
            None,
            None,
            &[bin_dir.clone()],
            Some(&flatpak),
            &["org.DolphinEmu.dolphin-emu".into()],
        );
        assert_eq!(cmd, Some(LinuxEngineCommand::Binary(dolphin.clone())));

        // Flatpak fallback for Wii U (Cemu) when no system binary exists
        let cmd = resolve_linux_engine(
            "Wii U",
            None,
            None,
            &[bin_dir.clone()],
            Some(&flatpak),
            &["info.cemu.Cemu".into()],
        );
        assert_eq!(
            cmd,
            Some(LinuxEngineCommand::Flatpak {
                flatpak_bin: flatpak.clone(),
                app_id: "info.cemu.Cemu",
            })
        );
        let (prog, prefix) = cmd.unwrap().split();
        assert_eq!(prog, flatpak.to_string_lossy());
        assert_eq!(prefix, ["run", "--branch=stable", "info.cemu.Cemu"]);

        let _ = fs::remove_dir_all(&root);
    }
}
