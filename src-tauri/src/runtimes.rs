use crate::config::runtimes_dir;
use crate::models::{
    AdapterKind, DllInfo, GameEntry, GameRuntimeStatus, RuntimeDeployResult, RuntimeOverview,
    RuntimeVaultStatus,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

mod modified;
pub use self::modified::give_back_originals;
use self::modified::*;

/// Signature checks already made this session, by path, size and modification date.
type SignatureCache = HashMap<(PathBuf, u64, SystemTime), Option<String>>;
static SIGNATURE_CACHE: Mutex<Option<SignatureCache>> = Mutex::new(None);

/// The subject of the valid Authenticode signature `path` carries, if it carries one.
pub fn signer_subject(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let key = (
        path.to_path_buf(),
        meta.len(),
        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    );
    if let Some(known) = SIGNATURE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .get(&key)
    {
        return known.clone();
    }
    let subject = query_signer_subject(path);
    SIGNATURE_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, subject.clone());
    subject
}

/// The parts of a certificate's subject (`CN=NVIDIA Corporation, O=NVIDIA Corporation, C=US`). One that
/// holds a comma is between quotes, where `""` stands for a quote.
fn subject_parts(subject: &str) -> Vec<String> {
    let (mut parts, mut part, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = subject.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => part.extend(chars.next()),
            '"' => quoted = !quoted,
            ',' if !quoted => parts.push(std::mem::take(&mut part).trim().to_string()),
            _ => part.push(c),
        }
    }
    parts.push(part.trim().to_string());
    parts
}

fn subject_has(subject: &Option<String>, wanted: &[&str]) -> bool {
    subject.as_deref().is_some_and(|s| subject_parts(s).iter().any(|part| wanted.contains(&part.as_str())))
}

/// True when `path` carries a valid Authenticode signature whose organisation is NVIDIA or AMD,
/// the only publishers of the DLLs the vault handles: a forged version number cannot pass this.
pub fn is_vendor_signed(path: &Path) -> bool {
    subject_has(
        &signer_subject(path),
        &["O=NVIDIA Corporation", "O=Advanced Micro Devices", "O=Advanced Micro Devices, Inc."],
    )
}

/// True when `path` carries a valid Authenticode signature issued to `common_name`. Asked anew each time,
/// of a program about to run: another one of its size and date may have taken its place since.
pub fn is_signed_by(path: &Path, common_name: &str) -> bool {
    subject_has(&query_signer_subject(path), &[&format!("CN={common_name}")])
}

#[cfg(windows)]
fn query_signer_subject(path: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    // Static script: the path is read from the environment, never spliced into the code
    const SCRIPT: &str = "$s = Get-AuthenticodeSignature -LiteralPath $env:MANGO_DLL; \
        if ($s.Status -eq 'Valid') { [Console]::Out.Write($s.SignerCertificate.Subject) }";
    let out = std::process::Command::new(crate::system::tool("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("MANGO_DLL", path)
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    let subject = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!subject.is_empty()).then_some(subject)
}

#[cfg(not(windows))]
fn query_signer_subject(_path: &Path) -> Option<String> {
    None
}

pub const DLL_DLSS: &str = "nvngx_dlss.dll";
pub const DLL_DLSSG: &str = "nvngx_dlssg.dll";
pub const DLL_FSR_LOADER: &str = "amd_fidelityfx_loader_vk.dll";
pub const DLL_FSR_UPSCALER: &str = "amd_fidelityfx_upscaler_vk.dll";
pub const DLL_FSR_FG: &str = "amd_fidelityfx_framegeneration_vk.dll";

/// Every DLL the vault keeps for the games.
const TRACKED: [&str; 5] = [DLL_DLSS, DLL_DLSSG, DLL_FSR_LOADER, DLL_FSR_UPSCALER, DLL_FSR_FG];

const MAX_RSRC_READ_BYTES: usize = 16 * 1024 * 1024;
const VS_VERSION_INFO_UTF16LE: [u8; 32] = [
    b'V', 0, b'S', 0, b'_', 0, b'V', 0, b'E', 0, b'R', 0, b'S', 0, b'I', 0, b'O', 0, b'N', 0,
    b'_', 0, b'I', 0, b'N', 0, b'F', 0, b'O', 0, 0, 0,
];

/// Validates that `path` starts with a DOS `MZ` header pointing to a valid `PE\0\0` signature.
pub fn is_valid_pe_file(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let file_len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if file_len < 96 {
        return false;
    }
    let mut dos = [0u8; 64];
    if f.read_exact(&mut dos).is_err() || &dos[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F]]) as u64;
    if pe_off.saturating_add(24) > file_len || f.seek(SeekFrom::Start(pe_off)).is_err() {
        return false;
    }
    let mut sig = [0u8; 4];
    f.read_exact(&mut sig).is_ok() && &sig == b"PE\0\0"
}

/// Reads only the `.rsrc` section of a PE binary so 50-150 MB upscaler DLLs are never loaded whole in RAM.
fn read_pe_rsrc_section(path: &Path) -> Option<Vec<u8>> {
    let mut f = fs::File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    if file_len < 96 {
        return None;
    }
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    if &dos[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes([dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F]]) as u64;
    if pe_off.saturating_add(24) > file_len {
        return None;
    }
    f.seek(SeekFrom::Start(pe_off)).ok()?;
    let mut nt_hdr = [0u8; 24];
    f.read_exact(&mut nt_hdr).ok()?;
    if &nt_hdr[0..4] != b"PE\0\0" {
        return None;
    }
    let num_sections = u16::from_le_bytes([nt_hdr[6], nt_hdr[7]]) as usize;
    let opt_hdr_size = u16::from_le_bytes([nt_hdr[20], nt_hdr[21]]) as u64;
    if num_sections == 0 || num_sections > 96 || opt_hdr_size > 4096 {
        return None;
    }
    let sections_off = pe_off.checked_add(24)?.checked_add(opt_hdr_size)?;
    let table_bytes = num_sections.checked_mul(40)?;
    if sections_off.checked_add(table_bytes as u64)? > file_len {
        return None;
    }
    f.seek(SeekFrom::Start(sections_off)).ok()?;
    let mut sec_table = vec![0u8; table_bytes];
    f.read_exact(&mut sec_table).ok()?;

    for chunk in sec_table.as_chunks::<40>().0 {
        let name = &chunk[0..8];
        let trimmed_name = name.split(|&b| b == 0).next().unwrap_or(&[]);
        if trimmed_name != b".rsrc" {
            continue;
        }
        let raw_size = u32::from_le_bytes([chunk[16], chunk[17], chunk[18], chunk[19]]) as usize;
        let raw_ptr = u32::from_le_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]) as u64;
        if raw_size == 0 || raw_ptr >= file_len {
            return None;
        }
        let avail = (file_len - raw_ptr) as usize;
        let to_read = raw_size.min(avail).min(MAX_RSRC_READ_BYTES);
        f.seek(SeekFrom::Start(raw_ptr)).ok()?;
        let mut buf = vec![0u8; to_read];
        f.read_exact(&mut buf).ok()?;
        return Some(buf);
    }
    None
}

/// Reads the Windows PE `VS_FIXEDFILEINFO` file version directly from a `.dll`'s `.rsrc` section
/// without spawning external processes or reading multi-megabyte code/weights sections.
pub fn read_pe_file_version(path: &Path) -> Option<String> {
    let bytes = read_pe_rsrc_section(path)?;
    let sig: [u8; 4] = [0xBD, 0x04, 0xEF, 0xFE];
    let struc_ver: [u8; 4] = [0x00, 0x00, 0x01, 0x00]; // dwStrucVersion == 0x00010000

    // VS_FIXEDFILEINFO is 52 bytes, 4-byte aligned, and immediately preceded by UTF-16LE "VS_VERSION_INFO\0"
    let mut pos = 0usize;
    while pos + 52 <= bytes.len() {
        if bytes[pos..pos + 4] == sig && bytes[pos + 4..pos + 8] == struc_ver {
            let key_window_start = pos.saturating_sub(40);
            let has_key = bytes[key_window_start..pos]
                .windows(VS_VERSION_INFO_UTF16LE.len())
                .any(|w| w == VS_VERSION_INFO_UTF16LE);
            if has_key {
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
                return Some(format!("{}.{}.{}.{}", major, minor, build, rev));
            }
        }
        pos += 4;
    }
    None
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
            modified: false,
        }
    } else {
        DllInfo {
            name: filename.to_string(),
            present: false,
            path: None,
            version: None,
            size_bytes: 0,
            modified: false,
        }
    }
}

fn is_ngx_dir(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.eq_ignore_ascii_case("ngx"))
        .unwrap_or(false)
}

fn inspect_dll_with_fallback(target: &Path, filename: &str) -> DllInfo {
    let primary = inspect_dll(target, filename);
    if primary.present || is_ngx_dir(target) {
        return primary;
    }
    let ngx = target.join("ngx");
    if ngx.is_dir() {
        let fallback = inspect_dll(&ngx, filename);
        if fallback.present {
            return fallback;
        }
    }
    primary
}

fn same_canonical_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

fn copy_dll_safe(src: &Path, dst: &Path) -> Result<(), String> {
    if same_canonical_path(src, dst) {
        return Ok(());
    }
    let parent = dst
        .parent()
        .ok_or_else(|| format!("PATH_INVALID|{}", dst.display()))?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let fname = dst
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "dll".into());
    let tmp = parent.join(format!(".{}.tmp-{}", fname, uuid::Uuid::new_v4()));
    fs::copy(src, &tmp).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(())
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
            // Inspect both settings_schema and prepare_options for upscaler / frame-gen capabilities
            let schema_has = |kw: &str| {
                game.settings_schema.iter().any(|s| {
                    s.id.to_lowercase().contains(kw)
                        || s.label.to_lowercase().contains(kw)
                        || s.choices.iter().any(|c| c.label.to_lowercase().contains(kw))
                })
            };
            let prep_has = |kw: &str| {
                game.prepare_options.iter().any(|o| {
                    o.id.to_lowercase().contains(kw)
                        || o.label.to_lowercase().contains(kw)
                        || o.args.iter().any(|a| a.to_lowercase().contains(kw))
                })
            };
            let has = |kw: &str| schema_has(kw) || prep_has(kw);
            let dlss = has("dlss") || has("upscal");
            let dlss_fg = has("dlssg") || has("frame_gen") || has("frame gen") || has("framegen");
            let fsr4 = has("fsr") || has("upscal");
            (dlss, dlss_fg, fsr4)
        }
    }
}

pub fn inspect_game_runtimes(game: &GameEntry) -> GameRuntimeStatus {
    let target = runtime_target_dir(game);
    let target_exists = target.is_dir();
    let (supports_dlss, supports_dlss_fg, supports_fsr4) = game_runtime_capabilities(game);

    // Check target folder first, then `<target>/ngx/` fallback
    let dlss = inspect_dll_with_fallback(&target, DLL_DLSS);
    let dlss_fg = inspect_dll_with_fallback(&target, DLL_DLSSG);
    let fsr_loader = inspect_dll_with_fallback(&target, DLL_FSR_LOADER);
    let mut fsr4 = inspect_dll_with_fallback(&target, DLL_FSR_UPSCALER);
    if !fsr_loader.present {
        fsr4.present = false;
        fsr4.path = None;
        fsr4.version = None;
        fsr4.size_bytes = 0;
    }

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
    inspect_vault_in(&runtimes_dir())
}

/// What the vault at `vdir` holds, a modified build the player brought marked so (by its size: no print here).
pub(crate) fn inspect_vault_in(vdir: &Path) -> RuntimeVaultStatus {
    let list = read_brought(vdir);
    let dll = |name: &str| {
        let mut info = inspect_dll(vdir, name);
        info.modified = info.present && list.get(name).is_some_and(|kept| kept.size == info.size_bytes);
        info
    };
    RuntimeVaultStatus {
        vault_dir: vdir.to_string_lossy().to_string(),
        dlss: dll(DLL_DLSS),
        dlss_fg: dll(DLL_DLSSG),
        fsr4_loader: dll(DLL_FSR_LOADER),
        fsr4_upscaler: dll(DLL_FSR_UPSCALER),
        fsr4_fg: dll(DLL_FSR_FG),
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
    import_dll_to_vault_in(source_path, &runtimes_dir())
}

/// A DLL the player brings is never refused: signed by NVIDIA or AMD, or a modified build, which is said so and kept
/// with its print.
pub(crate) fn import_dll_to_vault_in(source_path: &Path, vdir: &Path) -> Result<DllInfo, String> {
    if !source_path.is_file() {
        return Err("FILE_NOT_FOUND".into());
    }
    let fname = source_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("DLL_UNSUPPORTED|{}", source_path.display()))?
        .to_lowercase();

    let canonical = match fname.as_str() {
        "nvngx_dlss.dll" => DLL_DLSS,
        "nvngx_dlssg.dll" => DLL_DLSSG,
        "amd_fidelityfx_loader_vk.dll" => DLL_FSR_LOADER,
        "amd_fidelityfx_upscaler_vk.dll" => DLL_FSR_UPSCALER,
        "amd_fidelityfx_framegeneration_vk.dll" => DLL_FSR_FG,
        _ => {
            return Err(format!("DLL_UNSUPPORTED|{}", fname))
        }
    };

    if !is_valid_pe_file(source_path) {
        return Err(format!("DLL_INVALID|{}", fname));
    }
    let signed = is_vendor_signed(source_path);

    keep_in_vault(source_path, vdir, canonical, signed).map_err(|e| format!("DLL_COPY_FAILED|{}|{}", canonical, e))?;
    let mut info = inspect_dll(vdir, canonical);
    info.modified = !signed;
    Ok(info)
}

/// Harvests the newest available DLSS / DLSS-FG / FSR 4 DLLs from installed games and
/// RecompLauncher's shared cache into Mango's central runtime vault.
pub fn harvest_newest_from_library(games: &[GameEntry]) -> Result<usize, String> {
    let mut shared: Vec<PathBuf> = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        for rel in [
            "RecompLauncher\\shared",
            "RecompLauncher\\shared\\nvidia.dlss",
            "RecompLauncher\\shared\\amd.fsr4",
        ] {
            let p = local.join(rel);
            if p.is_dir() {
                shared.push(p);
            }
        }
    }
    harvest_newest_in(games, &runtimes_dir(), &shared)
}

/// The harvest into the vault at `vdir`, from the games and the `shared` folders. Signed DLLs only: one that is not
/// would spread by itself. A modified build the player brought stays: a harvest never takes their choice back.
pub(crate) fn harvest_newest_in(games: &[GameEntry], vdir: &Path, shared: &[PathBuf]) -> Result<usize, String> {
    let mut search_dirs: Vec<PathBuf> = Vec::new();
    for g in games.iter().filter(|g| !g.hidden && !g.offline) {
        let dir = runtime_target_dir(g);
        if dir.is_dir() {
            let ngx = dir.join("ngx");
            if !is_ngx_dir(&dir) && ngx.is_dir() {
                search_dirs.push(ngx);
            }
            search_dirs.push(dir);
        }
    }

    search_dirs.extend(shared.iter().cloned());

    let brought = read_brought(vdir);
    let mut copied = 0usize;
    for dll_name in TRACKED {
        if is_players_build(vdir, dll_name, &brought) {
            continue;
        }
        let current_vault = inspect_dll(vdir, dll_name);
        // A DLL left in the vault before signatures were checked does not count: a forged
        // version number would otherwise keep every genuine DLL out
        let vault_trusted = current_vault.present && is_vendor_signed(&vdir.join(dll_name));
        let mut best_ver = if vault_trusted {
            parse_ver_tuple(current_vault.version.as_deref())
        } else {
            (0, 0, 0, 0)
        };
        let mut best_size = if vault_trusted { current_vault.size_bytes } else { 0 };
        let mut best_path: Option<PathBuf> = None;

        for dir in &search_dirs {
            let cand = dir.join(dll_name);
            if !cand.is_file() {
                continue;
            }
            if !is_valid_pe_file(&cand) {
                continue;
            }
            let ver = read_pe_file_version(&cand);
            let ver_tuple = parse_ver_tuple(ver.as_deref());
            let sz = fs::metadata(&cand).map(|m| m.len()).unwrap_or(0);

            let is_better = !vault_trusted && best_path.is_none()
                || ver_tuple > best_ver
                || (ver_tuple == best_ver && ver_tuple == (0, 0, 0, 0) && sz > best_size);

            // Checked last, and only for a would-be winner: one PowerShell call per new candidate
            if is_better && is_vendor_signed(&cand) {
                best_ver = ver_tuple;
                best_size = sz;
                best_path = Some(cand);
            }
        }

        if let Some(src) = best_path {
            let dst = vdir.join(dll_name);
            if !same_canonical_path(&src, &dst) {
                copy_dll_safe(&src, &dst)
                    .map_err(|e| format!("DLL_COPY_FAILED|{}|{}", dll_name, e))?;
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
    deploy_to_game_in(game, &vdir, &deployable(&vdir), include_dlss, include_dlssg, include_fsr)
}

/// Gives `game` the vault's DLLs among `given`, those signed by NVIDIA or AMD and the player's modified builds.
pub(crate) fn deploy_to_game_in(
    game: &GameEntry,
    vdir: &Path,
    given: &[&str],
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<usize, String> {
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
    let (modified, builds) = (read_brought(vdir), Builds::brought(vdir));
    let ngx_sub = if !is_ngx_dir(&target) {
        let sub = target.join("ngx");
        sub.is_dir().then_some(sub)
    } else {
        None
    };

    for dll in to_copy {
        let src = vdir.join(dll);
        if !given.contains(&dll) {
            continue;
        }
        // If the game already stores this DLL inside `<target>/ngx/` (and not `<target>/`),
        // deploy into `<target>/ngx/` so the active copy is the one updated.
        let dst = match &ngx_sub {
            Some(ngx) if !target.join(dll).is_file() && ngx.join(dll).is_file() => ngx.join(dll),
            _ => target.join(dll),
        };
        let given = builds.give(&src, &dst, modified.contains_key(dll)).map_err(|e| format!("{} ({}): {}", game.name, dll, e))?;
        copied += usize::from(given);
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
    // Which DLLs may go, settled once: a signature, or the print of the player's own build
    let vdir = runtimes_dir();
    let given = deployable(&vdir);

    for game in games.iter().filter(|g| !g.hidden && !g.offline) {
        match deploy_to_game_in(game, &vdir, &given, include_dlss, include_dlssg, include_fsr) {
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

#[cfg(all(test, windows))]
mod signature_tests {
    use super::*;

    #[test]
    fn a_signer_is_read_whole_whatever_its_name_holds() {
        let signed_by = |subject: &str, who: &str| subject_has(&Some(subject.into()), &[who]);
        // As Windows gives them for the player's own DLLs (December 2026), then AMD's other name
        let amd = "CN=Advanced Micro Devices, O=Advanced Micro Devices, S=California, C=US";
        assert!(signed_by(amd, "O=Advanced Micro Devices"));
        let inc = r#"CN="Advanced Micro Devices, Inc.", O="Advanced Micro Devices, Inc.", L=Santa Clara, C=US"#;
        assert!(signed_by(inc, "O=Advanced Micro Devices, Inc."));
        // Another company whose department is called so
        let other = r#"CN=Someone, OU="Games, O=NVIDIA Corporation, Ltd", O=Someone, C=US"#;
        assert!(!signed_by(other, "O=NVIDIA Corporation") && signed_by(other, "O=Someone"));
        assert_eq!(subject_parts(r#"O="The ""Best"", Inc.", C=US"#), [r#"O=The "Best", Inc."#, "C=US"]);
    }

    #[test]
    fn only_dlls_signed_by_nvidia_or_amd_pass() {
        // A forged PE wins on its version number alone (EXEC-02): it must never pass
        let dir = std::env::temp_dir().join(format!("mango-dll-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let forged = dir.join(DLL_DLSS);
        let mut pe = vec![0u8; 0x200];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        fs::write(&forged, &pe).unwrap();
        assert!(is_valid_pe_file(&forged));
        assert!(!is_vendor_signed(&forged));
        let _ = fs::remove_dir_all(&dir);

        // Validly signed, but by Microsoft
        assert!(!is_vendor_signed(Path::new(r"C:\Windows\explorer.exe")));
    }
}

#[cfg(test)]
mod brought_tests {
    use super::*;

    /// A 64-bit DLL nobody signed, told apart by `mark`.
    fn unsigned_dll(mark: &str) -> Vec<u8> {
        let mut pe = vec![0u8; 0x200];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        pe.extend_from_slice(mark.as_bytes());
        pe
    }

    fn game(exe: &Path) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": "longshot", "name": "Longshot", "platform": "N64", "adapter": "longshot",
            "install_dir": exe.parent().unwrap(), "data_dir": exe.parent().unwrap(), "exe_path": exe,
            "launch_args": [], "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
            "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap()
    }

    /// A modified build the player brings is taken and said so, given to the games like a signed one, and left by a
    /// harvest, which takes signed DLLs alone. One slipped into the vault behind the player's back is never given.
    #[test]
    fn a_modified_dll_the_player_brings_is_kept_given_and_left_by_a_harvest() {
        let root = std::env::temp_dir().join(format!("mango-runtimes-{}", uuid::Uuid::new_v4()));
        let (vdir, brought) = (root.join("runtimes"), root.join("brought"));
        let (own, bare) = (root.join("with-its-own"), root.join("without"));
        for dir in [&vdir, &brought, &own, &bare] {
            fs::create_dir_all(dir).unwrap();
        }
        let modified = unsigned_dll("for RTX 20, 30 and 40");
        fs::write(brought.join("NVNGX_DLSS.DLL"), &modified).unwrap();
        let info = import_dll_to_vault_in(&brought.join("NVNGX_DLSS.DLL"), &vdir).unwrap();
        assert!(info.present && info.modified, "{info:?}");
        assert_eq!(fs::read(vdir.join(DLL_DLSS)).unwrap(), modified);
        assert!(inspect_vault_in(&vdir).dlss.modified);

        // A game with its own copy, which nobody signed either: the harvest takes nothing, the player's build stays
        fs::write(own.join("game.exe"), b"MZ").unwrap();
        fs::write(own.join(DLL_DLSS), unsigned_dll("the game's own")).unwrap();
        assert_eq!(harvest_newest_in(&[game(&own.join("game.exe"))], &vdir, &[]).unwrap(), 0);
        assert_eq!(fs::read(vdir.join(DLL_DLSS)).unwrap(), modified);

        // Given to a game without one, like a signed DLL
        fs::write(bare.join("game.exe"), b"MZ").unwrap();
        let without = game(&bare.join("game.exe"));
        let given = deployable(&vdir);
        assert_eq!(given, [DLL_DLSS]);
        assert_eq!(deploy_to_game_in(&without, &vdir, &given, true, false, false).unwrap(), 1);
        assert_eq!(fs::read(bare.join(DLL_DLSS)).unwrap(), modified);

        // Slipped in behind the player's back: not the print they came with, never given, nor said theirs
        fs::write(vdir.join(DLL_DLSS), unsigned_dll("slipped in, a little longer")).unwrap();
        fs::remove_file(bare.join(DLL_DLSS)).unwrap();
        assert!(deployable(&vdir).is_empty());
        assert!(!inspect_vault_in(&vdir).dlss.modified);
        let _ = fs::remove_dir_all(&root);
    }

    /// A DLL of this version, as Windows reads it in its resources.
    fn versioned([major, minor, build]: [u32; 3], mark: &str) -> Vec<u8> {
        let mut pe = unsigned_dll("");
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        pe[0x98..0x9d].copy_from_slice(b".rsrc");
        pe[0x98 + 16..0x98 + 20].copy_from_slice(&96u32.to_le_bytes());
        pe[0x98 + 20..0x98 + 24].copy_from_slice(&0x100u32.to_le_bytes());
        let key: Vec<u8> = "VS_VERSION_INFO\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        pe[0x100..0x120].copy_from_slice(&key);
        pe[0x120..0x124].copy_from_slice(&[0xBD, 0x04, 0xEF, 0xFE]);
        pe[0x124..0x128].copy_from_slice(&[0x00, 0x00, 0x01, 0x00]);
        pe[0x128..0x12C].copy_from_slice(&((major << 16) | minor).to_le_bytes());
        pe[0x12C..0x130].copy_from_slice(&(build << 16).to_le_bytes());
        pe.extend_from_slice(mark.as_bytes());
        pe
    }

    /// D-3: a modified DLL goes to the games whatever its version, the one each had kept beside, and all of it is undone
    /// on the player's word. A 32-bit one goes to no 64-bit game.
    #[test]
    fn a_modified_dll_is_undone_everywhere() {
        let root = std::env::temp_dir().join(format!("mango-runtimes-undo-{}", uuid::Uuid::new_v4()));
        let (vdir, brought) = (root.join("runtimes"), root.join(DLL_DLSS));
        let (newer, bare, updated) = (root.join("newer"), root.join("bare"), root.join("updated"));
        for dir in [&vdir, &newer, &bare, &updated] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("game.exe"), b"MZ").unwrap();
        }
        let games: Vec<GameEntry> = [&newer, &bare, &updated].map(|dir| game(&dir.join("game.exe"))).into();
        let (own, signed, modified) = (versioned([310, 11, 0], "the game's"), versioned([310, 8, 0], "the vault's"), versioned([310, 9, 16], "modified"));
        fs::write(newer.join(DLL_DLSS), &own).unwrap();
        fs::write(updated.join(DLL_DLSS), &own).unwrap();
        fs::write(vdir.join(DLL_DLSS), &signed).unwrap();
        let give = || games.iter().map(|g| deploy_to_game_in(g, &vdir, &[DLL_DLSS], true, false, false).unwrap()).collect::<Vec<_>>();
        assert_eq!(give(), [0, 1, 0], "a signed one never over a later one");
        fs::remove_file(bare.join(DLL_DLSS)).unwrap();

        fs::write(&brought, &modified).unwrap();
        import_dll_to_vault_in(&brought, &vdir).unwrap();
        assert_eq!(give(), [1, 1, 1], "older than theirs: the player chose it");
        assert_eq!(give(), [0, 0, 0], "there already");
        for dir in [&newer, &bare, &updated] {
            assert_eq!(fs::read(dir.join(DLL_DLSS)).unwrap(), modified);
        }
        // One of them is updated meanwhile, with a DLL of its own
        fs::write(updated.join(DLL_DLSS), versioned([310, 12, 0], "the new release's")).unwrap();

        assert_eq!(give_back_in(&games, &vdir, DLL_DLSS).unwrap(), 2);
        assert_eq!(fs::read(newer.join(DLL_DLSS)).unwrap(), own);
        assert!(!bare.join(DLL_DLSS).exists(), "it had none");
        assert_eq!(fs::read(updated.join(DLL_DLSS)).unwrap(), versioned([310, 12, 0], "the new release's"));
        assert_eq!(fs::read(vdir.join(DLL_DLSS)).unwrap(), signed, "and the vault's");
        assert!(!inspect_vault_in(&vdir).dlss.modified);
        for dir in [&newer, &bare, &updated] {
            let left: Vec<String> = fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("mango")).collect();
            assert!(left.is_empty(), "{left:?}");
        }
        assert_eq!(give_back_in(&games, &vdir, "other.dll").unwrap_err(), "INVALID_REQUEST");

        // A signed one given after a modified one: the game's own comes back when it is later
        import_dll_to_vault_in(&brought, &vdir).unwrap();
        give();
        let builds = Builds::brought(&vdir);
        fs::write(root.join("signed.dll"), &signed).unwrap();
        assert!(builds.give(&root.join("signed.dll"), &newer.join(DLL_DLSS), false).unwrap());
        assert_eq!(fs::read(newer.join(DLL_DLSS)).unwrap(), own);
        assert!(builds.give(&root.join("signed.dll"), &bare.join(DLL_DLSS), false).unwrap());
        assert_eq!(fs::read(bare.join(DLL_DLSS)).unwrap(), signed);

        // Made for another processor
        let mut x86 = versioned([999, 0, 0], "32-bit");
        x86[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        fs::write(&brought, &x86).unwrap();
        assert!(import_dll_to_vault_in(&brought, &vdir).unwrap().modified, "kept all the same");
        assert_eq!(give(), [0, 0, 0]);
        let _ = fs::remove_dir_all(&root);
    }

    /// The player's own NVIDIA DLL, signed, then a modified build, then the signed one again: the vault says which is
    /// which, and the list of builds brought empties again. Nothing is run.
    ///   MANGO_SIGNED_DLL=<an nvngx_dlss.dll NVIDIA signed> cargo test --lib -- --ignored --nocapture live_runtimes
    #[test]
    #[ignore]
    fn live_runtimes_a_signed_dll_and_a_modified_one() {
        let Some(signed) = std::env::var_os("MANGO_SIGNED_DLL").map(PathBuf::from) else {
            return;
        };
        let root = std::env::temp_dir().join(format!("mango-runtimes-live-{}", uuid::Uuid::new_v4()));
        let vdir = root.join("runtimes");
        fs::create_dir_all(&vdir).unwrap();
        let info = import_dll_to_vault_in(&signed, &vdir).unwrap();
        println!("NVIDIA's own: {:?}, modified {}", info.version, info.modified);
        assert!(info.present && !info.modified);
        fs::write(root.join(DLL_DLSS), unsigned_dll("a modified build")).unwrap();
        let modified = import_dll_to_vault_in(&root.join(DLL_DLSS), &vdir).unwrap();
        println!("the modified build: modified {}", modified.modified);
        assert!(modified.modified && vdir.join(BROUGHT_FILE).is_file());
        let again = import_dll_to_vault_in(&signed, &vdir).unwrap();
        assert!(!again.modified && !vdir.join(BROUGHT_FILE).exists());
        assert_eq!(deployable(&vdir), [DLL_DLSS]);
        let _ = fs::remove_dir_all(&root);
    }
}
