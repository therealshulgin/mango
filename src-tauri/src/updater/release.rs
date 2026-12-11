//! Which release to install: versions, the Windows build among its files, and reading the
//! GitHub / Forgejo release APIs.

use super::*;

/// How many recent releases are read when a project has no usable "latest" release.
pub(super) const RELEASE_PAGE: usize = 30;

pub(super) struct ReleaseEndpoints {
    /// The newest stable release, as GitHub/Forgejo define "latest".
    latest: String,
    /// Recent releases of every kind, prereleases included.
    list: String,
    /// Human-facing releases page, used when a release has no `html_url`.
    web: String,
}

pub(super) fn parse_and_validate_repo(repo: &str) -> Result<ReleaseEndpoints, String> {
    let trimmed = repo.trim();
    if let Some(rest) = trimmed.strip_prefix("forgejo:") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() != 3 {
            return Err(format!("REPO_INVALID|{}", trimmed));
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
            return Err(format!("REPO_INVALID|{}", trimmed));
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
            return Err(format!("REPO_INVALID|{}", trimmed));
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
pub(super) struct ParsedVersion {
    nums: Vec<u64>,
    pre: Option<String>,
}

pub(super) fn parse_version(raw: &str) -> Option<ParsedVersion> {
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

/// The words and the numbers of a prerelease, apart: `beta10` comes after `beta9`.
fn prerelease_parts(pre: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    for mut field in pre.split(['.', '-']) {
        while let Some(first) = field.chars().next() {
            let number = first.is_ascii_digit();
            let end = field.find(|c: char| c.is_ascii_digit() != number).unwrap_or(field.len());
            let (part, rest) = field.split_at(end);
            parts.push(part);
            field = rest;
        }
    }
    parts
}

pub(super) fn compare_prerelease(cur: &str, lat: &str) -> std::cmp::Ordering {
    let cur_parts = prerelease_parts(cur);
    let lat_parts = prerelease_parts(lat);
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
pub(super) fn score_windows_asset(name: &str, cpu_has_avx2: bool) -> Option<i32> {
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

pub(super) fn cpu_has_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        true
    }
}

pub(super) fn pick_windows_asset(assets: &[Value]) -> Option<ReleaseAsset> {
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

pub(super) fn release_assets(release: &Value) -> &[Value] {
    release
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|v| v.as_slice())
        .unwrap_or(&[])
}

pub(super) fn release_timestamp(release: &Value) -> i64 {
    ["published_at", "created_at"]
        .iter()
        .find_map(|k| release.get(*k).and_then(|v| v.as_str()))
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
        .unwrap_or(0)
}

/// Explains a failed release lookup. GitHub answers 403 or 429 once its anonymous quota
/// (60 requests per hour) runs out, with the reset time in a header.
pub(super) fn release_http_failure(repo: &str, resp: &reqwest::Response) -> String {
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
    format!("RELEASE_HTTP|{}|{}", repo, resp.status())
}

/// GETs a release API document; `Ok(None)` when the server answers 404.
/// A release document, or the list of the 30 latest ones, stays far below this: a list of 30
/// releases with long notes weighs a few hundred KiB.
pub(super) const MAX_RELEASE_JSON_BYTES: usize = 8 * 1024 * 1024;

pub(super) async fn get_release_json(
    client: &reqwest::Client,
    url: &str,
    repo: &str,
) -> Result<Option<Value>, String> {
    let validated = crate::net::validate_public_https_url(url).await?;
    let resp = client
        .get(validated)
        .send()
        .await
        .map_err(|e| format!("NETWORK_FAILED|{}", e))?;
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
/// A GitHub project is looked up on its public release pages first: the API, limited to 60
/// requests an hour without an account, is only asked when they do not tell.
pub async fn fetch_latest_release(
    repo: &str,
    current_version: Option<&str>,
) -> Result<UpdateInfo, String> {
    let endpoints = parse_and_validate_repo(repo)?;
    if !repo.trim().starts_with("forgejo:") {
        if let Some(info) = release_from_pages(repo, current_version).await {
            return Ok(info);
        }
    }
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
