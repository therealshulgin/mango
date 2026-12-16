//! Where a manifest may point Mango, and how its path templates ({install}, {data}, {local},
//! {config}) resolve.

use super::*;

/// Returns `false` only when the drive letter or UNC share hosting `path_str` is unreachable.
#[cfg(windows)]
pub(super) fn drive_root_exists(path_str: &str) -> bool {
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

/// Returns `false` only when the external disk hosting `path_str` is not there: its folder goes
/// with it (`/run/media/player/Games`).
#[cfg(not(windows))]
pub(super) fn drive_root_exists(path_str: &str) -> bool {
    crate::drives::mount_folder(Path::new(path_str)).is_none_or(|folder| folder.is_dir())
}

/// Resolves `.` and `..` components without touching the disk.
pub(super) fn normalize_lexical(p: &Path) -> PathBuf {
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

/// How a folder is compared: lexically, without a trailing separator, and whatever its case on
/// Windows, where `Games` and `games` are one folder.
pub(crate) fn path_key(p: &Path) -> String {
    let path = normalize_lexical(p);
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\").trim_end_matches('\\').to_lowercase()
    } else {
        text.trim_end_matches('/').to_string()
    }
}

/// The folder of a game: the one it was added with, else the one its program is in.
pub(crate) fn game_folder(install_dir: &str, exe_path: &str) -> PathBuf {
    match (install_dir.trim(), Path::new(exe_path.trim()).parent()) {
        ("", Some(parent)) => parent.to_path_buf(),
        (dir, _) => PathBuf::from(dir),
    }
}

/// True for a folder a game may have to itself. A program added from Downloads or the desktop
/// shares it with the player's files: no release is laid over them, nor over a whole drive.
pub(crate) fn is_own_folder(dir: &Path) -> bool {
    let shared = [dirs::home_dir(), dirs::desktop_dir(), dirs::download_dir(), dirs::document_dir()];
    dir.is_absolute()
        && dir.file_name().is_some()
        && !shared.iter().flatten().any(|d| path_key(d) == path_key(dir))
}

/// True when `child` lies strictly inside `root` (lexical comparison, as `path_key` makes it).
pub fn path_within(child: &Path, root: &Path) -> bool {
    let c = path_key(child);
    let r = path_key(root);
    !r.is_empty()
        && c.len() > r.len()
        && c.starts_with(&r)
        && c.as_bytes()[r.len()] == std::path::MAIN_SEPARATOR as u8
}

/// First-level folders of `%LOCALAPPDATA%` that belong to Windows or to other programs. A recomp
/// keeps its files in a folder of its own there (`{local}\heylisten\...`), never in one of these.
#[cfg(windows)]
pub(crate) const SHARED_LOCAL_DIRS: &[&str] = &[
    "microsoft", "packages", "programs", "temp", "google", "mozilla", "discord", "nvidia",
    "nvidia corporation", "amd", "intel", "steam", "comms", "connecteddevicesplatform",
    "crashdumps", "d3dscache", "virtualstore", "package cache", "pip", "npm-cache",
    "recomplauncher", "mango", "1password", "bitwarden", "bravesoftware", "docker", "github cli", "githubdesktop",
    "jetbrains", "keepassxc", "obsidian", "opera software", "rclone", "slack", "vivaldi",
    // Junctions Windows leaves there, to `%LOCALAPPDATA%` itself and to its own folders
    "application data", "history", "temporary internet files",
];

/// First-level folders of `~/.local/share` and `~/.config` that belong to the desktop or to other
/// programs (lowercase): what some hold is started with the session, or by a terminal.
#[cfg(not(windows))]
pub(crate) const SHARED_LOCAL_DIRS: &[&str] = &[
    "applications", "autostart", "autostart-scripts", "bash-completion", "chromium", "containers", "dbus-1",
    "dconf", "discord", "environment.d", "evolution", "fish", "flatpak", "fontconfig", "fonts", "gnome-shell",
    "google-chrome", "gtk-2.0", "gtk-3.0", "gtk-4.0", "gvfs-metadata", "heroic", "hypr", "i3", "icons", "ibus",
    "1password", "bitwarden", "bravesoftware", "code", "docker", "gh", "git", "github desktop", "jetbrains",
    "kde", "kdedefaults", "keepassxc", "keyrings", "kio", "knewstuff3", "konsole", "kwalletd", "kwin", "lutris", "mango",
    "mangohud", "menus", "mime", "mozilla", "nautilus", "nautilus-python", "nvim", "obsidian", "pipewire", "plasma",
    "plasma-workspace", "pulse", "rclone", "recomplauncher", "slack", "steam", "sway", "systemd", "themes", "trash", "vim",
    "vulkan", "waybar", "wireplumber", "xdg-desktop-portal", "xorg", "zsh",
];

/// Where programs keep their files in the player's home: `%LOCALAPPDATA%`, or `~/.local/share`
/// and `~/.config`, which a manifest calls `{local}` and `{config}`.
fn app_roots() -> Vec<PathBuf> {
    let config = if cfg!(windows) { None } else { dirs::config_dir() };
    dirs::data_local_dir().into_iter().chain(config).collect()
}

/// The folder of `app_roots` `path` lies in and the first one below it, if any. Its name is in
/// lowercase on Windows.
pub(super) fn local_app_folder(path: &Path) -> Option<(PathBuf, String)> {
    let root = app_roots().into_iter().find(|root| path_within(path, root))?;
    // `path_within` checked that the key goes on after the root with a separator
    let (key, start) = (path_key(path), path_key(&root).len() + 1);
    let first = key[start..].split(std::path::MAIN_SEPARATOR).next().unwrap_or("").to_string();
    Some((root, first))
}

fn is_shared(first: &str) -> bool {
    SHARED_LOCAL_DIRS.contains(&first.to_lowercase().as_str())
}

/// True when a path stays inside the game folder, or inside a folder of `%LOCALAPPDATA%` that is
/// not one of Windows' or another program's. Second barrier before running a prepare program:
/// the scanner itself only keeps what `is_allowed_manifest_path` accepts.
pub fn is_allowed_game_path(path: &Path, install: &Path) -> bool {
    path_within(path, install) || local_app_folder(path).is_some_and(|(_, first)| !is_shared(&first))
}

/// Where a manifest may point Mango: inside the game folder, or inside the project's own
/// `%LOCALAPPDATA%` folder, named after its repository (`{local}\heylisten` for
/// Sacrappy/HeyListen), never a folder shared with Windows or other programs. The real location is
/// checked on the disk too, so a junction or a symbolic link cannot lead anywhere else.
pub(super) fn is_allowed_manifest_path(path: &Path, install: &Path, repo: Option<&str>) -> bool {
    if path_within(path, install) {
        return stays_in_root_on_disk(path, install);
    }
    let Some((local, first)) = local_app_folder(path) else {
        return false;
    };
    let project = repo.and_then(|r| r.rsplit('/').next()).map(str::trim);
    project.is_some_and(|project| project.to_lowercase() == first.to_lowercase())
        && crate::catalog::is_safe_folder_name(&first)
        && !is_shared(&first)
        && is_itself_on_disk(&local, &first)
        && stays_in_root_on_disk(path, &local.join(&first))
}

/// False when `local\first` is another name of another folder of `local`: a junction back to it, or
/// a short name (`MICROS~1`) standing for a long one. A folder the player moved to another drive,
/// with a junction in its place, is still the project's own.
pub(super) fn is_itself_on_disk(local: &Path, first: &str) -> bool {
    let (Some(real), Ok(real_local)) =
        (crate::guards::resolve_canonical_or_missing(&local.join(first)), fs::canonicalize(local))
    else {
        return false;
    };
    real.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase() == first.to_lowercase())
        || !crate::guards::path_starts_with_ci(&real, &real_local)
}

/// Lexical checks cannot see junctions or symbolic links: the real location must stay in `root`.
pub(super) fn stays_in_root_on_disk(path: &Path, root: &Path) -> bool {
    match (crate::guards::resolve_canonical_or_missing(path), fs::canonicalize(root)) {
        (Some(real), Ok(real_root)) => crate::guards::path_starts_with_ci(&real, &real_root),
        // The root does not exist yet: nothing below it can lead anywhere else
        (Some(_), Err(_)) => true,
        (None, _) => false,
    }
}

/// A manifest's argument or variable: a path when it names a folder or a file of the player's, else
/// what its author wrote (`/S`, an address).
pub(super) fn expand_argument(raw: &str, install: &Path, data: &Path) -> String {
    if raw.contains('{') {
        expand_template(raw, install, data)
    } else {
        raw.to_string()
    }
}

/// A manifest's path, its separators as this system writes them.
pub(super) fn expand_template(raw: &str, install: &Path, data: &Path) -> String {
    let other = if cfg!(windows) { '/' } else { '\\' };
    fill_templates(raw, install, data).replace(other, std::path::MAIN_SEPARATOR_STR)
}

/// The folders a manifest names by a template: `{local}` and `{config}` are the player's
/// `%LOCALAPPDATA%` and `%APPDATA%`, or `~/.local/share` and `~/.config`.
pub(crate) fn fill_templates(raw: &str, install: &Path, data: &Path) -> String {
    let known = |dir: Option<PathBuf>| {
        dir.unwrap_or_else(|| PathBuf::from(".")).to_string_lossy().to_string()
    };
    raw.replace("{install}", &install.to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
        .replace("{local}", &known(dirs::data_local_dir()))
        .replace("{config}", &known(dirs::config_dir()))
}

/// Expands a manifest path template and anchors relative results to the install folder.
pub(super) fn anchor_path(raw: &str, install: &Path, data: &Path) -> Option<PathBuf> {
    let expanded = expand_template(raw, install, data);
    if expanded.trim().is_empty() {
        return None;
    }
    let p = PathBuf::from(&expanded);
    let abs = if p.is_absolute() { p } else { install.join(p) };
    Some(normalize_lexical(&abs))
}

/// Like `anchor_path`, but only where a manifest may point Mango (`is_allowed_manifest_path`).
pub(super) fn resolve_manifest_path(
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
pub(super) fn resolve_conditional_path(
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

/// Further save folders or files declared in the manifest's `saves` list that sit right beside
/// `primary` in the same parent folder (e.g. Savage Wind's `save-profiles` and `save_profile.txt`
/// alongside `save`). Alternative locations in other roots (portable vs `%LOCALAPPDATA%`) are
/// never mixed in.
pub(super) fn resolve_sibling_saves(
    list: &[Value],
    install: &Path,
    data: &Path,
    owner: Option<&str>,
    primary: &str,
) -> Vec<String> {
    let primary_path = Path::new(primary);
    let Some(primary_parent) = primary_path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Vec::new();
    };
    let parent_key = path_key(primary_parent);
    let mut seen = HashSet::from([path_key(primary_path)]);
    let mut extras = Vec::new();
    for item in list {
        let candidate = if let Some(s) = item.as_str() {
            resolve_manifest_path(s, install, data, owner)
        } else if let Some(obj) = item.as_object() {
            let cond_ok = match obj.get("if").and_then(|v| v.as_str()) {
                Some(cond) => resolve_manifest_path(cond, install, data, owner)
                    .map(|p| p.exists())
                    .unwrap_or(false),
                None => true,
            };
            if cond_ok {
                obj.get("path")
                    .and_then(|v| v.as_str())
                    .and_then(|s| resolve_manifest_path(s, install, data, owner))
            } else {
                None
            }
        } else {
            None
        };
        let Some(p) = candidate else {
            continue;
        };
        let same_parent = p
            .parent()
            .is_some_and(|par| path_key(par) == parent_key);
        if same_parent
            && !path_within(&p, primary_path)
            && !path_within(primary_path, &p)
            && seen.insert(path_key(&p))
        {
            extras.push(p.to_string_lossy().into_owned());
        }
    }
    extras
}
