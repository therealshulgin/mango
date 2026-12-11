mod artwork;
mod backups;
mod catalog;
mod commands;
mod config;
mod diagnostics;
mod drives;
mod dumps;
mod emulation;
mod graphics;
mod guards;
mod ini_editor;
mod launcher;
mod models;
mod mods;
pub mod net;
mod nup;
mod runtimes;
mod scanner;
mod updater;
#[cfg(test)]
mod wording_tests;

use crate::guards::sync_asset_scope;
use crate::launcher::AppState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load_config();
    let existing = config::load_library();
    let initial_library = emulation::library::scan_with_roms(&cfg, &existing);
    if let Err(e) = config::save_library(&initial_library) {
        eprintln!("[mango] failed to persist initial library: {}", e);
    }

    let scope_seed = initial_library.clone();
    let app_state = AppState {
        config: Mutex::new(cfg),
        library: Mutex::new(initial_library),
        running: Arc::new(Mutex::new(HashMap::new())),
    };

    tauri::Builder::default()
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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::get_config,
            commands::library::save_config,
            commands::updates::find_dump_candidates,
            commands::library::get_library,
            commands::library::scan_library,
            commands::library::add_manual_game,
            commands::library::update_game_metadata,
            commands::library::remove_game,
            commands::play::get_running_games,
            commands::play::launch_game,
            commands::play::stop_game,
            commands::settings::read_ini,
            commands::settings::write_ini,
            commands::play::open_folder,
            commands::updates::check_game_update,
            commands::updates::check_all_updates,
            commands::updates::run_update_pipeline,
            commands::catalog::get_catalog,
            commands::catalog::fetch_catalog,
            commands::catalog::export_catalog_json,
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
            commands::diagnostics::get_system_diagnostics,
            commands::diagnostics::read_game_logs,
            commands::diagnostics::build_diagnostic_report,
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
            commands::saves::open_backups_folder,
            commands::updates::run_prepare_wizard,
            commands::emulation::emulation_status,
            commands::emulation::install_emulation_engine,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mango");
}
