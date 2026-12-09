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

/// How many recent releases are read when a project has no usable "latest" release.
const RELEASE_PAGE: usize = 30;

struct ReleaseEndpoints {
    /// The newest stable release, as GitHub/Forgejo define "latest".
    latest: String,
    /// Recent releases of every kind, prereleases included.
    list: String,
    /// Human-facing releases page, used when a release has no `html_url`.
    web: String,
}

fn parse_and_validate_repo(repo: &str) -> Result<ReleaseEndpoints, String> {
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
        let api = format!("https://{}/api/v1/repos/{}/{}", host, owner, name);
        Ok(ReleaseEndpoints {
            latest: format!("{}/releases/latest", api),
            list: format!("{}/releases?limit={}", api, RELEASE_PAGE),
            web: format!("https://{}/{}/{}/releases", host, owner, name),
        })
    } else {
        let parts: Vec<&str> = trimmed.split('/').collect();
        if parts.len() != 2 || !valid_repo_segment(parts[0]) || !valid_repo_segment(parts[1]) {
            return Err("Identifiant de dépôt GitHub invalide (attendu owner/repo).".into());
        }
        let api = format!("https://api.github.com/repos/{}/{}", parts[0], parts[1]);
        Ok(ReleaseEndpoints {
            latest: format!("{}/releases/latest", api),
            list: format!("{}/releases?per_page={}", api, RELEASE_PAGE),
            web: format!("https://github.com/{}/{}/releases", parts[0], parts[1]),
        })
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

pub(crate) fn is_newer(current: Option<&str>, latest: &str) -> bool {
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

/// What the update check reports for a game already on the latest stable release, known from
/// the project's public release page (no API request).
pub(crate) fn up_to_date_info(
    repo: &str,
    current: &str,
    tag: &str,
    published_at: Option<String>,
) -> UpdateInfo {
    UpdateInfo {
        current_version: Some(current.to_string()),
        latest_version: tag.to_string(),
        release_name: tag.to_string(),
        published_at: published_at.unwrap_or_default(),
        release_url: format!("https://github.com/{}/releases/tag/{}", repo, tag),
        download_url: None,
        asset_name: None,
        has_update: false,
        prerelease: false,
    }
}

/// The release file Mango downloads to install or update a game.
pub(crate) struct ReleaseAsset {
    pub(crate) url: String,
    pub(crate) name: String,
}

/// Ranks a release file as the Windows build of the game. `None` when it can never be one:
/// another OS, source code, debug symbols, a Steam Deck plugin, checksums or an ARM build.
fn score_windows_asset(name: &str, cpu_has_avx2: bool) -> Option<i32> {
    let lc = name.to_lowercase();
    let is_zip = lc.ends_with(".zip");
    if !is_zip && !lc.ends_with(".exe") {
        return None;
    }
    if ["linux", "macos", "darwin", "appimage", "android"]
        .iter()
        .any(|os| lc.contains(os))
    {
        return None;
    }
    let tokens: Vec<&str> = lc
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let has = |words: &[&str]| tokens.iter().any(|t| words.contains(t));
    if has(&["src", "source", "sources", "symbols", "pdb", "dbgsym", "decky"]) {
        return None;
    }
    if cfg!(target_arch = "x86_64") && has(&["arm64", "aarch64"]) {
        return None;
    }

    // A full zip package beats a bare .exe, which is usually a setup program or a small stub.
    let mut score = if is_zip { 100 } else { 40 };
    if lc.contains("win") {
        score += if is_zip { 50 } else { 20 };
    }
    if lc.contains("x86_64") || lc.contains("x64") || lc.contains("amd64") || lc.contains("win64") {
        score += 25;
    }
    if is_zip && has(&["setup"]) {
        score += 20;
    }
    if !is_zip && (lc.contains("launcher") || has(&["setup"])) {
        score += 30;
    }
    // Partial packages (updaters, patches, debug builds) need a full install underneath.
    if has(&["update", "updater", "patch", "hotfix", "debug", "dbg"]) {
        score -= 60;
    }
    // Builds for CPUs without AVX2 run slower: only pick one on such a CPU.
    if ["noavx", "no-avx", "no_avx", "non-avx"]
        .iter()
        .any(|m| lc.contains(m))
    {
        score += if cpu_has_avx2 { -40 } else { 40 };
    }
    Some(score)
}

fn cpu_has_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        true
    }
}

fn pick_windows_asset(assets: &[Value]) -> Option<ReleaseAsset> {
    pick_windows_asset_for(assets, cpu_has_avx2())
}

pub(crate) fn pick_windows_asset_for(assets: &[Value], cpu_has_avx2: bool) -> Option<ReleaseAsset> {
    let mut best: Option<(i32, u64, ReleaseAsset)> = None;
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
        let Some(score) = score_windows_asset(&name, cpu_has_avx2) else {
            continue;
        };
        // On equal scores the bigger file is the full build, not a stub or a partial package.
        let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        if best.as_ref().map(|(s, sz, _)| (score, size) > (*s, *sz)).unwrap_or(true) {
            best = Some((
                score,
                size,
                ReleaseAsset {
                    url: url.to_string(),
                    name,
                },
            ));
        }
    }
    best.map(|(_, _, asset)| asset)
}

fn release_assets(release: &Value) -> &[Value] {
    release
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|v| v.as_slice())
        .unwrap_or(&[])
}

fn release_timestamp(release: &Value) -> i64 {
    ["published_at", "created_at"]
        .iter()
        .find_map(|k| release.get(*k).and_then(|v| v.as_str()))
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
        .unwrap_or(0)
}

/// Explains a failed release lookup. GitHub answers 403 or 429 once its anonymous quota
/// (60 requests per hour) runs out, with the reset time in a header.
fn release_http_failure(repo: &str, resp: &reqwest::Response) -> String {
    let headers = resp.headers();
    let exhausted = headers
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        == Some("0");
    if exhausted || resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let minutes = headers
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok())
            .map(|reset| ((reset - chrono::Utc::now().timestamp()).max(0) + 59) / 60)
            .unwrap_or(60);
        return format!("GITHUB_RATE_LIMIT|{}", minutes);
    }
    format!("API {} a retourné HTTP {}", repo, resp.status())
}

/// GETs a release API document; `Ok(None)` when the server answers 404.
/// A release document, or the list of the 30 latest ones, stays far below this: a list of 30
/// releases with long notes weighs a few hundred KiB.
const MAX_RELEASE_JSON_BYTES: usize = 8 * 1024 * 1024;

async fn get_release_json(
    client: &reqwest::Client,
    url: &str,
    repo: &str,
) -> Result<Option<Value>, String> {
    let validated = crate::net::validate_public_https_url(url).await?;
    let resp = client
        .get(validated)
        .send()
        .await
        .map_err(|e| format!("Requête réseau échouée: {}", e))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(release_http_failure(repo, &resp));
    }
    // A Forgejo host is any server a catalog names: never read its answer without a cap
    let body = crate::net::read_body_limited(resp, MAX_RELEASE_JSON_BYTES).await?;
    serde_json::from_slice::<Value>(&body)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// Finds the release to install: the project's latest stable release when it has a Windows
/// build, otherwise its newest release of any kind that has one (some projects only publish
/// alpha prereleases, for which GitHub has no "latest" release and answers 404).
pub async fn fetch_latest_release(
    repo: &str,
    current_version: Option<&str>,
) -> Result<UpdateInfo, String> {
    let endpoints = parse_and_validate_repo(repo)?;
    let client = crate::net::http_client(25)?;

    let mut chosen = get_release_json(&client, &endpoints.latest, repo)
        .await?
        .and_then(|rel| pick_windows_asset(release_assets(&rel)).map(|asset| (rel, asset)));

    if chosen.is_none() {
        let list = get_release_json(&client, &endpoints.list, repo)
            .await?
            .ok_or_else(|| format!("RELEASE_REPO_NOT_FOUND|{}", repo))?;
        let mut releases: Vec<Value> = list
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|r| !r.get("draft").and_then(|v| v.as_bool()).unwrap_or(false))
            .collect();
        if releases.is_empty() {
            return Err(format!("RELEASE_NONE|{}", repo));
        }
        releases.sort_by_key(|r| std::cmp::Reverse(release_timestamp(r)));
        chosen = releases
            .into_iter()
            .find_map(|rel| pick_windows_asset(release_assets(&rel)).map(|asset| (rel, asset)));
    }
    let Some((json, asset)) = chosen else {
        return Err(format!("RELEASE_NO_WINDOWS|{}", repo));
    };

    // Both end up in the interface and in library.json: bounded
    let tag: String = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .chars()
        .take(128)
        .collect();
    let release_name: String = json
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&tag)
        .chars()
        .take(200)
        .collect();
    let published_at = ["published_at", "created_at"]
        .iter()
        .find_map(|k| json.get(*k).and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("https://"))
        .unwrap_or(&endpoints.web)
        .to_string();
    let prerelease = json
        .get("prerelease")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let has_update = is_newer(current_version, &tag);

    Ok(UpdateInfo {
        current_version: current_version.map(|s| s.to_string()),
        latest_version: tag,
        release_name,
        published_at,
        release_url,
        download_url: Some(asset.url),
        asset_name: Some(asset.name),
        has_update,
        prerelease,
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

/// Picks the program to start for a release with no `recomplauncher.json` and no known layout:
/// a top-level `.exe`, preferably named after the project or the game (`hints`), else a
/// launcher; an updater only as a last resort, never an uninstaller or a runtime helper.
/// `None` when there is no such program.
fn find_fallback_exe(dir: &Path, hints: &[&str]) -> Option<PathBuf> {
    const HELPERS: &[&str] = &[
        "unins",
        "vc_redist",
        "vcredist",
        "dxsetup",
        "createdump",
        "crashpad",
        "crash_handler",
        "unitycrashhandler",
        "python",
        "ffmpeg",
    ];
    let simplify = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let keys: Vec<String> = hints
        .iter()
        .map(|h| simplify(h))
        .filter(|k| k.len() >= 3)
        .collect();
    let rank = |name: &str| {
        let stem = simplify(name.trim_end_matches(".exe"));
        let mut score = 0;
        if keys.iter().any(|k| stem == *k) {
            score += 4;
        } else if keys.iter().any(|k| {
            (k.len() >= 4 && stem.contains(k.as_str())) || (stem.len() >= 4 && k.contains(stem.as_str()))
        }) {
            score += 3;
        }
        if name.contains("launcher") || name.contains("lanceur") {
            score += 2;
        }
        if name.contains("update") || name.contains("uninstall") {
            score -= 3;
        }
        score
    };
    let mut exes: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.eq_ignore_ascii_case("exe"))
                    .unwrap_or(false)
        })
        .map(|p| {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            (name, p)
        })
        .filter(|(name, _)| !HELPERS.iter().any(|h| name.starts_with(h)))
        .collect();
    exes.sort();
    // Best rank wins; on a tie the shortest name (the default build, not `pd.jpn.x86_64.exe`
    // next to `pd.x86_64.exe`), then the first in alphabetical order.
    let best = exes
        .iter()
        .enumerate()
        .max_by_key(|(i, (name, _))| {
            (rank(name), std::cmp::Reverse(name.len()), std::cmp::Reverse(*i))
        })
        .map(|(i, _)| i)?;
    Some(exes.swap_remove(best).1)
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

/// Left by Mango in a folder it installs a catalog project into: that project's repo.
const INSTALL_MARKER: &str = ".mango-install";

/// A catalog project only goes into a missing or empty folder, or one that already holds it
/// (a reinstall, or an install cut short): never over another program, game or emulator.
fn may_install_into(dir: &Path, repo: &str, library: &[GameEntry]) -> bool {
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
    let mut updated = persist_merged_game(app, fresh, &game, game.installed_version.as_deref())?;
    // Prepared for this release: only a new one will ask for it again
    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = lib.iter_mut().find(|g| g.id == updated.id) {
            slot.prepared_version = slot.installed_version.clone();
            slot.needs_prepare = false;
            updated = slot.clone();
        }
        save_library(&lib)?;
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Release assets as GitHub lists them: `(file name, size in MB)`.
    fn assets(list: &[(&str, u64)]) -> Vec<Value> {
        list.iter()
            .map(|(name, mb)| {
                json!({
                    "name": name,
                    "size": mb * 1_048_576,
                    "browser_download_url": format!("https://example.com/{}", name),
                })
            })
            .collect()
    }

    fn pick(list: &[(&str, u64)], avx2: bool) -> Option<String> {
        pick_windows_asset_for(&assets(list), avx2).map(|a| a.name)
    }

    // The cases below are real releases of catalog projects (December 2026).

    #[test]
    fn source_archive_is_never_installed() {
        // xc2-ns2-recomp v0.3.6: the launcher sources used to be installed instead of the game.
        let release = [
            ("SHA256SUMS.txt", 0),
            ("xc2-launcher-0.3.6-src.zip", 1),
            ("XC2-package-dist-0.3.6.zip", 233),
        ];
        assert_eq!(pick(&release, true).as_deref(), Some("XC2-package-dist-0.3.6.zip"));
    }

    #[test]
    fn debug_symbols_and_deck_plugin_are_skipped() {
        // fefw-recomp v0.6.1
        let release = [
            ("fefw-recomp-0.6.1-decky.zip", 0),
            ("fefw-recomp-0.6.1-linux-x64.tar.gz", 286),
            ("fefw-recomp-0.6.1-win64-symbols.zip", 23),
            ("fefw-recomp-0.6.1-win64.zip", 159),
            ("fefw-recomp-install.py", 0),
        ];
        assert_eq!(pick(&release, true).as_deref(), Some("fefw-recomp-0.6.1-win64.zip"));
    }

    #[test]
    fn partial_update_packages_lose_to_the_full_build() {
        // mtf-recompiled v1.0.2
        let mtf = [
            ("internal-updater-v1.0.2-win64.zip", 12),
            ("mtf-recomp-1.0.2-src.zip", 4),
            ("MTF-Recomp-v1.0.2-Linux-x64-Experimental.tar.gz", 192),
            ("MTF-Recomp-v1.0.2-Windows-x64.zip", 199),
        ];
        assert_eq!(pick(&mtf, true).as_deref(), Some("MTF-Recomp-v1.0.2-Windows-x64.zip"));
        // SpaceAnimalsRecomp 1.2.0
        let star_fox = [
            ("SpaceAnimalsRecomp-1.2.0-update.zip", 59),
            ("SpaceAnimalsRecomp-1.2.0-windows.zip", 275),
            ("spaceanimalsrecomp_1.2.0_amd64.deb", 115),
        ];
        assert_eq!(pick(&star_fox, true).as_deref(), Some("SpaceAnimalsRecomp-1.2.0-windows.zip"));
        // LZA-Recomp v1.3.1
        let lza = [
            ("LZA-Recomp-ZA-hotfix-v1.3.1.zip", 4),
            ("LZA-Recomp-ZA-windows-x64-v1.3.1.zip", 99),
        ];
        assert_eq!(pick(&lza, true).as_deref(), Some("LZA-Recomp-ZA-windows-x64-v1.3.1.zip"));
    }

    #[test]
    fn no_avx2_build_only_on_cpus_without_avx2() {
        // mkw-recomp v0.1.24
        let release = [
            ("mkw-recomp-0.1.24-windows-x64-noavx2.zip", 218),
            ("mkw-recomp-0.1.24-windows-x64.zip", 219),
            ("mkw-recomp-0.1.24-x86_64.AppImage", 232),
        ];
        assert_eq!(pick(&release, true).as_deref(), Some("mkw-recomp-0.1.24-windows-x64.zip"));
        assert_eq!(
            pick(&release, false).as_deref(),
            Some("mkw-recomp-0.1.24-windows-x64-noavx2.zip")
        );
    }

    #[test]
    fn existing_good_choices_are_kept() {
        let cases: [(&[(&str, u64)], &str); 5] = [
            (
                &[
                    ("DKB-Launcher.exe", 0),
                    ("DKB-Setup-0.6.0+3dacca73-macos-arm64.zip", 5),
                    ("DKB-Setup-0.6.0+3dacca73-windows.zip", 126),
                ],
                "DKB-Setup-0.6.0+3dacca73-windows.zip",
            ),
            (
                &[
                    ("LongshotLauncher-v2.1.0-windows-x64-setup.exe", 58),
                    ("LongshotLauncher-v2.1.0-windows-x64.exe", 58),
                    ("LongshotLauncher-v2.1.0-windows-x64.zip", 22),
                ],
                "LongshotLauncher-v2.1.0-windows-x64.zip",
            ),
            (
                &[
                    ("HeyListen-v0.4.4-Windows-x64.zip", 466),
                    ("HeyListenBuilder.exe", 0),
                ],
                "HeyListen-v0.4.4-Windows-x64.zip",
            ),
            (
                &[
                    ("Recompia-0.24.1-android-arm64.apk", 71),
                    ("Recompia-0.24.1-macos-aarch64.zip", 68),
                    ("Recompia-0.24.1-windows-x64.zip", 191),
                ],
                "Recompia-0.24.1-windows-x64.zip",
            ),
            (
                &[
                    ("HWAoI-Compiler-Windows-x64.zip", 201),
                    ("HWAoI-Compiler-Windows-x64.zip.sha256", 0),
                ],
                "HWAoI-Compiler-Windows-x64.zip",
            ),
        ];
        for (release, expected) in cases {
            assert_eq!(pick(release, true).as_deref(), Some(expected));
        }
    }

    #[test]
    fn release_without_windows_build_gives_nothing() {
        let release = [
            ("Game-1.0-linux-x86_64.AppImage", 100),
            ("Game-1.0-macOS.dmg", 90),
            ("Game-1.0-src.zip", 3),
        ];
        assert_eq!(pick(&release, true), None);
    }

    /// Creates `files` in a fresh temp folder and returns the program Mango would start.
    fn fallback_in(files: &[&str], hints: &[&str]) -> Option<String> {
        let dir = std::env::temp_dir().join(format!("mango-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for name in files {
            fs::write(dir.join(name), b"").unwrap();
        }
        let picked = find_fallback_exe(&dir, hints)
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string());
        let _ = fs::remove_dir_all(&dir);
        picked
    }

    #[test]
    fn fallback_exe_prefers_the_launcher_and_skips_helpers() {
        assert_eq!(fallback_in(&[], &[]), None);
        assert_eq!(fallback_in(&["createdump.exe", "unins000.exe", "README.txt"], &[]), None);
        // xc2-ns2-recomp package
        assert_eq!(
            fallback_in(
                &["createdump.exe", "unins000.exe", "README.txt", "aaa-tool.exe", "xc2-launcher.exe"],
                &["xc2-ns2-recomp", "Xenoblade Chronicles 2 (Switch 2 Edition)"],
            )
            .as_deref(),
            Some("xc2-launcher.exe")
        );
    }

    #[test]
    fn fallback_exe_prefers_the_project_name_over_updaters_and_helpers() {
        // MHGU Recomp: the updater comes first alphabetically
        assert_eq!(
            fallback_in(&["mhgurecomp-updater.exe", "mhgurecomp.exe"], &["MHGU Recomp", "Monster Hunter Generations Ultimate"]).as_deref(),
            Some("mhgurecomp.exe")
        );
        // Strikers Recomp
        assert_eq!(
            fallback_in(&["StrikersRecomp.exe", "StrikersSetup.exe", "strikers_native.exe"], &["Strikers Recomp", "Mario Strikers: Battle League"]).as_deref(),
            Some("StrikersRecomp.exe")
        );
        // uDPRE (Unity build)
        assert_eq!(
            fallback_in(&["Dpr.exe", "UnityCrashHandler64.exe", "uDPRE World Host.exe", "uDPRE.exe"], &["uDPRE", "Pokémon Brilliant Diamond"]).as_deref(),
            Some("uDPRE.exe")
        );
        // Zelda: Inside The Dream ships ffmpeg next to the game
        assert_eq!(
            fallback_in(&["ffmpeg.exe", "lasrecomp.exe"], &["Zelda: Inside The Dream", "The Legend of Zelda: Link's Awakening"]).as_deref(),
            Some("lasrecomp.exe")
        );
    }

    #[test]
    fn fallback_exe_prefers_the_default_region_build() {
        // Perfect Dark and GoldenEye PC ports ship one executable per region
        assert_eq!(
            fallback_in(&["pd.jpn.x86_64.exe", "pd.pal.x86_64.exe", "pd.x86_64.exe"], &["Perfect Dark Port", "Perfect Dark"]).as_deref(),
            Some("pd.x86_64.exe")
        );
        assert_eq!(
            fallback_in(&["ge007.jpn.x86_64.exe", "ge007.pal.x86_64.exe", "ge007.x86_64.exe"], &["GoldenEye 007 PC Port", "GoldenEye 007"]).as_deref(),
            Some("ge007.x86_64.exe")
        );
    }

    #[test]
    fn catalog_installs_never_go_over_another_program() {
        // NET-01: a folder of the same name may hold an emulator, another port or a dump
        let root = std::env::temp_dir().join(format!("mango-install-{}", uuid::Uuid::new_v4()));
        let dir = root.join("Ryujinx");
        assert!(may_install_into(&dir, "someone/proj", &[]), "missing folder");
        fs::create_dir_all(&dir).unwrap();
        assert!(may_install_into(&dir, "someone/proj", &[]), "empty folder");
        fs::write(dir.join("Ryujinx.exe"), b"MZ").unwrap();
        assert!(!may_install_into(&dir, "someone/proj", &[]), "another program");
        fs::write(dir.join(INSTALL_MARKER), "Someone/Proj").unwrap();
        assert!(may_install_into(&dir, "someone/proj", &[]), "this project, put there by Mango");
        assert!(!may_install_into(&dir, "other/proj", &[]), "another project put there by Mango");

        // Known to the library under the same repo: a reinstall
        let game = root.join("Game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("game.exe"), b"MZ").unwrap();
        fs::write(
            game.join("recomplauncher.json"),
            r#"{"name":"Game","repo":"someone/proj","start":{"program":["game.exe"]}}"#,
        )
        .unwrap();
        let entry = scan_single_folder(&game).unwrap();
        assert!(may_install_into(&game, "Someone/Proj", std::slice::from_ref(&entry)));
        assert!(!may_install_into(&game, "other/proj", std::slice::from_ref(&entry)));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_installed_latest_release_needs_no_api_request() {
        // NET-B02: installed versions as this PC's library has them, against release page tags
        assert!(!is_newer(Some("0.1.23"), "v0.1.23"));
        assert!(!is_newer(Some("0.5.2+a08476d1"), "v0.5.2"));
        assert!(!is_newer(Some("v1.2.0"), "v1.2.0"));
        assert!(is_newer(Some("v1.2.0"), "v1.3.0"));
        assert!(is_newer(Some("0.8.0"), "v0.9.0"));
        let info = up_to_date_info("Sacrappy/HeyListen", "v0.4.4", "v0.4.4", None);
        assert!(!info.has_update && info.download_url.is_none());
        assert_eq!(info.release_url, "https://github.com/Sacrappy/HeyListen/releases/tag/v0.4.4");
    }
}
