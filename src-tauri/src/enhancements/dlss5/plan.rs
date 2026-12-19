//! What each file brought is, told by what it holds: ReShade and NVIDIA's DLLs first, wherever they lie, then Deep
//! Fried Chicken by its own list of files, any other add-on with what comes with it, and shaders. Nothing else is
//! kept: a folder of downloads, or an emulator's, holds the player's own things.

use super::brought::*;
use super::index::*;
use super::*;

/// Files brought, each with its place in what is laid out.
pub(super) type Placed = Vec<(PathBuf, PathBuf)>;

/// Deep Fried Chicken as an import found it: what it keeps of it, its files, and its manifest.
pub(super) struct DfcFound {
    pub kept: DfcKept,
    pub files: Placed,
    pub manifest: Option<PathBuf>,
    /// The print its manifest gives of each file it lists and that was not brought
    pub not_brought: Vec<(String, String)>,
    /// With its manifest or its three core files. Otherwise a file or two of it: laid over those the vault has (D-1)
    pub whole: bool,
}

/// An add-on as an import found it.
pub(super) struct AddonFound {
    pub kept: AddonKept,
    pub files: Placed,
    /// Nothing but the add-on itself: laid over what the vault has of it (D-1)
    pub alone: bool,
}

/// What an import is about to put in the vault.
#[derive(Default)]
pub(super) struct Plan {
    pub dfc: Option<DfcFound>,
    pub reshade: Option<PathBuf>,
    /// The latest version of each last
    pub ngx: Vec<PathBuf>,
    pub addons: Vec<AddonFound>,
    pub shaders: Placed,
}

const COMPANION_FOLDERS: &[&str] = &["host64", "layer-x64", "layer-x86", "reshade-shaders"];
const DFC_NAME: &str = "deep-fried-chicken";

fn rel_under(path: &Path, base: &Path) -> Option<PathBuf> {
    path.strip_prefix(base).ok().map(Path::to_path_buf)
}

fn lower_name(path: &Path) -> String {
    name_of(path).to_ascii_lowercase()
}

fn version_of(path: &Path) -> Vec<u32> {
    read_pe_file_version(path).map(|v| version_key(&v)).unwrap_or_default()
}

/// Where a shader or a texture goes under `shaders/`, or `None` for any other file.
pub(super) fn shader_rel(rel_path: &Path) -> Option<PathBuf> {
    let fname = rel_path.file_name()?.to_str()?;
    let ext = rel_path.extension()?.to_str()?.to_ascii_lowercase();
    if !SHADER_ALLOWED_EXTS.contains(&ext.as_str()) {
        return None;
    }
    let components: Vec<String> = rel_path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect();
    // `rposition`: a parent folder named `Shaders` never swallows a nested `Textures/*.png`
    if let Some(pos) = components.iter().rposition(|s| s.eq_ignore_ascii_case("shaders") || s.eq_ignore_ascii_case("textures")) {
        let mut tail = components[pos..].to_vec();
        tail[0] = if tail[0].eq_ignore_ascii_case("shaders") { "Shaders".to_string() } else { "Textures".to_string() };
        if tail.len() >= 2 {
            return sanitize_relative_segments(&tail);
        }
    }
    match ext.as_str() {
        "fx" | "fxh" | "addonfx" => sanitize_relative_segments(&["Shaders".to_string(), fname.to_string()]),
        "cube" => sanitize_relative_segments(&["Textures".to_string(), fname.to_string()]),
        _ => None,
    }
}

/// Deep Fried Chicken by its manifest at `path`: its 64-bit files, each checked against its print.
fn dfc_by_its_list(path: &Path) -> Option<DfcFound> {
    let manifest = read_dfc_manifest(path)?;
    let base = path.parent()?;
    let mut found = DfcFound {
        kept: DfcKept { version: Some(manifest.version.clone()), manifest: true, ..DfcKept::default() },
        files: Vec::new(),
        manifest: Some(path.to_path_buf()),
        not_brought: Vec::new(),
        whole: true,
    };
    for (rel, print) in &manifest.files {
        let Some(rest) = rel.strip_prefix("64-bit/") else {
            continue;
        };
        let (Some(from), Some(to)) = (safe_join(base, rel), safe_join(Path::new(""), rest)) else {
            continue;
        };
        if !from.is_file() {
            found.not_brought.push((rest.to_string(), print.clone()));
            continue;
        }
        let print_here = crate::emulation::engine::sha256_file(&from).unwrap_or_default();
        if !print_here.eq_ignore_ascii_case(print) {
            found.kept.altered.push(rest.to_string());
        }
        found.files.push((from, to));
    }
    (!found.files.is_empty()).then_some(found)
}

/// Whether what lies at `rel` beside Deep Fried Chicken's add-on is its own. Without its list, only its names tell:
/// the rest of the folder is the player's (D-2).
fn is_of_dfc(rel: &Path) -> bool {
    let mut parts = rel.components();
    let top = parts.next().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let in_a_folder = parts.next().is_some();
    let named = [DFC_NAME, "dfc-", "dfc_"].iter().any(|start| top.starts_with(start));
    match in_a_folder {
        true => named || top == "dfc" || top == "deepfriedchicken" || top == "reshade-shaders",
        false => named && ext_of(rel) != "addon32" && !is_archive(rel),
    }
}

/// Deep Fried Chicken without its manifest (before 7.0), or a file or two of it, in the folder `base`.
fn dfc_by_its_names(brought: &[Brought], base: &Path, taken: &BTreeSet<PathBuf>) -> Option<DfcFound> {
    let files: Placed = brought
        .iter()
        .filter(|b| !taken.contains(&b.path))
        .filter_map(|b| rel_under(&b.path, base).filter(|rel| is_of_dfc(rel)).map(|rel| (b.path.clone(), rel)))
        .collect();
    let has = |name: &str| files.iter().any(|(_, rel)| rel.to_string_lossy().eq_ignore_ascii_case(name));
    let whole = [DFC_ADDON, DFC_CFG, DFC_NVNGX].iter().all(|name| has(name));
    let kept = DfcKept { version: read_pe_file_version(&base.join(DFC_ADDON)), files: files.len(), ..DfcKept::default() };
    (!files.is_empty()).then_some(DfcFound { kept, files, manifest: None, not_brought: Vec::new(), whole })
}

/// The Deep Fried Chicken to take: the latest one brought, the one with its list first among equals, then the one
/// with the most files. With it, all that is of any of them: never taken for another add-on (D-15).
fn find_dfc(brought: &[Brought], taken: &BTreeSet<PathBuf>) -> (Option<DfcFound>, BTreeSet<PathBuf>) {
    let mut own: BTreeSet<PathBuf> = BTreeSet::new();
    let mut found: Vec<DfcFound> = Vec::new();
    for b in brought.iter().filter(|b| lower_name(&b.path) == DFC_MANIFEST) {
        if let Some(dfc) = dfc_by_its_list(&b.path) {
            // What is beside its list (its 32-bit half, its tools) is its own too
            let base = b.path.parent().unwrap_or(&b.path);
            own.extend(brought.iter().filter(|b| b.path.starts_with(base)).map(|b| b.path.clone()));
            found.push(dfc);
        }
    }
    // By its names: each folder that has its add-on, or else its settings or its bridge alone
    let folders = |is: &dyn Fn(&Brought) -> bool| -> BTreeSet<PathBuf> {
        brought.iter().filter(|b| !own.contains(&b.path) && is(b)).filter_map(|b| b.path.parent().map(Path::to_path_buf)).collect()
    };
    let mut bases = folders(&|b| lower_name(&b.path) == DFC_ADDON && is_valid_pe64_file(&b.path));
    if bases.is_empty() && found.is_empty() {
        bases = folders(&|b| [DFC_CFG, DFC_NVNGX].contains(&lower_name(&b.path).as_str()));
    }
    found.extend(bases.iter().filter_map(|base| dfc_by_its_names(brought, base, taken)));
    own.extend(brought.iter().filter(|b| lower_name(&b.path).starts_with(DFC_NAME)).map(|b| b.path.clone()));
    let best = found.into_iter().max_by_key(|dfc| {
        let version = dfc.kept.version.as_deref().map(version_key).unwrap_or_default();
        (version, dfc.manifest.is_some(), dfc.files.len())
    });
    own.extend(best.iter().flat_map(|dfc| dfc.files.iter().map(|(from, _)| from.clone())));
    (best, own)
}

/// An add-on file brought: its folder, its name without its extension, and whether it is a 64-bit one.
struct AddonFile<'a> {
    from: &'a Path,
    dir: PathBuf,
    stem: String,
    is_64: bool,
}

fn addon_file(b: &Brought) -> Option<AddonFile<'_>> {
    let is_64 = match ext_of(&b.path).as_str() {
        "addon64" => is_valid_pe64_file(&b.path).then_some(true)?,
        "addon32" => false,
        // ReShade loads it whatever the program: its own code says which
        "addon" => crate::runtimes::is_valid_pe_file(&b.path).then(|| is_valid_pe64_file(&b.path))?,
        _ => return None,
    };
    let stem = b.path.file_stem()?.to_string_lossy().into_owned();
    Some(AddonFile { from: &b.path, dir: b.path.parent()?.to_path_buf(), stem, is_64 })
}

/// Whether `name` is `stem`, or `stem` and something after it ("dlss5-feed-helper" of "dlss5-feed").
fn goes_with(name: &str, stem: &str) -> bool {
    let (name, stem) = (name.to_lowercase(), stem.to_lowercase());
    name.strip_prefix(&stem).is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()))
}

/// The name of the folder an add-on is kept in, from its own.
fn folder_for(stem: &str) -> String {
    let name = stem.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() || is_device_name(name) { format!("_{name}") } else { name.to_string() }
}

/// Every other add-on, each by its own name, with what comes with it in its folder: its settings, its host, its
/// Vulkan layer, its shaders. One add-on, one switch, however the player laid them out (D-5).
fn find_addons(brought: &[Brought], taken: &BTreeSet<PathBuf>) -> Vec<AddonFound> {
    let files: Vec<AddonFile> = brought.iter().filter(|b| !taken.contains(&b.path)).filter_map(addon_file).collect();
    // The add-ons of a folder: their shortest names, a longer one that goes on from it being a part of it
    let of_folder = |dir: &Path| -> Vec<String> {
        let mut stems: Vec<&str> = files.iter().filter(|f| f.dir == dir).map(|f| f.stem.as_str()).collect();
        stems.sort_by_key(|stem| (stem.len(), stem.to_lowercase()));
        let mut own: Vec<String> = Vec::new();
        for stem in stems {
            if !own.iter().any(|shorter| goes_with(stem, shorter)) {
                own.push(stem.to_string());
            }
        }
        own
    };
    let addon_of = |dir: &Path, name: &str| -> Option<String> {
        of_folder(dir).into_iter().filter(|stem| goes_with(name, stem)).max_by_key(|stem| stem.len())
    };
    let mut by_name: BTreeMap<String, Vec<&AddonFile>> = BTreeMap::new();
    for file in &files {
        if let Some(stem) = addon_of(&file.dir, &file.stem) {
            by_name.entry(stem.to_lowercase()).or_default().push(file);
        }
    }

    let mut found = Vec::new();
    for (name, parts) in by_name {
        // Its folder: the one of its 64-bit add-on, the latest, or else of its 32-bit one
        let Some(main) = parts.iter().filter(|f| f.stem.to_lowercase() == name).max_by_key(|f| (f.is_64, version_of(f.from))) else {
            continue;
        };
        let (home, stem) = (main.dir.clone(), main.stem.clone());
        let mut placed: Placed = Vec::new();
        for part in &parts {
            let file = PathBuf::from(name_of(part.from));
            // Of another folder, its 32-bit half alone (`x86\foo.addon32`)
            let other_half = !part.is_64 && !parts.iter().any(|f| f.dir == home && !f.is_64);
            if (part.dir == home || other_half) && !placed.iter().any(|(_, there)| *there == file) {
                placed.push((part.from.to_path_buf(), file));
            }
        }
        let addons: Vec<String> = placed.iter().map(|(_, rel)| rel.to_string_lossy().into_owned()).collect();
        let bits = if parts.iter().any(|f| f.is_64) { 64 } else { 32 };
        // The folders that come with an add-on are the Feeder's, or those of the only one there
        let beside = of_folder(&home);
        let feeder = beside.iter().any(|other| addon_kind(other) == "feeder");
        let has_folders = if feeder { addon_kind(&stem) == "feeder" } else { beside.len() == 1 };
        for b in brought.iter().filter(|b| !taken.contains(&b.path) && !files.iter().any(|f| f.from == b.path)) {
            let Some(rel) = rel_under(&b.path, &home) else {
                continue;
            };
            let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let its_own = match rel.components().count() {
                1 => !is_archive(&b.path) && addon_of(&home, &name_of(&b.path)).is_some_and(|owner| owner.to_lowercase() == name),
                _ => has_folders && COMPANION_FOLDERS.contains(&top.as_str()),
            };
            if its_own {
                placed.push((b.path.clone(), rel));
            }
        }
        let alone = placed.len() == addons.len();
        let id = folder_for(&stem);
        let kept = AddonKept { kind: addon_kind(&id).to_string(), id, files: addons, bits, enabled: true };
        found.push(AddonFound { kept, files: placed, alone });
    }
    found
}

/// Each file brought, recognized by what it holds.
pub(super) fn plan_of(brought: &[Brought]) -> Plan {
    let mut plan = Plan::default();
    let mut taken: BTreeSet<PathBuf> = BTreeSet::new();

    // ReShade with add-on support: its 64-bit DLL, the latest one brought
    let reshades: Vec<&Path> = brought
        .iter()
        .filter(|b| lower_name(&b.path) == RESHADE_DLL.to_ascii_lowercase() && is_valid_pe64_file(&b.path))
        .map(|b| b.path.as_path())
        .collect();
    plan.reshade = reshades.iter().max_by_key(|path| version_of(path)).map(|path| path.to_path_buf());
    taken.extend(reshades.iter().map(|path| path.to_path_buf()));

    // NVIDIA's DLLs, every one brought, wherever it lies: the latest of each is the one given
    plan.ngx = brought
        .iter()
        .filter(|b| lower_name(&b.path).starts_with("nvngx_") && ext_of(&b.path) == "dll" && is_valid_pe64_file(&b.path))
        .map(|b| b.path.clone())
        .collect();
    plan.ngx.sort_by_cached_key(|path| (lower_name(path), version_of(path), path.clone()));
    taken.extend(plan.ngx.iter().cloned());

    let (dfc, own) = find_dfc(brought, &taken);
    plan.dfc = dfc;
    taken.extend(own);

    plan.addons = find_addons(brought, &taken);
    taken.extend(plan.addons.iter().flat_map(|addon| addon.files.iter().map(|(from, _)| from.clone())));

    // Shaders and textures, LUTs among them
    let small = |path: &Path| fs::metadata(path).is_ok_and(|m| m.len() <= 32 * 1024 * 1024);
    plan.shaders = brought
        .iter()
        .filter(|b| !taken.contains(&b.path))
        .filter_map(|b| rel_under(&b.path, &b.root).and_then(|rel| shader_rel(&rel)).map(|rel| (b.path.clone(), rel)))
        .filter(|(from, _)| small(from))
        .collect();
    plan
}
