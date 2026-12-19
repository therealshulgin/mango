//! What the vault holds, written down when it is imported: versions, prints and signatures, so that a status or
//! a start reads them here instead of opening every file again. Deep Fried Chicken's files are looked for each
//! time all the same: the antivirus, or the player, may have taken some. A vault without its index (an earlier
//! Mango's, with the Feeder in `feeder/`) is set out from what is on the disk, without asking Windows for any
//! signature.

use super::*;

pub(super) const INDEX_FILE: &str = "index.json";
/// Where an index that cannot be understood goes, when the vault is set out again from its files.
pub(super) const DAMAGED_INDEX: &str = "index.damaged.json";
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
    /// How many imports there were, to say which of the files brought came last
    #[serde(default)]
    pub imports: u64,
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
    /// The import it came with: the last one brought is the one the player wants (D-9)
    #[serde(default)]
    pub brought: u64,
    /// The size and date of the copy Mango put at `ngx/<name>`: another one there was put by somebody else (D-8)
    #[serde(default)]
    pub placed: Option<(u64, u64)>,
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

/// What reading the index came to.
enum Read {
    Written(VaultIndex),
    /// None yet, or one that cannot be understood: set aside
    Missing,
    /// There, and held by another program for now: nothing is written over it (D-12)
    Held,
}

fn look_at_index(vault: &Path) -> Read {
    let path = vault.join(INDEX_FILE);
    let bytes = match retrying(|| match fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        read => read.map(Some),
    }) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Read::Missing,
        Err(_) => return Read::Held,
    };
    match serde_json::from_slice(&bytes) {
        Ok(index) => Read::Written(index),
        Err(_) => {
            let _ = fs::rename(&path, vault.join(DAMAGED_INDEX));
            Read::Missing
        }
    }
}

/// What is written of the vault, with Deep Fried Chicken as it is on the disk now; or what its files say, when nothing
/// is. The index itself is not written here.
pub(crate) fn read_index(vault: &Path) -> VaultIndex {
    let mut index = match look_at_index(vault) {
        Read::Written(index) => index,
        Read::Missing | Read::Held => from_the_disk(vault, VaultIndex::default()).0,
    };
    index.dfc = dfc_there(vault, &index);
    index
}

/// Always in this Mango's format: an index a later one made has lost what only that one knows.
pub(super) fn write_index(vault: &Path, index: &VaultIndex) -> Result<(), String> {
    let index = VaultIndex { format: INDEX_FORMAT, ..index.clone() };
    let bytes = serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?;
    write_atomic(&vault.join(INDEX_FILE), &bytes)
}

/// The size and date of a file.
pub(super) fn stamp_of(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().filter(|meta| meta.is_file()).map(|meta| crate::dumps::stamp_in(&meta))
}

/// Deep Fried Chicken as the vault has it now. An import cut short, the antivirus or an earlier Mango may have left
/// something else than what was written down (D-4, D-7). `None` when nothing of it is there.
pub(super) fn dfc_there(vault: &Path, index: &VaultIndex) -> Option<DfcKept> {
    let dir = vault.join("dfc");
    let written = index.dfc.clone().unwrap_or_default();
    if let Some(manifest) = read_dfc_manifest(&dir.join(DFC_MANIFEST)) {
        let is_there = |rel: &String| super::brought::safe_join(&dir, rel).is_some_and(|path| path.is_file());
        let (there, missing): (Vec<String>, Vec<String>) = manifest.own_files().map(|(rel, _)| rel.to_string()).partition(is_there);
        let altered = written.altered.into_iter().filter(|rel| there.contains(rel)).collect();
        return Some(DfcKept { version: Some(manifest.version), manifest: true, files: there.len(), missing, altered });
    }
    let core = [DFC_ADDON, DFC_CFG, DFC_NVNGX];
    if !core.iter().any(|name| dir.join(name).is_file()) {
        return None;
    }
    let version = read_pe_file_version(&dir.join(DFC_ADDON)).or(written.version);
    let files = count_files(&dir);
    let mut kept = DfcKept { version, manifest: false, files, missing: Vec::new(), altered: Vec::new() };
    kept.missing = core.iter().filter(|name| !dir.join(name).is_file()).map(|name| name.to_string()).collect();
    // Mango 0.8.1 kept three files of one that comes with some forty (D-7)
    if dfc_works_alone(Some(&kept)) && !dir.join(DFC_PRESENT).is_file() {
        kept.missing.push(DFC_PRESENT.to_string());
    }
    Some(kept)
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
    dfc.and_then(|d| d.version.as_deref()).and_then(|v| version_key(v).first().copied()).is_some_and(|major| major >= 7)
}

/// An add-on as its folder under `addons/` has it.
pub(super) fn addon_there(folder: &Path, enabled: bool) -> Option<AddonKept> {
    let id = folder.file_name()?.to_string_lossy().into_owned();
    let mut files: Vec<String> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_file() && super::brought::ext_of(&entry.path()).starts_with("addon"))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let is_64 = |file: &String| is_valid_pe64_file(&folder.join(file));
    let bits = if files.iter().any(is_64) { 64 } else { 32 };
    (!files.is_empty()).then(|| AddonKept { kind: addon_kind(&id).to_string(), id, files, bits, enabled })
}

/// `<print>-<name>`: the first 8 characters of the file's print, so that each version brought stays.
pub(super) fn kept_name(sha256: &str, name: &str) -> String {
    format!("{}-{}", sha256.get(..8).unwrap_or(sha256).to_ascii_lowercase(), name)
}

/// The vault as this Mango keeps it. One without an index, or an earlier Mango's, is set out from the disk once: the
/// Feeder among the add-ons, the NVIDIA DLLs with their kept copy. Written then, when all of it could be.
pub(crate) fn settled_index(vault: &Path) -> VaultIndex {
    let (mut index, held) = match look_at_index(vault) {
        Read::Written(index) => (index, false),
        Read::Missing => (VaultIndex::default(), false),
        Read::Held => (VaultIndex::default(), true),
    };
    if index.format < INDEX_FORMAT && vault.is_dir() {
        let (set_out, whole) = from_the_disk(vault, index);
        index = set_out;
        if whole && !held {
            let _ = write_index(vault, &index);
        }
    }
    index.dfc = dfc_there(vault, &index);
    index
}

/// What `index` does not say and the disk does, and whether all of it could be set out.
fn from_the_disk(vault: &Path, mut index: VaultIndex) -> (VaultIndex, bool) {
    let mut whole = true;
    let reshade = vault.join("reshade").join(RESHADE_DLL);
    if index.reshade.is_none() && reshade.is_file() {
        index.reshade = Some(KeptFile {
            version: read_pe_file_version(&reshade),
            sha256: crate::emulation::engine::sha256_file(&reshade).unwrap_or_default(),
        });
    }

    index.dfc = dfc_there(vault, &index);

    // The Feeder of an earlier Mango, with its settings: among the add-ons, and where it was too, for that Mango
    // to find it if the player goes back to it: without it, it starts no game (D-8)
    let old_feeder = vault.join("feeder");
    let feeder = vault.join("addons").join(FEEDER_ID);
    if old_feeder.join(FEEDER_ADDON).is_file() && !feeder.exists() {
        let copied = super::brought::files_under(&old_feeder).iter().try_for_each(|from| match from.strip_prefix(&old_feeder) {
            Ok(rel) => link_or_copy(from, &feeder.join(rel)),
            Err(_) => Ok(()),
        });
        if copied.is_err() {
            let _ = fs::remove_dir_all(&feeder);
            whole = false;
        }
    }

    // The add-ons of its folder: an index that was lost said which were on, the start of one says it again
    for folder in fs::read_dir(vault.join("addons")).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let known = folder.file_name().is_some_and(|name| index.addons.iter().any(|a| *a.id == *name.to_string_lossy()));
        if known || !folder.is_dir() {
            continue;
        }
        if let Some(mut addon) = addon_there(&folder, true) {
            addon.enabled = addon.kind == "other" || !dfc_works_alone(index.dfc.as_ref());
            index.addons.push(addon);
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
                whole = false;
                continue;
            };
            let file = format!("ngx/kept/{}", kept_name(&sha256, &name));
            if !vault.join(&file).is_file() && copy_file_atomic(&path, &vault.join(&file)).is_err() {
                whole = false;
                continue;
            }
            let placed = stamp_of(&path);
            index.ngx.push(NgxKept { name, file, version: read_pe_file_version(&path), sha256, active: true, placed, ..NgxKept::default() });
        }
    }
    // And the others kept beside, that a lost index told of
    for path in fs::read_dir(vault.join("ngx").join("kept")).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let file_name = super::brought::name_of(&path);
        let Some((_, name)) = file_name.split_once('-').filter(|(_, name)| name.starts_with("nvngx_")) else {
            continue;
        };
        let file = format!("ngx/kept/{file_name}");
        if index.ngx.iter().any(|n| n.file == file) {
            continue;
        }
        if let Ok(sha256) = crate::emulation::engine::sha256_file(&path) {
            index.ngx.push(NgxKept { name: name.to_string(), file, version: read_pe_file_version(&path), sha256, ..NgxKept::default() });
        }
    }

    index.format = INDEX_FORMAT;
    (index, whole)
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

impl DfcManifest {
    /// Its 64-bit files, from the emulator's folder, with their prints.
    pub fn own_files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.files.iter().filter_map(|(rel, print)| Some((rel.strip_prefix("64-bit/")?, print.as_str())))
    }
}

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
