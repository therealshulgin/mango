//! Display names, consoles, accent colours and stable ids of detected games.

use super::*;

pub(super) fn stable_id(dir: &Path) -> String {
    let text = dir.to_string_lossy();
    let lowered = if cfg!(windows) { text.to_lowercase().replace('\\', "/") } else { text.into_owned() };
    let norm = lowered.trim_end_matches('/');
    // Simple deterministic FNV-1a 64-bit hex ID so rescans preserve playtime & artwork
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in norm.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("game-{:016x}", hash)
}

/// Nintendo 64 projects that Mango may find on disk without knowing their repository.
pub(super) fn looks_like_n64(key: &str) -> bool {
    const N64_PROJECTS: &[&str] = &[
        "zelda64", "shipwright", "harkinian", "2ship", "sm64", "ghostship", "starship",
        "spaghettikart", "banjo", "conker", "goldeneye", "perfect dark", "diddy kong racing",
        "dinosaur planet", "goemon", "n64recomp", "majora",
    ];
    // Words before a 64 that make it an architecture or a word size: "win64", "x64", "amd64"
    const NOT_A_CONSOLE: &[&str] = &["x", "win", "amd", "arm", "aarch", "ia", "ppc", "mips"];
    let text = key.replace("x86_64", " ").replace("x86-64", " ");
    let b = text.as_bytes();
    // A 64 on its own or right after a name: "Mario Kart 64", "N64", "Zelda64Recompiled",
    // "DK64". Not in a number ("1.64", "640"), nor an architecture: "-windows-x86_64",
    // "win64", "64-bit"
    let n64_number = (0..b.len().saturating_sub(1))
        .filter(|&i| &b[i..i + 2] == b"64")
        .any(|i| {
            let in_number = (i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.'))
                || b.get(i + 2).is_some_and(u8::is_ascii_digit);
            let letters = b[..i].iter().rev().take_while(|c| c.is_ascii_alphabetic()).count();
            let word = &text[i - letters..i];
            let word_size = text[i + 2..]
                .trim_start_matches(['-', '_', ' '])
                .starts_with("bit");
            !in_number && !word_size && !NOT_A_CONSOLE.contains(&word) && !word.ends_with("win")
        });
    N64_PROJECTS.iter().any(|p| key.contains(p)) || n64_number
}

pub(super) fn infer_accent_and_platform(repo: Option<&str>, name: &str) -> (String, String) {
    known_accent_and_platform(repo, name).unwrap_or_else(|| ("#FF6B4A".into(), "Switch 2".into()))
}

/// Accent and console of a game known only by these names (the one typed for it, its folder's,
/// its program's): those of the first name that tells them, Switch 2 when none does.
pub fn infer_accent_and_platform_from_names(
    repo: Option<&str>,
    names: &[&str],
) -> (String, String) {
    names
        .iter()
        .filter(|n| !n.trim().is_empty())
        .find_map(|n| known_accent_and_platform(repo, n))
        .or_else(|| known_accent_and_platform(repo, ""))
        .unwrap_or_else(|| ("#FF6B4A".into(), "Switch 2".into()))
}

/// The words of a name, as its author wrote them: apart where there is neither a letter nor a digit, an
/// accented letter being one ("Arènes"), and where a capital starts a word ("SuperMarioBrosNESRecomp":
/// super, mario, bros, nes, recomp).
fn words_of(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    for part in name.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<char> = part.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let (before, here) = (chars[i - 1], chars[i]);
            let small_next = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
            // "BrosNES": a capital after a small letter; "NESRecomp": the last capital of a run, small ones after
            if here.is_uppercase() && (before.is_lowercase() || (before.is_uppercase() && small_next)) {
                words.push(chars[start..i].iter().collect::<String>().to_lowercase());
                start = i;
            }
        }
        if start < chars.len() {
            words.push(chars[start..].iter().collect::<String>().to_lowercase());
        }
    }
    words
}

/// The console the words of a name say, an SNES's or an NES's: "Super NES" and "Super Famicom" are the
/// SNES, "NES" and "Famicom" alone the NES.
fn nintendo_said(words: &[String]) -> Option<&'static str> {
    let is = |word: &String, said: &str| word == said;
    let snes = words.windows(2).any(|pair| is(&pair[0], "super") && (is(&pair[1], "nes") || is(&pair[1], "famicom")))
        || words.iter().any(|word| word.starts_with("snes") || ["supernes", "superfamicom"].iter().any(|said| is(word, said)));
    if snes {
        return Some("SNES");
    }
    let nes = words.iter().any(|word| ["nes", "famicom"].iter().any(|said| is(word, said)) || word.starts_with("nesrecomp") || word.starts_with("fdsrecomp"));
    nes.then_some("NES")
}

/// What a project's repository or name tells of its accent and console, if anything.
pub(super) fn known_accent_and_platform(repo: Option<&str>, name: &str) -> Option<(String, String)> {
    told_accent_and_platform(repo, name).or_else(|| guessed_from_its_series(repo, name))
}

/// The accent and console that the catalog gives, or that a name says itself ("GameCube", "N64").
pub(super) fn told_accent_and_platform(repo: Option<&str>, name: &str) -> Option<(String, String)> {
    // A project of the catalog knows its own console, found by its repository or, for a folder
    // found without one, by its game's name
    let item = repo
        .and_then(crate::catalog::find_by_repo)
        .or_else(|| crate::catalog::find_by_name(name));
    if let Some(item) = item {
        return Some((item.accent_color, item.platform));
    }
    // An account's name says nothing of the console ("someone64/odyssey-fork")
    let project = repo.map(|r| r.rsplit('/').next().unwrap_or(r)).unwrap_or("");
    let n64_key = format!("{} {}", project, name).to_lowercase();
    let words = words_of(&format!("{project} {name}"));
    // In words of their own first, then run together, as a repository may name them
    let said = nintendo_said(&words).or_else(|| {
        if n64_key.contains("snes") || n64_key.contains("superfamicom") || n64_key.contains("super famicom") {
            Some("SNES")
        } else {
            // Within a word: "supermariobrosnesrecomp", never across two ("DragonQuestHeroinesRecomp")
            words.iter().any(|word| ["nesrecomp", "fdsrecomp", "famicom"].iter().any(|said| word.contains(said))).then_some("NES")
        }
    });
    let found: (String, String) = if said == Some("SNES") {
        ("#7C3AED".into(), "SNES".into())
    } else if said == Some("NES") {
        ("#D7202F".into(), "NES".into())
    } else if n64_key.contains("gamecube") {
        ("#5650A8".into(), "GameCube".into())
    } else if ["wii u", "wiiu", "wii-u"].iter().any(|word| n64_key.contains(word)) {
        ("#007BA3".into(), "Wii U".into())
    } else if words.iter().any(|word| word == "wii") {
        ("#00A9E0".into(), "Wii".into())
    } else if looks_like_n64(&n64_key) {
        ("#E4000F".into(), "N64".into())
    } else {
        return None;
    };
    Some(found)
}

/// The accent of a series, and the console its recomps are most often for: a guess, for a game nothing else tells of.
fn guessed_from_its_series(repo: Option<&str>, name: &str) -> Option<(String, String)> {
    let key = format!("{} {}", repo.unwrap_or(""), name).to_lowercase();
    let found: (String, String) = if key.contains("totk") || key.contains("tears of the kingdom") {
        ("#22C58B".into(), "Switch".into())
    } else if key.contains("dkb") || key.contains("bananza") {
        ("#F59E0B".into(), "Switch 2".into())
    } else if key.contains("longshot")
        || key.contains("heylisten")
        || key.contains("hookshot")
        || key.contains("ocarina")
    {
        ("#38BDF8".into(), "Switch 2".into())
    } else if key.contains("mkw") || key.contains("mario kart world") {
        ("#EF4444".into(), "Switch 2".into())
    } else if key.contains("odyssey") {
        ("#E11D48".into(), "Switch".into())
    } else if key.contains("lasrecomp") || key.contains("link") {
        ("#14B8A6".into(), "Switch".into())
    } else if key.contains("wonder") || key.contains("wondershot") {
        ("#FB7185".into(), "Switch 2".into())
    } else if key.contains("xenoblade") || key.contains("xc2") || key.contains("xc1") || key.contains("xcx") {
        ("#06B6D4".into(), "Switch 2".into())
    } else if key.contains("pok") || key.contains("recompia") || key.contains("lza") {
        ("#10B981".into(), "Switch 2".into())
    } else if key.contains("fire emblem") || key.contains("fefw") || key.contains("emblemweave") {
        ("#818CF8".into(), "Switch 2".into())
    } else if key.contains("kirby") {
        ("#F472B6".into(), "Switch 2".into())
    } else if key.contains("star fox") || key.contains("spaceanimals") {
        ("#60A5FA".into(), "Switch 2".into())
    } else if key.contains("tennis") || key.contains("mtf-recomp") {
        ("#84CC16".into(), "Switch 2".into())
    } else if key.contains("hyrule warriors") || key.contains("hwaoi") {
        ("#FBBF24".into(), "Switch 2".into())
    } else if key.contains("yoshi") || key.contains("yatmb") {
        ("#4ADE80".into(), "Switch 2".into())
    } else if key.contains("metroid") || key.contains("mp4") || key.contains("salsburysteaks") {
        ("#A855F7".into(), "Switch 2".into())
    } else if key.contains("splatoon") || key.contains("spr-recomp") {
        ("#FACC15".into(), "Switch 2".into())
    } else {
        return None;
    };
    Some(found)
}

/// True when `raw` is the name of the catalog's project `item` and not of its game.
fn names_the_project(raw: &str, item: &crate::models::CatalogItem) -> bool {
    let key = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let own = key(raw);
    let repo_name = item.repo.rsplit('/').next().unwrap_or("");
    own.chars().count() >= 4
        && own != key(&item.name)
        && [item.project_name.as_str(), repo_name]
            .iter()
            .any(|name| key(name).starts_with(&own))
}

pub(super) fn clean_display_name(raw: &str, folder_name: &str, repo: Option<&str>) -> String {
    let probe = format!("{} {} {}", raw, folder_name, repo.unwrap_or("")).to_lowercase();

    if probe.contains("totk-pc-recomp") || probe.contains("totk recomp") {
        return "The Legend of Zelda: Tears of the Kingdom".into();
    }
    if probe.contains("dkb-pc-recomp") || probe.contains("dkb recomp") {
        return "Donkey Kong Bananza".into();
    }
    if probe.contains("heylisten")
        || probe.contains("longshot")
        || probe.contains("hookshot")
    {
        return "The Legend of Zelda: Ocarina of Time".into();
    }
    if probe.contains("mkw-recomp") || probe.contains("mario kart world recompiled") {
        return "Mario Kart World".into();
    }
    if probe.contains("super-odyssey-pc-recomp") || probe.contains("super odyssey") {
        return "Super Mario Odyssey".into();
    }
    if probe.contains("lasrecomp") {
        return "The Legend of Zelda: Link's Awakening".into();
    }
    if probe.contains("wondershot") || probe.contains("superwonders") {
        return "Super Mario Bros. Wonder".into();
    }
    if probe.contains("recompia") {
        return "Pokémon Pokopia".into();
    }
    if probe.contains("spaceanimals") {
        return "Star Fox".into();
    }
    if probe.contains("mtf-recomp") {
        return "Mario Tennis Fever".into();
    }
    if probe.contains("fefw-recomp") || probe.contains("emblemweave") || probe.contains("obeliskchamber") {
        return "Fire Emblem: Fortune's Weave".into();
    }
    if probe.contains("hwaoi-recomp") || probe.contains("hwaoi") {
        return "Hyrule Warriors: Age of Imprisonment".into();
    }
    if probe.contains("yatmb") {
        return "Yoshi and the Mysterious Book".into();
    }
    if probe.contains("xc2-ns2-recomp") {
        return "Xenoblade Chronicles 2".into();
    }
    if probe.contains("xc1de") {
        return "Xenoblade Chronicles: Definitive Edition".into();
    }
    if probe.contains("xcx-recomp") {
        return "Xenoblade Chronicles X: Definitive Edition".into();
    }
    if probe.contains("lza-recomp") {
        return "Pokémon Legends: Z-A".into();
    }
    if probe.contains("kirby-air-riders") {
        return "Kirby Air Riders".into();
    }
    if probe.contains("spr-recomp") {
        return "Splatoon Raiders".into();
    }
    if probe.contains("salsburysteaks") || probe.contains("mp4-recomp") {
        return "Metroid Prime 4: Beyond".into();
    }

    // A project of the catalog that gives its own name, not its game's: "Savage Wind" is Breath
    // of the Wild
    if let Some(item) = repo.and_then(crate::catalog::find_by_repo) {
        if names_the_project(raw, &item) {
            return item.name;
        }
    }

    let base = if raw.trim().is_empty() {
        folder_name.trim()
    } else {
        raw.trim()
    };

    // Strip noisy suffixes like " Recompiled" or " PC Recomp" when a clean game title precedes them
    for suffix in [" PC Recomp", " Recompiled", " Recomp"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            // "Turok: Recompiled" was shown as "Turok:". Its whole title is in the catalog, if it is
            // a project of it
            if let Some(short) = stripped.trim().strip_suffix(':') {
                let known = repo.and_then(crate::catalog::find_by_repo);
                return known.map_or_else(|| short.trim().to_string(), |item| item.name);
            }
            if stripped.len() >= 4 {
                return stripped.trim().to_string();
            }
        }
    }

    base.to_string()
}
