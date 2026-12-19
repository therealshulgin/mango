//! Finds the player's own dumps for the prepare wizard, in the dump folders set in the settings
//! (subfolders included): ROMs, `.nup` packages, XCI/NSP, extracted games (`exefs` + `romfs`),
//! GameCube discs, Wii U archives and `prod.keys` / `title.keys`.
//!
//! Each input of the recomp's `recomplauncher.json` says what it takes (formats, `check.ids`,
//! `check.n64_id`, `check.nup_build_id`, `dumps`, `name`). A file is recognised by what can be
//! read from it cheaply and without keys (an N64 ROM header, the titles of a `.nup`, the tickets
//! of an NSP, the program ID in an extracted game's `main.npdm`, a GameCube disc's header, the list
//! of files of a `.wua`, a title ID in its name), then by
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
pub(crate) mod discs;
pub(crate) mod wiiu;
mod needs;
mod score;
mod discover;
pub(crate) mod archives;
mod shelves;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use self::walk::*;
pub(crate) use self::walk::stamp_in;
#[allow(unused_imports)]
use self::names::*;
#[allow(unused_imports)]
use self::headers::*;
pub(crate) use self::headers::npdm_program_id;
use self::needs::*;
use self::score::*;
pub use self::discover::{discover_folders, dumps_in};

/// Known good dumps are CRC-checked up to this size (N64 ROMs, small packages).
const CRC_MAX_SIZE: u64 = 256 * 1024 * 1024;
/// Beyond this many files of the right format, only the ones whose name fits are opened.
const CONTENT_READ_LIMIT: usize = 400;
const MAX_CANDIDATES: usize = 4;

/// A file or extracted game found in the dump folders.
#[derive(Debug, Clone)]
struct Found {
    path: PathBuf,
    /// An extracted game: a folder holding `exefs` and `romfs`, or a Wii U game's (`wiiu`).
    folder: bool,
    /// An extracted Wii U game: a folder holding `code`, `content` and `meta`.
    wiiu: bool,
    ext: String,
    size: u64,
    /// When it was last changed, in seconds.
    modified: u64,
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
    /// The GameCube disc an image holds.
    disc: Option<discs::Disc>,
    /// The titles of a Wii U archive or extracted game.
    wiiu: Vec<wiiu::Title>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum N64Order {
    Big,
    Swapped,
    Little,
}

/// Left in a folder of a game's files Mango unpacks beside its `.nup`: what it was made from, or `partial` while it is
/// being made.
pub(crate) const UNPACKED_STAMP: &str = ".mango-nup";

/// Largest file taken for an N64 ROM: cartridges hold 64 MB at most, homebrew a little more.
const N64_ROM_MAX_SIZE: u64 = 128 * 1024 * 1024;

/// A dual-layer Wii disc holds up to 8.5 GB; a bigger archive is something else.
const DISC_ARCHIVE_MAX_SIZE: u64 = 9 * 1024 * 1024 * 1024;

/// The files of the dump folders, subfolders included, with one of these extensions and a fitting size, and
/// the archives up to `packed` bytes that hold a game of `console`. Installed games are not entered.
fn games_of(
    dump_dirs: &[String],
    console: &str,
    extensions: &[&str],
    sizes: std::ops::RangeInclusive<u64>,
    packed: u64,
) -> Vec<PathBuf> {
    let wanted = extensions.iter().chain(&archives::ARCHIVE_EXTENSIONS).map(|e| e.to_string()).collect();
    let files = walk(&distinct_roots(dump_dirs), &wanted, &HashSet::new(), false, &LIBRARY, discover::is_installed_game);
    files
        .into_iter()
        .filter(|f| !f.folder)
        .filter(|f| match archives::is_archive(&f.path) {
            // It may be smaller than its game, never much bigger
            true => (64..=packed).contains(&f.size) && archives::console_of(&f.path, (f.size, f.modified), true).as_deref() == Some(console),
            false => sizes.contains(&f.size),
        })
        .map(|f| f.path)
        .collect()
}

/// The N64 ROMs of the dump folders: files with an N64 extension and an N64 header, in any byte
/// order, alone or in an archive.
pub(crate) fn n64_roms(dump_dirs: &[String]) -> Vec<PathBuf> {
    let mut roms = games_of(dump_dirs, "N64", N64_EXTENSIONS, 0x1000..=N64_ROM_MAX_SIZE, N64_ROM_MAX_SIZE);
    roms.retain(|path| archives::is_archive(path) || n64_game_code(path).is_some());
    roms
}

/// The files of the dump folders that may be an SNES ROM, alone or in an archive. Their content is read by
/// the library.
pub(crate) fn snes_roms(dump_dirs: &[String]) -> Vec<PathBuf> {
    use crate::emulation::snes::{MAX_ROM_SIZE, MIN_ROM_SIZE, ROM_EXTENSIONS};
    games_of(dump_dirs, "SNES", &ROM_EXTENSIONS, MIN_ROM_SIZE..=MAX_ROM_SIZE, MAX_ROM_SIZE + 0x10_0000)
}

/// The files of the dump folders that may be an NES ROM, alone or in an archive. Their content is read by
/// the library.
pub(crate) fn nes_roms(dump_dirs: &[String]) -> Vec<PathBuf> {
    use crate::emulation::nes::{MAX_PACKED_SIZE, MAX_ROM_SIZE, MIN_ROM_SIZE, ROM_EXTENSIONS};
    games_of(dump_dirs, "NES", &ROM_EXTENSIONS, MIN_ROM_SIZE..=MAX_ROM_SIZE, MAX_PACKED_SIZE)
}

/// The disc images of the dump folders that may be a GameCube game's, alone or in an archive. Their header is
/// read by the library.
pub(crate) fn gamecube_discs(dump_dirs: &[String]) -> Vec<PathBuf> {
    games_of(dump_dirs, "GameCube", &discs::DISC_EXTENSIONS, 0..=u64::MAX, DISC_ARCHIVE_MAX_SIZE)
}

/// The disc images of the dump folders that may be a Wii game's, alone or in an archive. Their header is
/// read by the library.
pub(crate) fn wii_discs(dump_dirs: &[String]) -> Vec<PathBuf> {
    games_of(dump_dirs, "Wii", &discs::DISC_EXTENSIONS, 0..=u64::MAX, DISC_ARCHIVE_MAX_SIZE)
}

/// The same, those in an archive left out: a recomp reads its disc by itself.
pub(crate) fn disc_images(dump_dirs: &[String]) -> Vec<PathBuf> {
    let roots = distinct_roots(dump_dirs);
    let extensions: HashSet<String> = discs::DISC_EXTENSIONS.iter().map(|e| e.to_string()).collect();
    walk(&roots, &extensions, &HashSet::new(), false, &LIBRARY, discover::is_installed_game)
        .into_iter()
        .filter(|f| !f.folder)
        .map(|f| f.path)
        .collect()
}

/// The files of the dump folders, subfolders included, by one of these names: the closest to their top first.
pub(crate) fn files_named(dump_dirs: &[String], names: &[&str]) -> Vec<PathBuf> {
    let names: HashSet<String> = names.iter().map(|name| name.to_lowercase()).collect();
    let files = walk(&distinct_roots(dump_dirs), &HashSet::new(), &names, false, &LIBRARY, discover::is_installed_game);
    files.into_iter().filter(|f| !f.folder).map(|f| f.path).collect()
}

/// The Wii U games of the dump folders, subfolders included: `.wua` archives, and the program of
/// each extracted game. Their titles are read by the library, installed games are not entered.
pub(crate) fn wiiu_games(dump_dirs: &[String]) -> Vec<PathBuf> {
    let roots = distinct_roots(dump_dirs);
    let extensions = HashSet::from(["wua".to_string()]);
    walk(&roots, &extensions, &HashSet::new(), true, &LIBRARY, discover::is_installed_game)
        .into_iter()
        .filter(|f| f.wiiu || !f.folder)
        .filter_map(|f| if f.folder { wiiu::folder_program(&f.path) } else { Some(f.path) })
        .collect()
}

/// Role of a Switch 1 / Switch 2 dump file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwitchDumpKind {
    Base,
    Update,
    Dlc,
}

/// Decoded Switch 1 / Switch 2 dump identity, including standalone updates and DLCs so Mango can
/// group them onto their base game instead of creating duplicate tiles or dropping them silently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SwitchDumpInfo {
    /// 1 for Switch 1 (Eden), 2 for Switch 2 (Lichii).
    pub generation: u8,
    pub kind: SwitchDumpKind,
    /// File's primary title ID (0 when unknown, e.g. bare `.xci` without ID in name).
    pub title_id: u64,
    /// Shared family ID (`title_id & !0x1FFF`) linking base games, updates (`...800`), and DLCs.
    pub base_id: u64,
    /// Highest numeric patch version found in metadata or filename (`v65536`, `v131072`, ...).
    pub version: Option<u32>,
}

/// Decoded Switch 1 / Switch 2 base dump identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SwitchDump {
    /// 1 for Switch 1 (Eden), 2 for Switch 2 (Lichii).
    pub generation: u8,
    /// Primary program / application title ID (0 when unknown, e.g. bare `.xci` without ID in name).
    pub title_id: u64,
}

fn is_switch_skip_dir(dir: &Path) -> bool {
    discover::is_installed_game(dir)
        || dir.join("Cargo.toml").is_file()
        || dir.join("package.json").is_file()
        || dir.join("CMakeLists.txt").is_file()
        || dir.join("mango-engine.txt").is_file()
        || dir.join("portable.txt").is_file()
}

/// Candidate Switch 1 / Switch 2 files (`.nup`, `.nx`, `.nsp`, `.xci`, `.nsz`, `.xcz`) in `dump_dirs`.
/// An extracted game (`exefs/` + `romfs/`) is left out: Eden opens `<folder>/main` for a folder
/// (core.cpp), and gives no RomFS to a loose `exefs/main` (deconstructed_rom_directory.cpp).
pub(crate) fn switch_candidates(dump_dirs: &[String]) -> Vec<PathBuf> {
    let roots = distinct_roots(dump_dirs);
    let extensions: HashSet<String> = ["nup", "nx", "nsp", "xci", "nsz", "xcz"]
        .iter()
        .map(|e| e.to_string())
        .collect();
    walk(&roots, &extensions, &HashSet::new(), false, &LIBRARY, is_switch_skip_dir)
        .into_iter()
        .filter(|f| !f.wiiu)
        .map(|f| f.path)
        .collect()
}

fn is_base_program_id(id: u64) -> bool {
    // Standard base (...000) or multi-program Switch 2 Edition (...001..7FF), excluding update (0x800) and DLC (>= 0x1000)
    (id & 0x1FFF) < 0x800
}

fn looks_like_update_name(path: &Path) -> bool {
    let lower = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    lower.contains("[upd]") || lower.contains("[update]") || lower.contains("update only")
}

fn looks_like_dlc_name(path: &Path) -> bool {
    let lower = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    lower.contains("[dlc]") || lower.contains("(dlc)")
}

fn classify_title_ids(ids: &[u64], path: &Path, version: Option<u32>) -> SwitchDumpInfo {
    if let Some(&base) = ids.iter().find(|&&id| is_base_program_id(id)) {
        let generation = if (base >> 56) == 0x04 { 2 } else { 1 };
        return SwitchDumpInfo {
            generation,
            kind: SwitchDumpKind::Base,
            title_id: base,
            base_id: family(base),
            version,
        };
    }
    if let Some(&upd) = ids.iter().find(|&&id| (id & 0x1FFF) == 0x800) {
        let generation = if (upd >> 56) == 0x04 { 2 } else { 1 };
        return SwitchDumpInfo {
            generation,
            kind: SwitchDumpKind::Update,
            title_id: upd,
            base_id: family(upd),
            version: version.or_else(|| version_in_name(&path.to_string_lossy())),
        };
    }
    let dlc = ids[0];
    let generation = if (dlc >> 56) == 0x04 { 2 } else { 1 };
    SwitchDumpInfo {
        generation,
        kind: SwitchDumpKind::Dlc,
        title_id: dlc,
        base_id: family(dlc),
        version,
    }
}

/// Resolves Switch dump classification from filename first, falling back to full path only when
/// the filename carries no Title ID (and honoring `[UPD]`/`[DLC]` markers before inheriting a
/// parent folder's Base Title ID).
fn classify_from_name(
    path: &Path,
    full_path: &str,
    default_gen: u8,
    version: Option<u32>,
) -> SwitchDumpInfo {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let file_ids = ids_in_name(&file_name);
    if !file_ids.is_empty() {
        return classify_title_ids(&file_ids, path, version);
    }
    let path_ids = ids_in_name(full_path);
    if looks_like_update_name(path) {
        let base_id = path_ids.first().copied().map(family).unwrap_or(0);
        let generation = path_ids
            .first()
            .map(|&id| if (id >> 56) == 0x04 { 2 } else { 1 })
            .unwrap_or(default_gen);
        return SwitchDumpInfo {
            generation,
            kind: SwitchDumpKind::Update,
            title_id: if base_id != 0 { base_id | 0x800 } else { 0 },
            base_id,
            version,
        };
    }
    if looks_like_dlc_name(path) {
        let base_id = path_ids.first().copied().map(family).unwrap_or(0);
        let generation = path_ids
            .first()
            .map(|&id| if (id >> 56) == 0x04 { 2 } else { 1 })
            .unwrap_or(default_gen);
        return SwitchDumpInfo {
            generation,
            kind: SwitchDumpKind::Dlc,
            title_id: 0,
            base_id,
            version,
        };
    }
    if !path_ids.is_empty() {
        return classify_title_ids(&path_ids, path, version);
    }
    SwitchDumpInfo {
        generation: default_gen,
        kind: SwitchDumpKind::Base,
        title_id: 0,
        base_id: 0,
        version,
    }
}

/// Reads a Switch 1 or Switch 2 dump cheaply (no keys needed) and classifies whether it is a base
/// game, an update patch, or a DLC add-on, together with its family ID and optional patch version.
pub(crate) fn classify_switch_dump(path: &Path) -> Option<SwitchDumpInfo> {
    let name_text = path.to_string_lossy();
    let name_ver = version_in_name(&name_text);

    if path.is_dir() {
        let id = npdm_program_id(path)?;
        let kind = if is_base_program_id(id) {
            SwitchDumpKind::Base
        } else if (id & 0x1FFF) == 0x800 {
            SwitchDumpKind::Update
        } else {
            SwitchDumpKind::Dlc
        };
        let generation = if (id >> 56) == 0x04 { 2 } else { 1 };
        return Some(SwitchDumpInfo {
            generation,
            kind,
            title_id: id,
            base_id: family(id),
            version: name_ver,
        });
    }

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "nup" => {
            let rows = nup_titles(path)?;
            if rows.is_empty() {
                return None;
            }
            let nup_ver = crate::nup::titles(path)
                .into_iter()
                .flatten()
                .map(|t| t.version)
                .filter(|&v| v > 0)
                .max()
                .or(name_ver);
            // Prefer a program row with a base/Switch 2 Edition ID (< 0x800)
            if let Some((id, _)) = rows
                .iter()
                .find(|(id, has_code)| *has_code && is_base_program_id(*id))
                .or_else(|| rows.iter().find(|(_, has_code)| *has_code))
            {
                let base = if is_base_program_id(*id) { *id } else { family(*id) };
                let generation = if rows.iter().any(|(r, has_code)| *has_code && (*r >> 56) == 0x04)
                    || (base >> 56) == 0x04
                {
                    2
                } else {
                    1
                };
                return Some(SwitchDumpInfo {
                    generation,
                    kind: SwitchDumpKind::Base,
                    title_id: base,
                    base_id: family(base),
                    version: nup_ver,
                });
            }
            let ids: Vec<u64> = rows.into_iter().map(|(id, _)| id).collect();
            Some(classify_title_ids(&ids, path, nup_ver))
        }
        "nsp" | "nsz" => {
            let head = read_prefix(path, 4)?;
            if head.as_slice() != b"PFS0" {
                return None;
            }
            let ver = nsp_cnmt_version(path).or(name_ver);
            let ids = nsp_ticket_ids(path);
            if !ids.is_empty() {
                return Some(classify_title_ids(&ids, path, ver));
            }
            Some(classify_from_name(path, &name_text, 1, ver))
        }
        "xci" | "xcz" => {
            let head = read_prefix(path, 0x104)?;
            let valid_xci = head.get(0x100..0x104) == Some(b"HEAD")
                || head.get(0..4) == Some(b"PFS0");
            if !valid_xci {
                return None;
            }
            Some(classify_from_name(path, &name_text, 1, name_ver))
        }
        "nx" => {
            let head = read_prefix(path, 4)?;
            if !head.starts_with(b"NX") {
                return None;
            }
            Some(classify_from_name(path, &name_text, 2, name_ver))
        }
        _ => None,
    }
}

/// Reads a Switch 1 or Switch 2 base dump cheaply (no keys needed). Returns `None` for standalone
/// updates, standalone DLCs, or invalid files.
pub(crate) fn read_switch_dump(path: &Path) -> Option<SwitchDump> {
    let info = classify_switch_dump(path)?;
    (info.kind == SwitchDumpKind::Base).then_some(SwitchDump {
        generation: info.generation,
        title_id: info.title_id,
    })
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
    let families = Families {
        switch: needs.iter().flat_map(|n| n.switch_ids.iter().map(|id| family(*id))).collect(),
        wiiu: needs.iter().flat_map(|n| n.wiiu_ids.iter().map(|id| wiiu::game_of(*id))).collect(),
    };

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

        if need.key_file.is_some() {
            // The copy holding the most keys first (dumped again after a system update), and none
            // that holds no key
            let mut counted: Vec<(usize, (i32, DumpCandidate))> = list
                .into_iter()
                .map(|entry| {
                    let held = crate::emulation::switch_ini::key_names(Path::new(&entry.1.path));
                    (held.map_or(0, |names| names.len()), entry)
                })
                .filter(|(held, _)| *held > 0)
                .collect();
            counted.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then(b.1 .0.cmp(&a.1 .0))
                    .then_with(|| a.1 .1.path.cmp(&b.1 .1.path))
            });
            list = counted.into_iter().map(|(_, entry)| entry).collect();
        } else {
            list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        }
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
