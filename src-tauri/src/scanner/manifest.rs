//! Games described by a recomplauncher.json manifest.

use super::*;
use crate::system::{is_program, starts};

pub(super) fn find_default_logs_dir(dir: &Path, data: &Path) -> Option<String> {
    for cand in [data.join("logs"), dir.join("logs")] {
        if cand.is_dir() {
            return Some(cand.to_string_lossy().to_string());
        }
    }
    None
}

/// The values a manifest sets. One that is no text, number nor switch (`null`, a list) is none.
fn values_set(set: Option<&Value>) -> HashMap<String, String> {
    let text = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        _ => None,
    };
    let pairs = set.and_then(Value::as_object).into_iter().flatten();
    pairs.filter_map(|(name, value)| Some((name.clone(), text(value)?))).collect()
}

/// The settings files a manifest names, in its order: how its settings call each (`id`), and where it is, when
/// Mango can write in it: `key = value` lines, never a script or a .pth.
type SettingsFiles = Vec<(Option<String>, Option<String>)>;

pub(super) fn parse_settings_schema(manifest: &Value, files: &SettingsFiles) -> Vec<SettingDef> {
    let mut out = Vec::new();
    let Some(arr) = manifest.get("settings").and_then(|v| v.as_array()) else {
        return out;
    };
    for s in arr {
        let Some(id) = s.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        // In the game's main file, or in the one it names: never written in another (REC-11)
        let named = s.get("in").and_then(Value::as_str);
        let place = named.map_or(Some(0), |name| files.iter().position(|(id, _)| id.as_deref() == Some(name)));
        let file = match place {
            Some(0) => None,
            Some(other) if files[other].1.is_some() => files[other].1.clone(),
            _ => continue,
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
                let set = values_set(ch.get("set"));
                // One that sets nothing would show as chosen whatever the file says
                if !set.is_empty() {
                    choices.push(SettingChoice { label: ch_label, set });
                }
            }
        }

        let defaults = values_set(s.get("defaults"));

        if !choices.is_empty() {
            out.push(SettingDef {
                id: id.to_string(),
                label,
                group,
                help,
                choices,
                defaults,
                file,
            });
        }
    }
    out
}

pub(super) fn find_local_image(dir: &Path, data: &Path) -> (Option<String>, Option<String>) {
    let mut cover: Option<String> = None;
    let mut icon: Option<String> = None;

    let search_dirs = [dir, data, &dir.join("runtime")];
    for d in search_dirs {
        if let Ok(entries) = fs::read_dir(d) {
            for entry in entries.flatten() {
                let p = entry.path();
                let safe_file = fs::symlink_metadata(&p)
                    .map(|m| m.is_file() && !m.file_type().is_symlink())
                    .unwrap_or(false);
                if !safe_file || !crate::guards::stays_in_root_on_disk(&p, d) {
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

/// Largest manifest or `*-install.json` a scan reads: a few kilobytes in every real project.
pub(crate) const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Largest `VERSION` or `data-folder.txt`, and how much of a log is read for its version.
pub(super) const MAX_SMALL_TEXT_BYTES: u64 = 64 * 1024;

/// A text file of a scanned folder, read at every scan: one bigger than `max` is not what its
/// name says, and is left unread instead of being read whole each time (DATA-B04).
pub(crate) fn read_text_capped(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > max {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn read_text_trimmed(path: &Path) -> Option<String> {
    read_text_capped(path, MAX_SMALL_TEXT_BYTES)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The version a project's file gives: its whole text most of the time, else the first word of it that is
/// one. Wind Waker HD's goes "Wind Waker HD native PC port v0.6.2 (windows-x86_64)", then says what the
/// package is.
pub(super) fn read_version(path: &Path) -> Option<String> {
    let text = read_text_trimmed(path)?;
    if !text.contains(char::is_whitespace) {
        return Some(text);
    }
    let word = text.split_whitespace().map(|word| word.trim_matches(|c: char| !c.is_ascii_alphanumeric())).find(|word| {
        let number = word.trim_start_matches(['v', 'V']);
        number.starts_with(|c: char| c.is_ascii_digit()) && number.contains('.')
    });
    let line = text.lines().next().map(str::trim).filter(|line| line.len() <= 40);
    word.or(line).map(str::to_string)
}

pub(super) fn read_version_from_log(log_path: &Path) -> Option<String> {
    use std::io::Read;
    // Its first lines only: a log grows with every session
    let mut head = Vec::new();
    fs::File::open(log_path)
        .ok()?
        .take(MAX_SMALL_TEXT_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    let text = String::from_utf8_lossy(&head);
    for line in text.lines().take(25) {
        if let Some(idx) = line.find("version:") {
            let rest = line[idx + 8..].trim();
            return Some(rest.to_string());
        }
    }
    None
}

/// Where a program the manifest names is. A Linux project names its AppImage without the version
/// its file may carry (`HeyListen.AppImage` for `HeyListen-v0.4.4-Linux-x64.AppImage`): when it is
/// not there, the AppImage of the game folder is meant, if there is only one.
fn manifest_program(raw: &str, dir: &Path, data: &Path, repo: Option<&str>) -> Option<PathBuf> {
    let named = resolve_manifest_path(raw, dir, data, repo)?;
    let is_appimage = |p: &Path| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"));
    if cfg!(windows) || named.is_file() || !is_appimage(&named) {
        return Some(named);
    }
    let there = fs::read_dir(named.parent()?).ok()?.flatten().map(|e| e.path());
    let mut there = there.filter(|p| is_appimage(p) && p.is_file());
    match (there.next(), there.next()) {
        (Some(only), None) => Some(only),
        _ => Some(named),
    }
}

/// The disc codes of an input's `check.ids`, a GameCube's or a Wii's game ("GZ2P01", or "GZ2P" for every
/// maker): a title ID of the Switch's is none.
fn disc_ids_of(item: &Value) -> Vec<String> {
    let ids = item.get("check").and_then(|check| check.get("ids")).and_then(Value::as_array);
    let codes = ids.into_iter().flatten().filter_map(Value::as_str);
    codes
        .filter(|code| (4..=6).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_ascii_uppercase)
        .take(16)
        .collect()
}

/// An input that some formats of another one require, and others do without (`requires`), is optional
/// until such a file is chosen: the keys of an encrypted Wii U image, which an archive needs none of.
fn ask_when_needed(manifest: &Value, inputs: &mut [PrepareInputSpec]) {
    let list = |value: &Value, key: &str| value.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    for input in list(manifest, "inputs") {
        let (Some(id), formats) = (input.get("id").and_then(Value::as_str), list(&input, "formats")) else {
            continue;
        };
        for spec in inputs.iter_mut().filter(|spec| spec.id != id) {
            let needs = |format: &&Value| list(format, "requires").iter().any(|wanted| wanted.as_str() == Some(&spec.id));
            let (with, without): (Vec<&Value>, Vec<&Value>) = formats.iter().partition(needs);
            if with.is_empty() || without.is_empty() {
                continue;
            }
            let extensions = with.iter().flat_map(|format| list(format, "extensions"));
            let extensions = extensions.filter_map(|e| e.as_str().map(|e| e.trim_start_matches('.').to_lowercase()));
            let extensions = extensions.collect();
            spec.optional = true;
            spec.needed_for.insert(id.to_string(), extensions);
        }
    }
}

pub(super) fn detect_manifest_game(dir: &Path) -> Option<GameEntry> {
    let manifest_path = dir.join("recomplauncher.json");
    let text = read_text_capped(&manifest_path, MAX_MANIFEST_BYTES)?;
    let manifest: Value = serde_json::from_str(&text).ok()?;

    let folder_name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let repo = manifest.get("repo").and_then(|v| v.as_str()).map(|s| {
        // Manifests write a project that is not on GitHub `host/owner/name`
        match s.split('/').collect::<Vec<_>>()[..] {
            [host, _, _] if host.contains('.') && !host.contains(':') => format!("forgejo:{}", s),
            _ => s.to_string(),
        }
    });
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
    if adapter == AdapterKind::TotkRecomp && is_program(&data_dir.join("totk.exe")) {
        exe_path = Some(data_dir.join("totk.exe"));
    } else if adapter == AdapterKind::DkbRecomp && is_program(&data_dir.join("dkb.exe")) {
        exe_path = Some(data_dir.join("dkb.exe"));
    }

    // First declared start program for this system, kept even if it is not built yet
    let mut declared_start: Option<PathBuf> = None;
    if let Some(start) = manifest.get("start") {
        if exe_path.is_none() {
            if let Some(programs) = start.get("program").and_then(|v| v.as_array()) {
                for prog in programs {
                    let Some(p) = prog.as_str() else {
                        continue;
                    };
                    if !starts(p) {
                        continue;
                    }
                    let Some(candidate) = manifest_program(p, dir, &data_dir, repo.as_deref()) else {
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
                        launch_args.push(expand_argument(s, dir, &data_dir));
                    }
                }
            }
        }
        if let Some(env_obj) = start.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env_obj {
                if !crate::guards::is_safe_game_env_key(k) {
                    continue;
                }
                if let Some(vs) = v.as_str() {
                    launch_env.insert(k.clone(), expand_argument(vs, dir, &data_dir));
                }
            }
        }
    }

    // Detect installed version & game version
    let mut installed_version = read_version(&dir.join("VERSION"))
        .or_else(|| read_version(&dir.join("version.txt")))
        .or_else(|| read_version(&dir.join("tools").join("version.txt")))
        .or_else(|| read_version(&data_dir.join("VERSION")))
        .or_else(|| read_version(&data_dir.join("version.txt")));
    let mut game_version: Option<String> = None;

    if let Some(t) = read_text_capped(&data_dir.join("totk-install.json"), MAX_MANIFEST_BYTES) {
        if let Ok(v) = serde_json::from_str::<Value>(&t) {
            if let Some(r) = v.get("release").and_then(|x| x.as_str()) {
                installed_version = Some(r.to_string());
            }
            if let Some(gv) = v.get("version").and_then(|x| x.as_str()) {
                game_version = Some(gv.to_string());
            }
        }
    }
    if let Some(t) = read_text_capped(&data_dir.join("dkb-install.json"), MAX_MANIFEST_BYTES) {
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

    // Its settings files: the first is the game's own, the others hold the settings that name them
    let settings_file = |cfg: &Value| {
        let place = cfg.get("file").and_then(Value::as_array).and_then(|list| resolve_conditional_path(list, dir, &data_dir, repo.as_deref(), false));
        (cfg.get("id").and_then(Value::as_str).map(String::from), place.filter(|p| crate::ini_editor::is_ini_like(Path::new(p))))
    };
    let settings_files: SettingsFiles = manifest.get("config").and_then(Value::as_array).into_iter().flatten().map(settings_file).collect();
    let ini_path = settings_files.first().and_then(|(_, path)| path.clone());

    // Saves / Mods / Logs folders. N64 ports keep their saves in `{local}\<their program>`, whatever
    // their repository is called (TurokRecompiled.exe, n64hub/turok-recomp): taken once it is there,
    // and for the saves alone, which Mango only copies, and puts back when asked
    let program = exe_path.as_deref().or(declared_start.as_deref()).and_then(Path::file_stem);
    let saves_in = |list: &Vec<Value>| -> Option<(String, Vec<String>)> {
        let place = |owner: Option<&str>| resolve_conditional_path(list, dir, &data_dir, owner, true);
        let there = |p: &String| Path::new(p).is_dir();
        let (primary, owner) = place(repo.as_deref())
            .filter(there)
            .map(|p| (p, repo.as_deref()))
            .or_else(|| {
                let prog = program.and_then(|s| s.to_str());
                place(prog).filter(there).map(|p| (p, prog))
            })
            .or_else(|| place(repo.as_deref()).map(|p| (p, repo.as_deref())))?;
        let extras = resolve_sibling_saves(list, dir, &data_dir, owner, &primary);
        Some((primary, extras))
    };
    let (saves_dir, extra_saves_paths) = manifest
        .get("saves")
        .and_then(|v| v.as_array())
        .and_then(saves_in)
        .or_else(|| {
            manifest
                .get("folders")
                .and_then(|f| f.get("saves"))
                .and_then(|v| v.as_array())
                .and_then(saves_in)
        })
        .map(|(primary, extras)| (Some(primary), extras))
        .unwrap_or((None, Vec::new()));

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
                .filter(|s| starts(s))
                .filter_map(|s| manifest_program(s, dir, &data_dir, repo.as_deref()))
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
                .map(|s| expand_argument(s, dir, &data_dir))
                .collect()
        })
        .unwrap_or_default();

    let prepare_label = manifest
        .get("prepare")
        .and_then(|p| p.get("label"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Like `start.env` for the game: where the prepare program keeps its tools, caches...
    let prepare_env: HashMap<String, String> = manifest
        .get("prepare")
        .and_then(|p| p.get("env"))
        .and_then(|v| v.as_object())
        .map(|env| {
            env.iter()
                .filter(|(k, _)| crate::guards::is_safe_game_env_key(k))
                .filter_map(|(k, v)| Some((k.clone(), expand_argument(v.as_str()?, dir, &data_dir))))
                .collect()
        })
        .unwrap_or_default();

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
                needed_for: BTreeMap::new(),
                // Only an engine Mango knows, one that lays out what this input is needed for
                copy_kept: false,
                spared_by: item.get("spared_by").and_then(|v| v.as_str()).filter(|e| *e == "dolphin").map(String::from),
                disc_ids: disc_ids_of(item),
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
            needed_for: BTreeMap::new(),
            copy_kept: false,
            spared_by: None,
            disc_ids: Vec::new(),
        });
    }

    ask_when_needed(&manifest, &mut prepare_inputs);

    // Parse optional prepare flags (DLSS, FSR 4, telemetry, etc.), those of this system only
    let mut prepare_options: Vec<PrepareOptionSpec> = Vec::new();
    if let Some(opts) = manifest
        .get("prepare")
        .and_then(|p| p.get("options"))
        .and_then(|v| v.as_array())
    {
        for opt in opts {
            if let Some(os_arr) = opt.get("os").and_then(|v| v.as_array()) {
                let here = |v: &Value| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(crate::system::NAME));
                if !os_arr.iter().any(here) {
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
            let listed = |key: &str| -> Vec<String> {
                opt.get(key)
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str())
                            .map(|s| expand_argument(s, dir, &data_dir))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (args, off_args) = (listed("args"), listed("off"));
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
                off_args,
                default_checked,
                gpu,
            });
        }
    }

    // Whether the game still needs its first preparation
    let plays = built::what_its_builder_plays(&exe_path, prepare_program.as_deref(), &launch_args, &prepare_args, dir, &data_dir);
    let already_built = built::already_built(&adapter, dir, &data_dir, &exe_path, &prepare_done, &plays);
    let needs_prepare = prepare_program.is_some() && !already_built;

    // A builder that keeps what it needs of the dump makes its next release without it: the player
    // may have deleted it since, and the update could not be prepared (R2-EXEC-03)
    let keeps_copy = manifest
        .get("prepare")
        .and_then(|p| p.get("keeps_copy"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if keeps_copy && already_built {
        for input in prepare_inputs.iter_mut().filter(|i| i.role == "game" && !i.optional) {
            (input.optional, input.copy_kept) = (true, true);
        }
    }

    let settings_schema = parse_settings_schema(&manifest, &settings_files);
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
        installed_release_tag: None,
        installed_release_at: None,
        game_version,
        ini_path,
        saves_dir,
        extra_saves_paths,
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
        prepare_env,
        needs_prepare,
        looks_built: already_built,
        prepared_version: None,
        prepare_choice: None,
        last_disc: None,
        manual: false,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
        emulator_overrides: None,
        former_ids: Vec::new(),
    })
}
