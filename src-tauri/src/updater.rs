use crate::backups;
use crate::config::{app_data_dir, save_library};
use crate::launcher::AppState;
use crate::models::{AdapterKind, CatalogItem, GameEntry, ProgressEvent, UpdateInfo};
use crate::scanner::scan_single_folder;
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

fn normalize_semver(raw: &str) -> Vec<u64> {
    let cleaned = raw
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V');
    let base = cleaned
        .split(['+', '-', ' '])
        .next()
        .unwrap_or(cleaned);
    base.split('.')
        .filter_map(|p| p.parse::<u64>().ok())
        .collect()
}

fn is_newer(current: Option<&str>, latest: &str) -> bool {
    let Some(cur) = current else {
        return true;
    };
    let c_parts = normalize_semver(cur);
    let l_parts = normalize_semver(latest);
    if c_parts.is_empty() || l_parts.is_empty() {
        return cur.trim().trim_start_matches('v') != latest.trim().trim_start_matches('v');
    }
    let max_len = c_parts.len().max(l_parts.len());
    for i in 0..max_len {
        let cv = *c_parts.get(i).unwrap_or(&0);
        let lv = *l_parts.get(i).unwrap_or(&0);
        if lv > cv {
            return true;
        }
        if lv < cv {
            return false;
        }
    }
    false
}

fn pick_windows_asset(assets: &[Value]) -> (Option<String>, Option<String>) {
    let mut best_zip: Option<(i32, String, String)> = None;
    let mut best_exe: Option<(i32, String, String)> = None;

    for a in assets {
        let Some(name) = a.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(url) = a.get("browser_download_url").and_then(|v| v.as_str()) else {
            continue;
        };
        let lc = name.to_lowercase();
        if lc.contains("linux")
            || lc.contains("macos")
            || lc.contains("darwin")
            || lc.contains("appimage")
            || lc.ends_with(".tar.gz")
            || lc.ends_with(".dmg")
            || lc.ends_with(".deb")
            || lc.ends_with(".sha256")
            || lc.ends_with(".txt")
        {
            continue;
        }
        if lc.ends_with(".zip") {
            let mut score = 10;
            if lc.contains("windows") || lc.contains("win64") || lc.contains("win") {
                score += 50;
            }
            if lc.contains("setup") {
                score += 20;
            }
            if best_zip.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_zip = Some((score, url.to_string(), name.to_string()));
            }
        } else if lc.ends_with(".exe") {
            let mut score = 10;
            if lc.contains("launcher") || lc.contains("setup") {
                score += 30;
            }
            if lc.contains("windows") || lc.contains("win") {
                score += 20;
            }
            if best_exe.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_exe = Some((score, url.to_string(), name.to_string()));
            }
        }
    }

    if let Some((_, url, name)) = best_zip {
        (Some(url), Some(name))
    } else if let Some((_, url, name)) = best_exe {
        (Some(url), Some(name))
    } else {
        (None, None)
    }
}

pub async fn fetch_latest_release(repo: &str, current_version: Option<&str>) -> Result<UpdateInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("Mango-Recomp-Launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let (api_url, fallback_web) = if let Some(rest) = repo.strip_prefix("forgejo:") {
        let mut parts = rest.splitn(2, '/');
        let host = parts.next().unwrap_or("git.magicbean.dev");
        let slug = parts.next().unwrap_or("");
        (
            format!("https://{}/api/v1/repos/{}/releases/latest", host, slug),
            format!("https://{}/{}/releases", host, slug),
        )
    } else {
        (
            format!("https://api.github.com/repos/{}/releases/latest", repo),
            format!("https://github.com/{}/releases", repo),
        )
    };

    let resp = client
        .get(&api_url)
        .send()
        .await
        .map_err(|e| format!("Requête réseau échouée: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("API {} a retourné HTTP {}", repo, resp.status()));
    }

    let json: Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let release_name = json
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag)
        .to_string();
    let published_at = json
        .get("published_at")
        .or_else(|| json.get("created_at"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(&fallback_web)
        .to_string();

    let empty = Vec::new();
    let assets = json
        .get("assets")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let (download_url, asset_name) = pick_windows_asset(assets);

    let has_update = is_newer(current_version, &tag);

    Ok(UpdateInfo {
        current_version: current_version.map(|s| s.to_string()),
        latest_version: tag,
        release_name,
        published_at,
        release_url,
        download_url,
        asset_name,
        has_update,
    })
}

fn emit_progress(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    stage: &str,
    progress: f64,
    message: &str,
    log_line: Option<String>,
    done: bool,
    error: Option<String>,
) {
    let _ = app.emit(
        "update-progress",
        ProgressEvent {
            game_id: game_id.to_string(),
            title: title.to_string(),
            stage: stage.to_string(),
            progress: progress.clamp(0.0, 1.0),
            message: message.to_string(),
            log_line,
            done,
            error,
        },
    );
}

async fn download_file(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    url: &str,
    dest: &Path,
    start_p: f64,
    end_p: f64,
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("Mango-Recomp-Launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Échec téléchargement: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Erreur HTTP téléchargement: {}", e))?;

    let total = resp.content_length().unwrap_or(0);
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Flux interrompu: {}", e))?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        downloaded += bytes.len() as u64;

        if last_emit.elapsed().as_millis() >= 180 {
            last_emit = std::time::Instant::now();
            let ratio = if total > 0 {
                (downloaded as f64) / (total as f64)
            } else {
                0.5
            };
            let p = start_p + (end_p - start_p) * ratio;
            let mb = downloaded as f64 / (1024.0 * 1024.0);
            let msg = if total > 0 {
                format!(
                    "Téléchargement : {:.1} / {:.1} Mo",
                    mb,
                    total as f64 / (1024.0 * 1024.0)
                )
            } else {
                format!("Téléchargement : {:.1} Mo", mb)
            };
            emit_progress(app, game_id, title, "download", p, &msg, None, false, None);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    Ok(())
}

/// Unpacks a `.zip` archive into `extract_dir` and returns the effective release root
/// (auto-unwrapping a single top-level directory such as `TotK-Setup-0.5.2-windows/` or `DKB-Setup/`).
fn extract_zip_clean(zip_path: &Path, extract_dir: &Path) -> Result<PathBuf, String> {
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(extract_dir);
    }
    fs::create_dir_all(extract_dir).map_err(|e| e.to_string())?;

    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide: {}", e))?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = extract_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }

    // Check if zip has a single top-level directory
    let top_entries: Vec<PathBuf> = fs::read_dir(extract_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .collect();
    if top_entries.len() == 1 && top_entries[0].is_dir() {
        Ok(top_entries[0].clone())
    } else {
        Ok(extract_dir.to_path_buf())
    }
}

/// Copies all files from `src_root` into `dst_root`, preserving user game/save/config directories.
fn overlay_release(src_root: &Path, dst_root: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_root).map_err(|e| e.to_string())?;
    let preserved_dirs = [
        "game",
        "exefs",
        "romfs",
        "profile",
        "save",
        "saves",
        "mods",
        "logs",
        "shader-cache",
    ];

    for entry in walkdir::WalkDir::new(src_root).into_iter().flatten() {
        let rel = match entry.path().strip_prefix(src_root) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        if let Some(first) = rel.components().next() {
            let first_lc = first.as_os_str().to_string_lossy().to_lowercase();
            if preserved_dirs.contains(&first_lc.as_str()) && dst_root.join(first).exists() {
                continue;
            }
        }
        let target = dst_root.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if entry.file_type().is_file() {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Copie échouée ({}) : {}", target.display(), e))?;
        }
    }
    Ok(())
}

async fn run_prepare_stream(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    program: &Path,
    args: &[String],
    cwd: &Path,
    start_p: f64,
    end_p: f64,
) -> Result<(), String> {
    let mut cmd = if program
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("cmd") || s.eq_ignore_ascii_case("bat"))
        .unwrap_or(false)
    {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(program).args(args);
        c
    } else {
        let mut c = Command::new(program);
        c.args(args);
        c
    };

    cmd.current_dir(cwd)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        // Hide console flash when running headless prepare steps
        cmd.creation_flags(0x08000000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Impossible de lancer {} : {}", program.display(), e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let app_out = app.clone();
    let gid_out = game_id.to_string();
    let title_out = title.to_string();

    let stdout_task = tokio::spawn(async move {
        let mut last_lines = Vec::new();
        if let Some(out) = stdout {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim().to_string();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(rest) = trimmed.strip_prefix("progress ") {
                    let mut parts = rest.splitn(2, ' ');
                    let frac = parts
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let msg = parts.next().unwrap_or("Mise à jour en cours...").trim();
                    let p = start_p + (end_p - start_p) * frac.clamp(0.0, 1.0);
                    emit_progress(
                        &app_out,
                        &gid_out,
                        &title_out,
                        "build",
                        p,
                        msg,
                        Some(trimmed.clone()),
                        false,
                        None,
                    );
                } else {
                    emit_progress(
                        &app_out,
                        &gid_out,
                        &title_out,
                        "build",
                        start_p,
                        &trimmed,
                        Some(trimmed.clone()),
                        false,
                        None,
                    );
                }
                last_lines.push(trimmed);
                if last_lines.len() > 15 {
                    last_lines.remove(0);
                }
            }
        }
        last_lines
    });

    let app_err = app.clone();
    let gid_err = game_id.to_string();
    let title_err = title.to_string();
    let stderr_task = tokio::spawn(async move {
        let mut errs = Vec::new();
        if let Some(err) = stderr {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim().to_string();
                if !trimmed.is_empty() {
                    emit_progress(
                        &app_err,
                        &gid_err,
                        &title_err,
                        "build",
                        start_p,
                        "Exécution du pipeline...",
                        Some(trimmed.clone()),
                        false,
                        None,
                    );
                    errs.push(trimmed);
                    if errs.len() > 15 {
                        errs.remove(0);
                    }
                }
            }
        }
        errs
    });

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let out_tail = stdout_task.await.unwrap_or_default();
    let err_tail = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let detail = if !err_tail.is_empty() {
            err_tail.join(" | ")
        } else if !out_tail.is_empty() {
            out_tail.join(" | ")
        } else {
            format!("Code de sortie {}", status)
        };
        return Err(format!("Le pipeline a échoué : {}", detail));
    }
    Ok(())
}

/// Runs the end-to-end update pipeline for an installed game.
pub async fn run_game_update(app: AppHandle, game: GameEntry) -> Result<GameEntry, String> {
    let repo = game
        .repo
        .as_deref()
        .ok_or("Aucun dépôt Git configuré pour ce jeu.")?;

    emit_progress(
        &app,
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
    let asset_name = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());

    let staging_root = app_data_dir().join("staging").join(&game.id);
    let _ = fs::create_dir_all(&staging_root);
    let archive_path = staging_root.join(&asset_name);

    download_file(
        &app,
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
    if game.saves_dir.is_some() {
        emit_progress(
            &app,
            &game.id,
            &game.name,
            "backup",
            0.31,
            "Sauvegarde automatique du profil avant mise à jour...",
            None,
            false,
            None,
        );
        let g_clone = game.clone();
        let backup_res = tokio::task::spawn_blocking(move || {
            backups::create_save_backup(&g_clone, Some("pre-update"), true)
        })
        .await;
        if let Ok(Ok(info)) = backup_res {
            emit_progress(
                &app,
                &game.id,
                &game.name,
                "backup",
                0.32,
                "Backup automatique créé",
                Some(format!("Backup sauvegardes : {}", info.filename)),
                false,
                None,
            );
        }
    }

    if asset_name.to_lowercase().ends_with(".zip") {
        emit_progress(
            &app,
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
            &app,
            &game.id,
            &game.name,
            "overlay",
            0.38,
            "Application des nouveaux fichiers (sauvegardes et dumps conservés)...",
            None,
            false,
            None,
        );
        let ur = unpacked_root.clone();
        let idir = install_dir.clone();
        tokio::task::spawn_blocking(move || overlay_release(&ur, &idir))
            .await
            .map_err(|e| e.to_string())??;
    } else if asset_name.to_lowercase().ends_with(".exe") {
        // Standalone launcher executable (e.g. LongshotLauncher.exe)
        let target = install_dir.join(&asset_name);
        fs::copy(&archive_path, &target).map_err(|e| e.to_string())?;
    }

    // Run adapter-specific headless rebuild step
    match game.adapter {
        AdapterKind::TotkRecomp => {
            let cmd_path = install_dir.join("recomplauncher.cmd");
            if cmd_path.is_file() && install_dir.join("game").join("totk-install.json").is_file() {
                let args = vec!["--launcher-prepare".into(), "--dlss".into()];
                run_prepare_stream(&app, &game.id, &game.name, &cmd_path, &args, &install_dir, 0.40, 0.96)
                    .await?;
            }
        }
        AdapterKind::DkbRecomp => {
            let py = install_dir.join("python").join("python.exe");
            let game_dir = install_dir.join("game");
            if py.is_file() && game_dir.join("dkb-install.json").is_file() {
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
                    "12".into(),
                    "--no-update-check".into(),
                ];
                run_prepare_stream(&app, &game.id, &game.name, &py, &args, &install_dir, 0.40, 0.96)
                    .await?;
            }
        }
        AdapterKind::MkwRecomp | AdapterKind::OdysseyRecomp | AdapterKind::RecompManifest => {
            // Re-read recomplauncher.json after overlay to pick up updated prepare args
            if let Some(updated_scan) = scan_single_folder(&install_dir) {
                if let Some(prog) = updated_scan.prepare_program {
                    let prog_path = install_dir.join(&prog);
                    let filtered_args: Vec<String> = updated_scan
                        .prepare_args
                        .into_iter()
                        .filter(|a| !a.contains("{input:") && !a.contains("{game}"))
                        .collect();
                    if prog_path.is_file() {
                        run_prepare_stream(
                            &app,
                            &game.id,
                            &game.name,
                            &prog_path,
                            &filtered_args,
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

    let _ = fs::remove_dir_all(&staging_root);

    // Rescan updated game metadata & preserve user fields
    let mut updated = scan_single_folder(&install_dir).unwrap_or_else(|| game.clone());
    updated.id = game.id.clone();
    updated.playtime_seconds = game.playtime_seconds;
    updated.last_played = game.last_played.clone();
    if updated.installed_version.is_none() {
        updated.installed_version = Some(info.latest_version.clone());
    }
    if let Some(c) = game.cover_path {
        if Path::new(&c).is_file() {
            updated.cover_path = Some(c);
        }
    }
    if let Some(i) = game.icon_path {
        if Path::new(&i).is_file() {
            updated.icon_path = Some(i);
        }
    }

    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().map_err(|e| e.to_string())?;
        if let Some(slot) = lib.iter_mut().find(|g| g.id == updated.id) {
            *slot = updated.clone();
        } else {
            lib.push(updated.clone());
        }
        let _ = save_library(&lib);
    }

    emit_progress(
        &app,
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

/// Downloads & unpacks a fresh catalog project into the target install folder, then registers it in Mango.
pub async fn install_catalog_project(
    app: AppHandle,
    item: CatalogItem,
    install_parent_dir: String,
) -> Result<GameEntry, String> {
    let target_dir = PathBuf::from(&install_parent_dir).join(&item.default_folder_name);

    emit_progress(
        &app,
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
    let download_url = info
        .download_url
        .clone()
        .ok_or("Aucune archive Windows précompilée trouvée sur la dernière release (consulte le dépôt GitHub).")?;
    let asset_name = info
        .asset_name
        .clone()
        .unwrap_or_else(|| "release.zip".into());

    let staging_root = app_data_dir().join("staging").join(&item.id);
    let _ = fs::create_dir_all(&staging_root);
    let archive_path = staging_root.join(&asset_name);

    download_file(
        &app,
        &item.id,
        &item.name,
        &download_url,
        &archive_path,
        0.08,
        0.70,
    )
    .await?;

    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;

    if asset_name.to_lowercase().ends_with(".zip") {
        emit_progress(
            &app,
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

    let _ = fs::remove_dir_all(&staging_root);

    let entry = scan_single_folder(&target_dir).unwrap_or_else(|| GameEntry {
        id: format!("cat-{}", item.id),
        name: item.name.clone(),
        platform: item.platform.clone(),
        adapter: item.adapter.clone(),
        install_dir: target_dir.to_string_lossy().to_string(),
        data_dir: target_dir.to_string_lossy().to_string(),
        exe_path: target_dir.join(&asset_name).to_string_lossy().to_string(),
        launch_args: Vec::new(),
        launch_env: std::collections::HashMap::new(),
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
        manual: true,
        hidden: false,
        use_global_graphics: true,
        offline: false,
    });

    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().map_err(|e| e.to_string())?;
        if let Some(slot) = lib.iter_mut().find(|g| g.id == entry.id) {
            *slot = entry.clone();
        } else {
            lib.push(entry.clone());
        }
        let _ = save_library(&lib);
    }

    emit_progress(
        &app,
        &item.id,
        &item.name,
        "done",
        1.0,
        &format!("Installé dans {} (lance le Setup si c'est une première installation)", target_dir.display()),
        None,
        true,
        None,
    );

    Ok(entry)
}

/// Runs a game's `prepare` pipeline interactively with user-selected dump paths and build options
/// (e.g. HeyListen, newly downloaded Catalog projects, or manual rebuilds).
pub async fn run_prepare_wizard(
    app: AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let prog_rel = game
        .prepare_program
        .as_deref()
        .ok_or("Aucun programme de préparation défini pour ce jeu.")?;
    let install_dir = PathBuf::from(&game.install_dir);
    let prog_path = if Path::new(prog_rel).is_absolute() {
        PathBuf::from(prog_rel)
    } else {
        install_dir.join(prog_rel)
    };
    if !prog_path.is_file() {
        return Err(format!("Outil de préparation introuvable : {}", prog_path.display()));
    }

    // Substitute {input:<id>} and {game} tokens, omitting flags tied to empty optional inputs
    let mut final_args: Vec<String> = Vec::new();
    for raw_arg in &game.prepare_args {
        if raw_arg.contains("{game}") {
            let val = inputs.get("game").map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                if final_args
                    .last()
                    .map(|prev| prev.starts_with('-') && !prev.contains('='))
                    .unwrap_or(false)
                {
                    final_args.pop();
                }
                continue;
            }
            final_args.push(raw_arg.replace("{game}", val));
            continue;
        }

        if let Some(start) = raw_arg.find("{input:") {
            if let Some(rel_end) = raw_arg[start..].find('}') {
                let end = start + rel_end;
                let id = &raw_arg[start + 7..end];
                let token = &raw_arg[start..=end];
                let val = inputs.get(id).map(|s| s.trim()).unwrap_or("");
                if val.is_empty() {
                    if final_args
                        .last()
                        .map(|prev| prev.starts_with('-') && !prev.contains('='))
                        .unwrap_or(false)
                    {
                        final_args.pop();
                    }
                    continue;
                }
                final_args.push(raw_arg.replace(token, val));
                continue;
            }
        }

        final_args.push(raw_arg.clone());
    }

    // Append checked build options (DLSS, FSR 4, etc.)
    for opt in &game.prepare_options {
        if option_ids.iter().any(|id| id == &opt.id) {
            for a in &opt.args {
                final_args.push(a.clone());
            }
        }
    }

    emit_progress(
        &app,
        &game.id,
        &game.name,
        "build",
        0.04,
        game.prepare_label
            .as_deref()
            .unwrap_or("Préparation du jeu en cours..."),
        Some(format!("{} {}", prog_rel, final_args.join(" "))),
        false,
        None,
    );

    run_prepare_stream(
        &app,
        &game.id,
        &game.name,
        &prog_path,
        &final_args,
        &install_dir,
        0.05,
        0.96,
    )
    .await?;

    // Rescan so `needs_prepare`, `ini_path`, `saves_dir`, etc. reflect the freshly prepared game
    let mut updated = scan_single_folder(&install_dir).unwrap_or_else(|| game.clone());
    updated.id = game.id.clone();
    updated.playtime_seconds = game.playtime_seconds;
    updated.last_played = game.last_played.clone();
    updated.use_global_graphics = game.use_global_graphics;
    if let Some(c) = game.cover_path {
        if Path::new(&c).is_file() {
            updated.cover_path = Some(c);
        }
    }
    if let Some(i) = game.icon_path {
        if Path::new(&i).is_file() {
            updated.icon_path = Some(i);
        }
    }

    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().map_err(|e| e.to_string())?;
        if let Some(slot) = lib.iter_mut().find(|g| g.id == updated.id) {
            *slot = updated.clone();
        } else {
            lib.push(updated.clone());
        }
        let _ = save_library(&lib);
    }

    emit_progress(
        &app,
        &game.id,
        &game.name,
        "done",
        1.0,
        "Préparation terminée — prêt à jouer !",
        None,
        true,
        None,
    );

    Ok(updated)
}
