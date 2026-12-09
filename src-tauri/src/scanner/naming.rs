//! Display names, consoles, accent colours and stable ids of detected games.

use super::*;

pub(super) fn stable_id(dir: &Path) -> String {
    let lowered = dir
        .to_string_lossy()
        .to_lowercase()
        .replace('\\', "/");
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
    // "Mario Kart 64", "Star Fox 64"... but not an architecture suffix like "-windows-x86_64"
    let words = key.replace("x86_64", " ").replace("x86-64", " ");
    N64_PROJECTS.iter().any(|p| key.contains(p))
        || words
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t == "64" || t == "n64")
}

pub(super) fn infer_accent_and_platform(repo: Option<&str>, name: &str) -> (String, String) {
    // A project of the built-in catalog knows its own console
    if let Some(item) = repo.and_then(crate::catalog::find_builtin_by_repo) {
        return (item.accent_color.clone(), item.platform.clone());
    }
    let key = format!("{} {}", repo.unwrap_or(""), name).to_lowercase();
    if looks_like_n64(&key) {
        ("#E4000F".into(), "N64".into())
    } else if key.contains("totk") || key.contains("tears of the kingdom") {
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
        ("#FF6B4A".into(), "Switch 2".into())
    }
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

    let base = if raw.trim().is_empty() {
        folder_name.trim()
    } else {
        raw.trim()
    };

    // Strip noisy suffixes like " Recompiled" or " PC Recomp" when a clean game title precedes them
    for suffix in [" PC Recomp", " Recompiled", " Recomp"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            if stripped.len() >= 4 {
                return stripped.trim().to_string();
            }
        }
    }

    base.to_string()
}
