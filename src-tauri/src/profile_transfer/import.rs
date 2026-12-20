//! A profile read from a .zip, checked, then merged into this Mango's settings and library.

use super::*;

/// Validated portable profile archive staged on disk outside the live artwork/icons directories,
/// ready to be merged atomically under `state.config` / `state.library` locks.
pub struct StagedProfile {
    profile: PortableProfile,
    stage_dir: PathBuf,
    artwork_root: PathBuf,
    icons_root: PathBuf,
    staged_artworks: BTreeMap<String, PathBuf>,
    staged_icons: BTreeMap<String, PathBuf>,
    whole: bool,
}

impl Drop for StagedProfile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage_dir);
    }
}

/// The profile `text` holds. A value of it that cannot be read is that of a new player, and its version tells
/// nothing then: refused. The second says whether all of it was read (FIC-14).
fn read_profile(text: &[u8]) -> Option<(PortableProfile, bool)> {
    let first = PortableProfile {
        schema_version: 0,
        exported_at: String::new(),
        mango_version: String::new(),
        preferences: PortablePreferences::of(&config::default_config()),
        games: BTreeMap::new(),
        repos: BTreeMap::new(),
    };
    let read = serde_json::from_str(&crate::own_files::text_of(text)).ok()?;
    crate::own_files::mend(read, &serde_json::to_value(first).ok()?)
}

/// `local_games`: the id of each game of this device, with the repository of its project.
pub fn stage_profile_from_zip(
    src_path: &Path,
    local_games: &[(String, Option<String>)],
) -> Result<StagedProfile, String> {
    stage_profile_in(
        src_path,
        local_games,
        &config::artwork_dir(),
        &config::icons_dir(),
    )
}

pub(super) fn stage_profile_in(
    src_path: &Path,
    local_games: &[(String, Option<String>)],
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
    let (mut profile, whole) = {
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
        read_profile(&buf).ok_or("PROFILE_INVALID")?
    };

    if profile.schema_version == 0 || profile.schema_version > PROFILE_SCHEMA_VERSION {
        return Err("PROFILE_INVALID".into());
    }
    under_local_ids(&mut profile, local_games);
    let local_game_ids: HashSet<&str> = local_games.iter().map(|(id, _)| id.as_str()).collect();

    // Only extract artwork/icon files explicitly referenced by a game that exists locally
    let mut needed_artworks: HashSet<String> = HashSet::new();
    let mut needed_icons: HashSet<String> = HashSet::new();
    for (gid, meta) in &profile.games {
        if !local_game_ids.contains(gid.as_str()) {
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
        whole,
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
    /// Nothing of it had to be left out, unreadable.
    pub fn is_whole(&self) -> bool {
        self.whole
    }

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
        // This device's own groups and presets stay, beside the profile's: replaced, they went
        // without a word
        let mut groups = sanitize_collections(&p.collections);
        for group in &mut groups {
            // Named the same on both devices, a group holds the games of both (FIC-10)
            let here = current_config.collections.iter().find(|own| own.id == group.id);
            for id in here.into_iter().flat_map(|own| &own.game_ids) {
                if group.game_ids.len() < MAX_COLLECTION_GAME_IDS && !group.game_ids.contains(id) {
                    group.game_ids.push(id.clone());
                }
            }
        }
        next_cfg.collections = merged_by_id(
            groups,
            &current_config.collections,
            |group| &group.id,
            MAX_COLLECTIONS,
        );
        next_cfg.custom_graphics_presets = merged_by_id(
            sanitize_custom_presets(&p.custom_graphics_presets),
            &current_config.custom_graphics_presets,
            |preset| &preset.id,
            MAX_CUSTOM_PRESETS,
        );

        next_cfg.emulator_settings = p.emulator_settings.clone();
        if crate::updater::is_newer(Some(&self.profile.mango_version), "0.8.2") {
            crate::config::precache_from_081(&mut next_cfg.emulator_settings);
        }
        keep_machine_settings(&mut next_cfg.emulator_settings, &current_config.emulator_settings);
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
            if let Some(mut overrides) = portable_overrides(meta.emulator_overrides.clone()) {
                // This machine's own DLSS 5 choice for the game stays
                let dlss5 = g.emulator_overrides.as_ref().and_then(|own| own.get("dlss5")).cloned();
                if let (Some(dlss5), Some(fields)) = (dlss5, overrides.as_object_mut()) {
                    fields.insert("dlss5".into(), dlss5);
                }
                g.emulator_overrides = Some(overrides);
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
pub(super) fn import_profile_in(
    current_config: &MangoConfig,
    current_library: &[GameEntry],
    artwork_root: &Path,
    icons_root: &Path,
    src_path: &Path,
) -> Result<ProfileImportResult, String> {
    let local: Vec<(String, Option<String>)> =
        current_library.iter().map(|g| (g.id.clone(), g.repo.clone())).collect();
    let staged = stage_profile_in(src_path, &local, artwork_root, icons_root)?;
    let next_cfg = staged.merge_config(current_config);
    let (next_lib, matched_games, artworks_count) = staged.commit_library(current_library)?;
    Ok(ProfileImportResult {
        whole: staged.whole,
        collections_count: next_cfg.collections.len(),
        presets_count: next_cfg.custom_graphics_presets.len(),
        matched_games,
        artworks_count,
        config: next_cfg,
        library: next_lib,
    })
}

