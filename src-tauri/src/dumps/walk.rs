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
/// The library's, at every scan: deep enough for `ROMs\Nintendo\N64\Europe\Game\`, not for the
/// thousands of folders programs keep further down (10 s on a hard disk nothing had read yet).
pub(super) const LIBRARY: Reach =
    Reach { depth: 5, entries: 250_000, time: Duration::from_secs(12) };

/// How deep below a dump folder another one listed is surely searched with it: no search goes
/// less deep than this.
const SURELY_REACHED: usize = 4;

/// The dump folders that exist, without the ones inside another whose search goes through them. One
/// under a folder that search leaves out (`.hidden`, `$RECYCLE.BIN`...), or deeper than it surely
/// goes, is searched by itself.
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
        let reached = kept.iter().any(|k| {
            lower.strip_prefix(k.to_string_lossy().to_lowercase()).is_ok_and(|below| {
                let names: Vec<String> = below.iter().map(|n| n.to_string_lossy().into_owned()).collect();
                names.len() <= SURELY_REACHED && !names.iter().any(|n| skipped_dir(n))
            })
        });
        if !reached {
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
/// extracted games. A folder `left_out` says yes to is not entered. Level by level: a file close
/// to the top is found even when there is no time left for all that lies below.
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
    let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    // A dump folder inside another is listed once, as a folder of its own or below the other
    let mut seen: HashSet<PathBuf> = HashSet::new();
    while let Some((dir, depth)) = queue.pop_front() {
        if listed >= reach.entries || started.elapsed() > reach.time {
            break;
        }
        // Windows names a folder whatever the case of its letters
        let key = if cfg!(windows) { PathBuf::from(dir.to_string_lossy().to_lowercase()) } else { dir.clone() };
        if left_out(&dir) || !seen.insert(key) {
            continue;
        }
        // A game half unpacked, as Mango ended: its folders would pass for a whole one (P-5)
        if std::fs::read_to_string(dir.join(UNPACKED_STAMP)).is_ok_and(|said| said.trim() == "partial") {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        let (mut exefs, mut romfs, mut wiiu) = (false, false, 0);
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
                wiiu += usize::from(wiiu::GAME_FOLDERS.contains(&lower.as_str()));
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
                    let (size, modified) = entry.metadata().map(|meta| stamp_in(&meta)).unwrap_or_default();
                    out.push(Found { modified, ..found(entry.path(), false, ext, size) });
                }
            }
        }
        // Any program may keep folders by these names: a Wii U game's says which title it is
        let wiiu = wiiu == wiiu::GAME_FOLDERS.len() && dir.join("code").join("app.xml").is_file();
        if (exefs && romfs) || wiiu {
            // An extracted game: what's inside isn't a dump, and its romfs can hold thousands
            if want_folders {
                out.push(Found { wiiu, ..found(dir, true, String::new(), 0) });
            }
            continue;
        }
        queue.extend(subdirs.into_iter().map(|d| (d, depth + 1)));
    }
    out
}

/// What tells a file that has changed: its size, and when it was last written to, in seconds.
pub(crate) fn stamp_in(meta: &std::fs::Metadata) -> (u64, u64) {
    let modified = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    (meta.len(), modified.map_or(0, |since| since.as_secs()))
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
        wiiu: false,
        ext,
        size,
        modified: 0,
        name,
    }
}

/// Where Switch emulators keep the console's keys: those Mango installed, which it gave them or
/// the player imported there, then those the player uses on their own.
pub(super) fn emulator_key_folders() -> Vec<(String, PathBuf)> {
    let mut folders: Vec<(String, PathBuf)> = crate::emulation::own_switch_users()
        .into_iter()
        .map(|(_, name, user)| (name.to_string(), crate::emulation::switch_ini::keys_dir(&user)))
        .filter(|(_, p)| p.is_dir())
        .collect();
    for appdata in crate::emulation::switch_ini::emulators_data() {
        folders.extend(emulator_key_folders_in(&appdata));
    }
    folders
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
