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

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::models::{DumpCandidate, PrepareInputSpec};

mod walk;
mod names;
mod headers;
mod discover;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use self::walk::*;
#[allow(unused_imports)]
use self::names::*;
#[allow(unused_imports)]
use self::headers::*;
pub use self::discover::{discover_folders, dumps_in};

/// Known good dumps are CRC-checked up to this size (N64 ROMs, small packages).
const CRC_MAX_SIZE: u64 = 256 * 1024 * 1024;
/// Beyond this many files of the right format, only the ones whose name fits are opened.
const CONTENT_READ_LIMIT: usize = 400;
const MAX_CANDIDATES: usize = 4;

const UPDATE_WORDS: &[&str] = &["update", "updates", "upd", "patch", "maj"];
const DLC_WORDS: &[&str] = &["dlc", "addon", "aoc"];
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
    /// Those that hold code (an exefs): the game or its update, whatever the ID's last digits
    /// say. A Switch 2 Edition's ends in 001 (Super Mario Bros. Wonder: 040015100B514001).
    program_ids: Vec<u64>,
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

/// Largest file taken for an N64 ROM: cartridges hold 64 MB at most, homebrew a little more.
const N64_ROM_MAX_SIZE: u64 = 128 * 1024 * 1024;

/// The N64 ROMs of the dump folders, subfolders included: files with an N64 extension and an
/// N64 header, in any byte order. Zipped ROMs are not opened, installed games not entered.
pub(crate) fn n64_roms(dump_dirs: &[String]) -> Vec<PathBuf> {
    let roots = distinct_roots(dump_dirs);
    let extensions: HashSet<String> = N64_EXTENSIONS.iter().map(|e| e.to_string()).collect();
    walk(&roots, &extensions, &HashSet::new(), false, &LIBRARY, discover::is_installed_game)
        .into_iter()
        .filter(|f| !f.folder && (0x1000..=N64_ROM_MAX_SIZE).contains(&f.size))
        .filter(|f| n64_game_code(&f.path).is_some())
        .map(|f| f.path)
        .collect()
}

/// The files of the dump folders, subfolders included, that may be an SNES ROM: `.sfc` and `.smc`
/// files, and `.zip` files small enough to hold one. Their content is read by the library, installed
/// games are not entered.
pub(crate) fn snes_roms(dump_dirs: &[String]) -> Vec<PathBuf> {
    use crate::emulation::snes::{MAX_ROM_SIZE, MIN_ROM_SIZE};
    let roots = distinct_roots(dump_dirs);
    let extensions: HashSet<String> = ["sfc", "smc", "zip"].iter().map(|e| e.to_string()).collect();
    walk(&roots, &extensions, &HashSet::new(), false, &LIBRARY, discover::is_installed_game)
        .into_iter()
        .filter(|f| !f.folder)
        .filter(|f| match f.ext.as_str() {
            // A zip may be smaller than its ROM, never much bigger
            "zip" => (64..=MAX_ROM_SIZE + 0x10_0000).contains(&f.size),
            _ => (MIN_ROM_SIZE..=MAX_ROM_SIZE).contains(&f.size),
        })
        .map(|f| f.path)
        .collect()
}

/// An N64 ROM's bytes in the .z64 byte order, or `None` when they are not an N64 ROM's.
pub(crate) fn n64_to_z64(mut data: Vec<u8>) -> Option<Vec<u8>> {
    let order = n64_order(&data)?;
    to_big_endian(&mut data, order);
    Some(data)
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
    // A CRC reads a whole file: none is computed past the time the walk has (DATA-07)
    let deadline = Instant::now() + WIZARD.time;
    // The game's own folder, or one holding it, is never its dump: Wonder installed inside its
    // extracted dump got that folder offered, and its builder refused it
    let roots = distinct_roots(dump_dirs);
    let found: Vec<Found> = walk(&roots, &extensions, &file_names, want_folders, &WIZARD, |_| false)
        .into_iter()
        .filter(|f| !(f.folder && holds_folder(&f.path, install_dir)))
        .collect();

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
                let scored = score(need, f, facts, &names, &families, deadline)?;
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

/// True when `folder` is `inner` or holds it, by its name or on the disk (a junction, another
/// spelling of the same path).
fn holds_folder(folder: &Path, inner: &Path) -> bool {
    use crate::guards::path_starts_with_ci;
    path_starts_with_ci(inner, folder)
        || match (std::fs::canonicalize(folder), std::fs::canonicalize(inner)) {
            (Ok(folder), Ok(inner)) => path_starts_with_ci(&inner, &folder),
            _ => false,
        }
}

/// The manifest's inputs by ID (or its older top-level `game`), as written.
fn manifest_inputs(install_dir: &Path) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    use crate::scanner::{read_text_capped, MAX_MANIFEST_BYTES};
    let Some(text) = read_text_capped(&install_dir.join("recomplauncher.json"), MAX_MANIFEST_BYTES) else {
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
                // A file of the folder, never a path elsewhere
                .filter(|s| !s.is_empty() && Path::new(s).components().all(|c| matches!(c, Component::Normal(_))));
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

/// How well a found file fits a row, or `None` when it doesn't. No file is read whole for its
/// CRC past `deadline`.
fn score(
    need: &Need,
    f: &Found,
    facts: &Facts,
    names: &GameNames,
    families: &HashSet<u64>,
    deadline: Instant,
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
    // A title that holds code is never DLC, whatever its ID ends with
    let title_kind = |id: u64| match kind(id) {
        Kind::Dlc if facts.program_ids.contains(&id) => Kind::Base,
        k => k,
    };
    if !facts.title_ids.is_empty() {
        if !families.is_empty() {
            if !facts.title_ids.iter().any(|id| families.contains(&family(*id))) {
                return None; // another game's copy
            }
            let exact = facts.title_ids.iter().any(|id| need.switch_ids.contains(id));
            score += if exact { 120 } else { 90 };
            reason = Some("id");
        }
        let by_id = facts.title_ids.iter().any(|id| title_kind(*id) == wanted);
        // An update can keep its game's ID with a newer version (a .nup does): its name tells
        let by_name =
            named(wanted) && facts.title_ids.iter().all(|id| title_kind(*id) == Kind::Base);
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

    // The game's name, in the file's or its folders' names
    let (ratio, acronym) = names.matches(f);

    // Known good dumps: same size, then the same CRC32
    if !need.dumps.is_empty() && !f.folder {
        let size_known = need.dumps.iter().any(|(size, _)| *size == Some(f.size));
        // A dump listed without its size is only checked on a file something else points to
        // (an ID, the expected name, the game's name): every file of the format used to be read
        // whole (DATA-07)
        let unsized_fits = need.dumps.iter().any(|(size, _)| size.is_none())
            && (reason.is_some()
                || need.file_name.as_deref() == Some(f.name.as_str())
                || ratio >= 0.75
                || acronym);
        let mut verified = false;
        if (size_known || unsized_fits) && f.size <= CRC_MAX_SIZE && Instant::now() < deadline {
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

    // The game's name decides when nothing else did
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
