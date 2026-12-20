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
    held: &HashSet<String>,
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
    // Mango's marker brings back a game the library lost. One it holds keeps its entry, and the
    // program its last update chose among the files of two releases
    let found = if held.contains(&path_key(dir)) {
        detect_described_folder(dir)
    } else {
        detect_known_folder(dir)
    };
    if let Some(found) = found {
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
        walk_detect_recursive(&p, depth + 1, max_depth, out, seen_ids, walked, held);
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
    // Their folders, but for games added by hand: another program of the folder
    let held: HashSet<String> = existing
        .iter()
        .filter(|g| !g.id.starts_with("manual-"))
        .map(|g| path_key(Path::new(&g.install_dir)))
        .collect();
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
        walk_detect_recursive(root, 0, 4, &mut fresh_found, &mut seen_ids, &mut walked, &held);
    }

    let mut results = Vec::new();
    for found in fresh_found {
        // A folder the library already holds under another id keeps its entry and that id: a
        // catalog project installed without a manifest (`cat-…`) whose next release brought
        // one, a folder added by hand, used to come back as a second game
        let prev = existing_by_id.remove(&found.id).or_else(|| {
            let same: Vec<&GameEntry> = ids_by_folder
                .get(&path_key(Path::new(&found.install_dir)))?
                .iter()
                .filter_map(|id| existing_by_id.get(id))
                .filter(|g| is_same_game(g, &found))
                .collect();
            let best = same.iter().find(|g| same_program(g, &found)).or(same.first())?;
            let id = best.id.clone();
            existing_by_id.remove(&id)
        });
        // Its folder moved or renamed: it came back as a new game, its play time at zero
        let prev = prev.or_else(|| {
            let id = moved_from(&found, existing_by_id.values())?;
            existing_by_id.remove(&id).map(|entry| in_new_folder(entry, &found))
        });
        // Under the id it is known by from the start: what is noted of its builds is looked for there (P-14)
        let id = prev.as_ref().map_or_else(|| found.id.clone(), |p| p.id.clone());
        let mut merged = merge_found(GameEntry { id, ..found }, prev);
        // Its folder is there, manifest included, but its program may not be
        refresh_presence(&mut merged);
        results.push(merged);
    }

    // Keep manual games, existing games still on disk (including unprepared ones), AND games on unplugged drives
    for (_, mut prev) in existing_by_id {
        if is_playable(&prev) {
            prev.offline = false;
            prev.missing_files = false;
            // Without a manifest, nothing found it: where it saves may have become known since
            results.push(if prev.manual { prev } else { completed(prev) });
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

/// `merge_one` for a game found on the disk. Every release Mango installs is in the library, so a
/// version it does not know was put there by something else (RecompLauncher, the project's own tool),
/// which may have prepared it: its manifest tells. It used to stay "to prepare", unable to start.
fn merge_found(found: GameEntry, prev: Option<GameEntry>) -> GameEntry {
    let ready = !found.needs_prepare;
    let known = prev.as_ref().and_then(|p| p.installed_version.clone());
    let updated_elsewhere = known.is_some()
        && found.installed_version.is_some()
        && found.installed_version != known;
    let mut merged = merge_one(found, prev);
    if merged.needs_prepare && ready && updated_elsewhere {
        merged.needs_prepare = false;
        merged.prepared_version = merged.installed_version.clone();
    }
    completed(merged)
}

fn same_program(a: &GameEntry, b: &GameEntry) -> bool {
    path_key(Path::new(&a.exe_path)) == path_key(Path::new(&b.exe_path))
}

/// True when `entry`, known under an id of its own, is the game a scan finds in its folder. One
/// added by hand is another game when it starts another program of the folder: an editor, a second
/// port. With its program gone, a release renamed it.
fn is_same_game(entry: &GameEntry, scanned: &GameEntry) -> bool {
    !entry.id.starts_with("manual-")
        || same_program(entry, scanned)
        || !Path::new(&entry.exe_path).is_file()
}

/// The entry of a game whose folder was moved or renamed, if there is one: the same project, its
/// own folder gone. Of several, the one whose folder had the same name.
pub(super) fn moved_from<'a>(
    found: &GameEntry,
    left: impl Iterator<Item = &'a GameEntry>,
) -> Option<String> {
    let repo = found.repo.as_deref()?;
    let gone: Vec<&GameEntry> = left
        .filter(|g| g.repo.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(repo)))
        .filter(|g| !Path::new(&g.install_dir).is_dir())
        .collect();
    let folder = |g: &GameEntry| {
        Path::new(&g.install_dir).file_name().map(|n| n.to_string_lossy().to_lowercase())
    };
    let same_name = gone.iter().find(|g| folder(g) == folder(found));
    let entry = same_name.or_else(|| gone.first().filter(|_| gone.len() == 1))?;
    Some(entry.id.clone())
}

/// `entry` in the folder where a scan found it. An id made from the old path becomes the new one's,
/// and the backups follow; what the player set by hand pointed into the old folder.
fn in_new_folder(mut entry: GameEntry, found: &GameEntry) -> GameEntry {
    if entry.id == stable_id(Path::new(&entry.install_dir)) {
        entry.takes_id(&found.id);
    }
    let moved = |text: &str| text.replace(&entry.install_dir, &found.install_dir);
    let exe_path = moved(&entry.exe_path);
    let ini_path = entry.ini_path.as_deref().map(moved);
    let launch_args = entry.launch_args.iter().map(|a| moved(a)).collect();
    // A dump the player keeps in the game's folder went with it
    for path in entry.prepare_choice.iter_mut().flat_map(|choice| choice.inputs.values_mut()).chain(&mut entry.last_disc) {
        *path = path.replace(&entry.install_dir, &found.install_dir);
    }
    GameEntry { exe_path, ini_path, launch_args, install_dir: found.install_dir.clone(), ..entry }
}

/// One entry per game. A library could hold a game twice, under two ids: a catalog project
/// installed without a manifest (`cat-…`) that a scan found again as `game-…` once a release
/// brought one, or a catalog install into a folder a scan had found, before scans and installs
/// matched folders. The copies become one, with the older id: one given before a scan named the
/// folder after its path (`cat-…`, a game added by hand). Its settings stay; play times add up, the
/// latest session counts, a cover and an icon are kept, and the game stays hidden only when every
/// copy was (a copy hidden to tidy the library must not hide the game). Games added by hand from
/// one folder, each with its own program, are no copies of each other.
pub(super) fn merge_same_folder(entries: Vec<GameEntry>) -> Vec<GameEntry> {
    // A ROM kept beside a recomp is another game (FIC-01)
    let (emulated, entries): (Vec<GameEntry>, Vec<GameEntry>) =
        entries.into_iter().partition(|g| g.adapter == AdapterKind::Emulated);
    let named_by_scan = |g: &GameEntry| g.id == stable_id(Path::new(&g.install_dir));
    let mut out: Vec<GameEntry> = Vec::with_capacity(entries.len());
    let mut slots_by_folder: HashMap<String, Vec<usize>> = HashMap::new();
    for entry in entries {
        let key = path_key(Path::new(&entry.install_dir));
        let slots = slots_by_folder.entry(key.clone()).or_default();
        let copy_at = slots.iter().copied().filter(|_| !key.is_empty()).find(|&slot| {
            match (named_by_scan(&out[slot]), named_by_scan(&entry)) {
                (true, true) => true,
                (true, false) => is_same_game(&entry, &out[slot]),
                (false, true) => is_same_game(&out[slot], &entry),
                (false, false) => false,
            }
        });
        let Some(slot) = copy_at else {
            slots.push(out.len());
            out.push(entry);
            continue;
        };
        let (mut kept, copy) = if named_by_scan(&out[slot]) && !named_by_scan(&entry) {
            (entry, out[slot].clone())
        } else {
            (out[slot].clone(), entry)
        };
        kept.former_ids.extend(copy.former_ids);
        kept.knew_as(&copy.id);
        kept.playtime_seconds = kept.playtime_seconds.saturating_add(copy.playtime_seconds);
        // RFC 3339 times in UTC: their text sorts as they do
        if copy.last_played > kept.last_played {
            kept.last_played = copy.last_played;
        }
        kept.hidden = kept.hidden && copy.hidden;
        kept.favorite = kept.favorite || copy.favorite;
        if kept.completion_status.is_none() {
            kept.completion_status = copy.completion_status;
        }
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
        if kept.prepare_choice.is_none() {
            kept.prepare_choice = copy.prepare_choice;
        }
        if kept.last_disc.is_none() {
            kept.last_disc = copy.last_disc;
        }
        out[slot] = kept;
    }
    out.extend(emulated);
    out
}

/// The library a scan starts from. The copies of a game become one before the disks are read: what
/// the player did to one of them meanwhile made `reconcile_scan` drop the play time of the other.
pub fn before_scan(library: &mut Vec<GameEntry>) -> Vec<GameEntry> {
    *library = merge_same_folder(std::mem::take(library));
    library.clone()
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
            // Games of one name by their folder, whatever found them: one the library kept as it
            // was came after those the scan found, and changed places with them
            .then_with(|| path_key(Path::new(&a.install_dir)).cmp(&path_key(Path::new(&b.install_dir))))
    });
}

/// Folders of this PC where games are likely to be, on every drive: RecompLauncher's, the usual
/// names (in the home folder too), and those at the top of a drive whose name tells of emulation,
/// recomps or the Switch. `also` adds the names one search looks for on top of these.
pub(crate) fn likely_folders(also: fn(&str) -> bool) -> Vec<PathBuf> {
    let mut candidate_roots: Vec<PathBuf> = Vec::new();

    if let Some(local) = dirs::data_local_dir() {
        for rel in ["RecompLauncher/games", "RecompLauncher/ports", "RecompLauncher"] {
            let p = local.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in ["Games", "Emulation", "Recomp", "Recomps", "Desktop/Games"] {
            let p = home.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
        candidate_roots.extend(folders_named(&home, also));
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
    for drive in crate::drives::searched() {
        for name in &common_names {
            let p = drive.join(name);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
        candidate_roots.extend(folders_named(&drive, |n| {
            n.contains("emul") || n.contains("recomp") || n.contains("switch") || also(n)
        }));
    }

    let mut seen = HashSet::new();
    candidate_roots.retain(|root| seen.insert(path_key(root)));
    candidate_roots
}

/// The folders right inside `dir` whose lowercase name `wanted` keeps.
fn folders_named(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| !should_skip_dir(p))
        .filter(|p| wanted(&p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()))
        .filter(|p| p.is_dir())
        .collect()
}

/// Folders found inside another one join it: searching the outer folder finds what they hold.
pub(crate) fn fold_nested<T>(
    groups: BTreeMap<PathBuf, T>,
    mut join: impl FnMut(&mut T, T),
) -> Vec<(PathBuf, T)> {
    let mut out: Vec<(PathBuf, T)> = Vec::new();
    for (path, found) in groups {
        match out.last_mut() {
            // Paths sort folder by folder: a folder comes right before all it holds
            Some((outer, all)) if path.starts_with(&*outer) => join(all, found),
            _ => out.push((path, found)),
        }
    }
    out
}

/// Quick multi-drive auto-discovery for public/multi-PC onboarding: the folders holding the
/// recomps found in the likely folders of every drive, the fullest first.
pub fn discover_recomp_folders(existing_scan_dirs: &[String]) -> Vec<DiscoveredFolder> {
    let existing: HashSet<String> =
        existing_scan_dirs.iter().map(|s| path_key(Path::new(s))).collect();
    let mut grouped: BTreeMap<PathBuf, Vec<(String, String)>> = BTreeMap::new();
    let mut seen_game_ids = HashSet::new();
    let mut walked_dirs = HashMap::new();

    for root in likely_folders(|_| false) {
        let mut found = Vec::new();
        walk_detect_recursive(&root, 0, 4, &mut found, &mut seen_game_ids, &mut walked_dirs, &HashSet::new());
        for g in found {
            // Group by parent directory of each detected game folder (e.g. D:\Games\Recomps)
            let folder = Path::new(&g.install_dir);
            let parent = folder.parent().unwrap_or(folder).to_path_buf();
            grouped.entry(parent).or_default().push((g.name, g.platform));
        }
    }

    let mut out: Vec<DiscoveredFolder> = fold_nested(grouped, |all, names| all.extend(names))
        .into_iter()
        .map(|(path, names)| DiscoveredFolder {
            already_added: existing.contains(&path_key(&path)),
            ..discovered(&path, names)
        })
        .collect();

    out.sort_by(|a, b| b.game_count.cmp(&a.game_count).then_with(|| a.path.cmp(&b.path)));
    out
}

/// What a scan would find in one folder, the player's choice: its recomps, if any.
pub fn recomps_in(folder: &Path) -> DiscoveredFolder {
    let mut found = Vec::new();
    walk_detect_recursive(folder, 0, 4, &mut found, &mut HashSet::new(), &mut HashMap::new(), &HashSet::new());
    discovered(folder, found.into_iter().map(|g| (g.name, g.platform)).collect())
}

/// A folder and its recomps, each with its console.
fn discovered(path: &Path, games: Vec<(String, String)>) -> DiscoveredFolder {
    let platforms = crate::config::CONSOLES
        .iter()
        .filter(|console| games.iter().any(|(_, platform)| platform == *console))
        .map(|console| console.to_string())
        .collect();
    let mut names: Vec<String> = games.into_iter().map(|(name, _)| name).collect();
    names.sort();
    DiscoveredFolder {
        path: path.to_string_lossy().to_string(),
        game_count: names.len(),
        sample_games: names.into_iter().take(5).collect(),
        already_added: false,
        platforms,
    }
}
