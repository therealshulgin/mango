//! Choosing the release to install on GitHub's public pages, which do not count against the API
//! quota (60 requests an hour without an account): `/releases/latest` tells the newest stable
//! release, `releases.atom` the recent ones, and `/releases/expanded_assets/<tag>` the files of
//! one of them. Forgejo projects keep their API, which has no such quota.

use super::*;
use crate::system::Os;
use crate::catalog::{
    interpret_latest_redirect, parse_release_feed, percent_decode, read_body_prefix, FeedRelease,
    LatestRelease,
};

/// An `expanded_assets` page lists a release's files in a few dozen KiB.
const MAX_ASSETS_PAGE_BYTES: usize = 2 * 1024 * 1024;
/// Enough of a releases feed for its recent entries; the rest is release notes.
const FEED_BYTES: usize = 256 * 1024;
/// Recent releases looked at when the latest stable one has no build for this system.
const RECENT_RELEASES: usize = 6;

/// A tag in a github.com address: `v1.0+build7` becomes `v1.0%2Bbuild7`. `/`, which GitHub keeps
/// in its own addresses, stays.
pub(super) fn encode_tag(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    for b in tag.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Turns the file list of `github.com/<repo>/releases/expanded_assets/<tag>` into the shape of
/// GitHub API release assets (`name`, `size`, `browser_download_url`). Only the release's own
/// files, on github.com itself: the source code archives GitHub adds are not among them.
pub(crate) fn parse_expanded_assets(html: &str) -> Vec<Value> {
    html.split("<li")
        .skip(1)
        .filter_map(|block| {
            let (_, after) = block.split_once("href=\"")?;
            let (raw_href, _) = after.split_once('"')?;
            let href = raw_href.replace("&amp;", "&");
            if !href.starts_with('/') || href.starts_with("//") || !href.contains("/releases/download/")
            {
                return None;
            }
            let name = percent_decode(href.rsplit('/').next()?);
            // Shown as "466 MB": only used to prefer the bigger of two equally good files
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
            let updated_at = block
                .split_once("<relative-time")
                .and_then(|(_, rest)| rest.split_once("datetime=\""))
                .and_then(|(_, rest)| rest.split_once('"'))
                .map(|(dt, _)| dt.trim().to_string())
                .filter(|dt| !dt.is_empty());
            Some(serde_json::json!({
                "name": name,
                "size": size,
                "browser_download_url": format!("https://github.com{}", href),
                "updated_at": updated_at,
            }))
        })
        .collect()
}

/// The build for `os` among the files of one release, read on its `expanded_assets` page.
/// `None` when the page cannot be read, `Some(None)` when the release has no such build.
async fn asset_on_page(
    os: Os,
    client: &reqwest::Client,
    base: &str,
    tag: &str,
) -> Option<Option<ReleaseAsset>> {
    let url = format!("{}/releases/expanded_assets/{}", base, encode_tag(tag));
    let validated = crate::net::validate_public_https_url(&url).await.ok()?;
    let resp = client.get(validated).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = crate::net::read_body_limited(resp, MAX_ASSETS_PAGE_BYTES).await.ok()?;
    Some(pick_asset(os, &parse_expanded_assets(&String::from_utf8_lossy(&body))))
}

/// The release Mango installs for a GitHub project, found on its public pages like the API would
/// find it: its latest stable release when it has a build for this system, else the newest recent
/// release that has one. `None` for a Forgejo project, and whenever the pages do not tell
/// (unreachable, changed, no such build among the recent releases): the API decides then.
pub(crate) async fn release_from_pages(repo: &str, installed: &InstalledRelease<'_>) -> Option<UpdateInfo> {
    release_on_pages_for(Os::HERE, repo, installed).await
}

#[cfg(test)]
pub(crate) async fn release_on_pages(
    os: Os,
    repo: &str,
    current_version: Option<&str>,
) -> Option<UpdateInfo> {
    release_on_pages_for(
        os,
        repo,
        &InstalledRelease {
            version: current_version,
            tag: None,
            released_at: None,
        },
    )
    .await
}

pub(crate) async fn release_on_pages_for(
    os: Os,
    repo: &str,
    installed: &InstalledRelease<'_>,
) -> Option<UpdateInfo> {
    let (owner, name) = repo.trim().split_once('/')?;
    if !valid_repo_segment(owner) || !valid_repo_segment(name) {
        return None;
    }
    let no_redirect = crate::net::http_client_no_redirect(15).ok()?;
    let client = crate::net::http_client(25).ok()?;

    // The newest stable release, following a renamed repository like GitHub does
    let mut base = format!("https://github.com/{}/{}", owner, name);
    let mut stable: Option<String> = None;
    let mut known = false;
    for _ in 0..3 {
        let url = format!("{}/releases/latest", base);
        let validated = crate::net::validate_public_https_url(&url).await.ok()?;
        let resp = no_redirect.head(validated).send().await.ok()?;
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        match interpret_latest_redirect(resp.status().as_u16(), location.as_deref()) {
            LatestRelease::Stable(tag) => {
                stable = Some(tag);
                known = true;
                break;
            }
            LatestRelease::NoStable => {
                known = true;
                break;
            }
            LatestRelease::Moved(next) if next.starts_with("https://github.com/") => {
                base = next.trim_end_matches("/releases/latest").to_string();
            }
            LatestRelease::Moved(_) | LatestRelease::Missing | LatestRelease::Unknown => {
                return None
            }
        }
    }
    if !known {
        return None;
    }

    // A release found in the feed has its title and date there. The latest stable release is
    // known from a redirect and its files page, which carries each asset's upload timestamp.
    let found = |tag: &str, asset: ReleaseAsset, prerelease: bool, feed: Option<&FeedRelease>| {
        let published_at = newest_timestamp(
            asset.updated_at.as_deref(),
            feed.and_then(|r| r.date.as_deref()),
        );
        let has_update = is_newer_release(
            installed,
            tag,
            (!published_at.is_empty()).then_some(published_at.as_str()),
        );
        UpdateInfo {
            current_version: installed.version.map(String::from),
            latest_version: tag.to_string(),
            release_name: feed
                .and_then(|r| r.title.clone())
                .unwrap_or_else(|| tag.to_string()),
            published_at,
            release_url: format!("{}/releases/tag/{}", base, encode_tag(tag)),
            download_url: Some(asset.url),
            asset_name: Some(asset.name),
            has_update,
            prerelease,
        }
    };

    if let Some(tag) = &stable {
        if let Some(asset) = asset_on_page(os, &client, &base, tag).await? {
            return Some(found(tag, asset, false, None));
        }
    }

    // No stable release, or none with such a build: the recent ones, newest first
    let feed_url = format!("{}/releases.atom", base);
    let validated = crate::net::validate_public_https_url(&feed_url).await.ok()?;
    let resp = client.get(validated).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = read_body_prefix(resp, FEED_BYTES).await?;
    let releases = parse_release_feed(&String::from_utf8_lossy(&body))?;
    let stable_at = stable
        .as_ref()
        .and_then(|s| releases.iter().position(|r| &r.tag == s));
    for (i, release) in releases.iter().enumerate().take(RECENT_RELEASES) {
        if Some(i) == stable_at {
            continue;
        }
        if let Some(asset) = asset_on_page(os, &client, &base, &release.tag).await? {
            // Newer than the latest stable release, or without any: a prerelease
            let prerelease = stable_at.map_or(true, |at| i < at);
            return Some(found(&release.tag, asset, prerelease, Some(release)));
        }
    }
    None
}
