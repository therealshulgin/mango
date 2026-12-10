use crate::models::{GameEntry, GlobalGraphicsConfig, MangoConfig};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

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

/// Light copies of the covers shown on the tiles (see `artwork::thumbs`).
pub fn thumbs_dir() -> PathBuf {
    let dir = app_data_dir().join("thumbs");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Where Mango keeps the emulators it installs, one folder per engine.
pub fn engines_dir() -> PathBuf {
    app_data_dir().join("engines")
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

pub fn catalog_status_path() -> PathBuf {
    app_data_dir().join("catalog-status.json")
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
        dump_dirs: Vec::new(),
        n64_emulation: false,
        catalog_url: String::new(),
        show_unprepared: true,
    }
}

/// Writes `bytes` to `path` through a unique temporary file in the same directory, flushed to
/// disk and then renamed over the target, so a crash never leaves a truncated file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("PATH_INVALID|{}", path.display()))?;
    let failed = |e: std::io::Error| format!("FILE_WRITE_FAILED|{}|{}", path.display(), e);
    fs::create_dir_all(parent).map_err(failed)?;
    let fname = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let tmp = parent.join(format!(".{}.tmp-{}", fname, uuid::Uuid::new_v4()));

    let write_result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(failed(e));
    }

    // Antivirus or indexer handles can briefly block the replace on Windows; retry a few times.
    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(40 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.map_or_else(|| format!("PATH_INVALID|{}", path.display()), failed))
}

/// Keeps an unreadable settings file aside instead of silently overwriting it.
fn quarantine_corrupt(path: &Path) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".into());
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup = path.with_file_name(format!("{}.corrupt-{}.json", stem, stamp));
    if fs::copy(path, &backup).is_err() {
        eprintln!("[mango] could not back up corrupt {}", path.display());
    } else {
        eprintln!(
            "[mango] {} was unreadable, a copy was kept as {}",
            path.display(),
            backup.display()
        );
    }
}

fn non_empty_text(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .filter(|t| !t.trim().trim_start_matches('\u{feff}').is_empty())
}

pub fn load_config() -> MangoConfig {
    let path = config_path();
    if let Some(text) = non_empty_text(&path) {
        match serde_json::from_str::<MangoConfig>(text.trim_start_matches('\u{feff}')) {
            Ok(cfg) => return cfg,
            Err(_) => quarantine_corrupt(&path),
        }
    }
    let cfg = default_config();
    if let Err(e) = save_config(&cfg) {
        eprintln!("[mango] could not write default config: {}", e);
    }
    cfg
}

pub fn save_config(cfg: &MangoConfig) -> Result<(), String> {
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    write_atomic(&config_path(), json.as_bytes())
}

/// Loads the library, skipping (but preserving on disk) individual entries that no longer parse.
pub fn load_library() -> Vec<GameEntry> {
    let path = library_path();
    let Some(text) = non_empty_text(&path) else {
        return Vec::new();
    };
    let raw: Vec<Value> = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(_) => {
            quarantine_corrupt(&path);
            return Vec::new();
        }
    };
    let total = raw.len();
    let games: Vec<GameEntry> = raw
        .into_iter()
        .filter_map(|v| serde_json::from_value::<GameEntry>(v).ok())
        .collect();
    if games.len() != total {
        quarantine_corrupt(&path);
    }
    games
}

pub fn save_library(games: &[GameEntry]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(games).map_err(|e| e.to_string())?;
    write_atomic(&library_path(), json.as_bytes())
}
