use crate::models::{
    AdapterKind, ApplyGraphicsResult, GameEntry, GameGraphicsPreview, GlobalGraphicsConfig,
    GraphicsFailure, SettingChoice, SettingDef,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod before;
mod files;
mod ini;
mod non_ini;
#[cfg(test)]
mod tests;

use files::Form;
pub use ini::compute_overrides_for_game;
pub use non_ini::{compute_non_ini_overrides, detect_non_ini_target};

/// Between another file than the game's main one and the setting it holds (REC-11).
const IN_FILE: char = '|';

fn is_active(val: &str) -> bool {
    let v = val.trim().to_lowercase();
    !v.is_empty() && v != "game"
}

/// The picture's size for a game that names one. Its height, or the shape alone, at the height the console draws
/// at: `fit` by itself puts the same picture between black bars. A shape the size does not say is left out.
fn resolve_pixel_dims(resolution: &str, aspect_ratio: &str) -> Option<&'static str> {
    let shaped = matches!(aspect_ratio, "16:9" | "16:10" | "21:9" | "32:9");
    Some(match (resolution, aspect_ratio) {
        ("720p", "16:10") => "1280x800",
        ("720p", "21:9") => "1720x720",
        ("720p", "32:9") => "2560x720",
        ("720p", _) => "1280x720",
        ("1440p", "16:10") => "2560x1600",
        ("1440p", "21:9") => "3440x1440",
        ("1440p", "32:9") => "5120x1440",
        ("1440p", _) => "2560x1440",
        ("2160p", "16:10") => "3840x2400",
        ("2160p", "21:9") => "5120x2160",
        ("2160p", "32:9") => "7680x2160",
        ("2160p", _) => "3840x2160",
        ("3440x1440", _) => "3440x1440",
        ("5120x1440", _) => "5120x1440",
        (size, shape) if size == "1080p" || (shaped && !is_active(size)) => match shape {
            "16:10" => "1920x1200",
            "21:9" => "2560x1080",
            "32:9" => "3840x1080",
            _ => "1920x1080",
        },
        _ => return None,
    })
}

fn word_tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|t| t.trim_matches('.').to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Whole-word (token sequence) match, ignoring hits negated by a preceding "non"/"no"/"not".
fn label_has_words(label: &str, keyword: &str) -> bool {
    let hay = word_tokens(label);
    let needle = word_tokens(keyword);
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    (0..=hay.len() - needle.len()).any(|i| {
        hay[i..i + needle.len()] == needle[..]
            && !(i > 0 && matches!(hay[i - 1].as_str(), "non" | "no" | "not"))
    })
}

/// Applies the first schema choice matching the keywords. Returns whether a choice was applied.
fn match_schema_choice(
    schema: &[SettingDef],
    id_keywords: &[&str],
    choice_keywords: &[&str],
    out: &mut BTreeMap<String, String>,
) -> bool {
    for def in schema {
        let probe = format!("{} {}", def.id, def.label).to_lowercase();
        if !id_keywords.iter().any(|kw| probe.contains(kw)) {
            continue;
        }
        // Keyword order expresses preference, so test each keyword against every choice first
        for kw in choice_keywords {
            let of_a_file = |ch: &&SettingChoice| !ch.set.is_empty() && label_has_words(&ch.label, kw);
            if let Some(ch) = def.choices.iter().find(of_a_file) {
                for (k, v) in &ch.set {
                    let name = def.file.as_ref().map_or_else(|| k.clone(), |file| format!("{file}{IN_FILE}{k}"));
                    out.insert(name, v.clone());
                }
                return true;
            }
        }
    }
    false
}

/// Computes preview overrides for an emulated game from Mango's `GlobalGraphicsConfig`.
fn compute_emulated_preview(platform: &str, cfg: &GlobalGraphicsConfig) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if is_active(&cfg.display_mode) {
        out.insert("display_mode".into(), cfg.display_mode.clone());
    }
    if is_active(&cfg.vsync) {
        out.insert("vsync".into(), cfg.vsync.clone());
    }
    // ares takes neither for the SNES nor for the NES
    if is_active(&cfg.resolution) && !matches!(platform, "SNES" | "NES") {
        out.insert("resolution".into(), cfg.resolution.clone());
    }
    if is_active(&cfg.aspect_ratio) && !matches!(platform, "SNES" | "NES") {
        out.insert("aspect_ratio".into(), cfg.aspect_ratio.clone());
    }
    if is_active(&cfg.aniso) && matches!(platform, "Switch 2" | "Switch" | "GameCube" | "Wii") {
        out.insert("anisotropy".into(), format!("{}x", cfg.aniso));
    }
    if is_active(&cfg.game_language)
        && matches!(platform, "Switch 2" | "Switch" | "Wii U" | "Wii" | "GameCube")
    {
        out.insert("language".into(), cfg.game_language.clone());
    }
    if is_active(&cfg.audio_channels) && matches!(platform, "Switch 2" | "Switch" | "Wii U") {
        out.insert("audio_channels".into(), cfg.audio_channels.clone());
    }
    if is_active(&cfg.perf_overlay) && matches!(platform, "Switch 2" | "Wii U" | "Wii" | "GameCube") {
        out.insert("perf_overlay".into(), cfg.perf_overlay.clone());
    }
    if platform == "Switch 2" {
        if is_active(&cfg.upscaler) {
            out.insert("upscaler".into(), cfg.upscaler.clone());
        }
        if is_active(&cfg.upscaler_quality) {
            out.insert("dlss_quality".into(), cfg.upscaler_quality.clone());
        }
        if is_active(&cfg.dlss_preset) {
            out.insert("dlss_preset".into(), cfg.dlss_preset.clone());
        }
        if is_active(&cfg.frame_gen) {
            out.insert("frame_gen".into(), cfg.frame_gen.clone());
        }
        if is_active(&cfg.hdr) {
            out.insert("hdr".into(), cfg.hdr.clone());
        }
        if is_active(&cfg.fps_limit) {
            out.insert("fps_limit".into(), cfg.fps_limit.clone());
        }
    }
    out
}

/// The settings files of a game, each with what the player wants of it: nothing when the game follows its own
/// settings, and what Mango had set there goes.
fn files_of(game: &GameEntry, cfg: &GlobalGraphicsConfig) -> Vec<(PathBuf, Form, BTreeMap<String, String>)> {
    let follows = game.use_global_graphics;
    let Some(own) = game.ini_path.as_ref().map(PathBuf::from) else {
        let Some(target) = detect_non_ini_target(game) else {
            return Vec::new();
        };
        let wanted = if follows { compute_non_ini_overrides(&target, cfg) } else { BTreeMap::new() };
        let (path, form) = target.file();
        return vec![(path.to_path_buf(), form, wanted)];
    };
    let others = game.settings_schema.iter().filter_map(|def| def.file.as_ref()).map(PathBuf::from);
    let mut files: BTreeMap<PathBuf, BTreeMap<String, String>> = std::iter::once(own.clone()).chain(others).map(|path| (path, BTreeMap::new())).collect();
    let wanted = if follows { compute_overrides_for_game(game, cfg) } else { BTreeMap::new() };
    for (name, value) in wanted {
        let (file, name) = match name.rsplit_once(IN_FILE) {
            Some((file, name)) => (PathBuf::from(file), name.to_string()),
            None => (own.clone(), name),
        };
        files.entry(file).or_default().insert(name, value);
    }
    let there = |path: &PathBuf| path.parent().is_some_and(Path::is_dir);
    files.into_iter().filter(|(path, _)| there(path)).map(|(path, wanted)| (path, Form::Ini(" = "), wanted)).collect()
}

/// Gives a game's settings files what the player wants in every game, or puts back what they had before.
/// `Ok(true)` when there was something to see to, `Ok(false)` for a game Mango sets nothing in.
pub fn apply_to_game(game: &GameEntry, cfg: &GlobalGraphicsConfig) -> Result<bool, String> {
    if game.adapter == AdapterKind::Emulated {
        return Ok(false);
    }
    let mut seen = false;
    for (path, form, wanted) in files_of(game, cfg) {
        seen |= before::settle(&path, form, &wanted)?;
    }
    Ok(seen)
}

/// Whether `game` fills the screen, when the player wants it so or not for every game: `None` when it follows
/// its own settings.
pub fn full_screen_for(game: &GameEntry, cfg: &GlobalGraphicsConfig) -> Option<bool> {
    (game.use_global_graphics && is_active(&cfg.display_mode)).then(|| cfg.display_mode != "windowed")
}

pub fn preview_for_library(
    games: &[GameEntry],
    cfg: &GlobalGraphicsConfig,
) -> Vec<GameGraphicsPreview> {
    games
        .iter()
        .filter(|g| !g.hidden && !g.offline)
        .map(|g| {
            if g.adapter == AdapterKind::Emulated {
                let overrides = if g.use_global_graphics {
                    compute_emulated_preview(&g.platform, cfg).into_iter().collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists: true,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            if g.ini_path.is_some() {
                let ini_exists = g
                    .ini_path
                    .as_deref()
                    .map(|p| {
                        let path = Path::new(p);
                        path.is_file() || path.parent().map(|d| d.is_dir()).unwrap_or(false)
                    })
                    .unwrap_or(false);
                // Another file than its own, by its name alone
                let shown = |(name, value): (String, String)| match name.rsplit_once(IN_FILE) {
                    Some((file, name)) => (format!("{}: {name}", Path::new(file).file_name().unwrap_or_default().to_string_lossy()), value),
                    None => (name, value),
                };
                let overrides = if g.use_global_graphics && ini_exists {
                    compute_overrides_for_game(g, cfg).into_iter().map(shown).collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            if let Some(target) = detect_non_ini_target(g) {
                let overrides = if g.use_global_graphics {
                    compute_non_ini_overrides(&target, cfg).into_iter().collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists: true,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            // Started on its disc, it is told as it starts (REC-04)
            let told = g.repo.as_deref().and_then(crate::catalog::find_by_repo).is_some_and(|item| item.disc.is_some());
            let overrides = full_screen_for(g, cfg).filter(|_| told).map(|full| ("fullscreen".to_string(), if full { "1" } else { "0" }.to_string()));
            GameGraphicsPreview {
                game_id: g.id.clone(),
                game_name: g.name.clone(),
                platform: g.platform.clone(),
                has_ini: told,
                ini_exists: told,
                use_global_graphics: g.use_global_graphics,
                overrides: overrides.into_iter().collect(),
            }
        })
        .collect()
}

pub fn apply_to_library(games: &[GameEntry], cfg: &GlobalGraphicsConfig) -> ApplyGraphicsResult {
    let mut applied_games = 0usize;
    let mut skipped_games = 0usize;
    let mut errors = Vec::new();

    for game in games.iter().filter(|g| !g.hidden && !g.offline) {
        match apply_to_game(game, cfg) {
            Ok(true) => applied_games += 1,
            Ok(false) => skipped_games += 1,
            Err(error) => errors.push(GraphicsFailure { name: game.name.clone(), error }),
        }
    }

    ApplyGraphicsResult {
        applied_games,
        skipped_games,
        errors,
    }
}
