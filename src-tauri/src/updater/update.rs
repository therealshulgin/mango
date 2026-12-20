//! Updating an installed game to its latest release.

use super::*;

/// Runs the end-to-end update pipeline for an installed game.
pub async fn run_game_update(app: AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    // What an operation before printed is no part of this one's report
    super::trail::ended(&game.id);
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();

    let res = run_game_update_inner(&app, game).await;
    if let Some(e) = res.as_ref().err().filter(|e| *e != STOPPED) {
        emit_failure(&app, &gid, &gname, e);
    }
    res
}

pub(super) async fn run_game_update_inner(app: &AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    let safe_id = validate_safe_id(&game.id, "game_id")?;
    let repo = game.repo.as_deref().ok_or("NO_REPO")?;
    let install_dir = game_folder(&game.install_dir, &game.exe_path);
    if !is_own_folder(&install_dir) {
        return Err(format!("GAME_DIR_SHARED|{}", install_dir.display()));
    }

    emit_progress(app, &game.id, &game.name, "check", 0.02, ProgressText::key("progress.checkRelease"), None, false);

    let installed = InstalledRelease {
        version: game.installed_version.as_deref(),
        tag: game.installed_release_tag.as_deref(),
        released_at: game.installed_release_at.as_deref(),
    };
    let info = fetch_latest_release_for(repo, &installed).await?;
    let download_url = info
        .download_url
        .clone()
        .ok_or_else(|| no_build(repo))?;
    let raw_asset = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());
    let asset_name = validate_single_filename(&raw_asset, "asset_name")?;

    let staging_base = app_data_dir().join("staging");
    let staging_root = staging_base.join(&safe_id);
    if !path_within(&staging_root, &staging_base) {
        return Err("STAGING_INVALID".into());
    }
    fs::create_dir_all(&staging_root).map_err(|e| e.to_string())?;
    let _staging_guard = StagingGuard(staging_root.clone());
    let archive_path = staging_root.join(&asset_name);

    download_file(
        app,
        &game.id,
        &game.name,
        &download_url,
        &archive_path,
        0.05,
        0.30,
    )
    .await?;

    // Automatic pre-update save backup so player progress is always protected
    backup_saves_before(app, &game, "pre-update", 0.31).await?;

    // Re-check right before writing into install_dir in case the game was launched during download
    ensure_game_not_running(app, &game.id)?;

    // A release installed without a manifest: its program, relative to the game folder, which the
    // new release may have renamed (a version in its name, an installer...)
    let old_program = Path::new(&game.exe_path)
        .strip_prefix(&install_dir)
        .ok()
        .map(Path::to_path_buf);
    let mut renamed_program: Option<PathBuf> = None;
    // The release's program alone, laid as it is
    let mut lone_program: Option<String> = None;

    // Every file written into the game folder from here, so that a failure puts the previous
    // release back (NET-03)
    let mut journal = OverlayJournal::of(&install_dir);
    if !is_lone_program(&asset_name) {
        emit_progress(
            app,
            &game.id,
            &game.name,
            "extract",
            0.33,
            ProgressText::key("progress.extractUpdate"),
            Some(asset_name.clone()),
            false,
        );
        let extract_dir = staging_root.join("unpacked");
        let ap = archive_path.clone();
        let ed = extract_dir.clone();
        let unpacked_root = tokio::task::spawn_blocking(move || unpack_files(&ap, &ed))
            .await
            .map_err(|e| e.to_string())??;

        emit_progress(app, &game.id, &game.name, "overlay", 0.38, ProgressText::key("progress.applyFiles"), None, false);
        let ur = unpacked_root.clone();
        let idir = install_dir.clone();
        let (laid, written) = tokio::task::spawn_blocking(move || {
            let mut written = OverlayJournal::of(&idir);
            let laid = overlay_release(&ur, &idir, &mut written);
            (laid, written)
        })
        .await
        .map_err(|e| e.to_string())?;
        journal = written;
        if let Err(e) = laid {
            undo_overlay(journal).await;
            return Err(e);
        }
        let still_shipped = old_program
            .as_ref()
            .is_some_and(|rel| unpacked_root.join(rel).is_file());
        if !still_shipped {
            renamed_program = find_fallback_exe(&unpacked_root, &[game.name.as_str()])
                .and_then(|p| p.file_name().map(|f| install_dir.join(f)));
            // An AppImage is hundreds of megabytes, named after its version: the new one takes
            // the place of the old one, which is not left beside it
            #[cfg(not(windows))]
            if let Some(old) = old_program.as_deref().filter(|p| linux_release::is_appimage(p)) {
                if renamed_program.as_deref().is_some_and(linux_release::is_appimage) {
                    if let Err(e) = journal.set_aside(&install_dir.join(old)) {
                        undo_overlay(journal).await;
                        return Err(e);
                    }
                }
            }
        }
    } else {
        let target = install_dir.join(&asset_name);
        if let Err(e) = journal.copy_file(&archive_path, &target) {
            undo_overlay(journal).await;
            return Err(e);
        }
        if old_program.as_deref() != Some(Path::new(&asset_name)) {
            renamed_program = Some(target);
        }
        // The program alone of the release before goes, put back if the update does not go through (W-6, RW-05)
        let replaced = game.repo.as_deref().map(|repo| crate::recomp_setup::replaced_by(repo, &install_dir, &asset_name));
        for old in replaced.into_iter().flatten() {
            if let Err(e) = journal.set_aside(&old) {
                undo_overlay(journal).await;
                return Err(e);
            }
        }
        lone_program = Some(asset_name.clone());
    }

    // A rebuild that fails puts the previous release's files back too
    if let Err(e) = rebuild_after_update(app, &game, &install_dir).await {
        undo_overlay(journal).await;
        return Err(e);
    }
    // Before the release of before goes for good: without its manifest, the new one names a setup that is not there (P-21)
    if let Some(Err(e)) = game.repo.as_deref().map(|repo| crate::recomp_setup::lay_manifest(repo, &install_dir, lone_program.as_deref())) {
        undo_overlay(journal).await;
        return Err(e);
    }
    let _ = tokio::task::spawn_blocking(move || journal.commit()).await;

    let replaced = renamed_program.is_some() && named_after_version(&game.exe_path);
    let fresh = entry_after_update(
        &game,
        release_scan(&install_dir),
        &info.latest_version,
        renamed_program,
    );
    let release_at = (!info.published_at.is_empty()).then_some(info.published_at.as_str());
    let updated = persist_merged_game(
        app,
        fresh,
        &game,
        Some(&info.latest_version),
        Some((&info.latest_version, release_at)),
        replaced,
    )?;

    emit_progress(
        app,
        &game.id,
        &game.name,
        "done",
        1.0,
        ProgressText::with("progress.updated", json!({ "version": info.latest_version })),
        None,
        true,
    );

    Ok(updated)
}

/// Puts the previous release back after an update failed midway.
async fn undo_overlay(journal: OverlayJournal) {
    let _ = tokio::task::spawn_blocking(move || journal.rollback()).await;
}

/// TotK and DKB rebuild themselves after an update on Windows, with the setup they keep (their dump, in
/// `totk-install.json` and `dkb-install.json`). The other recomps the player prepares are left to
/// prepare (entry_after_update).
async fn rebuild_after_update(
    app: &AppHandle,
    game: &GameEntry,
    install_dir: &Path,
) -> Result<(), String> {
    let preparing = || {
        let preparing = Preparing::start(&game.id);
        // Noted as any build is: cut short, the game it works on is half of each release (P-8)
        preparing.time_the_build(super::history::last_took(&game.id));
        preparing
    };
    let began = std::time::Instant::now();
    let built = rebuild(app, game, install_dir, preparing).await;
    match built {
        Ok(true) => super::history::went_through(&game.id, began.elapsed().as_secs()),
        Ok(false) => {}
        Err(_) => super::history::fell_short(&game.id),
    }
    built.map(|_| ())
}

/// The options of the last build, as the release that is there now words them: DLSS alone was asked for, and its
/// license agreed to, whatever the player had chosen (REC-16). Never asked, the one it was always built with.
fn as_chosen(game: &GameEntry, install_dir: &Path) -> Vec<String> {
    let Some(choice) = &game.prepare_choice else {
        return vec!["--dlss".into()];
    };
    let now = crate::scanner::scan_single_folder(install_dir).map_or_else(|| game.prepare_options.clone(), |now| now.prepare_options);
    let told = now.into_iter().filter_map(|option| match choice.options.get(&option.id) {
        Some(true) => Some(option.args),
        Some(false) => Some(option.off_args),
        // New in this release: for the player to ask for, the next time they prepare it
        None => None,
    });
    told.flatten().collect()
}

/// Whether its setup ran, and went through.
async fn rebuild(app: &AppHandle, game: &GameEntry, install_dir: &Path, preparing: impl Fn() -> Preparing) -> Result<bool, String> {
    match game.adapter {
        // Their Windows setup alone does: on Linux, the player prepares them like any other
        _ if cfg!(not(windows)) => {}
        AdapterKind::TotkRecomp => {
            let cmd_path = install_dir.join("recomplauncher.cmd");
            if cmd_path.is_file() && install_dir.join("game").join("totk-install.json").is_file() {
                let args = [vec!["--launcher-prepare".to_string()], as_chosen(game, install_dir)].concat();
                run_prepare_stream(
                    app,
                    &preparing(),
                    &game.name,
                    &cmd_path,
                    &args,
                    &HashMap::new(),
                    install_dir,
                    0.40,
                    0.96,
                    ProgressText::key("progress.preparing"),
                )
                .await?;
                return Ok(true);
            }
        }
        AdapterKind::DkbRecomp => {
            let py = install_dir.join("python").join("python.exe");
            let game_dir = install_dir.join("game");
            if py.is_file() && game_dir.join("dkb-install.json").is_file() {
                let jobs = std::thread::available_parallelism()
                    .map(|n| n.get().clamp(2, 32))
                    .unwrap_or(8)
                    .to_string();
                let args = vec![
                    "-m".into(),
                    "installer".into(),
                    "--prepare".into(),
                    "--root".into(),
                    install_dir.to_string_lossy().to_string(),
                    "--dest".into(),
                    game_dir.to_string_lossy().to_string(),
                    "--dlss".into(),
                    "accept".into(),
                    "--jobs".into(),
                    jobs,
                    "--no-update-check".into(),
                ];
                run_prepare_stream(
                    app,
                    &preparing(),
                    &game.name,
                    &py,
                    &args,
                    &HashMap::new(),
                    install_dir,
                    0.40,
                    0.96,
                    ProgressText::key("progress.preparing"),
                )
                .await?;
                return Ok(true);
            }
        }
        _ => {}
    }
    Ok(false)
}

/// The game as an update leaves it, from what a scan finds in its folder now (`scanned`: none for
/// a release without a manifest).
/// - The release's tag stands for its version when its files do not tell it: keeping the old one
///   made the same update come back forever (NET-04), and the preparation below needs to see
///   that a new release came.
/// - A recomp the player prepares is left to prepare: it is prepared again once the update is done,
///   with the files and options of the last time (again.rs), or by the prepare wizard. The update
///   used to run the new release's preparation itself, blind, without the player's dump, keys or
///   options (NET-05, NET-14).
pub(super) fn entry_after_update(
    game: &GameEntry,
    scanned: Option<GameEntry>,
    version: &str,
    renamed_program: Option<PathBuf>,
) -> GameEntry {
    let bare_release = scanned.is_none();
    let mut fresh = scanned.unwrap_or_else(|| game.clone());
    if bare_release || fresh.installed_version.is_none() {
        fresh.installed_version = Some(version.to_string());
    }
    // Without a manifest, only the release knows its program when it renamed it
    if bare_release {
        if let Some(exe) = renamed_program.filter(|p| p.is_file()) {
            fresh.exe_path = exe.to_string_lossy().to_string();
        }
    }
    if prepared_by_the_player(&fresh) {
        fresh.needs_prepare = true;
        // Prepared for a version nobody knows: not for this one, which the next scans compare
        if !game.needs_prepare && game.installed_version.is_none() && game.prepared_version.is_none() {
            fresh.prepared_version = Some("unknown".into());
        }
    }
    fresh
}

/// Whether Mango backed the saves of `game` up a moment ago: for the update this build follows.
fn backed_up_lately(game: &GameEntry) -> bool {
    const LATELY: Duration = Duration::from_secs(10 * 60);
    let last = backups::list_save_backups(game).into_iter().find(|backup| backup.auto_created);
    let made = last.and_then(|backup| fs::metadata(backup.path).ok()).and_then(|meta| meta.modified().ok());
    made.is_some_and(|at| at.elapsed().is_ok_and(|since| since < LATELY))
}

/// Backs up the game's saves before new files are written into its folder, so player progress
/// is always protected. `label` names the backup and the operation in the banner: `pre-update`
/// or `pre-reinstall`. No saves at all is fine; a backup that fails stops everything.
pub(super) async fn backup_saves_before(
    app: &AppHandle,
    game: &GameEntry,
    label: &'static str,
    progress: f64,
) -> Result<(), String> {
    if game.saves_dir.is_none() || (label == "pre-prepare" && backed_up_lately(game)) {
        return Ok(());
    }
    let before = match label {
        "pre-reinstall" => "progress.backupBeforeReinstall",
        "pre-prepare" => "progress.backupBeforePrepare",
        _ => "progress.backupBeforeUpdate",
    };
    emit_progress(app, &game.id, &game.name, "backup", progress, ProgressText::key(before), None, false);
    let g_clone = game.clone();
    let backup_res =
        tokio::task::spawn_blocking(move || backups::create_save_backup(&g_clone, Some(label), true))
            .await
            .map_err(|e| e.to_string())?;

    match backup_res {
        Ok(b_info) => {
            emit_progress(
                app,
                &game.id,
                &game.name,
                "backup",
                progress + 0.01,
                ProgressText::key("progress.backupDone"),
                Some(b_info.filename),
                false,
            );
            Ok(())
        }
        Err(e) if e == "NO_SAVE_FILES" || e == "NO_SAVES_DIR" => Ok(()),
        Err(e) => Err(format!("BACKUP_BEFORE_FAILED|{}", e)),
    }
}
