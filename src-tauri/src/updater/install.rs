//! Installing a catalog project into a new folder.

use super::*;

/// Downloads & unpacks a fresh catalog project into the target install folder, then registers it in Mango.
pub async fn install_catalog_project(
    app: AppHandle,
    item: CatalogItem,
    install_parent_dir: String,
) -> Result<GameEntry, String> {
    let cid = item.id.clone();
    let cname = item.name.clone();
    let res = install_catalog_project_inner(&app, item, install_parent_dir).await;
    if let Err(ref e) = res {
        emit_progress(&app, &cid, &cname, "error", 1.0, e, None, true, Some(e.clone()));
    }
    res
}

/// Left by Mango in a folder it installs a catalog project into: that project's repo.
pub(super) const INSTALL_MARKER: &str = ".mango-install";

/// A catalog project only goes into a missing or empty folder, or one that already holds it
/// (a reinstall, or an install cut short): never over another program, game or emulator.
pub(super) fn may_install_into(dir: &Path, repo: &str, library: &[GameEntry]) -> bool {
    let empty = match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => !dir.exists(),
    };
    if empty {
        return true;
    }
    let marker = fs::read_to_string(dir.join(INSTALL_MARKER)).unwrap_or_default();
    if marker.trim().eq_ignore_ascii_case(repo) {
        return true;
    }
    let key = |p: &str| p.trim_end_matches(['\\', '/']).to_lowercase();
    let dir_key = key(&dir.to_string_lossy());
    library.iter().any(|g| {
        key(&g.install_dir) == dir_key
            && g.repo.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(repo))
    })
}

pub(super) async fn install_catalog_project_inner(
    app: &AppHandle,
    item: CatalogItem,
    install_parent_dir: String,
) -> Result<GameEntry, String> {
    let safe_item_id = validate_safe_id(&item.id, "catalog_id")?;
    let safe_folder = validate_single_filename(&item.default_folder_name, "default_folder_name")?;
    let parent_path = PathBuf::from(install_parent_dir.trim());
    if parent_path.as_os_str().is_empty() {
        return Err("Dossier parent d'installation non configuré.".into());
    }
    let target_dir = parent_path.join(&safe_folder);
    if !path_within(&target_dir, &parent_path) {
        return Err("Chemin cible d'installation non autorisé.".into());
    }
    // Before anything is downloaded: a folder of the same name may belong to something else
    let allowed = {
        let state = app.state::<AppState>();
        let lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        may_install_into(&target_dir, &item.repo, &lib)
    };
    if !allowed {
        return Err(format!("INSTALL_DIR_IN_USE|{}", target_dir.display()));
    }

    emit_progress(
        app,
        &item.id,
        &item.name,
        "check",
        0.04,
        "Recherche de la dernière release officielle...",
        None,
        false,
        None,
    );

    let info = fetch_latest_release(&item.repo, None).await?;
    let download_url = info.download_url.clone().ok_or(
        "Aucune archive Windows précompilée trouvée sur la dernière release (consulte le dépôt GitHub).",
    )?;
    let raw_asset = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());
    let asset_name = validate_single_filename(&raw_asset, "asset_name")?;
    emit_progress(
        app,
        &item.id,
        &item.name,
        "check",
        0.06,
        "Release trouvée, téléchargement...",
        Some(format!(
            "{} {} : {}",
            if info.prerelease { "Préversion" } else { "Release" },
            info.latest_version,
            asset_name
        )),
        false,
        None,
    );

    let staging_base = app_data_dir().join("staging");
    let staging_root = staging_base.join(&safe_item_id);
    if !path_within(&staging_root, &staging_base) {
        return Err("Dossier de staging invalide.".into());
    }
    fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
    let _staging_guard = StagingGuard(staging_root.clone());
    let archive_path = staging_root.join(&asset_name);

    download_file(
        app,
        &item.id,
        &item.name,
        &download_url,
        &archive_path,
        0.08,
        0.70,
    )
    .await?;

    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    let _ = fs::write(target_dir.join(INSTALL_MARKER), &item.repo);

    if asset_name.to_lowercase().ends_with(".zip") {
        emit_progress(
            app,
            &item.id,
            &item.name,
            "extract",
            0.78,
            "Extraction dans le dossier d'installation...",
            None,
            false,
            None,
        );
        let extract_dir = staging_root.join("unpacked");
        let ap = archive_path.clone();
        let ed = extract_dir.clone();
        let unpacked_root = tokio::task::spawn_blocking(move || extract_zip_clean(&ap, &ed))
            .await
            .map_err(|e| e.to_string())??;

        let ur = unpacked_root.clone();
        let td = target_dir.clone();
        tokio::task::spawn_blocking(move || overlay_release(&ur, &td))
            .await
            .map_err(|e| e.to_string())??;
    } else {
        fs::copy(&archive_path, target_dir.join(&asset_name)).map_err(|e| e.to_string())?;
    }

    let mut entry = match scan_single_folder(&target_dir) {
        Some(found) => found,
        None => {
            // Never register a game Mango cannot start: a release with nothing to run (source
            // code, a lone DLL...) used to be saved with the archive name as its executable.
            let fallback_exe = find_fallback_exe(&target_dir, &[&item.project_name, &item.name])
                .ok_or_else(|| format!("INSTALL_NO_EXE|{}", target_dir.display()))?;
            GameEntry {
                id: format!("cat-{}", safe_item_id),
                name: item.name.clone(),
                platform: item.platform.clone(),
                adapter: item.adapter.clone(),
                install_dir: target_dir.to_string_lossy().to_string(),
                data_dir: target_dir.to_string_lossy().to_string(),
                exe_path: fallback_exe.to_string_lossy().to_string(),
                launch_args: Vec::new(),
                launch_env: HashMap::new(),
                repo: Some(item.repo.clone()),
                installed_version: Some(info.latest_version.clone()),
                game_version: None,
                ini_path: None,
                saves_dir: None,
                mods_dir: None,
                logs_dir: None,
                cover_path: None,
                icon_path: None,
                accent_color: item.accent_color.clone(),
                playtime_seconds: 0,
                last_played: None,
                settings_schema: Vec::new(),
                prepare_program: None,
                prepare_args: Vec::new(),
                prepare_label: None,
                prepare_done: Vec::new(),
                prepare_inputs: Vec::new(),
                prepare_options: Vec::new(),
                needs_prepare: false,
                prepared_version: None,
                manual: true,
                hidden: false,
                use_global_graphics: true,
                offline: false,
                missing_files: false,
            }
        }
    };
    if entry.installed_version.is_none() {
        entry.installed_version = Some(info.latest_version.clone());
    }
    if entry.repo.is_none() {
        entry.repo = Some(item.repo.clone());
    }
    // The catalog knows the console; a manifest or a folder name may not (Nintendo 64 ports)
    entry.platform = item.platform.clone();

    let entry = {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = lib.iter_mut().find(|g| g.id == entry.id) {
            let mut merged = merge_one(entry.clone(), Some(slot.clone()));
            refresh_presence(&mut merged);
            *slot = merged.clone();
            save_library(&lib)?;
            merged
        } else {
            refresh_presence(&mut entry);
            lib.push(entry.clone());
            save_library(&lib)?;
            entry
        }
    };

    emit_progress(
        app,
        &item.id,
        &item.name,
        "done",
        1.0,
        &format!(
            "Installé dans {} (lance le Setup si c'est une première installation)",
            target_dir.display()
        ),
        None,
        true,
        None,
    );

    Ok(entry)
}
