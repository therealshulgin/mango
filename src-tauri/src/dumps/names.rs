//! What a game is called in file names: its words, its subtitle and its initials.

use super::*;

pub(super) const STOPWORDS: &[&str] = &[
    "the", "of", "a", "an", "and", "de", "la", "le", "les", "du", "des", "et", "en", "edition",
    "nintendo", "switch",
];
pub(super) fn fold(c: char) -> char {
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
pub(super) fn words(text: &str) -> Vec<String> {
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

pub(super) fn strip_brackets(name: &str) -> String {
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
pub(super) struct GameNames {
    /// The significant words of the name and of its subtitle.
    variants: Vec<Vec<String>>,
    /// The same, run together, small words kept ("tearsofthekingdom").
    compacts: Vec<String>,
    acronyms: Vec<String>,
}

impl GameNames {
    pub(super) fn new(name: &str) -> Self {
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
    pub(super) fn matches(&self, found: &Found) -> (f32, bool) {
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
