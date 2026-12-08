use crate::config::runtimes_dir;
use crate::models::{
    AdapterKind, DllInfo, GameEntry, GameRuntimeStatus, RuntimeDeployResult, RuntimeOverview,
    RuntimeVaultStatus,
};
use std::fs;
use std::path::{Path, PathBuf};

pub const DLL_DLSS: &str = "nvngx_dlss.dll";
pub const DLL_DLSSG: &str = "nvngx_dlssg.dll";
pub const DLL_FSR_LOADER: &str = "amd_fidelityfx_loader_vk.dll";
pub const DLL_FSR_UPSCALER: &str = "amd_fidelityfx_upscaler_vk.dll";
pub const DLL_FSR_FG: &str = "amd_fidelityfx_framegeneration_vk.dll";

/// Reads the Windows PE `VS_FIXEDFILEINFO` file version directly from a `.dll` binary
/// without spawning external processes. Looks for the 4-byte signature `0xFEEF04BD`
/// (`BD 04 EF FE` in little-endian).
pub fn read_pe_file_version(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let sig: [u8; 4] = [0xBD, 0x04, 0xEF, 0xFE];
    // Scan from the end first because `.rsrc` usually sits near the tail of PE binaries
    let pos = bytes
        .windows(4)
        .rposition(|w| w == sig)?;
    if pos + 20 > bytes.len() {
        return None;
    }
    let ms = u32::from_le_bytes([
        bytes[pos + 8],
        bytes[pos + 9],
        bytes[pos + 10],
        bytes[pos + 11],
    ]);
    let ls = u32::from_le_bytes([
        bytes[pos + 12],
        bytes[pos + 13],
        bytes[pos + 14],
        bytes[pos + 15],
    ]);
    let major = (ms >> 16) & 0xFFFF;
    let minor = ms & 0xFFFF;
    let build = (ls >> 16) & 0xFFFF;
    let rev = ls & 0xFFFF;
    if major == 0 && minor == 0 && build == 0 && rev == 0 {
        return None;
    }
    Some(format!("{}.{}.{}.{}", major, minor, build, rev))
}

fn parse_ver_tuple(ver: Option<&str>) -> (u32, u32, u32, u32) {
    let Some(v) = ver else {
        return (0, 0, 0, 0);
    };
    let mut parts = v.split('.').filter_map(|p| p.parse::<u32>().ok());
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

fn inspect_dll(dir: &Path, filename: &str) -> DllInfo {
    let p = dir.join(filename);
    if p.is_file() {
        let size_bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let version = read_pe_file_version(&p);
        DllInfo {
            name: filename.to_string(),
            present: true,
            path: Some(p.to_string_lossy().to_string()),
            version,
            size_bytes,
        }
    } else {
        DllInfo {
            name: filename.to_string(),
            present: false,
            path: None,
            version: None,
            size_bytes: 0,
        }
    }
}

/// Determines the exact target folder where each recomp expects `nvngx_dlss.dll` / FSR DLLs.
pub fn runtime_target_dir(game: &GameEntry) -> PathBuf {
    let is_hookshot = game
        .ini_path
        .as_deref()
        .map(|p| p.to_lowercase().contains("hookshot"))
        .unwrap_or(false)
        || game
            .repo
            .as_deref()
            .map(|r| r.to_lowercase().contains("heylisten"))
            .unwrap_or(false);

    if is_hookshot {
        return PathBuf::from(&game.install_dir)
            .join("HeyListen")
            .join("ngx");
    }

    match game.adapter {
        AdapterKind::TotkRecomp | AdapterKind::DkbRecomp => PathBuf::from(&game.data_dir),
        _ => Path::new(&game.exe_path)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from(&game.data_dir)),
    }
}

fn game_runtime_capabilities(game: &GameEntry) -> (bool, bool, bool) {
    let is_hookshot = game
        .ini_path
        .as_deref()
        .map(|p| p.to_lowercase().contains("hookshot"))
        .unwrap_or(false)
        || game
            .repo
            .as_deref()
            .map(|r| r.to_lowercase().contains("heylisten"))
            .unwrap_or(false);

    match game.adapter {
        AdapterKind::TotkRecomp => (true, false, true),
        AdapterKind::DkbRecomp => (true, true, true),
        AdapterKind::OdysseyRecomp => (true, true, true),
        AdapterKind::MkwRecomp => (true, false, true),
        AdapterKind::Longshot => (true, true, true),
        AdapterKind::LasRecomp => (false, false, false),
        _ if is_hookshot => (true, true, true),
        _ => {
            // Inspect schema to see if DLSS or FSR is mentioned
            let mentions_dlss = game
                .settings_schema
                .iter()
                .any(|s| s.label.to_lowercase().contains("dlss") || s.label.to_lowercase().contains("upscal"));
            (mentions_dlss, false, mentions_dlss)
        }
    }
}

pub fn inspect_game_runtimes(game: &GameEntry) -> GameRuntimeStatus {
    let target = runtime_target_dir(game);
    let target_exists = target.is_dir();
    let (supports_dlss, supports_dlss_fg, supports_fsr4) = game_runtime_capabilities(game);

    // Some recomps also accept DLLs in `ngx/` beside the executable; check target first then fallback
    let dlss = inspect_dll(&target, DLL_DLSS);
    let dlss_fg = inspect_dll(&target, DLL_DLSSG);
    let fsr4 = inspect_dll(&target, DLL_FSR_UPSCALER);

    GameRuntimeStatus {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        platform: game.platform.clone(),
        target_dir: target.to_string_lossy().to_string(),
        target_dir_exists: target_exists,
        supports_dlss,
        supports_dlss_fg,
        supports_fsr4,
        dlss,
        dlss_fg,
        fsr4,
    }
}

pub fn inspect_vault() -> RuntimeVaultStatus {
    let vdir = runtimes_dir();
    RuntimeVaultStatus {
        vault_dir: vdir.to_string_lossy().to_string(),
        dlss: inspect_dll(&vdir, DLL_DLSS),
        dlss_fg: inspect_dll(&vdir, DLL_DLSSG),
        fsr4_loader: inspect_dll(&vdir, DLL_FSR_LOADER),
        fsr4_upscaler: inspect_dll(&vdir, DLL_FSR_UPSCALER),
        fsr4_fg: inspect_dll(&vdir, DLL_FSR_FG),
    }
}

pub fn inspect_overview(games: &[GameEntry]) -> RuntimeOverview {
    let vault = inspect_vault();
    let game_statuses = games
        .iter()
        .filter(|g| !g.hidden && !g.offline)
        .map(inspect_game_runtimes)
        .collect();
    RuntimeOverview {
        vault,
        games: game_statuses,
    }
}

/// Imports a user-selected DLSS or FidelityFX DLL into Mango's shared runtime vault.
pub fn import_dll_to_vault(source_path: &Path) -> Result<DllInfo, String> {
    if !source_path.is_file() {
        return Err("DLL file not found".into());
    }
    let fname = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Invalid filename")?
        .to_lowercase();

    let canonical = match fname.as_str() {
        "nvngx_dlss.dll" => DLL_DLSS,
        "nvngx_dlssg.dll" => DLL_DLSSG,
        "amd_fidelityfx_loader_vk.dll" => DLL_FSR_LOADER,
        "amd_fidelityfx_upscaler_vk.dll" => DLL_FSR_UPSCALER,
        "amd_fidelityfx_framegeneration_vk.dll" => DLL_FSR_FG,
        _ => {
            return Err(format!(
                "Unsupported DLL '{}'. Expected nvngx_dlss.dll, nvngx_dlssg.dll, or amd_fidelityfx_*_vk.dll.",
                fname
            ))
        }
    };

    let dest = runtimes_dir().join(canonical);
    fs::copy(source_path, &dest).map_err(|e| format!("Failed to copy DLL: {}", e))?;
    Ok(inspect_dll(&runtimes_dir(), canonical))
}

/// Harvests the newest available DLSS / DLSS-FG / FSR 4 DLLs from installed games and
/// RecompLauncher's shared cache into Mango's central runtime vault.
pub fn harvest_newest_from_library(games: &[GameEntry]) -> Result<usize, String> {
    let vdir = runtimes_dir();
    let mut search_dirs: Vec<PathBuf> = games
        .iter()
        .filter(|g| !g.hidden && !g.offline)
        .map(runtime_target_dir)
        .filter(|d| d.is_dir())
        .collect();

    if let Some(local) = dirs::data_local_dir() {
        for rel in [
            "RecompLauncher\\shared",
            "RecompLauncher\\shared\\nvidia.dlss",
            "RecompLauncher\\shared\\amd.fsr4",
        ] {
            let p = local.join(rel);
            if p.is_dir() {
                search_dirs.push(p);
            }
        }
    }

    let tracked = [
        DLL_DLSS,
        DLL_DLSSG,
        DLL_FSR_LOADER,
        DLL_FSR_UPSCALER,
        DLL_FSR_FG,
    ];

    let mut copied = 0usize;
    for dll_name in tracked {
        let current_vault = inspect_dll(&vdir, dll_name);
        let mut best_ver = parse_ver_tuple(current_vault.version.as_deref());
        let mut best_size = current_vault.size_bytes;
        let mut best_path: Option<PathBuf> = None;

        for dir in &search_dirs {
            let cand = dir.join(dll_name);
            if !cand.is_file() {
                continue;
            }
            let ver = read_pe_file_version(&cand);
            let ver_tuple = parse_ver_tuple(ver.as_deref());
            let sz = fs::metadata(&cand).map(|m| m.len()).unwrap_or(0);

            let is_better = !current_vault.present && best_path.is_none()
                || ver_tuple > best_ver
                || (ver_tuple == best_ver && ver_tuple == (0, 0, 0, 0) && sz > best_size);

            if is_better {
                best_ver = ver_tuple;
                best_size = sz;
                best_path = Some(cand);
            }
        }

        if let Some(src) = best_path {
            let dst = vdir.join(dll_name);
            if src != dst {
                fs::copy(&src, &dst).map_err(|e| format!("Failed to harvest {}: {}", dll_name, e))?;
                copied += 1;
            }
        }
    }

    Ok(copied)
}

pub fn deploy_to_game(
    game: &GameEntry,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<usize, String> {
    let vdir = runtimes_dir();
    let target = runtime_target_dir(game);
    if !target.is_dir() {
        // For Hookshot/HeyListen, create ngx/ only if parent HeyListen/ already exists
        if let Some(parent) = target.parent() {
            if parent.is_dir() {
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            } else {
                return Ok(0);
            }
        } else {
            return Ok(0);
        }
    }

    let (supports_dlss, supports_dlss_fg, supports_fsr4) = game_runtime_capabilities(game);
    let mut to_copy: Vec<&str> = Vec::new();
    if include_dlss && supports_dlss {
        to_copy.push(DLL_DLSS);
    }
    if include_dlssg && supports_dlss_fg {
        to_copy.push(DLL_DLSSG);
    }
    if include_fsr && supports_fsr4 {
        to_copy.push(DLL_FSR_LOADER);
        to_copy.push(DLL_FSR_UPSCALER);
        to_copy.push(DLL_FSR_FG);
    }

    let mut copied = 0usize;
    for dll in to_copy {
        let src = vdir.join(dll);
        if !src.is_file() {
            continue;
        }
        let dst = target.join(dll);
        fs::copy(&src, &dst).map_err(|e| format!("{} ({}): {}", game.name, dll, e))?;
        copied += 1;
    }

    Ok(copied)
}

pub fn deploy_to_all(
    games: &[GameEntry],
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> RuntimeDeployResult {
    let mut deployed_games = 0usize;
    let mut copied_files = 0usize;
    let mut errors = Vec::new();

    for game in games.iter().filter(|g| !g.hidden && !g.offline) {
        match deploy_to_game(game, include_dlss, include_dlssg, include_fsr) {
            Ok(n) if n > 0 => {
                deployed_games += 1;
                copied_files += n;
            }
            Ok(_) => {}
            Err(e) => errors.push(e),
        }
    }

    RuntimeDeployResult {
        deployed_games,
        copied_files,
        errors,
    }
}
