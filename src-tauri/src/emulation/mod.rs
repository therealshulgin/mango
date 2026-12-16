//! Emulation in Mango: one engine per console, driven without ever showing itself.
//!
//! The rule: a console enters Mango only if a mature emulator can be driven
//! invisibly. The game starts in one click, straight in full screen; the controllers work
//! without setup, Switch ones included; quitting the game hands back to Mango. For the N64,
//! the engine is gopher64 (GPL-3.0), for the SNES ares (ISC), for the GameCube Dolphin (GPL-2.0), for
//! the Wii U Cemu (MPL-2.0), each downloaded from its own releases, never bundled. On Linux, Mango
//! emulates the N64 alone: ares has no build for it, Dolphin's comes as a Flatpak, and Cemu's Linux
//! files were tampered with in May 2026.

pub mod ares;
pub mod cache;
pub mod cemu;
pub mod controllers;
pub mod dolphin;
pub mod eden;
pub mod engine;
pub mod gopher64;
#[cfg(windows)]
mod hid;
pub mod library;
pub mod lichii;
pub mod linux_engines;
#[cfg(all(test, windows))]
mod live_verify_tests;
#[cfg(windows)]
pub mod quit_combo;
pub mod rom;
pub mod sdl;
pub mod snes;
pub mod switch_ini;
mod unpacked;
#[cfg(windows)]
pub mod vcredist;
#[cfg(windows)]
pub mod watch;

use crate::config::write_atomic;
use crate::models::{EmulatorStatus, GameEntry, GlobalGraphicsConfig, MangoConfig};
use serde_json::Value;
use std::path::Path;
use tauri::{AppHandle, Manager};

/// One engine operation at a time: installing it, or getting it ready for a game.
static ENGINE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The engine Mango installs or drives for a console it emulates.
pub fn engine_for(console: &str) -> Option<&'static engine::EnginePin> {
    match console {
        library::PLATFORM => Some(&engine::GOPHER64),
        "SNES" if cfg!(windows) => Some(&engine::ARES),
        "GameCube" | "Wii" => Some(&engine::DOLPHIN),
        "Wii U" => Some(&engine::CEMU),
        "Switch" => Some(&engine::EDEN),
        "Switch 2" => Some(&engine::LICHII),
        _ => None,
    }
}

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
                    let u = custom_or_managed_switch_user(custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        u.join("config").join("qt-config.ini"),
                    )
                }
                "Switch" => {
                    let u = custom_or_managed_switch_user(custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        u.join("config").join("qt-config.ini"),
                    )
                }
                "Wii U" => (None, None, None, None, None, cemu::data_dir(&dir).join("settings.xml")),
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

/// Resolves the portable `user/` folder for Lichii/Eden: uses `<custom_exe_dir>/user` if a custom
/// executable is set and already carries a portable `user/` folder, otherwise uses Mango's managed
/// `<engine_dir>/user`.
pub(crate) fn custom_or_managed_switch_user(custom_exe: Option<&Path>, engine_dir: &Path) -> std::path::PathBuf {
    if let Some(custom_dir) = custom_exe.and_then(Path::parent) {
        let portable = custom_dir.join("user");
        if portable.is_dir() {
            return portable;
        }
    }
    engine_dir.join("user")
}

/// Persists Mango's emulator settings immediately to the on-disk config files of every installed
/// emulator (or one specific console), so settings take effect even outside a direct launch.
pub async fn apply_settings_to_installed(
    config: &MangoConfig,
    target_console: Option<&str>,
) -> Result<Vec<String>, String> {
    let _engine = ENGINE_LOCK.lock().await;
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
            let user = custom_or_managed_switch_user(custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii");
            let cfg_file = user.join("config").join("qt-config.ini");
            let mut ini = switch_ini::QtIni::load_or_empty(&cfg_file);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            lichii::apply_to_ini(
                &mut ini,
                &config.emulator_settings.lichii,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH2.platform.to_string());
        }
    }

    // Switch 1 (Eden)
    if wants(library::SWITCH.platform) {
        let custom = engine::resolve_custom_exe(config.emulator_settings.eden.custom_exe.as_deref());
        let dir = engine::engine_dir(&engine::EDEN);
        if custom.is_some() || engine::is_installed(&engine::EDEN) || dir.is_dir() {
            let user = custom_or_managed_switch_user(custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden");
            let cfg_file = user.join("config").join("qt-config.ini");
            let mut ini = switch_ini::QtIni::load_or_empty(&cfg_file);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            eden::apply_to_ini(
                &mut ini,
                &config.emulator_settings.eden,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH.platform.to_string());
        }
    }

    // Wii U (Cemu)
    if wants(library::WIIU.platform) {
        let dir = engine::engine_dir(&engine::CEMU);
        if engine::is_installed(&engine::CEMU) || (cfg!(not(windows)) && dir.is_dir()) {
            let data = cemu::data_dir(&dir);
            let xml = cemu::settings_with_options(
                &display,
                &screen,
                language,
                &config.emulator_settings.cemu,
                &config.global_graphics,
            );
            write_atomic(&data.join("settings.xml"), xml.as_bytes())?;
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

    // SNES (ares)
    #[cfg(windows)]
    if wants(library::SNES.platform) && engine::is_installed(&engine::ARES) {
        let dir = engine::engine_dir(&engine::ARES);
        let pads = sdl::pads(&dir).await.unwrap_or_default();
        let saves = dir.join("saves");
        let settings = ares::settings_path(&dir);
        let text = ares::settings_with_options(&pads, &saves, &config.emulator_settings.ares, &display);
        write_atomic(&settings, text.as_bytes())?;
        updated.push(library::SNES.platform.to_string());
    }

    Ok(updated)
}

/// Probes SDL3 controllers when an engine directory holding `SDL3.dll` (such as ares) is present.
async fn probe_sdl_pads_if_available() -> Vec<sdl::Pad> {
    let ares_dir = engine::engine_dir(&engine::ARES);
    if ares_dir.join("SDL3.dll").is_file() {
        return sdl::pads(&ares_dir).await.unwrap_or_default();
    }
    Vec::new()
}

/// Why an emulated game that ended as soon as it started did: Dolphin leaves with an error when it
/// cannot read a disc, and shows nothing. Cemu asks, which `watch` sees, or crashes.
#[cfg(windows)]
pub fn failure(game: &GameEntry, code: Option<i32>) -> Option<String> {
    let telling = [library::GAMECUBE.platform, library::WII.platform, library::WIIU.platform];
    let pin = engine_for(&game.platform).filter(|_| telling.contains(&game.platform.as_str()))?;
    (code != Some(0)).then(|| format!("EMU_GAME_FAILED|{}", pin.name))
}

/// After Mango updated itself, the engines of the consoles emulated catch up with its pins, in the
/// background: a game then starts at once, with no download first.
pub async fn update_engines(app: &AppHandle, emulated: &[String]) {
    for console in emulated {
        let Some(pin) = engine_for(console) else {
            continue;
        };
        if engine::has_earlier(pin) {
            let progress = format!("engine-{}", pin.id);
            let _ = install_engine(app, &progress, pin.name, pin).await;
        }
    }
}

/// Installs the engine if it is missing, with progress shown under `game_id`.
pub async fn install_engine(app: &AppHandle, game_id: &str, title: &str, pin: &engine::EnginePin) -> Result<(), String> {
    let _engine = ENGINE_LOCK.lock().await;
    engine::ensure_installed(app, game_id, title, pin).await.map(|_| ())
}

/// The runtime an engine needs and Windows does not have: said before its first game, the player
/// installs it.
pub fn check_runtime(pin: &engine::EnginePin) -> Result<(), String> {
    #[cfg(windows)]
    if vcredist::is_missing(pin.vc_runtime) {
        return Err(format!("EMU_VCREDIST|{}", pin.name));
    }
    let _ = pin;
    Ok(())
}

/// How one emulated game is shown, from Mango's graphics settings (global, unless the game
/// keeps its own) and the screen it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    pub fullscreen: bool,
    pub widescreen: bool,
    pub vsync: bool,
    pub upscale: u8,
    /// The lines of the picture the player chose; none, and it follows the screen.
    pub height: Option<u32>,
}

pub fn display_for(graphics: &GlobalGraphicsConfig, screen_height: u32) -> Display {
    Display {
        // Borderless and exclusive full screen look the same here: gopher64 draws borderless
        fullscreen: graphics.display_mode != "windowed",
        // gopher64 only knows 4:3 and 16:9; the wider formats keep the original picture
        widescreen: graphics.aspect_ratio == "16:9",
        vsync: graphics.vsync != "off",
        upscale: match graphics.resolution.as_str() {
            "720p" => 2,
            "1080p" | "1440p" | "3440x1440" => 4,
            "2160p" | "5120x1440" => 8,
            _ => gopher64::upscale_for(screen_height),
        },
        height: match graphics.resolution.as_str() {
            "720p" => Some(720),
            "1080p" => Some(1080),
            "1440p" | "3440x1440" | "5120x1440" => Some(1440),
            "2160p" => Some(2160),
            _ => None,
        },
    }
}

/// The screen Mango is on, where its games open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Its rank as Qt programs count them: the main screen is 0, the others follow.
    pub rank: i32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// How much Windows enlarges what is drawn there: 2.5 for 250 %.
    pub scale: f64,
}

impl Default for Screen {
    fn default() -> Self {
        Screen { rank: 0, x: 0, y: 0, width: 1920, height: 1080, scale: 1.0 }
    }
}

fn screen_of(app: &AppHandle) -> Screen {
    let main = app.primary_monitor().ok().flatten();
    let its_own = app.get_webview_window("main").and_then(|window| window.current_monitor().ok().flatten());
    // Without a window, there for a game alone: the main one
    let Some(here) = its_own.or_else(|| main.clone()) else {
        return Screen::default();
    };
    let main = main.map(|m| *m.position());
    let mut others = app.available_monitors().unwrap_or_default();
    others.retain(|m| Some(*m.position()) != main);
    let rank = others.iter().position(|m| m.position() == here.position()).map_or(0, |i| i + 1);
    Screen {
        rank: rank as i32,
        x: here.position().x,
        y: here.position().y,
        width: here.size().width,
        height: here.size().height,
        scale: here.scale_factor(),
    }
}

/// Gets an emulated game ready: engine installed, controllers given to the players, settings
/// written. Returns the entry with the program and arguments to start.
pub async fn prepare_launch(
    app: &AppHandle,
    mut game: GameEntry,
    config: &MangoConfig,
) -> Result<GameEntry, String> {
    let rom = game.rom.clone().ok_or("EMU_ROM_MISSING")?;
    if !Path::new(&rom.path).exists() {
        return Err(format!("EMU_ROM_MISSING|{}", rom.path));
    }
    // A library brought from Windows may hold games of a console that nothing plays here
    let pin = engine_for(&game.platform).ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", game.platform))?;
    let _engine = ENGINE_LOCK.lock().await;
    let rom = unpacked::ready(app, &game, rom).await?;
    let defaults = GlobalGraphicsConfig::default();
    let graphics = if game.use_global_graphics {
        &config.global_graphics
    } else {
        &defaults
    };
    let screen = screen_of(app);
    let display = display_for(graphics, screen.height);
    let overrides = game.emulator_overrides.clone();
    if game.platform == library::SNES.platform {
        let ares_cfg = ares::effective_settings(&config.emulator_settings.ares, overrides.as_ref());
        return prepare_snes(app, game, &rom.path, &ares_cfg, &display).await;
    }
    let language = match graphics.game_language.as_str() {
        "game" => &config.language,
        chosen => chosen,
    };
    if game.platform == library::GAMECUBE.platform || game.platform == library::WII.platform {
        let dolphin_cfg =
            dolphin::effective_settings(&config.emulator_settings.dolphin, overrides.as_ref());
        let is_wii = game.platform == library::WII.platform;
        return prepare_dolphin(
            app,
            game,
            &rom,
            &display,
            &screen,
            language,
            &dolphin_cfg,
            graphics,
            is_wii,
        )
        .await;
    }
    if game.platform == library::WIIU.platform {
        let cemu_cfg = cemu::effective_settings(&config.emulator_settings.cemu, overrides.as_ref());
        return prepare_wiiu(app, game, &rom, &display, &screen, language, &cemu_cfg, graphics).await;
    }
    if game.platform == library::SWITCH.platform {
        let eden_cfg = eden::effective_settings(&config.emulator_settings.eden, overrides.as_ref());
        return prepare_switch(app, game, &rom, config, &eden_cfg, graphics).await;
    }
    if game.platform == library::SWITCH2.platform {
        let lichii_cfg =
            lichii::effective_settings(&config.emulator_settings.lichii, overrides.as_ref());
        return prepare_switch2(app, game, &rom, config, &lichii_cfg, graphics).await;
    }
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;

    // The controllers plugged in now go to players 1 to 4
    let controllers = gopher64::list_controllers(&exe).await?;
    let plan = gopher64::port_plan(&controllers);
    for &(number, port) in &plan {
        gopher64::assign_controller(&exe, number, port).await?;
    }

    let g64_cfg = gopher64::effective_settings(&config.emulator_settings.gopher64, overrides.as_ref());
    let settings = gopher64::resolve(&g64_cfg, &display, plan.len());
    write_engine_config(&engine::config_path(pin), &settings)?;

    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = gopher64::launch_args(&rom.path, settings.fullscreen);
    game.launch_env.clear();
    Ok(game)
}

/// An SNES game: ares installed, the controllers plugged in now bound by their place, the game's
/// own saves folder given.
async fn prepare_snes(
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
    let settings = ares::settings_path(&dir);
    let text = ares::settings_with_options(&pads, &saves, cfg, display);
    write_atomic(&settings, text.as_bytes())?;
    let fullscreen = ares::is_fullscreen(cfg, display);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = ares::launch_args(rom, &settings, &saves, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A GameCube or Wii game: Dolphin installed (managed on Windows, system/Flatpak on Linux),
/// controllers bound by position (GCPad + Wiimote), per-game saves.
#[allow(clippy::too_many_arguments)]
async fn prepare_dolphin(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &crate::models::DolphinSettings,
    global: &GlobalGraphicsConfig,
    is_wii: bool,
) -> Result<GameEntry, String> {
    let pin = &engine::DOLPHIN;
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
        cmd.split()
    };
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
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in dolphin::settings_with_options(&plugged, display, screen, language, cfg, global) {
        write_atomic(&config.join(name), text.as_bytes())?;
    }
    let discs: Vec<String> = std::iter::once(&rom.path).chain(&rom.discs).cloned().collect();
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
async fn prepare_wiiu(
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
    #[cfg(windows)]
    let (exe_str, prefix_args) = {
        let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
        (exe.to_string_lossy().into_owned(), Vec::<String>::new())
    };
    #[cfg(not(windows))]
    let (exe_str, prefix_args) = {
        let _ = app;
        let cmd = linux_engines::detect_linux_engine(&game.platform, None, None)
            .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", pin.name))?;
        cmd.split()
    };
    let dir = engine::engine_dir(pin);
    let data = cemu::data_dir(&dir);
    let profiles = data.join("controllerProfiles");
    std::fs::create_dir_all(&profiles).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", profiles.display(), e))?;
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in cemu::profiles(&plugged) {
        match text {
            Some(text) => write_atomic(&profiles.join(name), text.as_bytes())?,
            // Left by a game with more controllers, it would keep a player there
            None => drop(std::fs::remove_file(profiles.join(name))),
        }
    }
    let xml = cemu::settings_with_options(display, screen, language, cfg, global);
    write_atomic(&data.join("settings.xml"), xml.as_bytes())?;
    let fullscreen = cemu::is_fullscreen(cfg, display);
    let mut launch_args = prefix_args;
    launch_args.extend(cemu::launch_args(&rom.path, fullscreen));
    game.exe_path = exe_str;
    game.launch_args = launch_args;
    game.launch_env.clear();
    game.saves_dir = Some(cemu::saves_dir(&dir, &rom.game_code).to_string_lossy().into_owned());
    Ok(game)
}

/// A Switch 1 game: Eden installed in portable `user/` mode, keys/firmware synced, controllers
/// bound and all Mango settings written to `qt-config.ini`.
async fn prepare_switch(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::EdenSettings,
    global: &GlobalGraphicsConfig,
) -> Result<GameEntry, String> {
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
    let user = custom_or_managed_switch_user(custom.as_deref(), &dir);
    std::fs::create_dir_all(user.join("config"))
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden");

    let cfg_file = user.join("config").join("qt-config.ini");
    let mut ini = switch_ini::QtIni::load_or_empty(&cfg_file);
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    eden::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
    write_atomic(&cfg_file, ini.render().as_bytes())?;

    let fullscreen = eden::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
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
    if !rom.game_code.is_empty() {
        game.mods_dir = Some(user.join("load").join(&rom.game_code).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok(game)
}

/// A Switch 2 game: Lichii installed in portable `user/` mode, keys/firmware synced, controllers
/// bound, all Mango settings written to `qt-config.ini`, and NX2 switches passed via env.
async fn prepare_switch2(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::LichiiSettings,
    global: &GlobalGraphicsConfig,
) -> Result<GameEntry, String> {
    let pin = &engine::LICHII;
    let custom = engine::resolve_custom_exe(cfg.custom_exe.as_deref());
    #[cfg(windows)]
    let exe = match &custom {
        Some(path) => path.clone(),
        None => engine::ensure_installed(app, &game.id, &game.name, pin).await?,
    };
    #[cfg(not(windows))]
    let exe = {
        let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
        match linux_engines::detect_linux_engine("Switch 2", custom.as_deref(), managed.as_deref()) {
            Some(linux_engines::LinuxEngineCommand::Binary(p)) => p,
            _ => {
                // Attempt to fetch Lichii's latest Linux build from GitHub automatically
                engine::update_lichii_latest(app).await?;
                engine::exe_path(pin)
            }
        }
    };
    let dir = engine::engine_dir(pin);
    let user = custom_or_managed_switch_user(custom.as_deref(), &dir);
    std::fs::create_dir_all(user.join("config"))
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii");

    let cfg_file = user.join("config").join("qt-config.ini");
    let mut ini = switch_ini::QtIni::load_or_empty(&cfg_file);
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    lichii::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
    write_atomic(&cfg_file, ini.render().as_bytes())?;

    let fullscreen = lichii::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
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
    if !rom.game_code.is_empty() {
        game.mods_dir = Some(user.join("load").join(&rom.game_code).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok(game)
}

/// gopher64 writes its `config.json` on first run (`--list-controllers` is enough); Mango then
/// changes only its own keys in it.
fn write_engine_config(path: &Path, settings: &gopher64::Settings) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    let mut config: Value =
        serde_json::from_str(&text).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    gopher64::patch_config(&mut config, settings)
        .map_err(|e| format!("EMU_ENGINE_FAILED|{e:?}"))?;
    let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graphics(display_mode: &str, resolution: &str, aspect: &str, vsync: &str) -> GlobalGraphicsConfig {
        GlobalGraphicsConfig {
            display_mode: display_mode.into(),
            resolution: resolution.into(),
            aspect_ratio: aspect.into(),
            vsync: vsync.into(),
            ..GlobalGraphicsConfig::default()
        }
    }

    #[test]
    fn mango_s_defaults_play_in_full_screen_at_the_screen_s_resolution() {
        let d = display_for(&GlobalGraphicsConfig::default(), 2160);
        assert_eq!(d, Display { fullscreen: true, widescreen: false, vsync: true, upscale: 8, height: None });
        assert_eq!(display_for(&GlobalGraphicsConfig::default(), 1080).upscale, 4);
    }

    #[test]
    fn the_global_graphics_settings_reach_the_emulator() {
        let d = display_for(&graphics("windowed", "720p", "16:9", "off"), 2160);
        assert_eq!(d, Display { fullscreen: false, widescreen: true, vsync: false, upscale: 2, height: Some(720) });
        let d = display_for(&graphics("borderless", "1440p", "21:9", "fast"), 1080);
        assert_eq!(d, Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: Some(1440) });
    }
}
