use crate::models::{GameEntry, GlobalGraphicsConfig, MangoConfig};
use std::fs;
use std::path::PathBuf;

/// Returns `true` when Mango runs in portable mode (`portable.txt` next to `Mango.exe`).
pub fn is_portable_mode() -> bool {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("portable.txt").is_file();
        }
    }
    false
}

pub fn app_data_dir() -> PathBuf {
    if is_portable_mode() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let portable_data = dir.join("data");
                let _ = fs::create_dir_all(&portable_data);
                return portable_data;
            }
        }
    }
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Mango");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn artwork_dir() -> PathBuf {
    let dir = app_data_dir().join("artwork");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn icons_dir() -> PathBuf {
    let dir = app_data_dir().join("icons");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn runtimes_dir() -> PathBuf {
    let dir = app_data_dir().join("runtimes");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn backups_dir() -> PathBuf {
    let dir = app_data_dir().join("backups");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn catalog_cache_path() -> PathBuf {
    app_data_dir().join("catalog-cache.json")
}

fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

fn library_path() -> PathBuf {
    app_data_dir().join("library.json")
}

/// Public-ready default config with zero hardcoded user drive letters.
/// Auto-detects RecompLauncher's existing library folder if present on the machine.
pub fn default_config() -> MangoConfig {
    let mut scan_dirs = Vec::new();

    // Auto-seed RecompLauncher's standard folder if the user already has recomps installed there
    if let Some(local) = dirs::data_local_dir() {
        for rel in ["RecompLauncher\\games", "RecompLauncher\\ports"] {
            let candidate = local.join(rel);
            if candidate.is_dir() {
                scan_dirs.push(candidate.to_string_lossy().to_string());
            }
        }
    }

    let default_install_dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from(r"C:\Games"))
        .join("Games")
        .join("Mango")
        .to_string_lossy()
        .to_string();

    MangoConfig {
        scan_dirs,
        default_install_dir,
        theme: "dark".to_string(),
        sounds_enabled: true,
        controller_layout: "nintendo".to_string(),
        steamgriddb_api_key: String::new(),
        minimize_on_launch: false,
        view_mode: "carousel".to_string(),
        language: "fr".to_string(),
        global_graphics: GlobalGraphicsConfig::default(),
        catalog_url: String::new(),
    }
}

pub fn load_config() -> MangoConfig {
    let path = config_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<MangoConfig>(&text) {
            return cfg;
        }
    }
    let cfg = default_config();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &MangoConfig) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_library() -> Vec<GameEntry> {
    let path = library_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(games) = serde_json::from_str::<Vec<GameEntry>>(&text) {
            return games;
        }
    }
    Vec::new()
}

pub fn save_library(games: &[GameEntry]) -> Result<(), String> {
    let path = library_path();
    let json = serde_json::to_string_pretty(games).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}
