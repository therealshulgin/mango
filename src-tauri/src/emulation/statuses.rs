//! Each emulator, installed or not, with its version, and its keys and firmware for the Switches.

use super::*;

/// Live status of every supported emulator on this platform (installed, version, keys/firmware).
pub fn list_emulator_statuses() -> Vec<EmulatorStatus> {
    let cfg = crate::config::load_config();
    let mut out = Vec::new();
    for console in library::CONSOLES {
        let Some(pin) = engine_for(console.platform) else {
            continue;
        };
        let dir = engine::engine_dir(pin);
        let custom = match console.platform {
            "Switch 2" => engine::resolve_custom_exe(cfg.emulator_settings.lichii.custom_exe.as_deref()),
            "Switch" => engine::resolve_custom_exe(cfg.emulator_settings.eden.custom_exe.as_deref()),
            _ => None,
        };
        #[cfg(windows)]
        let (installed, version) = {
            let inst = custom.is_some() || engine::is_installed(pin);
            let ver = if custom.is_some() {
                "custom".to_string()
            } else {
                engine::installed_version(pin)
            };
            (inst, ver)
        };
        #[cfg(not(windows))]
        let (installed, version) = if console.platform == library::PLATFORM {
            (engine::is_installed(pin), engine::installed_version(pin))
        } else {
            let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
            match linux_engines::detect_linux_engine(
                console.platform,
                custom.as_deref(),
                managed.as_deref(),
            ) {
                Some(linux_engines::LinuxEngineCommand::Flatpak { .. }) => (true, "Flatpak".to_string()),
                Some(linux_engines::LinuxEngineCommand::Binary(_)) if custom.is_some() => {
                    (true, "custom".to_string())
                }
                Some(linux_engines::LinuxEngineCommand::Binary(_)) if managed.is_some() => {
                    (true, engine::installed_version(pin))
                }
                Some(linux_engines::LinuxEngineCommand::Binary(_)) => (true, "system".to_string()),
                None => (false, engine::installed_version(pin)),
            }
        };
        let (has_keys, has_firmware, keys_dir, firmware_dir, firmware_count, cfg_path) =
            match console.platform {
                "Switch 2" => {
                    let u = switch_user_dir("Switch 2", custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        switch_config_path("Switch 2", custom.as_deref(), &dir),
                    )
                }
                "Switch" => {
                    let u = switch_user_dir("Switch", custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        switch_config_path("Switch", custom.as_deref(), &dir),
                    )
                }
                "Wii U" => {
                    let is_flatpak = version == "Flatpak";
                    let (cemu_cfg_dir, _) = cemu::config_and_data_dirs(&dir, is_flatpak);
                    (None, None, None, None, None, cemu_cfg_dir.join("settings.xml"))
                }
                "GameCube" | "Wii" => (
                    None,
                    None,
                    None,
                    None,
                    None,
                    dolphin::user_dir(&dir).join("Config").join("Dolphin.ini"),
                ),
                "N64" => (None, None, None, None, None, engine::config_path(pin)),
                "SNES" => (None, None, None, None, None, ares::settings_path(&dir)),
                _ => (None, None, None, None, None, dir),
            };
        out.push(EmulatorStatus {
            console: console.platform.to_string(),
            engine_id: pin.id.to_string(),
            engine_name: pin.name.to_string(),
            version,
            installed,
            has_keys,
            has_firmware,
            keys_dir,
            firmware_dir,
            firmware_count,
            custom_exe: custom.map(|p| p.to_string_lossy().into_owned()),
            config_path: cfg_path.to_string_lossy().into_owned(),
        });
    }
    out
}

pub(super) fn is_appimage_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
}

pub(super) fn is_system_bin_dir(dir: &Path) -> bool {
    #[cfg(not(windows))]
    {
        let s = dir.to_string_lossy();
        ["/usr", "/bin", "/sbin", "/opt", "/snap", "/nix"]
            .iter()
            .any(|p| s == *p || s.starts_with(&format!("{p}/")))
    }
    #[cfg(windows)]
    {
        let _ = dir;
        false
    }
}

pub(super) fn switch_app_name(console: &str) -> &'static str {
    if console == "Switch 2" {
        "lichii"
    } else {
        "eden"
    }
}

