//! Emulation in Mango: one engine per console, driven without ever showing itself.
//!
//! The rule: a console enters Mango only if a mature emulator can be driven
//! invisibly. The game starts in one click, straight in full screen; the controllers work
//! without setup, Switch ones included; quitting the game hands back to Mango. Engines are
//! downloaded on demand from their official releases and never bundled with Mango:
//! Lichii (GPL-3.0-or-later, Switch 2), Eden (GPL-3.0-or-later, Switch), Cemu (MPL-2.0, Wii U),
//! Dolphin (GPL-2.0-or-later, Wii & GameCube), gopher64 (GPL-3.0, N64), and ares (ISC, SNES & NES).
//! On Linux / Steam Deck, Mango supports Switch 2, Switch, Wii U, Wii, GameCube, and N64
//! (ares currently publishes Windows builds only).

mod restore;
mod statuses;
mod places;
mod settings_sync;
mod display;
mod prepare;
pub(crate) use self::restore::runs_from;
pub use self::restore::{
    SwitchSessionRestore,
    replay_pending_switch_restore,
    restore_switch_session,
};
pub use self::statuses::{list_emulator_statuses};
pub use self::places::{cemu_dirs};
pub use self::settings_sync::{apply_settings_to_installed, apply_waiting_settings, hand_keys_to_own_switch_engines, own_switch_users};
pub use self::display::{Display, display_for, Screen};
pub(crate) use self::places::{switch_user_dir, switch_config_path, refresh_switch_library_paths};
#[allow(unused_imports)]
use self::restore::*;
#[allow(unused_imports)]
use self::statuses::*;
#[allow(unused_imports)]
use self::places::*;
#[allow(unused_imports)]
use self::settings_sync::*;
#[allow(unused_imports)]
use self::display::*;
#[allow(unused_imports)]
use self::prepare::*;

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
pub mod nes;
#[cfg(all(test, windows))]
mod live_verify_tests;
#[cfg(windows)]
pub mod quit_combo;
pub mod rom;
pub mod sdl;
pub mod snes;
pub mod switch_ini;
pub(crate) mod unpacked;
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
pub(crate) static ENGINE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Clears the games taken out of their archives and not played for a week, when no game is being made ready.
pub async fn forget_unpacked() {
    let _engine = ENGINE_LOCK.lock().await;
    let _ = tokio::task::spawn_blocking(unpacked::forget_old).await;
}

/// An emulator's settings with those a game has of its own over them. One of these that cannot be (out of
/// bounds, or of a later Mango) is the emulator's, and the others stay: it undid them all (EMU-12). Which
/// program is the emulator is no choice of a game's.
pub fn effective_settings<T: Clone + serde::Serialize + serde::de::DeserializeOwned>(all: &T, own: Option<&Value>) -> T {
    let (Some(own), Ok(base)) = (own.and_then(Value::as_object), serde_json::to_value(all)) else {
        return all.clone();
    };
    let mut merged = base.clone();
    if let Some(fields) = merged.as_object_mut() {
        let allowed = own.iter().filter(|(name, _)| !name.eq_ignore_ascii_case("custom_exe"));
        fields.extend(allowed.map(|(name, value)| (name.clone(), value.clone())));
    }
    crate::own_files::mend(merged, &base).map_or_else(|| all.clone(), |(settings, _)| settings)
}

/// Sanitizes per-game emulator setting overrides: accepts only a flat JSON object of at most 64
/// scalar entries (`bool`, `number`, or short `string` <= 128 chars) and ALWAYS strips `custom_exe`
/// so per-game overrides (and imported portable profiles) can never redirect executables or keys.
pub fn sanitize_emulator_overrides(raw: Option<Value>) -> Option<Value> {
    let map = raw?.as_object()?.clone();
    let mut clean = serde_json::Map::new();
    for (k, v) in map {
        if clean.len() >= 64 {
            break;
        }
        if k.is_empty()
            || k.len() > 64
            || k.eq_ignore_ascii_case("custom_exe")
            || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        let ok_val = match &v {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(s) => s.len() <= 128 && !s.chars().any(|c| c.is_control()),
            _ => false,
        };
        if ok_val {
            clean.insert(k, v);
        }
    }
    (!clean.is_empty()).then(|| crate::models::ares_names(Value::Object(clean)))
}

/// The engine Mango installs or drives for a console it emulates.
pub fn engine_for(console: &str) -> Option<&'static engine::EnginePin> {
    match console {
        library::PLATFORM => Some(&engine::GOPHER64),
        "SNES" | "NES" if cfg!(windows) => Some(&engine::ARES),
        "GameCube" | "Wii" => Some(&engine::DOLPHIN),
        "Wii U" => Some(&engine::CEMU),
        "Switch" => Some(&engine::EDEN),
        "Switch 2" => Some(&engine::LICHII),
        _ => None,
    }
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

/// The engine `EMU_VCREDIST` named, when it needs the runtime: the one whose runtime the player agreed to.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn needing_runtime(name: &str) -> Option<&'static engine::EnginePin> {
    library::CONSOLES
        .iter()
        .filter_map(|console| engine_for(console.platform))
        .find(|pin| pin.name == name && pin.vc_runtime.is_some())
}

/// Prepared emulator launch bundle ready for `launcher::launch_game_process`.
pub struct PreparedEmulation {
    pub game: GameEntry,
    pub restore_switch_addons: Option<SwitchSessionRestore>,
    pub trusted_env: std::collections::HashMap<String, String>,
    pub restore_dlss5: Option<crate::enhancements::Dlss5SessionRestore>,
    /// Why DLSS 5 was not applied, or what gets in its way, for the player: the game starts all the same
    pub dlss5_note: Option<String>,
    /// Where the game was taken out of its archive, when it was: cleared sooner once it is over
    pub unpacked: Option<std::path::PathBuf>,
}

/// Gets an emulated game ready: engine installed, controllers given to the players, settings
/// written, and optional Vulkan DLSS 5 enhancement staged cleanly for this session.
pub async fn prepare_launch(
    app: &AppHandle,
    mut game: GameEntry,
    config: &MangoConfig,
    other_emulated_running: bool,
    session: &crate::models::LaunchSessionOptions,
) -> Result<PreparedEmulation, String> {
    if !crate::artwork::is_safe_game_id(&game.id) {
        return Err("INVALID_GAME_ID".into());
    }
    let rom = game.rom.clone().ok_or("EMU_ROM_MISSING")?;
    if !Path::new(&rom.path).exists() {
        return Err(format!("EMU_ROM_MISSING|{}", rom.path));
    }
    if let Some(idx) = session.disc_index {
        let total_discs = 1 + rom.discs.len();
        if idx >= total_discs {
            return Err("INVALID_REQUEST".into());
        }
        if idx > 0 {
            let chosen = &rom.discs[idx - 1];
            if !Path::new(chosen).exists() {
                return Err(format!("EMU_ROM_MISSING|{chosen}"));
            }
        }
    }
    // A library brought from Windows may hold games of a console that nothing plays here
    let pin = engine_for(&game.platform).ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", game.platform))?;
    let _engine = ENGINE_LOCK.lock().await;
    let rom = unpacked::ready(app, &game, rom, other_emulated_running).await?;
    let unpacked = unpacked::place_in_use(&rom.path);
    let defaults = GlobalGraphicsConfig::default();
    let graphics = if game.use_global_graphics {
        &config.global_graphics
    } else {
        &defaults
    };
    let screen = screen_of(app);
    let display = display_for(graphics, screen.height);
    let overrides = game.emulator_overrides.clone();
    if game.platform == library::SNES.platform || game.platform == library::NES.platform {
        let ares_cfg = effective_settings(&config.emulator_settings.ares, overrides.as_ref());
        let prepared = prepare_ares(app, game, &rom.path, &ares_cfg, &display).await?;
        return Ok(PreparedEmulation {
            game: prepared,
            restore_switch_addons: None,
            trusted_env: std::collections::HashMap::new(),
            restore_dlss5: None,
            dlss5_note: None,
            unpacked,
        });
    }
    let language = match graphics.game_language.as_str() {
        "game" => &config.language,
        chosen => chosen,
    };

    let (prepared_game, restore_switch_addons, dlss5_plan) =
        if game.platform == library::GAMECUBE.platform || game.platform == library::WII.platform {
            let dolphin_cfg =
                effective_settings(&config.emulator_settings.dolphin, overrides.as_ref());
            let is_wii = game.platform == library::WII.platform;
            let g = prepare_dolphin(
                app,
                game,
                &rom,
                &display,
                &screen,
                language,
                &dolphin_cfg,
                graphics,
                is_wii,
                session.disc_index,
            )
            .await?;
            (g, None, ("dolphin", dolphin_cfg.dlss5, dolphin_cfg.backend == "vulkan"))
        } else if game.platform == library::WIIU.platform {
            let cemu_cfg = effective_settings(&config.emulator_settings.cemu, overrides.as_ref());
            let g = prepare_wiiu(app, game, &rom, &display, &screen, language, &cemu_cfg, graphics).await?;
            (g, None, ("cemu", cemu_cfg.dlss5, cemu_cfg.graphics_api == "vulkan"))
        } else if game.platform == library::SWITCH.platform {
            let mut eden_cfg = effective_settings(&config.emulator_settings.eden, overrides.as_ref());
            let restore_docked = session
                .switch_docked
                .is_some()
                .then(|| docked_mode_value(eden_cfg.docked_mode).to_string());
            if let Some(docked) = session.switch_docked {
                eden_cfg.docked_mode = docked;
            }
            let (g, restore) = prepare_switch(
                app,
                game,
                &rom,
                config,
                &eden_cfg,
                graphics,
                session.disable_mods,
                restore_docked,
            )
            .await?;
            (g, restore, ("eden", eden_cfg.dlss5, eden_cfg.backend == "vulkan"))
        } else if game.platform == library::SWITCH2.platform {
            let mut lichii_cfg =
                effective_settings(&config.emulator_settings.lichii, overrides.as_ref());
            let restore_docked = session
                .switch_docked
                .is_some()
                .then(|| docked_mode_value(lichii_cfg.docked_mode).to_string());
            if let Some(docked) = session.switch_docked {
                lichii_cfg.docked_mode = docked;
            }
            // One frame generation at a time: with DLSS 5 about to run, Lichii's own is off for the game
            let dlss5_runs = lichii_cfg.dlss5 && crate::enhancements::dlss5::ready_for_a_game();
            let restore_frame_gen = lichii::frame_gen_off_for_dlss5(&mut lichii_cfg, graphics, dlss5_runs);
            let (g, restore) = prepare_switch2(
                app,
                game,
                &rom,
                config,
                &lichii_cfg,
                graphics,
                session.disable_mods,
                restore_docked,
                restore_frame_gen,
            )
            .await?;
            (g, restore, ("lichii", lichii_cfg.dlss5, true))
        } else {
            // Without Microsoft's runtime gopher64 does not start: said before, the player installs it
            check_runtime(pin)?;
            let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;

            // The controllers plugged in now go to players 1 to 4. Settings it cannot read, gopher64 makes anew as it
            // starts: a copy is kept
            let config_file = engine::config_path(pin);
            if crate::own_files::read(&config_file)?.is_some_and(|text| serde_json::from_str::<Value>(&text).is_err()) {
                crate::own_files::set_aside(&config_file);
            }
            let controllers = gopher64::list_controllers(&exe).await?;
            let plan = gopher64::port_plan(&controllers);
            for &(number, port) in &plan {
                gopher64::assign_controller(&exe, number, port).await?;
            }

            let g64_cfg = effective_settings(&config.emulator_settings.gopher64, overrides.as_ref());
            let settings = gopher64::resolve(&g64_cfg, &display, Some(plan.len()));
            if !write_engine_config(&config_file, &settings)? {
                return Err(format!("EMU_ENGINE_FAILED|{}", config_file.display()));
            }

            game.exe_path = exe.to_string_lossy().into_owned();
            game.launch_args = gopher64::launch_args(&rom.path, settings.fullscreen);
            game.launch_env.clear();
            (game, None, ("gopher64", g64_cfg.dlss5, true))
        };

    // DLSS 5 never stops a game: without it, the game starts all the same and the player is told once
    let (engine_id, dlss5_on, is_vulkan) = dlss5_plan;
    let exe_buf = std::path::PathBuf::from(&prepared_game.exe_path);
    let dlss5 = tokio::task::spawn_blocking(move || {
        crate::enhancements::dlss5::prepare_for_launch(engine_id, &exe_buf, dlss5_on, is_vulkan)
    })
    .await
    .unwrap_or_else(|e| {
        eprintln!("[mango] DLSS 5 not prepared: {e}");
        Default::default()
    });
    let restore_switch_addons = if dlss5.runs { restore_switch_addons } else { restore::give_back_frame_gen(restore_switch_addons) };

    Ok(PreparedEmulation {
        game: prepared_game,
        restore_switch_addons,
        trusted_env: dlss5.env,
        restore_dlss5: dlss5.restore,
        dlss5_note: dlss5.note,
        unpacked,
    })
}

/// gopher64 writes its `config.json` on first run (`--list-controllers` is enough), and anew when it cannot
/// read it; Mango then changes only its own keys in it. `false` while there is none to change (EMU-03).
fn write_engine_config(path: &Path, settings: &gopher64::Settings) -> Result<bool, String> {
    let text = crate::own_files::read(path)?.unwrap_or_default();
    let mut config: Value = serde_json::from_str(&text).unwrap_or_default();
    if gopher64::patch_config(&mut config, settings).is_err() {
        return Ok(false);
    }
    let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes()).map(|()| true)
}

#[cfg(test)]
mod tests;
