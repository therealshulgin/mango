//! Updating an installed game to its latest release.

use super::*;

/// Runs the end-to-end update pipeline for an installed game.
pub async fn run_game_update(app: AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();

    let res = run_game_update_inner(&app, game).await;
    if let Err(ref e) = res {
        emit_progress(&app, &gid, &gname, "error", 1.0, e, None, true, Some(e.clone()));
    }
    res
}

pub(super) async fn run_game_update_inner(app: &AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    let safe_id = validate_safe_id(&game.id, "game_id")?;
    let repo = game
        .repo
        .as_deref()
        .ok_or("Aucun dépôt Git configuré pour ce jeu.")?;

    emit_progress(
        app,
        &game.id,
        &game.name,
        "check",
        0.02,
        "Vérification de la dernière release...",
        None,
        false,
        None,
    );

    let info = fetch_latest_release(repo, game.installed_version.as_deref()).await?;
    let download_url = info
        .download_url
        .clone()
        .ok_or("Aucune archive Windows trouvée dans la dernière release.")?;
    let raw_asset = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());
    let asset_name = validate_single_filename(&raw_asset, "asset_name")?;

    let staging_base = app_data_dir().join("staging");
    let staging_root = staging_base.join(&safe_id);
    if !path_within(&staging_root, &staging_base) {
        return Err("Dossier de staging invalide.".into());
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

    let install_dir = PathBuf::from(&game.install_dir);

    // Automatic pre-update save backup so player progress is always protected
    backup_saves_before(app, &game, "pre-update", "la mise à jour", 0.31).await?;

    // Re-check right before writing into install_dir in case the game was launched during download
    ensure_game_not_running(app, &game.id)?;

    // A release installed without a manifest: its program, relative to the game folder, which the
    // new release may have renamed (a version in its name, an installer...)
    let old_program = Path::new(&game.exe_path)
        .strip_prefix(&install_dir)
        .ok()
        .map(Path::to_path_buf);
    let mut renamed_program: Option<PathBuf> = None;

    if asset_name.to_lowercase().ends_with(".zip") {
        emit_progress(
            app,
            &game.id,
            &game.name,
            "extract",
            0.33,
            "Extraction de la nouvelle version...",
            Some(format!("Extraction de {}", asset_name)),
            false,
            None,
        );
        let extract_dir = staging_root.join("unpacked");
        let ap = archive_path.clone();
        let ed = extract_dir.clone();
        let unpacked_root = tokio::task::spawn_blocking(move || extract_zip_clean(&ap, &ed))
            .await
            .map_err(|e| e.to_string())??;

        emit_progress(
            app,
            &game.id,
            &game.name,
            "overlay",
            0.38,
            "Application des nouveaux fichiers (sauvegardes, .ini et dumps conservés)...",
            None,
            false,
            None,
        );
        let ur = unpacked_root.clone();
        let idir = install_dir.clone();
        tokio::task::spawn_blocking(move || overlay_release(&ur, &idir))
            .await
            .map_err(|e| e.to_string())??;
        let still_shipped = old_program
            .as_ref()
            .is_some_and(|rel| unpacked_root.join(rel).is_file());
        if !still_shipped {
            renamed_program = find_fallback_exe(&unpacked_root, &[game.name.as_str()])
                .and_then(|p| p.file_name().map(|f| install_dir.join(f)));
        }
    } else if asset_name.to_lowercase().ends_with(".exe") {
        let target = install_dir.join(&asset_name);
        fs::copy(&archive_path, &target).map_err(|e| e.to_string())?;
        if old_program.as_deref() != Some(Path::new(&asset_name)) {
            renamed_program = Some(target);
        }
    }

    // Run adapter-specific headless rebuild step
    match game.adapter {
        AdapterKind::TotkRecomp => {
            let cmd_path = install_dir.join("recomplauncher.cmd");
            if cmd_path.is_file() && install_dir.join("game").join("totk-install.json").is_file() {
                let args = vec!["--launcher-prepare".into(), "--dlss".into()];
                run_prepare_stream(
                    app,
                    &game.id,
                    &game.name,
                    &cmd_path,
                    &args,
                    &HashMap::new(),
                    &install_dir,
                    0.40,
                    0.96,
                )
                .await?;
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
                    &game.id,
                    &game.name,
                    &py,
                    &args,
                    &HashMap::new(),
                    &install_dir,
                    0.40,
                    0.96,
                )
                .await?;
            }
        }
        AdapterKind::MkwRecomp | AdapterKind::OdysseyRecomp | AdapterKind::RecompManifest => {
            if let Some(updated_scan) = scan_single_folder(&install_dir)
                // A preparation that needs the player's files (dump, keys) cannot run blind: the
                // game is marked "to prepare" instead (merge_one, prepared_version), and the
                // prepare wizard opens on the next Play, filled in from the dump folders
                .filter(|scan| scan.prepare_inputs.iter().all(|i| i.optional))
            {
                if let Some(prog) = updated_scan.prepare_program {
                    let prog_path = if Path::new(&prog).is_absolute() {
                        PathBuf::from(&prog)
                    } else {
                        install_dir.join(&prog)
                    };
                    let data_dir = PathBuf::from(&updated_scan.data_dir);
                    let filtered_args = substitute_prepare_args(
                        &updated_scan.prepare_args,
                        &HashMap::new(),
                        &install_dir,
                        &data_dir,
                    );
                    if prog_path.is_file() {
                        run_prepare_stream(
                            app,
                            &game.id,
                            &game.name,
                            &prog_path,
                            &filtered_args,
                            &updated_scan.prepare_env,
                            &install_dir,
                            0.40,
                            0.96,
                        )
                        .await?;
                    }
                }
            }
        }
        _ => {}
    }

    let scanned = scan_single_folder(&install_dir);
    let bare_release = scanned.is_none();
    let mut fresh = scanned.unwrap_or_else(|| game.clone());
    if bare_release {
        // Without a manifest only the release knows its version (and its program, if renamed):
        // keeping the old one made the same update come back forever
        fresh.installed_version = Some(info.latest_version.clone());
        if let Some(exe) = renamed_program.filter(|p| p.is_file()) {
            fresh.exe_path = exe.to_string_lossy().to_string();
        }
    }
    let updated = persist_merged_game(app, fresh, &game, Some(&info.latest_version))?;

    emit_progress(
        app,
        &game.id,
        &game.name,
        "done",
        1.0,
        &format!("Mis à jour vers {}", info.latest_version),
        None,
        true,
        None,
    );

    Ok(updated)
}

/// Backs up the game's saves before new files are written into its folder, so player progress
/// is always protected. `label` names the backup (`pre-update`...) and `what` the operation in
/// the messages ("la mise à jour"). No saves at all is fine; a backup that fails stops everything.
pub(super) async fn backup_saves_before(
    app: &AppHandle,
    game: &GameEntry,
    label: &'static str,
    what: &str,
    progress: f64,
) -> Result<(), String> {
    if game.saves_dir.is_none() {
        return Ok(());
    }
    emit_progress(
        app,
        &game.id,
        &game.name,
        "backup",
        progress,
        &format!("Sauvegarde automatique du profil avant {}...", what),
        None,
        false,
        None,
    );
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
                "Backup automatique créé",
                Some(format!("Backup sauvegardes : {}", b_info.filename)),
                false,
                None,
            );
            Ok(())
        }
        Err(e) if e == "NO_SAVE_FILES" || e == "NO_SAVES_DIR" => Ok(()),
        Err(e) => Err(format!(
            "Impossible de sauvegarder le profil avant {} : rien n'a été modifié ({})",
            what, e
        )),
    }
}
