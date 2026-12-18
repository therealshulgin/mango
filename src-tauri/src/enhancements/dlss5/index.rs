//! What the vault holds, written down when it is imported: versions, prints and signatures, so that a status or
//! a start reads them here instead of opening every file again. A vault an earlier Mango made (the Feeder in
//! `feeder/`, no index) is set out again once, without asking Windows for any signature.

use super::*;

pub(super) const INDEX_FILE: &str = "index.json";
const INDEX_FORMAT: u32 = 2;
/// The Feeder's folder among the add-ons, and the name its add-on starts with.
pub(super) const FEEDER_ID: &str = "dlss5-feed";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct VaultIndex {
    #[serde(default)]
    pub format: u32,
    #[serde(default)]
    pub reshade: Option<KeptFile>,
    #[serde(default)]
    pub dfc: Option<DfcKept>,
    #[serde(default)]
    pub ngx: Vec<NgxKept>,
    #[serde(default)]
    pub addons: Vec<AddonKept>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptFile {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct DfcKept {
    /// Its manifest's, or else its add-on's own version
    #[serde(default)]
    pub version: Option<String>,
    /// Came with `dfc-payload.json`, which its files were checked against
    #[serde(default)]
    pub manifest: bool,
    #[serde(default)]
    pub files: usize,
    /// Listed by its manifest and not brought
    #[serde(default)]
    pub missing: Vec<String>,
    /// Brought, but not as its manifest prints them
    #[serde(default)]
    pub altered: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct NgxKept {
    pub name: String,
    /// Where under the vault: `ngx/kept/<print>-<name>`
    pub file: String,
    #[serde(default)]
    pub version: Option<String>,
    pub sha256: String,
    /// Asked of Windows when it was imported; `None` for one an earlier Mango kept
    #[serde(default)]
    pub nvidia_signed: Option<bool>,
    /// The copy at `ngx/<name>`, the one a game gets
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct AddonKept {
    /// Its folder under `addons/`
    pub id: String,
    /// Its add-on files (`.addon64`, `.addon32`), from its folder
    pub files: Vec<String>,
    /// `feeder`, `neural` (a neural tool such as RenoDX's) or `other`
    pub kind: String,
    /// 64 when it has a 64-bit add-on: the only ones Mango's emulators load
    pub bits: u8,
    pub enabled: bool,
}

pub(crate) fn read_index(vault: &Path) -> VaultIndex {
    fs::read(vault.join(INDEX_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn write_index(vault: &Path, index: &VaultIndex) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?;
    write_atomic(&vault.join(INDEX_FILE), &bytes)
}

/// Whether a game gets the feeder: as its switch says, or, in a vault not set out again yet, when Deep Fried
/// Chicken needs it (before 7.0).
pub(super) fn feeder_wanted(index: &VaultIndex) -> bool {
    index
        .addons
        .iter()
        .find(|a| a.id == FEEDER_ID)
        .map_or_else(|| !dfc_works_alone(index.dfc.as_ref()), |a| a.enabled)
}

/// The kind of an add-on, from its name: the Feeder, a neural tool DFC replaces, or any other.
pub(super) fn addon_kind(id: &str) -> &'static str {
    let id = id.to_ascii_lowercase();
    if id.starts_with(FEEDER_ID) {
        "feeder"
    } else if id.starts_with("renodx") || id.contains("optiscaler") {
        "neural"
    } else {
        "other"
    }
}

/// Whether this DFC works alone, without a feeder nor another neural tool beside it (from 7.0 on).
pub(super) fn dfc_works_alone(dfc: Option<&DfcKept>) -> bool {
    dfc.and_then(|d| d.version.as_deref())
        .and_then(|v| v.split('.').next())
        .and_then(|major| major.trim().parse::<u32>().ok())
        .is_some_and(|major| major >= 7)
}

/// `<print>-<name>`: the first 8 characters of the file's print, so that each version brought stays.
pub(super) fn kept_name(sha256: &str, name: &str) -> String {
    format!("{}-{}", sha256.get(..8).unwrap_or(sha256).to_ascii_lowercase(), name)
}

/// The vault as this Mango keeps it. One an earlier Mango made is set out again once: the Feeder moves among the
/// add-ons, the NVIDIA DLLs get their kept copy, and the index is written.
pub(crate) fn settled_index(vault: &Path) -> VaultIndex {
    let mut index = read_index(vault);
    if index.format >= INDEX_FORMAT || !vault.is_dir() {
        return index;
    }

    let reshade = vault.join("reshade").join(RESHADE_DLL);
    if index.reshade.is_none() && reshade.is_file() {
        index.reshade = Some(KeptFile {
            version: read_pe_file_version(&reshade),
            sha256: crate::emulation::engine::sha256_file(&reshade).unwrap_or_default(),
        });
    }

    let dfc_addon = vault.join("dfc").join(DFC_ADDON);
    if index.dfc.is_none() && dfc_addon.is_file() {
        let manifest = read_dfc_manifest(&vault.join("dfc").join(DFC_MANIFEST));
        index.dfc = Some(DfcKept {
            version: manifest.as_ref().map(|m| m.version.clone()).or_else(|| read_pe_file_version(&dfc_addon)),
            manifest: manifest.is_some(),
            files: count_files(&vault.join("dfc")),
            missing: Vec::new(),
            altered: Vec::new(),
        });
    }

    // The Feeder of an earlier Mango, with its settings: among the add-ons
    let old_feeder = vault.join("feeder");
    let feeder = vault.join("addons").join(FEEDER_ID);
    if old_feeder.join(FEEDER_ADDON).is_file() && !feeder.exists() {
        let moved = fs::create_dir_all(vault.join("addons")).and_then(|()| retrying(|| fs::rename(&old_feeder, &feeder)));
        if moved.is_ok() && !index.addons.iter().any(|a| a.id == FEEDER_ID) {
            index.addons.push(AddonKept {
                id: FEEDER_ID.to_string(),
                files: vec![FEEDER_ADDON.to_string()],
                kind: "feeder".to_string(),
                bits: 64,
                enabled: !dfc_works_alone(index.dfc.as_ref()),
            });
        }
    }

    // Each NVIDIA DLL a game gets keeps its own copy too, so that another one brought later does not lose it
    if let Ok(entries) = fs::read_dir(vault.join("ngx")) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !path.is_file() || !name.to_ascii_lowercase().starts_with("nvngx_") || index.ngx.iter().any(|n| n.name == name && n.active) {
                continue;
            }
            let Ok(sha256) = crate::emulation::engine::sha256_file(&path) else {
                continue;
            };
            let file = format!("ngx/kept/{}", kept_name(&sha256, &name));
            if !vault.join(&file).is_file() && copy_file_atomic(&path, &vault.join(&file)).is_err() {
                continue;
            }
            index.ngx.push(NgxKept { name, file, version: read_pe_file_version(&path), sha256, nvidia_signed: None, active: true });
        }
    }

    index.format = INDEX_FORMAT;
    let _ = write_index(vault, &index);
    index
}

fn count_files(dir: &Path) -> usize {
    WalkDir::new(dir)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .count()
}

/// Deep Fried Chicken's own list of its files: `dfc-payload.json`, with its version and each file's print.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct DfcManifest {
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

pub(super) const DFC_MANIFEST: &str = "dfc-payload.json";

pub(super) fn read_dfc_manifest(path: &Path) -> Option<DfcManifest> {
    if fs::metadata(path).ok()?.len() > MAX_CFG_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?.trim_start_matches('\u{feff}');
    let manifest: DfcManifest = serde_json::from_str(text).ok()?;
    (manifest.product == "Deep Fried Chicken").then_some(manifest)
}

/// "7.0.1" as numbers, to say which of two versions is later.
pub(super) fn version_key(version: &str) -> Vec<u32> {
    version.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}
