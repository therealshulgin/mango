//! Portable Mango profile export & import (PC <-> Steam Deck).
//!
//! Exports preferences, Switch-style collections, custom global graphics presets, emulator
//! settings (minus local executable overrides), per-game favorites / completion status /
//! emulator overrides, and custom cover/icon artwork into a single `.zip` archive.
//! Never includes ROMs, dumps, saves, keys, firmware, API keys, or machine-specific paths.

use crate::config;
use crate::emulation::sanitize_emulator_overrides;
use crate::guards::{is_device_name, path_starts_with_ci, resolve_canonical_or_missing};
use crate::models::{
    AdapterKind, CustomGraphicsPreset, EmulatorSettingsConfig, GameCollection, GameEntry,
    GlobalGraphicsConfig, MangoConfig,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

mod export;
mod import;
pub use self::export::{export_profile_to_zip};
pub use self::import::{stage_profile_from_zip};
#[allow(unused_imports)]
use self::export::*;
#[allow(unused_imports)]
use self::import::*;

const PROFILE_SCHEMA_VERSION: u32 = 1;
/// The covers and the icons of a library of thousands of games.
const MAX_PROFILE_FILES: usize = 20_000;
const MAX_PROFILE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GiB
const MAX_PROFILE_JSON_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB
const MAX_COLLECTIONS: usize = 64;
const MAX_COLLECTION_GAME_IDS: usize = 5_000;
const MAX_CUSTOM_PRESETS: usize = 32;
const DEFAULT_COLLECTION_COLOR: &str = "#FF6B4A";
const KNOWN_CONSOLES: &[&str] = &[
    "Switch 2",
    "Switch",
    "Wii U",
    "Wii",
    "GameCube",
    "N64",
    "SNES",
    "NES",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PortablePreferences {
    theme: String,
    sounds_enabled: bool,
    controller_layout: String,
    controller_glyphs: String,
    minimize_on_launch: bool,
    view_mode: String,
    library_sort: String,
    language: String,
    show_unprepared: bool,
    direct_play: bool,
    recomp_consoles: Option<Vec<String>>,
    emulated_consoles: Vec<String>,
    mango_auto_update: bool,
    use_proton: bool,
    offline_mode: bool,
    global_graphics: GlobalGraphicsConfig,
    emulator_settings: EmulatorSettingsConfig,
    collections: Vec<GameCollection>,
    custom_graphics_presets: Vec<CustomGraphicsPreset>,
}

impl PortablePreferences {
    fn of(config: &MangoConfig) -> Self {
        Self {
            theme: config.theme.clone(),
            sounds_enabled: config.sounds_enabled,
            controller_layout: config.controller_layout.clone(),
            controller_glyphs: config.controller_glyphs.clone(),
            minimize_on_launch: config.minimize_on_launch,
            view_mode: config.view_mode.clone(),
            library_sort: config.library_sort.clone(),
            language: config.language.clone(),
            show_unprepared: config.show_unprepared,
            direct_play: config.direct_play,
            recomp_consoles: config.recomp_consoles.clone(),
            emulated_consoles: config.emulated_consoles.clone(),
            mango_auto_update: config.mango_auto_update,
            use_proton: config.use_proton,
            offline_mode: config.offline_mode,
            global_graphics: config.global_graphics.clone(),
            emulator_settings: sanitize_emulator_settings(&config.emulator_settings),
            collections: config.collections.clone(),
            custom_graphics_presets: config.custom_graphics_presets.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PortableGameMeta {
    #[serde(default)]
    favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completion_status: Option<String>,
    #[serde(default = "default_true")]
    use_global_graphics: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    emulator_overrides: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon_file: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PortableProfile {
    schema_version: u32,
    exported_at: String,
    mango_version: String,
    preferences: PortablePreferences,
    #[serde(default)]
    games: BTreeMap<String, PortableGameMeta>,
    /// The repository of each recomp's project, by its id on the device that made the profile
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    repos: BTreeMap<String, String>,
}

/// Each repository once, with the id of the one game that has it: a project there twice tells no game.
fn by_repo<'a>(games: impl Iterator<Item = (&'a str, &'a str)>) -> HashMap<String, Option<&'a str>> {
    let mut found: HashMap<String, Option<&str>> = HashMap::new();
    for (id, repo) in games {
        let key = crate::updater::repo_key(repo);
        if !key.is_empty() {
            found.entry(key).and_modify(|one| *one = None).or_insert(Some(id));
        }
    }
    found
}

/// The profile's games, and its groups, under this device's ids. A recomp's id comes from the folder
/// it was found in, another one on a Steam Deck than on a PC: it is found by its project's repository.
fn under_local_ids(profile: &mut PortableProfile, local: &[(String, Option<String>)]) {
    let local_ids: HashSet<&str> = local.iter().map(|(id, _)| id.as_str()).collect();
    let here = by_repo(local.iter().filter_map(|(id, repo)| Some((id.as_str(), repo.as_deref()?))));
    let there = by_repo(profile.repos.iter().map(|(id, repo)| (id.as_str(), repo.as_str())));
    let renamed: HashMap<String, String> = there
        .iter()
        .filter_map(|(key, there)| Some(((*there)?, (*here.get(key)?)?)))
        // A game known here by the same id keeps it
        .filter(|(there, here)| there != here && !local_ids.contains(there))
        .map(|(there, here)| (there.to_string(), here.to_string()))
        .collect();
    if renamed.is_empty() {
        return;
    }
    let games = std::mem::take(&mut profile.games);
    let (moved, kept): (Vec<_>, Vec<_>) = games.into_iter().partition(|(id, _)| renamed.contains_key(id));
    profile.games.extend(kept);
    for (id, meta) in moved {
        profile.games.entry(renamed[&id].clone()).or_insert(meta);
    }
    for group in &mut profile.preferences.collections {
        for id in &mut group.game_ids {
            if let Some(here) = renamed.get(id) {
                *id = here.clone();
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileExportResult {
    pub path: String,
    pub collections_count: usize,
    pub presets_count: usize,
    pub games_count: usize,
    pub artworks_count: usize,
    /// The pictures there was no room for.
    pub artworks_left: usize,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileImportResult {
    pub config: MangoConfig,
    pub library: Vec<GameEntry>,
    pub collections_count: usize,
    pub presets_count: usize,
    pub matched_games: usize,
    pub artworks_count: usize,
    /// Nothing of the profile had to be left out, unreadable.
    pub whole: bool,
}

fn is_safe_asset_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 160
        || trimmed != name
        || trimmed.starts_with('.')
        || trimmed.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || is_device_name(trimmed)
    {
        return false;
    }
    let mut comps = Path::new(trimmed).components();
    let single = matches!((comps.next(), comps.next()), (Some(Component::Normal(_)), None));
    if !single {
        return false;
    }
    Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "ico" | "bmp"
            )
        })
}

fn sanitize_emulator_settings(src: &EmulatorSettingsConfig) -> EmulatorSettingsConfig {
    let mut clean = src.clone();
    keep_machine_settings(&mut clean, &EmulatorSettingsConfig::default());
    clean
}

/// Settings that belong to the machine never travel in portable profiles: an emulator of the
/// player's own, and DLSS 5, whose files the player brought to that PC. Arrived on another one
/// without them, every game of the emulator stopped on "DLSS 5 pack incomplete".
fn keep_machine_settings(next: &mut EmulatorSettingsConfig, machine: &EmulatorSettingsConfig) {
    next.lichii.custom_exe = machine.lichii.custom_exe.clone();
    next.eden.custom_exe = machine.eden.custom_exe.clone();
    next.lichii.dlss5 = machine.lichii.dlss5;
    next.eden.dlss5 = machine.eden.dlss5;
    next.cemu.dlss5 = machine.cemu.dlss5;
    next.dolphin.dlss5 = machine.dolphin.dlss5;
    next.gopher64.dlss5 = machine.gopher64.dlss5;
}

/// A game's own emulator settings as a profile carries them: DLSS 5 stays with the machine.
fn portable_overrides(raw: Option<serde_json::Value>) -> Option<serde_json::Value> {
    let mut clean = sanitize_emulator_overrides(raw)?;
    let fields = clean.as_object_mut()?;
    fields.retain(|key, _| !key.eq_ignore_ascii_case("dlss5"));
    (!fields.is_empty()).then_some(clean)
}

fn managed_asset_filename(raw: Option<&str>, root: &Path) -> Option<(String, PathBuf)> {
    let p = Path::new(raw?.trim());
    if !p.is_file() {
        return None;
    }
    let canon_root = fs::canonicalize(root).ok()?;
    let canon_file = fs::canonicalize(p).ok()?;
    if !crate::guards::path_starts_with_ci(&canon_file, &canon_root) {
        return None;
    }
    let fname = canon_file.file_name()?.to_str()?.to_string();
    if !is_safe_asset_filename(&fname) {
        return None;
    }
    Some((fname, canon_file))
}

fn normalize_status(raw: Option<String>) -> Option<String> {
    let s = raw?.trim().to_ascii_lowercase();
    match s.as_str() {
        "backlog" | "playing" | "completed" | "mastered" => Some(s),
        _ => None,
    }
}

fn is_valid_hex_color(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|b| b.is_ascii_hexdigit())
}

fn is_safe_identifier(id: &str, max_len: usize) -> bool {
    !id.is_empty()
        && id.len() <= max_len
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn sanitize_consoles(list: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for c in list {
        if let Some(&known) = KNOWN_CONSOLES.iter().find(|&&k| k == c.as_str()) {
            if seen.insert(known) {
                out.push(known.to_string());
            }
        }
    }
    out
}

fn sanitize_collections(raw: &[GameCollection]) -> Vec<GameCollection> {
    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for col in raw {
        if out.len() >= MAX_COLLECTIONS {
            break;
        }
        let id = col.id.trim();
        if !is_safe_identifier(id, 48) || !seen_ids.insert(id.to_string()) {
            continue;
        }
        let name: String = col.name.trim().chars().take(40).collect();
        if name.is_empty() {
            continue;
        }
        let color = if is_valid_hex_color(col.color.trim()) {
            col.color.trim().to_string()
        } else {
            DEFAULT_COLLECTION_COLOR.to_string()
        };
        let mut seen_games = HashSet::new();
        let mut game_ids = Vec::new();
        for gid in &col.game_ids {
            if game_ids.len() >= MAX_COLLECTION_GAME_IDS {
                break;
            }
            if crate::artwork::is_safe_game_id(gid) && seen_games.insert(gid.clone()) {
                game_ids.push(gid.clone());
            }
        }
        out.push(GameCollection {
            id: id.to_string(),
            name,
            color,
            game_ids,
        });
    }
    out
}

/// The profile's items, then those of this device the profile does not have (by id), up to `max`.
fn merged_by_id<T: Clone>(from_profile: Vec<T>, here: &[T], id: fn(&T) -> &str, max: usize) -> Vec<T> {
    let mut merged = from_profile;
    for item in here {
        if merged.len() >= max {
            break;
        }
        if !merged.iter().any(|known| id(known) == id(item)) {
            merged.push(item.clone());
        }
    }
    merged
}

fn sanitize_custom_presets(raw: &[CustomGraphicsPreset]) -> Vec<CustomGraphicsPreset> {
    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for preset in raw {
        if out.len() >= MAX_CUSTOM_PRESETS {
            break;
        }
        let id = preset.id.trim();
        if !is_safe_identifier(id, 64) || !seen_ids.insert(id.to_string()) {
            continue;
        }
        let name: String = preset.name.trim().chars().take(40).collect();
        if name.is_empty() {
            continue;
        }
        out.push(CustomGraphicsPreset {
            id: id.to_string(),
            name,
            graphics: preset.graphics.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests;
