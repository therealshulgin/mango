//! What each row of the prepare wizard takes, from the recomp's `recomplauncher.json`.

use super::*;

/// One row of the wizard, with what the manifest says about the file it takes.
#[derive(Debug, Default, Clone)]
pub(super) struct Need {
    pub(super) id: String,
    pub(super) role: String,
    /// For a keys row: the file it asks for (`prod.keys` or `title.keys`).
    pub(super) key_file: Option<&'static str>,
    pub(super) accepts_file: bool,
    pub(super) accepts_folder: bool,
    pub(super) extensions: Vec<String>,
    /// `check.ids` that are Switch or Switch 2 title IDs.
    pub(super) switch_ids: Vec<u64>,
    /// `check.ids` that are Wii U title IDs.
    pub(super) wiiu_ids: Vec<u64>,
    /// For one disc of a game in several: its number, 0 for the first.
    pub(super) disc_number: Option<u8>,
    /// Other `check.ids` (an N64 or GameCube game code...), uppercase.
    pub(super) other_ids: Vec<String>,
    pub(super) n64_id: Option<String>,
    /// Known good dumps: size (if given) and CRC32.
    pub(super) dumps: Vec<(Option<u64>, u32)>,
    /// The name the project gives the file (`name`), lowercase.
    pub(super) file_name: Option<String>,
    /// A file an extracted folder must hold (`check.file`, like `exefs/main`).
    pub(super) folder_file: Option<String>,
}

/// The manifest's inputs by ID (or its older top-level `game`), as written.
pub(super) fn manifest_inputs(install_dir: &Path) -> HashMap<String, Value> {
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

pub(super) fn build_needs(inputs: &[PrepareInputSpec], manifest: &HashMap<String, Value>) -> Vec<Need> {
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
                match (switch_title_id(&id), wiiu::title_id(&id)) {
                    (Some(title), _) => need.switch_ids.push(title),
                    (_, Some(title)) => need.wiiu_ids.push(title),
                    _ if id.len() >= 3 => need.other_ids.push(id),
                    _ => {}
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

        if need.role == "disc" {
            need.disc_number = disc_number(&spec.id).or_else(|| disc_number(&spec.label));
        }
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

/// The disc a row asks for: "disc2", or "Disc 2 (.rvz, .iso)", is the second.
fn disc_number(text: &str) -> Option<u8> {
    let lower = text.to_lowercase();
    let (_, after) = lower.split_once("disc")?;
    let digit = after.trim_start_matches([' ', '-', '_']).chars().next()?.to_digit(10)?;
    u8::try_from(digit.checked_sub(1)?).ok()
}

/// The games the wizard's rows are about, whichever of their titles each row takes.
#[derive(Debug, Default)]
pub(super) struct Families {
    pub(super) switch: HashSet<u64>,
    pub(super) wiiu: HashSet<u32>,
}
