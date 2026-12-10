//! Installing a catalog project into a new folder, with the download and unpacking steps that
//! reinstalling a broken game shares.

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
    library.iter().any(|g| {
        holds_folder(g, dir) && g.repo.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(repo))
    })
}

/// True when `game` lives in `dir`.
fn holds_folder(game: &GameEntry, dir: &Path) -> bool {
    path_key(Path::new(&game.install_dir)) == path_key(dir)
}

/// Puts a project just installed into the library: over the entry of the same id, else over the
/// entry already living in its folder (a `game-…` a scan found, a `cat-…` installed without a
/// manifest), which keeps its id, play time and cover. A second entry used to be added for the
/// same folder. Installing shows the game, hidden or not before.
pub(super) fn upsert_installed(library: &mut Vec<GameEntry>, entry: GameEntry) -> GameEntry {
    let dir = PathBuf::from(&entry.install_dir);
    let slot = library
        .iter()
        .position(|g| g.id == entry.id)
        .or_else(|| library.iter().position(|g| holds_folder(g, &dir)));
    let mut kept = match slot {
        Some(i) => {
            let id = library[i].id.clone();
            let mut merged = merge_one(entry, Some(library[i].clone()));
            merged.id = id;
            merged
        }
        None => entry,
    };
    kept.hidden = false;
    refresh_presence(&mut kept);
    match slot {
        Some(i) => library[i] = kept.clone(),
        None => library.push(kept.clone()),
    }
    kept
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
    let (allowed, holder) = {
        let state = app.state::<AppState>();
        let lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        let holder = lib
            .iter()
            .find(|g| holds_folder(g, &target_dir))
            .map(|g| g.id.clone());
        (may_install_into(&target_dir, &item.repo, &lib), holder)
    };
    if !allowed {
        return Err(format!("INSTALL_DIR_IN_USE|{}", target_dir.display()));
    }
    // The game already living there is installed over, like an update: never while it runs, nor
    // during another operation on it
    let _holder_guard = match holder {
        Some(id) => Some(crate::guards::ensure_not_running_and_lock_op(
            app.state::<AppState>().inner(),
            &id,
        )?),
        None => None,
    };

    let release = download_release(app, &item.id, &item.name, &item.repo, &safe_item_id).await?;
    unpack_release(app, &item.id, &item.name, &release, &target_dir, &item.repo).await?;
    let info = &release.info;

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
                prepare_env: HashMap::new(),
                needs_prepare: false,
                prepared_version: None,
                manual: true,
                hidden: false,
                use_global_graphics: true,
                offline: false,
                missing_files: false,
                rom: None,
            }
        }
    };
    if entry.installed_version.is_none() {
        entry.installed_version = Some(info.latest_version.clone());
    }
    // Updates come from the catalog's repository, whatever the release's manifest names: that
    // only says which project the files are for (NET-09)
    entry.repo = Some(item.repo.clone());
    // The catalog knows the console; a manifest or a folder name may not (Nintendo 64 ports)
    entry.platform = item.platform.clone();

    let entry = {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        let entry = upsert_installed(&mut lib, entry);
        save_library(&lib)?;
        entry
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

/// A release downloaded into Mango's staging folder, which is removed when this is dropped.
pub(super) struct DownloadedRelease {
    pub(super) info: UpdateInfo,
    pub(super) asset_name: String,
    archive_path: PathBuf,
    staging_root: PathBuf,
    _staging_guard: StagingGuard,
}

/// Finds the release of `repo` Mango installs and downloads its Windows build into staging,
/// reporting progress under `op_id`.
pub(super) async fn download_release(
    app: &AppHandle,
    op_id: &str,
    title: &str,
    repo: &str,
    staging_id: &str,
) -> Result<DownloadedRelease, String> {
    emit_progress(
        app,
        op_id,
        title,
        "check",
        0.04,
        "Recherche de la dernière release officielle...",
        None,
        false,
        None,
    );

    let info = fetch_latest_release(repo, None).await?;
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
        op_id,
        title,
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
    let staging_root = staging_base.join(staging_id);
    if !path_within(&staging_root, &staging_base) {
        return Err("Dossier de staging invalide.".into());
    }
    fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
    let staging_guard = StagingGuard(staging_root.clone());
    let archive_path = staging_root.join(&asset_name);

    download_file(app, op_id, title, &download_url, &archive_path, 0.08, 0.70).await?;

    Ok(DownloadedRelease {
        info,
        asset_name,
        archive_path,
        staging_root,
        _staging_guard: staging_guard,
    })
}

/// Puts a downloaded release into `target_dir`, over what is there (saves, settings and dumps
/// are kept, as for an update), and leaves Mango's marker naming `repo`. Returns the folder
/// holding the release's own top-level files, to look for its program among them.
pub(super) async fn unpack_release(
    app: &AppHandle,
    op_id: &str,
    title: &str,
    release: &DownloadedRelease,
    target_dir: &Path,
    repo: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(target_dir).map_err(|e| e.to_string())?;
    let _ = fs::write(target_dir.join(INSTALL_MARKER), repo);

    if !release.asset_name.to_lowercase().ends_with(".zip") {
        // A lone program, the only file of the staging folder
        fs::copy(&release.archive_path, target_dir.join(&release.asset_name))
            .map_err(|e| e.to_string())?;
        return Ok(release.staging_root.clone());
    }
    emit_progress(
        app,
        op_id,
        title,
        "extract",
        0.78,
        "Extraction dans le dossier d'installation...",
        None,
        false,
        None,
    );
    let ap = release.archive_path.clone();
    let ed = release.staging_root.join("unpacked");
    let unpacked_root = tokio::task::spawn_blocking(move || extract_zip_clean(&ap, &ed))
        .await
        .map_err(|e| e.to_string())??;

    let ur = unpacked_root.clone();
    let td = target_dir.to_path_buf();
    // Laid whole or not at all: an install cut short leaves the folder as it was
    tokio::task::spawn_blocking(move || {
        let mut journal = OverlayJournal::default();
        let laid = overlay_release(&ur, &td, &mut journal);
        match laid {
            Ok(()) => journal.commit(),
            Err(_) => journal.rollback(),
        }
        laid
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(unpacked_root)
}
