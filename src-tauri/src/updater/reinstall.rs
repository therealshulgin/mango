//! Reinstalling a game whose files went missing: the latest release of its own repository, put
//! back into its own folder, keeping its id, play time and artwork.

use super::*;

/// Reinstalls a game of the library whose files are missing while its drive is there.
pub async fn reinstall_game(app: AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();
    let res = reinstall_game_inner(&app, game).await;
    if let Err(ref e) = res {
        emit_progress(&app, &gid, &gname, "error", 1.0, e, None, true, Some(e.clone()));
    }
    res
}

/// `owner/name` of a repository however it is written (`forgejo:host/owner/name`, a GitHub
/// address, `.git` at the end), lowercase.
pub(super) fn repo_key(repo: &str) -> String {
    let lc = repo.trim().trim_end_matches('/').to_lowercase();
    let lc = lc.strip_suffix(".git").unwrap_or(&lc);
    let parts: Vec<&str> = lc.split('/').filter(|s| !s.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// A reinstall writes over the game's own folder, which the library knows for this repository:
/// only while nothing in it says that it now holds another project. Mango's marker and the
/// project's manifest, when they are there, must name the same repository.
pub(super) fn may_reinstall_into(dir: &Path, repo: &str) -> bool {
    let names_another = |named: Option<String>| named.is_some_and(|r| repo_key(&r) != repo_key(repo));
    let marker = fs::read_to_string(dir.join(INSTALL_MARKER)).ok();
    let manifest_repo = fs::read_to_string(dir.join("recomplauncher.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok())
        .and_then(|manifest| manifest.get("repo")?.as_str().map(String::from));
    !names_another(marker) && !names_another(manifest_repo)
}

pub(super) async fn reinstall_game_inner(
    app: &AppHandle,
    game: GameEntry,
) -> Result<GameEntry, String> {
    let safe_id = validate_safe_id(&game.id, "game_id")?;
    let repo = game
        .repo
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .ok_or("Aucun dépôt Git configuré pour ce jeu.")?
        .to_string();
    // Never over a game that works, nor one whose drive is unplugged: checked on the disk now,
    // not as the interface last saw it
    if !files_missing(&game) {
        return Err("REINSTALL_NOT_NEEDED".into());
    }
    // Into the game's own folder only, never a drive root, and only while it is still its own
    let install_dir = PathBuf::from(game.install_dir.trim());
    let parent_there = install_dir.parent().is_some_and(Path::is_dir);
    if !install_dir.is_absolute()
        || install_dir.file_name().is_none()
        || !parent_there
        || !may_reinstall_into(&install_dir, &repo)
    {
        return Err(format!("REINSTALL_DIR_IN_USE|{}", install_dir.display()));
    }

    let release = download_release(app, &game.id, &game.name, &repo, &safe_id).await?;
    backup_saves_before(app, &game, "pre-reinstall", "la réinstallation", 0.72).await?;
    // The game may have been started from its folder during the download
    ensure_game_not_running(app, &game.id)?;
    let release_files = unpack_release(app, &game.id, &game.name, &release, &install_dir, &repo).await?;
    let version = release.info.latest_version.clone();

    let fresh = match scan_single_folder(&install_dir) {
        Some(found) => found,
        None => {
            // Without a manifest only the release knows its version, and its program may have a
            // new name: looked for among the release's own files
            let mut kept = game.clone();
            kept.installed_version = Some(version.clone());
            if !Path::new(&kept.exe_path).is_file() {
                let mut hints = vec![game.name.as_str()];
                if let Some(item) = crate::catalog::find_builtin_by_repo(&repo) {
                    hints.extend([item.project_name.as_str(), item.name.as_str()]);
                }
                if let Some(exe) = find_fallback_exe(&release_files, &hints)
                    .and_then(|p| p.file_name().map(|f| install_dir.join(f)))
                    .filter(|p| p.is_file())
                {
                    kept.exe_path = exe.to_string_lossy().to_string();
                }
            }
            kept
        }
    };
    let reinstalled = persist_merged_game(app, fresh, &game, Some(&version))?;

    emit_progress(
        app,
        &game.id,
        &game.name,
        "done",
        1.0,
        &format!("Réinstallé dans {}", install_dir.display()),
        None,
        true,
        None,
    );
    Ok(reinstalled)
}
