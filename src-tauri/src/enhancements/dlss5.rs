//! Community DLSS 5 vault and isolated per-launch Vulkan injector for emulators.
//!
//! Security & licensing boundaries:
//! - Strictly BYO for proprietary NVIDIA NGX DLLs (`nvngx_dlss*.dll`), ReShade Add-on, and
//!   Deep Fried Chicken binaries: Mango never bundles or fetches proprietary binaries.
//! - Assisted download is restricted exclusively to the two public open-source GitHub
//!   repositories (`jlrouzies-fr/DLSS5-Feeder` and `umar-afzaal/LumeniteFX`) via Mango's
//!   SSRF-hardened `net` layer (blocked under strict offline mode) with scoped extraction
//!   (`ImportScope::FeederOnly` / `ImportScope::ShadersOnly`) so upstream repos can never
//!   overwrite BYO binaries in the vault.
//! - Every imported `.dll` / `.addon64` is verified as a 64-bit PE binary (`AMD64`).
//!   Unsigned community-patched `nvngx_dlssnr.dll` (RTX 20/30/40) is accepted with explicit
//!   `nvidia_signed: Some(false)` telemetry instead of silently failing.
//! - Zero Windows Registry edits: uses a Mango-scoped explicit Vulkan layer manifest
//!   (`VK_LAYER_MANGO_reshade`, `file_format_version: 1.1.0`) and manifest-tracked staging
//!   with per-engine crash-recovery journals and user preset/config preservation on exit.

use crate::config::{app_data_dir, dlss5_dir, runtimes_dir, write_atomic};
use crate::guards::{is_device_name, retrying, stays_in_root_on_disk};
use crate::models::{Dlss5ComponentStatus, Dlss5ImportResult, Dlss5Status};
use crate::runtimes::{read_pe_file_version, signer_subject};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use tokio::io::AsyncWriteExt;
use walkdir::WalkDir;

const MAX_ZIP_ENTRIES: usize = 4096;
const MAX_SINGLE_FILE_BYTES: u64 = 192 * 1024 * 1024;
const MAX_TOTAL_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;
const MAX_CFG_BYTES: u64 = 1024 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WALK_DEPTH: usize = 8;

const RESHADE_DLL: &str = "ReShade64.dll";
const DFC_ADDON: &str = "deep-fried-chicken.addon64";
const DFC_CFG: &str = "deep-fried-chicken.cfg";
const DFC_NVNGX: &str = "deep-fried-chicken-nvngx.dll";
const FEEDER_ADDON: &str = "dlss5-feed.addon64";
const FEEDER_CFG: &str = "dlss5-feed.cfg";
const RESHADE_INI: &str = "ReShade.ini";
const RESHADE_PRESET_INI: &str = "ReShadePreset.ini";
const NGX_DLSS: &str = "nvngx_dlss.dll";
const NGX_DLSSNR: &str = "nvngx_dlssnr.dll";
const NGX_DLSSD: &str = "nvngx_dlssd.dll";
const NGX_DLSSG: &str = "nvngx_dlssg.dll";

const MANGO_LAYER_NAME: &str = "VK_LAYER_MANGO_reshade";
const MANIFEST_FILE: &str = ".mango-dlss5-manifest.json";
const ALLOWED_PROFILE_FILES: &[&str] = &[
    RESHADE_INI,
    RESHADE_PRESET_INI,
    DFC_CFG,
    FEEDER_CFG,
];

#[cfg_attr(not(windows), allow(dead_code))]
const DEFAULT_RESHADE_INI: &str = "\
[ADDON]\r\n\
AddonPath=.\\\r\n\
DisabledAddons=\r\n\
\r\n\
[GENERAL]\r\n\
EffectSearchPaths=.\\reshade-shaders\\Shaders\\**\r\n\
TextureSearchPaths=.\\reshade-shaders\\Textures\\**\r\n\
PresetPath=.\\ReShadePreset.ini\r\n";

const FEEDER_RELEASES_API: &str =
    "https://api.github.com/repos/jlrouzies-fr/DLSS5-Feeder/releases?per_page=8";
const LUMENITE_ARCHIVE_URL: &str =
    "https://github.com/umar-afzaal/LumeniteFX/archive/HEAD.zip";

const SHADER_ALLOWED_EXTS: &[&str] = &[
    "fx", "fxh", "png", "jpg", "jpeg", "dds", "bmp", "tga", "lut",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImportScope {
    /// Local user import (folder, `.zip`, `ReShade_Setup_*_Addon.exe`, or single file).
    All,
    /// Open-source `DLSS5-Feeder` release: only `dlss5-feed.addon64`, `dlss5-feed.cfg`, and shaders.
    FeederOnly,
    /// Open-source `LumeniteFX` archive: strictly shader/texture files, never executables or DLLs.
    ShadersOnly,
}

/// Crash-safe session record persisted before staging DLSS 5 into an emulator folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dlss5SessionRestore {
    pub engine_id: String,
    pub exe_dir: PathBuf,
    pub vault_dir: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StagedManifest {
    engine_id: String,
    staged_files: Vec<String>,
    profile_files: Vec<String>,
    /// Profile configs (`ReShadePreset.ini`, `dlss5-feed.cfg`) that did NOT exist before launch,
    /// so if ReShade/Feeder creates them during the session Mango saves & cleans them too.
    #[serde(default)]
    session_created_profiles: Vec<String>,
}

struct TempPathGuard(PathBuf);
impl Drop for TempPathGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn pending_cleanup_journal_path() -> PathBuf {
    app_data_dir().join("pending-dlss5-cleanup.json")
}

fn is_valid_engine_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Strict NVIDIA-only Authenticode organization check (does NOT accept AMD certs).
fn is_nvidia_signed(path: &Path) -> bool {
    signer_subject(path).is_some_and(|subj| {
        subj.split(',')
            .any(|part| part.trim().trim_matches('"') == "O=NVIDIA Corporation")
    })
}

/// Validates that `path` is a genuine 64-bit Windows PE binary (`MZ` + `PE\0\0` + `AMD64`).
pub fn is_valid_pe64_file(path: &Path) -> bool {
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
    let mut pe_hdr = [0u8; 6];
    if f.read_exact(&mut pe_hdr).is_err() || &pe_hdr[0..4] != b"PE\0\0" {
        return false;
    }
    let machine = u16::from_le_bytes([pe_hdr[4], pe_hdr[5]]);
    machine == 0x8664
}

fn is_valid_text_config(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() == 0 || meta.len() > MAX_CFG_BYTES {
        return false;
    }
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    !bytes.contains(&0) && std::str::from_utf8(&bytes).is_ok()
}

/// Strips Windows `\\?\` verbatim prefixes so Vulkan Loader (`vulkan-1.dll`) accepts the path.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn strip_windows_verbatim(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

fn copy_file_atomic(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    let tmp = dst.with_extension(format!("mango-tmp-{}", uuid::Uuid::new_v4().simple()));
    let res = fs::copy(src, &tmp).and_then(|_| retrying(|| fs::rename(&tmp, dst)));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res.map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", dst.display(), e))
}

/// Stages a read-only binary/shader using hard-link when on the same volume, else atomic copy.
#[cfg_attr(not(windows), allow(dead_code))]
fn link_or_copy(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    if fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    copy_file_atomic(src, dst)
}

fn resolve_ngx_path(vault: &Path, rt_dir: &Path, name: &str) -> Option<PathBuf> {
    let in_vault = vault.join("ngx").join(name);
    if in_vault.is_file() && is_valid_pe64_file(&in_vault) {
        return Some(in_vault);
    }
    if matches!(name, NGX_DLSS | NGX_DLSSG) {
        let in_rt = rt_dir.join(name);
        if in_rt.is_file() && is_valid_pe64_file(&in_rt) {
            return Some(in_rt);
        }
    }
    None
}

/// Counts shader files and checks for a real motion-vector shader pack (LumeniteFX or any
/// non-feeder `.fx` shader) so `DLSS5_Feed.fx` alone does not trigger a false positive.
fn inspect_shader_pack(shaders_root: &Path) -> (usize, bool) {
    let shaders_dir = shaders_root.join("Shaders");
    if !shaders_dir.is_dir() {
        return (0, false);
    }
    let mut total_count = 0usize;
    let mut has_pack_fx = false;
    for entry in WalkDir::new(&shaders_dir)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        total_count += 1;
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fx"))
        {
            let stem_lc = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !stem_lc.contains("dlss5_feed") && !stem_lc.contains("dlss5-feed") {
                has_pack_fx = true;
            }
        }
    }
    (total_count, has_pack_fx)
}

fn vault_has_own_files(vault: &Path) -> bool {
    for sub in ["reshade", "dfc", "feeder", "shaders", "ngx"] {
        let dir = vault.join(sub);
        if !dir.is_dir() {
            continue;
        }
        let has_any = WalkDir::new(&dir)
            .max_depth(MAX_WALK_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .any(|e| e.file_type().is_file());
        if has_any {
            return true;
        }
    }
    false
}

/// Fast launch-time readiness check: validates required files & PE64 headers WITHOUT spawning
/// `powershell.exe` Authenticode checks under `ENGINE_LOCK`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn missing_components_in(vault: &Path, rt_dir: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    let reshade_path = vault.join("reshade").join(RESHADE_DLL);
    if !(reshade_path.is_file() && is_valid_pe64_file(&reshade_path)) {
        missing.push("reshade".to_string());
    }
    let dfc_addon = vault.join("dfc").join(DFC_ADDON);
    let dfc_cfg = vault.join("dfc").join(DFC_CFG);
    let dfc_nvngx = vault.join("dfc").join(DFC_NVNGX);
    if !(dfc_addon.is_file()
        && is_valid_pe64_file(&dfc_addon)
        && dfc_cfg.is_file()
        && is_valid_text_config(&dfc_cfg)
        && dfc_nvngx.is_file()
        && is_valid_pe64_file(&dfc_nvngx))
    {
        missing.push("dfc".to_string());
    }
    let feeder_path = vault.join("feeder").join(FEEDER_ADDON);
    if !(feeder_path.is_file() && is_valid_pe64_file(&feeder_path)) {
        missing.push("feeder".to_string());
    }
    let (_, has_pack_fx) = inspect_shader_pack(&vault.join("shaders"));
    if !has_pack_fx {
        missing.push("shaders".to_string());
    }
    if resolve_ngx_path(vault, rt_dir, NGX_DLSS).is_none() {
        missing.push("ngx_dlss".to_string());
    }
    if resolve_ngx_path(vault, rt_dir, NGX_DLSSNR).is_none() {
        missing.push("ngx_dlssnr".to_string());
    }
    missing
}

/// Inspects the DLSS 5 vault at `vault` (with optional `rt_dir` fallback for `nvngx_dlss*.dll`).
pub fn inspect_status_in(vault: &Path, rt_dir: &Path) -> Dlss5Status {
    let reshade_path = vault.join("reshade").join(RESHADE_DLL);
    let reshade_ok = reshade_path.is_file() && is_valid_pe64_file(&reshade_path);
    let reshade = Dlss5ComponentStatus {
        present: reshade_ok,
        version: reshade_ok.then(|| read_pe_file_version(&reshade_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(reshade_ok),
    };

    let dfc_addon = vault.join("dfc").join(DFC_ADDON);
    let dfc_cfg = vault.join("dfc").join(DFC_CFG);
    let dfc_nvngx = vault.join("dfc").join(DFC_NVNGX);
    let dfc_count = usize::from(dfc_addon.is_file() && is_valid_pe64_file(&dfc_addon))
        + usize::from(dfc_cfg.is_file() && is_valid_text_config(&dfc_cfg))
        + usize::from(dfc_nvngx.is_file() && is_valid_pe64_file(&dfc_nvngx));
    let dfc = Dlss5ComponentStatus {
        present: dfc_count == 3,
        version: (dfc_count == 3)
            .then(|| read_pe_file_version(&dfc_addon))
            .flatten(),
        nvidia_signed: None,
        file_count: dfc_count,
    };

    let feeder_path = vault.join("feeder").join(FEEDER_ADDON);
    let feeder_ok = feeder_path.is_file() && is_valid_pe64_file(&feeder_path);
    let feeder = Dlss5ComponentStatus {
        present: feeder_ok,
        version: feeder_ok.then(|| read_pe_file_version(&feeder_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(feeder_ok),
    };

    let (shader_files, has_pack_fx) = inspect_shader_pack(&vault.join("shaders"));
    let shaders = Dlss5ComponentStatus {
        present: has_pack_fx,
        version: None,
        nvidia_signed: None,
        file_count: shader_files,
    };

    let inspect_ngx = |name: &str| -> Dlss5ComponentStatus {
        match resolve_ngx_path(vault, rt_dir, name) {
            Some(path) => Dlss5ComponentStatus {
                present: true,
                version: read_pe_file_version(&path),
                nvidia_signed: Some(is_nvidia_signed(&path)),
                file_count: 1,
            },
            None => Dlss5ComponentStatus::default(),
        }
    };

    let ngx_dlss = inspect_ngx(NGX_DLSS);
    let ngx_dlssnr = inspect_ngx(NGX_DLSSNR);
    let ngx_dlssd = inspect_ngx(NGX_DLSSD);
    let ngx_dlssg = inspect_ngx(NGX_DLSSG);

    let mut missing = Vec::new();
    if !reshade.present {
        missing.push("reshade".to_string());
    }
    if !dfc.present {
        missing.push("dfc".to_string());
    }
    if !feeder.present {
        missing.push("feeder".to_string());
    }
    if !shaders.present {
        missing.push("shaders".to_string());
    }
    if !ngx_dlss.present {
        missing.push("ngx_dlss".to_string());
    }
    if !ngx_dlssnr.present {
        missing.push("ngx_dlssnr".to_string());
    }

    Dlss5Status {
        supported: cfg!(windows),
        ready: cfg!(windows) && missing.is_empty(),
        has_vault_files: vault_has_own_files(vault),
        vault_dir: vault.to_string_lossy().into_owned(),
        reshade,
        dfc,
        feeder,
        shaders,
        ngx_dlss,
        ngx_dlssnr,
        ngx_dlssd,
        ngx_dlssg,
        missing_components: missing,
    }
}

pub fn inspect_status() -> Dlss5Status {
    inspect_status_in(&dlss5_dir(), &runtimes_dir())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TargetSlot {
    Pe64(&'static str),
    Cfg(&'static str),
    Shader(PathBuf),
}

fn slot_allowed_in_scope(slot: &TargetSlot, scope: ImportScope) -> bool {
    match scope {
        ImportScope::All => true,
        ImportScope::FeederOnly => matches!(
            slot,
            TargetSlot::Pe64("feeder/dlss5-feed.addon64")
                | TargetSlot::Cfg("feeder/dlss5-feed.cfg")
                | TargetSlot::Shader(_)
        ),
        ImportScope::ShadersOnly => matches!(slot, TargetSlot::Shader(_)),
    }
}

fn sanitize_relative_segments(parts: &[String]) -> Option<PathBuf> {
    if parts.is_empty() || parts.len() > 12 {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in parts {
        let trimmed = seg.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains(['/', '\\', ':', '\0'])
            || is_device_name(trimmed)
        {
            return None;
        }
        out.push(trimmed);
    }
    Some(out)
}

fn classify_rel_path(rel_path: &Path, scope: ImportScope) -> Option<TargetSlot> {
    let fname = rel_path.file_name()?.to_str()?;
    let low = fname.to_ascii_lowercase();
    let direct = match low.as_str() {
        "reshade64.dll" => Some(TargetSlot::Pe64("reshade/ReShade64.dll")),
        "deep-fried-chicken.addon64" => Some(TargetSlot::Pe64("dfc/deep-fried-chicken.addon64")),
        "deep-fried-chicken.cfg" => Some(TargetSlot::Cfg("dfc/deep-fried-chicken.cfg")),
        "deep-fried-chicken-nvngx.dll" => {
            Some(TargetSlot::Pe64("dfc/deep-fried-chicken-nvngx.dll"))
        }
        "dlss5-feed.addon64" => Some(TargetSlot::Pe64("feeder/dlss5-feed.addon64")),
        "dlss5-feed.cfg" => Some(TargetSlot::Cfg("feeder/dlss5-feed.cfg")),
        "nvngx_dlss.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlss.dll")),
        "nvngx_dlssnr.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssnr.dll")),
        "nvngx_dlssd.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssd.dll")),
        "nvngx_dlssg.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssg.dll")),
        _ => None,
    };
    if let Some(slot) = direct {
        return slot_allowed_in_scope(&slot, scope).then_some(slot);
    }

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
    if components.is_empty() {
        return None;
    }

    // Use `rposition` so a parent folder named `Shaders` never swallows a nested `Textures/*.png`.
    if let Some(pos) = components
        .iter()
        .rposition(|s| s.eq_ignore_ascii_case("shaders") || s.eq_ignore_ascii_case("textures"))
    {
        let mut tail = components[pos..].to_vec();
        tail[0] = if tail[0].eq_ignore_ascii_case("shaders") {
            "Shaders".to_string()
        } else {
            "Textures".to_string()
        };
        if tail.len() >= 2 {
            let safe = sanitize_relative_segments(&tail)?;
            let slot = TargetSlot::Shader(Path::new("shaders").join(safe));
            return slot_allowed_in_scope(&slot, scope).then_some(slot);
        }
    }

    if matches!(ext.as_str(), "fx" | "fxh") {
        let safe = sanitize_relative_segments(&["Shaders".to_string(), fname.to_string()])?;
        let slot = TargetSlot::Shader(Path::new("shaders").join(safe));
        return slot_allowed_in_scope(&slot, scope).then_some(slot);
    }

    None
}

fn install_candidate_file(
    src_file: &Path,
    slot: TargetSlot,
    vault: &Path,
    imported: &mut BTreeSet<String>,
) -> Result<(), String> {
    let meta = fs::metadata(src_file).map_err(|e| e.to_string())?;
    match slot {
        TargetSlot::Pe64(rel) => {
            if meta.len() > MAX_SINGLE_FILE_BYTES || !is_valid_pe64_file(src_file) {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(rel))?;
            imported.insert(
                Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel)
                    .to_string(),
            );
        }
        TargetSlot::Cfg(rel) => {
            if !is_valid_text_config(src_file) {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(rel))?;
            imported.insert(
                Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel)
                    .to_string(),
            );
        }
        TargetSlot::Shader(rel) => {
            if meta.len() > 32 * 1024 * 1024 {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(&rel))?;
            imported.insert(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

fn import_zip_file_into(
    zip_path: &Path,
    vault: &Path,
    scope: ImportScope,
    total_budget: &mut u64,
    imported: &mut BTreeSet<String>,
) -> Result<(), String> {
    let mut file = fs::File::open(zip_path)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    // Pre-check EOCD entry count before ZipArchive::new allocates the central directory (NET-11)
    let declared = crate::updater::declared_zip_entries(&mut file)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    if declared > MAX_ZIP_ENTRIES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;

    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }

    let tmp_dir = vault.join(format!(".tmp-import-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_dir.display(), e))?;
    let _tmp_dir_guard = TempDirGuard(tmp_dir.clone());

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
        if entry.is_dir() {
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                continue;
            }
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let Some(slot) = classify_rel_path(&enclosed, scope) else {
            continue;
        };
        if entry.size() > MAX_SINGLE_FILE_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }

        let tmp_file = tmp_dir.join(format!("part-{}.tmp", uuid::Uuid::new_v4().simple()));
        let _guard = TempPathGuard(tmp_file.clone());
        {
            let mut out = fs::File::create(&tmp_file)
                .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_file.display(), e))?;
            let mut limited = entry.by_ref().take(MAX_SINGLE_FILE_BYTES + 1);
            let mut buf = [0u8; 64 * 1024];
            let mut written = 0u64;
            loop {
                let n = limited
                    .read(&mut buf)
                    .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
                if n == 0 {
                    break;
                }
                written = written.saturating_add(n as u64);
                if written > MAX_SINGLE_FILE_BYTES {
                    return Err("ZIP_TOO_LARGE".into());
                }
                *total_budget = total_budget.saturating_add(n as u64);
                if *total_budget > MAX_TOTAL_EXTRACT_BYTES {
                    return Err("ZIP_TOO_LARGE".into());
                }
                out.write_all(&buf[..n])
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_file.display(), e))?;
            }
        }

        install_candidate_file(&tmp_file, slot, vault, imported)?;
    }
    Ok(())
}

fn is_non_addon_reshade_setup(fname_lc: &str) -> bool {
    fname_lc.contains("reshade") && fname_lc.contains("setup") && !fname_lc.contains("addon")
}

/// Imports DLSS 5 components from a folder, `.zip`, `ReShade_Setup_*_Addon.exe`, or single file.
pub(crate) fn import_from_path_scoped(
    source: &Path,
    vault: &Path,
    rt_dir: &Path,
    scope: ImportScope,
) -> Result<Dlss5ImportResult, String> {
    if !source.exists() {
        return Err("DLSS5_NO_FILES_FOUND".into());
    }
    fs::create_dir_all(vault)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", vault.display(), e))?;

    let mut imported = BTreeSet::new();
    let mut total_budget = 0u64;
    let mut saw_non_addon_reshade = false;

    if source.is_dir() {
        for entry in WalkDir::new(source)
            .max_depth(MAX_WALK_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext == "zip" {
                let _ = import_zip_file_into(p, vault, scope, &mut total_budget, &mut imported);
                continue;
            }
            if ext == "exe" && scope == ImportScope::All {
                let fname_lc = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if is_non_addon_reshade_setup(&fname_lc) {
                    saw_non_addon_reshade = true;
                    continue;
                }
                if fname_lc.contains("reshade") && fname_lc.contains("addon") {
                    let _ = import_zip_file_into(p, vault, scope, &mut total_budget, &mut imported);
                }
                continue;
            }
            if let Ok(rel) = p.strip_prefix(source) {
                if let Some(slot) = classify_rel_path(rel, scope) {
                    install_candidate_file(p, slot, vault, &mut imported)?;
                }
            }
        }
    } else if source.is_file() {
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let fname_lc = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        if ext == "exe" && scope == ImportScope::All {
            if is_non_addon_reshade_setup(&fname_lc) {
                return Err("DLSS5_RESHADE_NOT_ADDON".into());
            }
            import_zip_file_into(source, vault, scope, &mut total_budget, &mut imported)?;
        } else if ext == "zip" {
            import_zip_file_into(source, vault, scope, &mut total_budget, &mut imported)?;
        } else if let Some(slot) = classify_rel_path(source, scope) {
            install_candidate_file(source, slot, vault, &mut imported)?;
        }
    }

    if imported.is_empty() {
        if saw_non_addon_reshade {
            return Err("DLSS5_RESHADE_NOT_ADDON".into());
        }
        return Err("DLSS5_NO_FILES_FOUND".into());
    }

    Ok(Dlss5ImportResult {
        imported_files: imported.into_iter().collect(),
        status: inspect_status_in(vault, rt_dir),
    })
}

#[cfg(test)]
pub fn import_from_path_into(
    source: &Path,
    vault: &Path,
    rt_dir: &Path,
) -> Result<Dlss5ImportResult, String> {
    import_from_path_scoped(source, vault, rt_dir, ImportScope::All)
}

pub fn import_from_path(source: &Path) -> Result<Dlss5ImportResult, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    if crate::emulation::switch_ini::is_unc_path(source) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    import_from_path_scoped(source, &dlss5_dir(), &runtimes_dir(), ImportScope::All)
}

fn is_github_asset_url(raw: &str) -> bool {
    let Ok(url) = crate::net::check_https_url(raw) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host_lc = host.trim_end_matches('.').to_ascii_lowercase();
    host_lc == "github.com" || host_lc.ends_with(".githubusercontent.com")
}

fn map_github_http_error(resp: &reqwest::Response) -> String {
    let status = resp.status().as_u16();
    let remaining = resp
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok())
        .map(str::trim);
    if status == 429 || (status == 403 && remaining == Some("0")) {
        let mins = resp
            .headers()
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .and_then(|reset| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_secs();
                Some(reset.saturating_sub(now).div_ceil(60).max(1))
            })
            .unwrap_or(60);
        return format!("GITHUB_RATE_LIMIT|{mins}");
    }
    format!("DLSS5_DOWNLOAD_FAILED|HTTP {status}")
}

async fn stream_download_to_temp(
    client: &reqwest::Client,
    url: &str,
    suffix: &str,
) -> Result<TempPathGuard, String> {
    crate::net::validate_public_https_url(url).await?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("DLSS5_DOWNLOAD_FAILED|{e}"))?;
    if !resp.status().is_success() {
        return Err(map_github_http_error(&resp));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_DOWNLOAD_BYTES {
            return Err("RESPONSE_TOO_LARGE".into());
        }
    }

    let tmp_path = std::env::temp_dir().join(format!(
        "mango-dlss5-{}{}",
        uuid::Uuid::new_v4().simple(),
        suffix
    ));
    let guard = TempPathGuard(tmp_path.clone());
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_path.display(), e))?;
    let mut stream = resp.bytes_stream();
    let mut total = 0u64;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("DLSS5_DOWNLOAD_FAILED|{e}"))?;
        total = total.saturating_add(bytes.len() as u64);
        if total > MAX_DOWNLOAD_BYTES {
            return Err("RESPONSE_TOO_LARGE".into());
        }
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_path.display(), e))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_path.display(), e))?;
    Ok(guard)
}

#[derive(Deserialize)]
struct GhRelease {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn is_non_x64_or_source_zip(name_lc: &str) -> bool {
    name_lc.contains("x86")
        || name_lc.contains("win32")
        || name_lc.contains("32bit")
        || name_lc.contains("source")
        || name_lc.contains("src")
}

fn pick_feeder_asset(releases: &[GhRelease]) -> Option<(&str, &str)> {
    for rel in releases.iter().filter(|r| !r.draft) {
        if let Some(a) = rel.assets.iter().find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.ends_with(".zip")
                && !is_non_x64_or_source_zip(&low)
                && is_github_asset_url(&a.browser_download_url)
        }) {
            return Some((&a.name, &a.browser_download_url));
        }
        if let Some(a) = rel.assets.iter().find(|a| {
            a.name.eq_ignore_ascii_case(FEEDER_ADDON)
                && is_github_asset_url(&a.browser_download_url)
        }) {
            return Some((&a.name, &a.browser_download_url));
        }
    }
    None
}

/// Downloads the two public open-source GitHub bricks (`DLSS5-Feeder` and `LumeniteFX`)
/// directly into Mango's DLSS 5 vault with strict supply-chain scoping (`FeederOnly` / `ShadersOnly`).
pub async fn download_open_source_components() -> Result<Dlss5ImportResult, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    crate::net::ensure_online()?;

    let api_client = crate::net::http_client(30)?;
    let dl_client = crate::net::http_client_download()?;
    let vault = dlss5_dir();
    let rt_dir = runtimes_dir();

    // 1. Fetch DLSS5-Feeder latest release asset (before taking ENGINE_LOCK)
    crate::net::validate_public_https_url(FEEDER_RELEASES_API).await?;
    let resp = api_client
        .get(FEEDER_RELEASES_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("DLSS5_DOWNLOAD_FAILED|{e}"))?;
    if !resp.status().is_success() {
        return Err(map_github_http_error(&resp));
    }
    let body = crate::net::read_body_limited(resp, 2 * 1024 * 1024).await?;
    let releases: Vec<GhRelease> =
        serde_json::from_slice(&body).map_err(|e| format!("DLSS5_DOWNLOAD_FAILED|{e}"))?;
    let (feeder_name, feeder_url) = pick_feeder_asset(&releases)
        .ok_or_else(|| "DLSS5_DOWNLOAD_FAILED|DLSS5-Feeder".to_string())?;
    let feeder_suffix = if feeder_name.to_ascii_lowercase().ends_with(".zip") {
        ".zip"
    } else {
        "-dlss5-feed.addon64"
    };
    let feeder_tmp = stream_download_to_temp(&dl_client, feeder_url, feeder_suffix).await?;

    // 2. Fetch LumeniteFX HEAD archive directly (no GitHub REST API rate-limit consumption)
    let lumenite_tmp = stream_download_to_temp(&dl_client, LUMENITE_ARCHIVE_URL, ".zip").await?;

    let feeder_is_bare = feeder_suffix != ".zip";
    let vault_clone = vault.clone();
    let rt_clone = rt_dir.clone();

    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    tokio::task::spawn_blocking(move || -> Result<Dlss5ImportResult, String> {
        let _feeder_guard = feeder_tmp;
        let _lumenite_guard = lumenite_tmp;
        let mut all_imported = BTreeSet::new();

        if feeder_is_bare {
            if !is_valid_pe64_file(&_feeder_guard.0) {
                return Err("DLSS5_DOWNLOAD_FAILED|dlss5-feed.addon64".into());
            }
            copy_file_atomic(&_feeder_guard.0, &vault_clone.join("feeder").join(FEEDER_ADDON))?;
            all_imported.insert(FEEDER_ADDON.to_string());
        } else {
            let r = import_from_path_scoped(
                &_feeder_guard.0,
                &vault_clone,
                &rt_clone,
                ImportScope::FeederOnly,
            )?;
            if !r
                .imported_files
                .iter()
                .any(|f| f.eq_ignore_ascii_case(FEEDER_ADDON))
            {
                return Err("DLSS5_DOWNLOAD_FAILED|dlss5-feed.addon64".into());
            }
            all_imported.extend(r.imported_files);
        }

        let r2 = import_from_path_scoped(
            &_lumenite_guard.0,
            &vault_clone,
            &rt_clone,
            ImportScope::ShadersOnly,
        )?;
        all_imported.extend(r2.imported_files);

        Ok(Dlss5ImportResult {
            imported_files: all_imported.into_iter().collect(),
            status: inspect_status_in(&vault_clone, &rt_clone),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Removes all imported DLSS 5 binaries and shaders from the vault while keeping saved user profiles.
pub fn clear_vault_in(vault: &Path, rt_dir: &Path) -> Result<Dlss5Status, String> {
    for sub in ["reshade", "layer", "dfc", "feeder", "shaders", "ngx"] {
        let p = vault.join(sub);
        if p.exists() {
            retrying(|| fs::remove_dir_all(&p))
                .map_err(|e| format!("DELETE_FAILED|{}|{}", p.display(), e))?;
        }
    }
    if let Ok(entries) = fs::read_dir(vault) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(".tmp-import"))
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(inspect_status_in(vault, rt_dir))
}

pub fn clear_vault() -> Result<Dlss5Status, String> {
    clear_vault_in(&dlss5_dir(), &runtimes_dir())
}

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

fn is_safe_manifest_rel(rel: &str) -> bool {
    let p = Path::new(rel);
    if p.is_absolute() || rel.is_empty() {
        return false;
    }
    p.components()
        .all(|c| matches!(c, Component::Normal(_)))
}

fn is_allowed_profile_rel(rel: &str) -> bool {
    ALLOWED_PROFILE_FILES
        .iter()
        .any(|allowed| rel.eq_ignore_ascii_case(allowed))
}

fn prune_empty_dirs(root: &Path, exe_dir: &Path) {
    if !root.is_dir() || !stays_in_root_on_disk(root, exe_dir) {
        return;
    }
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        if stays_in_root_on_disk(&d, exe_dir) {
            let _ = fs::remove_dir(&d);
        }
    }
}

/// Saves allowlisted user-edited configs (`ReShade.ini`, `ReShadePreset.ini`,
/// `deep-fried-chicken.cfg`, `dlss5-feed.cfg`) back into `<vault>/profiles/<engine_id>/`
/// and removes ONLY Mango-staged files strictly confined inside `exe_dir`.
/// Returns `true` when every staged file was cleaned cleanly (manifest removed), or `false`
/// when locked files remain tracked in `.mango-dlss5-manifest.json` for later retry.
pub fn cleanup_exe_dir_in(vault: &Path, engine_id: &str, exe_dir: &Path) -> bool {
    if !is_valid_engine_id(engine_id) || !exe_dir.is_dir() {
        return true;
    }
    let manifest_path = exe_dir.join(MANIFEST_FILE);
    let Ok(bytes) = fs::read(&manifest_path) else {
        return true;
    };
    let Ok(mut manifest) = serde_json::from_slice::<StagedManifest>(&bytes) else {
        let _ = fs::remove_file(&manifest_path);
        return true;
    };

    // Never trust `manifest.engine_id` to build a path; always use the caller's validated `engine_id`.
    let profile_dir = vault.join("profiles").join(engine_id);

    let mut profiles_to_save: Vec<String> = Vec::new();
    for rel in manifest
        .profile_files
        .iter()
        .chain(manifest.session_created_profiles.iter())
    {
        if is_safe_manifest_rel(rel) && is_allowed_profile_rel(rel) {
            profiles_to_save.push(rel.clone());
        }
    }
    for rel in &profiles_to_save {
        let src = exe_dir.join(rel);
        if stays_in_root_on_disk(&src, exe_dir) && src.is_file() {
            if let Some(fname) = src.file_name() {
                let _ = copy_file_atomic(&src, &profile_dir.join(fname));
            }
        }
    }

    let mut targets_to_remove: Vec<String> = manifest.staged_files.clone();
    for rel in &manifest.session_created_profiles {
        if is_safe_manifest_rel(rel)
            && is_allowed_profile_rel(rel)
            && !targets_to_remove.iter().any(|existing| existing.eq_ignore_ascii_case(rel))
        {
            targets_to_remove.push(rel.clone());
        }
    }

    let mut remaining = Vec::new();
    for rel in targets_to_remove {
        if !is_safe_manifest_rel(&rel) {
            continue;
        }
        let target = exe_dir.join(&rel);
        if !target.exists() {
            continue;
        }
        if !stays_in_root_on_disk(&target, exe_dir) {
            continue;
        }
        if fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_file()) {
            if retrying(|| fs::remove_file(&target)).is_err() && target.exists() {
                remaining.push(rel);
            }
        }
    }

    prune_empty_dirs(&exe_dir.join("reshade-shaders"), exe_dir);

    if remaining.is_empty() {
        let _ = fs::remove_file(&manifest_path);
        true
    } else {
        manifest.staged_files = remaining;
        manifest.profile_files.retain(|p| {
            manifest
                .staged_files
                .iter()
                .any(|r| r.eq_ignore_ascii_case(p))
        });
        manifest.session_created_profiles.clear();
        if let Ok(updated) = serde_json::to_vec_pretty(&manifest) {
            let _ = write_atomic(&manifest_path, &updated);
        }
        false
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn merge_env_list(existing: Option<String>, addition: &str, sep: char) -> String {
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

fn load_journal_map(journal_path: &Path) -> BTreeMap<String, Dlss5SessionRestore> {
    let Ok(bytes) = fs::read(journal_path) else {
        return BTreeMap::new();
    };
    if let Ok(map) = serde_json::from_slice::<BTreeMap<String, Dlss5SessionRestore>>(&bytes) {
        return map;
    }
    // Backwards compatibility with an older single-object journal written before map support
    if let Ok(single) = serde_json::from_slice::<Dlss5SessionRestore>(&bytes) {
        let mut map = BTreeMap::new();
        map.insert(single.engine_id.clone(), single);
        return map;
    }
    BTreeMap::new()
}

fn save_journal_map(
    journal_path: &Path,
    map: &BTreeMap<String, Dlss5SessionRestore>,
) -> Result<(), String> {
    if map.is_empty() {
        let _ = fs::remove_file(journal_path);
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
    write_atomic(journal_path, &bytes)
}

fn verify_safe_target_ancestors(target: &Path, root: &Path) -> Result<(), String> {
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

fn rollback_staged_files(exe_dir: &Path, staged: &[String]) {
    for rel in staged {
        if !is_safe_manifest_rel(rel) {
            continue;
        }
        let target = exe_dir.join(rel);
        if stays_in_root_on_disk(&target, exe_dir) && target.is_file() {
            let _ = retrying(|| fs::remove_file(&target));
        }
    }
    prune_empty_dirs(&exe_dir.join("reshade-shaders"), exe_dir);
}

#[cfg_attr(not(windows), allow(dead_code))]
fn build_vulkan_layer_env(
    layer_dir_str: &str,
    existing_layer_path: Option<String>,
    existing_add_layer_path: Option<String>,
    existing_instance_layers: Option<String>,
) -> HashMap<String, String> {
    let mut env = HashMap::new();
    // Khronos Vulkan Loader ignores VK_ADD_LAYER_PATH whenever VK_LAYER_PATH is set.
    if existing_layer_path
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
    {
        env.insert(
            "VK_LAYER_PATH".to_string(),
            merge_env_list(existing_layer_path, layer_dir_str, ';'),
        );
    } else {
        env.insert(
            "VK_ADD_LAYER_PATH".to_string(),
            merge_env_list(existing_add_layer_path, layer_dir_str, ';'),
        );
    }
    env.insert(
        "VK_INSTANCE_LAYERS".to_string(),
        merge_env_list(existing_instance_layers, MANGO_LAYER_NAME, ';'),
    );
    // Suppress any globally-registered Registry ReShade implicit layer (`VK_LAYER_reshade`)
    env.insert("DISABLE_VK_LAYER_reshade_1".to_string(), "1".to_string());
    env
}

/// Stages DLSS 5 files into `exe_dir` (never overwriting pre-existing user files) and returns the
/// trusted Vulkan layer environment variables for the emulator child process.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn stage_for_launch_in(
    vault: &Path,
    rt_dir: &Path,
    engine_id: &str,
    exe_dir: &Path,
    journal_path: &Path,
) -> Result<(HashMap<String, String>, Dlss5SessionRestore), String> {
    if !is_valid_engine_id(engine_id) {
        return Err("INVALID_REQUEST".into());
    }
    if !missing_components_in(vault, rt_dir).is_empty() {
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

    let layer_dir = write_layer_manifest(vault)?;
    let profile_dir = vault.join("profiles").join(engine_id);

    let mut manifest = StagedManifest {
        engine_id: engine_id.to_string(),
        staged_files: Vec::new(),
        profile_files: Vec::new(),
        session_created_profiles: Vec::new(),
    };

    let stage_result: Result<(), String> = (|| {
        // 1. Read-only binaries (hardlink with atomic copy fallback)
        let mut binaries: Vec<(PathBuf, String)> = vec![
            (vault.join("dfc").join(DFC_ADDON), DFC_ADDON.to_string()),
            (vault.join("dfc").join(DFC_NVNGX), DFC_NVNGX.to_string()),
            (vault.join("feeder").join(FEEDER_ADDON), FEEDER_ADDON.to_string()),
        ];
        for ngx_name in [NGX_DLSS, NGX_DLSSNR, NGX_DLSSD, NGX_DLSSG] {
            if let Some(p) = resolve_ngx_path(vault, rt_dir, ngx_name) {
                binaries.push((p, ngx_name.to_string()));
            }
        }

        for (src, rel) in binaries {
            let dst = exe_dir.join(&rel);
            if dst.exists() {
                continue;
            }
            verify_safe_target_ancestors(&dst, exe_dir)?;
            link_or_copy(&src, &dst)?;
            manifest.staged_files.push(rel);
        }

        // 2. Mutable user-editable configs (always copied, NEVER hardlinked)
        let cfg_dst = exe_dir.join(DFC_CFG);
        if !cfg_dst.exists() {
            let saved_cfg = profile_dir.join(DFC_CFG);
            let src_cfg = if saved_cfg.is_file() {
                saved_cfg
            } else {
                vault.join("dfc").join(DFC_CFG)
            };
            copy_file_atomic(&src_cfg, &cfg_dst)?;
            manifest.staged_files.push(DFC_CFG.to_string());
            manifest.profile_files.push(DFC_CFG.to_string());
        }

        let ini_dst = exe_dir.join(RESHADE_INI);
        if !ini_dst.exists() {
            let saved_ini = profile_dir.join(RESHADE_INI);
            if saved_ini.is_file() {
                copy_file_atomic(&saved_ini, &ini_dst)?;
            } else {
                write_atomic(&ini_dst, DEFAULT_RESHADE_INI.as_bytes())?;
            }
            manifest.staged_files.push(RESHADE_INI.to_string());
            manifest.profile_files.push(RESHADE_INI.to_string());
        }

        // ReShadePreset.ini: restore saved preset if present, else track if ReShade creates one
        let preset_dst = exe_dir.join(RESHADE_PRESET_INI);
        if !preset_dst.exists() {
            let saved_preset = profile_dir.join(RESHADE_PRESET_INI);
            if saved_preset.is_file() {
                copy_file_atomic(&saved_preset, &preset_dst)?;
                manifest.staged_files.push(RESHADE_PRESET_INI.to_string());
                manifest.profile_files.push(RESHADE_PRESET_INI.to_string());
            } else {
                manifest
                    .session_created_profiles
                    .push(RESHADE_PRESET_INI.to_string());
            }
        }

        // dlss5-feed.cfg: restore saved or vault config if present, else track if Feeder creates one
        let feeder_cfg_dst = exe_dir.join(FEEDER_CFG);
        if !feeder_cfg_dst.exists() {
            let saved_fcfg = profile_dir.join(FEEDER_CFG);
            let vault_fcfg = vault.join("feeder").join(FEEDER_CFG);
            if saved_fcfg.is_file() {
                copy_file_atomic(&saved_fcfg, &feeder_cfg_dst)?;
                manifest.staged_files.push(FEEDER_CFG.to_string());
                manifest.profile_files.push(FEEDER_CFG.to_string());
            } else if vault_fcfg.is_file() {
                copy_file_atomic(&vault_fcfg, &feeder_cfg_dst)?;
                manifest.staged_files.push(FEEDER_CFG.to_string());
                manifest.profile_files.push(FEEDER_CFG.to_string());
            } else {
                manifest
                    .session_created_profiles
                    .push(FEEDER_CFG.to_string());
            }
        }

        // 3. Shaders & textures under reshade-shaders/
        let shaders_src = vault.join("shaders");
        if shaders_src.is_dir() {
            for entry in WalkDir::new(&shaders_src)
                .max_depth(MAX_WALK_DEPTH)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel_sub) = entry.path().strip_prefix(&shaders_src) else {
                    continue;
                };
                let rel_str = Path::new("reshade-shaders")
                    .join(rel_sub)
                    .to_string_lossy()
                    .replace('\\', "/");
                if !is_safe_manifest_rel(&rel_str) {
                    continue;
                }
                let dst = exe_dir.join(&rel_str);
                if dst.exists() {
                    continue;
                }
                verify_safe_target_ancestors(&dst, exe_dir)?;
                link_or_copy(entry.path(), &dst)?;
                manifest.staged_files.push(rel_str);
            }
        }

        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        write_atomic(&exe_dir.join(MANIFEST_FILE), &manifest_bytes)?;
        Ok(())
    })();

    if let Err(err) = stage_result {
        rollback_staged_files(exe_dir, &manifest.staged_files);
        let _ = fs::remove_file(exe_dir.join(MANIFEST_FILE));
        return Err(err);
    }

    let restore = Dlss5SessionRestore {
        engine_id: engine_id.to_string(),
        exe_dir: exe_dir.to_path_buf(),
        vault_dir: vault.to_path_buf(),
    };
    let mut journal_map = load_journal_map(journal_path);
    journal_map.insert(engine_id.to_string(), restore.clone());
    if let Err(err) = save_journal_map(journal_path, &journal_map) {
        rollback_staged_files(exe_dir, &manifest.staged_files);
        let _ = fs::remove_file(exe_dir.join(MANIFEST_FILE));
        return Err(err);
    }

    let layer_dir_str = strip_windows_verbatim(&layer_dir);
    let env = build_vulkan_layer_env(
        &layer_dir_str,
        std::env::var("VK_LAYER_PATH").ok(),
        std::env::var("VK_ADD_LAYER_PATH").ok(),
        std::env::var("VK_INSTANCE_LAYERS").ok(),
    );

    Ok((env, restore))
}

/// Prepares (or cleans up) DLSS 5 for an emulated game launch.
/// Returns `(trusted_env, optional_cleanup_handle)`.
pub fn prepare_for_launch(
    engine_id: &str,
    exe_path: &Path,
    enabled: bool,
    is_vulkan: bool,
) -> Result<(HashMap<String, String>, Option<Dlss5SessionRestore>), String> {
    #[cfg(not(windows))]
    {
        let _ = (engine_id, exe_path, enabled, is_vulkan);
        return Ok((HashMap::new(), None));
    }
    #[cfg(windows)]
    {
        let vault = dlss5_dir();
        let rt_dir = runtimes_dir();
        let Some(exe_dir) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) else {
            return Ok((HashMap::new(), None));
        };
        if !enabled || !is_vulkan {
            cleanup_exe_dir_in(&vault, engine_id, exe_dir);
            return Ok((HashMap::new(), None));
        }
        let (env, restore) = stage_for_launch_in(
            &vault,
            &rt_dir,
            engine_id,
            exe_dir,
            &pending_cleanup_journal_path(),
        )?;
        Ok((env, Some(restore)))
    }
}

/// Replays and clears all pending DLSS 5 cleanups left behind by a crash.
pub fn replay_pending_dlss5_cleanup_at(journal_path: &Path) {
    let mut map = load_journal_map(journal_path);
    if map.is_empty() {
        return;
    }
    map.retain(|_, restore| !cleanup_exe_dir_in(&restore.vault_dir, &restore.engine_id, &restore.exe_dir));
    let _ = save_journal_map(journal_path, &map);
}

pub fn replay_pending_dlss5_cleanup() {
    replay_pending_dlss5_cleanup_at(&pending_cleanup_journal_path());
}

/// Cleans up a single emulator's DLSS 5 session under `ENGINE_LOCK` without disturbing other
/// concurrently running emulators in the crash-recovery journal.
pub async fn restore_dlss5_session(restore: Dlss5SessionRestore) {
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    let journal = pending_cleanup_journal_path();
    let _ = tokio::task::spawn_blocking(move || {
        let cleaned = cleanup_exe_dir_in(&restore.vault_dir, &restore.engine_id, &restore.exe_dir);
        if cleaned {
            let mut map = load_journal_map(&journal);
            map.remove(&restore.engine_id);
            let _ = save_journal_map(&journal, &map);
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn fake_pe64() -> Vec<u8> {
        let mut buf = vec![0u8; 160];
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes()); // AMD64
        buf
    }

    fn fake_pe32() -> Vec<u8> {
        let mut buf = fake_pe64();
        buf[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes()); // x86
        buf
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let f = fs::File::create(path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }

    fn write_sfx_exe(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip_bytes = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut zip_bytes);
            let mut zw = zip::ZipWriter::new(cursor);
            let opts = SimpleFileOptions::default();
            for (name, data) in entries {
                zw.start_file(*name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        let mut combined = fake_pe64();
        combined.extend_from_slice(&zip_bytes);
        fs::write(path, combined).unwrap();
    }

    fn seed_complete_vault(vault: &Path) {
        let pe = fake_pe64();
        fs::create_dir_all(vault.join("reshade")).unwrap();
        fs::create_dir_all(vault.join("dfc")).unwrap();
        fs::create_dir_all(vault.join("feeder")).unwrap();
        fs::create_dir_all(vault.join("shaders/Shaders")).unwrap();
        fs::create_dir_all(vault.join("ngx")).unwrap();
        fs::write(vault.join("reshade/ReShade64.dll"), &pe).unwrap();
        fs::write(vault.join("dfc/deep-fried-chicken.addon64"), &pe).unwrap();
        fs::write(vault.join("dfc/deep-fried-chicken.cfg"), b"default_cfg=1\n").unwrap();
        fs::write(vault.join("dfc/deep-fried-chicken-nvngx.dll"), &pe).unwrap();
        fs::write(vault.join("feeder/dlss5-feed.addon64"), &pe).unwrap();
        fs::write(vault.join("shaders/Shaders/lumenite_Kernel.fx"), b"// kernel").unwrap();
        fs::write(vault.join("ngx/nvngx_dlss.dll"), &pe).unwrap();
        fs::write(vault.join("ngx/nvngx_dlssnr.dll"), &pe).unwrap();
    }

    #[test]
    fn validates_pe64_and_rejects_32bit_and_junk() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-pe-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let p64 = root.join("ok64.dll");
        let p32 = root.join("bad32.dll");
        let junk = root.join("junk.dll");
        fs::write(&p64, fake_pe64()).unwrap();
        fs::write(&p32, fake_pe32()).unwrap();
        fs::write(&junk, b"not a pe binary at all").unwrap();

        assert!(is_valid_pe64_file(&p64));
        assert!(!is_valid_pe64_file(&p32));
        assert!(!is_valid_pe64_file(&junk));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn imports_reshade_sfx_addon_and_rejects_normal_reshade_setup() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-sfx-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        fs::create_dir_all(&root).unwrap();

        let normal_exe = root.join("ReShade_Setup_6.8.0.exe");
        write_sfx_exe(&normal_exe, &[("ReShade64.dll", &fake_pe64())]);
        assert_eq!(
            import_from_path_into(&normal_exe, &vault, &rt).unwrap_err(),
            "DLSS5_RESHADE_NOT_ADDON"
        );

        let addon_exe = root.join("ReShade_Setup_6.8.0_Addon.exe");
        write_sfx_exe(
            &addon_exe,
            &[("ReShade32.dll", &fake_pe32()), ("ReShade64.dll", &fake_pe64())],
        );
        let res = import_from_path_into(&addon_exe, &vault, &rt).unwrap();
        assert_eq!(res.imported_files, vec!["ReShade64.dll".to_string()]);
        assert!(res.status.reshade.present);
        assert!(res.status.has_vault_files);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scoped_imports_prevent_supply_chain_overwrite_of_byo_binaries() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-scope-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        fs::create_dir_all(&root).unwrap();

        let pe = fake_pe64();
        let poisoned_shaders = root.join("lumenite.zip");
        write_zip(
            &poisoned_shaders,
            &[
                ("LumeniteFX/Shaders/lumenite_Kernel.fx", b"// ok"),
                ("LumeniteFX/ReShade64.dll", &pe),
                ("LumeniteFX/nvngx_dlss.dll", &pe),
                ("LumeniteFX/deep-fried-chicken.addon64", &pe),
            ],
        );
        let res =
            import_from_path_scoped(&poisoned_shaders, &vault, &rt, ImportScope::ShadersOnly)
                .unwrap();
        assert!(res.status.shaders.present);
        assert!(!vault.join("reshade/ReShade64.dll").exists());
        assert!(!vault.join("ngx/nvngx_dlss.dll").exists());
        assert!(!vault.join("dfc/deep-fried-chicken.addon64").exists());

        // Feeder-only scope accepts dlss5-feed.addon64 + dlss5-feed.cfg + shaders, rejects ReShade64.dll
        let poisoned_feeder = root.join("feeder.zip");
        write_zip(
            &poisoned_feeder,
            &[
                ("dlss5-feed.addon64", &pe),
                ("dlss5-feed.cfg", b"mode=1\n"),
                ("Shaders/DLSS5_Feed.fx", b"// feed"),
                ("ReShade64.dll", &pe),
            ],
        );
        let res2 =
            import_from_path_scoped(&poisoned_feeder, &vault, &rt, ImportScope::FeederOnly)
                .unwrap();
        assert!(res2.status.feeder.present);
        assert!(vault.join("feeder/dlss5-feed.cfg").is_file());
        assert!(!vault.join("reshade/ReShade64.dll").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn feeder_shader_alone_does_not_mark_lumenite_present_and_has_vault_files_ignores_runtimes() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-fp-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        fs::create_dir_all(vault.join("shaders/Shaders")).unwrap();
        fs::create_dir_all(&rt).unwrap();

        fs::write(rt.join("nvngx_dlss.dll"), fake_pe64()).unwrap();
        let st_empty = inspect_status_in(&vault, &rt);
        assert!(st_empty.ngx_dlss.present, "fallback from runtimes/ works");
        assert!(!st_empty.has_vault_files, "has_vault_files must ignore runtimes/ fallback");

        fs::write(vault.join("shaders/Shaders/DLSS5_Feed.fx"), b"// feeder only").unwrap();
        let st_feed_only = inspect_status_in(&vault, &rt);
        assert!(!st_feed_only.shaders.present, "DLSS5_Feed.fx alone must not satisfy LumeniteFX");
        assert!(st_feed_only.has_vault_files);

        fs::write(vault.join("shaders/Shaders/lumenite_Kernel.fx"), b"// kernel").unwrap();
        assert!(inspect_status_in(&vault, &rt).shaders.present);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn imports_full_pack_folder_with_runtimes_fallback_and_blocks_zip_slip() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-pack-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        let src = root.join("incoming");
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&src).unwrap();

        fs::write(rt.join("nvngx_dlss.dll"), fake_pe64()).unwrap();

        let pe = fake_pe64();
        write_sfx_exe(&src.join("ReShade_Setup_6.8.0_Addon.exe"), &[("ReShade64.dll", &pe)]);
        write_zip(
            &src.join("dfc.zip"),
            &[
                ("deep-fried-chicken.addon64", &pe),
                ("deep-fried-chicken.cfg", b"[DFC]\nEnabled=1\n"),
                ("deep-fried-chicken-nvngx.dll", &pe),
                ("../evil.dll", &pe),
            ],
        );
        write_zip(&src.join("feeder.zip"), &[("dlss5-feed.addon64", &pe)]);
        write_zip(
            &src.join("LumeniteFX-main.zip"),
            &[
                ("LumeniteFX-main/Shaders/lumenite_Kernel.fx", b"// shader"),
                ("LumeniteFX-main/Textures/noise.png", b"pngbytes"),
                ("LumeniteFX-main/Shaders/bad.exe", &pe),
            ],
        );
        fs::write(src.join("nvngx_dlssnr.dll"), &pe).unwrap();

        let res = import_from_path_into(&src, &vault, &rt).unwrap();
        assert!(res.status.reshade.present);
        assert!(res.status.dfc.present);
        assert_eq!(res.status.dfc.file_count, 3);
        assert!(res.status.feeder.present);
        assert!(res.status.shaders.present);
        assert!(res.status.ngx_dlss.present);
        assert!(res.status.ngx_dlssnr.present);
        assert!(res.status.missing_components.is_empty());
        assert!(!vault.join("shaders/Shaders/bad.exe").exists());
        assert!(!root.join("evil.dll").exists());
        assert!(vault.join("shaders/Shaders/lumenite_Kernel.fx").is_file());
        assert!(vault.join("shaders/Textures/noise.png").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stages_preserves_presets_handles_concurrent_engines_and_blocks_manifest_traversal() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-stage-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        let eden_dir = root.join("eden");
        let dolphin_dir = root.join("dolphin");
        let journal = root.join("pending-dlss5-cleanup.json");
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&eden_dir).unwrap();
        fs::create_dir_all(&dolphin_dir).unwrap();
        seed_complete_vault(&vault);

        // Pre-existing file inside Eden dir must never be overwritten or deleted
        fs::write(eden_dir.join("nvngx_dlss.dll"), b"own-emulator-dll").unwrap();

        let (env_eden, restore_eden) =
            stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal).unwrap();
        let (_env_dolphin, restore_dolphin) =
            stage_for_launch_in(&vault, &rt, "dolphin", &dolphin_dir, &journal).unwrap();

        // Layer JSON uses Mango's isolated layer name & spec 1.1.0
        assert!(env_eden
            .get("VK_INSTANCE_LAYERS")
            .is_some_and(|v| v.contains(MANGO_LAYER_NAME)));
        assert_eq!(
            env_eden.get("DISABLE_VK_LAYER_reshade_1").map(String::as_str),
            Some("1")
        );
        let layer_json = fs::read_to_string(vault.join("layer/ReShade64.json")).unwrap();
        assert!(layer_json.contains("\"1.1.0\""));
        assert!(layer_json.contains(MANGO_LAYER_NAME));
        assert!(fs::read_to_string(eden_dir.join("ReShade.ini"))
            .unwrap()
            .contains("PresetPath=.\\ReShadePreset.ini"));
        assert_eq!(fs::read(eden_dir.join("nvngx_dlss.dll")).unwrap(), b"own-emulator-dll");

        // Both concurrent engines are tracked in the journal map
        let jmap = load_journal_map(&journal);
        assert!(jmap.contains_key("eden") && jmap.contains_key("dolphin"));

        // Simulate ReShade creating ReShadePreset.ini + user editing DFC config during session
        fs::write(eden_dir.join("deep-fried-chicken.cfg"), b"user_tuned=42\n").unwrap();
        fs::write(eden_dir.join("ReShadePreset.ini"), b"Techniques=lumenite_Kernel\n").unwrap();

        // Poison manifest engine_id & profile_files to confirm traversal is ignored on cleanup
        let mpath = eden_dir.join(MANIFEST_FILE);
        let mut poisoned: StagedManifest =
            serde_json::from_slice(&fs::read(&mpath).unwrap()).unwrap();
        poisoned.engine_id = "../../escaped".into();
        poisoned.profile_files.push("../outside.txt".into());
        fs::write(&mpath, serde_json::to_vec(&poisoned).unwrap()).unwrap();

        // Clean up ONLY Eden; Dolphin's journal entry & staged files must stay intact
        assert!(cleanup_exe_dir_in(&vault, &restore_eden.engine_id, &restore_eden.exe_dir));
        let mut after_eden = load_journal_map(&journal);
        after_eden.remove("eden");
        save_journal_map(&journal, &after_eden).unwrap();
        assert!(journal.exists());
        assert!(load_journal_map(&journal).contains_key("dolphin"));
        assert!(dolphin_dir.join("deep-fried-chicken.addon64").is_file());
        assert!(!vault.join("escaped").exists());

        // Pre-existing file survived, ReShadePreset.ini & DFC config were preserved & cleaned
        assert_eq!(fs::read(eden_dir.join("nvngx_dlss.dll")).unwrap(), b"own-emulator-dll");
        assert!(!eden_dir.join("ReShadePreset.ini").exists());
        assert!(vault.join("profiles/eden/ReShadePreset.ini").is_file());

        // Next Eden launch restores BOTH DFC config and ReShadePreset.ini
        let _ = stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal).unwrap();
        assert_eq!(
            fs::read_to_string(eden_dir.join("deep-fried-chicken.cfg")).unwrap(),
            "user_tuned=42\n"
        );
        assert_eq!(
            fs::read_to_string(eden_dir.join("ReShadePreset.ini")).unwrap(),
            "Techniques=lumenite_Kernel\n"
        );

        // Full crash-recovery replay cleans BOTH Eden and Dolphin and removes the journal
        replay_pending_dlss5_cleanup_at(&journal);
        assert!(!journal.exists());
        assert!(!eden_dir.join(MANIFEST_FILE).exists());
        assert!(!dolphin_dir.join(MANIFEST_FILE).exists());
        let _ = restore_dolphin;
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_incomplete_vault_and_honors_existing_vk_layer_path() {
        let root = std::env::temp_dir().join(format!("mango-dlss5-inc-{}", uuid::Uuid::new_v4()));
        let vault = root.join("vault");
        let rt = root.join("rt");
        let exe_dir = root.join("cemu");
        let journal = root.join("journal.json");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&exe_dir).unwrap();

        assert_eq!(
            stage_for_launch_in(&vault, &rt, "cemu", &exe_dir, &journal).unwrap_err(),
            "DLSS5_INCOMPLETE"
        );

        // When VK_LAYER_PATH is already set (e.g. Vulkan SDK), merge into VK_LAYER_PATH (not VK_ADD_LAYER_PATH)
        let with_vk_path = build_vulkan_layer_env(
            r"C:\Mango\dlss5\layer",
            Some(r"C:\VulkanSDK\Bin".into()),
            None,
            Some("VK_LAYER_OBS_HOOK".into()),
        );
        assert_eq!(
            with_vk_path.get("VK_LAYER_PATH").map(String::as_str),
            Some(r"C:\VulkanSDK\Bin;C:\Mango\dlss5\layer")
        );
        assert!(!with_vk_path.contains_key("VK_ADD_LAYER_PATH"));
        assert_eq!(
            with_vk_path.get("VK_INSTANCE_LAYERS").map(String::as_str),
            Some("VK_LAYER_OBS_HOOK;VK_LAYER_MANGO_reshade")
        );

        // Otherwise use VK_ADD_LAYER_PATH
        let default_env = build_vulkan_layer_env(r"C:\Mango\dlss5\layer", None, None, None);
        assert_eq!(
            default_env.get("VK_ADD_LAYER_PATH").map(String::as_str),
            Some(r"C:\Mango\dlss5\layer")
        );
        assert!(!default_env.contains_key("VK_LAYER_PATH"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn picks_feeder_zip_from_github_only_and_skips_drafts_and_32bit() {
        let releases = vec![
            GhRelease {
                draft: true,
                assets: vec![GhAsset {
                    name: "draft.zip".into(),
                    browser_download_url:
                        "https://github.com/jlrouzies-fr/DLSS5-Feeder/releases/download/v0.1/draft.zip"
                            .into(),
                }],
            },
            GhRelease {
                draft: false,
                assets: vec![
                    GhAsset {
                        name: "evil.zip".into(),
                        browser_download_url: "https://evil.example.com/evil.zip".into(),
                    },
                    GhAsset {
                        name: "DLSS5-Feeder-x86.zip".into(),
                        browser_download_url:
                            "https://github.com/jlrouzies-fr/DLSS5-Feeder/releases/download/v0.2/DLSS5-Feeder-x86.zip"
                                .into(),
                    },
                    GhAsset {
                        name: "dlss5-feed.addon64".into(),
                        browser_download_url:
                            "https://github.com/jlrouzies-fr/DLSS5-Feeder/releases/download/v0.2/dlss5-feed.addon64"
                                .into(),
                    },
                    GhAsset {
                        name: "DLSS5-Feeder-v0.2.zip".into(),
                        browser_download_url:
                            "https://objects.githubusercontent.com/dlss5/DLSS5-Feeder-v0.2.zip"
                                .into(),
                    },
                ],
            },
        ];
        let picked = pick_feeder_asset(&releases).expect("should pick valid GitHub x64 zip");
        assert_eq!(picked.0, "DLSS5-Feeder-v0.2.zip");
        assert!(!is_github_asset_url("https://evil.example.com/a.zip"));
        assert!(!is_github_asset_url("http://github.com/a.zip"));
    }

    #[test]
    fn rposition_maps_nested_textures_under_parent_shaders_folder_cleanly() {
        let p = Path::new(r"C:\Games\Shaders\LumeniteFX\Textures\lut.png");
        assert_eq!(
            classify_rel_path(p, ImportScope::All),
            Some(TargetSlot::Shader(PathBuf::from("shaders/Textures/lut.png")))
        );
    }

    #[test]
    fn strips_windows_verbatim_prefixes_cleanly() {
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\C:\Users\Mango\dlss5\layer")),
            r"C:\Users\Mango\dlss5\layer"
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\UNC\server\share\dlss5")),
            r"\\server\share\dlss5"
        );
    }
}
