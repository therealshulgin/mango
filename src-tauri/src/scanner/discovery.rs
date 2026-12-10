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
) {
    if let Some(found) = detect_known_folder(dir) {
        if seen_ids.insert(found.id.clone()) {
            out.push(found);
        }
        // Stop descending inside an identified game root so `game/` or `tools/` isn't double-scanned
        return;
    }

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
        walk_detect_recursive(&p, depth + 1, max_depth, out, seen_ids);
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
    let mut existing_by_id: HashMap<String, GameEntry> = existing
        .into_iter()
        .map(|g| (g.id.clone(), g))
        .collect();

    let mut seen_ids = HashSet::new();
    let mut fresh_found = Vec::new();

    for root_str in scan_dirs {
        let root = Path::new(root_str);
        if !root.is_dir() {
            continue;
        }
        walk_detect_recursive(root, 0, 4, &mut fresh_found, &mut seen_ids);
    }

    let mut results = Vec::new();
    for found in fresh_found {
        let prev = existing_by_id.remove(&found.id);
        let mut merged = merge_one(found, prev);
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

    for root in candidate_roots {
        let norm = root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        if !visited_roots.insert(norm) {
            continue;
        }
        let mut found = Vec::new();
        walk_detect_recursive(&root, 0, 4, &mut found, &mut seen_game_ids);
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
