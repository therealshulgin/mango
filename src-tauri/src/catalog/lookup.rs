//! Finding a project of the catalog in use by its repository, its game's name or its N64
//! cartridge ID: the console, cover and repository of an installed game come from there.

use super::*;

/// The project published from `repo`, however it is written.
pub fn find_by_repo(repo: &str) -> Option<CatalogItem> {
    listed_or_withdrawn(&current().items, repo).cloned()
}

/// A project withdrawn from the published list can no longer be installed, but its installed games
/// keep what this build knows of it: their console, and the repository of their updates.
pub(super) fn listed_or_withdrawn<'a>(items: &'a [CatalogItem], repo: &str) -> Option<&'a CatalogItem> {
    by_repo(items, repo).or_else(|| by_repo(&builtin().0, repo))
}

/// The project of the game named `name` on `platform` (e.g. `Switch 2` Ocarina of Time rather
/// than the N64 port).
pub fn find_by_name_and_platform(name: &str, platform: &str) -> Option<CatalogItem> {
    by_name_and_platform(&current().items, name, platform).cloned()
}

/// The project of the game named `name`, compared on letters and digits with the game's title,
/// the project's name, the folder Mango installs it in and its repository's name. `None` when
/// projects of that name are for different consoles (Ocarina of Time has an N64 port and a
/// Switch 2 one).
pub fn find_by_name(name: &str) -> Option<CatalogItem> {
    by_name(&current().items, name).cloned()
}

/// The box of the N64 game with this two-letter cartridge ID, from a project that recompiles it:
/// the same game's cover whatever the region its ROM was dumped from.
pub fn cover_by_n64_id(cartridge: &str) -> Option<String> {
    cover_in(&current().items, cartridge)
}

/// `owner/name` for GitHub and `host/owner/name` elsewhere, lowercase, from any way to write it.
/// The host counts: an installed game takes its updates from the project found here, and the same
/// two names on another host are somebody else's.
fn address(repo: &str) -> String {
    let lc = repo.trim().trim_end_matches('/').to_ascii_lowercase();
    let mut rest = lc.as_str();
    for prefix in ["forgejo:", "https://", "github.com/"] {
        rest = rest.strip_prefix(prefix).unwrap_or(rest);
    }
    rest.strip_suffix(".git").unwrap_or(rest).to_string()
}

pub(super) fn by_repo<'a>(items: &'a [CatalogItem], repo: &str) -> Option<&'a CatalogItem> {
    let wanted = address(repo);
    if wanted.is_empty() {
        return None;
    }
    items.iter().find(|i| address(&i.repo) == wanted)
}

pub(super) fn by_name_and_platform<'a>(
    items: &'a [CatalogItem],
    name: &str,
    platform: &str,
) -> Option<&'a CatalogItem> {
    let key = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let wanted = key(name);
    if wanted.is_empty() || platform.trim().is_empty() {
        return None;
    }
    items.iter().find(|i| {
        if !i.platform.eq_ignore_ascii_case(platform) {
            return false;
        }
        let repo_name = i.repo.rsplit('/').next().unwrap_or("");
        [i.name.as_str(), i.project_name.as_str(), i.default_folder_name.as_str(), repo_name]
            .iter()
            .any(|n| key(n) == wanted)
    })
}

pub(super) fn by_name<'a>(items: &'a [CatalogItem], name: &str) -> Option<&'a CatalogItem> {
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
    let mut named = items.iter().filter(|i| {
        let repo_name = i.repo.rsplit('/').next().unwrap_or("");
        [i.name.as_str(), i.project_name.as_str(), i.default_folder_name.as_str(), repo_name]
            .iter()
            .any(|n| key(n) == wanted)
    });
    let first = named.next()?;
    named.all(|i| i.platform == first.platform).then_some(first)
}

pub(super) fn cover_in(items: &[CatalogItem], cartridge: &str) -> Option<String> {
    if cartridge.len() != 2 {
        return None;
    }
    items
        .iter()
        .filter(|item| item.n64_ids.iter().any(|id| id.eq_ignore_ascii_case(cartridge)))
        .find_map(|item| item.cover_url.clone())
}
