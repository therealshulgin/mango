use crate::ini_editor;
use crate::models::{
    AdapterKind, ApplyGraphicsResult, GameEntry, GameGraphicsPreview, GlobalGraphicsConfig,
    SettingDef,
};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

mod ini;
mod non_ini;
#[cfg(test)]
mod tests;

pub use ini::compute_overrides_for_game;
use non_ini::{patch_json_file, patch_json_paths, patch_plain_kv_file};
pub use non_ini::{compute_non_ini_overrides, detect_non_ini_target, NonIniTarget};

fn is_active(val: &str) -> bool {
    let v = val.trim().to_lowercase();
    !v.is_empty() && v != "game"
}

fn resolve_pixel_dims(resolution: &str, aspect_ratio: &str) -> Option<&'static str> {
    match resolution {
        "720p" => Some("1280x720"),
        "1080p" => Some(match aspect_ratio {
            "16:10" => "1920x1200",
            "21:9" => "2560x1080",
            "32:9" => "3840x1080",
            _ => "1920x1080",
        }),
        "1440p" => Some(match aspect_ratio {
            "16:10" => "2560x1600",
            "21:9" => "3440x1440",
            "32:9" => "5120x1440",
            _ => "2560x1440",
        }),
        "2160p" => Some(match aspect_ratio {
            "21:9" => "5120x2160",
            _ => "3840x2160",
        }),
        "3440x1440" => Some("3440x1440"),
        "5120x1440" => Some("5120x1440"),
        _ => None,
    }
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
            if let Some(ch) = def.choices.iter().find(|ch| label_has_words(&ch.label, kw)) {
                for (k, v) in &ch.set {
                    out.insert(k.clone(), v.clone());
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

/// Applies active global graphics overrides to a single game's config file (INI, RT64 JSON,
/// SNES/Wii U/GameCube cfg/ini) when enabled. Returns `Ok(true)` if updated, `Ok(false)` if skipped.
pub fn apply_to_game(game: &GameEntry, cfg: &GlobalGraphicsConfig) -> Result<bool, String> {
    if !game.use_global_graphics || game.adapter == AdapterKind::Emulated {
        return Ok(false);
    }

    if let Some(ini_str) = &game.ini_path {
        let ini_path = Path::new(ini_str);
        if let Some(parent) = ini_path.parent() {
            if !parent.is_dir() {
                return Ok(false);
            }
        }
        let overrides = compute_overrides_for_game(game, cfg);
        if overrides.is_empty() {
            return Ok(false);
        }
        let map: HashMap<String, String> = overrides.into_iter().collect();
        ini_editor::write_ini_updates(ini_path, &map)?;
        return Ok(true);
    }

    let Some(target) = detect_non_ini_target(game) else {
        return Ok(false);
    };
    let overrides = compute_non_ini_overrides(&target, cfg);
    if overrides.is_empty() {
        return Ok(false);
    }
    match target {
        NonIniTarget::Rt64Json(path) | NonIniTarget::NookeryJson(path) => {
            patch_json_file(&path, &overrides)?;
        }
        NonIniTarget::SnesIni(path) => {
            let map: HashMap<String, String> = overrides.into_iter().collect();
            ini_editor::write_ini_updates(&path, &map)?;
        }
        NonIniTarget::DkcCfg(path) | NonIniTarget::WiiuIni(path) | NonIniTarget::PdIni(path) | NonIniTarget::DkrSettings(path) => {
            patch_plain_kv_file(&path, &overrides, '=', "=")?;
        }
        NonIniTarget::MeleeCfg(path) | NonIniTarget::Sm64Config(path) => {
            patch_plain_kv_file(&path, &overrides, ' ', " ")?;
        }
        NonIniTarget::ShipJson(path) => {
            patch_json_paths(&path, &overrides)?;
        }
        NonIniTarget::SettingsKv(path) => {
            patch_plain_kv_file(&path, &overrides, '=', " = ")?;
        }
        NonIniTarget::NxrtControls(path) | NonIniTarget::NesIni(path) => {
            let map: HashMap<String, String> = overrides.into_iter().collect();
            ini_editor::write_ini_updates(&path, &map)?;
        }
    }
    Ok(true)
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
                let overrides = if g.use_global_graphics && ini_exists {
                    compute_overrides_for_game(g, cfg).into_iter().collect()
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
            GameGraphicsPreview {
                game_id: g.id.clone(),
                game_name: g.name.clone(),
                platform: g.platform.clone(),
                has_ini: false,
                ini_exists: false,
                use_global_graphics: g.use_global_graphics,
                overrides: Vec::new(),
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
            Err(e) => errors.push(format!("{}: {}", game.name, e)),
        }
    }

    ApplyGraphicsResult {
        applied_games,
        skipped_games,
        errors,
    }
}
