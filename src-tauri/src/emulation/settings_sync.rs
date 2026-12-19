//! Mango's settings written into the emulators installed, outside any game.

use super::*;

/// Persists Mango's emulator settings immediately to the on-disk config files of every installed
/// emulator (or one specific console), so settings take effect even outside a direct launch.
pub async fn apply_settings_to_installed(
    config: &MangoConfig,
    target_console: Option<&str>,
) -> Result<Vec<String>, String> {
    // An emulator being installed, or a game being taken out of its archive, holds it for minutes: each start writes the
    // settings anyway (I-8)
    let Ok(_engine) = tokio::time::timeout(std::time::Duration::from_secs(3), ENGINE_LOCK.lock()).await else {
        return Ok(Vec::new());
    };
    let screen = Screen::default();
    let display = display_for(&config.global_graphics, screen.height);
    let language = match config.global_graphics.game_language.as_str() {
        "game" => config.language.as_str(),
        chosen => chosen,
    };
    let mut updated = Vec::new();
    let wants = |c: &str| target_console.is_none_or(|t| t == c);

    // Switch 2 (Lichii)
    if wants(library::SWITCH2.platform) {
        let custom = engine::resolve_custom_exe(config.emulator_settings.lichii.custom_exe.as_deref());
        let dir = engine::engine_dir(&engine::LICHII);
        if custom.is_some() || engine::is_installed(&engine::LICHII) || dir.is_dir() {
            let user = switch_user_dir(library::SWITCH2.platform, custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii", true);
            let cfg_file = switch_config_path(library::SWITCH2.platform, custom.as_deref(), &dir);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
            lichii::apply_to_ini(
                &mut ini,
                &config.emulator_settings.lichii,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs_of(&mut ini, &config.dump_dirs, user != dir.join("user"));
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH2.platform.to_string());
        }
    }

    // Switch 1 (Eden)
    if wants(library::SWITCH.platform) {
        let custom = engine::resolve_custom_exe(config.emulator_settings.eden.custom_exe.as_deref());
        let dir = engine::engine_dir(&engine::EDEN);
        if custom.is_some() || engine::is_installed(&engine::EDEN) || dir.is_dir() {
            let user = switch_user_dir(library::SWITCH.platform, custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden", true);
            let cfg_file = switch_config_path(library::SWITCH.platform, custom.as_deref(), &dir);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
            eden::apply_to_ini(
                &mut ini,
                &config.emulator_settings.eden,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs_of(&mut ini, &config.dump_dirs, user != dir.join("user"));
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH.platform.to_string());
        }
    }

    // Wii U (Cemu)
    if wants(library::WIIU.platform) {
        #[cfg(windows)]
        let cemu_cfg_dir =
            engine::is_installed(&engine::CEMU).then(|| cemu::data_dir(&engine::engine_dir(&engine::CEMU)));
        // On Linux the Cemu is the player's own: written for a game alone, as it starts, their settings
        // kept. Outside one, nothing of theirs changes
        #[cfg(not(windows))]
        let cemu_cfg_dir: Option<std::path::PathBuf> = None;
        if let Some(cfg_dir) = cemu_cfg_dir {
            let settings_file = cfg_dir.join("settings.xml");
            let existing = cemu::read_settings_for_write(&settings_file)?;
            let xml = cemu::preserve_graphic_packs(
                cemu::settings_with_options(
                    &display,
                    &screen,
                    language,
                    &config.emulator_settings.cemu,
                    &config.global_graphics,
                ),
                existing.as_deref(),
            );
            write_atomic(&settings_file, xml.as_bytes())?;
            updated.push(library::WIIU.platform.to_string());
        }
    }

    // GameCube & Wii (Dolphin)
    if wants(library::GAMECUBE.platform) || wants(library::WII.platform) {
        let dir = engine::engine_dir(&engine::DOLPHIN);
        if engine::is_installed(&engine::DOLPHIN) || (cfg!(not(windows)) && dir.is_dir()) {
            let cfg_dir = dolphin::user_dir(&dir).join("Config");
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            for (name, text) in dolphin::settings_with_options(
                &plugged,
                &display,
                &screen,
                language,
                &config.emulator_settings.dolphin,
                &config.global_graphics,
            ) {
                write_atomic(&cfg_dir.join(name), text.as_bytes())?;
            }
            if wants(library::GAMECUBE.platform) {
                updated.push(library::GAMECUBE.platform.to_string());
            }
            if wants(library::WII.platform) {
                updated.push(library::WII.platform.to_string());
            }
        }
    }

    // N64 (gopher64)
    if wants(library::N64.platform) && engine::is_installed(&engine::GOPHER64) {
        let cfg_file = engine::config_path(&engine::GOPHER64);
        if cfg_file.is_file() {
            let resolved = gopher64::resolve(&config.emulator_settings.gopher64, &display, 1);
            write_engine_config(&cfg_file, &resolved)?;
            updated.push(library::N64.platform.to_string());
        }
    }

    // SNES and NES (ares, one settings file for both)
    #[cfg(windows)]
    if (wants(library::SNES.platform) || wants(library::NES.platform)) && engine::is_installed(&engine::ARES) {
        let dir = engine::engine_dir(&engine::ARES);
        let pads = sdl::pads(&dir).await.unwrap_or_default();
        let saves = dir.join("saves");
        let settings = ares::settings_path(&dir);
        let text = ares::settings_with_options(&pads, &saves, &config.emulator_settings.ares, &display);
        write_atomic(&settings, text.as_bytes())?;
        for console in [library::SNES.platform, library::NES.platform] {
            if wants(console) {
                updated.push(console.to_string());
            }
        }
    }

    Ok(updated)
}

/// Probes SDL3 controllers when an engine directory holding `SDL3.dll` (such as ares) is present.
pub(super) async fn probe_sdl_pads_if_available() -> Vec<sdl::Pad> {
    let ares_dir = engine::engine_dir(&engine::ARES);
    if ares_dir.join("SDL3.dll").is_file() {
        return sdl::pads(&ares_dir).await.unwrap_or_default();
    }
    Vec::new()
}


/// The Switch emulators Mango installed itself, by id and name, with their own folder: Mango hands
/// them the console's keys, and the setup wizard offers the keys they hold.
pub fn own_switch_users() -> Vec<(&'static str, &'static str, std::path::PathBuf)> {
    [(&engine::EDEN, library::SWITCH.platform), (&engine::LICHII, library::SWITCH2.platform)]
        .into_iter()
        .filter(|(pin, _)| engine::is_installed(pin))
        .map(|(pin, platform)| (pin.id, pin.name, switch_user_dir(platform, None, &engine::engine_dir(pin))))
        .collect()
}

/// Hands the console's keys found in the player's folders to the Switch emulators Mango installed,
/// outside any game: its settings say they are there as soon as the folder is set. Each file is
/// written whole, so a game starting meanwhile reads the old one or the new one.
pub fn hand_keys_to_own_switch_engines(dump_dirs: &[String]) {
    for (id, _, user) in own_switch_users() {
        switch_ini::sync_keys(&user, dump_dirs, id, true);
    }
}
