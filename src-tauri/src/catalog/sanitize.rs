//! Checks on the entries of a remote catalog: ids, install folders, repositories and accent
//! colours safe to use, and texts bounded. An entry that fails them is dropped.

use super::*;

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
    !crate::guards::is_device_name(name)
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
        // The updater refuses longer hosts (parse_and_validate_repo)
        host.len() <= 120
            && host.contains('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            && crate::net::check_https_url(&format!("https://{}/", host)).is_ok()
    } else {
        let parts: Vec<&str> = repo.split('/').collect();
        parts.len() == 2 && is_repo_segment(parts[0]) && is_repo_segment(parts[1])
    }
}

/// `#RRGGBB`: the interface adds an opacity to it.
pub fn is_valid_accent(color: &str) -> bool {
    let hex = color.strip_prefix('#').unwrap_or("");
    hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn bounded_tags(tags: Vec<String>) -> Vec<String> {
    tags.into_iter()
        .take(12)
        .map(|t| truncate_chars(&t, 40))
        .collect()
}

/// What a catalog may add to a game's command line: four plain words at most, never a path, a space
/// nor a quote that the game or Windows could read as more ("--game", "dk64").
fn plain_args(args: Vec<String>) -> Vec<String> {
    let plain = |arg: &String| {
        (1..=40).contains(&arg.len())
            && arg.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:=".contains(&b))
            && !arg.starts_with(['.', ':', '='])
    };
    if args.len() <= 4 && args.iter().all(plain) {
        args
    } else {
        Vec::new()
    }
}

/// Drops remote entries that could escape the install folder or point at a non-public source,
/// and bounds every text: half a million tags froze the catalog for 20 seconds (NET-16, UI-10).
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
        .filter(|w| w.len() <= 600 && crate::net::check_https_url(w).is_ok());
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
    item.description_en = item.description_en.map(|d| truncate_chars(&d, 2000));
    item.tags = bounded_tags(item.tags);
    item.tags_en = bounded_tags(item.tags_en);
    item.n64_ids = item
        .n64_ids
        .into_iter()
        .filter(|id| id.len() == 2 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(|id| id.to_ascii_uppercase())
        .take(8)
        .collect();
    item.play_args = plain_args(item.play_args);
    item.rom = item.rom.filter(crate::recomp_setup::is_sound);
    item.disc = item.disc.filter(crate::recomp_setup::is_sound_disc);
    item.saves = item.saves.into_iter().filter(|s| crate::recomp_setup::is_saves_place(s)).take(6).collect();
    // A setup this build does not know is a later Mango's: so is its project
    if item.setup.as_deref().is_some_and(|s| crate::recomp_setup::Setup::named(s).is_none()) {
        return None;
    }
    item.exe = item.exe.filter(|e| crate::recomp_setup::is_plain_exe_name(e));
    Some(item)
}

pub(super) fn sanitize_remote_items(items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .take(MAX_CATALOG_ITEMS)
        .filter_map(sanitize_remote_item)
        // Ids name files too (staging, icons): on Windows `TOTK-RECOMP` and `totk-recomp` collide
        .filter(|i| seen.insert(i.id.to_ascii_lowercase()))
        .collect()
}
