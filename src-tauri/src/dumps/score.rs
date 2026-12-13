//! How well a file found in the dump folders fits a row of the wizard.

use super::*;

const UPDATE_WORDS: &[&str] = &["update", "updates", "upd", "patch", "maj"];
const DLC_WORDS: &[&str] = &["dlc", "addon", "aoc"];

pub(super) struct Scored {
    pub(super) score: i32,
    pub(super) reason: &'static str,
    pub(super) confident: bool,
}

/// How well a found file fits a row, or `None` when it doesn't. No file is read whole for its
/// CRC past `deadline`.
pub(super) fn score(
    need: &Need,
    f: &Found,
    facts: &Facts,
    names: &GameNames,
    families: &Families,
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

    // A Wii U game goes to a project that takes one, and no other console's game does
    let takes_wiiu = !families.wiiu.is_empty() || need.extensions.iter().any(|e| e == "wua");
    let is_wiiu = f.wiiu || !facts.wiiu.is_empty();
    if (f.folder && takes_wiiu != f.wiiu) || (is_wiiu && !takes_wiiu) {
        return None;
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
        let code = facts.n64.as_ref().map(|(c, _)| c.as_str()).or(facts.disc.as_ref().map(|d| d.id.as_str()));
        let hit = need.other_ids.iter().any(|id| {
            code.is_some_and(|c| c == id)
                // A disc's code starts with its game's: GALE is any GALE01
                || facts.disc.as_ref().is_some_and(|d| d.id.starts_with(id.as_str()))
                || f.words.iter().any(|w| w.eq_ignore_ascii_case(id))
        });
        if hit {
            score += 100;
            reason = Some("id");
        } else if code.is_some() {
            return None;
        }
    }

    // One disc of a game in several is never taken for another
    if let (Some(wanted), Some(disc)) = (need.disc_number, &facts.disc) {
        if disc.number != wanted {
            return None;
        }
    }

    // Wii U titles: the game they belong to, and whether it is the game itself or its update. An
    // add-on is asked for by a folder inside it, which the player picks
    if is_wiiu {
        let wanted = match need.role.as_str() {
            "update" => wiiu::TitleKind::Update,
            "dlc" => return None,
            _ => wiiu::TitleKind::Game,
        };
        let fits = |title: &wiiu::Title| {
            title.kind() == Some(wanted)
                && (families.wiiu.is_empty() || families.wiiu.contains(&wiiu::game_of(title.id)))
        };
        if !facts.wiiu.iter().any(fits) {
            return None;
        }
        if !families.wiiu.is_empty() {
            score += 100;
            reason = Some("id");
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
        && !is_wiiu
        && (named(Kind::Update) || (facts.title_ids.is_empty() && named(Kind::Dlc)));
    // A title that holds code is never DLC, whatever its ID ends with
    let title_kind = |id: u64| match kind(id) {
        Kind::Dlc if facts.program_ids.contains(&id) => Kind::Base,
        k => k,
    };
    if !facts.title_ids.is_empty() {
        if !families.switch.is_empty() {
            if !facts.title_ids.iter().any(|id| families.switch.contains(&family(*id))) {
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
