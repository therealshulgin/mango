//! Walking the dump folders, within bounds, and the emulators' key folders.

use super::*;

/// How far a walk goes, so a whole drive can't stall it.
pub(super) struct Reach {
    /// Folders deeper than this under a root aren't searched.
    pub(super) depth: usize,
    /// Entries listed at most.
    pub(super) entries: usize,
    /// Time spent at most.
    pub(super) time: Duration,
}

/// The wizard's: the player waits for it.
pub(super) const WIZARD: Reach =
    Reach { depth: 10, entries: 250_000, time: Duration::from_secs(12) };

/// The dump folders that exist, without the ones inside another.
pub(super) fn distinct_roots(dirs: &[String]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = dirs
        .iter()
        .map(|d| d.trim())
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .collect();
    roots.sort_by_key(|p| p.as_os_str().len());
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in roots {
        let lower = PathBuf::from(root.to_string_lossy().to_lowercase());
        let inside = kept
            .iter()
            .any(|k| lower.starts_with(PathBuf::from(k.to_string_lossy().to_lowercase())));
        if !inside {
            kept.push(root);
        }
    }
    kept
}

pub(super) fn skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.starts_with('$')
        || ["system volume information", "node_modules", "__macosx", "windows"]
            .contains(&lower.as_str())
}

/// The files of `roots` with one of these extensions or names and, with `want_folders`, the
/// extracted games. A folder `left_out` says yes to is not entered.
pub(super) fn walk(
    roots: &[PathBuf],
    extensions: &HashSet<String>,
    file_names: &HashSet<String>,
    want_folders: bool,
    reach: &Reach,
    left_out: fn(&Path) -> bool,
) -> Vec<Found> {
    let started = Instant::now();
    let mut listed = 0usize;
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().rev().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if listed >= reach.entries || started.elapsed() > reach.time {
            break;
        }
        if left_out(&dir) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        let (mut exefs, mut romfs) = (false, false);
        for entry in entries.flatten() {
            listed += 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            if kind.is_dir() {
                let lower = name.to_ascii_lowercase();
                exefs |= lower == "exefs";
                romfs |= lower == "romfs";
                if depth < reach.depth && !skipped_dir(&name) {
                    subdirs.push(entry.path());
                }
            } else if kind.is_file() {
                let lower = name.to_lowercase();
                let ext = Path::new(&lower)
                    .extension()
                    .map(|e| e.to_string_lossy().to_string())
                    .unwrap_or_default();
                if extensions.contains(&ext) || file_names.contains(&lower) {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    out.push(found(entry.path(), false, ext, size));
                }
            }
        }
        if exefs && romfs {
            // An extracted game: what's inside isn't a dump, and its romfs can hold thousands
            if want_folders {
                out.push(found(dir, true, String::new(), 0));
            }
            continue;
        }
        stack.extend(subdirs.into_iter().rev().map(|d| (d, depth + 1)));
    }
    out
}

pub(super) fn found(path: PathBuf, folder: bool, ext: String, size: u64) -> Found {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut context = if folder {
        name.clone()
    } else {
        path.file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    for ancestor in path.ancestors().skip(1).take(2) {
        if let Some(n) = ancestor.file_name() {
            context.push(' ');
            context.push_str(&n.to_string_lossy());
        }
    }
    Found {
        words: words(&context),
        context,
        path,
        folder,
        ext,
        size,
        name,
    }
}

/// Where Switch emulators keep the console's keys, which the player has often set up already.
pub(super) fn emulator_key_folders() -> Vec<(String, PathBuf)> {
    dirs::config_dir()
        .map(|appdata| emulator_key_folders_in(&appdata))
        .unwrap_or_default()
}

/// The emulators' key folders that exist under `appdata` (`%APPDATA%` on Windows).
pub(super) fn emulator_key_folders_in(appdata: &Path) -> Vec<(String, PathBuf)> {
    [
        ("Ryujinx", ["Ryujinx", "system"]),
        ("Eden", ["eden", "keys"]),
        // Derived from Eden, with the same layout
        ("Lichii", ["lichii", "keys"]),
        ("Citron", ["citron", "keys"]),
        ("Sudachi", ["sudachi", "keys"]),
        ("Suyu", ["suyu", "keys"]),
        ("yuzu", ["yuzu", "keys"]),
    ]
    .into_iter()
    .map(|(name, [a, b])| (name.to_string(), appdata.join(a).join(b)))
    .filter(|(_, p)| p.is_dir())
    .collect()
}

// ---------------------------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------------------------
