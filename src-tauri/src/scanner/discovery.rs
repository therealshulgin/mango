//! Walking the scan folders and the drives, and merging what is found with the library.

use super::*;

pub(super) const IGNORED_SCAN_DIRS: &[&str] = &[
    "romfs",
    "exefs",
    "cache",
    "shader-cache",
    "build-cache",
    "build-kit",
    "tools",
    "python",
    "setup",
    "setup-work",
    "logs",
    "profile",
    "save",
    "saves",
    "mods",
    "sm86",
    "spirv",
    "spirv-renodx",
    "extracted",
    "gamelib-src",
    "zig",
    "fonts",
    "lang",
    "licenses",
    ".downloads",
    ".staging",
    ".git",
    "node_modules",
    "_fritchii",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "appdata",
    "recovery",
];

pub(super) fn should_skip_dir(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lc = name.to_lowercase();
    lc.starts_with('.') || IGNORED_SCAN_DIRS.contains(&lc.as_str())
}

pub(super) fn walk_detect_recursive(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<GameEntry>,
    seen_ids: &mut HashSet<String>,
    walked: &mut HashMap<PathBuf, usize>,
) {
    // Junctions and symbolic links are followed (a game moved to another disk stays found), but
    // a folder reached again, through a loop or two links, is walked again only when more levels
    // are left below it than the first time (a scan folder inside another): a few junctions to
    // their parent multiplied the walk and the games found below them (DATA-04)
    let real = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let levels_left = max_depth.saturating_sub(depth);
    if walked.get(&real).is_some_and(|&levels| levels >= levels_left) {
        return;
    }
    if let Some(found) = detect_known_folder(dir) {
        // Found once, whatever path leads to it
        walked.insert(real, usize::MAX);
        if seen_ids.insert(found.id.clone()) {
            out.push(found);
        }
        // Stop descending inside an identified game root so `game/` or `tools/` isn't double-scanned
        return;
    }
    walked.insert(real, levels_left);

    if depth >= max_depth {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() || should_skip_dir(&p) {
            continue;
        }
        walk_detect_recursive(&p, depth + 1, max_depth, out, seen_ids, walked);
    }
}

/// Scans all configured directories recursively (up to depth 4) and merges discovered games with
/// existing library state. Preserves playtime, custom artwork, manual entries, and keeps games on
/// temporarily disconnected external drives marked as `offline: true`, as well as games whose
/// files went missing (`missing_files`), so a reinstall can repair them.
pub fn scan_and_merge(scan_dirs: &[String], existing: &[GameEntry]) -> Vec<GameEntry> {
    // Emulated games come from the dump folders, not from these: they pass through untouched
    let (emulated, existing): (Vec<GameEntry>, Vec<GameEntry>) = existing
        .iter()
        .cloned()
        .partition(|g| g.adapter == AdapterKind::Emulated);
    let existing = merge_same_folder(existing);
    // The library's ids by folder, in library order
    let mut ids_by_folder: HashMap<String, Vec<String>> = HashMap::new();
    for g in &existing {
        ids_by_folder
            .entry(path_key(Path::new(&g.install_dir)))
            .or_default()
            .push(g.id.clone());
    }
    let mut existing_by_id: HashMap<String, GameEntry> = existing
        .into_iter()
        .map(|g| (g.id.clone(), g))
        .collect();

    let mut seen_ids = HashSet::new();
    let mut walked = HashMap::new();
    let mut fresh_found = Vec::new();

    for root_str in scan_dirs {
        let root = Path::new(root_str);
        if !root.is_dir() {
            continue;
        }
        walk_detect_recursive(root, 0, 4, &mut fresh_found, &mut seen_ids, &mut walked);
    }

    let mut results = Vec::new();
    for found in fresh_found {
        // A folder the library already holds under another id keeps its entry and that id: a
        // catalog project installed without a manifest (`cat-…`) whose next release brought
        // one, a folder added by hand, used to come back as a second game
        let prev = existing_by_id.remove(&found.id).or_else(|| {
            ids_by_folder
                .get(&path_key(Path::new(&found.install_dir)))?
                .iter()
                .find_map(|id| existing_by_id.remove(id))
        });
        let kept_id = prev.as_ref().map(|p| p.id.clone());
        let mut merged = merge_one(found, prev);
        if let Some(id) = kept_id {
            merged.id = id;
        }
        // Its folder is there, manifest included, but its program may not be
        refresh_presence(&mut merged);
        results.push(merged);
    }

    // Keep manual games, existing games still on disk (including unprepared ones), AND games on unplugged drives
    for (_, mut prev) in existing_by_id {
        if is_playable(&prev) {
            prev.offline = false;
            prev.missing_files = false;
            results.push(prev);
        } else if prev.manual
            || !drive_root_exists(&prev.exe_path)
            // Its folder is still there (exe quarantined by an antivirus, being rebuilt...), or
            // the folder holding it is gone with it (drive letter given to another disk, volume
            // not mounted): kept aside, so its play time and artwork come back with it
            || Path::new(&prev.install_dir).is_dir()
            || Path::new(&prev.install_dir)
                .parent()
                .is_some_and(|parent| !parent.is_dir())
        {
            prev.offline = true;
            prev.missing_files = files_missing(&prev);
            results.push(prev);
        }
    }

    results.extend(emulated);
    sort_library(&mut results);
    results
}

/// One entry per folder. A library could hold a game twice, under two ids: a catalog project
/// installed without a manifest (`cat-…`) that a scan found again as `game-…` once a release
/// brought one, or a catalog install into a folder a scan had found, before scans and installs
/// matched folders. The copies become one, with the older id: one given before a scan named the
/// folder after its path (`cat-…`, a game added by hand), else the first. Its settings stay; play
/// times add up, the latest session counts, a cover and an icon are kept, and the game stays
/// hidden only when every copy was (a copy hidden to tidy the library must not hide the game).
pub(super) fn merge_same_folder(entries: Vec<GameEntry>) -> Vec<GameEntry> {
    let mut out: Vec<GameEntry> = Vec::with_capacity(entries.len());
    let mut slot_by_folder: HashMap<String, usize> = HashMap::new();
    for entry in entries {
        let key = path_key(Path::new(&entry.install_dir));
        let Some(&slot) = slot_by_folder.get(&key).filter(|_| !key.is_empty()) else {
            slot_by_folder.insert(key, out.len());
            out.push(entry);
            continue;
        };
        let scan_id = stable_id(Path::new(&out[slot].install_dir));
        let (mut kept, copy) = if out[slot].id == scan_id && entry.id != scan_id {
            (entry, out[slot].clone())
        } else {
            (out[slot].clone(), entry)
        };
        kept.playtime_seconds = kept.playtime_seconds.saturating_add(copy.playtime_seconds);
        // RFC 3339 times in UTC: their text sorts as they do
        if copy.last_played > kept.last_played {
            kept.last_played = copy.last_played;
        }
        kept.hidden = kept.hidden && copy.hidden;
        let usable = |p: &Option<String>| p.as_deref().is_some_and(|p| Path::new(p).is_file());
        if !usable(&kept.cover_path) && usable(&copy.cover_path) {
            kept.cover_path = copy.cover_path;
        }
        if !usable(&kept.icon_path) && usable(&copy.icon_path) {
            kept.icon_path = copy.icon_path;
        }
        if kept.prepared_version.is_none() {
            kept.prepared_version = copy.prepared_version;
        }
        out[slot] = kept;
    }
    out
}

/// The library once a scan of `snapshot` is done, `live` being the library now: a game that
/// changed while the disk was walked (installed, hidden, renamed, played, given a cover,
/// removed) stays as it is now, and the scan decides for the others. The scan's result used to
/// replace the library, losing a game installed meanwhile or bringing back one removed (DATA-B02,
/// UI-04); the next scan looks at those again.
pub fn reconcile_scan(
    scanned: Vec<GameEntry>,
    snapshot: &[GameEntry],
    live: &[GameEntry],
) -> Vec<GameEntry> {
    let before: HashMap<&str, &GameEntry> = snapshot.iter().map(|g| (g.id.as_str(), g)).collect();
    let now: HashMap<&str, &GameEntry> = live.iter().map(|g| (g.id.as_str(), g)).collect();
    let changed = |id: &str| match (before.get(id), now.get(id)) {
        (Some(was), Some(is)) => was != is,
        (None, None) => false,
        _ => true,
    };
    let mut out: Vec<GameEntry> = scanned.into_iter().filter(|g| !changed(&g.id)).collect();
    out.extend(live.iter().filter(|g| changed(&g.id)).cloned());
    sort_library(&mut out);
    out
}

/// Library order, online games before offline ones:
/// 1. recomps never played yet (new installs, "Nouveau"), by name;
/// 2. games played, most recent first, whatever their kind;
/// 3. emulated games never played (the rest of the ROM collection), by name, so that hundreds
///    of ROMs never bury the games actually played.
pub fn sort_library(entries: &mut [GameEntry]) {
    fn bucket(g: &GameEntry) -> u8 {
        match (&g.last_played, g.adapter == AdapterKind::Emulated) {
            (None, false) => 0,
            (Some(_), _) => 1,
            (None, true) => 2,
        }
    }
    entries.sort_by(|a, b| {
        a.offline
            .cmp(&b.offline)
            .then_with(|| bucket(a).cmp(&bucket(b)))
            .then_with(|| match (&a.last_played, &b.last_played) {
                (Some(al), Some(bl)) => bl.cmp(al),
                _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            })
    });
}

/// Quick multi-drive auto-discovery for public/multi-PC onboarding.
/// Checks RecompLauncher folders and common game roots across all mounted drives (C:\..Z:\).
pub fn discover_recomp_folders(existing_scan_dirs: &[String]) -> Vec<DiscoveredFolder> {
    let normalized_existing: HashSet<String> = existing_scan_dirs
        .iter()
        .map(|s| s.trim_end_matches(['\\', '/']).to_lowercase())
        .collect();

    let mut candidate_roots: Vec<PathBuf> = Vec::new();

    if let Some(local) = dirs::data_local_dir() {
        for rel in ["RecompLauncher\\games", "RecompLauncher\\ports", "RecompLauncher"] {
            let p = local.join(rel);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in ["Games", "Emulation", "Recomp", "Recomps", "Desktop\\Games"] {
            let p = home.join(rel);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
    }

    let common_names = [
        "Emulation",
        "Games",
        "Jeux",
        "Recomp",
        "Recomps",
        "Switch",
        "Switch2",
        "Switch 2",
        "Nintendo",
        "Nintendo Switch",
    ];
    for letter in b'C'..=b'Z' {
        let drive_str = format!("{}:\\", letter as char);
        let drive = Path::new(&drive_str);
        if !drive.is_dir() {
            continue;
        }
        for name in &common_names {
            let p = drive.join(name);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
        // Also inspect top-level directories whose name mentions emulation/recomp/switch
        if let Ok(entries) = fs::read_dir(drive) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() || should_skip_dir(&p) {
                    continue;
                }
                let n = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                if n.contains("emul") || n.contains("recomp") || n.contains("switch") {
                    candidate_roots.push(p);
                }
            }
        }
    }

    // Deduplicate roots
    let mut visited_roots = HashSet::new();
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seen_game_ids = HashSet::new();
    let mut walked_dirs = HashMap::new();

    for root in candidate_roots {
        let norm = root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        if !visited_roots.insert(norm) {
            continue;
        }
        let mut found = Vec::new();
        walk_detect_recursive(&root, 0, 4, &mut found, &mut seen_game_ids, &mut walked_dirs);
        for g in found {
            // Group by parent directory of each detected game folder (e.g. D:\Games\Recomps)
            let parent = Path::new(&g.install_dir)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| g.install_dir.clone());
            grouped.entry(parent).or_default().push(g.name);
        }
    }

    let mut out: Vec<DiscoveredFolder> = grouped
        .into_iter()
        .map(|(path, mut names)| {
            names.sort();
            let norm = path.trim_end_matches(['\\', '/']).to_lowercase();
            let already_added = normalized_existing.contains(&norm);
            DiscoveredFolder {
                path,
                game_count: names.len(),
                sample_games: names.into_iter().take(5).collect(),
                already_added,
            }
        })
        .collect();

    out.sort_by(|a, b| b.game_count.cmp(&a.game_count).then_with(|| a.path.cmp(&b.path)));
    out
}
