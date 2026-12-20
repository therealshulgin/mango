//! Mango's settings written into the emulators installed, outside any game.

use super::*;
use crate::guards::lock_recover;
use crate::launcher::AppState;
use std::collections::BTreeSet;
use std::sync::Mutex;

/// The emulators whose settings changed during a game of theirs, for when it is over: written at once, they were
/// undone by the emulator as it closed, or by what its session puts back (EMU-13).
static WAITING: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// The emulators, and the consoles each plays.
const ENGINES: [(&engine::EnginePin, &[&str]); 6] = [
    (&engine::LICHII, &[library::SWITCH2.platform]),
    (&engine::EDEN, &[library::SWITCH.platform]),
    (&engine::CEMU, &[library::WIIU.platform]),
    (&engine::DOLPHIN, &[library::GAMECUBE.platform, library::WII.platform]),
    (&engine::GOPHER64, &[library::N64.platform]),
    (&engine::ARES, &[library::SNES.platform, library::NES.platform]),
];

/// The consoles whose emulator has Mango's settings now, and the emulators that could not be given theirs, with why.
#[derive(Debug, Default)]
pub struct Handed {
    pub consoles: Vec<String>,
    pub failed: Vec<(&'static str, String)>,
}

/// Gives the emulators installed (those of one `console`, or all) Mango's settings, outside any game. Each on its
/// own: a file one of them cannot have written costs none of the others theirs (EMU-02).
pub async fn apply_settings_to_installed(app: &AppHandle, console: Option<&str>) -> Handed {
    let state = app.state::<AppState>();
    let config = lock_recover(&state.config).clone();
    let playing: BTreeSet<String> = {
        let running: Vec<String> = lock_recover(&state.running).keys().cloned().collect();
        let library = lock_recover(&state.library);
        library.iter().filter(|g| library::is_emulated(g) && running.contains(&g.id)).map(|g| g.platform.clone()).collect()
    };
    let screen = screen_of(app);
    let wanted = ENGINES.into_iter().filter(|(_, consoles)| console.is_none_or(|console| consoles.contains(&console)));
    let (later, now): (Vec<_>, Vec<_>) = wanted.partition(|(_, consoles)| consoles.iter().any(|console| playing.contains(*console)));
    lock_recover(&WAITING).extend(later.into_iter().map(|(pin, _)| pin.id));
    let mut handed = hand_settings(&config, &screen, now).await;
    handed.consoles.retain(|had| console.is_none_or(|console| console == had));
    handed
}

/// Gives the emulators that waited for the end of a game the settings chosen during it.
pub async fn apply_waiting_settings(app: &AppHandle) {
    let waiting = std::mem::take(&mut *lock_recover(&WAITING));
    for (_, consoles) in ENGINES.into_iter().filter(|(pin, _)| waiting.contains(pin.id)) {
        for (engine, error) in apply_settings_to_installed(app, consoles.first().copied()).await.failed {
            eprintln!("[mango] {engine} did not get the settings chosen during its game: {error}");
        }
    }
}

async fn hand_settings(config: &MangoConfig, screen: &Screen, engines: Vec<(&'static engine::EnginePin, &'static [&'static str])>) -> Handed {
    let mut handed = Handed::default();
    // An emulator being installed, or a game being taken out of its archive, holds it for minutes: each start writes the
    // settings anyway (I-8)
    let Ok(_engine) = tokio::time::timeout(std::time::Duration::from_secs(3), ENGINE_LOCK.lock()).await else {
        return handed;
    };
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (pin, consoles) in engines {
        match hand_to(pin, config, screen, &plugged).await {
            Ok(true) => handed.consoles.extend(consoles.iter().map(|console| console.to_string())),
            Ok(false) => {}
            Err(error) => handed.failed.push((pin.name, error)),
        }
    }
    handed
}

/// Gives one emulator Mango's settings. `false` when there is nothing to write: it is not installed, has made no
/// settings of its own yet, or is the player's.
async fn hand_to(pin: &engine::EnginePin, config: &MangoConfig, screen: &Screen, plugged: &[controllers::Controller]) -> Result<bool, String> {
    let (settings, global) = (&config.emulator_settings, &config.global_graphics);
    let display = display_for(global, screen.height);
    let language = match global.game_language.as_str() {
        "game" => config.language.as_str(),
        chosen => chosen,
    };
    let dir = engine::engine_dir(pin);
    match pin.id {
        "lichii" | "eden" => {
            let switch2 = pin.id == engine::LICHII.id;
            let (platform, custom) = match switch2 {
                true => (library::SWITCH2.platform, &settings.lichii.custom_exe),
                false => (library::SWITCH.platform, &settings.eden.custom_exe),
            };
            let custom = engine::resolve_custom_exe(custom.as_deref());
            if custom.is_none() && !engine::is_installed(pin) && !dir.is_dir() {
                return Ok(false);
            }
            let user = switch_user_dir(platform, custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, pin.id, true);
            let file = switch_config_path(platform, custom.as_deref(), &dir);
            let pads = probe_sdl_pads_if_available().await;
            let mut ini = switch_ini::QtIni::load_for_write(&file)?;
            match switch2 {
                true => lichii::apply_to_ini(&mut ini, &settings.lichii, global, &config.language, plugged, &pads),
                false => eden::apply_to_ini(&mut ini, &settings.eden, global, &config.language, plugged, &pads),
            }
            switch_ini::write_game_dirs_of(&mut ini, &config.dump_dirs, user != dir.join("user"));
            write_atomic(&file, ini.render().as_bytes())?;
        }
        // On Linux the Cemu is the player's own: written for a game alone, as it starts, their settings kept.
        // Outside one, nothing of theirs changes
        "cemu" => {
            if cfg!(not(windows)) || !engine::is_installed(pin) {
                return Ok(false);
            }
            let file = cemu::data_dir(&dir).join("settings.xml");
            let existing = cemu::read_settings_for_write(&file)?;
            let mango = cemu::settings_with_options(&display, screen, language, &settings.cemu, global);
            write_atomic(&file, cemu::settings_over(mango, existing.as_deref()).as_bytes())?;
        }
        "dolphin" => {
            if !engine::is_installed(pin) && !(cfg!(not(windows)) && dir.is_dir()) {
                return Ok(false);
            }
            let files = dolphin::settings_with_options(plugged, &display, screen, language, &settings.dolphin, global);
            dolphin::write_settings(&dolphin::user_dir(&dir).join("Config"), files)?;
        }
        "gopher64" => {
            if !engine::is_installed(pin) {
                return Ok(false);
            }
            // Its controllers are given as a game starts: those it has stay until then (EMU-10)
            return write_engine_config(&engine::config_path(pin), &gopher64::resolve(&settings.gopher64, &display, None));
        }
        _ => {
            if cfg!(not(windows)) || !engine::is_installed(pin) {
                return Ok(false);
            }
            let pads = sdl::pads(&dir).await.unwrap_or_default();
            let text = ares::settings_with_options(&pads, &dir.join("saves"), &settings.ares, &display);
            ares::write_settings(&ares::settings_path(&dir), &text)?;
        }
    }
    Ok(true)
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
