//! The original boxes of N64, SNES, NES, GameCube and Wii U games, from libretro's thumbnails: the names
//! it has, listed in `n64-boxes.txt` and the others by `node tools/catalog.mjs boxes`, and the one
//! an emulated game gets.
//! Dumps are not always named as No-Intro names them: "Quake 64 (Europe)" is "Quake (Europe)"
//! there, "Rakuga Kids" is "Rakugakids", and the 64DD's disks have a list of their own.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

/// libretro's collections: the word that marks their boxes in the lists, the console they are for and
/// their repository.
const COLLECTIONS: [(&str, &str, &str); 7] = [
    ("N64", "N64", "Nintendo_-_Nintendo_64"),
    ("64DD", "N64", "Nintendo_-_Nintendo_64DD"),
    ("SNES", "SNES", "Nintendo_-_Super_Nintendo_Entertainment_System"),
    ("NES", "NES", "Nintendo_-_Nintendo_Entertainment_System"),
    ("GC", "GameCube", "Nintendo_-_GameCube"),
    ("Wii", "Wii", "Nintendo_-_Wii"),
    ("WiiU", "Wii U", "Nintendo_-_Wii_U"),
];
/// The GameCube and Wii lists also give the codes of each game's discs, after a second tab, and
/// the games that have no box, whose collection is left empty.
const GAMECUBE: &str = include_str!("gamecube-boxes.txt");
const WII: &str = include_str!("wii-boxes.txt");
/// One box a line: its collection, a tab, its name.
const LISTED: [&str; 6] = [
    include_str!("n64-boxes.txt"),
    include_str!("snes-boxes.txt"),
    include_str!("nes-boxes.txt"),
    GAMECUBE,
    WII,
    include_str!("wiiu-boxes.txt"),
];

/// libretro's file name for a No-Intro name: `&*/:\`<>?\|"` become `_`, then URL-encoded.
pub(super) fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c })
        .collect::<String>()
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn url(name: &str, kind: &str) -> String {
    let repo = COLLECTIONS.iter().find(|(k, ..)| *k == kind).map_or(COLLECTIONS[0].2, |(.., repo)| *repo);
    let name = file_name(name);
    format!("https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{name}.png")
}

/// A box libretro has: its name, its collection ("N64", "64DD", "SNES"...), and the words of its title.
struct Boxed {
    name: &'static str,
    kind: &'static str,
    words: Vec<String>,
}

/// The boxes libretro has for a console, read from the lists once: a collection of two thousand games
/// asks for them two thousand times.
fn listed(platform: &str) -> &'static [Boxed] {
    static BY_CONSOLE: OnceLock<HashMap<&'static str, Vec<Boxed>>> = OnceLock::new();
    let all = BY_CONSOLE.get_or_init(|| {
        let mut all: HashMap<&'static str, Vec<Boxed>> = HashMap::new();
        for line in LISTED.iter().flat_map(|list| list.lines()) {
            let mut fields = line.split('\t');
            let (Some(kind), Some(name)) = (fields.next(), fields.next()) else {
                continue;
            };
            if let Some((_, console, _)) = COLLECTIONS.iter().find(|(k, ..)| *k == kind) {
                let name = name.trim_end();
                all.entry(*console).or_default().push(Boxed { name, kind, words: words(title_of(name)) });
            }
        }
        all
    });
    all.get(platform).map_or(&[], Vec::as_slice)
}

/// The name Redump gives a GameCube game, from its disc's code: "GZ2P01" is "Legend of Zelda, The -
/// Twilight Princess (Europe) (En,Fr,De,Es,It)". The maker's two letters say nothing more.
pub fn gamecube_name(code: &str) -> Option<&'static str> {
    let code = code.get(..4)?;
    GAMECUBE.lines().find_map(|line| {
        let mut fields = line.split('\t').skip(1);
        let (name, codes) = (fields.next()?, fields.next()?);
        codes.split_whitespace().any(|c| c == code).then_some(name)
    })
}

/// The name Redump gives a Wii game, from its disc's code: "RMGE01" -> "Super Mario Galaxy (USA)".
pub fn wii_name(code: &str) -> Option<&'static str> {
    let code = code.get(..4)?;
    WII.lines().find_map(|line| {
        let mut fields = line.split('\t').skip(1);
        let (name, codes) = (fields.next()?, fields.next()?);
        codes.split_whitespace().any(|c| c == code).then_some(name)
    })
}

/// What a dump is called, for its box: the name Redump gives a disc it knows, else the file's.
pub(super) fn name_of(rom: &crate::models::RomRef, platform: &str) -> String {
    let known = match platform {
        "GameCube" => gamecube_name(&rom.game_code),
        "Wii" => wii_name(&rom.game_code),
        _ => None,
    };
    let path = Path::new(&rom.path);
    let file = || {
        // An extracted Wii U game is called as its folder, not as its program
        let name = crate::dumps::wiiu::game_folder(path).map_or_else(|| path.file_stem(), Path::file_name);
        name.map(|s| s.to_string_lossy().into_owned())
    };
    known.map(str::to_string).or_else(file).unwrap_or_default()
}

/// A name's title, before its first tag: "Quake (Europe)" is "Quake".
fn title_of(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name).trim()
}

/// The region a name's tags tell, as No-Intro writes it: "(JP)" is Japan.
fn region_of(name: &str) -> Option<&'static str> {
    const REGIONS: [(&str, &str); 12] = [
        ("usa", "USA"),
        ("us", "USA"),
        ("europe", "Europe"),
        ("eu", "Europe"),
        ("japan", "Japan"),
        ("jp", "Japan"),
        ("france", "France"),
        ("germany", "Germany"),
        ("spain", "Spain"),
        ("italy", "Italy"),
        ("australia", "Australia"),
        ("world", "World"),
    ];
    name.split('(')
        .skip(1)
        .filter_map(|tag| tag.split(')').next())
        .flat_map(|tag| tag.split(','))
        .find_map(|part| {
            let part = part.trim().to_lowercase();
            REGIONS.iter().find(|(written, _)| *written == part).map(|(_, region)| *region)
        })
}

/// A beta, a prototype, a demo: the box of the game itself comes first.
fn unfinished(name: &str) -> bool {
    ["(Beta", "(Proto", "(Demo", "(Sample", "(Kiosk"].iter().any(|tag| name.contains(tag))
}

fn plain(c: char) -> char {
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

/// The words that tell titles apart: lowercase, without accents, apostrophes nor dots ("Bug's"
/// is "bugs"), and without those names add or leave out: "The", "A", "and" for "&", and "64".
fn words(title: &str) -> Vec<String> {
    let lower: String = title.to_lowercase().chars().map(plain).collect();
    lower
        .replace(['\'', '\u{2019}', '`', '.'], "")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !["the", "a", "an", "and", "64"].contains(w))
        .map(str::to_string)
        .collect()
}

/// A title's letters together, the long Japanese vowels made short: "Rakuga Kids" is
/// "Rakugakids", "Kaihou ... Daishuugou" is "Kaiho ... dai Shugo".
fn letters(words: &[String]) -> String {
    words.concat().replace("ou", "o").replace("uu", "u")
}

/// `rom` with each run of words whose initials spell a word of `boxed` it lacks made that word:
/// "World League Soccer" is "WLS".
fn with_acronyms(rom: &[String], boxed: &[String]) -> Vec<String> {
    let mut out = rom.to_vec();
    let acronyms = boxed.iter().filter(|w| {
        !rom.contains(w) && (2..=6).contains(&w.len()) && w.chars().all(|c| c.is_ascii_alphabetic())
    });
    for short in acronyms {
        let n = short.len();
        if out.len() < n {
            continue;
        }
        let spells = |run: &[String]| run.iter().filter_map(|w| w.chars().next()).eq(short.chars());
        if let Some(at) = (0..=out.len() - n).find(|&i| spells(&out[i..i + n])) {
            out.splice(at..at + n, [short.clone()]);
        }
    }
    out
}

/// How a box fits a ROM: the same title (0), or one holding the other whole (1) with this many
/// words more or less.
fn fit(rom: &[String], boxed: &[String]) -> Option<(u8, usize)> {
    let rom = with_acronyms(rom, boxed);
    let within = |a: &[String], b: &[String]| a.iter().all(|w| b.contains(w));
    if rom.is_empty() || boxed.is_empty() {
        return None;
    }
    if (rom.len() == boxed.len() && within(&rom, boxed)) || letters(&rom) == letters(boxed) {
        return Some((0, 0));
    }
    // The box's title says more: "John Romero's Daikatana", "RR64 - Ridge Racer 64". A word the file's
    // name says twice is in it once ("1942 1942 (USA)")
    if rom.iter().any(|w| w.len() >= 4) && within(&rom, boxed) {
        return Some((1, boxed.len().abs_diff(rom.len())));
    }
    // Or one word less ("Roadsters" for "Roadsters Trophy"), never a subtitle less: that is
    // another game, as "Kyojin no Doshin" is not its "Kaiho Sensen"
    if rom.len() == boxed.len() + 1 && within(boxed, &rom) {
        return Some((1, 1));
    }
    None
}

/// URLs to try for an emulated game's box, best first: its dump's own name (`name_of`), the boxes of
/// the same title, the catalog's box for the same cartridge (`by_cartridge`), then one whose title
/// holds the dump's. Among boxes alike, the dump's region before the USA, Europe and Japan, and the
/// game's own box before a beta's or a demo's.
pub(super) fn box_urls(stem: &str, platform: &str, by_cartridge: Option<String>) -> Vec<String> {
    if stem.is_empty() {
        return Vec::new();
    }
    let own = listed(platform).iter().find(|boxed| boxed.name == stem);
    // The list may be older than libretro's: the dump's own name is asked for anyway
    let first = COLLECTIONS.iter().find(|(_, console, _)| *console == platform).map_or("N64", |(kind, ..)| *kind);
    let kind = own.map_or(first, |boxed| boxed.kind);
    let mut urls = vec![url(stem, kind)];

    let rom = words(title_of(stem));
    let region = region_of(stem);
    let rank = |name: &str| match region_of(name) {
        r if r.is_some() && r == region => 0,
        Some("USA") => 1,
        Some("Europe") => 2,
        Some("Japan") => 3,
        _ => 4,
    };
    let mut fitting: Vec<_> = listed(platform)
        .iter()
        .filter(|boxed| boxed.name != stem)
        .filter_map(|boxed| {
            let (how, apart) = fit(&rom, &boxed.words)?;
            let unfinished = unfinished(boxed.name) && !unfinished(stem);
            Some(((how, rank(boxed.name), apart, unfinished, boxed.name.len()), url(boxed.name, boxed.kind)))
        })
        .collect();
    fitting.sort();
    let same = fitting.iter().filter(|((how, ..), _)| *how == 0).take(2);
    urls.extend(same.map(|(_, url)| url.clone()));
    urls.extend(by_cartridge);
    let near = fitting.iter().find(|((how, ..), _)| *how == 1);
    urls.extend(near.map(|(_, url)| url.clone()));
    let mut seen = std::collections::HashSet::new();
    urls.retain(|url| seen.insert(url.clone()));
    urls
}

/// URLs for a ROM no box fits by its name: the game its header names, then the one its file name
/// starts with ("Legend of Zelda, The - Godess of Wisdom"). A hack keeps the title of the game
/// it changes, and shows that game's box rather than none.
pub(super) fn fallback_box_urls(rom_path: &str, platform: &str, header_title: Option<&str>) -> Vec<String> {
    let Some(stem) = Path::new(rom_path).file_stem().map(|s| s.to_string_lossy().into_owned()) else {
        return Vec::new();
    };
    let region = region_of(&stem);
    // Every region a name holds counts: "(Japan, USA)" is a USA box too
    let rank = |name: &str| {
        regions_of(name)
            .into_iter()
            .map(|r| match r {
                r if Some(r) == region => 0,
                "USA" => 1,
                "Europe" => 2,
                "Japan" => 3,
                _ => 4,
            })
            .min()
            .unwrap_or(4)
    };
    // A re-release's box after the game's own: libretro often has none for it
    let reissue = |name: &str| ["Virtual Console", "Classic Mini", "Switch Online", "Collection"].iter().any(|t| name.contains(t));
    let named = title_of(&stem);
    let series = named.split(" - ").next().filter(|first| first.len() < named.len());
    let mut urls = Vec::new();
    for title in header_title.into_iter().chain(series) {
        let rom = words(title);
        // A title this short says too little to lend a box
        if rom.iter().map(String::len).sum::<usize>() < 6 {
            continue;
        }
        let mut fitting: Vec<_> = listed(platform)
            .iter()
            .filter_map(|boxed| {
                let (how, apart) = fit(&rom, &boxed.words)?;
                let (name, kind) = (boxed.name, boxed.kind);
                Some(((how, rank(name), unfinished(name) || reissue(name), apart, name.len()), url(name, kind)))
            })
            .collect();
        fitting.sort();
        // A few, should the first be missing from libretro
        urls.extend(fitting.into_iter().take(3).map(|(_, url)| url));
    }
    let mut seen = std::collections::HashSet::new();
    urls.retain(|url| seen.insert(url.clone()));
    urls
}

/// Every region a name's tags tell, as `region_of` reads the first.
fn regions_of(name: &str) -> Vec<&'static str> {
    name.split('(')
        .skip(1)
        .filter_map(|tag| tag.split(')').next())
        .flat_map(|tag| tag.split(','))
        .filter_map(|part| region_of(&format!("({})", part.trim())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RN-11: a word said twice in a file's name never makes the fit go below zero.
    #[test]
    fn a_word_said_twice_fits_all_the_same() {
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(fit(&words(&["abadox", "abadox"]), &words(&["abadox"])), Some((1, 1)));
        assert!(!box_urls("Abadox Abadox (USA)", "NES", None).is_empty());
    }

    const N64_BOXES: &str =
        "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_64/master/Named_Boxarts/";
    const DISK_BOXES: &str =
        "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_64DD/master/Named_Boxarts/";
    const SNES_BOXES: &str = "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Super_Nintendo_Entertainment_System/master/Named_Boxarts/";

    /// The URLs for a ROM at this path.
    fn box_urls(path: &str, platform: &str, by_cartridge: Option<String>) -> Vec<String> {
        let rom = crate::models::RomRef { path: path.into(), ..Default::default() };
        super::box_urls(&name_of(&rom, platform), platform, by_cartridge)
    }
    use crate::system::test_kit::native;

    #[test]
    fn a_hack_without_its_own_box_takes_its_games() {
        let zelda = fallback_box_urls(&native(r"F:\SNES\Legend of Zelda, The - Godess of Wisdom (E).zip"), "SNES", Some("THE LEGEND OF ZELDA"));
        assert!(zelda.first().is_some_and(|u| u.contains("A%20Link%20to%20the%20Past") || u.contains("A Link to the Past")), "{zelda:?}");
        // Its header says another name: the start of its file name tells the game
        let parallel = fallback_box_urls(&native(r"F:\SNES\Legend of Zelda, The - Parallel Worlds.zip"), "SNES", Some("ZELDA PARALLEL REMODE"));
        assert!(parallel.first().is_some_and(|u| u.contains("Link")), "{parallel:?}");
        let crystals = fallback_box_urls(&native(r"F:\SNES\Final Fantasy III - The Eternal Crystals v10.8.3 by MetroidQuest (Hack).zip"), "SNES", Some("FINAL FANTASY 3"));
        assert!(crystals.first().is_some_and(|u| u.contains("Final%20Fantasy%20III") || u.contains("Final Fantasy III")), "{crystals:?}");
        let metroid = fallback_box_urls(&native(r"F:\SNES\Metroid Super Zero Mission.zip"), "SNES", Some("Super Metroid"));
        assert!(metroid.first().is_some_and(|u| u.contains("Super%20Metroid") || u.contains("Super Metroid")), "{metroid:?}");
        // The game's own box before a re-release's, and more than one to try
        assert!(!metroid[0].contains("Virtual") && metroid.len() > 1, "{metroid:?}");
        // A prototype of a game libretro has no box for keeps none
        assert!(fallback_box_urls(&native(r"F:\SNES\Spot Goes to Hollywood (USA) (Proto) (1995-08-05).zip"), "SNES", Some("SPOT GOES TO HOLLYWD")).is_empty());
        assert!(fallback_box_urls(&native(r"F:\SNES\Hyper Street Kart..zip"), "SNES", None).is_empty());
    }

    /// The name of the box `box_urls` tries right after the ROM's own name.
    fn first_found(rom: &str) -> Option<String> {
        let urls = box_urls(&native(&format!(r"F:\ROMS N64\{rom}.n64")), "N64", None);
        let next = urls.get(1)?;
        let encoded = next.rsplit('/').next()?.trim_end_matches(".png");
        listed("N64")
            .iter()
            .find(|boxed| file_name(boxed.name) == encoded)
            .map(|boxed| format!("{}{}", if boxed.kind == "64DD" { "64DD " } else { "" }, boxed.name))
    }

    #[test]
    fn a_rom_named_as_no_intro_does_is_asked_for_first() {
        let urls = box_urls(&native(r"F:\ROMS N64\Super Mario 64 (Europe) (En,Fr,De).n64"), "N64", None);
        assert_eq!(urls[0], format!("{N64_BOXES}Super%20Mario%2064%20%28Europe%29%20%28En%2CFr%2CDe%29.png"));
        // A 64DD disk's own name, in its list
        let urls = box_urls(&native(r"C:\SimCity 64 (Japan).n64"), "N64", None);
        assert_eq!(urls[0], format!("{DISK_BOXES}SimCity%2064%20%28Japan%29.png"));
    }

    #[test]
    fn dumps_named_their_own_way_find_their_box() {
        // Seen in a player's ROMs: none of these got its box from its own name
        for (rom, found) in [
            ("Quake 64 (Europe)", "Quake (Europe)"),
            ("Ridge Racer 64 (Europe)", "RR64 - Ridge Racer 64 (Europe)"),
            ("Rakuga Kids (Europe)", "Rakugakids (Europe)"),
            ("Daikatana (Europe) (En,Fr,De)", "John Romero's Daikatana (Europe) (En,Fr,De)"),
            ("Mission Impossible (France)", "Mission - Impossible (France)"),
            ("All-Star Baseball '99 (Europe)", "All-Star Baseball 99 (Europe)"),
            ("Roadsters Trophy (Europe) (En,Fr,De,Es,It,Nl)", "Roadsters (Europe) (En,Fr,De,Es,It,Nl)"),
            ("Michael Owen's World League Soccer 2000 (Europe)", "Michael Owen's WLS 2000 (Europe)"),
            ("Toy Story 2 (France)", "Toy Story 2 - Buzz l'Eclair a la Rescousse! (France)"),
            ("Air Boarder 64 (Europe)", "Airboarder 64 (Europe)"),
            ("40 Winks (Europe) (En,Es,It) (Proto)", "40 Winks (Europe) (En,Es,It) (Proto) (1999-10-07)"),
            ("Kyojin no Doshin (JP, Rev 1.1 With Save Fix Patch)", "64DD Kyojin no Doshin (Japan)"),
            ("Mario Artist - Paint Studio (English Translated, Rev 2.1)", "64DD Mario Artist - Paint Studio (Japan)"),
            (
                "Kyojin no Doshin - Kaiho Sensen Chibikkochikko dai Shugo! (JP)",
                "64DD Kyojin no Doshin - Kaihou Sensen Chibikko Chikko Daishuugou (Japan)",
            ),
        ] {
            assert_eq!(first_found(rom).as_deref(), Some(found), "{rom}");
        }
    }

    #[test]
    fn another_game_s_box_is_never_taken() {
        // A sequel is not its first game, a studio not its neighbour
        let urls = box_urls(&native(r"C:\Kyojin no Doshin - Kaiho Sensen Chibikkochikko dai Shugo! (JP).n64"), "N64", None);
        assert!(!urls.iter().any(|u| u.ends_with("/Kyojin%20no%20Doshin%20%28Japan%29.png")), "{urls:?}");
        let urls = box_urls(&native(r"C:\Mario Artist - Paint Studio (Japan).n64"), "N64", None);
        assert!(!urls.iter().any(|u| u.contains("Talent") || u.contains("Polygon")), "{urls:?}");
        // Nothing alike: the ROM's own name only
        assert_eq!(box_urls(&native(r"C:\Zzyzx Unknown Homebrew (Europe).n64"), "N64", None).len(), 1);
        // An SNES ROM, zipped: its own box first, from the SNES collection, then the USA one
        let urls = box_urls(&native(r"F:\SNES\Super Metroid (Europe) (En,Fr,De).zip"), "SNES", None);
        assert_eq!(urls[0], format!("{SNES_BOXES}Super%20Metroid%20%28Europe%29%20%28En%2CFr%2CDe%29.png"));
        assert!(urls[1].starts_with(SNES_BOXES) && urls[1].contains("Super%20Metroid"), "{urls:?}");
        // Never an N64 box for an SNES game
        assert!(box_urls(&native(r"F:\SNES\Super Mario 64 (Europe).zip"), "SNES", None).iter().all(|u| u.starts_with(SNES_BOXES)));
    }

    #[test]
    fn the_catalog_s_box_for_the_cartridge_comes_after_the_same_title() {
        let catalog = "https://example.org/catalog-box.png".to_string();
        let urls = box_urls(&native(r"C:\Daikatana (Europe) (En,Fr,De).n64"), "N64", Some(catalog.clone()));
        // No box of this very title: the catalog's, before the one holding the title
        assert_eq!(urls[1], catalog);
        assert!(urls[2].contains("John%20Romero"));
        let urls = box_urls(&native(r"C:\Quake 64 (Europe).n64"), "N64", Some(catalog.clone()));
        assert!(urls[1].ends_with("/Quake%20%28Europe%29.png"), "{urls:?}");
        assert!(urls.contains(&catalog));
    }

    #[test]
    fn libretro_replaces_the_characters_windows_forbids() {
        assert_eq!(file_name("Tom & Jerry: Fists?"), "Tom%20_%20Jerry_%20Fists_");
        assert_eq!(file_name("Bug's Life, A (Europe)"), "Bug%27s%20Life%2C%20A%20%28Europe%29");
    }
}
