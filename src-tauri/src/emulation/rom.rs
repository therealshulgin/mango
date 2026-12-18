//! What Mango reads from an N64 ROM: its identity, a readable title and its save files.

use crate::dumps::archives::GameFile;
use crate::dumps::n64_to_z64;
use sha2::{Digest, Sha256};
use std::path::Path;

/// Bytes read for the library: the header is enough for the identity and the title.
const HEADER_SIZE: usize = 0x40;
/// More than a cartridge holds: what says it is bigger is not read whole.
pub(crate) const MAX_ROM_SIZE: u64 = 128 * 1024 * 1024;

/// What the library keeps of an N64 ROM's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomHeader {
    /// Header name, trimmed: "SUPER MARIO 64".
    pub internal_name: String,
    /// Header checksums: the same dump keeps them when renamed, moved or byte-swapped.
    pub crc1: u32,
    pub crc2: u32,
    /// Media, two-letter cartridge ID and region: "NSMP".
    pub game_code: String,
}

impl RomHeader {
    /// Library id: stable for a given dump, and safe for file names (`is_safe_game_id`).
    pub fn game_id(&self) -> String {
        format!("n64-{:08x}{:08x}", self.crc1, self.crc2)
    }
}

/// Reads a header from the first bytes of a ROM file, in any byte order.
pub fn header_from(head: Vec<u8>) -> Option<RomHeader> {
    if head.len() < HEADER_SIZE {
        return None;
    }
    let head = n64_to_z64(head)?;
    let word = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let internal_name: String = head[0x20..0x34].iter().map(|&b| b as char).collect();
    let game_code = head[0x3B..0x3F]
        .iter()
        .map(|b| if b.is_ascii_alphanumeric() { b.to_ascii_uppercase() as char } else { '?' })
        .collect();
    Some(RomHeader {
        internal_name: internal_name.trim_end_matches(['\0', ' ']).trim().to_string(),
        crc1: word(0x10),
        crc2: word(0x14),
        game_code,
    })
}

/// The header of the ROM at `path`, alone or in an archive.
pub fn read_header(path: &Path) -> Option<RomHeader> {
    header_from(GameFile::at(path)?.start(HEADER_SIZE as u64)?)
}

/// SHA-256 of a whole ROM in .z64 order, uppercase hex: gopher64 names its saves after it.
pub fn sha256_z64(path: &Path) -> Option<String> {
    let rom = GameFile::at(path).filter(|rom| rom.size <= MAX_ROM_SIZE)?;
    let data = n64_to_z64(rom.start(rom.size)?)?;
    Some(super::engine::hex_upper(&Sha256::digest(&data)))
}

/// A readable title from a No-Intro file name:
/// "Legend of Zelda, The - Ocarina of Time (Europe) (En,Fr,De) (Rev A).n64"
/// gives "The Legend of Zelda: Ocarina of Time".
pub fn display_name(file_name: &str) -> String {
    let stem = match file_name.rsplit_once('.') {
        Some((stem, ext)) if !ext.is_empty() && ext.len() <= 4 && !ext.contains(' ') => stem,
        _ => file_name,
    };
    // Tags such as "(Europe)", "(Rev A)" or "[!]" come after the title
    let mut title = stem.trim();
    loop {
        let open = match title.chars().last() {
            Some(')') => '(',
            Some(']') => '[',
            _ => break,
        };
        match title.rfind(open) {
            Some(at) if at > 0 => title = title[..at].trim_end(),
            _ => break,
        }
    }
    // "Main title, The - Subtitle": the article goes back in front
    let (main, sub) = match title.split_once(" - ") {
        Some((main, sub)) => (main.trim(), Some(sub.trim())),
        None => (title, None),
    };
    const ARTICLES: [&str; 14] =
        ["The", "A", "An", "Le", "La", "Les", "Die", "Der", "Das", "El", "Los", "Las", "Il", "Gli"];
    let main = ARTICLES
        .iter()
        .find_map(|article| {
            main.strip_suffix(&format!(", {article}"))
                .map(|rest| format!("{article} {rest}"))
        })
        .unwrap_or_else(|| main.to_string());
    match sub {
        Some(sub) if !sub.is_empty() => format!("{main}: {sub}"),
        _ => main,
    }
}

/// A readable title from a Switch / Switch 2 dump file or folder name:
/// `"Super Mario Bros Wonder [v0] NSP -CLC.nsp"` -> `"Super Mario Bros Wonder"`.
pub fn switch_display_name(file_name: &str) -> String {
    let stem = match file_name.rsplit_once('.') {
        Some((stem, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "nsp" | "nsz" | "xci" | "xcz" | "nup" | "nx"
            ) =>
        {
            stem
        }
        _ => file_name,
    };

    // Strip all `[...]` bracketed metadata groups (title IDs, versions, region/format tags)
    let mut without_brackets = String::with_capacity(stem.len());
    let mut depth = 0usize;
    for ch in stem.chars() {
        match ch {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '_' if depth == 0 => without_brackets.push(' '),
            _ if depth == 0 => without_brackets.push(ch),
            _ => {}
        }
    }

    let mut title = without_brackets
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    // Repeatedly peel trailing release junk: `(...)`, scene group `-CLC`, format words `NSP`/`XCI`,
    // standalone `Base`, version tags `v0`/`v1.0.0`, and leftover trailing separators.
    loop {
        let before = title.len();
        title = title.trim().to_string();

        // Trailing separator (` -`, ` –`, ` |`)
        for sep in [" -", " \u{2013}", " |"] {
            if let Some(rest) = title.strip_suffix(sep) {
                title = rest.trim_end().to_string();
            }
        }

        // Trailing parenthesized tag: `(USA)`, `(v3.2.0 & DLC)`, `(Base)`, `(NSP)`
        if title.ends_with(')') {
            if let Some(at) = title.rfind('(') {
                if at > 0 {
                    title = title[..at].trim_end().to_string();
                }
            }
        }

        // Trailing whitespace-preceded token
        if let Some((prefix, last)) = title.rsplit_once(' ') {
            let prefix = prefix.trim_end();
            if !prefix.is_empty() {
                let is_scene_group = last
                    .strip_prefix('-')
                    .is_some_and(|tag| {
                        (2..=12).contains(&tag.len())
                            && tag.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                    });
                let is_format_tag = matches!(
                    last.to_ascii_uppercase().as_str(),
                    "NSP" | "NSZ" | "XCI" | "XCZ" | "NUP" | "NX" | "BASE" | "NSW"
                );
                let is_version_tag = last
                    .strip_prefix(['v', 'V'])
                    .is_some_and(|v| {
                        !v.is_empty()
                            && v.bytes().next().is_some_and(|b| b.is_ascii_digit())
                            && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    });
                if is_scene_group || is_format_tag || is_version_tag {
                    title = prefix.to_string();
                }
            }
        }

        if title.len() == before {
            break;
        }
    }

    title.trim().to_string()
}

/// Save files gopher64 keeps for one ROM, among the names of its saves folder:
/// `<NAME>-<SHA-256>.<eep|sra|fla|mpk>`.
pub fn save_files<'a>(names: impl IntoIterator<Item = &'a str>, sha256: &str) -> Vec<&'a str> {
    let suffix = format!("-{}", sha256.to_ascii_uppercase());
    names
        .into_iter()
        .filter(|name| {
            let Some((stem, ext)) = name.rsplit_once('.') else {
                return false;
            };
            matches!(ext.to_ascii_lowercase().as_str(), "eep" | "sra" | "fla" | "mpk")
                && stem.to_ascii_uppercase().ends_with(&suffix)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first bytes of a ROM in .z64 order with the given header fields.
    fn head(name: &str, code: &str, crc1: u32, crc2: u32) -> Vec<u8> {
        let mut data = vec![0u8; HEADER_SIZE];
        data[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        data[0x10..0x14].copy_from_slice(&crc1.to_be_bytes());
        data[0x14..0x18].copy_from_slice(&crc2.to_be_bytes());
        let mut padded = name.as_bytes().to_vec();
        padded.resize(20, b' ');
        data[0x20..0x34].copy_from_slice(&padded);
        data[0x3B..0x3F].copy_from_slice(code.as_bytes());
        data
    }

    #[test]
    fn a_rom_header_reads_the_same_in_every_byte_order() {
        let z64 = head("SUPER MARIO 64", "NSMP", 0xA03C_F036, 0xBCC1_C5D2);
        let header = header_from(z64.clone()).unwrap();
        assert_eq!(header.internal_name, "SUPER MARIO 64");
        assert_eq!(header.game_code, "NSMP");
        assert_eq!(header.game_id(), "n64-a03cf036bcc1c5d2");

        let mut v64 = z64.clone();
        v64.chunks_exact_mut(2).for_each(|c| c.swap(0, 1));
        assert_eq!(header_from(v64), Some(header.clone()));
        let mut n64 = z64;
        n64.chunks_exact_mut(4).for_each(|c| c.reverse());
        assert_eq!(header_from(n64), Some(header));
    }

    #[test]
    fn a_rom_in_an_archive_is_the_same_game() {
        use crate::dumps::archives::tests::{sevenzipped, zipped};
        let dir = std::env::temp_dir().join(format!("mango-rom-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut rom = head("SUPER MARIO 64", "NSMP", 0xA03C_F036, 0xBCC1_C5D2);
        rom.resize(0x4000, 7);
        let mut little = rom.clone();
        little.chunks_exact_mut(4).for_each(|c| c.reverse());
        let (alone, zip, seven) = (dir.join("a.z64"), dir.join("b.zip"), dir.join("c.7z"));
        std::fs::write(&alone, &rom).unwrap();
        zipped(&zip, &[("Super Mario 64 (Europe).n64", &little)]);
        sevenzipped(&seven, &[("Notes.txt", b"hello"), ("Super Mario 64 (Europe).z64", &rom)], true);
        for path in [&zip, &seven] {
            assert_eq!(read_header(path), read_header(&alone), "{}", path.display());
            // Its saves are named after it
            assert_eq!(sha256_z64(path), sha256_z64(&alone), "{}", path.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_files_have_no_rom_header() {
        assert_eq!(header_from(b"PK\x03\x04 not a rom at all, not even close......".repeat(2)), None);
        assert_eq!(header_from(vec![0x80, 0x37, 0x12, 0x40]), None);
    }

    #[test]
    fn no_intro_names_read_like_titles() {
        let cases = [
            ("Legend of Zelda, The - Ocarina of Time (Europe) (En,Fr,De) (Rev A).n64", "The Legend of Zelda: Ocarina of Time"),
            ("Super Mario 64 (Europe) (En,Fr,De).n64", "Super Mario 64"),
            ("Bug's Life, A (Europe).n64", "A Bug's Life"),
            ("Star Wars - Rogue Squadron (Europe) (En,Fr,De).z64", "Star Wars: Rogue Squadron"),
            ("Mario Kart 64 (Europe) (Rev A).v64", "Mario Kart 64"),
            ("Clay Fighter 63 1-3 (Europe).n64", "Clay Fighter 63 1-3"),
            ("Beetle Adventure Racing! (Europe) (En,Fr,De).n64", "Beetle Adventure Racing!"),
            ("Dr. Mario 64 (USA).z64", "Dr. Mario 64"),
            ("GoldenEye 007 [!].z64", "GoldenEye 007"),
            ("Homebrew Demo.z64", "Homebrew Demo"),
            ("Chroniken von Narnia, Die - Der Konig von Narnia (Germany).iso", "Die Chroniken von Narnia: Der Konig von Narnia"),
            ("Schtroumpfs, Les (Europe).sfc", "Les Schtroumpfs"),
        ];
        for (file, title) in cases {
            assert_eq!(display_name(file), title, "{file}");
        }
    }

    #[test]
    fn switch_dump_names_strip_release_tags_cleanly() {
        let cases = [
            ("Super Mario Bros Wonder [v0] NSP -CLC.nsp", "Super Mario Bros Wonder"),
            ("Super Mario Bros. Wonder [010015100B514000][v0].nsp", "Super Mario Bros. Wonder"),
            ("Donkey Kong Bananza (v3.2.0 & DLC).nup", "Donkey Kong Bananza"),
            ("Mario Kart 8 Deluxe (v3.0.3) [NSP] -VENOM.nsp", "Mario Kart 8 Deluxe"),
            ("Metroid_Dread_[010093801237C000][v0].xci", "Metroid Dread"),
            ("Hollow Knight (USA) (En,Fr,De) [v1.4.3.2] XCI.xci", "Hollow Knight"),
            ("The Legend of Zelda Ocarina of Time [0400486024dec000][v131072].nup", "The Legend of Zelda Ocarina of Time"),
            ("Super Mario Bros. Wonder - Nintendo Switch 2 Edition", "Super Mario Bros. Wonder - Nintendo Switch 2 Edition"),
            ("Pokémon Legends: Z-A [0100F43008C44000][v0].nsp", "Pokémon Legends: Z-A"),
            ("F-Zero 99 [v0].nsp", "F-Zero 99"),
            ("Yoshi's Crafted World - Base [v0].xci", "Yoshi's Crafted World"),
            ("Pikmin 4 v1.0.2 NSZ -HR.nsz", "Pikmin 4"),
        ];
        for (file, title) in cases {
            assert_eq!(switch_display_name(file), title, "{file}");
        }
    }

    #[test]
    fn a_game_s_saves_are_found_by_its_rom_hash() {
        let sha = "C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572";
        let names = [
            "SUPER MARIO 64-C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572.eep",
            "SUPER MARIO 64-C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572.mpk",
            "SUPER MARIO 64-C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572.txt",
            "THE LEGEND OF ZELDA-74F9266FD7FA23CC700B5B46A21FBE99CDC6EA10438BC4B48EEB625763B8611C.sra",
        ];
        assert_eq!(save_files(names, &sha.to_lowercase()), names[..2].to_vec());
    }

    /// The European Super Mario 64 (`N64_TEST_ROM`): gopher64 named its save after this hash.
    /// Skipped without the variable.
    #[test]
    #[ignore]
    fn live_the_tested_rom_gives_the_hash_of_its_save() {
        let Ok(path) = std::env::var("N64_TEST_ROM") else {
            eprintln!("N64_TEST_ROM not set: skipped");
            return;
        };
        let path = std::path::PathBuf::from(path);
        let header = read_header(&path).unwrap();
        assert_eq!(header.internal_name, "SUPER MARIO 64");
        assert_eq!(header.game_code, "NSMP");
        assert_eq!(header.game_id(), "n64-a03cf036bcc1c5d2");
        assert_eq!(
            sha256_z64(&path).unwrap(),
            "C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572"
        );
    }
}
