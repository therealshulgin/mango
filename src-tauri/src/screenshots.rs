//! Switch-style Screenshot Album scanner across managed emulators and installed recomps.
//! Read-only discovery plus canonicalized deletion strictly confined to known screenshot folders.

use crate::emulation::engine::{self, ARES, CEMU, DOLPHIN, EDEN, GOPHER64, LICHII};
use crate::emulation::{cemu, dolphin, switch_user_dir};
use crate::guards::{path_starts_with_ci, stays_in_root_on_disk};
use crate::models::{AdapterKind, GameEntry, MangoConfig};
use crate::scanner::path_key;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const MAX_SCREENSHOTS: usize = 500;
const MAX_SCAN_DEPTH: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotItem {
    pub path: String,
    pub file_name: String,
    pub source: String,
    pub platform: Option<String>,
    pub game_id: Option<String>,
    pub game_name: Option<String>,
    pub modified_at: Option<String>,
    pub modified_unix: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct ScreenshotRoot {
    pub dir: PathBuf,
    pub source: String,
    pub platform: Option<String>,
    /// For an engine of several consoles, the consoles whose games its pictures may be of.
    pub among: &'static [&'static str],
    pub game_id: Option<String>,
    pub game_name: Option<String>,
}

fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "bmp"
            )
        })
}

fn is_non_symlink_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.is_dir() && !m.file_type().is_symlink())
        .unwrap_or(false)
}

fn engine_dir_of(pin: &engine::EnginePin) -> PathBuf {
    engine::engine_dir(pin)
}

/// Collects every managed emulator and recomp screenshot directory Mango is allowed to inspect.
pub(crate) fn screenshot_roots(config: &MangoConfig, library: &[GameEntry]) -> Vec<ScreenshotRoot> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut push = |root: ScreenshotRoot| {
        if fs::symlink_metadata(&root.dir)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return;
        }
        let key = path_key(&root.dir);
        if seen.insert(key) {
            out.push(root);
        }
    };

    let emu = &config.emulator_settings;

    let lichii_dir = engine_dir_of(&LICHII);
    let lichii_custom = engine::resolve_custom_exe(emu.lichii.custom_exe.as_deref());
    for user in [
        switch_user_dir("Switch 2", lichii_custom.as_deref(), &lichii_dir),
        lichii_dir.join("user"),
    ] {
        push(ScreenshotRoot {
            dir: user.join("screenshots"),
            source: "Lichii".into(),
            platform: Some("Switch 2".into()),
            among: &[],
            game_id: None,
            game_name: None,
        });
    }

    let eden_dir = engine_dir_of(&EDEN);
    let eden_custom = engine::resolve_custom_exe(emu.eden.custom_exe.as_deref());
    for user in [
        switch_user_dir("Switch", eden_custom.as_deref(), &eden_dir),
        eden_dir.join("user"),
    ] {
        push(ScreenshotRoot {
            dir: user.join("screenshots"),
            source: "Eden".into(),
            platform: Some("Switch".into()),
            among: &[],
            game_id: None,
            game_name: None,
        });
    }

    let dolphin_dir = engine_dir_of(&DOLPHIN);
    push(ScreenshotRoot {
        dir: dolphin::user_dir(&dolphin_dir).join("ScreenShots"),
        source: "Dolphin".into(),
        platform: None,
        among: &["GameCube", "Wii"],
        game_id: None,
        game_name: None,
    });

    let cemu_dir = engine_dir_of(&CEMU);
    for cemu_shots in [
        cemu_dir.join("screenshots"),
        cemu::data_dir(&cemu_dir).join("screenshots"),
    ] {
        push(ScreenshotRoot {
            dir: cemu_shots,
            source: "Cemu".into(),
            platform: Some("Wii U".into()),
            among: &[],
            game_id: None,
            game_name: None,
        });
    }

    push(ScreenshotRoot {
        dir: engine_dir_of(&GOPHER64).join("portable_data").join("screenshots"),
        source: "gopher64".into(),
        platform: Some("N64".into()),
        among: &[],
        game_id: None,
        game_name: None,
    });

    // ares plays the SNES and the NES: a picture is matched with either's games, never another console's,
    // as Dolphin's with the GameCube's and the Wii's
    push(ScreenshotRoot {
        dir: engine_dir_of(&ARES).join("screenshots"),
        source: "ares".into(),
        platform: None,
        among: &["SNES", "NES"],
        game_id: None,
        game_name: None,
    });

    // Recomp game screenshot folders (only non-emulated entries, strictly confined to game roots)
    for g in library.iter().filter(|g| g.adapter != AdapterKind::Emulated) {
        for base in [&g.install_dir, &g.data_dir] {
            if base.trim().is_empty() {
                continue;
            }
            let base_path = Path::new(base);
            for sub in ["screenshots", "Screenshots", "ScreenShots"] {
                let candidate = base_path.join(sub);
                if is_non_symlink_dir(&candidate) && stays_in_root_on_disk(&candidate, base_path) {
                    push(ScreenshotRoot {
                        dir: candidate,
                        source: g.name.clone(),
                        platform: Some(g.platform.clone()),
                        among: &[],
                        game_id: Some(g.id.clone()),
                        game_name: Some(g.name.clone()),
                    });
                }
            }
        }
    }

    out
}

pub(crate) fn screenshot_dirs(config: &MangoConfig, library: &[GameEntry]) -> Vec<PathBuf> {
    screenshot_roots(config, library)
        .into_iter()
        .map(|r| r.dir)
        .collect()
}

/// Whether a picture of `root` may be of `game`: one of its console, or of one of its engine's.
fn root_holds(root: &ScreenshotRoot, game: &GameEntry) -> bool {
    match &root.platform {
        Some(platform) => &game.platform == platform,
        None => root.among.is_empty() || root.among.contains(&game.platform.as_str()),
    }
}

fn match_game_for_shot<'a>(
    root: &ScreenshotRoot,
    rel_path: &Path,
    file_name: &str,
    library: &'a [GameEntry],
) -> (Option<String>, Option<String>, Option<String>) {
    if root.game_id.is_some() {
        return (
            root.game_id.clone(),
            root.game_name.clone(),
            root.platform.clone(),
        );
    }

    let rel_str = rel_path.to_string_lossy().to_ascii_lowercase();
    let name_lc = file_name.to_ascii_lowercase();

    // 1. Direct game code / Title ID match (Dolphin `ScreenShots/<GAME_ID>/...`, Switch Title ID, Cemu Title ID)
    for g in library {
        let Some(code) = g
            .rom
            .as_ref()
            .map(|r| r.game_code.trim())
            .filter(|c| c.len() >= 4)
        else {
            continue;
        };
        if !root_holds(root, g) {
            continue;
        }
        let code_lc = code.to_ascii_lowercase();
        if rel_str.contains(&code_lc) || name_lc.contains(&code_lc) {
            return (Some(g.id.clone()), Some(g.name.clone()), Some(g.platform.clone()));
        }
    }

    // 2. Fallback: filename starts with normalized game title (Eden/Lichii `<GameName>_YYYY-MM-DD...`)
    let normalize = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let shot_norm = normalize(file_name);
    if shot_norm.len() >= 5 {
        // "Mega Man 2 (USA)" starts as "Mega Man" does: the longest name is the game's (N-14)
        let named = library
            .iter()
            .filter(|g| root_holds(root, g))
            .map(|g| (normalize(&g.name), g))
            .filter(|(name, _)| name.len() >= 5 && shot_norm.starts_with(name.as_str()))
            .max_by_key(|(name, _)| name.len());
        if let Some((_, g)) = named {
            return (Some(g.id.clone()), Some(g.name.clone()), Some(g.platform.clone()));
        }
    }

    (None, None, root.platform.clone())
}

/// Scans all known screenshot directories and returns up to 500 newest screenshots.
pub fn scan_screenshots(config: &MangoConfig, library: &[GameEntry]) -> Vec<ScreenshotItem> {
    scan_roots(&screenshot_roots(config, library), library)
}

fn scan_roots(roots: &[ScreenshotRoot], library: &[GameEntry]) -> Vec<ScreenshotItem> {
    let mut items = Vec::new();
    let mut seen_files: HashSet<String> = HashSet::new();

    for root in roots {
        if !root.dir.is_dir() {
            continue;
        }
        for entry in WalkDir::new(&root.dir)
            .max_depth(MAX_SCAN_DEPTH)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if entry.path_is_symlink() || !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !is_image_file(path) {
                continue;
            }
            let key = path_key(path);
            if !seen_files.insert(key) {
                continue;
            }
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let rel = path.strip_prefix(&root.dir).unwrap_or(path);
            let (game_id, game_name, platform) = match_game_for_shot(root, rel, file_name, library);
            let meta = fs::metadata(path).ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_sys = meta.and_then(|m| m.modified().ok());
            let modified_unix = modified_sys
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let modified_at = modified_sys.map(|t| DateTime::<Utc>::from(t).to_rfc3339());

            items.push(ScreenshotItem {
                path: path.to_string_lossy().into_owned(),
                file_name: file_name.to_string(),
                source: root.source.clone(),
                platform,
                game_id,
                game_name,
                modified_at,
                modified_unix,
                size_bytes,
            });
        }
    }

    items.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    items.truncate(MAX_SCREENSHOTS);
    items
}

/// Deletes a single screenshot file after proving it resides strictly inside one of Mango's
/// managed screenshot directories (symlink-safe, image extension required).
pub fn delete_screenshot_file(
    config: &MangoConfig,
    library: &[GameEntry],
    raw_path: &str,
) -> Result<(), String> {
    delete_in_roots(&screenshot_dirs(config, library), Path::new(raw_path))
}

fn delete_in_roots(roots: &[PathBuf], raw_path: &Path) -> Result<(), String> {
    if !raw_path.is_file() || !is_image_file(raw_path) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if fs::symlink_metadata(raw_path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true)
    {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let canon = fs::canonicalize(raw_path).map_err(|_| "PATH_NOT_ALLOWED".to_string())?;
    let allowed = roots.iter().any(|r| {
        if !is_non_symlink_dir(r) {
            return false;
        }
        let Ok(root_canon) = fs::canonicalize(r) else {
            return false;
        };
        path_starts_with_ci(&canon, &root_canon) && stays_in_root_on_disk(raw_path, r)
    });
    if !allowed {
        return Err("PATH_NOT_ALLOWED".into());
    }
    fs::remove_file(&canon).map_err(|e| format!("DELETE_FAILED|{}|{e}", canon.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RomRef;

    fn emulated_game(id: &str, name: &str, platform: &str, code: &str) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": name,
            "platform": platform,
            "adapter": "emulated",
            "install_dir": "",
            "data_dir": "",
            "exe_path": "",
            "launch_args": [],
            "launch_env": {},
            "accent_color": "#FF6B4A",
            "playtime_seconds": 0,
            "settings_schema": [],
            "prepare_args": [],
            "manual": false,
            "hidden": false,
            "rom": RomRef {
                path: "game.nsp".into(),
                game_code: code.into(),
                ..Default::default()
            },
        }))
        .unwrap()
    }

    /// E-6, RW-06: a picture of ares's is of an SNES or an NES game, never of another
    /// console's whose name starts the same.
    #[test]
    fn an_engine_s_picture_is_of_its_own_consoles_games() {
        let ares = ScreenshotRoot { dir: PathBuf::new(), source: "ares".into(), platform: None, among: &["SNES", "NES"], game_id: None, game_name: None };
        let shot = "Metroid Dread 2026-12-18.png";
        let switch = emulated_game("sw-metroid", "Metroid Dread", "Switch", "010093801237C000");
        let found = match_game_for_shot(&ares, Path::new(shot), shot, std::slice::from_ref(&switch));
        assert_eq!(found, (None, None, None));
        let nes = emulated_game("nes-metroid", "Metroid", "NES", "");
        let found = match_game_for_shot(&ares, Path::new(shot), shot, &[switch, nes]);
        assert_eq!(found.0.as_deref(), Some("nes-metroid"));
        // N-14: of the games of a series, the one whose whole name it starts with
        let shot = "Mega Man 2 (USA) 2026-12-19.png";
        let (one, two) = (emulated_game("nes-mm", "Mega Man", "NES", ""), emulated_game("nes-mm2", "Mega Man 2", "NES", ""));
        for library in [[one.clone(), two.clone()], [two, one]] {
            assert_eq!(match_game_for_shot(&ares, Path::new(shot), shot, &library).0.as_deref(), Some("nes-mm2"));
        }
    }

    #[test]
    fn scans_matches_games_and_confines_deletes_to_screenshot_roots() {
        let root = std::env::temp_dir().join(format!("mango-album-{}", uuid::Uuid::new_v4()));
        let lichii_shots = root.join("lichii").join("user").join("screenshots");
        let dolphin_shots = root.join("dolphin").join("user").join("ScreenShots").join("RMGE01");
        let outside = root.join("outside.png");
        fs::create_dir_all(&lichii_shots).unwrap();
        fs::create_dir_all(&dolphin_shots).unwrap();

        let sw2_shot = lichii_shots.join("040074A01BF12000_2026-12-16_12-00-00.png");
        let wii_shot = dolphin_shots.join("RMGE01-1.png");
        fs::write(&sw2_shot, b"png-sw2").unwrap();
        fs::write(&wii_shot, b"png-wii").unwrap();
        fs::write(&outside, b"do-not-delete").unwrap();

        let lib = vec![
            emulated_game("sw2-dkb", "Donkey Kong Bananza", "Switch 2", "040074A01BF12000"),
            emulated_game("wii-rmge01", "Super Mario Galaxy", "Wii", "RMGE01"),
        ];
        let roots = vec![
            ScreenshotRoot {
                dir: lichii_shots.clone(),
                source: "Lichii".into(),
                platform: Some("Switch 2".into()),
                among: &[],
                game_id: None,
                game_name: None,
            },
            ScreenshotRoot {
                dir: root.join("dolphin").join("user").join("ScreenShots"),
                source: "Dolphin".into(),
                platform: None,
                among: &["GameCube", "Wii"],
                game_id: None,
                game_name: None,
            },
        ];

        let found = scan_roots(&roots, &lib);
        assert_eq!(found.len(), 2);
        let dkb = found.iter().find(|s| s.game_id.as_deref() == Some("sw2-dkb")).unwrap();
        assert_eq!(dkb.game_name.as_deref(), Some("Donkey Kong Bananza"));
        let smg = found.iter().find(|s| s.game_id.as_deref() == Some("wii-rmge01")).unwrap();
        assert_eq!(smg.game_name.as_deref(), Some("Super Mario Galaxy"));
        assert_eq!(smg.platform.as_deref(), Some("Wii"));

        let root_dirs: Vec<PathBuf> = roots.iter().map(|r| r.dir.clone()).collect();
        assert_eq!(
            delete_in_roots(&root_dirs, &outside).unwrap_err(),
            "PATH_NOT_ALLOWED"
        );
        assert!(outside.is_file());

        delete_in_roots(&root_dirs, &sw2_shot).unwrap();
        assert!(!sw2_shot.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
