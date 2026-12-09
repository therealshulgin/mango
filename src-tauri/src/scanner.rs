use crate::models::{
    AdapterKind, DiscoveredFolder, GameEntry, PrepareInputSpec, PrepareOptionSpec, SettingChoice,
    SettingDef,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf, Prefix};

const IGNORED_SCAN_DIRS: &[&str] = &[
    "romfs",
    "exefs",
    "cache",
    "shader-cache",
    "build-cache",
    "build-kit",
    "tools",
    "python",
    "setup",
    "setup-work",
    "logs",
    "profile",
    "save",
    "saves",
    "mods",
    "sm86",
    "spirv",
    "spirv-renodx",
    "extracted",
    "gamelib-src",
    "zig",
    "fonts",
    "lang",
    "licenses",
    ".downloads",
    ".staging",
    ".git",
    "node_modules",
    "_fritchii",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "appdata",
    "recovery",
];

fn should_skip_dir(dir: &Path) -> bool {
    let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lc = name.to_lowercase();
    lc.starts_with('.') || IGNORED_SCAN_DIRS.contains(&lc.as_str())
}

/// Returns `false` only when the drive letter or UNC share hosting `path_str` is unreachable.
fn drive_root_exists(path_str: &str) -> bool {
    match Path::new(path_str).components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                Path::new(&format!("{}:\\", (d as char).to_ascii_uppercase())).is_dir()
            }
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Path::new(
                &format!(
                    "\\\\{}\\{}\\",
                    server.to_string_lossy(),
                    share.to_string_lossy()
                ),
            )
            .is_dir(),
            _ => true,
        },
        _ => true,
    }
}

/// Resolves `.` and `..` components without touching the disk.
fn normalize_lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn path_key(p: &Path) -> String {
    normalize_lexical(p)
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// True when `child` lies strictly inside `root` (lexical, case-insensitive comparison).
pub fn path_within(child: &Path, root: &Path) -> bool {
    let c = path_key(child);
    let r = path_key(root);
    !r.is_empty() && c.len() > r.len() && c.starts_with(&r) && c.as_bytes()[r.len()] == b'\\'
}

/// First-level folders of `%LOCALAPPDATA%` that belong to Windows or to other programs. A recomp
/// keeps its files in a folder of its own there (`{local}\heylisten\...`), never in one of these.
const SHARED_LOCAL_DIRS: &[&str] = &[
    "microsoft", "packages", "programs", "temp", "google", "mozilla", "discord", "nvidia",
    "nvidia corporation", "amd", "intel", "steam", "comms", "connecteddevicesplatform",
    "crashdumps", "d3dscache", "virtualstore", "package cache", "pip", "npm-cache",
    "recomplauncher", "mango",
];

/// `%LOCALAPPDATA%` and the first folder below it that `path` lies in (lowercase), if any.
fn local_app_folder(path: &Path) -> Option<(PathBuf, String)> {
    let local = dirs::data_local_dir()?;
    if !path_within(path, &local) {
        return None;
    }
    // `path_within` checked that the key goes on after the root with a backslash
    let (key, root) = (path_key(path), path_key(&local));
    let first = key[root.len() + 1..].split('\\').next().unwrap_or("").to_string();
    Some((local, first))
}

/// True when a path stays inside the game folder, or inside a folder of `%LOCALAPPDATA%` that is
/// not one of Windows' or another program's. Second barrier before running a prepare program:
/// the scanner itself only keeps what `is_allowed_manifest_path` accepts.
pub fn is_allowed_game_path(path: &Path, install: &Path) -> bool {
    path_within(path, install)
        || local_app_folder(path)
            .is_some_and(|(_, first)| !SHARED_LOCAL_DIRS.contains(&first.as_str()))
}

/// Where a manifest may point Mango: inside the game folder, or inside the project's own
/// `%LOCALAPPDATA%` folder, named after its repository (`{local}\heylisten` for
/// Sacrappy/HeyListen), never a folder shared with Windows or other programs. The real location is
/// checked on the disk too, so a junction or a symbolic link cannot lead anywhere else.
fn is_allowed_manifest_path(path: &Path, install: &Path, repo: Option<&str>) -> bool {
    if path_within(path, install) {
        return stays_in_root_on_disk(path, install);
    }
    let Some((local, first)) = local_app_folder(path) else {
        return false;
    };
    let Some(project) = repo
        .and_then(|r| r.rsplit('/').next())
        .map(|p| p.trim().to_lowercase())
    else {
        return false;
    };
    first == project
        && crate::catalog::is_safe_folder_name(&first)
        && !SHARED_LOCAL_DIRS.contains(&first.as_str())
        && stays_in_root_on_disk(path, &local.join(&first))
}

/// Lexical checks cannot see junctions or symbolic links: the real location must stay in `root`.
fn stays_in_root_on_disk(path: &Path, root: &Path) -> bool {
    match (crate::resolve_canonical_or_missing(path), fs::canonicalize(root)) {
        (Some(real), Ok(real_root)) => crate::path_starts_with_ci(&real, &real_root),
        // The root does not exist yet: nothing below it can lead anywhere else
        (Some(_), Err(_)) => true,
        (None, _) => false,
    }
}

fn find_default_logs_dir(dir: &Path, data: &Path) -> Option<String> {
    for cand in [data.join("logs"), dir.join("logs")] {
        if cand.is_dir() {
            return Some(cand.to_string_lossy().to_string());
        }
    }
    None
}

fn stable_id(dir: &Path) -> String {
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

fn expand_template(raw: &str, install: &Path, data: &Path) -> String {
    let local = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .to_string_lossy()
        .to_string();
    raw.replace("{install}", &install.to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
        .replace("{local}", &local)
        .replace('/', "\\")
}

/// Expands a manifest path template and anchors relative results to the install folder.
fn anchor_path(raw: &str, install: &Path, data: &Path) -> Option<PathBuf> {
    let expanded = expand_template(raw, install, data);
    if expanded.trim().is_empty() {
        return None;
    }
    let p = PathBuf::from(&expanded);
    let abs = if p.is_absolute() { p } else { install.join(p) };
    Some(normalize_lexical(&abs))
}

/// Like `anchor_path`, but only where a manifest may point Mango (`is_allowed_manifest_path`).
fn resolve_manifest_path(
    raw: &str,
    install: &Path,
    data: &Path,
    repo: Option<&str>,
) -> Option<PathBuf> {
    anchor_path(raw, install, data).filter(|p| is_allowed_manifest_path(p, install, repo))
}

/// The first path of a manifest list that exists (or whose `if` holds), else the first one
/// declared. With `folder`, a path that is a file is passed over: HeyListen's `saves` list ends
/// with its `hookshot_options.ini`, which must never become the saves folder.
fn resolve_conditional_path(
    list: &[Value],
    install: &Path,
    data: &Path,
    repo: Option<&str>,
    folder: bool,
) -> Option<String> {
    let fits = |p: &Path| !(folder && p.is_file());
    for item in list {
        if let Some(s) = item.as_str() {
            if let Some(p) = resolve_manifest_path(s, install, data, repo) {
                if p.exists() && fits(&p) {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        } else if let Some(obj) = item.as_object() {
            // Confined like the paths themselves: probing a UNC path would make Windows sign in
            // to a server the manifest chose, at every scan
            let cond_ok = match obj.get("if").and_then(|v| v.as_str()) {
                Some(cond) => resolve_manifest_path(cond, install, data, repo)
                    .map(|p| p.exists())
                    .unwrap_or(false),
                None => true,
            };
            if cond_ok {
                if let Some(p) = obj
                    .get("path")
                    .and_then(|v| v.as_str())
                    .and_then(|s| resolve_manifest_path(s, install, data, repo))
                    .filter(|p| fits(p))
                {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    // Fallback to the first declared (allowed) path even if not created yet
    list.iter().find_map(|item| {
        item.as_str()
            .or_else(|| item.get("path").and_then(|v| v.as_str()))
            .and_then(|s| resolve_manifest_path(s, install, data, repo))
            .filter(|p| fits(p))
            .map(|p| p.to_string_lossy().to_string())
    })
}

fn is_windows_program(name: &str) -> bool {
    let lc = name.to_lowercase();
    lc.ends_with(".exe") || lc.ends_with(".cmd") || lc.ends_with(".bat")
}

fn parse_settings_schema(manifest: &Value) -> Vec<SettingDef> {
    let mut out = Vec::new();
    let Some(arr) = manifest.get("settings").and_then(|v| v.as_array()) else {
        return out;
    };
    for s in arr {
        let Some(id) = s.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let label = s
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or(id)
            .to_string();
        let group = s.get("group").and_then(|v| v.as_str()).map(|x| x.to_string());
        let help = s.get("help").and_then(|v| v.as_str()).map(|x| x.to_string());

        let mut choices = Vec::new();
        if let Some(ch_arr) = s.get("choices").and_then(|v| v.as_array()) {
            for ch in ch_arr {
                let ch_label = ch
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut set_map = HashMap::new();
                if let Some(set_obj) = ch.get("set").and_then(|v| v.as_object()) {
                    for (k, v) in set_obj {
                        let val_str = v
                            .as_str()
                            .map(|x| x.to_string())
                            .unwrap_or_else(|| v.to_string().trim_matches('"').to_string());
                        set_map.insert(k.clone(), val_str);
                    }
                }
                choices.push(SettingChoice {
                    label: ch_label,
                    set: set_map,
                });
            }
        }

        let mut defaults = HashMap::new();
        if let Some(def_obj) = s.get("defaults").and_then(|v| v.as_object()) {
            for (k, v) in def_obj {
                let val_str = v
                    .as_str()
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| v.to_string().trim_matches('"').to_string());
                defaults.insert(k.clone(), val_str);
            }
        }

        if !choices.is_empty() {
            out.push(SettingDef {
                id: id.to_string(),
                label,
                group,
                help,
                choices,
                defaults,
            });
        }
    }
    out
}

fn find_local_image(dir: &Path, data: &Path) -> (Option<String>, Option<String>) {
    let mut cover: Option<String> = None;
    let mut icon: Option<String> = None;

    let search_dirs = [dir, data, &dir.join("runtime")];
    for d in search_dirs {
        if let Ok(entries) = fs::read_dir(d) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                if cover.is_none()
                    && (name == "cover.png"
                        || name == "cover.jpg"
                        || name == "cover.webp"
                        || name == "icon.png"
                        || name == "boxart.png")
                {
                    cover = Some(p.to_string_lossy().to_string());
                }
                if icon.is_none() && name.ends_with(".ico") {
                    icon = Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    (cover, icon)
}

/// Nintendo 64 projects that Mango may find on disk without knowing their repository.
fn looks_like_n64(key: &str) -> bool {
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

fn infer_accent_and_platform(repo: Option<&str>, name: &str) -> (String, String) {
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

fn clean_display_name(raw: &str, folder_name: &str, repo: Option<&str>) -> String {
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

fn read_text_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_version_from_log(log_path: &Path) -> Option<String> {
    let text = fs::read_to_string(log_path).ok()?;
    for line in text.lines().take(25) {
        if let Some(idx) = line.find("version:") {
            let rest = line[idx + 8..].trim();
            return Some(rest.to_string());
        }
    }
    None
}

fn detect_manifest_game(dir: &Path) -> Option<GameEntry> {
    let manifest_path = dir.join("recomplauncher.json");
    let text = fs::read_to_string(&manifest_path).ok()?;
    let manifest: Value = serde_json::from_str(&text).ok()?;

    let folder_name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let repo = manifest
        .get("repo")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let manifest_name = manifest
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let name = clean_display_name(manifest_name, &folder_name, repo.as_deref());

    let data_dir = read_text_trimmed(&dir.join("data-folder.txt"))
        .map(|raw| {
            let p = PathBuf::from(&raw);
            let abs = if p.is_absolute() { p } else { dir.join(p) };
            normalize_lexical(&abs)
        })
        // Confinement first: `is_dir` on a UNC path would already reach that server
        .filter(|p| is_allowed_manifest_path(p, dir, repo.as_deref()) && p.is_dir())
        .or_else(|| {
            let g = dir.join("game");
            if g.is_dir() { Some(g) } else { None }
        })
        .or_else(|| {
            let g = dir.join("_game");
            if g.is_dir() { Some(g) } else { None }
        })
        .unwrap_or_else(|| dir.to_path_buf());

    let repo_lc = repo.as_deref().unwrap_or("").to_lowercase();
    let adapter = if repo_lc.contains("totk-pc-recomp") {
        AdapterKind::TotkRecomp
    } else if repo_lc.contains("dkb-pc-recomp") {
        AdapterKind::DkbRecomp
    } else if repo_lc.contains("mkw-recomp") {
        AdapterKind::MkwRecomp
    } else if repo_lc.contains("odyssey") {
        AdapterKind::OdysseyRecomp
    } else {
        AdapterKind::RecompManifest
    };

    // Resolve executable & launch args
    let mut exe_path: Option<PathBuf> = None;
    let mut launch_args: Vec<String> = Vec::new();
    let mut launch_env: HashMap<String, String> = HashMap::new();

    // Prefer direct game binary for TotK & DKB when built so launching is instant without setup wrapper flashing
    if adapter == AdapterKind::TotkRecomp && data_dir.join("totk.exe").is_file() {
        exe_path = Some(data_dir.join("totk.exe"));
    } else if adapter == AdapterKind::DkbRecomp && data_dir.join("dkb.exe").is_file() {
        exe_path = Some(data_dir.join("dkb.exe"));
    }

    // First declared Windows start program, kept even if it is not built yet
    let mut declared_start: Option<PathBuf> = None;
    if let Some(start) = manifest.get("start") {
        if exe_path.is_none() {
            if let Some(programs) = start.get("program").and_then(|v| v.as_array()) {
                for prog in programs {
                    let Some(p) = prog.as_str() else {
                        continue;
                    };
                    if !is_windows_program(p) {
                        continue;
                    }
                    let Some(candidate) = resolve_manifest_path(p, dir, &data_dir, repo.as_deref())
                    else {
                        continue;
                    };
                    if candidate.is_file() {
                        exe_path = Some(candidate);
                        break;
                    }
                    if declared_start.is_none() {
                        declared_start = Some(candidate);
                    }
                }
            }
            if let Some(args) = start.get("args").and_then(|v| v.as_array()) {
                for a in args {
                    if let Some(s) = a.as_str() {
                        launch_args.push(expand_template(s, dir, &data_dir));
                    }
                }
            }
        }
        if let Some(env_obj) = start.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env_obj {
                if let Some(vs) = v.as_str() {
                    launch_env.insert(k.clone(), expand_template(vs, dir, &data_dir));
                }
            }
        }
    }

    // Detect installed version & game version
    let mut installed_version = read_text_trimmed(&dir.join("VERSION"))
        .or_else(|| read_text_trimmed(&dir.join("version.txt")))
        .or_else(|| read_text_trimmed(&dir.join("tools").join("version.txt")))
        .or_else(|| read_text_trimmed(&data_dir.join("VERSION")))
        .or_else(|| read_text_trimmed(&data_dir.join("version.txt")));
    let mut game_version: Option<String> = None;

    if let Ok(t) = fs::read_to_string(data_dir.join("totk-install.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&t) {
            if let Some(r) = v.get("release").and_then(|x| x.as_str()) {
                installed_version = Some(r.to_string());
            }
            if let Some(gv) = v.get("version").and_then(|x| x.as_str()) {
                game_version = Some(gv.to_string());
            }
        }
    }
    if let Ok(t) = fs::read_to_string(data_dir.join("dkb-install.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&t) {
            if let Some(r) = v.get("release").and_then(|x| x.as_str()) {
                installed_version = Some(r.to_string());
            }
            if let Some(g) = v.get("game").and_then(|x| x.as_str()) {
                game_version = Some(if g == "dkb458752" {
                    "3.2.0".into()
                } else {
                    g.to_string()
                });
            }
        }
    }
    if installed_version.is_none() {
        if let Some(prep) = manifest.get("prepare") {
            if let Some(v) = prep.get("version").and_then(|x| x.as_str()) {
                installed_version = Some(v.to_string());
            } else if let Some(args) = prep.get("args").and_then(|x| x.as_array()) {
                for w in args.windows(2) {
                    if w[0].as_str() == Some("--port") {
                        if let Some(pv) = w[1].as_str() {
                            installed_version = Some(pv.to_string());
                        }
                    }
                }
            }
        }
    }

    // Config INI path
    let ini_path = manifest
        .get("config")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|cfg| cfg.get("file"))
        .and_then(|f| f.as_array())
        .and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), false))
        // Mango writes `key = value` lines into it: a settings file, never a script or a .pth
        .filter(|p| crate::ini_editor::is_ini_like(Path::new(p)));

    // Saves / Mods / Logs folders
    let saves_dir = manifest
        .get("saves")
        .and_then(|v| v.as_array())
        .and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), true))
        .or_else(|| {
            manifest
                .get("folders")
                .and_then(|f| f.get("saves"))
                .and_then(|v| v.as_array())
                .and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), true))
        });

    // Installing, disabling or deleting a mod moves whole folders: only ever inside the game folder
    let mods_dir = manifest
        .get("folders")
        .and_then(|f| f.get("mods"))
        .and_then(|v| v.as_array())
        .and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), true))
        .filter(|p| is_allowed_manifest_path(Path::new(p), dir, None))
        .or_else(|| {
            let p = data_dir.join("mods");
            if !is_allowed_manifest_path(&p, dir, None) {
                None
            } else if p.is_dir()
                || matches!(
                    adapter,
                    AdapterKind::TotkRecomp | AdapterKind::DkbRecomp | AdapterKind::MkwRecomp
                )
            {
                Some(p.to_string_lossy().to_string())
            } else {
                None
            }
        });

    let logs_dir = manifest
        .get("folders")
        .and_then(|f| f.get("logs"))
        .and_then(|v| v.as_array())
        .and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), true))
        .or_else(|| find_default_logs_dir(dir, &data_dir));

    let prepare_candidates: Vec<PathBuf> = manifest
        .get("prepare")
        .and_then(|p| p.get("program"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .filter(|s| is_windows_program(s))
                .filter_map(|s| resolve_manifest_path(s, dir, &data_dir, repo.as_deref()))
                .collect()
        })
        .unwrap_or_default();
    let prepare_program = prepare_candidates
        .iter()
        .find(|p| p.is_file())
        .or_else(|| prepare_candidates.first())
        .map(|p| p.to_string_lossy().to_string());
    let prepare_program_exists = prepare_program
        .as_deref()
        .map(|p| Path::new(p).is_file())
        .unwrap_or(false);

    // A manifest game whose binary is not built yet is still listed so the Prepare Wizard can build it
    let exe_path = match exe_path {
        Some(p) => p,
        None => match declared_start {
            Some(p) if prepare_program_exists => p,
            _ => return None,
        },
    };

    let prepare_args: Vec<String> = manifest
        .get("prepare")
        .and_then(|p| p.get("args"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .map(|s| expand_template(s, dir, &data_dir))
                .collect()
        })
        .unwrap_or_default();

    let prepare_label = manifest
        .get("prepare")
        .and_then(|p| p.get("label"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let prepare_done: Vec<String> = manifest
        .get("prepare")
        .and_then(|p| p.get("done"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                // Tested on the disk at each scan: confined like every other manifest path
                .filter_map(|s| resolve_manifest_path(s, dir, &data_dir, repo.as_deref()))
                .map(|p| p.to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();

    // Parse inputs from modern `inputs[]` array or legacy `game` object
    let joined_prep_args = prepare_args.join(" ");
    let mut prepare_inputs: Vec<PrepareInputSpec> = Vec::new();
    if let Some(arr) = manifest.get("inputs").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let role = item
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("game")
                .to_string();
            let token = format!("{{input:{}}}", id);
            // Skip runtime-only helper entries (e.g. shared nvidia.dlss) unless referenced in prepare.args
            if role == "runtime" && !joined_prep_args.contains(&token) {
                continue;
            }
            let label = item
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or(id)
                .to_string();
            let optional = item
                .get("optional")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let mut accepts_file = false;
            let mut accepts_folder = false;
            let mut extensions: Vec<String> = Vec::new();
            if let Some(formats) = item.get("formats").and_then(|v| v.as_array()) {
                for f in formats {
                    match f.get("type").and_then(|v| v.as_str()) {
                        Some("file") => {
                            accepts_file = true;
                            if let Some(exts) = f.get("extensions").and_then(|v| v.as_array()) {
                                for e in exts {
                                    if let Some(es) = e.as_str() {
                                        extensions.push(es.trim_start_matches('.').to_string());
                                    }
                                }
                            }
                        }
                        Some("folder") => {
                            accepts_folder = true;
                        }
                        _ => {}
                    }
                }
            } else {
                accepts_file = true;
                if role == "key" {
                    extensions.push("keys".into());
                }
            }
            prepare_inputs.push(PrepareInputSpec {
                id: id.to_string(),
                label,
                role,
                optional,
                accepts_file,
                accepts_folder,
                extensions,
            });
        }
    } else if let Some(game_obj) = manifest.get("game").and_then(|v| v.as_object()) {
        let kind = game_obj
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("folder");
        let label = game_obj
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or("Game files")
            .to_string();
        prepare_inputs.push(PrepareInputSpec {
            id: "game".into(),
            label,
            role: "game".into(),
            optional: false,
            accepts_file: kind != "folder",
            accepts_folder: kind == "folder" || kind == "any",
            extensions: Vec::new(),
        });
    }

    // Parse optional prepare flags (DLSS, FSR 4, telemetry, etc.) filtering to Windows-compatible ones
    let mut prepare_options: Vec<PrepareOptionSpec> = Vec::new();
    if let Some(opts) = manifest
        .get("prepare")
        .and_then(|p| p.get("options"))
        .and_then(|v| v.as_array())
    {
        for opt in opts {
            if let Some(os_arr) = opt.get("os").and_then(|v| v.as_array()) {
                let win_ok = os_arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .any(|s| s.eq_ignore_ascii_case("windows"));
                if !win_ok {
                    continue;
                }
            }
            let Some(id) = opt.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let label = opt
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or(id)
                .to_string();
            let note = opt
                .get("note")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let args: Vec<String> = opt
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str())
                        .map(|s| expand_template(s, dir, &data_dir))
                        .collect()
                })
                .unwrap_or_default();
            let default_checked = opt
                .get("default")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let gpu = opt
                .get("gpu")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            prepare_options.push(PrepareOptionSpec {
                id: id.to_string(),
                label,
                note,
                args,
                default_checked,
                gpu,
            });
        }
    }

    // Determine accurately whether the game still needs initial preparation (zero false positives on repacks/manual builds)
    let needs_prepare = if prepare_program.is_none() {
        false
    } else {
        let already_built = match adapter {
            AdapterKind::TotkRecomp => data_dir.join("totk.exe").is_file(),
            AdapterKind::DkbRecomp => data_dir.join("dkb.exe").is_file(),
            AdapterKind::MkwRecomp => {
                data_dir.join("mkwgame.dll").is_file()
                    || data_dir.join("exefs").join("main").is_file()
            }
            AdapterKind::OdysseyRecomp => {
                dir.join("extracted").join("exefs").join("main").is_file()
                    || data_dir.join("extracted").join("exefs").join("main").is_file()
                    || dir.join("extracted").join("odyssey_game.dll").is_file()
                    || data_dir.join("extracted").join("odyssey_game.dll").is_file()
                    || data_dir.join("setup-done.txt").is_file()
            }
            _ if prepare_done.is_empty() => exe_path.is_file(),
            _ => prepare_done.iter().all(|p| Path::new(p).exists()),
        };
        !already_built
    };

    let settings_schema = parse_settings_schema(&manifest);
    let (cover_path, icon_path) = find_local_image(dir, &data_dir);
    let (accent_color, platform) = infer_accent_and_platform(repo.as_deref(), &name);

    Some(GameEntry {
        id: stable_id(dir),
        name,
        platform,
        adapter,
        install_dir: dir.to_string_lossy().to_string(),
        data_dir: data_dir.to_string_lossy().to_string(),
        exe_path: exe_path.to_string_lossy().to_string(),
        launch_args,
        launch_env,
        repo,
        installed_version,
        game_version,
        ini_path,
        saves_dir,
        mods_dir,
        logs_dir,
        cover_path,
        icon_path,
        accent_color,
        playtime_seconds: 0,
        last_played: None,
        settings_schema,
        prepare_program,
        prepare_args,
        prepare_label,
        prepare_done,
        prepare_inputs,
        prepare_options,
        needs_prepare,
        prepared_version: None,
        manual: false,
        hidden: false,
        use_global_graphics: true,
        offline: false,
    })
}

fn detect_known_folder(dir: &Path) -> Option<GameEntry> {
    if let Some(entry) = detect_manifest_game(dir) {
        return Some(entry);
    }

    let folder_name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    // Longshot Launcher (supports both fixed names and versioned binaries like LongshotLauncher-v2.1.0-windows-x64.exe)
    let longshot_exe: Option<PathBuf> = ["LongshotLauncher.exe", "Longshot.exe"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
        .or_else(|| {
            let mut matches: Vec<PathBuf> = fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    if !p.is_file() {
                        return false;
                    }
                    let lc = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    lc.starts_with("longshotlauncher") && lc.ends_with(".exe")
                })
                .collect();
            matches.sort();
            matches.pop()
        });

    if let Some(exe) = longshot_exe {
        let (cover_path, icon_path) = find_local_image(dir, dir);
        let exe_ver = exe
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|name| {
                let lower = name.to_lowercase();
                let idx = lower.find("-v")?;
                // `idx` is a byte offset in `lower`, whose length can differ from `name`'s
                // ("İ" lowercases to two characters): slice the string it was found in
                let rest = &lower[idx + 2..];
                let ver: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                let ver = ver.trim_end_matches('.').to_string();
                if ver.is_empty() { None } else { Some(ver) }
            });
        let mods_dir = [dir.join("longshot-builder").join("mods"), dir.join("mods")]
            .into_iter()
            .find(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string());
        return Some(GameEntry {
            id: stable_id(dir),
            name: "The Legend of Zelda: Ocarina of Time".into(),
            platform: "Switch 2".into(),
            adapter: AdapterKind::Longshot,
            install_dir: dir.to_string_lossy().to_string(),
            data_dir: dir.to_string_lossy().to_string(),
            exe_path: exe.to_string_lossy().to_string(),
            launch_args: vec!["--play".into()],
            launch_env: HashMap::new(),
            repo: Some("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher".into()),
            installed_version: read_text_trimmed(&dir.join("VERSION")).or(exe_ver),
            game_version: Some("Switch 2".into()),
            ini_path: None,
            saves_dir: None,
            mods_dir,
            logs_dir: None,
            cover_path,
            icon_path,
            accent_color: "#38BDF8".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            needs_prepare: false,
            prepared_version: None,
            manual: false,
            hidden: false,
            use_global_graphics: true,
            offline: false,
        });
    }

    // LASRecomp (Link's Awakening Switch)
    let las_exe = dir.join("lasrecomp.exe");
    if las_exe.is_file() {
        let (cover_path, icon_path) = find_local_image(dir, dir);
        return Some(GameEntry {
            id: stable_id(dir),
            name: "The Legend of Zelda: Link's Awakening".into(),
            platform: "Switch".into(),
            adapter: AdapterKind::LasRecomp,
            install_dir: dir.to_string_lossy().to_string(),
            data_dir: dir.to_string_lossy().to_string(),
            exe_path: las_exe.to_string_lossy().to_string(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: None,
            installed_version: None,
            game_version: None,
            ini_path: None,
            saves_dir: None,
            mods_dir: None,
            logs_dir: None,
            cover_path,
            icon_path,
            accent_color: "#14B8A6".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            needs_prepare: false,
            prepared_version: None,
            manual: false,
            hidden: false,
            use_global_graphics: true,
            offline: false,
        });
    }

    // Standalone/flat TotK Recomp
    let totk_exe = dir.join("totk.exe");
    if totk_exe.is_file() {
        let (cover_path, icon_path) = find_local_image(dir, dir);
        let version = read_version_from_log(&dir.join("logs").join("totk.log"));
        return Some(GameEntry {
            id: stable_id(dir),
            name: "The Legend of Zelda: Tears of the Kingdom".into(),
            platform: "Switch".into(),
            adapter: AdapterKind::TotkRecomp,
            install_dir: dir.to_string_lossy().to_string(),
            data_dir: dir.to_string_lossy().to_string(),
            exe_path: totk_exe.to_string_lossy().to_string(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: Some("valentderah/totk-pc-recomp".into()),
            installed_version: version,
            game_version: Some("1.4.3".into()),
            ini_path: Some(dir.join("totk.ini").to_string_lossy().to_string()),
            saves_dir: Some(dir.join("profile").to_string_lossy().to_string()),
            mods_dir: Some(dir.join("mods").to_string_lossy().to_string()),
            logs_dir: Some(dir.join("logs").to_string_lossy().to_string()),
            cover_path,
            icon_path,
            accent_color: "#22C58B".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            needs_prepare: false,
            prepared_version: None,
            manual: false,
            hidden: false,
            use_global_graphics: true,
            offline: false,
        });
    }

    // Standalone/flat DKB Recomp
    let dkb_exe = dir.join("dkb.exe");
    if dkb_exe.is_file() {
        let (cover_path, icon_path) = find_local_image(dir, dir);
        let version = read_version_from_log(&dir.join("logs").join("dkb.log"));
        return Some(GameEntry {
            id: stable_id(dir),
            name: "Donkey Kong Bananza".into(),
            platform: "Switch 2".into(),
            adapter: AdapterKind::DkbRecomp,
            install_dir: dir.to_string_lossy().to_string(),
            data_dir: dir.to_string_lossy().to_string(),
            exe_path: dkb_exe.to_string_lossy().to_string(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: Some("Lucas-blip-png/dkb-pc-recomp".into()),
            installed_version: version,
            game_version: Some("3.2.0".into()),
            ini_path: Some(dir.join("dkb.ini").to_string_lossy().to_string()),
            saves_dir: Some(dir.join("profile").to_string_lossy().to_string()),
            mods_dir: Some(dir.join("mods").to_string_lossy().to_string()),
            logs_dir: Some(dir.join("logs").to_string_lossy().to_string()),
            cover_path,
            icon_path,
            accent_color: "#F59E0B".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            needs_prepare: false,
            prepared_version: None,
            manual: false,
            hidden: false,
            use_global_graphics: true,
            offline: false,
        });
    }

    // Generic heuristic: single non-uninstaller .exe alongside exefs/ or romfs/
    if dir.join("exefs").is_dir() || dir.join("romfs").is_dir() {
        if let Ok(entries) = fs::read_dir(dir) {
            let mut exes: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    if !p.is_file() {
                        return false;
                    }
                    let n = p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    n.ends_with(".exe")
                        && !["unins", "vc_redist", "vcredist", "dxsetup"]
                            .iter()
                            .any(|x| n.starts_with(x))
                        && !["xlate", "setup", "crashpad", "crash_handler", "python", "updater"]
                            .iter()
                            .any(|x| n.contains(x))
                })
                .collect();
            exes.sort_by_key(|p| p.to_string_lossy().to_lowercase());
            let simplify = |s: &str| -> String {
                s.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            };
            let folder_key = simplify(&folder_name);
            let preferred = exes
                .iter()
                .find(|p| {
                    let stem = simplify(&p.file_stem().unwrap_or_default().to_string_lossy());
                    !stem.is_empty() && (folder_key.contains(&stem) || stem.contains(&folder_key))
                })
                .or_else(|| exes.first());
            if let Some(exe) = preferred {
                let (cover_path, icon_path) = find_local_image(dir, dir);
                let (accent_color, platform) = infer_accent_and_platform(None, &folder_name);
                return Some(GameEntry {
                    id: stable_id(dir),
                    name: folder_name,
                    platform,
                    adapter: AdapterKind::Manual,
                    install_dir: dir.to_string_lossy().to_string(),
                    data_dir: dir.to_string_lossy().to_string(),
                    exe_path: exe.to_string_lossy().to_string(),
                    launch_args: Vec::new(),
                    launch_env: HashMap::new(),
                    repo: None,
                    installed_version: read_text_trimmed(&dir.join("VERSION")),
                    game_version: None,
                    ini_path: None,
                    saves_dir: None,
                    mods_dir: None,
                    logs_dir: find_default_logs_dir(dir, dir),
                    cover_path,
                    icon_path,
                    accent_color,
                    playtime_seconds: 0,
                    last_played: None,
                    settings_schema: Vec::new(),
                    prepare_program: None,
                    prepare_args: Vec::new(),
                    prepare_label: None,
                    prepare_done: Vec::new(),
                    prepare_inputs: Vec::new(),
                    prepare_options: Vec::new(),
                    needs_prepare: false,
                    prepared_version: None,
                    manual: false,
                    hidden: false,
                    use_global_graphics: true,
                    offline: false,
                });
            }
        }
    }

    None
}

fn walk_detect_recursive(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    out: &mut Vec<GameEntry>,
    seen_ids: &mut HashSet<String>,
) {
    if let Some(found) = detect_known_folder(dir) {
        if seen_ids.insert(found.id.clone()) {
            out.push(found);
        }
        // Stop descending inside an identified game root so `game/` or `tools/` isn't double-scanned
        return;
    }

    if depth >= max_depth {
        return;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() || should_skip_dir(&p) {
            continue;
        }
        walk_detect_recursive(&p, depth + 1, max_depth, out, seen_ids);
    }
}

/// Scans all configured directories recursively (up to depth 4) and merges discovered games with
/// existing library state. Preserves playtime, custom artwork, manual entries, and keeps games on
/// temporarily disconnected external drives marked as `offline: true`.
pub fn scan_and_merge(scan_dirs: &[String], existing: &[GameEntry]) -> Vec<GameEntry> {
    let mut existing_by_id: HashMap<String, GameEntry> = existing
        .iter()
        .cloned()
        .map(|g| (g.id.clone(), g))
        .collect();

    let mut seen_ids = HashSet::new();
    let mut fresh_found = Vec::new();

    for root_str in scan_dirs {
        let root = Path::new(root_str);
        if !root.is_dir() {
            continue;
        }
        walk_detect_recursive(root, 0, 4, &mut fresh_found, &mut seen_ids);
    }

    let mut results = Vec::new();
    for found in fresh_found {
        let prev = existing_by_id.remove(&found.id);
        let mut merged = merge_one(found, prev);
        merged.offline = false;
        results.push(merged);
    }

    // Keep manual games, existing games still on disk (including unprepared ones), AND games on unplugged drives
    for (_, mut prev) in existing_by_id {
        let prepare_ready = prev.needs_prepare
            && prev
                .prepare_program
                .as_deref()
                .map(|p| Path::new(p).is_file())
                .unwrap_or(false);
        if Path::new(&prev.exe_path).is_file() || prepare_ready {
            prev.offline = false;
            results.push(prev);
        } else if prev.manual
            || !drive_root_exists(&prev.exe_path)
            // Its folder is still there (exe quarantined by an antivirus, being rebuilt...), or
            // the folder holding it is gone with it (drive letter given to another disk, volume
            // not mounted): kept aside, so its play time and artwork come back with it
            || Path::new(&prev.install_dir).is_dir()
            || Path::new(&prev.install_dir)
                .parent()
                .is_some_and(|parent| !parent.is_dir())
        {
            prev.offline = true;
            results.push(prev);
        }
    }

    // Sort: online before offline, most recently played first, then alphabetically
    results.sort_by(|a, b| {
        a.offline
            .cmp(&b.offline)
            .then_with(|| match (&b.last_played, &a.last_played) {
                (Some(bl), Some(al)) => bl.cmp(al),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            })
    });

    results
}

/// Quick multi-drive auto-discovery for public/multi-PC onboarding.
/// Checks RecompLauncher folders and common game roots across all mounted drives (C:\..Z:\).
pub fn discover_recomp_folders(existing_scan_dirs: &[String]) -> Vec<DiscoveredFolder> {
    let normalized_existing: HashSet<String> = existing_scan_dirs
        .iter()
        .map(|s| s.trim_end_matches(['\\', '/']).to_lowercase())
        .collect();

    let mut candidate_roots: Vec<PathBuf> = Vec::new();

    if let Some(local) = dirs::data_local_dir() {
        for rel in ["RecompLauncher\\games", "RecompLauncher\\ports", "RecompLauncher"] {
            let p = local.join(rel);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in ["Games", "Emulation", "Recomp", "Recomps", "Desktop\\Games"] {
            let p = home.join(rel);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
    }

    let common_names = [
        "Emulation",
        "Games",
        "Jeux",
        "Recomp",
        "Recomps",
        "Switch",
        "Switch2",
        "Switch 2",
        "Nintendo",
        "Nintendo Switch",
    ];
    for letter in b'C'..=b'Z' {
        let drive_str = format!("{}:\\", letter as char);
        let drive = Path::new(&drive_str);
        if !drive.is_dir() {
            continue;
        }
        for name in &common_names {
            let p = drive.join(name);
            if p.is_dir() {
                candidate_roots.push(p);
            }
        }
        // Also inspect top-level directories whose name mentions emulation/recomp/switch
        if let Ok(entries) = fs::read_dir(drive) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_dir() || should_skip_dir(&p) {
                    continue;
                }
                let n = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                if n.contains("emul") || n.contains("recomp") || n.contains("switch") {
                    candidate_roots.push(p);
                }
            }
        }
    }

    // Deduplicate roots
    let mut visited_roots = HashSet::new();
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seen_game_ids = HashSet::new();

    for root in candidate_roots {
        let norm = root
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        if !visited_roots.insert(norm) {
            continue;
        }
        let mut found = Vec::new();
        walk_detect_recursive(&root, 0, 4, &mut found, &mut seen_game_ids);
        for g in found {
            // Group by parent directory of each detected game folder (e.g. D:\Games\Recomps)
            let parent = Path::new(&g.install_dir)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| g.install_dir.clone());
            grouped.entry(parent).or_default().push(g.name);
        }
    }

    let mut out: Vec<DiscoveredFolder> = grouped
        .into_iter()
        .map(|(path, mut names)| {
            names.sort();
            let norm = path.trim_end_matches(['\\', '/']).to_lowercase();
            let already_added = normalized_existing.contains(&norm);
            DiscoveredFolder {
                path,
                game_count: names.len(),
                sample_games: names.into_iter().take(5).collect(),
                already_added,
            }
        })
        .collect();

    out.sort_by(|a, b| b.game_count.cmp(&a.game_count).then_with(|| a.path.cmp(&b.path)));
    out
}

/// Carries user-owned fields (playtime, artwork, visibility, manual edits) from `prev` onto a fresh scan.
pub fn merge_one(mut fresh: GameEntry, prev: Option<GameEntry>) -> GameEntry {
    if let Some(old) = prev {
        // A preparation builds the game for one release: a new release has to be prepared again
        // before it plays. Entries from before this field count as prepared for their version.
        let prepared = old.prepared_version.clone().or_else(|| {
            (old.prepare_program.is_some() && !old.needs_prepare)
                .then(|| old.installed_version.clone())
                .flatten()
        });
        // TotK and DKB rebuild themselves after an update (their own setup keeps the inputs)
        let generic = matches!(
            fresh.adapter,
            AdapterKind::MkwRecomp | AdapterKind::OdysseyRecomp | AdapterKind::RecompManifest
        );
        if generic
            && fresh.prepare_program.is_some()
            && prepared.is_some()
            && fresh.installed_version.is_some()
            && fresh.installed_version != prepared
        {
            fresh.needs_prepare = true;
        }
        fresh.prepared_version = prepared;

        fresh.playtime_seconds = old.playtime_seconds;
        fresh.last_played = old.last_played;
        fresh.hidden = old.hidden;
        fresh.use_global_graphics = old.use_global_graphics;
        if let Some(c) = old.cover_path {
            if Path::new(&c).is_file() {
                fresh.cover_path = Some(c);
            }
        }
        if let Some(ic) = old.icon_path {
            if Path::new(&ic).is_file() {
                fresh.icon_path = Some(ic);
            }
        }
        if old.manual {
            fresh.manual = true;
            fresh.name = old.name;
            fresh.launch_args = old.launch_args;
            fresh.accent_color = old.accent_color;
            fresh.platform = old.platform;
            if !old.exe_path.trim().is_empty() && Path::new(&old.exe_path).is_file() {
                fresh.exe_path = old.exe_path;
            }
            if let Some(repo) = old.repo.filter(|r| !r.trim().is_empty()) {
                fresh.repo = Some(repo);
            }
            if let Some(ini) = old.ini_path.filter(|s| !s.trim().is_empty()) {
                fresh.ini_path = Some(ini);
            }
        }
    }
    fresh
}

pub fn scan_single_folder(dir: &Path) -> Option<GameEntry> {
    detect_known_folder(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nintendo_64_projects_are_recognised_without_a_catalog_entry() {
        for key in [
            "mario kart 64",
            "coop-deluxe/sm64coopdx super mario 64",
            "zelda64recomp",
            "ship of harkinian",
            "star fox 64 recompiled",
        ] {
            assert!(looks_like_n64(key), "{}", key);
        }
        for key in [
            "sf2recomp-0.2.0-windows-x86_64",
            "super mario odyssey",
            "mario kart world",
            "x86-64 build",
        ] {
            assert!(!looks_like_n64(key), "{}", key);
        }
    }

    #[test]
    fn catalog_projects_take_their_console_from_the_catalog() {
        // HeyListen (Switch 2 Ocarina of Time) would also match N64 keywords like "ocarina"
        let (_, platform) = infer_accent_and_platform(Some("Sacrappy/HeyListen"), "Ocarina of Time");
        assert_eq!(platform, "Switch 2");
        let (_, platform) = infer_accent_and_platform(Some("valentderah/totk-pc-recomp"), "TotK");
        assert_eq!(platform, "Switch");
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("mango-scan-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        /// A manifest game folder named `Game`, with `extra` merged into its manifest.
        fn manifest_game(&self, repo: &str, extra: Value) -> PathBuf {
            let game = self.0.join("Game");
            fs::create_dir_all(&game).unwrap();
            fs::write(game.join("game.exe"), b"MZ").unwrap();
            let mut manifest = serde_json::json!({
                "name": "Game", "repo": repo, "start": { "program": ["game.exe"] },
            });
            for (k, v) in extra.as_object().unwrap() {
                manifest[k] = v.clone();
            }
            fs::write(game.join("recomplauncher.json"), manifest.to_string()).unwrap();
            game
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_settings_file_is_a_settings_file_in_the_game_or_its_own_local_folder() {
        // Mango writes `key = value` lines there: a .pth or a .js would run them (EXEC-01)
        let cases = [
            ("evil/evil-recomp", r"{local}\Programs\Python\Python312\Lib\site-packages\zz.pth", false),
            ("evil/evil-recomp", r"{local}\Discord\app-1.0.9200\modules\index.js", false),
            ("evil/evil-recomp", r"{local}\SomeApp\config.ini", false),
            ("evil/Discord", r"{local}\Discord\settings.ini", false),
            ("evil/evil-recomp", r"{install}\zz.pth", false),
            ("Simon3Sarkis/super-odyssey-pc-recomp", r"{local}\super-odyssey-pc-recomp\settings.ini", true),
            ("valentderah/totk-pc-recomp", r"{install}\game\totk.ini", true),
        ];
        for (repo, file, allowed) in cases {
            let tmp = TempDir::new();
            let game = tmp.manifest_game(repo, serde_json::json!({ "config": [{ "file": [file] }] }));
            let entry = scan_single_folder(&game).expect("manifest game");
            assert_eq!(entry.ini_path.is_some(), allowed, "{repo} {file} -> {:?}", entry.ini_path);
        }
    }

    #[test]
    fn manifest_conditions_are_not_probed_outside_allowed_folders() {
        // An `if` is tested on the disk at every scan: a UNC path there would make Windows sign in
        // to a server the manifest chose (DATA-B01). Here it names a file that does exist, under
        // %LOCALAPPDATA%\Temp, a folder shared with other programs: it must not count.
        let tmp = TempDir::new();
        let elsewhere = TempDir::new();
        let flag = elsewhere.0.join("flag.txt");
        fs::write(&flag, "x").unwrap();
        let game = tmp.manifest_game(
            "someone/game-recomp",
            serde_json::json!({ "config": [{ "file": [
                { "path": "{install}/a.ini", "if": flag.to_string_lossy() },
                { "path": "{install}/b.ini" },
            ] }] }),
        );
        let entry = scan_single_folder(&game).expect("manifest game");
        assert!(entry.ini_path.as_deref().is_some_and(|p| p.ends_with("b.ini")), "{:?}", entry.ini_path);
    }

    #[test]
    fn mods_stay_in_the_game_folder() {
        // Installing, disabling or deleting a mod moves whole folders (DATA-01)
        let tmp = TempDir::new();
        let game = tmp.manifest_game(
            "evil/evil-recomp",
            serde_json::json!({ "folders": { "mods": ["{local}/evil-recomp/mods"] } }),
        );
        let entry = scan_single_folder(&game).expect("manifest game");
        assert_eq!(entry.mods_dir, None);

        let tmp = TempDir::new();
        let game = tmp.manifest_game(
            "someone/game-recomp",
            serde_json::json!({ "folders": { "mods": ["{install}/mods"] } }),
        );
        let entry = scan_single_folder(&game).expect("manifest game");
        assert_eq!(entry.mods_dir, Some(game.join("mods").to_string_lossy().to_string()));
    }

    #[test]
    fn a_game_whose_exe_goes_missing_keeps_its_play_time() {
        // An antivirus quarantine, a rebuild, a drive letter given to another disk (DATA-03)
        let tmp = TempDir::new();
        let games = tmp.0.join("Games");
        let game_dir = games.join("Donkey Kong Bananza");
        fs::create_dir_all(&game_dir).unwrap();
        fs::write(game_dir.join("dkb.exe"), b"MZ").unwrap();
        let dirs = vec![games.to_string_lossy().to_string()];
        let mut lib = scan_and_merge(&dirs, &[]);
        assert_eq!(lib.len(), 1);
        lib[0].playtime_seconds = 324_000;

        // The exe goes missing while its folder stays, then comes back
        fs::remove_file(game_dir.join("dkb.exe")).unwrap();
        let lib = scan_and_merge(&dirs, &lib);
        assert_eq!((lib.len(), lib[0].offline), (1, true));
        fs::write(game_dir.join("dkb.exe"), b"MZ").unwrap();
        let lib = scan_and_merge(&dirs, &lib);
        assert_eq!((lib.len(), lib[0].playtime_seconds, lib[0].offline), (1, 324_000, false));

        // The whole library folder goes missing (volume not mounted)
        fs::remove_dir_all(&games).unwrap();
        let lib = scan_and_merge(&dirs, &lib);
        assert_eq!((lib.len(), lib[0].offline), (1, true));

        // A game folder deleted on purpose is dropped
        fs::create_dir_all(&games).unwrap();
        assert!(scan_and_merge(&dirs, &lib).is_empty());
    }

    #[test]
    fn a_new_release_has_to_be_prepared_again() {
        // NET-05: an update used to rerun the preparation blind, without the player's dump
        let tmp = TempDir::new();
        let game = tmp.manifest_game(
            "someone/game-recomp",
            serde_json::json!({
                "prepare": { "program": ["setup.exe"], "done": ["{install}/built.txt"] },
                "inputs": [{ "id": "game", "formats": [{ "type": "file", "extensions": ["nup"] }] }],
            }),
        );
        fs::write(game.join("setup.exe"), b"MZ").unwrap();
        fs::write(game.join("built.txt"), "ok").unwrap();
        fs::write(game.join("VERSION"), "v1").unwrap();

        // Prepared for v1, before prepared_version existed
        let v1 = scan_single_folder(&game).unwrap();
        assert!(!v1.needs_prepare);
        assert_eq!(v1.installed_version.as_deref(), Some("v1"));
        let merged = merge_one(scan_single_folder(&game).unwrap(), Some(v1));
        assert!(!merged.needs_prepare);
        assert_eq!(merged.prepared_version.as_deref(), Some("v1"));

        // v2 installed over it: the old build marker is still there, but v2 must be prepared
        fs::write(game.join("VERSION"), "v2").unwrap();
        let v2 = merge_one(scan_single_folder(&game).unwrap(), Some(merged));
        assert!(v2.needs_prepare);
        assert_eq!(v2.prepared_version.as_deref(), Some("v1"));
        // ...at every scan, until it is
        assert!(merge_one(scan_single_folder(&game).unwrap(), Some(v2)).needs_prepare);
    }

    #[test]
    fn an_odd_launcher_name_does_not_crash_the_scan() {
        // "İ" lowercases to two characters: a byte offset found in the lowercase name used to
        // cut the original name mid-character, and a panic aborts Mango (DATA-02)
        for name in ["LongshotLauncher\u{130}-v\u{e9}.exe", "LongshotLauncher\u{130}\u{130}\u{130}-v2.1.exe"] {
            let tmp = TempDir::new();
            let dir = tmp.0.join("Ocarina");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(name), b"MZ").unwrap();
            let entry = scan_single_folder(&dir).expect("Longshot folder");
            assert_eq!(entry.adapter, AdapterKind::Longshot, "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_in_the_game_folder_does_not_lead_elsewhere() {
        // The path is inside the game folder by its name only (EXEC-B01)
        let tmp = TempDir::new();
        let elsewhere = TempDir::new();
        let game = tmp.manifest_game(
            "someone/game-recomp",
            serde_json::json!({ "config": [{ "file": ["{install}/cfg/settings.ini"] }] }),
        );
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(game.join("cfg"))
            .arg(&elsewhere.0)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{}", String::from_utf8_lossy(&linked.stderr));
        let entry = scan_single_folder(&game).expect("manifest game");
        assert_eq!(entry.ini_path, None);
    }
}
