//! The catalog served at the address set in the settings: downloaded, kept in a local cache,
//! read entry by entry and merged with the built-in one.

use super::*;

pub(super) fn merge_catalog(builtin: Vec<CatalogItem>, remote: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut merged = builtin;
    for item in remote {
        if let Some(slot) = merged.iter_mut().find(|x| x.id.eq_ignore_ascii_case(&item.id)) {
            // A remote catalog may refresh presentation fields of a built-in project, but never
            // redirect where it is downloaded from or how it is installed.
            let id = std::mem::take(&mut slot.id);
            let repo = std::mem::take(&mut slot.repo);
            let adapter = slot.adapter.clone();
            let folder = std::mem::take(&mut slot.default_folder_name);
            let n64_ids = std::mem::take(&mut slot.n64_ids);
            *slot = item;
            slot.id = id;
            slot.repo = repo;
            slot.adapter = adapter;
            slot.default_folder_name = folder;
            // A remote catalog without cartridge IDs keeps the built-in ones
            if slot.n64_ids.is_empty() {
                slot.n64_ids = n64_ids;
            }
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

/// Reads a catalog's entries one by one: one this build cannot read (an adapter added later, a
/// missing field) is skipped instead of the whole catalog (NET-06). A list of which no entry can
/// be read is refused, so that the last good copy stays in use.
fn read_items(values: Vec<serde_json::Value>) -> Result<Vec<CatalogItem>, String> {
    let listed = values.len();
    let items: Vec<CatalogItem> = values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect();
    if items.len() < listed {
        eprintln!("[mango] catalog: {} unreadable entries skipped", listed - items.len());
    }
    if listed > 0 && items.is_empty() {
        return Err(INVALID_CATALOG.into());
    }
    Ok(sanitize_remote_items(items))
}

pub(super) fn parse_catalog_json(raw: &str) -> Result<(Vec<CatalogItem>, Option<String>), String> {
    let raw = raw.trim_start_matches('\u{feff}');
    if let Ok(env) = serde_json::from_str::<RemoteCatalogEnvelope<serde_json::Value>>(raw) {
        return Ok((read_items(env.items)?, env.updated_at));
    }
    if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(raw) {
        return Ok((read_items(list)?, None));
    }
    Err(INVALID_CATALOG.into())
}

/// The cached copy of the catalog at `url`, never the one of a catalog configured before: the
/// old catalog used to stay installable under the new address while it failed (NET-07).
pub(super) fn read_cache_for(
    cache_path: &std::path::Path,
    url: &str,
) -> Option<(Vec<CatalogItem>, Option<String>)> {
    let raw = fs::read_to_string(cache_path).ok()?;
    let cached: RemoteCatalogEnvelope<serde_json::Value> =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if cached.source_url.as_deref() != Some(url) {
        return None;
    }
    Some((read_items(cached.items).ok()?, cached.updated_at))
}

pub fn export_builtin_catalog_json() -> String {
    let env = RemoteCatalogEnvelope {
        updated_at: Some(Utc::now().to_rfc3339()),
        source_url: None,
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
    let recent = fs::metadata(&cache_path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age < Duration::from_secs(6 * 3600));
    if !force_refresh && recent {
        if let Some((items, updated_at)) = read_cache_for(&cache_path, url) {
            return CatalogResponse {
                items: merge_catalog(builtin, items),
                source: "cache".into(),
                source_url: Some(url.to_string()),
                updated_at,
                warning: None,
            };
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
                            source_url: Some(url.to_string()),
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
    if let Some((items, updated_at)) = read_cache_for(cache_path, url) {
        return CatalogResponse {
            items: merge_catalog(builtin, items),
            source: "cache".into(),
            source_url: Some(url.to_string()),
            updated_at,
            warning: Some(err),
        };
    }
    CatalogResponse {
        items: builtin,
        source: "builtin".into(),
        source_url: Some(url.to_string()),
        updated_at: None,
        warning: Some(err),
    }
}
