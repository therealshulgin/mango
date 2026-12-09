use crate::config::{catalog_cache_path, catalog_status_path, write_atomic};
use crate::models::{AdapterKind, CatalogItem, CatalogItemStatus, CatalogResponse};
use chrono::Utc;
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::time::Duration;

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_CATALOG_ITEMS: usize = 500;
/// A project's availability is checked again after this long (or on a manual refresh).
const STATUS_TTL_SECS: i64 = 12 * 3600;
const STATUS_CONCURRENCY: usize = 6;
/// Enough of a GitHub releases feed to read its newest entries; the rest is release notes.
const FEED_PREFIX_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteCatalogEnvelope {
    #[serde(default)]
    updated_at: Option<String>,
    items: Vec<CatalogItem>,
}

fn is_valid_catalog_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// True when `name` is a single, plain Windows folder name (no separators, drive prefix,
/// `..`, reserved device name or trailing dot/space).
pub fn is_safe_folder_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 120 || name.trim() != name {
        return false;
    }
    if name.starts_with('.') || name.ends_with('.') {
        return false;
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved_numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.as_bytes()[3].is_ascii_digit();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") && !reserved_numbered
}

fn is_repo_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s != "."
        && s != ".."
        && s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Accepts `owner/name` (GitHub) or `forgejo:<public host>/owner/name`.
pub fn is_valid_repo(repo: &str) -> bool {
    if let Some(rest) = repo.strip_prefix("forgejo:") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() != 3 || !is_repo_segment(parts[1]) || !is_repo_segment(parts[2]) {
            return false;
        }
        let host = parts[0];
        host.contains('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            && crate::net::check_https_url(&format!("https://{}/", host)).is_ok()
    } else {
        let parts: Vec<&str> = repo.split('/').collect();
        parts.len() == 2 && is_repo_segment(parts[0]) && is_repo_segment(parts[1])
    }
}

pub fn is_valid_accent(color: &str) -> bool {
    let hex = color.strip_prefix('#').unwrap_or("");
    matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Drops remote entries that could escape the install folder or point at a non-public source.
fn sanitize_remote_item(mut item: CatalogItem) -> Option<CatalogItem> {
    if !is_valid_catalog_id(&item.id)
        || !is_safe_folder_name(&item.default_folder_name)
        || !is_valid_repo(&item.repo)
        || item.name.trim().is_empty()
    {
        return None;
    }
    item.website = item
        .website
        .filter(|w| crate::net::check_https_url(w).is_ok());
    if !is_valid_accent(&item.accent_color) {
        item.accent_color = "#FF6B4A".into();
    }
    item.name = truncate_chars(&item.name, 160);
    item.project_name = truncate_chars(&item.project_name, 160);
    item.platform = truncate_chars(&item.platform, 40);
    item.description = truncate_chars(&item.description, 2000);
    item.tags = item
        .tags
        .into_iter()
        .take(12)
        .map(|t| truncate_chars(&t, 40))
        .collect();
    Some(item)
}

fn sanitize_remote_items(items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .take(MAX_CATALOG_ITEMS)
        .filter_map(sanitize_remote_item)
        .filter(|i| seen.insert(i.id.clone()))
        .collect()
}

fn merge_catalog(builtin: Vec<CatalogItem>, remote: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut merged = builtin;
    for item in remote {
        if let Some(slot) = merged.iter_mut().find(|x| x.id == item.id) {
            // A remote catalog may refresh presentation fields of a built-in project, but never
            // redirect where it is downloaded from or how it is installed.
            let repo = std::mem::take(&mut slot.repo);
            let adapter = slot.adapter.clone();
            let folder = std::mem::take(&mut slot.default_folder_name);
            *slot = item;
            slot.repo = repo;
            slot.adapter = adapter;
            slot.default_folder_name = folder;
        } else {
            merged.push(item);
        }
    }
    merged
}

fn parse_catalog_json(raw: &str) -> Result<(Vec<CatalogItem>, Option<String>), String> {
    let raw = raw.trim_start_matches('\u{feff}');
    if let Ok(env) = serde_json::from_str::<RemoteCatalogEnvelope>(raw) {
        return Ok((sanitize_remote_items(env.items), env.updated_at));
    }
    if let Ok(list) = serde_json::from_str::<Vec<CatalogItem>>(raw) {
        return Ok((sanitize_remote_items(list), None));
    }
    Err("Invalid catalog JSON schema (expected { items: [...] } or [...])".into())
}

pub fn export_builtin_catalog_json() -> String {
    let env = RemoteCatalogEnvelope {
        updated_at: Some(Utc::now().to_rfc3339()),
        items: builtin_catalog(),
    };
    serde_json::to_string_pretty(&env).unwrap_or_else(|_| "{}".into())
}

/// Loads the catalog from a remote JSON URL when configured, with local cache & built-in offline fallback.
pub async fn fetch_catalog(remote_url: &str, force_refresh: bool) -> CatalogResponse {
    let builtin = builtin_catalog();
    let url = remote_url.trim();

    if url.is_empty() {
        return CatalogResponse {
            items: builtin,
            source: "builtin".into(),
            source_url: None,
            updated_at: None,
            warning: None,
        };
    }

    let cache_path = catalog_cache_path();

    // Use recent local cache (< 6 hours) when not forcing a manual refresh
    if !force_refresh && cache_path.is_file() {
        if let Ok(meta) = fs::metadata(&cache_path) {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = modified.elapsed() {
                    if age < Duration::from_secs(6 * 3600) {
                        if let Ok(raw) = fs::read_to_string(&cache_path) {
                            if let Ok((items, updated_at)) = parse_catalog_json(&raw) {
                                return CatalogResponse {
                                    items: merge_catalog(builtin, items),
                                    source: "cache".into(),
                                    source_url: Some(url.to_string()),
                                    updated_at,
                                    warning: None,
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    // Fetch live remote catalog.json (public https only, bounded size)
    if let Err(e) = crate::net::validate_public_https_url(url).await {
        return fallback_catalog(builtin, url, &cache_path, e);
    }
    let client = match crate::net::http_client(10) {
        Ok(c) => c,
        Err(e) => {
            return CatalogResponse {
                items: builtin,
                source: "builtin".into(),
                source_url: Some(url.to_string()),
                updated_at: None,
                warning: Some(e),
            };
        }
    };

    match client.get(url).send().await {
        Ok(resp) if resp.status().is_success() => {
            match crate::net::read_body_limited(resp, MAX_CATALOG_BYTES).await {
                Ok(bytes) => match parse_catalog_json(&String::from_utf8_lossy(&bytes)) {
                    Ok((items, updated_at)) => {
                        let stamp = updated_at.unwrap_or_else(|| Utc::now().to_rfc3339());
                        let cached = RemoteCatalogEnvelope {
                            updated_at: Some(stamp.clone()),
                            items: items.clone(),
                        };
                        if let Ok(json) = serde_json::to_string_pretty(&cached) {
                            if let Err(e) = write_atomic(&cache_path, json.as_bytes()) {
                                eprintln!("[mango] catalog cache write failed: {}", e);
                            }
                        }
                        CatalogResponse {
                            items: merge_catalog(builtin, items),
                            source: "remote".into(),
                            source_url: Some(url.to_string()),
                            updated_at: Some(stamp),
                            warning: None,
                        }
                    }
                    Err(parse_err) => fallback_catalog(builtin, url, &cache_path, parse_err),
                },
                Err(e) => fallback_catalog(builtin, url, &cache_path, e),
            }
        }
        Ok(resp) => fallback_catalog(
            builtin,
            url,
            &cache_path,
            format!("HTTP {}", resp.status()),
        ),
        Err(e) => fallback_catalog(builtin, url, &cache_path, e.to_string()),
    }
}

fn fallback_catalog(
    builtin: Vec<CatalogItem>,
    url: &str,
    cache_path: &std::path::Path,
    err: String,
) -> CatalogResponse {
    if let Ok(raw) = fs::read_to_string(cache_path) {
        if let Ok((items, updated_at)) = parse_catalog_json(&raw) {
            return CatalogResponse {
                items: merge_catalog(builtin, items),
                source: "cache".into(),
                source_url: Some(url.to_string()),
                updated_at,
                warning: Some(err),
            };
        }
    }
    CatalogResponse {
        items: builtin,
        source: "builtin".into(),
        source_url: Some(url.to_string()),
        updated_at: None,
        warning: Some(err),
    }
}

/// One published release, newest first in the lists below.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PublishedRelease {
    tag: String,
    date: Option<String>,
    prerelease: bool,
}

fn repo_key(repo: &str) -> String {
    repo.trim().to_ascii_lowercase()
}

fn is_fresh(status: &CatalogItemStatus) -> bool {
    chrono::DateTime::parse_from_rfc3339(&status.checked_at)
        .map(|t| (Utc::now() - t.with_timezone(&Utc)).num_seconds() < STATUS_TTL_SECS)
        .unwrap_or(false)
}

/// Releases feeds do not say which releases are prereleases; their tags usually do.
fn looks_like_prerelease(tag: &str) -> bool {
    const MARKERS: &[&str] = &[
        "alpha", "beta", "rc", "pre", "prerelease", "preview", "nightly", "dev", "canary", "test",
    ];
    tag.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| {
            MARKERS.iter().any(|m| {
                token.starts_with(m) && token[m.len()..].chars().all(|c| c.is_ascii_digit())
            })
        })
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).replace("&amp;", "&")
}

/// Reads the releases of a GitHub `releases.atom` feed, newest first. Entries cut off by a
/// truncated download are skipped.
fn parse_release_feed(xml: &str) -> Vec<PublishedRelease> {
    xml.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let (_, after) = entry.split_once("/releases/tag/")?;
            let (raw_tag, _) = after.split_once('"')?;
            let tag = percent_decode(raw_tag);
            if tag.is_empty() {
                return None;
            }
            let date = entry
                .split_once("<updated>")
                .and_then(|(_, rest)| rest.split_once("</updated>"))
                .map(|(d, _)| d.trim().to_string());
            let prerelease = looks_like_prerelease(&tag);
            Some(PublishedRelease {
                tag,
                date,
                prerelease,
            })
        })
        .collect()
}

/// The newest stable release, else the newest prerelease; "no_release" when there is none.
fn status_from_releases(releases: &[PublishedRelease], checked_at: String) -> CatalogItemStatus {
    match releases.iter().find(|r| !r.prerelease).or_else(|| releases.first()) {
        Some(r) => CatalogItemStatus {
            state: "ok".into(),
            latest_tag: Some(r.tag.clone()),
            published_at: r.date.clone(),
            prerelease: r.prerelease,
            checked_at,
        },
        None => CatalogItemStatus {
            state: "no_release".into(),
            latest_tag: None,
            published_at: None,
            prerelease: false,
            checked_at,
        },
    }
}

/// Reads at most `max` bytes of a response body, stopping the download there.
async fn read_body_prefix(resp: reqwest::Response, max: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut body = resp.bytes_stream();
    while let Some(chunk) = body.next().await {
        let bytes = chunk.ok()?;
        let room = max.saturating_sub(buf.len());
        buf.extend_from_slice(&bytes[..bytes.len().min(room)]);
        if buf.len() >= max {
            break;
        }
    }
    Some(buf)
}

async fn get_public(client: &reqwest::Client, url: &str) -> Option<reqwest::Response> {
    let validated = crate::net::validate_public_https_url(url).await.ok()?;
    client.get(validated).send().await.ok()
}

/// Checks one project online. `None` when it could not be checked (offline, rate limited...).
async fn probe_repo(client: &reqwest::Client, repo: &str) -> Option<CatalogItemStatus> {
    let checked_at = Utc::now().to_rfc3339();
    let not_found = |checked_at: String| CatalogItemStatus {
        state: "not_found".into(),
        latest_tag: None,
        published_at: None,
        prerelease: false,
        checked_at,
    };

    let releases = if let Some(rest) = repo.strip_prefix("forgejo:") {
        let mut parts = rest.split('/');
        let (host, owner, name) = (parts.next()?, parts.next()?, parts.next()?);
        let url = format!(
            "https://{}/api/v1/repos/{}/{}/releases?limit=10",
            host, owner, name
        );
        let resp = get_public(client, &url).await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Some(not_found(checked_at));
        }
        if !resp.status().is_success() {
            return None;
        }
        let body = crate::net::read_body_limited(resp, 1024 * 1024).await.ok()?;
        let list: Vec<serde_json::Value> = serde_json::from_slice(&body).ok()?;
        list.iter()
            .filter(|r| !r.get("draft").and_then(|v| v.as_bool()).unwrap_or(false))
            .filter_map(|r| {
                Some(PublishedRelease {
                    tag: r.get("tag_name")?.as_str()?.to_string(),
                    date: r
                        .get("published_at")
                        .and_then(|v| v.as_str())
                        .map(String::from),
                    prerelease: r
                        .get("prerelease")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                })
            })
            .collect::<Vec<_>>()
    } else {
        // The public releases feed does not count against the GitHub API quota (60 requests
        // per hour without an account), which installs and update checks need.
        let (owner, name) = repo.split_once('/')?;
        let url = format!("https://github.com/{}/{}/releases.atom", owner, name);
        let resp = get_public(client, &url).await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Some(not_found(checked_at));
        }
        if !resp.status().is_success() {
            return None;
        }
        let body = read_body_prefix(resp, FEED_PREFIX_BYTES).await?;
        parse_release_feed(&String::from_utf8_lossy(&body))
    };
    Some(status_from_releases(&releases, checked_at))
}

/// Tells, for each catalog item id, whether its project still exists and has published a
/// release, so dead entries can be flagged before anyone tries to install them. Results are
/// cached for 12 hours; `force` checks every project again. A project that cannot be checked
/// keeps its last known status, and has none if it was never checked.
pub async fn check_catalog_status(
    items: &[CatalogItem],
    force: bool,
) -> HashMap<String, CatalogItemStatus> {
    let cache_path = catalog_status_path();
    let mut cache: HashMap<String, CatalogItemStatus> = fs::read_to_string(&cache_path)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();

    let mut to_check: Vec<String> = items
        .iter()
        .map(|i| i.repo.clone())
        .filter(|r| force || !cache.get(&repo_key(r)).map(is_fresh).unwrap_or(false))
        .collect();
    to_check.sort_by_key(|r| repo_key(r));
    to_check.dedup_by_key(|r| repo_key(r));

    if !to_check.is_empty() {
        if let Ok(client) = crate::net::http_client(15) {
            let results: Vec<(String, Option<CatalogItemStatus>)> = stream::iter(to_check)
                .map(|repo| {
                    let client = client.clone();
                    async move {
                        let status = probe_repo(&client, &repo).await;
                        (repo_key(&repo), status)
                    }
                })
                .buffer_unordered(STATUS_CONCURRENCY)
                .collect()
                .await;
            for (key, status) in results {
                if let Some(status) = status {
                    cache.insert(key, status);
                }
            }
            let current: HashSet<String> = items.iter().map(|i| repo_key(&i.repo)).collect();
            cache.retain(|key, _| current.contains(key));
            if let Ok(json) = serde_json::to_string_pretty(&cache) {
                if let Err(e) = write_atomic(&cache_path, json.as_bytes()) {
                    eprintln!("[mango] catalog status cache write failed: {}", e);
                }
            }
        }
    }

    items
        .iter()
        .filter_map(|i| {
            cache
                .get(&repo_key(&i.repo))
                .map(|status| (i.id.clone(), status.clone()))
        })
        .collect()
}

pub fn builtin_catalog() -> Vec<CatalogItem> {
    vec![
        CatalogItem {
            id: "totk-recomp".into(),
            name: "The Legend of Zelda: Tears of the Kingdom".into(),
            project_name: "TotK Recomp".into(),
            platform: "Switch".into(),
            description: "Recompilation statique PC native (Vulkan, 60-240 FPS, DLSS/DLAA, FSR 3/4, HDR, mods, ultrawide).".into(),
            repo: "valentderah/totk-pc-recomp".into(),
            website: Some("https://github.com/valentderah/totk-pc-recomp".into()),
            adapter: AdapterKind::TotkRecomp,
            default_folder_name: "The Legend of Zelda Tears of the Kingdom".into(),
            accent_color: "#22C58B".into(),
            tags: vec!["Zelda".into(), "Vulkan".into(), "DLSS".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "dkb-recomp".into(),
            name: "Donkey Kong Bananza".into(),
            project_name: "DKB Recomp".into(),
            platform: "Switch 2".into(),
            description: "Port PC natif de Donkey Kong Bananza (Vulkan, DLSS + Frame Gen, HDR natif, RenHDrum, UltraWide).".into(),
            repo: "Lucas-blip-png/dkb-pc-recomp".into(),
            website: Some("https://github.com/Lucas-blip-png/dkb-pc-recomp".into()),
            adapter: AdapterKind::DkbRecomp,
            default_folder_name: "Donkey Kong Bananza".into(),
            accent_color: "#F59E0B".into(),
            tags: vec!["Switch 2".into(), "DLSS".into(), "Frame Gen".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "longshot".into(),
            name: "The Legend of Zelda: Ocarina of Time".into(),
            project_name: "Longshot".into(),
            platform: "Switch 2".into(),
            description: "Recompilation native PC du remake Switch 2 d'Ocarina of Time (Ray Tracing, DLSS/FSR 4, profils, mods).".into(),
            repo: "forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher".into(),
            website: Some("https://longshot.magicbean.dev/".into()),
            adapter: AdapterKind::Longshot,
            default_folder_name: "Longshot".into(),
            accent_color: "#38BDF8".into(),
            tags: vec!["Switch 2".into(), "Ray Tracing".into(), "Zelda".into()],
        },
        CatalogItem {
            id: "heylisten".into(),
            name: "The Legend of Zelda: Ocarina of Time (HeyListen)".into(),
            project_name: "HeyListen".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC Switch 2 d'Ocarina of Time basée sur Hookshot (DLSS 4/4.5, FSR 4, Frame Gen, HDR RenoDX, ultrawide).".into(),
            repo: "Sacrappy/HeyListen".into(),
            website: Some("https://github.com/Sacrappy/HeyListen".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Ocarina of Time HeyListen".into(),
            accent_color: "#0EA5E9".into(),
            tags: vec!["Switch 2".into(), "DLSS".into(), "Frame Gen".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "mkw-recomp".into(),
            name: "Mario Kart World".into(),
            project_name: "MKW Recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique PC de Mario Kart World avec résolution jusqu'en 5K, HDR et ultrawide.".into(),
            repo: "adriadam10/mkw-recomp".into(),
            website: Some("https://github.com/adriadam10/mkw-recomp".into()),
            adapter: AdapterKind::MkwRecomp,
            default_folder_name: "Mario Kart World".into(),
            accent_color: "#EF4444".into(),
            tags: vec!["Switch 2".into(), "Course".into(), "5K".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "odyssey-recomp".into(),
            name: "Super Mario Odyssey".into(),
            project_name: "Super Odyssey PC Recomp".into(),
            platform: "Switch".into(),
            description: "Port PC natif de Super Mario Odyssey (haut FPS, SMAA/FXAA, ombres/textures améliorées, ultrawide).".into(),
            repo: "Simon3Sarkis/super-odyssey-pc-recomp".into(),
            website: Some("https://github.com/Simon3Sarkis/super-odyssey-pc-recomp".into()),
            adapter: AdapterKind::OdysseyRecomp,
            default_folder_name: "Super Mario Odyssey".into(),
            accent_color: "#E11D48".into(),
            tags: vec!["Mario".into(), "144 FPS".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "wondershot".into(),
            name: "Super Mario Bros. Wonder (Switch 2 Edition)".into(),
            project_name: "Wondershot".into(),
            platform: "Switch 2".into(),
            description: "Recompilation Switch 2 Edition basée sur l'architecture Longshot (haut FPS, ultrawide, HDR).".into(),
            repo: "Kendoismebutmaybenot/wondershot".into(),
            website: Some("https://github.com/Kendoismebutmaybenot/wondershot".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Super Mario Bros Wonder".into(),
            accent_color: "#FB7185".into(),
            tags: vec!["Switch 2".into(), "Mario".into(), "Plateforme".into()],
        },
        CatalogItem {
            id: "mtf-recomp".into(),
            name: "Mario Tennis Fever".into(),
            project_name: "MTF Recomp".into(),
            platform: "Switch 2".into(),
            description: "Port PC natif de Mario Tennis Fever (rendu Vulkan, upscaling, haut FPS, HDR, jeu à distance via navigateur).".into(),
            repo: "rafael-fj/mtf-recompiled".into(),
            website: Some("https://github.com/rafael-fj/mtf-recompiled".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Mario Tennis Fever".into(),
            accent_color: "#84CC16".into(),
            tags: vec!["Switch 2".into(), "Sport".into(), "HDR".into()],
        },
        CatalogItem {
            id: "space-animals".into(),
            name: "Star Fox (Switch 2)".into(),
            project_name: "SpaceAnimalsRecomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC native de Star Fox (Switch 2) traduisant ARM64/NVN2 vers Vulkan/SPIR-V.".into(),
            repo: "SerenityG4K/SpaceAnimalsRecomp".into(),
            website: Some("https://github.com/SerenityG4K/SpaceAnimalsRecomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Star Fox".into(),
            accent_color: "#60A5FA".into(),
            tags: vec!["Switch 2".into(), "Action".into(), "Vulkan".into()],
        },
        CatalogItem {
            id: "recompia".into(),
            name: "Pokémon Pokopia".into(),
            project_name: "Recompia".into(),
            platform: "Switch 2".into(),
            description: "Recompilation native Windows/Linux/macOS de Pokémon Pokopia avec support Link Play.".into(),
            repo: "Dittobyte/Recompia".into(),
            website: Some("https://github.com/Dittobyte/Recompia".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Pokemon Pokopia".into(),
            accent_color: "#34D399".into(),
            tags: vec!["Switch 2".into(), "Pokémon".into(), "Cozy".into()],
        },
        CatalogItem {
            id: "fefw-recomp".into(),
            name: "Fire Emblem: Fortune's Weave".into(),
            project_name: "fefw-recomp".into(),
            platform: "Switch 2".into(),
            description: "Port PC natif de Fire Emblem: Fortune's Weave via recompilation statique et backend Vulkan.".into(),
            repo: "metrist38/fefw-recomp".into(),
            website: Some("https://github.com/metrist38/fefw-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Fire Emblem Fortunes Weave".into(),
            accent_color: "#818CF8".into(),
            tags: vec!["Switch 2".into(), "Tactical RPG".into()],
        },
        CatalogItem {
            id: "hwaoi-recomp".into(),
            name: "Hyrule Warriors: Age of Imprisonment".into(),
            project_name: "hwaoi-recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique Windows/Linux avec rendu Vulkan pour Hyrule Warriors: Age of Imprisonment.".into(),
            repo: "Alano6678/hwaoi-recomp".into(),
            website: Some("https://github.com/Alano6678/hwaoi-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Hyrule Warriors Age of Imprisonment".into(),
            accent_color: "#FBBF24".into(),
            tags: vec!["Switch 2".into(), "Zelda".into(), "Action".into()],
        },
        CatalogItem {
            id: "xc2-ns2-recomp".into(),
            name: "Xenoblade Chronicles 2 (Switch 2 Edition)".into(),
            project_name: "xc2-ns2-recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique PC de Xenoblade Chronicles 2 — Nintendo Switch 2 Edition.".into(),
            repo: "weile10000/xc2-ns2-recomp".into(),
            website: Some("https://github.com/weile10000/xc2-ns2-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Xenoblade Chronicles 2".into(),
            accent_color: "#06B6D4".into(),
            tags: vec!["Switch 2".into(), "JRPG".into()],
        },
        CatalogItem {
            id: "lza-recomp".into(),
            name: "Pokémon Legends: Z-A".into(),
            project_name: "LZA-Recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC native de Pokémon Legends: Z-A avec support des mises à jour et DLC.".into(),
            repo: "MrWifi1143/LZA-Recomp".into(),
            website: Some("https://github.com/MrWifi1143/LZA-Recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Pokemon Legends Z-A".into(),
            accent_color: "#10B981".into(),
            tags: vec!["Switch 2".into(), "Pokémon".into()],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(entries: &[&str]) -> String {
        let body: String = entries
            .iter()
            .map(|tag| {
                format!(
                    "<entry>\n<updated>2026-12-09T13:52:42Z</updated>\n<link rel=\"alternate\" type=\"text/html\" href=\"https://github.com/o/r/releases/tag/{}\"/>\n<title>{}</title>\n</entry>\n",
                    tag, tag
                )
            })
            .collect();
        format!("<?xml version=\"1.0\"?><feed>{}</feed>", body)
    }

    #[test]
    fn prerelease_tags_are_recognised() {
        for tag in ["v0.1.1-alpha.69", "v0.5.3-rc1", "1.0-beta2", "v2-preview", "nightly-2026-12-01"] {
            assert!(looks_like_prerelease(tag), "{}", tag);
        }
        for tag in ["v0.5.2", "LegendsZA-v1.3.1", "v2.1.0", "recomp-1.0", "devkit-2"] {
            assert!(!looks_like_prerelease(tag), "{}", tag);
        }
    }

    #[test]
    fn feed_status_prefers_the_newest_stable_release() {
        // TotK: an rc is newer than the stable release that gets installed.
        let releases = parse_release_feed(&feed(&["v0.5.3-rc1", "v0.5.2", "v0.5.1"]));
        let status = status_from_releases(&releases, "now".into());
        assert_eq!(status.state, "ok");
        assert_eq!(status.latest_tag.as_deref(), Some("v0.5.2"));
        assert!(!status.prerelease);
        assert_eq!(status.published_at.as_deref(), Some("2026-12-09T13:52:42Z"));
    }

    #[test]
    fn prerelease_only_project_is_available_as_prerelease() {
        // Wondershot only publishes alphas.
        let releases = parse_release_feed(&feed(&["v0.1.1-alpha.69", "v0.1.1-alpha.68"]));
        let status = status_from_releases(&releases, "now".into());
        assert_eq!(status.state, "ok");
        assert_eq!(status.latest_tag.as_deref(), Some("v0.1.1-alpha.69"));
        assert!(status.prerelease);
    }

    #[test]
    fn empty_feed_means_no_release() {
        let status = status_from_releases(&parse_release_feed(&feed(&[])), "now".into());
        assert_eq!(status.state, "no_release");
        assert_eq!(status.latest_tag, None);
    }

    #[test]
    fn truncated_entry_and_encoded_tag() {
        let mut xml = feed(&["v1.0%2Bbuild7"]);
        xml.push_str("<entry><link href=\"https://github.com/o/r/releases/tag/v0.9");
        let releases = parse_release_feed(&xml);
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].tag, "v1.0+build7");
    }

    /// Live check of every built-in project, to run before a release (network, ~20 GitHub
    /// API requests): `cargo test --lib -- --ignored --nocapture live_catalog`
    #[tokio::test]
    #[ignore]
    async fn live_catalog_every_project_is_installable() {
        let client = crate::net::http_client(20).unwrap();
        let mut failures = Vec::new();
        for item in builtin_catalog() {
            let feed = probe_repo(&client, &item.repo)
                .await
                .map(|s| format!("{} {}", s.state, s.latest_tag.unwrap_or_default()))
                .unwrap_or_else(|| "unchecked".into());
            match crate::updater::fetch_latest_release(&item.repo, None).await {
                Ok(info) => println!(
                    "OK   {:<16} {:<18} {}{}  [feed: {}]",
                    item.id,
                    info.latest_version,
                    info.asset_name.unwrap_or_default(),
                    if info.prerelease { " (prerelease)" } else { "" },
                    feed
                ),
                Err(e) => {
                    println!("FAIL {:<16} {}  [feed: {}]", item.id, e, feed);
                    failures.push(item.id);
                }
            }
        }
        assert!(failures.is_empty(), "not installable: {:?}", failures);
    }

    #[test]
    fn builtin_catalog_is_valid() {
        let items = builtin_catalog();
        let mut ids = HashSet::new();
        for item in &items {
            assert!(ids.insert(item.id.clone()), "duplicate id {}", item.id);
            assert!(sanitize_remote_item(item.clone()).is_some(), "invalid item {}", item.id);
        }
    }
}
