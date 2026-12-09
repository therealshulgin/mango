//! Finds the player's own dumps for the prepare wizard, in the dump folders set in the settings
//! (subfolders included): ROMs, `.nup` packages, XCI/NSP, extracted games (`exefs` + `romfs`)
//! and `prod.keys` / `title.keys`.
//!
//! Each input of the recomp's `recomplauncher.json` says what it takes (formats, `check.ids`,
//! `check.n64_id`, `check.nup_build_id`, `dumps`, `name`). A file is recognised by what can be
//! read from it cheaply and without keys (an N64 ROM header, the titles of a `.nup`, the tickets
//! of an NSP, the program ID in an extracted game's `main.npdm`, a title ID in its name), then by
//! its name and its folders' names. Nothing is copied, moved or sent anywhere: the wizard only
//! gets paths, which the player sees before preparing.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::models::{DumpCandidate, PrepareInputSpec};

/// Folders deeper than this under a dump folder aren't searched.
const MAX_DEPTH: usize = 10;
/// Entries listed at most, and time spent at most, so a whole drive can't stall the wizard.
const MAX_ENTRIES: usize = 250_000;
const TIME_BUDGET: Duration = Duration::from_secs(12);
/// Known good dumps are CRC-checked up to this size (N64 ROMs, small packages).
const CRC_MAX_SIZE: u64 = 256 * 1024 * 1024;
/// Beyond this many files of the right format, only the ones whose name fits are opened.
const CONTENT_READ_LIMIT: usize = 400;
const MAX_CANDIDATES: usize = 4;

const STOPWORDS: &[&str] = &[
    "the", "of", "a", "an", "and", "de", "la", "le", "les", "du", "des", "et", "en", "edition",
    "nintendo", "switch",
];
const UPDATE_WORDS: &[&str] = &["update", "updates", "upd", "patch", "maj"];
const DLC_WORDS: &[&str] = &["dlc", "addon", "aoc"];
const N64_EXTENSIONS: &[&str] = &["z64", "n64", "v64", "rom", "bin"];

/// One row of the wizard, with what the manifest says about the file it takes.
#[derive(Debug, Default, Clone)]
struct Need {
    id: String,
    role: String,
    /// For a keys row: the file it asks for (`prod.keys` or `title.keys`).
    key_file: Option<&'static str>,
    accepts_file: bool,
    accepts_folder: bool,
    extensions: Vec<String>,
    /// `check.ids` that are Switch or Switch 2 title IDs.
    switch_ids: Vec<u64>,
    /// Other `check.ids` (an N64 or GameCube game code...), uppercase.
    other_ids: Vec<String>,
    n64_id: Option<String>,
    /// Known good dumps: size (if given) and CRC32.
    dumps: Vec<(Option<u64>, u32)>,
    /// The name the project gives the file (`name`), lowercase.
    file_name: Option<String>,
    /// A file an extracted folder must hold (`check.file`, like `exefs/main`).
    folder_file: Option<String>,
}

/// A file or extracted game found in the dump folders.
#[derive(Debug, Clone)]
struct Found {
    path: PathBuf,
    /// An extracted game: a folder holding `exefs` and `romfs`.
    folder: bool,
    ext: String,
    size: u64,
    /// The file or folder name, lowercase.
    name: String,
    /// Its name (without extension) and the names of the two folders above it.
    context: String,
    words: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct Facts {
    /// Switch title IDs, from the content (a .nup's titles, an NSP's tickets, main.npdm), or
    /// else from the names.
    title_ids: Vec<u64>,
    /// A `.nup` that doesn't start like one.
    not_nup: bool,
    /// An N64 ROM's 4-character game code (NSME) and byte order.
    n64: Option<(String, N64Order)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum N64Order {
    Big,
    Swapped,
    Little,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Base,
    Update,
    Dlc,
}

struct Scored {
    score: i32,
    reason: &'static str,
    confident: bool,
}

/// The candidates for each input of a game's prepare wizard, best first, by input ID.
pub fn find_candidates(
    game_name: &str,
    install_dir: &Path,
    inputs: &[PrepareInputSpec],
    dump_dirs: &[String],
) -> HashMap<String, Vec<DumpCandidate>> {
    find_candidates_in(game_name, install_dir, inputs, dump_dirs, &emulator_key_folders())
}

fn find_candidates_in(
    game_name: &str,
    install_dir: &Path,
    inputs: &[PrepareInputSpec],
    dump_dirs: &[String],
    key_folders: &[(String, PathBuf)],
) -> HashMap<String, Vec<DumpCandidate>> {
    let needs = build_needs(inputs, &manifest_inputs(install_dir));
    let mut result = HashMap::new();
    if needs.is_empty() {
        return result;
    }

    let mut extensions = HashSet::new();
    let mut file_names = HashSet::new();
    for need in &needs {
        if let Some(key_file) = need.key_file {
            file_names.insert(key_file.to_string());
        } else if need.accepts_file {
            extensions.extend(need.extensions.iter().cloned());
        }
        if let Some(name) = &need.file_name {
            file_names.insert(name.clone());
        }
    }
    let want_folders = needs.iter().any(|n| n.accepts_folder && n.key_file.is_none());
    let found = walk(&distinct_roots(dump_dirs), &extensions, &file_names, want_folders);

    let names = GameNames::new(game_name);
    let families: HashSet<u64> = needs
        .iter()
        .flat_map(|n| n.switch_ids.iter().map(|id| family(*id)))
        .collect();

    // Files are opened when there aren't too many to look at, or when their name fits
    let facts: Vec<Facts> = found
        .iter()
        .map(|f| {
            let (ratio, acronym) = names.matches(f);
            let open = found.len() <= CONTENT_READ_LIMIT
                || ratio >= 0.75
                || acronym
                || needs
                    .iter()
                    .any(|n| n.dumps.iter().any(|(size, _)| *size == Some(f.size)));
            facts_of(f, open)
        })
        .collect();

    // A file can't serve two rows: the one an earlier row takes isn't offered again
    let mut taken: HashSet<PathBuf> = HashSet::new();
    for need in &needs {
        let mut list: Vec<(i32, DumpCandidate)> = found
            .iter()
            .zip(&facts)
            .filter(|(f, _)| !taken.contains(&f.path))
            .filter_map(|(f, facts)| {
                let scored = score(need, f, facts, &names, &families)?;
                Some((
                    scored.score,
                    DumpCandidate {
                        path: f.path.to_string_lossy().to_string(),
                        folder: f.folder,
                        reason: scored.reason.to_string(),
                        source: None,
                        confident: scored.confident,
                        size: f.size,
                    },
                ))
            })
            .collect();

        if let Some(key_file) = need.key_file {
            for (emulator, folder) in key_folders {
                let path = folder.join(key_file);
                let shown = path.to_string_lossy().to_string();
                if path.is_file()
                    && !taken.contains(&path)
                    && !list.iter().any(|(_, c)| c.path.eq_ignore_ascii_case(&shown))
                {
                    let size = path.metadata().map(|m| m.len()).unwrap_or(0);
                    list.push((
                        90,
                        DumpCandidate {
                            path: shown,
                            folder: false,
                            reason: "emulator".to_string(),
                            source: Some(emulator.clone()),
                            confident: true,
                            size,
                        },
                    ));
                }
            }
        }

        list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        list.truncate(MAX_CANDIDATES);
        if let Some((_, best)) = list.first() {
            if best.confident {
                taken.insert(PathBuf::from(&best.path));
            }
        }
        if !list.is_empty() {
            result.insert(need.id.clone(), list.into_iter().map(|(_, c)| c).collect());
        }
    }
    result
}

/// The manifest's inputs by ID (or its older top-level `game`), as written.
fn manifest_inputs(install_dir: &Path) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    let Ok(text) = std::fs::read_to_string(install_dir.join("recomplauncher.json")) else {
        return out;
    };
    let Ok(manifest) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return out;
    };
    if let Some(inputs) = manifest.get("inputs").and_then(Value::as_array) {
        for input in inputs {
            if let Some(id) = input.get("id").and_then(Value::as_str) {
                out.insert(id.to_string(), input.clone());
            }
        }
    } else if let Some(game) = manifest.get("game") {
        out.insert("game".to_string(), game.clone());
    }
    out
}

fn build_needs(inputs: &[PrepareInputSpec], manifest: &HashMap<String, Value>) -> Vec<Need> {
    let mut needs = Vec::new();
    for spec in inputs {
        // `other` is a file only the project knows (a firmware folder...): the player picks it
        if spec.role == "runtime" || spec.role == "other" {
            continue;
        }
        let raw = manifest.get(&spec.id);
        let mut need = Need {
            id: spec.id.clone(),
            role: spec.role.clone(),
            accepts_file: spec.accepts_file,
            accepts_folder: spec.accepts_folder,
            extensions: spec
                .extensions
                .iter()
                .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
                .filter(|e| !e.is_empty())
                .collect(),
            ..Need::default()
        };

        if let Some(check) = raw.and_then(|r| r.get("check")) {
            for id in check.get("ids").and_then(Value::as_array).into_iter().flatten() {
                let Some(id) = id.as_str() else { continue };
                let id: String = id
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_ascii_uppercase();
                match switch_title_id(&id) {
                    Some(title) => need.switch_ids.push(title),
                    None if id.len() >= 3 => need.other_ids.push(id),
                    None => {}
                }
            }
            need.n64_id = check
                .get("n64_id")
                .and_then(Value::as_str)
                .map(str::to_ascii_uppercase)
                .filter(|id| id.len() == 2);
            // A build ID is read from a .nup (or an extracted folder): the row takes .nup files
            let has_build = check
                .get("nup_build_id")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            if has_build && !need.extensions.iter().any(|e| e == "nup") {
                need.extensions.push("nup".to_string());
            }
            need.folder_file = check
                .get("file")
                .and_then(Value::as_str)
                .map(|s| s.trim_matches(|c: char| c == '/' || c == '\\').to_string())
                .filter(|s| !s.is_empty());
        }

        for dump in raw
            .and_then(|r| r.get("dumps"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let crc = dump
                .get("crc32")
                .and_then(Value::as_str)
                .and_then(|s| u32::from_str_radix(s, 16).ok());
            if let Some(crc) = crc {
                need.dumps.push((dump.get("size").and_then(Value::as_u64), crc));
            }
        }
        need.file_name = raw
            .and_then(|r| r.get("name"))
            .and_then(Value::as_str)
            .map(str::to_lowercase)
            .filter(|s| !s.is_empty());

        if need.role == "key" {
            let hint = format!("{} {}", spec.id, spec.label).to_lowercase();
            need.key_file = if hint.contains("common") {
                None
            } else if hint.contains("title") {
                Some("title.keys")
            } else {
                Some("prod.keys")
            };
        }
        needs.push(need);
    }
    needs
}

/// How well a found file fits a row, or `None` when it doesn't.
fn score(
    need: &Need,
    f: &Found,
    facts: &Facts,
    names: &GameNames,
    families: &HashSet<u64>,
) -> Option<Scored> {
    // The format the row takes
    if f.folder {
        if !need.accepts_folder || need.key_file.is_some() || need.role == "key" {
            return None;
        }
        if let Some(file) = &need.folder_file {
            if !f.path.join(file).exists() {
                return None;
            }
        }
    } else {
        if !need.accepts_file {
            return None;
        }
        if need.role == "key" {
            let key_file = need.key_file?;
            return (f.name == key_file).then_some(Scored {
                score: 100,
                reason: "keys",
                confident: true,
            });
        }
        let named = need.file_name.as_deref() == Some(f.name.as_str());
        if !named && !need.extensions.contains(&f.ext) {
            return None;
        }
        if f.ext == "nup" && facts.not_nup {
            return None;
        }
    }

    let mut score = 0;
    let mut reason: Option<&'static str> = None;

    // An N64 cartridge: its header says which game it is
    if let Some(want) = &need.n64_id {
        match &facts.n64 {
            Some((code, _)) if code.get(1..3) == Some(want.as_str()) => {
                score += 100;
                reason = Some("id");
            }
            _ => return None,
        }
    }
    // Other IDs (an N64 or GameCube game code...): in the ROM header or the name
    if !need.other_ids.is_empty() {
        let code = facts.n64.as_ref().map(|(c, _)| c.as_str());
        let hit = need.other_ids.iter().any(|id| {
            code.is_some_and(|c| c == id)
                || f.words.iter().any(|w| w.eq_ignore_ascii_case(id))
        });
        if hit {
            score += 100;
            reason = Some("id");
        } else if code.is_some() {
            return None;
        }
    }

    // Switch title IDs: the game they belong to, and whether it's the game, an update or DLC
    let wanted = match need.role.as_str() {
        "update" => Kind::Update,
        "dlc" => Kind::Dlc,
        _ => Kind::Base,
    };
    let named = |k: Kind| {
        let list = match k {
            Kind::Update => UPDATE_WORDS,
            Kind::Dlc => DLC_WORDS,
            Kind::Base => return false,
        };
        f.words.iter().any(|w| list.contains(&w.as_str()))
    };
    // A file named as an update (or as DLC, when nothing else tells) is never sure to be the game
    let doubtful = wanted == Kind::Base
        && !f.folder
        && (named(Kind::Update) || (facts.title_ids.is_empty() && named(Kind::Dlc)));
    if !facts.title_ids.is_empty() {
        if !families.is_empty() {
            if !facts.title_ids.iter().any(|id| families.contains(&family(*id))) {
                return None; // another game's copy
            }
            let exact = facts.title_ids.iter().any(|id| need.switch_ids.contains(id));
            score += if exact { 120 } else { 90 };
            reason = Some("id");
        }
        let by_id = facts.title_ids.iter().any(|id| kind(*id) == wanted);
        // An update can keep its game's ID with a newer version (a .nup does): its name tells
        let by_name = named(wanted) && facts.title_ids.iter().all(|id| kind(*id) == Kind::Base);
        if !by_id && !by_name {
            return None; // an update for the game's row, the game for the update's row...
        }
        score += 20;
    } else if !f.folder && wanted != Kind::Base {
        score += if named(wanted) { 20 } else { -25 };
    }
    if doubtful {
        score -= 30;
    }

    // Known good dumps: same size, then the same CRC32
    if !need.dumps.is_empty() && !f.folder {
        let size_known = need.dumps.iter().any(|(size, _)| *size == Some(f.size));
        let any_unsized = need.dumps.iter().any(|(size, _)| size.is_none());
        let mut verified = false;
        if (size_known || any_unsized) && f.size <= CRC_MAX_SIZE {
            let order = facts.n64.as_ref().map(|(_, o)| *o);
            if let Some(crc) = crc32_file(&f.path, order) {
                verified = need.dumps.iter().any(|(_, c)| *c == crc);
            }
        }
        if verified {
            score += 250;
            reason = Some("verified");
        } else if size_known {
            score += 30;
        }
    }

    // The name the project gives the file
    if need.file_name.as_deref() == Some(f.name.as_str()) {
        score += 60;
        reason.get_or_insert("file");
    }

    // The game's name, in the file's or its folders' names
    let (ratio, acronym) = names.matches(f);
    if reason.is_none() && ratio < 0.75 && !acronym {
        return None;
    }
    score += (ratio * 60.0).round() as i32;
    if acronym && ratio < 0.75 {
        score += 45;
    }

    // A .nup first (no keys needed, update and DLC inside), then an extracted folder
    if f.ext == "nup" {
        score += 8;
    } else if f.folder {
        score += 4;
    }

    Some(Scored {
        score,
        reason: reason.unwrap_or("name"),
        confident: (reason.is_some() || ratio >= 0.999 || acronym) && !doubtful,
    })
}

// ---------------------------------------------------------------------------------------------
// Searching the dump folders
// ---------------------------------------------------------------------------------------------

/// The dump folders that exist, without the ones inside another.
fn distinct_roots(dirs: &[String]) -> Vec<PathBuf> {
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

fn skipped_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name.starts_with('.')
        || name.starts_with('$')
        || ["system volume information", "node_modules", "__macosx", "windows"]
            .contains(&lower.as_str())
}

fn walk(
    roots: &[PathBuf],
    extensions: &HashSet<String>,
    file_names: &HashSet<String>,
    want_folders: bool,
) -> Vec<Found> {
    let started = Instant::now();
    let mut listed = 0usize;
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots.iter().rev().map(|r| (r.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if listed >= MAX_ENTRIES || started.elapsed() > TIME_BUDGET {
            break;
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
                if depth < MAX_DEPTH && !skipped_dir(&name) {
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

fn found(path: PathBuf, folder: bool, ext: String, size: u64) -> Found {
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
fn emulator_key_folders() -> Vec<(String, PathBuf)> {
    let Some(appdata) = dirs::config_dir() else {
        return Vec::new();
    };
    [
        ("Ryujinx", ["Ryujinx", "system"]),
        ("Eden", ["eden", "keys"]),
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

fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => c,
    }
}

/// Lowercase words, accents and apostrophes dropped: "Luigi's Mansion" -> luigis, mansion.
fn words(text: &str) -> Vec<String> {
    let folded: String = text
        .to_lowercase()
        .chars()
        .filter(|c| *c != '\'' && *c != '\u{2019}')
        .map(fold)
        .collect();
    folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn strip_brackets(name: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// What a game is called in file names: its name, its subtitle ("Tears of the Kingdom") and
/// their initials ("totk").
struct GameNames {
    /// The significant words of the name and of its subtitle.
    variants: Vec<Vec<String>>,
    /// The same, run together, small words kept ("tearsofthekingdom").
    compacts: Vec<String>,
    acronyms: Vec<String>,
}

impl GameNames {
    fn new(name: &str) -> Self {
        let base = strip_brackets(name);
        let mut parts = vec![base.clone()];
        for sep in [":", " - ", " \u{2013} "] {
            if let Some((_, sub)) = base.split_once(sep) {
                parts.push(sub.to_string());
            }
        }
        let mut names = GameNames {
            variants: Vec::new(),
            compacts: Vec::new(),
            acronyms: Vec::new(),
        };
        for part in parts {
            let all = words(&part);
            let significant: Vec<String> = all
                .iter()
                .filter(|w| !STOPWORDS.contains(&w.as_str()))
                .cloned()
                .collect();
            if significant.iter().any(|w| w.len() >= 3) {
                names.variants.push(significant);
            }
            let compact = all.concat();
            if compact.len() >= 6 {
                names.compacts.push(compact);
            }
            let initials: String = all
                .iter()
                .map(|w| {
                    if w.chars().all(|c| c.is_ascii_digit()) {
                        w.clone()
                    } else {
                        w[..1].to_string()
                    }
                })
                .collect();
            if all.len() >= 2 && initials.len() >= 3 {
                names.acronyms.push(initials);
            }
        }
        names
    }

    /// How much of the name the found item's words cover (0 to 1), and whether one of them is
    /// its initials.
    fn matches(&self, found: &Found) -> (f32, bool) {
        let have: HashSet<&str> = found.words.iter().map(String::as_str).collect();
        let mut ratio = 0f32;
        for variant in &self.variants {
            let hit = variant.iter().filter(|w| have.contains(w.as_str())).count();
            ratio = ratio.max(hit as f32 / variant.len() as f32);
        }
        // Written as one word: SuperMarioOdyssey.nsp
        if self
            .compacts
            .iter()
            .any(|c| found.words.iter().any(|w| w.contains(c.as_str())))
        {
            ratio = 1.0;
        }
        let acronym = self.acronyms.iter().any(|a| have.contains(a.as_str()));
        (ratio, acronym)
    }
}

// ---------------------------------------------------------------------------------------------
// Reading files (headers only, no keys)
// ---------------------------------------------------------------------------------------------

fn facts_of(f: &Found, open: bool) -> Facts {
    let mut facts = Facts::default();
    if open {
        if f.folder {
            facts.title_ids.extend(npdm_program_id(&f.path));
        } else {
            match f.ext.as_str() {
                "nup" => match nup_title_ids(&f.path) {
                    Some(ids) => facts.title_ids = ids,
                    None => facts.not_nup = true,
                },
                "nsp" | "nsz" => facts.title_ids = nsp_ticket_ids(&f.path),
                ext if N64_EXTENSIONS.contains(&ext) => facts.n64 = n64_game_code(&f.path),
                _ => {}
            }
        }
    }
    if facts.title_ids.is_empty() {
        facts.title_ids = ids_in_name(&f.context);
    }
    facts.title_ids.sort_unstable();
    facts.title_ids.dedup();
    facts
}

/// A Switch or Switch 2 title ID (16 hex digits, 01… or 04…).
fn switch_title_id(text: &str) -> Option<u64> {
    if text.len() != 16 {
        return None;
    }
    let id = u64::from_str_radix(text, 16).ok()?;
    plausible_title_id(id).then_some(id)
}

fn plausible_title_id(id: u64) -> bool {
    matches!(id >> 56, 0x01 | 0x04)
}

/// The game a title belongs to: its update (…800) and DLC (…1xxx above) share the base game's.
fn family(id: u64) -> u64 {
    id & !0x1FFF
}

fn kind(id: u64) -> Kind {
    match id & 0x1FFF {
        0 => Kind::Base,
        0x800 => Kind::Update,
        _ => Kind::Dlc,
    }
}

/// Title IDs written in a name: "Game [0100F2C0115B6000][v0]".
fn ids_in_name(text: &str) -> Vec<u64> {
    let b = text.as_bytes();
    let mut ids = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_hexdigit() {
            i += 1;
        }
        let bounded = (start == 0 || !b[start - 1].is_ascii_alphanumeric())
            && (i == b.len() || !b[i].is_ascii_alphanumeric());
        if bounded && i - start == 16 {
            if let Some(id) = switch_title_id(&text[start..i]) {
                ids.push(id);
            }
        }
    }
    ids
}

fn read_prefix(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(max).read_to_end(&mut data).ok()?;
    Some(data)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The titles of a `.nup` package (game, update, DLC), or `None` if the file isn't one.
/// `NUP` and a version at 0; a table of contents at 0x80 (`TOC\x01`, u32 title count...);
/// 0x40-byte title rows from 0xB0, each starting with its title ID (little-endian).
fn nup_title_ids(path: &Path) -> Option<Vec<u64>> {
    let mut file = File::open(path).ok()?;
    let mut head = [0u8; 0xB0];
    file.read_exact(&mut head).ok()?;
    if &head[0..3] != b"NUP" {
        return None;
    }
    let mut ids = Vec::new();
    let count = u32_at(&head, 0x84).unwrap_or(0) as usize;
    if &head[0x80..0x84] == b"TOC\x01" && (1..=256).contains(&count) {
        let mut rows = vec![0u8; count * 0x40];
        if file.read_exact(&mut rows).is_ok() {
            ids = rows.chunks_exact(0x40).filter_map(|row| u64_at(row, 0)).collect();
            if !ids.iter().all(|id| plausible_title_id(*id)) {
                ids.clear();
            }
        }
    }
    Some(ids)
}

/// The title IDs of an NSP's (or NSZ's) tickets: its PFS0 file list names each one after its
/// rights ID, which starts with the title ID.
fn nsp_ticket_ids(path: &Path) -> Vec<u64> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let mut head = [0u8; 0x10];
    if file.read_exact(&mut head).is_err() || &head[0..4] != b"PFS0" {
        return Vec::new();
    }
    let count = u32_at(&head, 4).unwrap_or(0) as usize;
    let strings = u32_at(&head, 8).unwrap_or(0) as usize;
    if count == 0 || count > 4096 || strings > 0x10_0000 {
        return Vec::new();
    }
    let mut table = vec![0u8; count * 0x18 + strings];
    if file.read_exact(&mut table).is_err() {
        return Vec::new();
    }
    let (entries, names) = table.split_at(count * 0x18);
    let mut ids = Vec::new();
    for entry in entries.chunks_exact(0x18) {
        let Some(offset) = u32_at(entry, 0x10) else { continue };
        let Some(rest) = names.get(offset as usize..) else { continue };
        let name = rest.split(|&b| b == 0).next().unwrap_or(&[]);
        let Ok(name) = std::str::from_utf8(name) else { continue };
        if let Some(rights) = name.strip_suffix(".tik") {
            if rights.len() == 32 && rights.is_ascii() {
                ids.extend(switch_title_id(&rights[..16]));
            }
        }
    }
    ids
}

/// The program ID of an extracted game, from `exefs/main.npdm` (its ACI0 section).
fn npdm_program_id(folder: &Path) -> Option<u64> {
    let data = read_prefix(&folder.join("exefs").join("main.npdm"), 0x10_000)?;
    if data.get(0..4)? != b"META" {
        return None;
    }
    let aci = u32_at(&data, 0x70)? as usize;
    if data.get(aci..aci + 4)? != b"ACI0" {
        return None;
    }
    let id = u64_at(&data, aci + 0x10)?;
    plausible_title_id(id).then_some(id)
}

/// An N64 ROM's game code (media, 2-letter cartridge ID, region: NSME) and byte order.
fn n64_game_code(path: &Path) -> Option<(String, N64Order)> {
    let mut head = read_prefix(path, 0x40)?;
    if head.len() < 0x40 {
        return None;
    }
    let order = match &head[0..4] {
        [0x80, 0x37, 0x12, 0x40] => N64Order::Big,
        [0x37, 0x80, 0x40, 0x12] => N64Order::Swapped,
        [0x40, 0x12, 0x37, 0x80] => N64Order::Little,
        _ => return None,
    };
    to_big_endian(&mut head, order);
    let code = &head[0x3B..0x3F];
    if !code[1..3].iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let code = code
        .iter()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                b.to_ascii_uppercase() as char
            } else {
                '?'
            }
        })
        .collect();
    Some((code, order))
}

/// .v64 and .n64 ROMs back to the .z64 byte order, which dump CRCs are given for.
fn to_big_endian(data: &mut [u8], order: N64Order) {
    match order {
        N64Order::Big => {}
        N64Order::Swapped => data.chunks_exact_mut(2).for_each(|c| c.swap(0, 1)),
        N64Order::Little => data.chunks_exact_mut(4).for_each(|c| c.reverse()),
    }
}

fn crc_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        table
    })
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    let table = crc_table();
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// The CRC32 of a whole file (of an N64 ROM in the .z64 byte order).
fn crc32_file(path: &Path, order: Option<N64Order>) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0u8; 1 << 20];
    let mut crc = !0u32;
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            match file.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        if filled == 0 {
            break;
        }
        let chunk = &mut buf[..filled];
        if let Some(order) = order {
            to_big_endian(chunk, order);
        }
        crc = crc32_update(crc, chunk);
        if filled < buf.len() {
            break;
        }
    }
    Some(!crc)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("mango-dumps-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn file(&self, rel: &str, data: &[u8]) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, data).unwrap();
            p
        }
        fn dir(&self, rel: &str) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(&p).unwrap();
            p
        }
        fn path(&self) -> String {
            self.0.to_string_lossy().to_string()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn spec(id: &str, role: &str, file: bool, folder: bool, exts: &[&str]) -> PrepareInputSpec {
        PrepareInputSpec {
            id: id.into(),
            label: String::new(),
            role: role.into(),
            optional: false,
            accepts_file: file,
            accepts_folder: folder,
            extensions: exts.iter().map(|e| e.to_string()).collect(),
        }
    }

    fn nup(ids: &[u64]) -> Vec<u8> {
        let mut data = vec![0u8; 0xB0];
        data[0..4].copy_from_slice(b"NUP\x01");
        data[0x80..0x84].copy_from_slice(b"TOC\x01");
        data[0x84..0x88].copy_from_slice(&(ids.len() as u32).to_le_bytes());
        for id in ids {
            let mut row = vec![0u8; 0x40];
            row[0..8].copy_from_slice(&id.to_le_bytes());
            data.extend(row);
        }
        data
    }

    fn nsp(ticket_title: u64) -> Vec<u8> {
        let names = format!("0123abcd.cnmt.nca\0{:016X}0000000000000005.tik\0", ticket_title);
        let mut data = b"PFS0".to_vec();
        data.extend(2u32.to_le_bytes());
        data.extend((names.len() as u32).to_le_bytes());
        data.extend(0u32.to_le_bytes());
        for name_offset in [0u32, 18] {
            data.extend([0u8; 16]);
            data.extend(name_offset.to_le_bytes());
            data.extend(0u32.to_le_bytes());
        }
        data.extend(names.as_bytes());
        data
    }

    fn n64_rom(code: &[u8; 4], order: N64Order) -> Vec<u8> {
        let mut rom = vec![0u8; 0x1000];
        rom[0..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        rom[0x20..0x2A].copy_from_slice(b"TEST ROM  ");
        rom[0x3B..0x3F].copy_from_slice(code);
        for (i, b) in rom.iter_mut().enumerate().skip(0x40) {
            *b = (i * 7) as u8;
        }
        to_big_endian(&mut rom, order); // the same swap both ways
        rom
    }

    fn npdm(program_id: u64) -> Vec<u8> {
        let mut data = vec![0u8; 0x100];
        data[0..4].copy_from_slice(b"META");
        data[0x70..0x74].copy_from_slice(&0x80u32.to_le_bytes());
        data[0x80..0x84].copy_from_slice(b"ACI0");
        data[0x90..0x98].copy_from_slice(&program_id.to_le_bytes());
        data
    }

    fn best(found: &HashMap<String, Vec<DumpCandidate>>, id: &str) -> Option<(String, String, bool)> {
        found.get(id).and_then(|list| list.first()).map(|c| {
            let name = Path::new(&c.path).file_name().unwrap().to_string_lossy().to_string();
            (name, c.reason.clone(), c.confident)
        })
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(!crc32_update(!0, b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn reads_n64_game_codes_in_every_byte_order() {
        let tmp = TempDir::new();
        for (name, order) in [
            ("a.z64", N64Order::Big),
            ("b.v64", N64Order::Swapped),
            ("c.n64", N64Order::Little),
        ] {
            let path = tmp.file(name, &n64_rom(b"NSME", order));
            assert_eq!(n64_game_code(&path), Some(("NSME".to_string(), order)), "{name}");
        }
        let junk = tmp.file("d.z64", &[0u8; 0x40]);
        assert_eq!(n64_game_code(&junk), None);
    }

    #[test]
    fn reads_title_ids_from_names_and_packages() {
        assert_eq!(
            ids_in_name("Donkey Kong Bananza [040074A01BF12000][v0]"),
            vec![0x0400_74A0_1BF1_2000]
        );
        assert!(ids_in_name("x0100F2C0115B6000 and 0000000000000000").is_empty());

        let tmp = TempDir::new();
        let package = tmp.file("g.nup", &nup(&[0x0400_74A0_1BF1_2000, 0x0400_74A0_1BF1_2800]));
        assert_eq!(
            nup_title_ids(&package),
            Some(vec![0x0400_74A0_1BF1_2000, 0x0400_74A0_1BF1_2800])
        );
        let not_nup = tmp.file("h.nup", &[1u8; 0x200]);
        assert_eq!(nup_title_ids(&not_nup), None);
        let update = tmp.file("u.nsp", &nsp(0x0100_F2C0_115B_6800));
        assert_eq!(nsp_ticket_ids(&update), vec![0x0100_F2C0_115B_6800]);
        tmp.file("x/exefs/main.npdm", &npdm(0x0100_0000_000F_E000));
        assert_eq!(npdm_program_id(&tmp.0.join("x")), Some(0x0100_0000_000F_E000));
    }

    #[test]
    fn game_names_match_subtitles_and_initials() {
        let names = GameNames::new("The Legend of Zelda: Tears of the Kingdom");
        let fits = |text: &str| names.matches(&found(PathBuf::from(text), false, "nsp".into(), 0));
        assert!(fits("D:\\Dumps\\Zelda TotK.nsp").1);
        assert_eq!(fits("D:\\Dumps\\Tears of the Kingdom.nsp").0, 1.0);
        assert_eq!(fits("D:\\Dumps\\TearsOfTheKingdom.nsp").0, 1.0);
        let botw = fits("D:\\Dumps\\The Legend of Zelda - Breath of the Wild.nsp");
        assert!(botw.0 < 0.75 && !botw.1);

        let odyssey = GameNames::new("Super Mario Odyssey");
        let party = odyssey.matches(&found(PathBuf::from("D:\\Super Mario Party.nsp"), false, "nsp".into(), 0));
        assert!(party.0 < 0.75 && !party.1);
    }

    #[test]
    fn finds_nup_packages_by_their_titles_and_refuses_another_game() {
        let install = TempDir::new();
        install.file(
            "recomplauncher.json",
            br#"{"format": 1, "inputs": [
                {"id": "game", "formats": [{"type": "file", "extensions": ["nup"]}, {"type": "folder"}],
                 "check": {"ids": ["040074A01BF12000", "040074A01BF12800"]}},
                {"id": "update", "role": "update", "formats": [{"type": "file", "extensions": ["nup"]}]},
                {"id": "dlc", "role": "dlc", "formats": [{"type": "file", "extensions": ["nup"]}]}]}"#,
        );
        let dumps = TempDir::new();
        dumps.file("Switch 2/base.nup", &nup(&[0x0400_74A0_1BF1_2000]));
        dumps.file("Switch 2/upd.nup", &nup(&[0x0400_74A0_1BF1_2800]));
        dumps.file("Switch 2/extra.nup", &nup(&[0x0400_74A0_1BF1_3001]));
        dumps.file("Switch 2/Donkey Kong Bananza other.nup", &nup(&[0x0400_1111_2222_3000]));

        let inputs = [
            spec("game", "game", true, true, &["nup"]),
            spec("update", "update", true, false, &["nup"]),
            spec("dlc", "dlc", true, false, &["nup"]),
        ];
        let found = find_candidates_in(
            "Donkey Kong Bananza",
            &install.0,
            &inputs,
            &[dumps.path()],
            &[],
        );
        assert_eq!(best(&found, "game"), Some(("base.nup".into(), "id".into(), true)));
        assert_eq!(best(&found, "update"), Some(("upd.nup".into(), "id".into(), true)));
        assert_eq!(best(&found, "dlc"), Some(("extra.nup".into(), "id".into(), true)));
        assert!(found
            .values()
            .flatten()
            .all(|c| !c.path.contains("other.nup")));
    }

    #[test]
    fn an_update_that_keeps_its_game_id_goes_to_the_update_row() {
        // In a .nup, an update can keep the game's title ID, with a newer version
        let install = TempDir::new();
        install.file(
            "recomplauncher.json",
            br#"{"format": 1, "inputs": [
                {"id": "game", "formats": [{"type": "file", "extensions": ["nup"]}],
                 "check": {"ids": ["040074A01BF12000", "040074A01BF12800"]}},
                {"id": "update", "role": "update", "formats": [{"type": "file", "extensions": ["nup"]}]}]}"#,
        );
        let dumps = TempDir::new();
        dumps.file("DKB/Donkey Kong Bananza.nup", &nup(&[0x0400_74A0_1BF1_2000]));
        dumps.file("DKB/Donkey Kong Bananza Update 3.2.0.nup", &nup(&[0x0400_74A0_1BF1_2000]));

        let inputs = [
            spec("game", "game", true, false, &["nup"]),
            spec("update", "update", true, false, &["nup"]),
        ];
        let found = find_candidates_in(
            "Donkey Kong Bananza",
            &install.0,
            &inputs,
            &[dumps.path()],
            &[],
        );
        assert_eq!(
            best(&found, "game"),
            Some(("Donkey Kong Bananza.nup".into(), "id".into(), true))
        );
        assert_eq!(
            best(&found, "update"),
            Some(("Donkey Kong Bananza Update 3.2.0.nup".into(), "id".into(), true))
        );
    }

    #[test]
    fn finds_an_extracted_game_by_its_folder_name() {
        let install = TempDir::new();
        install.file(
            "recomplauncher.json",
            br#"{"format": 1, "game": {"kind": "folder", "check": {"file": "exefs/main"}}}"#,
        );
        let dumps = TempDir::new();
        dumps.file("Super Mario Odyssey/exefs/main", b"nso");
        dumps.dir("Super Mario Odyssey/romfs");
        dumps.file("Mario Kart World/exefs/main", b"nso");
        dumps.dir("Mario Kart World/romfs");
        dumps.dir("Super Mario Odyssey copy/romfs"); // no exefs: not an extracted game

        let inputs = [spec("game", "game", false, true, &[])];
        let found = find_candidates_in(
            "Super Mario Odyssey",
            &install.0,
            &inputs,
            &[dumps.path()],
            &[],
        );
        let list = &found["game"];
        assert_eq!(list.len(), 1);
        assert!(list[0].folder && list[0].confident);
        assert!(list[0].path.ends_with("Super Mario Odyssey"));
    }

    #[test]
    fn tells_the_game_from_its_update_by_their_tickets() {
        let install = TempDir::new();
        let dumps = TempDir::new();
        dumps.file("Switch/Zelda TotK.nsp", &nsp(0x0100_F2C0_115B_6000));
        dumps.file("Switch/Zelda TotK 1.2.1.nsp", &nsp(0x0100_F2C0_115B_6800));
        dumps.file("Switch/Zelda BotW.nsp", &nsp(0x0100_5090_0B85_8000));
        dumps.file("Keys/prod.keys", b"keys");
        dumps.file("Keys/title.keys", b"keys");

        let mut keys = spec("keys", "key", true, false, &["keys"]);
        keys.label = "Your console's prod.keys".into();
        let inputs = [
            spec("game", "game", true, false, &["xci", "nsp", "xcz", "nsz"]),
            spec("update", "update", true, false, &["nsp", "nsz"]),
            keys,
            spec("firmware", "other", false, true, &[]),
        ];
        let found = find_candidates_in(
            "The Legend of Zelda: Tears of the Kingdom",
            &install.0,
            &inputs,
            &[dumps.path()],
            &[],
        );
        assert_eq!(best(&found, "game"), Some(("Zelda TotK.nsp".into(), "name".into(), true)));
        assert_eq!(
            best(&found, "update"),
            Some(("Zelda TotK 1.2.1.nsp".into(), "name".into(), true))
        );
        assert_eq!(found["update"].len(), 1);
        assert_eq!(best(&found, "keys"), Some(("prod.keys".into(), "keys".into(), true)));
        assert!(!found.contains_key("firmware"));
    }

    #[test]
    fn offers_the_keys_an_emulator_already_has() {
        let install = TempDir::new();
        let emulator = TempDir::new();
        emulator.file("system/prod.keys", b"keys");
        let inputs = [spec("prod", "key", true, false, &["keys"])];
        let found = find_candidates_in(
            "Any game",
            &install.0,
            &inputs,
            &[],
            &[("Ryujinx".to_string(), emulator.0.join("system"))],
        );
        let best = &found["prod"][0];
        assert_eq!(best.reason, "emulator");
        assert_eq!(best.source.as_deref(), Some("Ryujinx"));
        assert!(best.confident);
    }

    #[test]
    fn verifies_a_known_n64_dump_in_any_byte_order() {
        let rom = n64_rom(b"NSME", N64Order::Big);
        let crc = !crc32_update(!0, &rom);
        let install = TempDir::new();
        install.file(
            "recomplauncher.json",
            format!(
                r#"{{"format": 1, "inputs": [{{"id": "game", "formats": [{{"type": "file", "extensions": ["z64", "v64", "n64"]}}],
                    "check": {{"n64_id": "SM"}}, "dumps": [{{"name": "Test (USA)", "size": {}, "crc32": "{:08x}"}}]}}]}}"#,
                rom.len(),
                crc
            )
            .as_bytes(),
        );
        let dumps = TempDir::new();
        dumps.file("N64/my rom.v64", &n64_rom(b"NSME", N64Order::Swapped));
        dumps.file("N64/other game.z64", &n64_rom(b"NZLE", N64Order::Big));

        let inputs = [spec("game", "game", true, false, &["z64", "v64", "n64"])];
        let found = find_candidates_in("Test", &install.0, &inputs, &[dumps.path()], &[]);
        assert_eq!(found["game"].len(), 1);
        assert_eq!(best(&found, "game"), Some(("my rom.v64".into(), "verified".into(), true)));
    }

    #[test]
    fn leaves_out_files_whose_name_does_not_fit() {
        let install = TempDir::new();
        let dumps = TempDir::new();
        dumps.file("Super Mario Party.nsp", b"x");
        dumps.file("Mario Kart 8 Deluxe.xci", b"x");
        let inputs = [spec("game", "game", true, false, &["nsp", "xci"])];
        let found =
            find_candidates_in("Super Mario Odyssey", &install.0, &inputs, &[dumps.path()], &[]);
        assert!(found.is_empty());
    }
}
