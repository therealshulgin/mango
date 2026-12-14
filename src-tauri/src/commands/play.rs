//! Starting and stopping games, their folders and desktop shortcuts.

use crate::guards::*;
use crate::launcher::AppState;
use crate::models::GameEntry;
use crate::{artwork, emulation, graphics, launcher};
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_running_games(state: State<AppState>) -> Result<Vec<String>, String> {
    let running = lock_recover(&state.running);
    Ok(running.keys().cloned().collect())
}

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    project_screen: Option<bool>,
) -> Result<(), String> {
    // Until it runs: what gets it ready takes a while (its ROM looked for), and an update started
    // meanwhile would change it under its feet
    let _starting = acquire_game_op(&game_id)?;
    let config = lock_recover(&state.config).clone();
    let global_graphics = config.global_graphics.clone();
    let mut how = launcher::Start { minimize: config.minimize_on_launch, ..Default::default() };
    let mut game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };

    // An emulated game: the engine gets the controllers and Mango's settings, then plays the ROM
    if emulation::library::is_emulated(&game) {
        let game = emulation::prepare_launch(&app, game, &config).await?;
        // Minus and Plus together are Mango's to watch: ares quits with Home or Escape only, and
        // Dolphin by itself would show its window once more
        #[cfg(windows)]
        if let Some(engine) = emulation::engine_for(&game.platform).filter(|_| game.platform != emulation::library::N64.platform) {
            let id = game.id.clone();
            launcher::launch_game_process(app.clone(), game, how).await?;
            emulation::watch::watch(app, id, engine);
            return Ok(());
        }
        return launcher::launch_game_process(app, game, how).await;
    }

    // The player's files its manifest names there, those of the last preparation
    game.launch_args = crate::updater::start_args(&game);

    // Apply Mango global graphics overrides automatically right before launching
    let game_for_gfx = game.clone();
    let gfx_res =
        tokio::task::spawn_blocking(move || graphics::apply_to_game(&game_for_gfx, &global_graphics))
            .await
            .map_err(|e| e.to_string())?;
    if let Err(e) = gfx_res {
        eprintln!(
            "[mango] failed to apply global graphics overrides for {}: {}",
            game.name, e
        );
    }

    // A project the catalog knows: the program that plays it, its ROM beside its exe, its
    // controller picked. Without its ROM, the project's own screen opens to ask for it
    let item = game.repo.as_deref().and_then(crate::catalog::find_by_repo);
    if let Some(program) = item.as_ref().and_then(|item| crate::recomp_setup::program(&game, item)) {
        game.exe_path = program.to_string_lossy().into_owned();
    }
    let past_screen = config.direct_play && !project_screen.unwrap_or(false);
    // Started on a disc by the catalog's command, or on its own screen: its manifest's own command
    // would do neither
    if item.as_ref().is_some_and(|item| item.disc.is_some()) && !game.manual {
        game.launch_args.clear();
    }
    let prepared = match &item {
        Some(item) => crate::recomp_setup::prepare(&app, &game, item, &config, past_screen).await,
        None => crate::recomp_setup::Prepared::nothing(),
    };
    game.launch_env.extend(prepared.env);

    // Past the project's own screen, unless the player asks for it from the game's sheet
    if prepared.ready && past_screen {
        game.launch_env.extend(prepared.direct_env);
        // Another program than its launcher, which its manifest's command is for
        if prepared.direct_program.is_some() && !game.manual {
            game.launch_args.clear();
        }
        let direct = launcher::direct_args(&game).into_iter().chain(prepared.direct_args).collect();
        game.launch_args = launcher::past_its_screen(game.launch_args, prepared.rom_arg, direct);
        if let Some(program) = prepared.direct_program {
            game.exe_path = program.to_string_lossy().into_owned();
        }
        // Nothing to read nor to answer there, on its way to the game
        how.hide_console = item.as_ref().is_some_and(|item| item.disc.is_some()) || prepared.direct_folder.is_some();
        how.folder = prepared.direct_folder;
    }

    launcher::launch_game_process(app, game, how).await
}

#[tauri::command]
pub async fn stop_game(app: AppHandle, game_id: String) -> Result<(), String> {
    launcher::stop_game_process(&app, &game_id).await
}

#[tauri::command]
pub fn open_folder(state: State<AppState>, path: String) -> Result<(), String> {
    let target = ensure_allowed_folder_path(&state, &path)?;
    if !target.exists() {
        std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    }
    if !target.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    crate::system::open_folder(&target).map_err(|e| e.to_string())
}

/// Opens a page in the player's browser. The interface's own way would give it the environment of
/// Mango's AppImage, whose libraries a browser must not load.
#[cfg(not(windows))]
#[tauri::command]
pub fn open_link(url: String) -> Result<(), String> {
    let page = reqwest::Url::parse(&url).ok().filter(|url| url.scheme() == "https");
    let page = page.ok_or("PATH_NOT_ALLOWED")?;
    crate::system::open(page.as_str().as_ref()).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_shortcut(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    rounded_icon: bool,
) -> Result<String, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    // Its engine, which the first game played installs, and what Mango sets in it: without them
    // the shortcut led to nothing
    let game = if emulation::library::is_emulated(&game) {
        let config = lock_recover(&state.config).clone();
        emulation::prepare_launch(&app, game, &config).await?
    } else {
        GameEntry { launch_args: crate::updater::start_args(&game), ..game }
    };
    tokio::task::spawn_blocking(move || artwork::create_desktop_shortcut(&game, rounded_icon))
        .await
        .map_err(|e| e.to_string())?
}
