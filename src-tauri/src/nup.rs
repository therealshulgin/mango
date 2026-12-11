//! What a `.nup` package (a decrypted Switch 2 dump) holds, read from its table of contents only:
//! its titles, and how many files each title's romfs has. Nothing of the game itself is read.
//!
//! The layout, little-endian:
//! - `NUP\x01` at 0, a table of contents at 0x80: `TOC\x01`, u32 titles, u64 dirs, u64 files,
//!   u64 strings offset (from 0x80), u64 strings size;
//! - title rows from 0xB0, 0x40 bytes each: u64 title ID, u32 root dir, u32 exefs dir, u32 romfs
//!   dir (0xFFFFFFFF when the title has none: an add-on has no exefs), u32 version;
//! - then the dirs, 24 bytes each (u32 name offset, u32 name length, u32 first child, u32 children),
//!   the files, 80 bytes each, and the child list up to the strings: u32 node indexes, a dir below
//!   the dir count, else a file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const NONE: u32 = u32::MAX;
const TOC: u64 = 0x80;
const ROWS: u64 = 0xB0;
const ROW: usize = 0x40;
const DIR: u64 = 24;
const FILE: u64 = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupTitle {
    pub index: usize,
    pub id: u64,
    pub version: u32,
    /// Holds code (an exefs): the game or one of its updates, never an add-on.
    pub has_code: bool,
    /// The files under its romfs.
    pub romfs_files: usize,
}

struct Toc {
    dirs: u64,
    files: u64,
    strings: u64,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn read_at(file: &mut File, at: u64, len: u64) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; usize::try_from(len).ok()?];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// The table of contents and the title rows, or `None` if the file is not a `.nup`. No rows (and
/// no table) when its table of contents cannot be read.
fn head(file: &mut File) -> Option<(Option<Toc>, Vec<u8>)> {
    let top = read_at(file, 0, ROWS)?;
    if &top[0..3] != b"NUP" {
        return None;
    }
    let titles = u32_at(&top, 0x84).unwrap_or(0) as usize;
    if &top[0x80..0x84] != b"TOC\x01" || !(1..=256).contains(&titles) {
        return Some((None, Vec::new()));
    }
    let Some(rows) = read_at(file, ROWS, (titles * ROW) as u64) else {
        return Some((None, Vec::new()));
    };
    let toc = Toc {
        dirs: u64_at(&top, 0x88)?,
        files: u64_at(&top, 0x90)?,
        strings: u64_at(&top, 0x98)?,
    };
    Some((Some(toc), rows))
}

/// The title rows only, `(title ID, holds code)` for each, or `None` if the file is not a `.nup`.
pub fn title_ids(path: &Path) -> Option<Vec<(u64, bool)>> {
    let mut file = File::open(path).ok()?;
    let (_, rows) = head(&mut file)?;
    Some(
        rows.chunks_exact(ROW)
            .filter_map(|row| Some((u64_at(row, 0)?, u32_at(row, 12)? != NONE)))
            .collect(),
    )
}

/// The titles of a `.nup` with their romfs file counts, or `None` if the file is not one or its
/// table of contents does not add up.
pub fn titles(path: &Path) -> Option<Vec<NupTitle>> {
    let mut file = File::open(path).ok()?;
    let (toc, rows) = head(&mut file)?;
    let Toc { dirs, files, strings } = toc?;
    if dirs == 0 || dirs > 1 << 20 || files > 1 << 24 {
        return None;
    }
    let dirs_at = ROWS + rows.len() as u64;
    let kids_at = dirs_at + DIR * dirs + FILE * files;
    let strings_at = TOC.checked_add(strings)?;
    if strings_at < kids_at || (strings_at - kids_at) % 4 != 0 {
        return None;
    }
    let kid_count = (strings_at - kids_at) / 4;
    if kid_count > dirs + files + 1024 {
        return None;
    }
    let dir_table = read_at(&mut file, dirs_at, DIR * dirs)?;
    let kids: Vec<u32> = read_at(&mut file, kids_at, kid_count * 4)?
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();

    // The files below a dir, each dir counted once (a damaged table could loop)
    let dirs = dirs as usize;
    // A well-formed table lists each child once, so one title's walk reads at most `kid_count`
    // children. A dir is marked seen as it is pushed, never as it is popped, and a table whose
    // dirs share a child range is refused once it reads more: without this, such a table pushed
    // the same dirs again and again and rescanned their children, O(N^2) in time and memory for
    // an O(N) file (R2-EXEC-06).
    let cap = kid_count as usize;
    let mut seen = vec![usize::MAX; dirs];
    let mut count_files = |title: usize, root: u32| -> Option<usize> {
        if root == NONE {
            return Some(0);
        }
        let root = root as usize;
        if root >= dirs {
            return None;
        }
        seen[root] = title;
        let mut stack = vec![root];
        let mut found = 0;
        let mut edges = 0usize;
        while let Some(d) = stack.pop() {
            let first = u32_at(&dir_table, d * DIR as usize + 8)? as usize;
            let n = u32_at(&dir_table, d * DIR as usize + 12)? as usize;
            edges = edges.checked_add(n)?;
            if edges > cap {
                return None;
            }
            for &k in kids.get(first..first.checked_add(n)?)? {
                match k as usize {
                    k if k < dirs => {
                        if std::mem::replace(&mut seen[k], title) != title {
                            stack.push(k);
                        }
                    }
                    k if (k as u64) < dirs as u64 + files => found += 1,
                    _ => return None,
                }
            }
        }
        Some(found)
    };

    rows.chunks_exact(ROW)
        .enumerate()
        .map(|(index, row)| {
            Some(NupTitle {
                index,
                id: u64_at(row, 0)?,
                version: u32_at(row, 20)?,
                has_code: u32_at(row, 12)? != NONE,
                romfs_files: count_files(index, u32_at(row, 16)?)?,
            })
        })
        .collect()
}

/// How to make a complete game folder out of a `.nup` whose newest title is not the whole game:
/// an update that holds only its changed files (Super Mario Bros. Wonder - Nintendo Switch 2
/// Edition v1.2.1: one file), or an add-on. Builders that take the newest title (Wondershot,
/// HeyListen) stop on such a package; they take an extracted folder instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitPackage {
    /// The whole game: its exefs and romfs first.
    pub base: usize,
    /// The newer program titles, oldest first: their exefs and romfs files go over the base's.
    pub updates: Vec<usize>,
    /// The add-ons (no code): their romfs goes into `dlc/romfs`.
    pub addons: Vec<usize>,
}

/// The first title with the highest version, as Python's `max` picks it.
fn newest<'a>(titles: impl Iterator<Item = &'a NupTitle>) -> Option<&'a NupTitle> {
    titles.fold(None, |best, t| match best {
        Some(b) if b.version >= t.version => Some(b),
        _ => Some(t),
    })
}

pub fn split_package(titles: &[NupTitle]) -> Option<SplitPackage> {
    let largest = titles.iter().filter(|t| t.has_code).map(|t| t.romfs_files).max()?;
    // A whole game: code, and at least half as many romfs files as the largest program title
    let whole = |t: &NupTitle| t.has_code && t.romfs_files * 2 >= largest;
    // What builders take: the newest program title (Wondershot), or the newest title (HeyListen)
    let newest_program = newest(titles.iter().filter(|t| t.has_code))?;
    let newest_title = newest(titles.iter())?;
    if whole(newest_program) && whole(newest_title) {
        return None;
    }
    let base = newest(titles.iter().filter(|t| whole(t)))?;
    let mut updates: Vec<&NupTitle> = titles
        .iter()
        .filter(|t| t.has_code && t.version > base.version)
        .collect();
    updates.sort_by_key(|t| (t.version, t.index));
    let mut addons: Vec<&NupTitle> = titles
        .iter()
        .filter(|t| !t.has_code && t.romfs_files > 0)
        .collect();
    addons.sort_by_key(|t| (t.version, t.index));
    Some(SplitPackage {
        base: base.index,
        updates: updates.iter().map(|t| t.index).collect(),
        addons: addons.iter().map(|t| t.index).collect(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A `.nup` table of contents: per title `(ID, version, code, romfs files)`. Each romfs is one
    /// dir holding its files, and each exefs one dir with one file.
    pub(crate) fn package(titles: &[(u64, u32, bool, usize)]) -> Vec<u8> {
        let dir_count: u32 = titles.iter().map(|t| 1 + u32::from(t.2)).sum();
        let mut dirs: Vec<(u32, u32)> = Vec::new(); // (first child, children)
        let mut kids: Vec<u32> = Vec::new();
        let mut files = 0u32;
        let mut rows = Vec::new();
        for &(id, version, code, romfs_files) in titles {
            let mut exefs = NONE;
            if code {
                exefs = dirs.len() as u32;
                dirs.push((kids.len() as u32, 1));
                kids.push(dir_count + files);
                files += 1;
            }
            let romfs = dirs.len() as u32;
            dirs.push((kids.len() as u32, romfs_files as u32));
            for _ in 0..romfs_files {
                kids.push(dir_count + files);
                files += 1;
            }
            rows.push((id, exefs, romfs, version));
        }
        let mut data = vec![0u8; ROWS as usize];
        data[0..4].copy_from_slice(b"NUP\x01");
        data[0x80..0x84].copy_from_slice(b"TOC\x01");
        data[0x84..0x88].copy_from_slice(&(titles.len() as u32).to_le_bytes());
        data[0x88..0x90].copy_from_slice(&(dirs.len() as u64).to_le_bytes());
        data[0x90..0x98].copy_from_slice(&u64::from(files).to_le_bytes());
        let kids_at = ROWS as usize
            + titles.len() * ROW
            + dirs.len() * DIR as usize
            + files as usize * FILE as usize;
        let strings = (kids_at + kids.len() * 4) as u64 - TOC;
        data[0x98..0xA0].copy_from_slice(&strings.to_le_bytes());
        for (id, exefs, romfs, version) in rows {
            let mut row = vec![0u8; ROW];
            row[0..8].copy_from_slice(&id.to_le_bytes());
            row[12..16].copy_from_slice(&exefs.to_le_bytes());
            row[16..20].copy_from_slice(&romfs.to_le_bytes());
            row[20..24].copy_from_slice(&version.to_le_bytes());
            data.extend(row);
        }
        for (first, n) in dirs {
            let mut dir = vec![0u8; DIR as usize];
            dir[8..12].copy_from_slice(&first.to_le_bytes());
            dir[12..16].copy_from_slice(&n.to_le_bytes());
            data.extend(dir);
        }
        data.extend(vec![0u8; files as usize * FILE as usize]);
        for k in kids {
            data.extend(k.to_le_bytes());
        }
        data
    }

    fn temp_nup(data: &[u8]) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("mango-nup-{}.nup", uuid::Uuid::new_v4()));
        std::fs::write(&path, data).unwrap();
        path
    }

    fn read(titles: &[(u64, u32, bool, usize)]) -> Vec<NupTitle> {
        let path = temp_nup(&package(titles));
        let found = super::titles(&path);
        let _ = std::fs::remove_file(&path);
        found.expect("a .nup")
    }

    const WONDER: u64 = 0x0400_1510_0B51_4001;
    const WONDER_ADDON: u64 = 0x0100_1510_0B51_5001;

    #[test]
    fn reads_titles_and_their_romfs_file_counts() {
        let titles = read(&[(WONDER, 0, true, 40), (WONDER, 327_680, true, 1), (WONDER_ADDON, 0, false, 25)]);
        let summary: Vec<_> = titles
            .iter()
            .map(|t| (t.index, t.version, t.has_code, t.romfs_files))
            .collect();
        assert_eq!(summary, vec![(0, 0, true, 40), (1, 327_680, true, 1), (2, 0, false, 25)]);
        assert_eq!(titles[2].id, WONDER_ADDON);
    }

    #[test]
    fn an_update_holding_only_its_changed_files_needs_a_whole_folder() {
        // Super Mario Bros. Wonder - Nintendo Switch 2 Edition (v1.2.1 & DLC), 2026-12-10
        let titles = read(&[(WONDER, 0, true, 40), (WONDER, 327_680, true, 1), (WONDER_ADDON, 0, false, 25)]);
        assert_eq!(
            split_package(&titles),
            Some(SplitPackage { base: 0, updates: vec![1], addons: vec![2] })
        );
    }

    #[test]
    fn whole_updates_and_single_titles_are_left_alone() {
        // Donkey Kong Bananza (v3.2.0 & DLC), Ocarina of Time (v131072), Mario Kart World
        let dkb = read(&[
            (0x0400_74A0_1BF1_2000, 0, true, 75),
            (0x0400_74A0_1BF1_2000, 458_752, true, 77),
            (0x0400_74A0_1BF1_3001, 0, false, 7),
        ]);
        assert_eq!(split_package(&dkb), None);
        let oot = read(&[(0x0400_4860_24DE_C000, 65_536, true, 18), (0x0400_4860_24DE_C800, 131_072, true, 18)]);
        assert_eq!(split_package(&oot), None);
        let mkw = read(&[(0x0400_C3F0_0006_E000, 0, true, 20)]);
        assert_eq!(split_package(&mkw), None);
    }

    #[test]
    fn a_newest_add_on_needs_a_whole_folder_too() {
        // A builder that takes the newest title of all would take the add-on
        let titles = read(&[(WONDER, 0, true, 40), (WONDER_ADDON, 65_536, false, 25)]);
        assert_eq!(
            split_package(&titles),
            Some(SplitPackage { base: 0, updates: vec![], addons: vec![1] })
        );
    }

    /// Real packages, read where they are:
    /// `MANGO_NUP_DIR=<folder> cargo test --lib -- --ignored --nocapture local_nup_files`
    #[test]
    #[ignore]
    fn local_nup_files() {
        let Ok(dir) = std::env::var("MANGO_NUP_DIR") else {
            println!("MANGO_NUP_DIR is not set: nothing read");
            return;
        };
        let mut folders = vec![std::path::PathBuf::from(dir)];
        let mut depth = 0;
        while !folders.is_empty() && depth < 3 {
            let mut next = Vec::new();
            for folder in folders {
                for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        next.push(path);
                    } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nup")) {
                        let titles = super::titles(&path).expect("a readable .nup");
                        println!("{}", path.display());
                        for t in &titles {
                            println!(
                                "  title {} {:016x} v{} code {} romfs {}",
                                t.index, t.id, t.version, t.has_code, t.romfs_files
                            );
                        }
                        println!("  split: {:?}", split_package(&titles));
                    }
                }
            }
            folders = next;
            depth += 1;
        }
    }

    #[test]
    fn a_damaged_table_of_contents_is_not_read() {
        let mut data = package(&[(WONDER, 0, true, 3)]);
        let len = data.len();
        data[len - 4..].copy_from_slice(&999u32.to_le_bytes()); // a child past every node
        let path = temp_nup(&data);
        assert_eq!(super::titles(&path), None);
        assert_eq!(super::title_ids(&path), Some(vec![(WONDER, true)]));
        let _ = std::fs::remove_file(&path);
        let junk = temp_nup(&[1u8; 0x200]);
        assert_eq!(super::title_ids(&junk), None);
        let _ = std::fs::remove_file(&junk);
    }
}
