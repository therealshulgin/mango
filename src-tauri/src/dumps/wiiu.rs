//! What a Wii U dump tells of itself, without any key: the titles of a `.wua` archive, from its
//! list of files, and the one of an extracted game, from its `code\app.xml`. Nothing is unpacked.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Disc images Mango only names: reading them takes keys it never has.
pub(crate) const LOCKED_EXTENSIONS: [&str; 2] = ["wud", "wux"];

/// One title of a dump: the game, its update or an add-on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Title {
    pub(crate) id: u64,
    pub(crate) version: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TitleKind {
    Game,
    Update,
    AddOn,
}

impl Title {
    pub(crate) fn kind(&self) -> Option<TitleKind> {
        match self.id >> 32 {
            // Sold, then shown as a demo in shops and on the eShop
            0x0005_0000 | 0x0005_0002 => Some(TitleKind::Game),
            0x0005_000E => Some(TitleKind::Update),
            0x0005_000C => Some(TitleKind::AddOn),
            _ => None,
        }
    }
}

/// The game a title belongs to: its update and its add-ons share these digits.
pub(crate) fn game_of(title_id: u64) -> u32 {
    title_id as u32
}

/// A Wii U title ID, as manifests and folder names write it: "0005000010143600".
pub(crate) fn title_id(text: &str) -> Option<u64> {
    if text.len() != 16 {
        return None;
    }
    let id = u64::from_str_radix(text, 16).ok()?;
    Title { id, version: 0 }.kind().map(|_| id)
}

/// The folder of an extracted Wii U game holds these three.
pub(crate) const GAME_FOLDERS: [&str; 3] = ["code", "content", "meta"];

/// The title of an extracted game, update or add-on.
pub(crate) fn folder_title(folder: &Path) -> Option<Title> {
    let mut text = String::new();
    File::open(folder.join("code").join("app.xml")).ok()?.take(0x1_0000).read_to_string(&mut text).ok()?;
    let field = |name: &str| {
        let (_, after) = text.split_once(&format!("<{name} "))?;
        let (_, value) = after.split_once('>')?;
        value.split('<').next().map(str::trim)
    };
    Some(Title {
        id: title_id(field("title_id")?)?,
        version: field("title_version").and_then(|v| u16::from_str_radix(v, 16).ok()).unwrap_or(0),
    })
}

/// The program an extracted game starts with: the `.rpx` of its `code` folder.
pub(crate) fn folder_program(folder: &Path) -> Option<PathBuf> {
    let mut programs: Vec<PathBuf> = std::fs::read_dir(folder.join("code"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("rpx")) && path.is_file())
        .collect();
    programs.sort();
    programs.into_iter().next()
}

/// The folder of the extracted game whose program `path` is (`folder_program`).
pub(crate) fn game_folder(path: &Path) -> Option<&Path> {
    let code = path.parent().filter(|_| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("rpx")))?;
    code.parent()
}

/// A `.wua`'s end: six sections (where each is, its size), a checksum, the file's size, then the
/// version and the mark. Every number is written most significant byte first.
const FOOTER_LEN: usize = 144;
const VERSION: u32 = 0x61BF_3A01;
const MARK: u32 = 0x169F_52D6;
/// The sections Mango reads: the names, and the tree of files.
const NAMES: usize = 2;
const TREE: usize = 3;
const NODE_LEN: usize = 16;
/// Set in a node's name when it is a file.
const IS_FILE: u32 = 1 << 31;
/// More folders than this at the top are no dump's.
const MAX_TITLES: u32 = 64;

fn u32_be(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn u64_be(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

/// The titles of a `.wua`, each in a folder of its own at the top: "0005000010143600_v0". `None`
/// for a file that is no such archive.
pub(crate) fn archive_titles(path: &Path) -> Option<Vec<Title>> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut read = |at: u64, len: usize| -> Option<Vec<u8>> {
        // A damaged file leads anywhere: never past its end
        if at.checked_add(len as u64)? > size {
            return None;
        }
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut data = vec![0u8; len];
        file.read_exact(&mut data).ok()?;
        Some(data)
    };
    let footer = read(size.checked_sub(FOOTER_LEN as u64)?, FOOTER_LEN)?;
    if u32_be(&footer, 140)? != MARK || u32_be(&footer, 136)? != VERSION || u64_be(&footer, 128)? != size {
        return None;
    }
    let section = |n: usize| Some((u64_be(&footer, n * 16)?, u64_be(&footer, n * 16 + 8)?));
    let (names, names_len) = section(NAMES)?;
    let (tree, tree_len) = section(TREE)?;

    let root = read(tree, NODE_LEN)?;
    let (first, count) = (u32_be(&root, 4)?, u32_be(&root, 8)?);
    if u32_be(&root, 0)? & IS_FILE != 0 || count > MAX_TITLES {
        return None;
    }
    let mut titles = Vec::new();
    for n in 0..u64::from(count) {
        let at = (u64::from(first) + n) * NODE_LEN as u64;
        if at + NODE_LEN as u64 > tree_len {
            return None;
        }
        let name = u32_be(&read(tree.checked_add(at)?, NODE_LEN)?, 0)?;
        if name & IS_FILE != 0 || u64::from(name) >= names_len {
            continue;
        }
        // The names Mango looks for are short: one byte of length, then the name
        let name_at = names.checked_add(u64::from(name))?;
        let len = usize::from(read(name_at, 1)?[0]);
        if len >= 0x80 {
            continue;
        }
        let name = read(name_at.checked_add(1)?, len)?;
        titles.extend(std::str::from_utf8(&name).ok().and_then(titled_folder));
    }
    Some(titles)
}

/// "0005000010143600_v0" is a title and its version.
fn titled_folder(name: &str) -> Option<Title> {
    let (id, version) = name.split_once("_v")?;
    Some(Title { id: title_id(id)?, version: version.parse().ok()? })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A `.wua` with these folders at its top, and nothing in them.
    pub(crate) fn archive(folders: &[&str]) -> Vec<u8> {
        let mut names = Vec::new();
        let mut tree = Vec::new();
        let node = |tree: &mut Vec<u8>, name: u32, first: u32, count: u32| {
            for value in [name, first, count, 0] {
                tree.extend(value.to_be_bytes());
            }
        };
        node(&mut tree, 0x7FFF_FFFF, 1, folders.len() as u32);
        for folder in folders {
            node(&mut tree, names.len() as u32, 0, 0);
            names.push(folder.len() as u8);
            names.extend(folder.as_bytes());
        }
        let mut data = vec![0xAA; 0x100]; // the packed blocks, never read
        let (names_at, tree_at) = (data.len() as u64, (data.len() + names.len()) as u64);
        let (names_len, tree_len) = (names.len() as u64, tree.len() as u64);
        data.extend(names);
        data.extend(tree);
        let end = data.len() as u64;
        for (at, len) in [(0, 0x100), (0x100, 0), (names_at, names_len), (tree_at, tree_len), (end, 0), (end, 0)] {
            data.extend((at as u64).to_be_bytes());
            data.extend((len as u64).to_be_bytes());
        }
        data.extend([0u8; 32]);
        data.extend((end + FOOTER_LEN as u64).to_be_bytes());
        data.extend(VERSION.to_be_bytes());
        data.extend(MARK.to_be_bytes());
        data
    }

    pub(crate) fn app_xml(id: &str, version: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<app type=\"complex\" access=\"777\">\n  \
             <version type=\"unsignedInt\" length=\"4\">15</version>\n  \
             <title_id type=\"hexBinary\" length=\"8\">{id}</title_id>\n  \
             <title_version type=\"hexBinary\" length=\"2\">{version}</title_version>\n</app>\n"
        )
    }

    fn read(data: &[u8]) -> Option<Vec<Title>> {
        let path = std::env::temp_dir().join(format!("mango-wua-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, data).unwrap();
        let titles = archive_titles(&path);
        let _ = std::fs::remove_file(&path);
        titles
    }

    #[test]
    fn an_archive_names_its_titles() {
        let titles = read(&archive(&["0005000010143600_v0", "0005000e10143600_v81", "a note"])).unwrap();
        assert_eq!(
            titles,
            [Title { id: 0x0005_0000_1014_3600, version: 0 }, Title { id: 0x0005_000E_1014_3600, version: 81 }]
        );
        assert_eq!(titles.iter().map(Title::kind).collect::<Vec<_>>(), [Some(TitleKind::Game), Some(TitleKind::Update)]);
        assert_eq!(game_of(titles[0].id), game_of(titles[1].id), "the update is this game's");
    }

    #[test]
    fn other_files_are_no_archive() {
        let whole = archive(&["0005000010143600_v0"]);
        assert_eq!(read(&whole[..whole.len() - 1]), None, "cut short");
        assert_eq!(read(&[0u8; 300]), None);
        assert_eq!(read(b"short"), None);
        // Its tree said to be elsewhere, or to hold a million folders
        let footer = whole.len() - FOOTER_LEN;
        let mut broken = whole.clone();
        broken[footer + TREE * 16..footer + TREE * 16 + 8].fill(0x7F);
        assert_eq!(read(&broken), None);
        let tree = u64_be(&whole, footer + TREE * 16).unwrap() as usize;
        let mut broken = whole.clone();
        broken[tree + 8..tree + 12].fill(0x7F);
        assert_eq!(read(&broken), None);
        // A name outside the names
        let mut broken = whole;
        broken[tree + NODE_LEN..tree + NODE_LEN + 4].fill(0x7F);
        assert_eq!(read(&broken), Some(Vec::new()));
    }

    #[test]
    fn an_extracted_game_names_its_title_and_its_program() {
        let folder = std::env::temp_dir().join(format!("mango-wiiu-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("code")).unwrap();
        assert_eq!(folder_title(&folder), None);
        std::fs::write(folder.join("code").join("app.xml"), app_xml("000500001019E600", "0051")).unwrap();
        assert_eq!(folder_title(&folder), Some(Title { id: 0x0005_0000_1019_E600, version: 0x51 }));
        assert_eq!(folder_program(&folder), None);
        std::fs::write(folder.join("code").join("Zelda.rpx"), b"").unwrap();
        assert_eq!(folder_program(&folder), Some(folder.join("code").join("Zelda.rpx")));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_wii_u_titles_are_taken() {
        assert_eq!(title_id("0005000010101E00"), Some(0x0005_0000_1010_1E00));
        assert_eq!(title_id("0005000c10101e00"), Some(0x0005_000C_1010_1E00));
        // A system title, a Switch game, a GameCube disc
        for other in ["0005001010040200", "0100F2C0115B6000", "GZ2P01"] {
            assert_eq!(title_id(other), None, "{other}");
        }
    }
}
