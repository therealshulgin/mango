mod artwork;
mod backstage;
mod backups;
mod catalog;
#[cfg_attr(not(windows), path = "close_linux.rs")]
mod close;
mod commands;
mod config;
mod diagnostics;
mod drives;
mod dumps;
mod emulation;
mod enhancements;
#[cfg(windows)]
mod front;
mod graphics;
mod guards;
mod ini_editor;
mod instance;
mod launcher;
mod models;
mod mods;
pub mod net;
mod nup;
mod own_files;
#[cfg(not(windows))]
#[path = "pads_linux.rs"]
mod pads;
mod profile_transfer;
mod recomp_setup;
mod runtimes;
mod save_sync;
mod scanner;
mod screenshots;
mod self_update;
mod sessions;
mod steam_shortcut;
mod system;
mod updater;
#[cfg(test)]
mod wording_tests;

use crate::guards::sync_asset_scope;
use crate::launcher::AppState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::Emitter;

static VERSION: OnceLock<String> = OnceLock::new();

/// This build's version, as its bundle carries it: `0.7.0`, or `0.7.1-beta.1` for the Linux beta.
pub(crate) fn version() -> &'static str {
    VERSION.get().map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}

/// One of the player's own files, asked for again as long as they want: Mango never opens without it, as a new
/// player's would be written in its place (FIC-03).
fn read_or_leave<T>(read: fn() -> Result<T, String>) -> Option<T> {
    loop {
        match read() {
            Ok(held) => return Some(held),
            Err(e) if system::ask_again(&config::out_of_reach(&e)) => {}
            Err(_) => return None,
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Started to read the controllers for ares: that alone, then leave
    if let Some(dll) = emulation::sdl::probe_arg() {
        emulation::sdl::print_pads(&dll);
        return;
    }
    let mut context = tauri::generate_context!();
    let _ = VERSION.set(context.package_info().version.to_string());
    #[cfg(not(windows))]
    {
        if std::env::args().nth(1).as_deref() == Some("--version") {
            println!("Mango {}", version());
            return;
        }
        system::prepare_window();
    }
    self_update::wait_for_previous();
    // For a game, by its shortcut: the Mango already open starts it, or this one, without its window
    let game = backstage::asked_for(std::env::args());
    if let Some(game) = &game {
        backstage::leave_word(game);
    }
    let Some(instance) = instance::Instance::claim(&config::app_data_dir()) else {
        return;
    };
    let _ = backstage::word_left();
    if game.is_some() {
        context.config_mut().app.windows.iter_mut().for_each(|window| window.create = false);
        backstage::begin();
    }
    self_update::clean_up();
    let Some(mut cfg) = read_or_leave(config::load_config) else {
        return;
    };
    net::set_offline_mode(cfg.offline_mode);
    // The library as it was left: the window opens at once, and the interface asks for a scan
    // behind it. Disks asleep used to hold the window back for seconds
    let Some(mut library) = read_or_leave(config::load_library) else {
        return;
    };
    launcher::played::count_what_was_noted(&mut library);
    // Replay any temporary Switch session or DLSS 5 cleanup left behind by an abrupt crash
    emulation::replay_pending_switch_restore();
    enhancements::replay_pending_dlss5_cleanup();
    // Settled now from the library, or by the first scan when the library has yet to be found
    if (!library.is_empty() || cfg.scan_dirs.is_empty()) && config::settle_consoles(&mut cfg, &library) {
        let _ = config::save_config(&cfg);
    }
    if config::settle_lichii_precache(&mut cfg) {
        let _ = config::save_config(&cfg);
    }
    scanner::sort_library(&mut library);
    catalog::open(&cfg.catalog_url);
    if config::settle_nes_recomps(&mut cfg, &library) {
        let _ = config::save_config(&cfg);
    }
    let emulated = cfg.emulated_consoles.clone();

    let scope_seed = library.clone();
    let app_state = AppState {
        config: Mutex::new(cfg),
        library: Mutex::new(library),
        running: Arc::new(Mutex::new(HashMap::new())),
    };

    let builder = tauri::Builder::default();
    // Known to the page before its first image: src/lib/webkit.ts
    #[cfg(not(windows))]
    let builder = match system::plain_window() {
        true => builder.plugin(tauri::plugin::Builder::<_>::new("plain").js_init_script("window.mangoPlain = true").build()),
        false => builder,
    };
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .register_asynchronous_uri_scheme_protocol(
            commands::artwork::THUMB_SCHEME,
            commands::artwork::thumbnail_protocol,
        )
        .setup(move |app| {
            sync_asset_scope(app.handle(), &scope_seed);
            tauri::async_runtime::spawn_blocking(artwork::prune_thumbnails);
            // The covers of games gone from the library. Not while it was read in part, which would cost the others theirs
            if !own_files::told_of("LIBRARY_") {
                let library = scope_seed.clone();
                tauri::async_runtime::spawn_blocking(move || artwork::sweep_orphans(&library));
            }
            let laid_out = scope_seed.clone();
            let started = std::time::SystemTime::now();
            tauri::async_runtime::spawn_blocking(move || {
                updater::sweep_laid_out(&laid_out);
                updater::sweep_staging(started);
                backups::sweep_leftovers(started);
                updater::sweep_cut_unpackings();
            });
            tauri::async_runtime::spawn(emulation::forget_unpacked());
            let handle = app.handle().clone();
            instance.on_call(move || backstage::called(&handle));
            if let Some(game) = game {
                tauri::async_runtime::spawn(backstage::play(app.handle().clone(), game));
            }
            #[cfg(not(windows))]
            pads::watch(app.handle().clone());
            // The engines catch up with a Mango that updated itself, once the window is up
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                if net::is_offline_mode() {
                    return;
                }
                backstage::on_stage().await;
                emulation::update_engines(&handle, &emulated).await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(not(windows))]
            if let tauri::WindowEvent::Focused(in_front) = event {
                pads::set_in_front(*in_front);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let first = match commands::closing::keeps_settings_first() {
                    true => Some("keep-settings"),
                    false => updater::holds_mango_open().then_some("closing"),
                };
                if let Some(first) = first {
                    api.prevent_close();
                    let _ = window.emit(first, ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::get_config,
            commands::library::save_config,
            commands::library::export_profile,
            commands::library::import_profile,
            commands::updates::find_dump_candidates,
            commands::library::get_library,
            commands::library::scan_library,
            commands::library::add_manual_game,
            commands::library::update_game_metadata,
            commands::library::toggle_game_favorite,
            commands::library::set_game_completion_status,
            commands::library::remove_game,
            commands::library::restore_removed_games,
            commands::play::get_running_games,
            commands::play::launch_game,
            commands::play::stop_game,
            #[cfg(windows)]
            commands::emulation::install_vcredist,
            commands::settings::read_ini,
            commands::settings::write_ini,
            commands::play::open_folder,
            #[cfg(not(windows))]
            commands::play::open_link,
            commands::updates::check_game_update,
            commands::updates::check_all_updates,
            commands::updates::run_update_pipeline,
            commands::catalog::get_catalog,
            commands::catalog::fetch_catalog,
            commands::catalog::check_catalog_status,
            commands::library::discover_recomp_folders,
            commands::setup::list_install_drives,
            commands::setup::discover_dump_folders,
            commands::setup::inspect_dump_folder,
            commands::setup::inspect_recomp_folder,
            commands::settings::inspect_runtimes,
            commands::settings::import_runtime_dll,
            commands::settings::sync_runtimes_from_library,
            commands::settings::deploy_runtimes_to_game,
            commands::settings::deploy_runtimes_all,
            commands::settings::give_back_original_runtime,
            commands::settings::inspect_dlss5,
            commands::settings::import_dlss5,
            commands::settings::clear_dlss5_vault,
            commands::settings::set_dlss5_addon,
            commands::settings::set_dlss5_level,
            commands::diagnostics::get_system_diagnostics,
            commands::diagnostics::gpu_vendors,
            commands::diagnostics::read_game_logs,
            commands::diagnostics::build_diagnostic_report,
            commands::diagnostics::failure_report,
            commands::updates::install_from_catalog,
            commands::updates::reinstall_game,
            commands::artwork::sgdb_search_games,
            commands::artwork::sgdb_get_artwork,
            commands::artwork::nintendo_search_artwork,
            commands::artwork::apply_artwork_url,
            commands::artwork::apply_artwork_file,
            commands::artwork::auto_fetch_missing_artwork,
            commands::settings::preview_global_graphics,
            commands::settings::apply_global_graphics_all,
            commands::settings::set_game_use_global_graphics,
            commands::play::create_shortcut,
            commands::play::add_mango_to_steam,
            commands::play::add_game_to_steam,
            commands::play::list_screenshots,
            commands::play::delete_screenshot,
            commands::artwork::read_image_data_url,
            commands::saves::list_game_mods,
            commands::saves::set_mod_enabled,
            commands::saves::reorder_game_mods,
            commands::saves::install_mod_from_path,
            commands::saves::delete_game_mod,
            commands::saves::list_save_backups,
            commands::saves::create_save_backup,
            commands::saves::restore_save_backup,
            commands::saves::delete_save_backup,
            commands::saves::get_save_sync_status,
            commands::saves::push_save_sync,
            commands::saves::pull_save_sync,
            commands::saves::open_backups_folder,
            commands::updates::run_prepare_wizard,
            commands::updates::prepare_room,
            commands::updates::spared_inputs,
            commands::updates::prepare_again,
            commands::updates::stop_prepare,
            commands::closing::stay_open,
            commands::closing::close_mango,
            commands::closing::settings_to_keep,
            commands::closing::close_again,
            commands::backstage::take_waiting,
            commands::emulation::install_emulation_engine,
            commands::emulation::get_emulator_statuses,
            commands::emulation::save_emulator_settings,
            commands::emulation::set_game_emulator_overrides,
            commands::emulation::sync_switch_keys,
            commands::emulation::import_switch_keys,
            commands::emulation::import_switch_firmware,
            commands::emulation::list_cemu_graphic_packs,
            commands::emulation::set_cemu_graphic_pack_enabled,
            commands::emulation::list_orphan_switch_addons,
            commands::emulation::test_proton_launch,
            commands::emulation::get_switch_addon_state,
            commands::emulation::set_switch_addon_enabled,
            commands::emulation::verify_game_dump,
            commands::emulation::get_game_storage_info,
            commands::emulation::clear_game_shader_cache,
            commands::emulation::open_emulator_folder,
            commands::emulation::get_linux_environment,
            commands::library::list_play_sessions,
            commands::self_update::check_mango_update,
            commands::self_update::install_mango_update,
            commands::self_update::restart_mango,
        ])
        .build(context)
        .expect("error while running Mango")
        .run(|app, event| match event {
            // Its window closed, Mango stays for a game
            tauri::RunEvent::ExitRequested { code: None, api, .. } if backstage::stays_for_a_game(app) => api.prevent_exit(),
            tauri::RunEvent::Exit => updater::stop_all(),
            _ => {}
        });
}
