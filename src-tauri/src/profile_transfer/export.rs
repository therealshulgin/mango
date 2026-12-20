//! A profile written into a .zip: preferences, groups, presets, emulator settings and each game's own, with their pictures.

use super::*;

pub(super) fn validate_export_dest(dest_path: &Path, disallowed_root: Option<&Path>) -> Result<(), String> {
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

pub(super) fn export_profile_in(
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
        let clean_overrides = portable_overrides(g.emulator_overrides.clone());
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
        preferences: PortablePreferences::of(config),
        games: games_meta,
        repos: library
            .iter()
            .filter(|g| g.adapter != AdapterKind::Emulated)
            .filter_map(|g| Some((g.id.clone(), g.repo.clone().filter(|repo| !repo.trim().is_empty())?)))
            .collect(),
    };

    let parent = dest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("PATH_INVALID|{}", dest_path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;

    let tmp_path = parent.join(format!(".mango-profile-{}.tmp", uuid::Uuid::new_v4()));
    let write_res = (|| -> Result<(usize, usize), String> {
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
        // The covers first: Mango makes an icon of one again. `profile.json` is one file of the archive
        let (mut artworks_written, mut left) = (0usize, 0usize);

        for (prefix, map) in [("artwork", &artwork_files), ("icons", &icon_files)] {
            for (fname, src) in map {
                let Ok(bytes) = fs::read(src) else {
                    continue;
                };
                let full = total_bytes.saturating_add(bytes.len() as u64) > MAX_PROFILE_BYTES;
                if full || artworks_written + 1 >= MAX_PROFILE_FILES {
                    left += 1;
                    continue;
                }
                total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                zip.start_file(format!("{prefix}/{fname}"), asset_opts)
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
                zip.write_all(&bytes)
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
                artworks_written += 1;
            }
        }

        let file = zip
            .finish()
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dest_path.display()))?;
        let _ = file.sync_all();
        Ok((artworks_written, left))
    })();

    let (artworks_count, artworks_left) = match write_res {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
    };

    // In the place of an older one, which stays when an antivirus or another program holds the new one
    crate::guards::retrying(|| fs::rename(&tmp_path, dest_path)).map_err(|e| {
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
        artworks_left,
        size_bytes,
    })
}

