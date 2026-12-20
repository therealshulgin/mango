//! Starting and stopping games, their folders and desktop shortcuts.

use crate::guards::*;
use crate::launcher::AppState;
use crate::{artwork, backstage, emulation, graphics, launcher};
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
    session: Option<crate::models::LaunchSessionOptions>,
) -> Result<(), String> {
    let mut opts = session.unwrap_or_default();
    if let Some(ps) = project_screen {
        opts.project_screen = ps;
    }
    let starting = backstage::Starting::begin();
    let started = start_game_with_session(app.clone(), state, game_id, opts).await;
    drop(starting);
    // Closed meanwhile, Mango was there for this game
    backstage::leave_with_the_last(&app);
    started
}

pub(crate) async fn start_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    project_screen: Option<bool>,
) -> Result<(), String> {
    let opts = crate::models::LaunchSessionOptions {
        project_screen: project_screen.unwrap_or(false),
        ..Default::default()
    };
    start_game_with_session(app, state, game_id, opts).await
}

async fn start_game_with_session(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    session: crate::models::LaunchSessionOptions,
) -> Result<(), String> {
    // Reject an already-running game BEFORE applying global graphics / prepare hooks, and reserve
    // the op slot until the child is spawned so concurrent updates cannot mutate it mid-prepare.
    let _starting = ensure_not_running_and_lock_op(&state, &game_id)?;
    let config = lock_recover(&state.config).clone();
    let global_graphics = config.global_graphics.clone();
    let mut how = launcher::Start {
        minimize: config.minimize_on_launch,
        use_proton: config.use_proton,
        proton_path: config.proton_path.clone(),
        linux_game_options: config.linux_game_options.get(&game_id).cloned(),
        mangohud_override: session.mangohud,
        ..Default::default()
    };
    let mut game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };

    // An emulated game: the engine gets the controllers and Mango's settings, then plays the ROM
    if emulation::library::is_emulated(&game) {
        drop(_starting);
        let _emu_guards = ensure_game_and_engine_idle(&state, &game_id)?;
        let other_emulated_running = {
            let running_ids: std::collections::HashSet<String> =
                lock_recover(&state.running).keys().cloned().collect();
            let lib = lock_recover(&state.library);
            lib.iter()
                .any(|g| emulation::library::is_emulated(g) && running_ids.contains(&g.id))
        };
        let prepared =
            emulation::prepare_launch(&app, game, &config, other_emulated_running, &session).await?;
        let game = prepared.game;
        how.restore_switch_addons = prepared.restore_switch_addons;
        how.trusted_env = prepared.trusted_env;
        how.restore_dlss5 = prepared.restore_dlss5;
        how.note = prepared.dlss5_note;
        how.unpacked = prepared.unpacked;
        if matches!(game.platform.as_str(), "GameCube" | "Wii") {
            let dolphin_dir = emulation::engine::engine_dir(&emulation::engine::DOLPHIN);
            let _ = std::fs::create_dir_all(&dolphin_dir);
            how.folder = Some(dolphin_dir);
        }
        // Minus and Plus together are Mango's to watch: ares quits with Home or Escape only, and
        // Dolphin by itself would show its window once more
        #[cfg(windows)]
        if let Some(engine) = emulation::engine_for(&game.platform).filter(|_| game.platform != emulation::library::N64.platform) {
            let id = game.id.clone();
            launcher::launch_game_process(app.clone(), game, how).await?;
            emulation::watch::watch(app, id, Some(engine));
            return Ok(());
        }
        return launcher::launch_game_process(app, game, how).await;
    }

    let sheet = game.clone();
    let own_arguments = tokio::task::spawn_blocking(move || crate::scanner::typed_arguments(&sheet)).await.unwrap_or_default();
    let typed = own_arguments.is_some();
    // The player's files its manifest names there, those of the last preparation
    game.launch_args = crate::updater::start_args(&game);

    // Apply Mango global graphics overrides automatically right before launching
    let item = game.repo.as_deref().and_then(crate::catalog::find_by_repo);
    let (game_for_gfx, item_for_gfx) = (game.clone(), item.clone());
    let gfx_res = tokio::task::spawn_blocking(move || {
        if let Some(item) = &item_for_gfx {
            crate::recomp_setup::settle_first(&game_for_gfx, item, &global_graphics);
        }
        graphics::apply_to_game(&game_for_gfx, &global_graphics)
    })
    .await
    .map_err(|e| e.to_string())?;
    // The game starts all the same, and the player knows why it does not look as they chose (REC-06)
    how.note = gfx_res.err().map(|e| format!("GRAPHICS_NOT_SET|{e}"));

    // A project the catalog knows: the program that plays it, its ROM beside its exe, its
    // controller picked. Without its ROM, the project's own screen opens to ask for it
    if let Some(program) = item.as_ref().and_then(|item| crate::recomp_setup::program(&game, item)) {
        game.exe_path = program.to_string_lossy().into_owned();
    }
    // Unless only its screen can make it playable again (LAS Recomp rebuilds its game code there)
    let past_screen = config.direct_play && !session.project_screen && !launcher::its_screen::wanted(&game);
    // Started on a disc by the catalog's command, or on its own screen: its manifest's own command
    // would do neither
    if item.as_ref().is_some_and(|item| item.disc.is_some()) && !typed {
        game.launch_args.clear();
    }
    let prepared = match &item {
        Some(item) => crate::recomp_setup::prepare(&app, &game, item, &config, past_screen).await,
        None => crate::recomp_setup::Prepared::nothing(),
    };
    game.launch_env.extend(prepared.env);
    if let Some(disc) = prepared.disc.map(|disc| disc.to_string_lossy().into_owned()) {
        remember_disc(&state, &game.id, disc);
    }

    // Past the project's own screen, unless the player asks for it from the game's sheet
    if prepared.ready && past_screen {
        game.launch_env.extend(prepared.direct_env);
        // Another program than its launcher, which its manifest's command is for, or one that takes nothing
        // but its ROM: what the player added alone (REC-13)
        if prepared.direct_program.is_some() || prepared.only_its_rom {
            game.launch_args = own_arguments.unwrap_or_default();
        }
        let direct = launcher::direct_args(&game).into_iter().chain(prepared.direct_args).collect();
        let on_disc = item.as_ref().is_some_and(|item| item.disc.is_some());
        game.launch_args = launcher::past_its_screen(game.launch_args, prepared.rom_arg, direct, on_disc);
        if let Some(program) = prepared.direct_program {
            game.exe_path = program.to_string_lossy().into_owned();
        }
        // Nothing to read nor to answer there, on its way to the game
        how.hide_console = item.as_ref().is_some_and(|item| item.disc.is_some()) || prepared.direct_folder.is_some();
        how.folder = prepared.direct_folder;
    } else {
        game.launch_args.extend(prepared.screen_args);
    }

    let id = game.id.clone();
    launcher::launch_game_process(app.clone(), game, how).await?;
    #[cfg(windows)]
    emulation::watch::watch(app, id, None);
    #[cfg(not(windows))]
    drop((app, id));
    Ok(())
}

/// The disc `game_id` starts on is the one it starts on from now on, whatever the dump folders get.
fn remember_disc(state: &AppState, game_id: &str, disc: String) {
    let mut lib = lock_recover(&state.library);
    let Some(slot) = lib.iter_mut().find(|g| g.id == game_id).filter(|g| g.last_disc.as_ref() != Some(&disc)) else {
        return;
    };
    slot.last_disc = Some(disc);
    if let Err(e) = crate::config::save_library(&lib) {
        eprintln!("[mango] disc not noted: {e}");
    }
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

#[tauri::command]
pub async fn add_mango_to_steam() -> Result<crate::models::SteamShortcutResult, String> {
    tokio::task::spawn_blocking(crate::steam_shortcut::add_current_mango_to_steam)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn add_game_to_steam(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<crate::models::SteamShortcutResult, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("GAME_NOT_FOUND")?
    };
    tokio::task::spawn_blocking(move || crate::steam_shortcut::add_game_to_steam(&game))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_screenshots(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<crate::screenshots::ScreenshotItem>, String> {
    let config = lock_recover(&state.config).clone();
    let library = lock_recover(&state.library).clone();
    let dirs = crate::screenshots::screenshot_dirs(&config, &library);
    {
        use tauri::Manager;
        let scope = app.asset_protocol_scope();
        for dir in &dirs {
            let safe_dir = std::fs::symlink_metadata(dir)
                .map(|m| m.is_dir() && !m.file_type().is_symlink())
                .unwrap_or(false);
            if safe_dir {
                let _ = scope.allow_directory(dir, true);
            }
        }
    }
    tokio::task::spawn_blocking(move || crate::screenshots::scan_screenshots(&config, &library))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_screenshot(
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let config = lock_recover(&state.config).clone();
    let library = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || {
        crate::screenshots::delete_screenshot_file(&config, &library, &path)
    })
    .await
    .map_err(|e| e.to_string())?
}
