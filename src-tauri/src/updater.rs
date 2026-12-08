use crate::backups;
use crate::config::{app_data_dir, save_library};
use crate::launcher::AppState;
use crate::models::{AdapterKind, CatalogItem, GameEntry, ProgressEvent, UpdateInfo};
use crate::scanner::{is_allowed_game_path, merge_one, path_within, scan_single_folder};
use futures_util::StreamExt;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const MAX_DOWNLOAD_BYTES: u64 = 6 * 1024 * 1024 * 1024; // 6 GiB
const MAX_RELEASE_ZIP_FILES: usize = 40_000;
const MAX_RELEASE_ZIP_BYTES: u64 = 10 * 1024 * 1024 * 1024; // 10 GiB

/// Always removes a temporary `staging/<id>` folder when dropped (success, error, or cancellation).
struct StagingGuard(PathBuf);

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if self.0.exists() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn validate_safe_id(raw: &str, field: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("Identifiant {} invalide.", field));
    }
    Ok(trimmed.to_string())
}

fn is_windows_reserved_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_single_filename(raw: &str, field: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || raw != trimmed
        || trimmed.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
        || is_windows_reserved_device(trimmed)
    {
        return Err(format!("Nom de fichier/dossier {} non autorisé.", field));
    }
    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(format!("Chemin {} invalide.", field)),
    }
}

fn valid_repo_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg.len() <= 100
        && seg != "."
        && seg != ".."
        && seg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn parse_and_validate_repo(repo: &str) -> Result<(String, String), String> {
    let trimmed = repo.trim();
    if let Some(rest) = trimmed.strip_prefix("forgejo:") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() != 3 {
            return Err("Format de dépôt Forgejo invalide (attendu forgejo:hôte/owner/repo).".into());
        }
        let host = parts[0].trim();
        let owner = parts[1].trim();
        let name = parts[2].trim();
        if host.is_empty()
            || host.len() > 120
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
            || !valid_repo_segment(owner)
            || !valid_repo_segment(name)
        {
            return Err("Identifiant de dépôt Forgejo non autorisé.".into());
        }
        Ok((
            format!("https://{}/api/v1/repos/{}/{}/releases/latest", host, owner, name),
            format!("https://{}/{}/{}/releases", host, owner, name),
        ))
    } else {
        let parts: Vec<&str> = trimmed.split('/').collect();
        if parts.len() != 2 || !valid_repo_segment(parts[0]) || !valid_repo_segment(parts[1]) {
            return Err("Identifiant de dépôt GitHub invalide (attendu owner/repo).".into());
        }
        Ok((
            format!("https://api.github.com/repos/{}/{}/releases/latest", parts[0], parts[1]),
            format!("https://github.com/{}/{}/releases", parts[0], parts[1]),
        ))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion {
    nums: Vec<u64>,
    pre: Option<String>,
}

fn parse_version(raw: &str) -> Option<ParsedVersion> {
    let mut s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("unknown") {
        return None;
    }
    // Strip leading prefix like `v`, `V`, `release-`, `totk-v`, `r` up to the first ASCII digit
    if let Some(first_digit) = s.find(|c: char| c.is_ascii_digit()) {
        s = &s[first_digit..];
    } else {
        return None;
    }
    // Strip `+build` metadata or trailing description after whitespace
    let without_build = s.split(['+', ' ']).next().unwrap_or(s);
    let (core_raw, dash_pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };

    let mut nums = Vec::new();
    let mut inline_pre: Option<String> = None;
    let segments: Vec<&str> = core_raw.split('.').collect();
    for (idx, seg) in segments.iter().enumerate() {
        if let Ok(n) = seg.parse::<u64>() {
            nums.push(n);
        } else {
            let rest = segments[idx..].join(".");
            inline_pre = Some(match dash_pre {
                Some(dp) if !dp.is_empty() => format!("{}-{}", rest, dp),
                _ => rest,
            });
            break;
        }
    }
    if nums.is_empty() {
        return None;
    }
    let pre = inline_pre
        .or_else(|| dash_pre.map(|p| p.to_string()))
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());

    Some(ParsedVersion { nums, pre })
}

fn compare_prerelease(cur: &str, lat: &str) -> std::cmp::Ordering {
    let cur_parts: Vec<&str> = cur.split(['.', '-']).filter(|s| !s.is_empty()).collect();
    let lat_parts: Vec<&str> = lat.split(['.', '-']).filter(|s| !s.is_empty()).collect();
    let max_len = cur_parts.len().max(lat_parts.len());
    for i in 0..max_len {
        let Some(cp) = cur_parts.get(i) else {
            return std::cmp::Ordering::Less;
        };
        let Some(lp) = lat_parts.get(i) else {
            return std::cmp::Ordering::Greater;
        };
        let ord = match (cp.parse::<u64>(), lp.parse::<u64>()) {
            (Ok(cn), Ok(ln)) => cn.cmp(&ln),
            _ => cp.to_lowercase().cmp(&lp.to_lowercase()),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    std::cmp::Ordering::Equal
}

fn is_newer(current: Option<&str>, latest: &str) -> bool {
    let lat_trimmed = latest.trim();
    if lat_trimmed.is_empty() || lat_trimmed.eq_ignore_ascii_case("unknown") {
        return false;
    }
    let Some(cur) = current.map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return true;
    };
    let (Some(cv), Some(lv)) = (parse_version(cur), parse_version(lat_trimmed)) else {
        let norm_c = cur.trim_start_matches(['v', 'V']);
        let norm_l = lat_trimmed.trim_start_matches(['v', 'V']);
        return !norm_c.eq_ignore_ascii_case(norm_l);
    };

    let max_len = cv.nums.len().max(lv.nums.len());
    for i in 0..max_len {
        let cn = *cv.nums.get(i).unwrap_or(&0);
        let ln = *lv.nums.get(i).unwrap_or(&0);
        if ln > cn {
            return true;
        }
        if ln < cn {
            return false;
        }
    }

    // Same numeric core: a final release (`pre == None`) is newer than any pre-release (`Some(...)`)
    match (&cv.pre, &lv.pre) {
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(cp), Some(lp)) => compare_prerelease(cp, lp) == std::cmp::Ordering::Less,
        (None, None) => false,
    }
}

fn pick_windows_asset(assets: &[Value]) -> (Option<String>, Option<String>) {
    let mut best_zip: Option<(i32, String, String)> = None;
    let mut best_exe: Option<(i32, String, String)> = None;

    for a in assets {
        let Some(raw_name) = a.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Ok(name) = validate_single_filename(raw_name, "asset") else {
            continue;
        };
        let Some(url) = a.get("browser_download_url").and_then(|v| v.as_str()) else {
            continue;
        };
        if !url.starts_with("https://") {
            continue;
        }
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
        let is_arm64 = lc.contains("arm64") || lc.contains("aarch64");
        if cfg!(target_arch = "x86_64") && is_arm64 {
            continue;
        }
        let arch_bonus = if lc.contains("x86_64")
            || lc.contains("x64")
            || lc.contains("amd64")
            || lc.contains("win64")
        {
            25
        } else {
            0
        };

        if lc.ends_with(".zip") {
            let mut score = 10 + arch_bonus;
            if lc.contains("windows") || lc.contains("win64") || lc.contains("win") {
                score += 50;
            }
            if lc.contains("setup") {
                score += 20;
            }
            if best_zip.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_zip = Some((score, url.to_string(), name));
            }
        } else if lc.ends_with(".exe") {
            let mut score = 10 + arch_bonus;
            if lc.contains("launcher") || lc.contains("setup") {
                score += 30;
            }
            if lc.contains("windows") || lc.contains("win") {
                score += 20;
            }
            if best_exe.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best_exe = Some((score, url.to_string(), name));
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

pub async fn fetch_latest_release(
    repo: &str,
    current_version: Option<&str>,
) -> Result<UpdateInfo, String> {
    let (api_url, fallback_web) = parse_and_validate_repo(repo)?;
    let validated_api = crate::net::validate_public_https_url(&api_url).await?;
    let client = crate::net::http_client(25)?;

    let resp = client
        .get(validated_api)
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
        .filter(|u| u.starts_with("https://"))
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
    let validated_url = crate::net::validate_public_https_url(url).await?;
    let client = crate::net::http_client(30 * 60)?;

    let resp = client
        .get(validated_url)
        .send()
        .await
        .map_err(|e| format!("Échec téléchargement: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Erreur HTTP téléchargement: {}", e))?;

    let total = resp.content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD_BYTES {
        return Err("Fichier distant refusé : taille supérieure à la limite autorisée.".into());
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();

    loop {
        let next_chunk = tokio::time::timeout(Duration::from_secs(60), stream.next())
            .await
            .map_err(|_| "Téléchargement interrompu : délai d'attente réseau dépassé.".to_string())?;
        let Some(chunk) = next_chunk else {
            break;
        };
        let bytes = chunk.map_err(|e| format!("Flux interrompu: {}", e))?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        if downloaded > MAX_DOWNLOAD_BYTES {
            return Err("Téléchargement interrompu : taille maximale dépassée.".into());
        }
        file.write_all(&bytes).await.map_err(|e| e.to_string())?;

        if last_emit.elapsed().as_millis() >= 180 {
            last_emit = std::time::Instant::now();
            let ratio = if total > 0 {
                (downloaded as f64 / total as f64).clamp(0.0, 1.0)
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
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Unpacks a `.zip` archive into `extract_dir` and returns the effective release root
/// (auto-unwrapping a single top-level directory such as `TotK-Setup-0.5.2-windows/`).
fn extract_zip_clean(zip_path: &Path, extract_dir: &Path) -> Result<PathBuf, String> {
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(extract_dir);
    }
    fs::create_dir_all(extract_dir).map_err(|e| e.to_string())?;

    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide: {}", e))?;
    if archive.len() > MAX_RELEASE_ZIP_FILES {
        return Err(format!(
            "Archive ZIP refusée : trop de fichiers ({} > {}).",
            archive.len(),
            MAX_RELEASE_ZIP_FILES
        ));
    }

    let mut total_written: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        if entry.is_symlink() {
            continue;
        }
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
            let remaining = MAX_RELEASE_ZIP_BYTES.saturating_sub(total_written);
            let mut limited = entry.take(remaining.saturating_add(1));
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
            total_written = total_written.saturating_add(n);
            if total_written > MAX_RELEASE_ZIP_BYTES {
                return Err("Archive ZIP refusée : taille décompressée maximale dépassée.".into());
            }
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

fn should_preserve_existing_user_file(target: &Path) -> bool {
    if !target.is_file() {
        return false;
    }
    let ext_is_ini = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("ini"))
        .unwrap_or(false);
    if ext_is_ini {
        return true;
    }
    target
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.to_lowercase().ends_with("-install.json"))
        .unwrap_or(false)
}

/// Copies all files from `src_root` into `dst_root`, preserving user game/save/config directories and `.ini` files.
fn overlay_release(src_root: &Path, dst_root: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_root).map_err(|e| e.to_string())?;
    let preserved_dirs = [
        "game",
        "exefs",
        "romfs",
        "extracted",
        "profile",
        "save",
        "saves",
        "mods",
        "logs",
        "shader-cache",
    ];

    for entry in walkdir::WalkDir::new(src_root)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.path_is_symlink() {
            continue;
        }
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
            if should_preserve_existing_user_file(&target) {
                continue;
            }
            if let Some(p) = target.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            if let Ok(meta) = fs::metadata(&target) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(&target, perms);
                }
            }
            fs::copy(entry.path(), &target)
                .map_err(|e| format!("Copie échouée ({}) : {}", target.display(), e))?;
        }
    }
    Ok(())
}

/// Decodes a line from a Windows child process without aborting on non-UTF-8 CP850/CP1252 bytes.
fn decode_console_line(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        s.trim().to_string()
    } else {
        String::from_utf8_lossy(bytes).trim().to_string()
    }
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
    if !is_allowed_game_path(program, cwd) {
        return Err(format!(
            "Programme de préparation hors du dossier d'installation refusé : {}",
            program.display()
        ));
    }

    // Invoke `Command::new(program)` directly even for `.cmd`/`.bat` so Rust's native Windows
    // batch-argument escaping (`cmd.exe /d /s /c` with outer quotes & metacharacter protection) applies.
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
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
            let mut reader = BufReader::new(out);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = decode_console_line(&raw);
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
            let mut reader = BufReader::new(err);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = decode_console_line(&raw);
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

fn expand_runtime_templates(raw: &str, install: &Path, data: &Path) -> String {
    let local = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .to_string_lossy()
        .to_string();
    raw.replace("{install}", &install.to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
        .replace("{local}", &local)
}

/// Substitutes `{game}` and `{input:<id>}` placeholders across an argument list.
/// When a referenced input is empty, omits that argument — and pops its preceding `--flag`
/// ONLY when the placeholder was passed as a separate value token (not `--flag={input:x}`).
fn substitute_prepare_args(
    raw_args: &[String],
    inputs: &HashMap<String, String>,
    install: &Path,
    data: &Path,
) -> Vec<String> {
    let mut final_args: Vec<String> = Vec::new();

    for raw_arg in raw_args {
        let mut current = expand_runtime_templates(raw_arg, install, data);
        let mut omitted = false;

        if current.contains("{game}") {
            let val = inputs.get("game").map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                omitted = true;
            } else {
                current = current.replace("{game}", val);
            }
        }

        while !omitted {
            let Some(start) = current.find("{input:") else {
                break;
            };
            let Some(rel_end) = current[start..].find('}') else {
                break;
            };
            let end = start + rel_end;
            let id = &current[start + 7..end];
            let val = inputs.get(id).map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                omitted = true;
            } else {
                let token = current[start..=end].to_string();
                current = current.replace(&token, val);
            }
        }

        if omitted {
            if !raw_arg.starts_with('-')
                && final_args
                    .last()
                    .map(|prev| prev.starts_with('-') && !prev.contains('='))
                    .unwrap_or(false)
            {
                final_args.pop();
            }
            continue;
        }

        final_args.push(current);
    }

    final_args
}

fn ensure_game_not_running(app: &AppHandle, game_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let running = state
        .running
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if running.contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    Ok(())
}

fn persist_merged_game(
    app: &AppHandle,
    fresh: GameEntry,
    fallback_prev: &GameEntry,
    fallback_version: Option<&str>,
) -> Result<GameEntry, String> {
    let state = app.state::<AppState>();
    let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
    let slot_idx = lib.iter().position(|g| g.id == fallback_prev.id);
    let prev = slot_idx
        .map(|i| lib[i].clone())
        .unwrap_or_else(|| fallback_prev.clone());

    let mut merged = merge_one(fresh, Some(prev));
    merged.id = fallback_prev.id.clone();
    merged.offline = false;
    if merged.installed_version.is_none() {
        if let Some(v) = fallback_version {
            merged.installed_version = Some(v.to_string());
        }
    }

    if let Some(i) = slot_idx {
        lib[i] = merged.clone();
    } else {
        lib.push(merged.clone());
    }
    save_library(&lib)?;
    Ok(merged)
}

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

async fn run_game_update_inner(app: &AppHandle, game: GameEntry) -> Result<GameEntry, String> {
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
    if game.saves_dir.is_some() {
        emit_progress(
            app,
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
        .await
        .map_err(|e| e.to_string())?;

        match backup_res {
            Ok(b_info) => {
                emit_progress(
                    app,
                    &game.id,
                    &game.name,
                    "backup",
                    0.32,
                    "Backup automatique créé",
                    Some(format!("Backup sauvegardes : {}", b_info.filename)),
                    false,
                    None,
                );
            }
            Err(e) if e == "NO_SAVE_FILES" || e == "NO_SAVES_DIR" => {}
            Err(e) => {
                return Err(format!(
                    "Mise à jour annulée : impossible de sauvegarder le profil avant MAJ ({})",
                    e
                ));
            }
        }
    }

    // Re-check right before writing into install_dir in case the game was launched during download
    ensure_game_not_running(app, &game.id)?;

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
    } else if asset_name.to_lowercase().ends_with(".exe") {
        let target = install_dir.join(&asset_name);
        fs::copy(&archive_path, &target).map_err(|e| e.to_string())?;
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
                    &install_dir,
                    0.40,
                    0.96,
                )
                .await?;
            }
        }
        AdapterKind::MkwRecomp | AdapterKind::OdysseyRecomp | AdapterKind::RecompManifest => {
            if let Some(updated_scan) = scan_single_folder(&install_dir) {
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

    let fresh = scan_single_folder(&install_dir).unwrap_or_else(|| game.clone());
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

fn find_fallback_exe(dir: &Path, asset_name: &str) -> PathBuf {
    let direct = dir.join(asset_name);
    if asset_name.to_lowercase().ends_with(".exe") && direct.is_file() {
        return direct;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        let mut exes: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.eq_ignore_ascii_case("exe"))
                        .unwrap_or(false)
            })
            .collect();
        exes.sort();
        if let Some(first) = exes.into_iter().next() {
            return first;
        }
    }
    direct
}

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

async fn install_catalog_project_inner(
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

    let mut entry = scan_single_folder(&target_dir).unwrap_or_else(|| {
        let fallback_exe = find_fallback_exe(&target_dir, &asset_name);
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
            manual: true,
            hidden: false,
            use_global_graphics: true,
            offline: false,
        }
    });
    if entry.installed_version.is_none() {
        entry.installed_version = Some(info.latest_version.clone());
    }
    if entry.repo.is_none() {
        entry.repo = Some(item.repo.clone());
    }

    let entry = {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = lib.iter_mut().find(|g| g.id == entry.id) {
            let merged = merge_one(entry.clone(), Some(slot.clone()));
            *slot = merged.clone();
            save_library(&lib)?;
            merged
        } else {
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

/// Runs a game's `prepare` pipeline interactively with user-selected dump paths and build options.
pub async fn run_prepare_wizard(
    app: AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();
    let res = run_prepare_wizard_inner(&app, game, inputs, option_ids).await;
    if let Err(ref e) = res {
        emit_progress(&app, &gid, &gname, "error", 1.0, e, None, true, Some(e.clone()));
    }
    res
}

async fn run_prepare_wizard_inner(
    app: &AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let prog_rel = game
        .prepare_program
        .as_deref()
        .ok_or("Aucun programme de préparation défini pour ce jeu.")?;
    let install_dir = PathBuf::from(&game.install_dir);
    let data_dir = PathBuf::from(&game.data_dir);
    let prog_path = if Path::new(prog_rel).is_absolute() {
        PathBuf::from(prog_rel)
    } else {
        install_dir.join(prog_rel)
    };
    if !is_allowed_game_path(&prog_path, &install_dir) {
        return Err(format!(
            "Programme de préparation hors du dossier du jeu refusé : {}",
            prog_path.display()
        ));
    }
    if !prog_path.is_file() {
        return Err(format!(
            "Outil de préparation introuvable : {}",
            prog_path.display()
        ));
    }

    // Validate required inputs and verify file/folder existence according to `PrepareInputSpec`
    for spec in &game.prepare_inputs {
        let val = inputs.get(&spec.id).map(|s| s.trim()).unwrap_or("");
        if val.is_empty() {
            if !spec.optional {
                return Err(format!("Entrée obligatoire manquante : {}", spec.label));
            }
            continue;
        }
        if val.contains(['\r', '\n', '\0']) {
            return Err(format!("Chemin invalide pour « {} ».", spec.label));
        }
        let p = Path::new(val);
        if spec.accepts_file && spec.accepts_folder {
            if !p.is_file() && !p.is_dir() {
                return Err(format!("Chemin introuvable pour « {} » : {}", spec.label, val));
            }
        } else if spec.accepts_folder {
            if !p.is_dir() {
                return Err(format!("Dossier introuvable pour « {} » : {}", spec.label, val));
            }
        } else if !p.is_file() {
            return Err(format!("Fichier introuvable pour « {} » : {}", spec.label, val));
        }
    }

    let mut final_args = substitute_prepare_args(&game.prepare_args, &inputs, &install_dir, &data_dir);

    // Append checked build options (DLSS, FSR 4, etc.) with template expansion
    for opt in &game.prepare_options {
        if option_ids.iter().any(|id| id == &opt.id) {
            let expanded_opt = substitute_prepare_args(&opt.args, &inputs, &install_dir, &data_dir);
            final_args.extend(expanded_opt);
        }
    }

    emit_progress(
        app,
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
        app,
        &game.id,
        &game.name,
        &prog_path,
        &final_args,
        &install_dir,
        0.05,
        0.96,
    )
    .await?;

    let fresh = scan_single_folder(&install_dir).unwrap_or_else(|| game.clone());
    let updated = persist_merged_game(app, fresh, &game, game.installed_version.as_deref())?;

    emit_progress(
        app,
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
