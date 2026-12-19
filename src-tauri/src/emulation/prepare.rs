//! Each console's emulator got ready for one game: its controllers, its settings, its saves.

use super::*;

/// An SNES or NES game: ares installed, the controllers plugged in now bound by their place, the
/// game's own saves folder given, and ares told which of its consoles plays it.
pub(super) async fn prepare_ares(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &str,
    cfg: &crate::models::AresSettings,
    display: &Display,
) -> Result<GameEntry, String> {
    let pin = &engine::ARES;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
    let dir = engine::engine_dir(pin);
    // No controller read: the keyboard still plays
    let pads = sdl::pads(&dir).await.unwrap_or_default();
    let saves = ares::saves_dir(&dir, &game.id);
    std::fs::create_dir_all(&saves).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", saves.display(), e))?;
    ares::name_saves_after(&saves.join(ares::system_of(&game.platform)), Path::new(rom));
    let settings = ares::settings_path(&dir);
    let text = ares::settings_with_options(&pads, &saves, cfg, display);
    write_atomic(&settings, text.as_bytes())?;
    let fullscreen = ares::is_fullscreen(cfg, display);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = ares::launch_args(ares::system_of(&game.platform), rom, &settings, &saves, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A GameCube or Wii game: Dolphin installed (managed on Windows, system/Flatpak on Linux),
/// controllers bound by position (GCPad + Wiimote), per-game saves.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_dolphin(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &crate::models::DolphinSettings,
    global: &GlobalGraphicsConfig,
    is_wii: bool,
    disc_index: Option<usize>,
) -> Result<GameEntry, String> {
    let pin = &engine::DOLPHIN;
    let dir = engine::engine_dir(pin);
    let user = dolphin::user_dir(&dir);
    let config = user.join("Config");
    std::fs::create_dir_all(&config)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", config.display(), e))?;
    let saves = if is_wii {
        dolphin::wii_saves_dir(&dir, &rom.game_code)
    } else {
        let gc_saves = dolphin::saves_dir(&dir, &game.id);
        std::fs::create_dir_all(&gc_saves)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", gc_saves.display(), e))?;
        gc_saves
    };
    #[cfg(windows)]
    let (exe_str, prefix_args) = {
        check_runtime(pin)?;
        let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
        (exe.to_string_lossy().into_owned(), Vec::<String>::new())
    };
    #[cfg(not(windows))]
    let (exe_str, prefix_args) = {
        let _ = app;
        let cmd = linux_engines::detect_linux_engine(&game.platform, None, None)
            .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", pin.name))?;
        let mut extra_fs: Vec<&Path> = vec![&user, &saves];
        if let Some(rom_dir) = Path::new(&rom.path).parent().filter(|p| !p.as_os_str().is_empty()) {
            extra_fs.push(rom_dir);
        }
        for disc in &rom.discs {
            if let Some(d_dir) = Path::new(disc).parent().filter(|p| !p.as_os_str().is_empty()) {
                extra_fs.push(d_dir);
            }
        }
        cmd.split_with_filesystems(&extra_fs)
    };
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in dolphin::settings_with_options(&plugged, display, screen, language, cfg, global) {
        write_atomic(&config.join(name), text.as_bytes())?;
    }
    let mut discs: Vec<String> = std::iter::once(&rom.path).chain(&rom.discs).cloned().collect();
    if let Some(idx) = disc_index {
        if idx > 0 && idx < discs.len() {
            let chosen = discs.remove(idx);
            discs.insert(0, chosen);
        }
    }
    // Keep the validated primary disc at index 0 and drop any missing secondary discs
    if discs.len() > 1 {
        let primary = discs.remove(0);
        discs.retain(|p| Path::new(p).exists());
        discs.insert(0, primary);
    }
    let mut launch_args = prefix_args;
    launch_args.extend(if is_wii {
        dolphin::wii_launch_args(&discs, &user)
    } else {
        dolphin::launch_args(&discs, &user, &saves)
    });
    game.exe_path = exe_str;
    game.launch_args = launch_args;
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A Wii U game: Cemu installed (managed on Windows, system/Flathub Flatpak on Linux), controllers
/// bound by position.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_wiiu(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &crate::models::CemuSettings,
    global: &GlobalGraphicsConfig,
) -> Result<GameEntry, String> {
    let pin = &engine::CEMU;
    let dir = engine::engine_dir(pin);
    #[cfg(windows)]
    let (exe_str, prefix_args, cfg_dir, data_dir) = {
        let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
        let (c, d) = cemu::config_and_data_dirs(&dir, false);
        (exe.to_string_lossy().into_owned(), Vec::<String>::new(), c, d)
    };
    #[cfg(not(windows))]
    let (exe_str, prefix_args, cfg_dir, data_dir) = {
        let _ = app;
        let cmd = linux_engines::detect_linux_engine(&game.platform, None, None)
            .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", pin.name))?;
        let is_flatpak = matches!(cmd, linux_engines::LinuxEngineCommand::Flatpak { .. });
        let (c, d) = cemu::config_and_data_dirs(&dir, is_flatpak);
        let mut extra_fs: Vec<&Path> = Vec::new();
        if let Some(rom_dir) = Path::new(&rom.path).parent().filter(|p| !p.as_os_str().is_empty()) {
            extra_fs.push(rom_dir);
        }
        let (exe, prefix) = cmd.split_with_filesystems(&extra_fs);
        (exe, prefix, c, d)
    };
    let profiles = cfg_dir.join("controllerProfiles");
    std::fs::create_dir_all(&profiles).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", profiles.display(), e))?;
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    // On Linux the Cemu is the player's own: what is theirs stays
    let players = cfg!(not(windows));
    let mut files = cemu::profiles(&plugged);
    if players {
        cemu::leave_first_to_the_player(&profiles, &mut files, &plugged)?;
    }
    cemu::write_profiles(&profiles, files, players)?;
    let settings_file = cfg_dir.join("settings.xml");
    let existing = cemu::read_settings_for_write(&settings_file)?;
    let mango = cemu::settings_with_options(display, screen, language, cfg, global);
    let xml = cemu::settings_over(mango, existing.as_deref(), players);
    write_atomic(&settings_file, xml.as_bytes())?;
    let fullscreen = cemu::is_fullscreen(cfg, display);
    let mut launch_args = prefix_args;
    launch_args.extend(cemu::launch_args(&rom.path, fullscreen));
    game.exe_path = exe_str;
    game.launch_args = launch_args;
    game.launch_env.clear();
    game.saves_dir = Some(cemu::saves_dir_in(&cemu::mlc_dir(&cfg_dir, &data_dir), &rom.game_code).to_string_lossy().into_owned());
    Ok(game)
}

/// A Switch 1 game: Eden installed in portable `user/` mode, keys/firmware synced, controllers
/// bound and all Mango settings written to `qt-config.ini`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_switch(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::EdenSettings,
    global: &GlobalGraphicsConfig,
    disable_mods: bool,
    restore_docked: Option<String>,
) -> Result<(GameEntry, Option<SwitchSessionRestore>), String> {
    // Finish any interrupted restore from a prior crash before reading `qt-config.ini`
    replay_pending_switch_restore();
    let pin = &engine::EDEN;
    let custom = engine::resolve_custom_exe(cfg.custom_exe.as_deref());
    #[cfg(windows)]
    let exe = match &custom {
        Some(path) => path.clone(),
        None => engine::ensure_installed(app, &game.id, &game.name, pin).await?,
    };
    #[cfg(not(windows))]
    let exe = {
        let _ = app;
        let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
        match linux_engines::detect_linux_engine("Switch", custom.as_deref(), managed.as_deref()) {
            Some(linux_engines::LinuxEngineCommand::Binary(p)) => p,
            _ => return Err(format!("EMU_ENGINE_FAILED|{}", pin.name)),
        }
    };
    let dir = engine::engine_dir(pin);
    let user = switch_user_dir("Switch", custom.as_deref(), &dir);
    let cfg_file = switch_config_path("Switch", custom.as_deref(), &dir);
    if let Some(parent) = cfg_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    std::fs::create_dir_all(&user)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden", false);
    // Without the console's keys, the emulator only says so in a window of its own
    if !switch_ini::has_keys(&user) {
        return Err(format!("EMU_SWITCH_KEYS|{}", pin.name));
    }

    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
    eden::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs_of(&mut ini, &config.dump_dirs, user != dir.join("user"));
    let disabled_snap = if disable_mods {
        Some(apply_session_disable_switch_mods(&mut ini, &user, &rom.game_code)?)
    } else {
        None
    };
    let restore = if disabled_snap.is_some() || restore_docked.is_some() {
        Some(SwitchSessionRestore {
            ini_path: cfg_file.clone(),
            title_id: disabled_snap.as_ref().map(|(tid, _)| *tid),
            previous_disabled: disabled_snap.map(|(_, prev)| prev),
            previous_docked: restore_docked,
            exe: Some(exe.clone()),
            previous_frame_gen: None,
        })
    } else {
        None
    };
    let journal = journal_for(&cfg_file);
    if let Some(ref snap) = restore {
        persist_switch_restore_journal(&journal, snap)?;
    }
    if let Err(e) = write_atomic(&cfg_file, ini.render().as_bytes()) {
        if restore.is_some() {
            let _ = std::fs::remove_file(&journal);
        }
        return Err(e);
    }

    let fullscreen = eden::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.data_dir = user.to_string_lossy().into_owned();
    game.launch_args = eden::launch_args(&rom.path, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(
        user.join("nand")
            .join("user")
            .join("save")
            .join("0000000000000000")
            .to_string_lossy()
            .into_owned(),
    );
    let code_upper = rom.game_code.trim().to_ascii_uppercase();
    if !code_upper.is_empty() {
        game.mods_dir = Some(user.join("load").join(&code_upper).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok((game, restore))
}

/// A Switch 2 game: Lichii installed in portable `user/` mode, keys/firmware synced, controllers
/// bound, all Mango settings written to `qt-config.ini`, and NX2 switches passed via env.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_switch2(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::LichiiSettings,
    global: &GlobalGraphicsConfig,
    disable_mods: bool,
    restore_docked: Option<String>,
    restore_frame_gen: Option<String>,
) -> Result<(GameEntry, Option<SwitchSessionRestore>), String> {
    replay_pending_switch_restore();
    let pin = &engine::LICHII;
    let custom = engine::resolve_custom_exe(cfg.custom_exe.as_deref());
    #[cfg(windows)]
    let exe = match &custom {
        Some(path) => path.clone(),
        None => {
            check_runtime(pin)?;
            engine::ensure_installed(app, &game.id, &game.name, pin).await?
        }
    };
    #[cfg(not(windows))]
    let exe = {
        let _ = app;
        let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
        match linux_engines::detect_linux_engine("Switch 2", custom.as_deref(), managed.as_deref()) {
            Some(linux_engines::LinuxEngineCommand::Binary(p)) => p,
            // Require explicit installation via EmulatorsView rather than silently downloading
            // an unpinned Linux release on first game launch.
            _ => return Err(format!("EMU_ENGINE_FAILED|{}", pin.name)),
        }
    };
    let dir = engine::engine_dir(pin);
    let user = switch_user_dir("Switch 2", custom.as_deref(), &dir);
    let cfg_file = switch_config_path("Switch 2", custom.as_deref(), &dir);
    if let Some(parent) = cfg_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    std::fs::create_dir_all(&user)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii", false);
    // Without the console's keys, the emulator only says so in a window of its own
    if !switch_ini::has_keys(&user) {
        return Err(format!("EMU_SWITCH_KEYS|{}", pin.name));
    }

    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
    lichii::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs_of(&mut ini, &config.dump_dirs, user != dir.join("user"));
    let disabled_snap = if disable_mods {
        Some(apply_session_disable_switch_mods(&mut ini, &user, &rom.game_code)?)
    } else {
        None
    };
    let restore = if disabled_snap.is_some() || restore_docked.is_some() || restore_frame_gen.is_some() {
        Some(SwitchSessionRestore {
            ini_path: cfg_file.clone(),
            title_id: disabled_snap.as_ref().map(|(tid, _)| *tid),
            previous_disabled: disabled_snap.map(|(_, prev)| prev),
            previous_docked: restore_docked,
            exe: Some(exe.clone()),
            previous_frame_gen: restore_frame_gen,
        })
    } else {
        None
    };
    let journal = journal_for(&cfg_file);
    if let Some(ref snap) = restore {
        persist_switch_restore_journal(&journal, snap)?;
    }
    if let Err(e) = write_atomic(&cfg_file, ini.render().as_bytes()) {
        if restore.is_some() {
            let _ = std::fs::remove_file(&journal);
        }
        return Err(e);
    }

    let fullscreen = lichii::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.data_dir = user.to_string_lossy().into_owned();
    game.launch_args = lichii::launch_args(&rom.path, fullscreen);
    game.launch_env = lichii::launch_env(cfg);
    game.saves_dir = Some(
        user.join("nand")
            .join("user")
            .join("save")
            .join("0000000000000000")
            .to_string_lossy()
            .into_owned(),
    );
    let code_upper = rom.game_code.trim().to_ascii_uppercase();
    if !code_upper.is_empty() {
        game.mods_dir = Some(user.join("load").join(&code_upper).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok((game, restore))
}

