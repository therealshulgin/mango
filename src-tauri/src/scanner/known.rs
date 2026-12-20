//! Folders recognised without a manifest: Longshot, LASRecomp, flat TotK / DKB builds, a catalog
//! project Mango installed, and the generic exefs / romfs layout.

use super::*;
use crate::system::{is_program, program_name};

/// `LongshotLauncher-v2.1.0-windows-x64.exe`: the version in its name, if it has one.
fn longshot_version(exe: &Path) -> Option<String> {
    let name = exe.file_name()?.to_string_lossy().to_lowercase();
    let rest = &name[name.find("-v")? + 2..];
    let version: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    Some(version.trim_end_matches('.').to_string()).filter(|v| !v.is_empty())
}

/// A folder Mango installed a catalog project into: its marker names the repository, the catalog
/// tells the game, and the program is the one the install chose.
fn detect_installed_project(dir: &Path) -> Option<GameEntry> {
    let repo = read_text_trimmed(&dir.join(crate::updater::INSTALL_MARKER))?;
    let item = crate::catalog::find_by_repo(&repo)?;
    let exe = crate::updater::find_fallback_exe(dir, &[&item.project_name, &item.name])?;
    let (cover_path, icon_path) = find_local_image(dir, dir);
    Some(GameEntry {
        id: stable_id(dir),
        name: item.name,
        platform: item.platform,
        adapter: item.adapter,
        install_dir: dir.to_string_lossy().to_string(),
        data_dir: dir.to_string_lossy().to_string(),
        exe_path: exe.to_string_lossy().to_string(),
        launch_args: Vec::new(),
        launch_env: HashMap::new(),
        repo: Some(item.repo),
        installed_version: read_version(&dir.join("VERSION")),
        installed_release_tag: None,
        installed_release_at: None,
        game_version: None,
        ini_path: None,
        saves_dir: None,
        extra_saves_paths: Vec::new(),
        mods_dir: None,
        logs_dir: find_default_logs_dir(dir, dir),
        cover_path,
        icon_path,
        accent_color: item.accent_color,
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),

        looks_built: false,
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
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

pub(super) fn detect_known_folder(dir: &Path) -> Option<GameEntry> {
    detect_folder(dir, true)
}

/// What a folder tells of itself, by its manifest or a form known here, without Mango's marker.
pub(super) fn detect_described_folder(dir: &Path) -> Option<GameEntry> {
    detect_folder(dir, false)
}

fn detect_folder(dir: &Path, by_marker: bool) -> Option<GameEntry> {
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
        .find(|p| is_program(p))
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
                    lc.starts_with("longshotlauncher") && is_program(p)
                })
                .collect();
            // The newest: each release adds its own beside the others, and 2.10 comes after 2.9
            matches.sort_by_key(|p| {
                let version = longshot_version(p).unwrap_or_default();
                let numbers = version.split('.').filter_map(|n| n.parse::<u64>().ok());
                (numbers.collect::<Vec<_>>(), p.clone())
            });
            matches.pop()
        });

    if let Some(exe) = longshot_exe {
        let (cover_path, icon_path) = find_local_image(dir, dir);
        let exe_ver = longshot_version(&exe);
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
            installed_version: read_version(&dir.join("VERSION")).or(exe_ver),
            installed_release_tag: None,
            installed_release_at: None,
            game_version: Some("Switch 2".into()),
            ini_path: None,
            saves_dir: None,
            extra_saves_paths: Vec::new(),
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

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: HashMap::new(),
            needs_prepare: false,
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
        });
    }

    // LASRecomp (Link's Awakening Switch)
    let las_exe = dir.join(program_name("lasrecomp.exe"));
    if is_program(&las_exe) {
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
            installed_release_tag: None,
            installed_release_at: None,
            game_version: None,
            ini_path: None,
            saves_dir: None,
            extra_saves_paths: Vec::new(),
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

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: HashMap::new(),
            needs_prepare: false,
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
        });
    }

    // Standalone/flat TotK Recomp
    let totk_exe = dir.join(program_name("totk.exe"));
    if is_program(&totk_exe) {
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
            installed_release_tag: None,
            installed_release_at: None,
            game_version: Some("1.4.3".into()),
            ini_path: Some(dir.join("totk.ini").to_string_lossy().to_string()),
            saves_dir: Some(dir.join("profile").to_string_lossy().to_string()),
            extra_saves_paths: Vec::new(),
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

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: HashMap::new(),
            needs_prepare: false,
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
        });
    }

    // Standalone/flat DKB Recomp
    let dkb_exe = dir.join(program_name("dkb.exe"));
    if is_program(&dkb_exe) {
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
            installed_release_tag: None,
            installed_release_at: None,
            game_version: Some("3.2.0".into()),
            ini_path: Some(dir.join("dkb.ini").to_string_lossy().to_string()),
            saves_dir: Some(dir.join("profile").to_string_lossy().to_string()),
            extra_saves_paths: Vec::new(),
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

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: HashMap::new(),
            needs_prepare: false,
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
        });
    }

    // A catalog project Mango installed, with neither a manifest nor a form known above (most N64
    // recomps and ports): a library started anew lost it, though it was on the disk
    if by_marker {
        if let Some(entry) = detect_installed_project(dir) {
            return Some(entry);
        }
    }

    // Generic heuristic: single non-uninstaller program alongside exefs/ or romfs/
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
                    is_program(p)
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
                    installed_version: read_version(&dir.join("VERSION")),
                    installed_release_tag: None,
                    installed_release_at: None,
                    game_version: None,
                    ini_path: None,
                    saves_dir: None,
                    extra_saves_paths: Vec::new(),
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

                    looks_built: false,
                    prepare_inputs: Vec::new(),
                    prepare_options: Vec::new(),
                    prepare_env: HashMap::new(),
                    needs_prepare: false,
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
                });
            }
        }
    }

    None
}
