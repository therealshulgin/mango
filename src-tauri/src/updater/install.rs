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
    // What an operation before printed is no part of this one's report (P-17)
    super::trail::ended(&cid);
    let res = install_catalog_project_inner(&app, item, install_parent_dir).await;
    if let Err(ref e) = res {
        emit_failure(&app, &cid, &cname, e);
    }
    res
}

/// Left by Mango in a folder it installs a catalog project into: that project's repo.
pub(crate) const INSTALL_MARKER: &str = ".mango-install";

/// A catalog project only goes into a missing or empty folder, or one that already holds it
/// (a reinstall, or an install cut short): never over another program, game or emulator.
pub(super) fn may_install_into(dir: &Path, repo: &str, library: &[GameEntry]) -> bool {
    let empty = match fs::read_dir(dir) {
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => !dir.exists(),
    };
    empty || holds_project(dir, repo, library)
}

/// True when `dir` is the folder of the project published from `repo`: Mango installed it there,
/// or the library has it there.
fn holds_project(dir: &Path, repo: &str, library: &[GameEntry]) -> bool {
    let marker = fs::read_to_string(dir.join(INSTALL_MARKER)).unwrap_or_default();
    marker.trim().eq_ignore_ascii_case(repo)
        || library.iter().any(|g| {
            holds_folder(g, dir) && g.repo.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(repo))
        })
}

/// Where a project goes when the player gives `parent`: a folder of its own there, or `parent`
/// itself when it is the one the project is in already (a reinstall put a second copy inside it).
pub(super) fn install_target(
    parent: &Path,
    folder: &str,
    repo: &str,
    library: &[GameEntry],
) -> PathBuf {
    if is_own_folder(parent) && holds_project(parent, repo, library) {
        parent.to_path_buf()
    } else {
        parent.join(folder)
    }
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
            let replaced = named_after_version(&library[i].exe_path);
            let mut merged = merge_release(entry, library[i].clone(), replaced);
            merged.id = id;
            merged
        }
        None => crate::scanner::completed(entry),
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
        return Err("INSTALL_NO_PARENT".into());
    }
    if !path_within(&parent_path.join(&safe_folder), &parent_path) {
        return Err("INSTALL_PATH_REFUSED".into());
    }
    // Before anything is downloaded: a folder of the same name may belong to something else
    let (target_dir, allowed, holder) = {
        let state = app.state::<AppState>();
        let lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        let target_dir = install_target(&parent_path, &safe_folder, &item.repo, &lib);
        let holder = lib
            .iter()
            .find(|g| holds_folder(g, &target_dir))
            .map(|g| g.id.clone());
        let allowed = may_install_into(&target_dir, &item.repo, &lib);
        (target_dir, allowed, holder)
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
    let release_files =
        unpack_release(app, &item.id, &item.name, &release, &target_dir, &item.repo).await?;
    let info = &release.info;

    let mut entry = match release_scan(&target_dir) {
        Some(found) => found,
        None => {
            // Never register a game Mango cannot start: a release with nothing to run (source
            // code, a lone DLL...) used to be saved with the archive name as its executable. Looked
            // for among its own files: the program of an older release may be in the folder too.
            let fallback_exe = find_fallback_exe(&release_files, &[&item.project_name, &item.name])
                .and_then(|p| p.file_name().map(|f| target_dir.join(f)))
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
                installed_release_tag: Some(info.latest_version.clone()),
                installed_release_at: (!info.published_at.is_empty()).then(|| info.published_at.clone()),
                game_version: None,
                ini_path: None,
                saves_dir: None,
                extra_saves_paths: Vec::new(),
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

                looks_built: false,
                prepare_inputs: Vec::new(),
                prepare_options: Vec::new(),
                prepare_env: HashMap::new(),
                needs_prepare: false,
                prepared_version: None,
                prepare_choice: None,
                last_disc: None,
                manual: true,
                hidden: false,
                favorite: false,
                completion_status: None,
                use_global_graphics: true,
                offline: false,
                missing_files: false,
                rom: None,
                emulator_overrides: None,
                former_ids: Vec::new(),
            }
        }
    };
    if entry.installed_version.is_none() {
        entry.installed_version = Some(info.latest_version.clone());
    }
    entry.installed_release_tag = Some(info.latest_version.clone());
    if !info.published_at.is_empty() {
        entry.installed_release_at = Some(info.published_at.clone());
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
        ProgressText::with("progress.installed", json!({ "dir": target_dir.display().to_string() })),
        None,
        true,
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

/// Finds the release of `repo` Mango installs and downloads its build for this system into staging,
/// reporting progress under `op_id`.
pub(super) async fn download_release(
    app: &AppHandle,
    op_id: &str,
    title: &str,
    repo: &str,
    staging_id: &str,
) -> Result<DownloadedRelease, String> {
    emit_progress(app, op_id, title, "check", 0.04, ProgressText::key("progress.searchRelease"), None, false);

    let info = fetch_latest_release(repo, None).await?;
    let download_url = info
        .download_url
        .clone()
        .ok_or_else(|| no_build(repo))?;
    let raw_asset = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());
    let asset_name = validate_single_filename(&raw_asset, "asset_name")?;
    let found = if info.prerelease { "progress.prereleaseFound" } else { "progress.releaseFound" };
    emit_progress(
        app,
        op_id,
        title,
        "check",
        0.06,
        ProgressText::with(found, json!({ "version": info.latest_version })),
        Some(format!("{} · {}", info.latest_version, asset_name)),
        false,
    );

    let staging_base = app_data_dir().join("staging");
    let staging_root = staging_base.join(staging_id);
    if !path_within(&staging_root, &staging_base) {
        return Err("STAGING_INVALID".into());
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

    if is_lone_program(&release.asset_name) {
        // A lone program, the only file of the staging folder: a setup program, FaceShip's, gets Mango's
        // manifest too
        fs::copy(&release.archive_path, target_dir.join(&release.asset_name))
            .map_err(|e| e.to_string())?;
        crate::recomp_setup::lay_manifest(repo, target_dir, Some(&release.asset_name))?;
        return Ok(release.staging_root.clone());
    }
    emit_progress(app, op_id, title, "extract", 0.78, ProgressText::key("progress.extractInstall"), None, false);
    let ap = release.archive_path.clone();
    let ed = release.staging_root.join("unpacked");
    let unpacked_root = tokio::task::spawn_blocking(move || unpack_files(&ap, &ed))
        .await
        .map_err(|e| e.to_string())??;

    let ur = unpacked_root.clone();
    let td = target_dir.to_path_buf();
    // Laid whole or not at all: an install cut short leaves the folder as it was
    tokio::task::spawn_blocking(move || {
        let mut journal = OverlayJournal::of(&td);
        let laid = overlay_release(&ur, &td, &mut journal);
        match laid {
            Ok(()) => journal.commit(),
            Err(_) => journal.rollback(),
        }
        laid
    })
    .await
    .map_err(|e| e.to_string())??;
    crate::recomp_setup::lay_manifest(repo, target_dir, None)?;
    Ok(unpacked_root)
}
