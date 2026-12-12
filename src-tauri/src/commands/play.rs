//! Starting and stopping games, their folders and desktop shortcuts.

use crate::guards::*;
use crate::launcher::AppState;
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
    if is_game_busy(&game_id) {
        return Err("GAME_BUSY".into());
    }
    let config = lock_recover(&state.config).clone();
    let (minimize, global_graphics) = (config.minimize_on_launch, config.global_graphics.clone());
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
        // ares quits with Home or Escape: Minus and Plus together are Mango's to watch
        let watch = (game.platform == emulation::library::SNES.platform).then(|| game.id.clone());
        launcher::launch_game_process(app.clone(), game, minimize).await?;
        if let Some(id) = watch {
            emulation::quit_combo::watch(app, id);
        }
        return Ok(());
    }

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

    // A project the catalog knows: its ROM beside its exe, its controller picked. Without its ROM,
    // the project's own screen opens to ask for it
    let item = game.repo.as_deref().and_then(crate::catalog::find_by_repo);
    let ready = match &item {
        Some(item) => crate::recomp_setup::prepare(&app, &game, item, &config).await,
        None => true,
    };

    // Past the project's own screen, unless the player asks for it from the game's sheet
    let direct = launcher::direct_args(&game);
    if ready
        && config.direct_play
        && !project_screen.unwrap_or(false)
        && direct.first().is_some_and(|first| !game.launch_args.contains(first))
    {
        game.launch_args.extend(direct);
    }

    launcher::launch_game_process(app, game, minimize).await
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
    std::process::Command::new("explorer.exe")
        .arg(&target)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn create_shortcut(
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
    tokio::task::spawn_blocking(move || artwork::create_desktop_shortcut(&game, rounded_icon))
        .await
        .map_err(|e| e.to_string())?
}
