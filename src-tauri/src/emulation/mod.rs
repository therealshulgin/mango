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
pub mod cemu;
pub mod controllers;
pub mod dolphin;
pub mod engine;
pub mod gopher64;
#[cfg(windows)]
mod hid;
pub mod library;
#[cfg(windows)]
pub mod quit_combo;
pub mod rom;
pub mod sdl;
pub mod snes;
#[cfg(windows)]
pub mod vcredist;
#[cfg(windows)]
pub mod watch;

use crate::config::write_atomic;
use crate::models::{GameEntry, GlobalGraphicsConfig, MangoConfig};
use serde_json::Value;
use std::path::Path;
use tauri::{AppHandle, Manager};

/// One engine operation at a time: installing it, or getting it ready for a game.
static ENGINE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The engine Mango installs for a console it emulates.
pub fn engine_for(console: &str) -> Option<&'static engine::EnginePin> {
    match console {
        library::PLATFORM => Some(&engine::GOPHER64),
        "SNES" if cfg!(windows) => Some(&engine::ARES),
        "GameCube" if cfg!(windows) => Some(&engine::DOLPHIN),
        "Wii U" if cfg!(windows) => Some(&engine::CEMU),
        _ => None,
    }
}

/// Why an emulated game that ended as soon as it started did: Dolphin leaves with an error when it
/// cannot read a disc, and shows nothing. Cemu asks, which `watch` sees, or crashes.
#[cfg(windows)]
pub fn failure(game: &GameEntry, code: Option<i32>) -> Option<String> {
    let telling = [library::GAMECUBE.platform, library::WIIU.platform];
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
    let Some(window) = app.get_webview_window("main") else {
        return Screen::default();
    };
    let Some(here) = window.current_monitor().ok().flatten() else {
        return Screen::default();
    };
    let main = window.primary_monitor().ok().flatten().map(|m| *m.position());
    let mut others = window.available_monitors().unwrap_or_default();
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
    if !Path::new(&rom.path).is_file() {
        return Err(format!("EMU_ROM_MISSING|{}", rom.path));
    }
    let _engine = ENGINE_LOCK.lock().await;
    let defaults = GlobalGraphicsConfig::default();
    let graphics = if game.use_global_graphics {
        &config.global_graphics
    } else {
        &defaults
    };
    let screen = screen_of(app);
    let display = display_for(graphics, screen.height);
    if game.platform == library::SNES.platform {
        return prepare_snes(app, game, &rom.path, display.fullscreen).await;
    }
    #[cfg(windows)]
    {
        let language = match graphics.game_language.as_str() {
            "game" => &config.language,
            chosen => chosen,
        };
        if game.platform == library::GAMECUBE.platform {
            return prepare_gamecube(app, game, &rom, &display, &screen, language).await;
        }
        if game.platform == library::WIIU.platform {
            return prepare_wiiu(app, game, &rom, &display, &screen, language).await;
        }
    }
    let pin = &engine::GOPHER64;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;

    // The controllers plugged in now go to players 1 to 4
    let controllers = gopher64::list_controllers(&exe).await?;
    let plan = gopher64::port_plan(&controllers);
    for &(number, port) in &plan {
        gopher64::assign_controller(&exe, number, port).await?;
    }

    let settings = gopher64::Settings {
        upscale: display.upscale,
        widescreen: display.widescreen,
        vsync: display.vsync,
        players: plan.len(),
    };
    write_engine_config(&engine::config_path(pin), &settings)?;

    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = gopher64::launch_args(&rom.path, display.fullscreen);
    game.launch_env.clear();
    Ok(game)
}

/// An SNES game: ares installed, the controllers plugged in now bound by their place, the game's
/// own saves folder given.
async fn prepare_snes(app: &AppHandle, mut game: GameEntry, rom: &str, fullscreen: bool) -> Result<GameEntry, String> {
    let pin = &engine::ARES;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
    let dir = engine::engine_dir(pin);
    // No controller read: the keyboard still plays
    let pads = sdl::pads(&dir).await.unwrap_or_default();
    let saves = ares::saves_dir(&dir, &game.id);
    std::fs::create_dir_all(&saves).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", saves.display(), e))?;
    let settings = ares::settings_path(&dir);
    write_atomic(&settings, ares::settings(&pads, &saves).as_bytes())?;
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = ares::launch_args(rom, &settings, &saves, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A GameCube game: Dolphin installed, the controllers plugged in now given a port each by their
/// place, a memory card for this game alone.
#[cfg(windows)]
async fn prepare_gamecube(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
) -> Result<GameEntry, String> {
    let pin = &engine::DOLPHIN;
    check_runtime(pin)?;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
    let dir = engine::engine_dir(pin);
    let (user, saves) = (dolphin::user_dir(&dir), dolphin::saves_dir(&dir, &game.id));
    let config = user.join("Config");
    for folder in [&config, &saves] {
        std::fs::create_dir_all(folder).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", folder.display(), e))?;
    }
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in dolphin::settings(&plugged, display, screen, language) {
        write_atomic(&config.join(name), text.as_bytes())?;
    }
    let discs: Vec<String> = std::iter::once(&rom.path).chain(&rom.discs).cloned().collect();
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = dolphin::launch_args(&discs, &user, &saves);
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A Wii U game: Cemu installed, the GamePad and the other controllers given to those plugged in now, by
/// their place.
#[cfg(windows)]
async fn prepare_wiiu(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
) -> Result<GameEntry, String> {
    let pin = &engine::CEMU;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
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
    write_atomic(&data.join("settings.xml"), cemu::settings(display, screen, language).as_bytes())?;
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = cemu::launch_args(&rom.path, display.fullscreen);
    game.launch_env.clear();
    // Cemu reads controllers through SDL 2, which takes a Nintendo one by its letters unless told
    game.launch_env.insert("SDL_GAMECONTROLLER_USE_BUTTON_LABELS".into(), "0".into());
    game.saves_dir = Some(cemu::saves_dir(&dir, &rom.game_code).to_string_lossy().into_owned());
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
