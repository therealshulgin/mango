//! Whether each catalog project still exists and has a release: GitHub's public pages (outside
//! the API quota, read by the updater too) or Forgejo's API, checked again after 12 hours.

use super::*;

/// One published release, newest first in the lists below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PublishedRelease {
    pub(super) tag: String,
    pub(super) date: Option<String>,
    pub(super) prerelease: bool,
}

fn repo_key(repo: &str) -> String {
    repo.trim().to_ascii_lowercase()
}

/// A check made since `asked`, the clock not having been set back meanwhile.
fn checked_since(status: &CatalogItemStatus, asked: chrono::DateTime<Utc>) -> bool {
    chrono::DateTime::parse_from_rfc3339(&status.checked_at).is_ok_and(|t| (asked..=Utc::now()).contains(&t.with_timezone(&Utc)))
}

/// A check made less than 12 hours ago. One dated in the future (a clock set back since) is
/// stale: it used to keep its status until that date (NET-17).
pub(super) fn is_fresh(status: &CatalogItemStatus) -> bool {
    chrono::DateTime::parse_from_rfc3339(&status.checked_at)
        .map(|t| (0..STATUS_TTL_SECS).contains(&(Utc::now() - t.with_timezone(&Utc)).num_seconds()))
        .unwrap_or(false)
}

/// What `HEAD https://github.com/<repo>/releases/latest` tells, without downloading anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LatestRelease {
    /// No such repository (deleted or made private), or one GitHub took down (DMCA).
    Missing,
    /// Tag of the newest stable release.
    Stable(String),
    /// No stable release: only prereleases, or no release at all.
    NoStable,
    /// The repository was renamed: ask again at this URL.
    Moved(String),
    Unknown,
}

pub(crate) fn interpret_latest_redirect(status: u16, location: Option<&str>) -> LatestRelease {
    if matches!(status, 404 | 451) {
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

pub(crate) fn percent_decode(raw: &str) -> String {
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

/// One release of a GitHub `releases.atom` feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FeedRelease {
    pub(crate) tag: String,
    pub(crate) date: Option<String>,
    /// The release's title, when it has one besides its tag.
    pub(crate) title: Option<String>,
}

/// The text of an XML element: entities and character references decoded.
fn xml_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp + 1..];
        // `&#128512;` at most: never looks further for the `;`
        let entity = rest.bytes().take(10).position(|b| b == b';').and_then(|end| {
            let c = match &rest[..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                name => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        match entity {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

/// Reads each release of a GitHub `releases.atom` feed, newest first. Entries cut off by a
/// truncated download are skipped. `None` for a page that is no feed, as a proxy or a hotel's
/// network may answer: the project passed for one without any release, for 12 hours (CAT-07).
pub(crate) fn parse_release_feed(xml: &str) -> Option<Vec<FeedRelease>> {
    if !xml.contains("<feed") {
        return None;
    }
    let releases = xml
        .split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let (_, after) = entry.split_once("/releases/tag/")?;
            let (raw_tag, _) = after.split_once('"')?;
            let tag = percent_decode(raw_tag);
            if tag.is_empty() {
                return None;
            }
            let element = |name: &str| {
                entry
                    .split_once(&format!("<{}>", name))
                    .and_then(|(_, rest)| rest.split_once(&format!("</{}>", name)))
                    .map(|(text, _)| text.trim())
            };
            let date = element("updated").map(String::from);
            let title = element("title")
                .map(|t| xml_text(t).trim().chars().take(200).collect::<String>())
                .filter(|t| !t.is_empty() && *t != tag);
            Some(FeedRelease { tag, date, title })
        })
        .collect();
    Some(releases)
}

/// The newest stable release, else the newest prerelease; "no_release" when there is none.
pub(super) fn status_from_releases(releases: &[PublishedRelease], checked_at: String) -> CatalogItemStatus {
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
pub(crate) async fn read_body_prefix(resp: reqwest::Response, max: usize) -> Option<Vec<u8>> {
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
                    parse_release_feed(&String::from_utf8_lossy(&body))?
                        .into_iter()
                        .map(|release| PublishedRelease {
                            tag: release.tag,
                            date: release.date,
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

/// The latest stable release of a GitHub project (tag, date), read on github.com without using
/// the API quota. `None` for a Forgejo project, one with prereleases only, or on any failure.
pub(crate) async fn github_latest_stable(repo: &str) -> Option<(String, Option<String>)> {
    if repo.starts_with("forgejo:") || !is_valid_repo(repo) {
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

/// Checks one project online. `None` when it could not be checked (offline, rate limited...).
pub(super) async fn probe_repo(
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

/// How the checks under way go, to give them up offline: hundreds of projects would each wait
/// for the network in turn, and the refresh button with them.
#[derive(Default)]
pub(super) struct Outlook {
    /// The projects in a row that did not answer.
    silent: AtomicUsize,
}

impl Outlook {
    pub(super) fn record(&self, answered: bool) {
        if answered {
            self.silent.store(0, Ordering::Relaxed);
        } else {
            self.silent.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// None of the last projects could be reached: no network, or a site that wants no more
    /// questions, be it from the start or once some had answered (CAT-06).
    pub(super) fn is_offline(&self) -> bool {
        self.silent.load(Ordering::Relaxed) >= 2 * STATUS_CONCURRENCY
    }
}

/// The states kept, project by project: one that cannot be read costs none of the others (CAT-05).
pub(super) fn kept_states(text: &str) -> HashMap<String, CatalogItemStatus> {
    let read = serde_json::from_str(text).unwrap_or_default();
    crate::own_files::mend(read, &serde_json::json!({})).map(|(all, _)| all).unwrap_or_default()
}

/// Tells, for each catalog item id, whether its project still exists and has published a
/// release, so dead entries can be flagged before anyone tries to install them. Results are
/// cached for 12 hours; `force` checks every project again. A project that cannot be checked
/// keeps its last known status, and has none if it was never checked.
pub async fn check_catalog_status(
    items: &[CatalogItem],
    force: bool,
) -> HashMap<String, CatalogItemStatus> {
    // One at a time: two, asked for at once, each checked every project, and the slower one wrote the
    // older states last (CAT-11)
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let asked = Utc::now();
    let _one = ONE.lock().await;
    let cache_path = catalog_status_path();
    let mut cache = kept_states(&crate::own_files::read(&cache_path).ok().flatten().unwrap_or_default());

    // Forced, what was checked since it was asked for is as new as it gets
    let recent = |state: &CatalogItemStatus| if force { checked_since(state, asked) } else { is_fresh(state) };
    let mut to_check: Vec<String> = items
        .iter()
        .map(|i| i.repo.clone())
        .filter(|r| !cache.get(&repo_key(r)).is_some_and(recent))
        .collect();
    to_check.sort_by_key(|r| repo_key(r));
    to_check.dedup_by_key(|r| repo_key(r));

    if !to_check.is_empty() {
        if let (Ok(client), Ok(no_redirect)) = (
            crate::net::http_client(15),
            crate::net::http_client_no_redirect(15),
        ) {
            let outlook = Outlook::default();
            let results: Vec<(String, Option<CatalogItemStatus>)> = stream::iter(to_check)
                .map(|repo| {
                    let (client, no_redirect, outlook) = (client.clone(), no_redirect.clone(), &outlook);
                    async move {
                        if outlook.is_offline() {
                            return (repo_key(&repo), None);
                        }
                        let status = probe_repo(&client, &no_redirect, &repo).await;
                        outlook.record(status.is_some());
                        (repo_key(&repo), status)
                    }
                })
                .buffer_unordered(STATUS_CONCURRENCY)
                .collect()
                .await;
            let learned = results.iter().any(|(_, status)| status.is_some());
            for (key, status) in results {
                if let Some(status) = status {
                    cache.insert(key, status);
                }
            }
            let current: HashSet<String> = items.iter().map(|i| repo_key(&i.repo)).collect();
            cache.retain(|key, _| current.contains(key));
            if let (true, Ok(json)) = (learned, serde_json::to_string_pretty(&cache)) {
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
