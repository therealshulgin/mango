use crate::config::{catalog_cache_path, catalog_status_path, write_atomic};
use crate::models::{CatalogItem, CatalogItemStatus, CatalogResponse};
use chrono::Utc;
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_CATALOG_ITEMS: usize = 500;
/// A project's availability is checked again after this long (or on a manual refresh).
const STATUS_TTL_SECS: i64 = 12 * 3600;
const STATUS_CONCURRENCY: usize = 6;
/// Enough of a GitHub releases feed to read its newest entry; the rest is release notes.
const FEED_PREFIX_BYTES: usize = 64 * 1024;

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
    item.cover_url = item
        .cover_url
        .filter(|u| u.len() <= 600 && crate::net::check_https_url(u).is_ok());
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
        // Ids name files too (staging, icons): on Windows `TOTK-RECOMP` and `totk-recomp` collide
        .filter(|i| seen.insert(i.id.to_ascii_lowercase()))
        .collect()
}

fn merge_catalog(builtin: Vec<CatalogItem>, remote: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut merged = builtin;
    for item in remote {
        if let Some(slot) = merged.iter_mut().find(|x| x.id.eq_ignore_ascii_case(&item.id)) {
            // A remote catalog may refresh presentation fields of a built-in project, but never
            // redirect where it is downloaded from or how it is installed.
            let id = std::mem::take(&mut slot.id);
            let repo = std::mem::take(&mut slot.repo);
            let adapter = slot.adapter.clone();
            let folder = std::mem::take(&mut slot.default_folder_name);
            *slot = item;
            slot.id = id;
            slot.repo = repo;
            slot.adapter = adapter;
            slot.default_folder_name = folder;
        } else if merged
            .iter()
            .any(|x| x.default_folder_name.eq_ignore_ascii_case(&item.default_folder_name))
        {
            // Never install a project into the folder of another one
            continue;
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

/// What `HEAD https://github.com/<repo>/releases/latest` tells, without downloading anything.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LatestRelease {
    /// No such repository (deleted or made private).
    Missing,
    /// Tag of the newest stable release.
    Stable(String),
    /// No stable release: only prereleases, or no release at all.
    NoStable,
    /// The repository was renamed: ask again at this URL.
    Moved(String),
    Unknown,
}

fn interpret_latest_redirect(status: u16, location: Option<&str>) -> LatestRelease {
    if status == 404 {
        return LatestRelease::Missing;
    }
    if !(300..400).contains(&status) {
        return LatestRelease::Unknown;
    }
    let Some(location) = location else {
        return LatestRelease::Unknown;
    };
    let url = if location.starts_with('/') {
        format!("https://github.com{}", location)
    } else {
        location.to_string()
    };
    let path = url.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    if let Some((_, tag)) = path.split_once("/releases/tag/") {
        let tag = percent_decode(tag);
        return if tag.is_empty() {
            LatestRelease::Unknown
        } else {
            LatestRelease::Stable(tag)
        };
    }
    if path.ends_with("/releases/latest") {
        return LatestRelease::Moved(path.to_string());
    }
    if path.ends_with("/releases") {
        return LatestRelease::NoStable;
    }
    LatestRelease::Unknown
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

/// Reads `(tag, date)` for each release of a GitHub `releases.atom` feed, newest first.
/// Entries cut off by a truncated download are skipped.
fn parse_release_feed(xml: &str) -> Vec<(String, Option<String>)> {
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
            Some((tag, date))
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

/// Status of a GitHub project from public pages, which do not count against the API quota
/// (60 requests per hour without an account) that installs and update checks need.
/// A HEAD request on `/releases/latest` is enough when there is a stable release; the
/// releases feed is only read for projects without one.
async fn probe_github(
    client: &reqwest::Client,
    owner: &str,
    name: &str,
    checked_at: String,
) -> Option<CatalogItemStatus> {
    let mut latest_url = format!("https://github.com/{}/{}/releases/latest", owner, name);
    for _ in 0..3 {
        let validated = crate::net::validate_public_https_url(&latest_url).await.ok()?;
        let resp = client.head(validated).send().await.ok()?;
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        match interpret_latest_redirect(resp.status().as_u16(), location.as_deref()) {
            LatestRelease::Missing => {
                return Some(CatalogItemStatus {
                    state: "not_found".into(),
                    latest_tag: None,
                    published_at: None,
                    prerelease: false,
                    checked_at,
                })
            }
            LatestRelease::Stable(tag) => {
                return Some(CatalogItemStatus {
                    state: "ok".into(),
                    latest_tag: Some(tag),
                    published_at: None,
                    prerelease: false,
                    checked_at,
                })
            }
            LatestRelease::NoStable => {
                let feed_url = format!("{}.atom", latest_url.trim_end_matches("/latest"));
                let resp = get_public(client, &feed_url).await?;
                if !resp.status().is_success() {
                    return None;
                }
                let body = read_body_prefix(resp, FEED_PREFIX_BYTES).await?;
                // Without a stable release, every published release is a prerelease.
                let releases: Vec<PublishedRelease> =
                    parse_release_feed(&String::from_utf8_lossy(&body))
                        .into_iter()
                        .map(|(tag, date)| PublishedRelease {
                            tag,
                            date,
                            prerelease: true,
                        })
                        .collect();
                return Some(status_from_releases(&releases, checked_at));
            }
            LatestRelease::Moved(next) if next.starts_with("https://github.com/") => {
                latest_url = next;
            }
            LatestRelease::Moved(_) | LatestRelease::Unknown => return None,
        }
    }
    None
}

/// Checks one project online. `None` when it could not be checked (offline, rate limited...).
/// The latest stable release of a GitHub project (tag, date), read on github.com without using
/// the API quota. `None` for a Forgejo project, one with prereleases only, or on any failure.
pub(crate) async fn github_latest_stable(repo: &str) -> Option<(String, Option<String>)> {
    if repo.starts_with("forgejo:") {
        return None;
    }
    let (owner, name) = repo.split_once('/')?;
    let client = crate::net::http_client_no_redirect(15).ok()?;
    match probe_github(&client, owner, name, String::new()).await? {
        CatalogItemStatus {
            state,
            latest_tag: Some(tag),
            prerelease: false,
            published_at,
            ..
        } if state == "ok" => Some((tag, published_at)),
        _ => None,
    }
}

async fn probe_repo(
    client: &reqwest::Client,
    no_redirect: &reqwest::Client,
    repo: &str,
) -> Option<CatalogItemStatus> {
    let checked_at = Utc::now().to_rfc3339();
    let not_found = |checked_at: String| CatalogItemStatus {
        state: "not_found".into(),
        latest_tag: None,
        published_at: None,
        prerelease: false,
        checked_at,
    };

    let Some(rest) = repo.strip_prefix("forgejo:") else {
        let (owner, name) = repo.split_once('/')?;
        return probe_github(no_redirect, owner, name, checked_at).await;
    };
    let releases = {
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
        if let (Ok(client), Ok(no_redirect)) = (
            crate::net::http_client(15),
            crate::net::http_client_no_redirect(15),
        ) {
            let results: Vec<(String, Option<CatalogItemStatus>)> = stream::iter(to_check)
                .map(|repo| {
                    let client = client.clone();
                    let no_redirect = no_redirect.clone();
                    async move {
                        let status = probe_repo(&client, &no_redirect, &repo).await;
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

/// Mango's built-in catalog. It lives in `catalog.json` at the root of the repository and is
/// compiled into the executable; the same file can also be served as a remote catalog.
const BUILTIN_CATALOG_JSON: &str = include_str!("../../catalog.json");

fn builtin_items() -> &'static [CatalogItem] {
    static BUILTIN: OnceLock<Vec<CatalogItem>> = OnceLock::new();
    BUILTIN.get_or_init(|| match parse_catalog_json(BUILTIN_CATALOG_JSON) {
        Ok((items, _)) => items,
        Err(e) => {
            eprintln!("[mango] built-in catalog.json is invalid: {}", e);
            Vec::new()
        }
    })
}

pub fn builtin_catalog() -> Vec<CatalogItem> {
    builtin_items().to_vec()
}

/// The built-in catalog project published from `repo` (`owner/name`, with or without the
/// `forgejo:host/` form), ignoring case.
pub fn find_builtin_by_repo(repo: &str) -> Option<&'static CatalogItem> {
    let key = |r: &str| {
        let r = r.trim().to_ascii_lowercase();
        let r = r.strip_prefix("forgejo:").map(str::to_string).unwrap_or(r);
        // Forgejo repos are `host/owner/name`: compare on `owner/name` like GitHub ones
        let parts: Vec<&str> = r.split('/').collect();
        parts[parts.len().saturating_sub(2)..].join("/")
    };
    let wanted = key(repo);
    if wanted.is_empty() {
        return None;
    }
    builtin_items().iter().find(|i| key(&i.repo) == wanted)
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

    fn published(tags: &[(&str, bool)]) -> Vec<PublishedRelease> {
        tags.iter()
            .map(|(tag, prerelease)| PublishedRelease {
                tag: tag.to_string(),
                date: None,
                prerelease: *prerelease,
            })
            .collect()
    }

    #[test]
    fn latest_redirect_is_interpreted() {
        // TotK has a stable release
        assert_eq!(
            interpret_latest_redirect(
                302,
                Some("https://github.com/valentderah/totk-pc-recomp/releases/tag/v0.5.2")
            ),
            LatestRelease::Stable("v0.5.2".into())
        );
        // Wondershot only publishes alphas (Kirby Air Riders, nothing at all)
        assert_eq!(
            interpret_latest_redirect(
                302,
                Some("https://github.com/Kendoismebutmaybenot/wondershot/releases")
            ),
            LatestRelease::NoStable
        );
        // Deleted repository (the former Mario Tennis Fever one)
        assert_eq!(interpret_latest_redirect(404, None), LatestRelease::Missing);
        // Renamed repository, relative redirect, encoded tag, errors
        assert_eq!(
            interpret_latest_redirect(301, Some("https://github.com/new/name/releases/latest")),
            LatestRelease::Moved("https://github.com/new/name/releases/latest".into())
        );
        assert_eq!(
            interpret_latest_redirect(302, Some("/o/r/releases/tag/v1.0%2Bbuild7")),
            LatestRelease::Stable("v1.0+build7".into())
        );
        assert_eq!(interpret_latest_redirect(500, None), LatestRelease::Unknown);
        assert_eq!(interpret_latest_redirect(200, None), LatestRelease::Unknown);
    }

    #[test]
    fn status_prefers_the_newest_stable_release() {
        // Forgejo lists prereleases too: an rc newer than the stable release is not shown.
        let releases = published(&[("v0.5.3-rc1", true), ("v0.5.2", false)]);
        let status = status_from_releases(&releases, "now".into());
        assert_eq!(status.state, "ok");
        assert_eq!(status.latest_tag.as_deref(), Some("v0.5.2"));
        assert!(!status.prerelease);
    }

    #[test]
    fn prerelease_only_project_is_available_as_prerelease() {
        let releases = published(&[("v0.1.1-alpha.69", true), ("v0.1.1-alpha.68", true)]);
        let status = status_from_releases(&releases, "now".into());
        assert_eq!(status.state, "ok");
        assert_eq!(status.latest_tag.as_deref(), Some("v0.1.1-alpha.69"));
        assert!(status.prerelease);
    }

    #[test]
    fn no_release_at_all() {
        let status = status_from_releases(&[], "now".into());
        assert_eq!(status.state, "no_release");
        assert_eq!(status.latest_tag, None);
    }

    #[test]
    fn feed_entries_give_tags_and_dates() {
        let mut xml = feed(&["v1.0%2Bbuild7", "v0.9"]);
        // An entry cut off by the download limit is skipped
        xml.push_str("<entry><link href=\"https://github.com/o/r/releases/tag/v0.8");
        let releases = parse_release_feed(&xml);
        assert_eq!(releases.len(), 2);
        assert_eq!(
            releases[0],
            ("v1.0+build7".to_string(), Some("2026-12-09T13:52:42Z".to_string()))
        );
        assert!(parse_release_feed(&feed(&[])).is_empty());
    }

    #[test]
    fn builtin_catalog_is_valid() {
        // Nothing may be dropped by the sanitizer that remote catalogs also go through.
        let raw: RemoteCatalogEnvelope =
            serde_json::from_str(BUILTIN_CATALOG_JSON).expect("catalog.json parses");
        let items = builtin_catalog();
        assert_eq!(items.len(), raw.items.len(), "invalid items in catalog.json");
        let covers = |list: &[CatalogItem]| list.iter().filter(|i| i.cover_url.is_some()).count();
        assert_eq!(covers(&items), covers(&raw.items), "invalid cover_url in catalog.json");
        let mut ids = HashSet::new();
        let mut folders = HashSet::new();
        for item in &items {
            assert!(ids.insert(item.id.clone()), "duplicate id {}", item.id);
            assert!(
                folders.insert(item.default_folder_name.to_lowercase()),
                "duplicate install folder {}",
                item.default_folder_name
            );
            assert!(
                matches!(item.platform.as_str(), "Switch" | "Switch 2" | "N64"),
                "unknown platform for {}",
                item.id
            );
        }
    }

    // ---- Live check (network), to run before a release ----

    /// Turns the file list of `github.com/<repo>/releases/expanded_assets/<tag>` into the
    /// shape of GitHub API release assets.
    fn parse_expanded_assets(html: &str) -> Vec<serde_json::Value> {
        html.split("<li")
            .skip(1)
            .filter_map(|block| {
                let (_, after) = block.split_once("href=\"")?;
                let (href, _) = after.split_once('"')?;
                if !href.contains("/releases/download/") {
                    return None;
                }
                let name = percent_decode(href.rsplit('/').next()?);
                let size = block
                    .split(['>', '<'])
                    .find_map(|text| {
                        let (num, unit) = text.trim().split_once(' ')?;
                        let n: f64 = num.parse().ok()?;
                        let mult = match unit {
                            "Bytes" => 1.0,
                            "KB" => 1024.0,
                            "MB" => 1_048_576.0,
                            "GB" => 1_073_741_824.0,
                            _ => return None,
                        };
                        Some((n * mult) as u64)
                    })
                    .unwrap_or(0);
                Some(serde_json::json!({
                    "name": name,
                    "size": size,
                    "browser_download_url": format!("https://github.com{}", href),
                }))
            })
            .collect()
    }

    async fn get_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
        let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {} for {}", resp.status(), url));
        }
        resp.text().await.map_err(|e| e.to_string())
    }

    async fn windows_asset_at(
        client: &reqwest::Client,
        repo: &str,
        tag: &str,
    ) -> Result<Option<String>, String> {
        let url = format!("https://github.com/{}/releases/expanded_assets/{}", repo, tag);
        let html = get_text(client, &url).await?;
        Ok(crate::updater::pick_windows_asset_for(&parse_expanded_assets(&html), true)
            .map(|asset| asset.name))
    }

    /// Release and file Mango would install, read from public pages only (no API quota):
    /// the latest stable release when it has a Windows build, else the newest release that has one.
    async fn resolve_from_web(
        client: &reqwest::Client,
        repo: &str,
    ) -> Result<(String, String), String> {
        if repo.starts_with("forgejo:") {
            let info = crate::updater::fetch_latest_release(repo, None).await?;
            return Ok((info.latest_version, info.asset_name.unwrap_or_default()));
        }
        let resp = client
            .head(format!("https://github.com/{}/releases/latest", repo))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        match interpret_latest_redirect(resp.status().as_u16(), location.as_deref()) {
            LatestRelease::Stable(tag) => {
                if let Some(asset) = windows_asset_at(client, repo, &tag).await? {
                    return Ok((tag, asset));
                }
            }
            LatestRelease::NoStable => {}
            other => return Err(format!("{:?}", other)),
        }
        let feed = get_text(client, &format!("https://github.com/{}/releases.atom", repo)).await?;
        for (tag, _) in parse_release_feed(&feed).into_iter().take(6) {
            if let Some(asset) = windows_asset_at(client, repo, &tag).await? {
                return Ok((tag, asset));
            }
        }
        Err("no Windows build in recent releases".into())
    }

    /// The availability probe on four real cases: stable release, alpha-only project, project
    /// without any release, deleted repository.
    #[tokio::test]
    #[ignore]
    async fn live_status_probe() {
        let client = crate::net::http_client(15).unwrap();
        let no_redirect = crate::net::http_client_no_redirect(15).unwrap();
        let probe = |repo: &'static str| {
            let (client, no_redirect) = (client.clone(), no_redirect.clone());
            async move { probe_repo(&client, &no_redirect, repo).await.expect(repo) }
        };
        let totk = probe("valentderah/totk-pc-recomp").await;
        assert_eq!((totk.state.as_str(), totk.prerelease), ("ok", false));
        let wonder = probe("Kendoismebutmaybenot/wondershot").await;
        assert_eq!((wonder.state.as_str(), wonder.prerelease), ("ok", true));
        assert!(wonder.published_at.is_some());
        let kirby = probe("voerasdotcom/Kirby-Air-Riders-Recomp").await;
        assert_eq!(kirby.state, "no_release");
        let mtf = probe("kayochiaradia/mtf-recomp").await;
        assert_eq!(mtf.state, "not_found");
        let longshot = probe("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher").await;
        assert_eq!(longshot.state, "ok");
        println!("{:?}\n{:?}\n{:?}", totk, wonder, longshot);
    }

    /// Every catalog project resolves to a Windows build with Mango's rules:
    /// `cargo test --lib -- --ignored --nocapture live_catalog`
    #[tokio::test]
    #[ignore]
    async fn live_catalog_every_project_is_installable() {
        let client = crate::net::http_client_no_redirect(30).unwrap();
        let items = builtin_catalog();
        let results: Vec<(String, Result<(String, String), String>)> = stream::iter(items.iter())
            .map(|item| {
                let client = client.clone();
                async move { (item.id.clone(), resolve_from_web(&client, &item.repo).await) }
            })
            .buffer_unordered(6)
            .collect()
            .await;
        let mut failures = Vec::new();
        for (id, result) in &results {
            match result {
                Ok((tag, asset)) => println!("OK   {:<34} {:<26} {}", id, tag, asset),
                Err(e) => {
                    println!("FAIL {:<34} {}", id, e);
                    failures.push(id.clone());
                }
            }
        }
        println!("{} projects checked, {} failures", results.len(), failures.len());
        assert!(failures.is_empty(), "not installable: {:?}", failures);
    }

    #[test]
    fn a_remote_catalog_cannot_take_another_project_s_folder() {
        // NET-01: two projects in one folder, the second installed over the first
        let builtin = builtin_catalog();
        let totk = builtin.iter().find(|i| i.id == "totk-recomp").cloned().unwrap();
        let mut same_id = totk.clone();
        same_id.id = "TOTK-RECOMP".into();
        same_id.repo = "attacker/totk-pc-recomp".into();
        let mut same_folder = totk.clone();
        same_folder.id = "totk-community".into();
        same_folder.repo = "attacker/totk-community".into();
        let merged = merge_catalog(builtin, sanitize_remote_items(vec![same_id, same_folder]));
        let in_folder: Vec<&CatalogItem> = merged
            .iter()
            .filter(|i| i.default_folder_name.eq_ignore_ascii_case(&totk.default_folder_name))
            .collect();
        assert_eq!(in_folder.len(), 1);
        assert_eq!(in_folder[0].id, "totk-recomp");
        assert_eq!(in_folder[0].repo, totk.repo);
    }
}
