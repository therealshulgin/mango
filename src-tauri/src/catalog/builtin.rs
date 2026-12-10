//! The catalog compiled into Mango, and the lookups of its projects by repository, game name or
//! N64 cartridge ID.

use super::*;

/// Mango's built-in catalog. It lives in `catalog.json` at the root of the repository and is
/// compiled into the executable; the same file can also be served as a remote catalog.
pub(super) const BUILTIN_CATALOG_JSON: &str = include_str!("../../../catalog.json");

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

/// The box of the N64 game with this two-letter cartridge ID, from a built-in project that
/// recompiles it: the same game's cover whatever the region its ROM was dumped from.
pub fn builtin_cover_by_n64_id(cartridge: &str) -> Option<String> {
    if cartridge.len() != 2 {
        return None;
    }
    builtin_items()
        .iter()
        .filter(|item| item.n64_ids.iter().any(|id| id.eq_ignore_ascii_case(cartridge)))
        .find_map(|item| item.cover_url.clone())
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

/// The built-in catalog project of the game named `name`, compared on letters and digits with
/// the game's title, the project's name, the folder Mango installs it in and its repository's
/// name. `None` when projects of that name are for different consoles (Ocarina of Time has an
/// N64 port and a Switch 2 one).
pub fn find_builtin_by_name(name: &str) -> Option<&'static CatalogItem> {
    let key = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let wanted = key(name);
    if wanted.is_empty() {
        return None;
    }
    let mut named = builtin_items().iter().filter(|i| {
        let repo_name = i.repo.rsplit('/').next().unwrap_or("");
        [i.name.as_str(), i.project_name.as_str(), i.default_folder_name.as_str(), repo_name]
            .iter()
            .any(|n| key(n) == wanted)
    });
    let first = named.next()?;
    named.all(|i| i.platform == first.platform).then_some(first)
}
