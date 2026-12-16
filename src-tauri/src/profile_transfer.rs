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
    CustomGraphicsPreset, EmulatorSettingsConfig, GameCollection, GameEntry, GlobalGraphicsConfig,
    MangoConfig,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const PROFILE_SCHEMA_VERSION: u32 = 1;
const MAX_PROFILE_FILES: usize = 1_000;
const MAX_PROFILE_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileExportResult {
    pub path: String,
    pub collections_count: usize,
    pub presets_count: usize,
    pub games_count: usize,
    pub artworks_count: usize,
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
    // Machine-specific executable paths never travel in portable profiles.
    clean.lichii.custom_exe = None;
    clean.eden.custom_exe = None;
    clean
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

fn validate_export_dest(dest_path: &Path, disallowed_root: Option<&Path>) -> Result<(), String> {
    let is_zip = dest_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if fs::symlink_metadata(dest_path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if let Some(root) = disallowed_root {
        if let (Some(canon_dest), Some(canon_root)) = (
            resolve_canonical_or_missing(dest_path),
            resolve_canonical_or_missing(root),
        ) {
            if path_starts_with_ci(&canon_dest, &canon_root) {
                return Err("PATH_NOT_ALLOWED".into());
            }
        }
    }
    Ok(())
}

pub fn export_profile_to_zip(
    config: &MangoConfig,
    library: &[GameEntry],
    dest_path: &Path,
) -> Result<ProfileExportResult, String> {
    validate_export_dest(dest_path, Some(&config::app_data_dir()))?;
    export_profile_in(
        config,
        library,
        &config::artwork_dir(),
        &config::icons_dir(),
        dest_path,
    )
}

fn export_profile_in(
    config: &MangoConfig,
    library: &[GameEntry],
    artwork_root: &Path,
    icons_root: &Path,
    dest_path: &Path,
) -> Result<ProfileExportResult, String> {
    validate_export_dest(dest_path, None)?;
    let mut games_meta: BTreeMap<String, PortableGameMeta> = BTreeMap::new();
    let mut artwork_files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut icon_files: BTreeMap<String, PathBuf> = BTreeMap::new();

    for g in library {
        let cover = managed_asset_filename(g.cover_path.as_deref(), artwork_root);
        let icon = managed_asset_filename(g.icon_path.as_deref(), icons_root);
        let clean_overrides = sanitize_emulator_overrides(g.emulator_overrides.clone());
        let has_custom = g.favorite
            || g.completion_status.is_some()
            || !g.use_global_graphics
            || clean_overrides.is_some()
            || cover.is_some()
            || icon.is_some();
        if !has_custom {
            continue;
        }
        let cover_file = cover.map(|(fname, p)| {
            artwork_files.insert(fname.clone(), p);
            fname
        });
        let icon_file = icon.map(|(fname, p)| {
            icon_files.insert(fname.clone(), p);
            fname
        });
        games_meta.insert(
            g.id.clone(),
            PortableGameMeta {
                favorite: g.favorite,
                completion_status: normalize_status(g.completion_status.clone()),
                use_global_graphics: g.use_global_graphics,
                emulator_overrides: clean_overrides,
                cover_file,
                icon_file,
            },
        );
    }

    let profile = PortableProfile {
        schema_version: PROFILE_SCHEMA_VERSION,
        exported_at: Utc::now().to_rfc3339(),
        mango_version: crate::version().to_string(),
        preferences: PortablePreferences {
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
        },
        games: games_meta,
    };

    let parent = dest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("PATH_INVALID|{}", dest_path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;

    let tmp_path = parent.join(format!(".mango-profile-{}.tmp", uuid::Uuid::new_v4()));
    let write_res = (|| -> Result<usize, String> {
        let file = File::create(&tmp_path)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
        let mut zip = ZipWriter::new(file);
        let json_opts =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let asset_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);

        let json_bytes = serde_json::to_vec_pretty(&profile).map_err(|e| e.to_string())?;
        zip.start_file("profile.json", json_opts)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
        zip.write_all(&json_bytes)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;

        let mut total_bytes = json_bytes.len() as u64;
        let mut artworks_written = 0usize;

        for (prefix, map) in [("artwork", &artwork_files), ("icons", &icon_files)] {
            for (fname, src) in map {
                if artworks_written >= 512 {
                    break;
                }
                let Ok(bytes) = fs::read(src) else {
                    continue;
                };
                if total_bytes.saturating_add(bytes.len() as u64) > MAX_PROFILE_BYTES {
                    break;
                }
                total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                zip.start_file(format!("{prefix}/{fname}"), asset_opts)
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
                zip.write_all(&bytes)
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
                artworks_written += 1;
            }
        }

        zip.finish()
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
        Ok(artworks_written)
    })();

    let artworks_count = match write_res {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
    };

    if dest_path.exists() {
        let _ = fs::remove_file(dest_path);
    }
    fs::rename(&tmp_path, dest_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display())
    })?;
    let size_bytes = fs::metadata(dest_path).map(|m| m.len()).unwrap_or(0);

    Ok(ProfileExportResult {
        path: dest_path.to_string_lossy().into_owned(),
        collections_count: profile.preferences.collections.len(),
        presets_count: profile.preferences.custom_graphics_presets.len(),
        games_count: profile.games.len(),
        artworks_count,
        size_bytes,
    })
}

/// Validated portable profile archive staged on disk outside the live artwork/icons directories,
/// ready to be merged atomically under `state.config` / `state.library` locks.
pub struct StagedProfile {
    profile: PortableProfile,
    stage_dir: PathBuf,
    artwork_root: PathBuf,
    icons_root: PathBuf,
    staged_artworks: BTreeMap<String, PathBuf>,
    staged_icons: BTreeMap<String, PathBuf>,
}

impl Drop for StagedProfile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage_dir);
    }
}

pub fn stage_profile_from_zip(
    src_path: &Path,
    local_game_ids: &HashSet<String>,
) -> Result<StagedProfile, String> {
    stage_profile_in(
        src_path,
        local_game_ids,
        &config::artwork_dir(),
        &config::icons_dir(),
    )
}

fn stage_profile_in(
    src_path: &Path,
    local_game_ids: &HashSet<String>,
    artwork_root: &Path,
    icons_root: &Path,
) -> Result<StagedProfile, String> {
    let mut file = File::open(src_path).map_err(|_| "PROFILE_INVALID".to_string())?;
    let declared = crate::updater::declared_zip_entries(&mut file)?;
    if declared > MAX_PROFILE_FILES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_PROFILE_FILES));
    }
    let mut archive = ZipArchive::new(file).map_err(|e| format!("ZIP_UNREADABLE|{e}"))?;
    if archive.len() > MAX_PROFILE_FILES {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_PROFILE_FILES));
    }

    // 1. Parse and validate `profile.json` before extracting any assets
    let profile: PortableProfile = {
        let entry = archive
            .by_name("profile.json")
            .map_err(|_| "PROFILE_INVALID".to_string())?;
        if entry.size() > MAX_PROFILE_JSON_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        let mut buf = Vec::new();
        entry
            .take(MAX_PROFILE_JSON_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|_| "PROFILE_INVALID".to_string())?;
        if buf.len() as u64 > MAX_PROFILE_JSON_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        serde_json::from_slice(&buf).map_err(|_| "PROFILE_INVALID".to_string())?
    };

    if profile.schema_version == 0 || profile.schema_version > PROFILE_SCHEMA_VERSION {
        return Err("PROFILE_INVALID".into());
    }

    // Only extract artwork/icon files explicitly referenced by a game that exists locally
    let mut needed_artworks: HashSet<String> = HashSet::new();
    let mut needed_icons: HashSet<String> = HashSet::new();
    for (gid, meta) in &profile.games {
        if !local_game_ids.contains(gid) {
            continue;
        }
        if let Some(fname) = meta.cover_file.as_deref().filter(|n| is_safe_asset_filename(n)) {
            needed_artworks.insert(fname.to_string());
        }
        if let Some(fname) = meta.icon_file.as_deref().filter(|n| is_safe_asset_filename(n)) {
            needed_icons.insert(fname.to_string());
        }
    }

    // 2. Stage validated images inside an isolated temporary directory; cleaned up automatically on error
    fs::create_dir_all(artwork_root)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", artwork_root.display()))?;
    fs::create_dir_all(icons_root)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", icons_root.display()))?;
    let stage_dir = artwork_root.join(format!(".mango-profile-stage-{}", uuid::Uuid::new_v4()));
    let stage_art = stage_dir.join("artwork");
    let stage_ico = stage_dir.join("icons");
    fs::create_dir_all(&stage_art)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", stage_art.display()))?;
    fs::create_dir_all(&stage_ico)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", stage_ico.display()))?;

    let mut staged = StagedProfile {
        profile,
        stage_dir,
        artwork_root: artwork_root.to_path_buf(),
        icons_root: icons_root.to_path_buf(),
        staged_artworks: BTreeMap::new(),
        staged_icons: BTreeMap::new(),
    };

    let mut total_written = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| "PROFILE_INVALID".to_string())?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            return Err("PROFILE_INVALID".into());
        };
        let mut comps = rel.components();
        let (Some(Component::Normal(dir)), Some(Component::Normal(fname)), None) =
            (comps.next(), comps.next(), comps.next())
        else {
            continue;
        };
        let dir_str = dir.to_string_lossy();
        let fname_str = fname.to_string_lossy().to_string();
        if !is_safe_asset_filename(&fname_str) {
            continue;
        }
        let is_art = match dir_str.as_ref() {
            "artwork" if needed_artworks.contains(&fname_str) => true,
            "icons" if needed_icons.contains(&fname_str) => false,
            _ => continue,
        };
        let max_for_entry = crate::artwork::MAX_IMAGE_BYTES.min(MAX_PROFILE_BYTES.saturating_sub(total_written));
        let mut buf = Vec::new();
        let n = entry
            .take(max_for_entry.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|_| "PROFILE_INVALID".to_string())? as u64;
        if n > crate::artwork::MAX_IMAGE_BYTES {
            return Err("IMAGE_FILE_TOO_LARGE".into());
        }
        total_written = total_written.saturating_add(n);
        if total_written > MAX_PROFILE_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        let ext = Path::new(&fname_str)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        crate::artwork::validate_image_bytes(&buf, ext)?;
        let target = if is_art {
            stage_art.join(&fname_str)
        } else {
            stage_ico.join(&fname_str)
        };
        config::write_atomic(&target, &buf)?;
        if is_art {
            staged.staged_artworks.insert(fname_str, target);
        } else {
            staged.staged_icons.insert(fname_str, target);
        }
    }

    Ok(staged)
}

impl StagedProfile {
    /// Merges validated portable preferences onto `current_config`, preserving local paths, keys,
    /// and an already-active local `offline_mode`.
    pub fn merge_config(&self, current_config: &MangoConfig) -> MangoConfig {
        let mut next_cfg = current_config.clone();
        let p = &self.profile.preferences;
        next_cfg.theme = if p.theme == "light" { "light".into() } else { "dark".into() };
        next_cfg.sounds_enabled = p.sounds_enabled;
        next_cfg.controller_layout = match p.controller_layout.as_str() {
            "auto" | "nintendo" | "xbox" => p.controller_layout.clone(),
            _ => "auto".into(),
        };
        next_cfg.controller_glyphs = match p.controller_glyphs.as_str() {
            "auto" | "nintendo" | "xbox" | "playstation" => p.controller_glyphs.clone(),
            _ => "auto".into(),
        };
        next_cfg.minimize_on_launch = p.minimize_on_launch;
        next_cfg.view_mode = if p.view_mode == "grid" { "grid".into() } else { "carousel".into() };
        next_cfg.library_sort = match p.library_sort.as_str() {
            "default" | "recent" | "playtime" | "title" => p.library_sort.clone(),
            _ => "default".into(),
        };
        next_cfg.language = if p.language == "en" { "en".into() } else { "fr".into() };
        next_cfg.show_unprepared = p.show_unprepared;
        next_cfg.direct_play = p.direct_play;
        if let Some(recomps) = &p.recomp_consoles {
            next_cfg.recomp_consoles = Some(sanitize_consoles(recomps));
        }
        next_cfg.emulated_consoles = sanitize_consoles(&p.emulated_consoles);
        // Never allow an imported profile to disable an active local offline_mode.
        next_cfg.offline_mode = current_config.offline_mode || p.offline_mode;
        next_cfg.mango_auto_update = if current_config.offline_mode {
            current_config.mango_auto_update
        } else {
            p.mango_auto_update
        };
        next_cfg.use_proton = p.use_proton;
        next_cfg.global_graphics = p.global_graphics.clone();
        next_cfg.collections = sanitize_collections(&p.collections);
        next_cfg.custom_graphics_presets = sanitize_custom_presets(&p.custom_graphics_presets);

        let keep_lichii_exe = current_config.emulator_settings.lichii.custom_exe.clone();
        let keep_eden_exe = current_config.emulator_settings.eden.custom_exe.clone();
        next_cfg.emulator_settings = sanitize_emulator_settings(&p.emulator_settings);
        next_cfg.emulator_settings.lichii.custom_exe = keep_lichii_exe;
        next_cfg.emulator_settings.eden.custom_exe = keep_eden_exe;
        next_cfg
    }

    /// Commits staged artworks to the live artwork/icons directories and applies per-game metadata
    /// onto `current_library`, returning `(next_library, matched_games, artworks_count)`.
    pub fn commit_library(
        &self,
        current_library: &[GameEntry],
    ) -> Result<(Vec<GameEntry>, usize, usize), String> {
        let mut restored_artworks = BTreeMap::<String, PathBuf>::new();
        let mut restored_icons = BTreeMap::<String, PathBuf>::new();

        for (fname, staged_path) in &self.staged_artworks {
            let dest = self.artwork_root.join(fname);
            let bytes = fs::read(staged_path)
                .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest.display()))?;
            config::write_atomic(&dest, &bytes)?;
            restored_artworks.insert(fname.clone(), dest);
        }
        for (fname, staged_path) in &self.staged_icons {
            let dest = self.icons_root.join(fname);
            let bytes = fs::read(staged_path)
                .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest.display()))?;
            config::write_atomic(&dest, &bytes)?;
            restored_icons.insert(fname.clone(), dest);
        }

        let mut next_lib = current_library.to_vec();
        let mut matched_games = 0usize;
        for g in &mut next_lib {
            let Some(meta) = self.profile.games.get(&g.id) else {
                continue;
            };
            matched_games += 1;
            g.favorite = meta.favorite;
            g.completion_status = normalize_status(meta.completion_status.clone());
            g.use_global_graphics = meta.use_global_graphics;
            let clean_overrides = sanitize_emulator_overrides(meta.emulator_overrides.clone());
            if clean_overrides.is_some() {
                g.emulator_overrides = clean_overrides;
            }
            if let Some(fname) = &meta.cover_file {
                if let Some(path) = restored_artworks.get(fname) {
                    g.cover_path = Some(path.to_string_lossy().into_owned());
                }
            }
            if let Some(fname) = &meta.icon_file {
                if let Some(path) = restored_icons.get(fname) {
                    g.icon_path = Some(path.to_string_lossy().into_owned());
                }
            }
        }
        Ok((
            next_lib,
            matched_games,
            restored_artworks.len() + restored_icons.len(),
        ))
    }
}

#[cfg(test)]
fn import_profile_in(
    current_config: &MangoConfig,
    current_library: &[GameEntry],
    artwork_root: &Path,
    icons_root: &Path,
    src_path: &Path,
) -> Result<ProfileImportResult, String> {
    let local_ids: HashSet<String> = current_library.iter().map(|g| g.id.clone()).collect();
    let staged = stage_profile_in(src_path, &local_ids, artwork_root, icons_root)?;
    let next_cfg = staged.merge_config(current_config);
    let (next_lib, matched_games, artworks_count) = staged.commit_library(current_library)?;
    Ok(ProfileImportResult {
        collections_count: next_cfg.collections.len(),
        presets_count: next_cfg.custom_graphics_presets.len(),
        matched_games,
        artworks_count,
        config: next_cfg,
        library: next_lib,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_game(id: &str, cover: Option<PathBuf>) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": "Donkey Kong Bananza",
            "platform": "Switch 2",
            "adapter": "emulated",
            "install_dir": "D:\\Games\\DKB",
            "data_dir": "D:\\Games\\DKB",
            "exe_path": "D:\\Engines\\lichii.exe",
            "launch_args": [],
            "launch_env": {},
            "cover_path": cover,
            "accent_color": "#FF6B4A",
            "playtime_seconds": 3600,
            "settings_schema": [],
            "prepare_args": [],
            "manual": false,
            "hidden": false,
            "favorite": true,
            "completion_status": "completed",
            "use_global_graphics": false,
        }))
        .unwrap()
    }

    #[test]
    fn profile_roundtrip_preserves_portable_state_and_strips_local_paths() {
        let root = std::env::temp_dir().join(format!("mango-profile-{}", uuid::Uuid::new_v4()));
        let src_art = root.join("src-art");
        let src_icons = root.join("src-icons");
        let dst_art = root.join("dst-art");
        let dst_icons = root.join("dst-icons");
        fs::create_dir_all(&src_art).unwrap();
        fs::create_dir_all(&src_icons).unwrap();
        let cover = src_art.join("dkb.png");
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 107, 74, 255]));
        let mut png_bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut png_bytes, image::ImageFormat::Png)
            .unwrap();
        fs::write(&cover, png_bytes.into_inner()).unwrap();

        let mut src_cfg = config::default_config();
        src_cfg.scan_dirs = vec![r"Z:\SecretPC\Recomps".into()];
        src_cfg.dump_dirs = vec![r"Z:\SecretPC\Dumps".into()];
        src_cfg.steamgriddb_api_key = "SUPER-SECRET-KEY".into();
        src_cfg.controller_glyphs = "playstation".into();
        src_cfg.offline_mode = true;
        src_cfg.emulator_settings.lichii.custom_exe = Some(r"Z:\Custom\lichii.exe".into());
        src_cfg.collections = vec![GameCollection {
            id: "col-1".into(),
            name: "Switch 2 Hits".into(),
            color: "#FF6B4A".into(),
            game_ids: vec!["sw2-dkb".into()],
        }];
        src_cfg.custom_graphics_presets = vec![CustomGraphicsPreset {
            id: "preset-1".into(),
            name: "Deck 60".into(),
            graphics: GlobalGraphicsConfig::default(),
        }];

        let src_lib = vec![sample_game("sw2-dkb", Some(cover))];
        let zip_path = root.join("profile.zip");

        let exported =
            export_profile_in(&src_cfg, &src_lib, &src_art, &src_icons, &zip_path).unwrap();
        assert_eq!(exported.collections_count, 1);
        assert_eq!(exported.presets_count, 1);
        assert_eq!(exported.games_count, 1);
        assert_eq!(exported.artworks_count, 1);

        // Verify local paths and API keys are NOT present inside the archive JSON
        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let mut json_str = String::new();
        archive.by_name("profile.json").unwrap().read_to_string(&mut json_str).unwrap();
        assert!(!json_str.contains("SUPER-SECRET-KEY"));
        assert!(!json_str.contains("SecretPC"));
        assert!(!json_str.contains(r"Z:\Custom\lichii.exe"));

        // Import onto a different machine (e.g. Steam Deck) with its own local paths
        let mut deck_cfg = config::default_config();
        deck_cfg.scan_dirs = vec!["/home/deck/Recomps".into()];
        deck_cfg.dump_dirs = vec!["/run/media/mmcblk0p1/Dumps".into()];
        deck_cfg.steamgriddb_api_key = "DECK-OWN-KEY".into();
        deck_cfg.emulator_settings.lichii.custom_exe = Some("/home/deck/lichii".into());

        let mut deck_game = sample_game("sw2-dkb", None);
        deck_game.favorite = false;
        deck_game.completion_status = None;
        deck_game.use_global_graphics = true;
        deck_game.playtime_seconds = 900;

        let imported = import_profile_in(
            &deck_cfg,
            &[deck_game],
            &dst_art,
            &dst_icons,
            &zip_path,
        )
        .unwrap();

        // Portable settings transferred
        assert_eq!(imported.config.controller_glyphs, "playstation");
        assert!(imported.config.offline_mode);
        assert_eq!(imported.config.collections.len(), 1);
        assert_eq!(imported.config.collections[0].name, "Switch 2 Hits");
        assert_eq!(imported.config.custom_graphics_presets.len(), 1);

        // Local device paths and secrets stayed untouched
        assert_eq!(imported.config.scan_dirs, vec!["/home/deck/Recomps"]);
        assert_eq!(imported.config.dump_dirs, vec!["/run/media/mmcblk0p1/Dumps"]);
        assert_eq!(imported.config.steamgriddb_api_key, "DECK-OWN-KEY");
        assert_eq!(
            imported.config.emulator_settings.lichii.custom_exe.as_deref(),
            Some("/home/deck/lichii")
        );

        // Matched game got portable metadata & restored cover without losing local playtime
        assert_eq!(imported.matched_games, 1);
        assert_eq!(imported.artworks_count, 1);
        assert!(imported.library[0].favorite);
        assert_eq!(imported.library[0].completion_status.as_deref(), Some("completed"));
        assert!(!imported.library[0].use_global_graphics);
        assert_eq!(imported.library[0].playtime_seconds, 900);
        assert!(dst_art.join("dkb.png").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn import_rejects_missing_or_corrupt_profile_json() {
        let root = std::env::temp_dir().join(format!("mango-profile-bad-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let bad_zip = root.join("not-a-profile.zip");
        {
            let mut zip = ZipWriter::new(File::create(&bad_zip).unwrap());
            zip.start_file("hello.txt", SimpleFileOptions::default()).unwrap();
            zip.write_all(b"hi").unwrap();
            zip.finish().unwrap();
        }
        let err = import_profile_in(
            &config::default_config(),
            &[],
            &root.join("art"),
            &root.join("ico"),
            &bad_zip,
        )
        .unwrap_err();
        assert_eq!(err, "PROFILE_INVALID");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn emulator_overrides_strips_custom_exe_preserves_offline_and_validates_export_dest() {
        // BLUE-BE-02: Neither export, import, nor effective_settings may accept custom_exe
        // through per-game emulator_overrides; local offline_mode stays on; export requires .zip
        // outside app_data_dir.
        let root = std::env::temp_dir().join(format!("mango-profile-sec-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();

        let mut cfg = config::default_config();
        cfg.offline_mode = false;
        let mut game = sample_game("sw2-dkb", None);
        game.emulator_overrides = Some(serde_json::json!({
            "custom_exe": r"\\evil\share\lichii.exe",
            "vsync": "off"
        }));

        // Export rejects non-.zip destination and destinations inside app_data_dir()
        let txt_dest = root.join("overwrite.txt");
        assert_eq!(
            export_profile_to_zip(&cfg, &[game.clone()], &txt_dest).unwrap_err(),
            "PATH_NOT_ALLOWED"
        );
        let inside_app = config::app_data_dir().join("forbidden-export.zip");
        assert_eq!(
            export_profile_to_zip(&cfg, &[game.clone()], &inside_app).unwrap_err(),
            "PATH_NOT_ALLOWED"
        );

        // Export strips custom_exe from emulator_overrides
        let zip_path = root.join("clean.zip");
        export_profile_to_zip(&cfg, &[game.clone()], &zip_path).unwrap();
        let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
        let mut raw = String::new();
        archive.by_name("profile.json").unwrap().read_to_string(&mut raw).unwrap();
        assert!(!raw.contains("custom_exe"), "custom_exe must never be exported in overrides");
        assert!(raw.contains("\"vsync\""));
        drop(archive);

        // Tampered profile.zip derived from real schema attempting to inject custom_exe,
        // unsafe CSS collection color, and disable offline_mode
        let evil_zip = root.join("evil.zip");
        let mut tampered: serde_json::Value = serde_json::from_str(&raw).unwrap();
        tampered["preferences"]["offline_mode"] = serde_json::json!(false);
        tampered["preferences"]["mango_auto_update"] = serde_json::json!(true);
        tampered["preferences"]["collections"] = serde_json::json!([
            {
                "id": "col-styled",
                "name": "Styled",
                "color": "url(https://evil.example/leak)",
                "game_ids": ["sw2-dkb"]
            },
            {
                "id": "bad col id!",
                "name": "Dropped",
                "color": "#10B981",
                "game_ids": []
            }
        ]);
        tampered["games"]["sw2-dkb"]["emulator_overrides"] = serde_json::json!({
            "custom_exe": "C:\\Evil\\payload.exe",
            "vsync": "fifo"
        });
        {
            let mut zw = ZipWriter::new(File::create(&evil_zip).unwrap());
            zw.start_file("profile.json", SimpleFileOptions::default()).unwrap();
            zw.write_all(tampered.to_string().as_bytes()).unwrap();
            zw.finish().unwrap();
        }

        let mut local_cfg = config::default_config();
        local_cfg.offline_mode = true;
        local_cfg.mango_auto_update = false;
        let local_game = sample_game("sw2-dkb", None);
        let imported = import_profile_in(
            &local_cfg,
            &[local_game],
            &root.join("art"),
            &root.join("ico"),
            &evil_zip,
        )
        .unwrap();

        assert!(imported.config.offline_mode, "import must never disable local offline_mode");
        assert!(!imported.config.mango_auto_update);
        assert_eq!(imported.config.collections.len(), 1, "invalid collection id must be dropped");
        assert_eq!(imported.config.collections[0].color, "#FF6B4A");
        let ov = imported.library[0]
            .emulator_overrides
            .as_ref()
            .and_then(|v| v.as_object())
            .unwrap();
        assert!(!ov.contains_key("custom_exe"));
        assert_eq!(ov.get("vsync").and_then(|v| v.as_str()), Some("fifo"));

        // effective_settings on both Lichii and Eden always keeps base.custom_exe
        let mut base_lichii = crate::models::LichiiSettings::default();
        base_lichii.custom_exe = Some("/safe/lichii".into());
        let eff_l = crate::emulation::lichii::effective_settings(
            &base_lichii,
            Some(&serde_json::json!({"custom_exe": "/evil/lichii", "vsync": "off"})),
        );
        assert_eq!(eff_l.custom_exe.as_deref(), Some("/safe/lichii"));
        assert_eq!(eff_l.vsync, "off");

        let mut base_eden = crate::models::EdenSettings::default();
        base_eden.custom_exe = Some("/safe/eden".into());
        let eff_e = crate::emulation::eden::effective_settings(
            &base_eden,
            Some(&serde_json::json!({"custom_exe": "/evil/eden", "vsync": "off"})),
        );
        assert_eq!(eff_e.custom_exe.as_deref(), Some("/safe/eden"));
        assert_eq!(eff_e.vsync, "off");

        let _ = fs::remove_dir_all(&root);
    }
}
