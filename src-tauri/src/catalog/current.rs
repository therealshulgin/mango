//! The catalog in use. Mango's own comes first, as last published or as this build has it,
//! whichever is the most recent; the one the player added, if any, completes it.

use super::*;
use super::lookup::listed_or_withdrawn;

static CURRENT: RwLock<Option<Arc<CatalogResponse>>> = RwLock::new(None);
/// One refresh at a time: the one asked for last is the one that stays.
static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The catalog as it stands, at once: what the interface shows is what gets installed.
pub fn current() -> Arc<CatalogResponse> {
    static BUILTIN: OnceLock<Arc<CatalogResponse>> = OnceLock::new();
    let in_use = CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone();
    in_use.unwrap_or_else(|| {
        BUILTIN.get_or_init(|| Arc::new(assemble(Reading::default(), None))).clone()
    })
}

fn set_current(catalog: CatalogResponse) -> Arc<CatalogResponse> {
    let catalog = Arc::new(catalog);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(catalog.clone());
    catalog
}

/// The address of the player's own catalog, if it is one: Mango's is read anyway.
fn added_address(url: &str) -> Option<&str> {
    Some(url.trim()).filter(|u| !u.is_empty() && *u != OFFICIAL_URL)
}

/// At startup: the copies kept by the last run, before any request.
pub fn open(added_url: &str) {
    let kept = |path: &Path, url: &str| Reading { catalog: read_copy(path, url), error: None };
    set_current(assemble(
        kept(&catalog_cache_path(), OFFICIAL_URL),
        added_address(added_url).map(|url| kept(&added_catalog_cache_path(), url)),
    ));
}

/// Reads the catalogs again at their addresses, at most every few hours unless `force`d.
pub async fn refresh(added_url: &str, force: bool) -> Arc<CatalogResponse> {
    let _one = REFRESH.lock().await;
    let (official_copy, added_copy) = (catalog_cache_path(), added_catalog_cache_path());
    // Half of what this build knows gone at once: a broken file, not projects withdrawn
    let least = builtin().0.len() / 2;
    let added = async {
        match added_address(added_url) {
            Some(url) => Some(read(url, &added_copy, 0, force).await),
            None => None,
        }
    };
    let (official, added) = tokio::join!(read(OFFICIAL_URL, &official_copy, least, force), added);
    set_current(assemble(official, added))
}

/// A catalog's date, `2026-12-09` or RFC 3339. None at all, or one that cannot be read, is
/// older than any.
fn dated(updated_at: Option<&str>) -> Option<chrono::DateTime<Utc>> {
    let text = updated_at?.trim();
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|t| t.with_timezone(&Utc))
        .or_else(|_| {
            chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
                .map(|day| day.and_time(chrono::NaiveTime::MIN).and_utc())
        })
        .ok()
}

/// Mango's list as published, over the one of this build: projects added, presented anew or
/// withdrawn since. A project this build knows keeps its address, its page and its folder: a list
/// alone never sends a known project elsewhere.
pub(super) fn over_builtin(builtin: &[CatalogItem], published: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let ids: HashSet<String> = published.iter().map(|i| i.id.to_ascii_lowercase()).collect();
    // A project may take over the folder name of one withdrawn, not of one still listed
    let still: Vec<CatalogItem> = builtin
        .iter()
        .filter(|b| ids.contains(&b.id.to_ascii_lowercase()))
        .cloned()
        .collect();
    let mut out: Vec<CatalogItem> = Vec::with_capacity(published.len());
    for item in published {
        match still.iter().find(|b| b.id.eq_ignore_ascii_case(&item.id)) {
            Some(known) => out.push(presented_anew(known, item)),
            None if folder_taken(&still, &item) || folder_taken(&out, &item) => {}
            None => out.push(item),
        }
    }
    out
}

/// Never install a project into the folder of another one.
fn folder_taken(items: &[CatalogItem], item: &CatalogItem) -> bool {
    items.iter().any(|x| x.default_folder_name.eq_ignore_ascii_case(&item.default_folder_name))
}

/// `known` with the texts, cover, cartridge IDs and recommendation of `item`, the same project in
/// another list.
fn presented_anew(known: &CatalogItem, item: CatalogItem) -> CatalogItem {
    CatalogItem {
        id: known.id.clone(),
        repo: known.repo.clone(),
        website: known.website.clone(),
        adapter: known.adapter.clone(),
        default_folder_name: known.default_folder_name.clone(),
        n64_ids: if item.n64_ids.is_empty() { known.n64_ids.clone() } else { item.n64_ids },
        // What Mango puts in the game's folder stays Mango's word
        rom: known.rom.clone(),
        setup: known.setup.clone(),
        exe: known.exe.clone(),
        // A list that says nothing of Linux is not one that withdraws it
        linux: item.linux.or(known.linux),
        ..item
    }
}

/// The projects to choose from on `os`. On Linux, projects with a Linux build and added catalog
/// items. Proton (`use_proton`) adds none yet: an install takes the Linux build of a project and no
/// other, so one without it would end in `RELEASE_NO_LINUX`.
pub(super) fn offered_on_with_proton(
    os: Os,
    _use_proton: bool,
    catalog: &CatalogResponse,
) -> CatalogResponse {
    let here = |item: &CatalogItem| os == Os::Windows || item.linux == Some(true) || item.added;
    CatalogResponse {
        items: catalog.items.iter().filter(|i| here(i)).cloned().collect(),
        ..catalog.clone()
    }
}

/// The projects to choose from on `os` natively (without Proton).
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn offered_on(os: Os, catalog: &CatalogResponse) -> CatalogResponse {
    offered_on_with_proton(os, false, catalog)
}

/// The catalog as the interface shows it on this system. The whole of it stays `current`: a game
/// is known by it even where its project could not be installed.
pub fn offered() -> CatalogResponse {
    let use_proton = Os::HERE == Os::Linux
        && crate::config::load_config().use_proton
        && !crate::launcher::proton::detect_protons().is_empty();
    offered_on_with_proton(Os::HERE, use_proton, &current())
}

/// A catalog the player added, on top of Mango's: it may present a project anew and bring others,
/// never withdraw or redirect one. What Mango recommends stays Mango's word, and what it starts a
/// game with. A project Mango knows under another name is no other project: its games would be
/// prepared and started as the added list says, those of a project withdrawn included. A project it
/// brings never learns where the player's discs are, nor gets one of their ROMs, nor names a folder
/// outside its own, nor has Mango set it up as one of those it knows.
pub(super) fn merge_catalog(mango: Vec<CatalogItem>, added: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut merged = mango;
    for item in added {
        match merged.iter().position(|x| x.id.eq_ignore_ascii_case(&item.id)) {
            Some(at) => {
                let known = &merged[at];
                let (recommended, play_args) = (known.recommended, known.play_args.clone());
                let (disc, saves) = (known.disc.clone(), known.saves.clone());
                // Its console too: its games installed take the one of the catalog in use
                let platform = known.platform.clone();
                let item = CatalogItem { recommended, play_args, disc, saves, platform, added: false, ..item };
                merged[at] = presented_anew(known, item);
            }
            None if folder_taken(&merged, &item) || listed_or_withdrawn(&merged, &item.repo).is_some() => {}
            None => {
                let item = CatalogItem {
                    recommended: false,
                    rom: None,
                    setup: None,
                    disc: None,
                    saves: Vec::new(),
                    added: true,
                    ..item
                };
                merged.push(item);
            }
        }
    }
    merged
}

/// The projects of Mango's list on a console this build knows: those of a later one are a later build's,
/// as the ones whose setup it does not know (`sanitize_remote_item`). A list the player adds may show
/// others, under consoles of their own.
fn known_here(items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    items.into_iter().filter(|item| crate::config::CONSOLES.contains(&item.platform.as_str())).collect()
}

/// The built-in projects of `newer_items`, which a copy kept by Mango 0.8.1 could not hold, nor withdraw.
fn newer_than_081(builtin: &[CatalogItem], items: &[CatalogItem]) -> Vec<CatalogItem> {
    let newer = builtin_newer_ids();
    builtin
        .iter()
        .filter(|b| newer.contains(&b.id.to_ascii_lowercase()))
        .filter(|b| !items.iter().any(|i| i.id.eq_ignore_ascii_case(&b.id)) && !folder_taken(items, b))
        .cloned()
        .collect()
}

/// The catalog in use, from what was read of Mango's and of the player's own.
pub(super) fn assemble(official: Reading, added: Option<Reading>) -> CatalogResponse {
    let (builtin, built_at) = builtin();
    // An older one would bring back what this build has changed since: a copy kept from before an
    // update of Mango, or a list not published yet
    let published = official
        .catalog
        .filter(|c| dated(c.updated_at.as_deref()) >= dated(built_at.as_deref()));
    let mut catalog = match published {
        Some(c) => {
            let mut items = over_builtin(builtin, known_here(c.items));
            if !c.whole {
                items.extend(newer_than_081(builtin, &items));
            }
            CatalogResponse {
                items,
                source: if c.live { "remote" } else { "cache" }.into(),
                updated_at: c.updated_at,
                warning: official.error,
            }
        }
        None => CatalogResponse {
            items: builtin.clone(),
            source: "builtin".into(),
            updated_at: built_at.clone(),
            warning: official.error,
        },
    };
    if let Some(added) = added {
        if let Some(c) = added.catalog {
            catalog.items = merge_catalog(catalog.items, c.items);
        }
        catalog.warning = catalog.warning.or(added.error);
    }
    catalog
}
