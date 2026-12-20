//! Reading a catalog at its address: downloaded, checked entry by entry, and kept on this PC for
//! the next launch or for when the address does not answer.

use super::*;

/// A catalog as published at an address.
#[derive(Debug, Clone)]
pub(super) struct Published {
    pub(super) items: Vec<CatalogItem>,
    pub(super) updated_at: Option<String>,
    /// Read from its address just now, not from the copy kept.
    pub(super) live: bool,
    /// With every list as published. A copy kept by Mango 0.8.1 holds only the lists it read: it never
    /// withdrew the projects of `newer_items`.
    pub(super) whole: bool,
}

/// What came of reading an address: its catalog, live or kept, and why it could not be read again.
#[derive(Debug, Clone, Default)]
pub(super) struct Reading {
    pub(super) catalog: Option<Published>,
    pub(super) error: Option<String>,
}

/// Reads a catalog's entries one by one: one this build cannot read (an adapter added later, a
/// missing field) is skipped instead of the whole catalog (NET-06), unless this build knows its
/// project: still listed, it has not been withdrawn, and stays as this build has it. So does one
/// whose setup or console is a later Mango's (N-7). A list of which no entry can be read is
/// refused, so that the last good copy stays in use.
fn read_items(values: Vec<serde_json::Value>) -> Result<Vec<CatalogItem>, String> {
    let listed = values.len();
    let known = |entry: &serde_json::Value| {
        let id = entry.get("id")?.as_str()?;
        builtin().0.iter().find(|b| b.id.eq_ignore_ascii_case(id)).cloned()
    };
    let later = |item: &CatalogItem| {
        item.setup.as_deref().is_some_and(|setup| crate::recomp_setup::Setup::named(setup).is_none())
            || !crate::config::CONSOLES.contains(&item.platform.as_str())
    };
    let items: Vec<CatalogItem> = values
        .iter()
        .filter_map(|entry| match CatalogItem::deserialize(entry).ok() {
            Some(item) if !later(&item) => Some(item),
            other => known(entry).or(other),
        })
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
        let updated_at = env.updated_at.clone();
        return Ok((read_items(env.all())?, updated_at));
    }
    if let Ok(list) = serde_json::from_str::<Vec<serde_json::Value>>(raw) {
        return Ok((read_items(list)?, None));
    }
    Err(INVALID_CATALOG.into())
}

/// The copy kept of the catalog at `url`, never the one of a catalog configured before: the old
/// catalog used to stay installable under the new address while it failed (NET-07). One with fewer
/// than `least` projects is no more a catalog than such a download (CAT-04).
pub(super) fn read_copy(path: &Path, url: &str, least: usize) -> Option<Published> {
    let raw = fs::read_to_string(path).ok()?;
    let kept: RemoteCatalogEnvelope<serde_json::Value> =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if kept.source_url.as_deref() != Some(url) {
        return None;
    }
    let (updated_at, whole) = (kept.updated_at.clone(), kept.kept_whole);
    let items = read_items(kept.all()).ok().filter(|items| enough(items, least))?;
    Some(Published { items, updated_at, live: false, whole })
}

/// `items` has at least `least` projects of consoles this Mango knows.
fn enough(items: &[CatalogItem], least: usize) -> bool {
    let known = |item: &&CatalogItem| crate::config::CONSOLES.contains(&item.platform.as_str());
    items.iter().filter(known).count() >= least
}

/// Keeps the catalog at `url` as it was published, every list apart: an older Mango reads from it the
/// lists it knows, and never shows a project of another; a later one finds there the lists this one
/// does not know.
pub(super) fn keep_copy(path: &Path, url: &str, body: &str) {
    let mut copy = match serde_json::from_str::<serde_json::Value>(body.trim_start_matches('\u{feff}')) {
        Ok(serde_json::Value::Array(items)) => serde_json::json!({ "items": items }),
        Ok(object @ serde_json::Value::Object(_)) => object,
        _ => return,
    };
    copy["source_url"] = url.into();
    copy["kept_whole"] = true.into();
    let written = serde_json::to_string(&copy)
        .map_err(|e| e.to_string())
        .and_then(|json| write_atomic(path, json.as_bytes()));
    if let Err(e) = written {
        eprintln!("[mango] catalog copy not kept: {}", e);
    }
}

/// A catalog just downloaded. With fewer than `least` projects, the file is taken for one cut
/// short or emptied by mistake.
pub(super) fn catalog_in(body: &[u8], least: usize) -> Result<Published, String> {
    let (items, updated_at) = parse_catalog_json(&String::from_utf8_lossy(body))?;
    if !enough(&items, least) {
        return Err(INVALID_CATALOG.into());
    }
    Ok(Published { items, updated_at, live: true, whole: true })
}

/// Public https only, and of a bounded size: the catalog, and the text it came as.
async fn download(url: &str, least: usize) -> Result<(Published, String), String> {
    let address = crate::net::validate_public_https_url(url).await?;
    let resp = crate::net::http_client(10)?
        .get(address)
        .send()
        .await
        .map_err(|e| format!("NETWORK_FAILED|{}", e))?;
    if !resp.status().is_success() {
        return Err(format!("CATALOG_HTTP|{}", resp.status().as_u16()));
    }
    let body = crate::net::read_body_limited(resp, MAX_CATALOG_BYTES).await?;
    let catalog = catalog_in(&body, least)?;
    Ok((catalog, String::from_utf8_lossy(&body).into_owned()))
}

/// The catalog at `url`: its copy while that is recent, unless `force`d, else the address itself,
/// else the copy again, whatever its age.
pub(super) async fn read(url: &str, copy_path: &Path, least: usize, force: bool) -> Reading {
    let copy = read_copy(copy_path, url, least);
    let recent = fs::metadata(copy_path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age < REFRESH_AFTER);
    if copy.is_some() && recent && !force {
        return Reading { catalog: copy, error: None };
    }
    match download(url, least).await {
        Ok((catalog, body)) => {
            keep_copy(copy_path, url, &body);
            Reading { catalog: Some(catalog), error: None }
        }
        Err(e) => Reading { catalog: copy, error: Some(e) },
    }
}
