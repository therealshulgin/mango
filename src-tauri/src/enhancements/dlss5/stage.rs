//! Before a game: the vault's files laid out beside the emulator as Deep Fried Chicken's own list says, and the
//! Vulkan layers that load them.

use super::brought::files_under;
use super::index::*;
use super::*;
use std::collections::HashSet;

/// The emulators with a DLSS of their own (Lichii): Mango's `nvngx_dlss.dll` beside them would take its place.
const OWN_DLSS: &[&str] = &["lichii"];

/// What a session writes beside the emulator, taken to `logs/<emulator>/` after it (each add-on's `<id>.log` too).
const SESSION_LOGS: &[&str] = &["deep-fried-chicken.log", "deep-fried-chicken-hooks.log", "ReShade.log"];

/// An add-on's folders never laid out beside the emulator: its Vulkan layers load from the vault.
const LAYER_FOLDERS: &[&str] = &["layer-x64", "layer-x86"];

/// Generates `<vault>/layer/ReShade64.json` pointing to `<vault>/reshade/ReShade64.dll`
/// under Mango's own layer name (`VK_LAYER_MANGO_reshade`, spec 1.1.0) so it never collides
/// with a globally-installed Registry `VK_LAYER_reshade`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn write_layer_manifest(vault: &Path) -> Result<PathBuf, String> {
    let dll_path = vault.join("reshade").join(RESHADE_DLL);
    let canon_dll = fs::canonicalize(&dll_path).unwrap_or(dll_path);
    let library_path = strip_windows_verbatim(&canon_dll);

    let layer_dir = vault.join("layer");
    fs::create_dir_all(&layer_dir)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", layer_dir.display(), e))?;
    let json_path = layer_dir.join("ReShade64.json");

    let manifest = serde_json::json!({
        "file_format_version": "1.1.0",
        "layer": {
            "name": MANGO_LAYER_NAME,
            "type": "GLOBAL",
            "library_path": library_path,
            "api_version": "1.4.303",
            "implementation_version": "1",
            "description": "Mango isolated ReShade 64-bit Add-on layer",
            "functions": {
                "vkNegotiateLoaderLayerInterfaceVersion": "vkNegotiateLoaderLayerInterfaceVersion"
            }
        }
    });
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    write_atomic(&json_path, &bytes)?;

    let canon_layer_dir = fs::canonicalize(&layer_dir).unwrap_or(layer_dir);
    Ok(canon_layer_dir)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn merge_env_list(existing: Option<String>, addition: &str, sep: char) -> String {
    let mut parts: Vec<String> = existing
        .unwrap_or_default()
        .split(sep)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if !parts.iter().any(|p| p.eq_ignore_ascii_case(addition)) {
        parts.push(addition.to_string());
    }
    parts.join(&sep.to_string())
}

pub(super) fn verify_safe_target_ancestors(target: &Path, root: &Path) -> Result<(), String> {
    let mut cur = target.parent();
    while let Some(dir) = cur {
        if dir == root {
            return Ok(());
        }
        if dir.exists() {
            if !stays_in_root_on_disk(dir, root) {
                return Err("PATH_NOT_ALLOWED".into());
            }
            return Ok(());
        }
        cur = dir.parent();
    }
    Ok(())
}

/// What a layout that failed half-way put down taken away again: its files, then the folders it made.
pub(super) fn rollback_staged_files(exe_dir: &Path, staged: &[String], created_dirs: &[String]) {
    for rel in staged {
        if !is_safe_manifest_rel(rel) {
            continue;
        }
        let target = exe_dir.join(rel);
        if stays_in_root_on_disk(&target, exe_dir) && target.is_file() {
            let _ = retrying(|| fs::remove_file(&target));
        }
    }
    remove_made_dirs(exe_dir, created_dirs);
}

/// The Vulkan layers a game is given: Mango's ReShade first, closest to the game, then the add-ons' own (the
/// Feeder's), as their own launchers put them behind ReShade.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn build_vulkan_layer_env(
    layers: &[(String, String)],
    existing_layer_path: Option<String>,
    existing_add_layer_path: Option<String>,
    existing_instance_layers: Option<String>,
) -> HashMap<String, String> {
    let mut env = HashMap::new();
    // Khronos Vulkan Loader ignores VK_ADD_LAYER_PATH whenever VK_LAYER_PATH is set.
    let (path_key, mut paths) = if existing_layer_path.as_deref().is_some_and(|v| !v.trim().is_empty()) {
        ("VK_LAYER_PATH", existing_layer_path)
    } else {
        ("VK_ADD_LAYER_PATH", existing_add_layer_path)
    };
    let mut names = existing_instance_layers;
    for (dir, name) in layers {
        paths = Some(merge_env_list(paths, dir, ';'));
        names = Some(merge_env_list(names, name, ';'));
    }
    env.insert(path_key.to_string(), paths.unwrap_or_default());
    env.insert("VK_INSTANCE_LAYERS".to_string(), names.unwrap_or_default());
    // Suppress any globally-registered Registry ReShade implicit layer (`VK_LAYER_reshade`)
    env.insert("DISABLE_VK_LAYER_reshade_1".to_string(), "1".to_string());
    // ReShade stays loaded until the emulator ends: let go with its Vulkan instance, it took with it what Cemu still
    // called, and Cemu crashed at every end
    env.insert("VK_LOADER_DISABLE_DYNAMIC_LIBRARY_UNLOADING".to_string(), "1".to_string());
    env
}

/// The name of the Vulkan layer a folder describes, when its DLL is there. Read leniently: the Feeder's own file
/// has a backslash JSON does not allow.
pub(super) fn layer_in(dir: &Path) -> Option<String> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let small = fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 64 * 1024);
        if !small || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let (Some(name), Some(library)) = (json_text(&text, "name"), json_text(&text, "library_path")) else {
            continue;
        };
        let library = library.trim_start_matches(".\\").trim_start_matches("./");
        let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let safe = Path::new(library).components().all(|c| matches!(c, Component::Normal(_)));
        if named && safe && dir.join(library).is_file() {
            return Some(name);
        }
    }
    None
}

/// The text a key of a layer's description holds, its first one after `"layer"`.
pub(super) fn json_text(text: &str, key: &str) -> Option<String> {
    let layer = &text[text.find("\"layer\"")?..];
    let at = layer.find(&format!("\"{key}\""))?;
    let rest = layer[at + key.len() + 2..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// A file from the vault and where it goes beside the emulator's exe.
struct Placed {
    from: PathBuf,
    rel: String,
    /// Settings the player changes: copied, never linked, and kept in the emulator's profile after the game
    setting: bool,
}

#[derive(Default)]
struct Placements {
    files: Vec<Placed>,
    /// The add-ons laid out, by their id
    addons: Vec<String>,
    /// Their Vulkan layers: the folder in the vault, the layer's name
    layers: Vec<(PathBuf, String)>,
}

fn rel_of(path: &Path, root: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    is_safe_manifest_rel(&rel).then_some(rel)
}

fn is_setting(rel: &str) -> bool {
    !rel.contains('/')
        && Path::new(rel)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cfg") || e.eq_ignore_ascii_case("ini"))
}

/// What a game is given, in the order a place is won: Deep Fried Chicken's whole 64-bit payload, its neural
/// rendering DLL in `DeepFriedChicken\` (beside the exe for a DFC from before 7.0), NVIDIA's upscaler for an emulator
/// without its own, the add-ons switched on, then the shaders brought.
fn placements(vault: &Path, rt_dir: &Path, engine_id: &str, index: &VaultIndex) -> Placements {
    let mut out = Placements::default();
    let mut taken = HashSet::new();
    let mut put = |out: &mut Placements, from: PathBuf, rel: String, setting: bool| {
        if taken.insert(rel.to_ascii_lowercase()) {
            out.files.push(Placed { from, rel, setting });
        }
    };

    let dfc = vault.join("dfc");
    for file in files_under(&dfc) {
        let Some(rel) = rel_of(&file, &dfc) else {
            continue;
        };
        if !rel.eq_ignore_ascii_case(DFC_MANIFEST) {
            let setting = rel.eq_ignore_ascii_case(DFC_CFG);
            put(&mut out, file, rel, setting);
        }
    }
    // Deep Fried Chicken 7 looks in its own folder first; one from before, beside the exe
    if let Some(nr) = resolve_ngx_path(vault, rt_dir, NGX_DLSSNR) {
        let rel = if dfc_works_alone(index.dfc.as_ref()) { format!("DeepFriedChicken/{NGX_DLSSNR}") } else { NGX_DLSSNR.to_string() };
        put(&mut out, nr, rel, false);
    }
    if !OWN_DLSS.contains(&engine_id) {
        if let Some(dlss) = resolve_ngx_path(vault, rt_dir, NGX_DLSS) {
            put(&mut out, dlss, NGX_DLSS.to_string(), false);
        }
    }

    for addon in index.addons.iter().filter(|a| a.enabled) {
        let root = vault.join("addons").join(&addon.id);
        if !root.is_dir() {
            continue;
        }
        let layer_dir = root.join("layer-x64");
        if let Some(name) = layer_in(&layer_dir) {
            out.layers.push((layer_dir, name));
        }
        for file in files_under(&root) {
            let Some(rel) = rel_of(&file, &root) else {
                continue;
            };
            let top = rel.split('/').next().unwrap_or_default();
            let kept_back = LAYER_FOLDERS.iter().any(|f| top.eq_ignore_ascii_case(f))
                || rel.to_ascii_lowercase().ends_with(".addon32");
            if !kept_back {
                let setting = is_setting(&rel);
                put(&mut out, file, rel, setting);
            }
        }
        out.addons.push(addon.id.clone());
    }

    let shaders = vault.join("shaders");
    for file in files_under(&shaders) {
        if let Some(sub) = rel_of(&file, &shaders) {
            put(&mut out, file, format!("reshade-shaders/{sub}"), false);
        }
    }
    out
}

/// What a player put beside the emulator by hand: another Deep Fried Chicken, feeders and neural tools.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Beside {
    pub dfc: bool,
    pub addons: Vec<String>,
}

pub(super) fn beside(exe_dir: &Path, ours: &[String]) -> Beside {
    let mut found = Beside::default();
    for entry in fs::read_dir(exe_dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        let Some(stem) = lower.strip_suffix(".addon64").or_else(|| lower.strip_suffix(".addon")) else {
            continue;
        };
        if ours.iter().any(|o| o.eq_ignore_ascii_case(&name)) || !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        if stem.starts_with("deep-fried-chicken") {
            found.dfc = true;
        } else if matches!(addon_kind(stem), "feeder" | "neural") {
            found.addons.push(name);
        }
    }
    found.addons.sort();
    found
}

/// What an earlier session left beside the emulator, files it could not take away then: still Mango's.
fn left_by_mango(exe_dir: &Path) -> StagedManifest {
    fs::read(exe_dir.join(MANIFEST_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<StagedManifest>(&bytes).ok())
        .unwrap_or_default()
}

/// The folders `dst` needs that are not there yet, as they will be made.
fn note_new_dirs(dst: &Path, exe_dir: &Path, made: &mut Vec<String>) {
    let mut dir = dst.parent();
    while let Some(d) = dir {
        if d == exe_dir || d.exists() {
            break;
        }
        if let Some(rel) = rel_of(d, exe_dir) {
            if !made.iter().any(|m| m.eq_ignore_ascii_case(&rel)) {
                made.push(rel);
            }
        }
        dir = d.parent();
    }
}

/// A game's DLSS 5, laid out beside its emulator.
#[derive(Debug)]
pub(crate) struct Staged {
    pub env: HashMap<String, String>,
    pub restore: Dlss5SessionRestore,
    /// For the player, when something beside the emulator gets in Deep Fried Chicken's way
    pub note: Option<String>,
    /// Neural rendering stays off all the same: Deep Fried Chicken's own safety holds it
    pub held_off: bool,
}

/// Where a file laid beside the emulator comes from.
enum Source {
    /// One nobody writes to: linked when the disk allows it
    Link(PathBuf),
    /// Settings: the game writes to its own copy
    Copy(PathBuf),
    Text(Vec<u8>),
}

/// What a start lays beside the emulator, settled before the first file is.
struct Laying {
    files: Vec<(String, Source)>,
    manifest: StagedManifest,
}

impl Laying {
    /// `rel` laid beside the emulator, where nothing is; kept in the emulator's profile after the game when it is a
    /// `setting`.
    fn add(&mut self, exe_dir: &Path, rel: &str, source: Source, setting: bool) -> Result<(), String> {
        let dst = exe_dir.join(rel);
        verify_safe_target_ancestors(&dst, exe_dir)?;
        note_new_dirs(&dst, exe_dir, &mut self.manifest.created_dirs);
        if !self.manifest.staged_files.iter().any(|s| s.eq_ignore_ascii_case(rel)) {
            self.manifest.staged_files.push(rel.to_string());
        }
        if setting {
            self.manifest.profile_files.push(rel.to_string());
        }
        self.files.push((rel.to_string(), source));
        Ok(())
    }

    fn has(&self, rel: &str) -> bool {
        self.files.iter().any(|(there, _)| there.eq_ignore_ascii_case(rel))
    }
}

/// Everything a start is about to lay out, never over a file that is there. What an earlier session could not take away
/// (`left`) stays on the list: never left behind.
fn what_to_lay(
    engine_id: &str,
    exe_dir: &Path,
    profile_dir: &Path,
    plan: &Placements,
    left: &StagedManifest,
    safety: &mut Safety,
) -> Result<Laying, String> {
    let staged_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let manifest = StagedManifest {
        engine_id: engine_id.to_string(),
        staged_files: left.staged_files.clone(),
        created_dirs: left.created_dirs.clone(),
        staged_at,
        ..StagedManifest::default()
    };
    let mut laying = Laying { files: Vec::new(), manifest };
    let free = |rel: &str| !exe_dir.join(rel).exists();
    // The player's settings for this emulator, unless a power cut left them empty or garbled
    let kept = |rel: &str| Some(profile_dir.join(rel)).filter(|path| is_sound_setting(path));

    for placed in plan.files.iter().filter(|placed| free(&placed.rel)) {
        if !placed.setting {
            laying.add(exe_dir, &placed.rel, Source::Link(placed.from.clone()), false)?;
            continue;
        }
        let from = kept(&placed.rel).unwrap_or_else(|| placed.from.clone());
        let source = if placed.rel.eq_ignore_ascii_case(DFC_CFG) {
            let text = fs::read(&from).map_err(|e| format!("FILE_READ_FAILED|{}|{e}", from.display()))?;
            let (text, found) = ready_to_start(&text, profile_dir);
            *safety = found;
            Source::Text(text)
        } else {
            Source::Copy(from)
        };
        laying.add(exe_dir, &placed.rel, source, true)?;
    }
    if free(RESHADE_INI) {
        let source = kept(RESHADE_INI).map_or_else(|| Source::Text(DEFAULT_RESHADE_INI.as_bytes().to_vec()), Source::Copy);
        laying.add(exe_dir, RESHADE_INI, source, true)?;
    }
    // ReShade's preset and an add-on's own settings are made in game: those of the last one come back (G-1), and the
    // ones a game makes are kept, then taken away
    let in_game = std::iter::once(RESHADE_PRESET_INI.to_string());
    let in_game = in_game.chain(plan.addons.iter().flat_map(|id| [format!("{id}.cfg"), format!("{id}.ini")]));
    for rel in in_game.filter(|rel| free(rel) && is_allowed_profile_rel(rel)) {
        if laying.has(&rel) {
            continue;
        }
        match kept(&rel) {
            Some(saved) => laying.add(exe_dir, &rel, Source::Copy(saved), true)?,
            None => laying.manifest.session_created_profiles.push(rel),
        }
    }
    // The logs the game will write: the session's are taken to the vault after it, the player's from before
    // are only copied
    let logs = SESSION_LOGS.iter().map(|s| s.to_string()).chain(plan.addons.iter().map(|id| format!("{id}.log")));
    for name in logs {
        if !free(&name) {
            laying.manifest.logs_before.push(name.clone());
        }
        laying.manifest.logs.push(name);
    }
    for name in dfc_records(exe_dir) {
        if !laying.manifest.logs_before.iter().any(|b| b.eq_ignore_ascii_case(&name)) {
            laying.manifest.logs_before.push(name);
        }
    }
    Ok(laying)
}

fn lay(files: &[(String, Source)], exe_dir: &Path) -> Result<(), String> {
    for (rel, source) in files {
        let dst = exe_dir.join(rel);
        match source {
            Source::Link(from) => link_or_copy(from, &dst)?,
            Source::Copy(from) => copy_file_atomic(from, &dst)?,
            Source::Text(text) => write_atomic(&dst, text)?,
        }
    }
    Ok(())
}

/// Lays DLSS 5 out beside the emulator as Deep Fried Chicken's list says, never over a file that is there, and
/// returns the Vulkan layers' environment. An error is a code: DLSS 5 is then not applied, the game starts all the
/// same. `gpus`: the graphics cards, when the system was already asked for them this session.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn stage_for_launch_in(
    vault: &Path,
    rt_dir: &Path,
    engine_id: &str,
    exe_dir: &Path,
    journal_path: &Path,
    gpus: Cards,
) -> Result<Staged, String> {
    if !is_valid_engine_id(engine_id) {
        return Err("INVALID_REQUEST".into());
    }
    let _vault = lock_recover(&VAULT_LOCK);
    // A vault an earlier Mango made is set out again first
    let index = settled_index(vault);
    if !missing_components_in(vault, rt_dir, gpus).is_empty() {
        return Err("DLSS5_INCOMPLETE".into());
    }
    if !exe_dir.is_dir() {
        return Err(format!("FILE_WRITE_FAILED|{}|missing dir", exe_dir.display()));
    }

    // Refuse symlink/junction on reshade-shaders before writing anything
    let shaders_dst_root = exe_dir.join("reshade-shaders");
    if shaders_dst_root.exists() && !stays_in_root_on_disk(&shaders_dst_root, exe_dir) {
        return Err("PATH_NOT_ALLOWED".into());
    }

    // Reclaim any prior Mango manifest first so user tweaks are preserved before re-staging
    cleanup_exe_dir_in(vault, engine_id, exe_dir);
    let left = left_by_mango(exe_dir);
    let found = beside(exe_dir, &left.staged_files);
    if found.dfc {
        return Err("DLSS5_OTHER_DFC".into());
    }
    let mut note = (!found.addons.is_empty() && dfc_works_alone(index.dfc.as_ref()))
        .then(|| format!("DLSS5_OTHER_ADDONS|{}", found.addons.join(", ")));

    let layer_dir = write_layer_manifest(vault)?;
    let profile_dir = vault.join("profiles").join(engine_id);
    let plan = placements(vault, rt_dir, engine_id, &index);

    let restore = Dlss5SessionRestore {
        engine_id: engine_id.to_string(),
        exe_dir: exe_dir.to_path_buf(),
        vault_dir: vault.to_path_buf(),
    };
    let mut safety = Safety::NotSet;
    let laid = what_to_lay(engine_id, exe_dir, &profile_dir, &plan, &left, &mut safety).and_then(|laying| {
        // Written down before the first file is laid: a start cut short, by a power cut or by Mango's end, is put away
        // by the next (G-2)
        let done = write_manifest(exe_dir, &laying.manifest)
            .and_then(|()| note_in_journal(journal_path, &restore))
            .and_then(|()| lay(&laying.files, exe_dir));
        done.inspect_err(|_| take_back(exe_dir, &laying, &left, journal_path, engine_id))
    });
    if let Err(err) = laid {
        if safety == Safety::Lifted {
            try_again_in(vault, engine_id);
        }
        return Err(err);
    }
    if safety == Safety::Kept {
        note = Some(held_off(engine_id));
    }

    let mut layers = vec![(strip_windows_verbatim(&layer_dir), MANGO_LAYER_NAME.to_string())];
    for (dir, name) in &plan.layers {
        let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        layers.push((strip_windows_verbatim(&dir), name.clone()));
    }
    let env = build_vulkan_layer_env(
        &layers,
        std::env::var("VK_LAYER_PATH").ok(),
        std::env::var("VK_ADD_LAYER_PATH").ok(),
        std::env::var("VK_INSTANCE_LAYERS").ok(),
    );

    Ok(Staged { env, restore, note, held_off: safety == Safety::Kept })
}

/// A layout that failed half-way taken back: its files, the folders it made, its list. What could not go stays on the
/// list, with what an earlier session had left.
fn take_back(exe_dir: &Path, laying: &Laying, left: &StagedManifest, journal_path: &Path, engine_id: &str) {
    let laid: Vec<String> = laying.files.iter().map(|(rel, _)| rel.clone()).collect();
    rollback_staged_files(exe_dir, &laid, &laying.manifest.created_dirs);
    let still_there = laid.into_iter().filter(|rel| exe_dir.join(rel).exists());
    let staged_files: Vec<String> = left.staged_files.iter().cloned().chain(still_there).collect();
    if staged_files.is_empty() {
        let _ = fs::remove_file(exe_dir.join(MANIFEST_FILE));
        forget_in_journal(journal_path, engine_id);
    } else {
        let manifest = StagedManifest { staged_files, created_dirs: laying.manifest.created_dirs.clone(), ..left.clone() };
        let _ = write_manifest(exe_dir, &manifest);
    }
}

/// The notes said this session, with the emulator each was said of.
static SAID: std::sync::Mutex<BTreeSet<(String, String)>> = std::sync::Mutex::new(BTreeSet::new());

/// Said to the player once a session and an emulator: the same note at each start would only be noise.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn said_once(engine_id: &str, note: String) -> Option<String> {
    lock_recover(&SAID).insert((engine_id.to_string(), note.clone())).then_some(note)
}

/// The player tries again in this emulator: what stops it is said again (I-5).
pub(super) fn say_again(engine_id: &str) {
    lock_recover(&SAID).retain(|(engine, _)| engine != engine_id);
}

/// What DLSS 5 gives a game: its layers' environment, what to clean after it, and a note for the player.
#[derive(Debug, Default)]
pub struct Dlss5Launch {
    pub env: HashMap<String, String>,
    pub restore: Option<Dlss5SessionRestore>,
    /// Why DLSS 5 was not applied, or what gets in its way, as a coded message, once a session
    pub note: Option<String>,
    /// Neural rendering is about to run: laid out, and not held off by Deep Fried Chicken's safety
    pub runs: bool,
}

/// Whether DLSS 5 has what a game needs, as its start will check it: an emulator's own frame generation is cut only
/// for a game DLSS 5 runs in.
pub fn ready_for_a_game() -> bool {
    cfg!(windows)
        && missing_components_in(&dlss5_dir(), &runtimes_dir(), crate::diagnostics::gpu_names_if_asked().as_deref()).is_empty()
}

/// Prepares (or cleans up) DLSS 5 for an emulated game. It never stops the game: an incomplete pack, an emulator
/// not on Vulkan or files that cannot be laid out leave it without DLSS 5, and say so once a session.
pub fn prepare_for_launch(engine_id: &str, exe_path: &Path, enabled: bool, is_vulkan: bool) -> Dlss5Launch {
    #[cfg(not(windows))]
    {
        let _ = (engine_id, exe_path, enabled, is_vulkan);
        return Dlss5Launch::default();
    }
    #[cfg(windows)]
    {
        let vault = dlss5_dir();
        let Some(exe_dir) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) else {
            return Dlss5Launch::default();
        };
        if !enabled || !is_vulkan {
            let _vault = lock_recover(&VAULT_LOCK);
            cleanup_exe_dir_in(&vault, engine_id, exe_dir);
            let note = enabled.then(|| said_once(engine_id, "DLSS5_NOT_VULKAN".to_string())).flatten();
            return Dlss5Launch { note, ..Dlss5Launch::default() };
        }
        // The cards as the system said them this session: never asked here, under the engines' lock
        let gpus = crate::diagnostics::gpu_names_if_asked();
        match stage_for_launch_in(&vault, &runtimes_dir(), engine_id, exe_dir, &pending_cleanup_journal_path(), gpus.as_deref()) {
            Ok(staged) => Dlss5Launch {
                env: staged.env,
                restore: Some(staged.restore),
                note: staged.note.and_then(|note| said_once(engine_id, note)),
                runs: !staged.held_off,
            },
            Err(code) => {
                eprintln!("[mango] DLSS 5 not applied for {engine_id}: {code}");
                let note = if code.starts_with("DLSS5_") { code } else { "DLSS5_NOT_APPLIED".to_string() };
                Dlss5Launch { note: said_once(engine_id, note), ..Dlss5Launch::default() }
            }
        }
    }
}
