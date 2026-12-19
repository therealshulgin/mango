//! Community DLSS 5 vault and isolated per-launch Vulkan injector for emulators.
//!
//! Security & licensing boundaries:
//! - Strictly BYO: the player brings every file (NVIDIA NGX DLLs, ReShade Add-on, Deep Fried
//!   Chicken, DLSS5-Feeder, shaders). Mango never bundles nor downloads any of them.
//! - Every imported `.dll` / `.addon64` is verified as a 64-bit PE binary (`AMD64`).
//!   Unsigned community-patched `nvngx_dlssnr.dll` (RTX 20/30/40) is accepted with explicit
//!   `nvidia_signed: Some(false)` telemetry instead of silently failing.
//! - Zero Windows Registry edits: uses a Mango-scoped explicit Vulkan layer manifest
//!   (`VK_LAYER_MANGO_reshade`, `file_format_version: 1.1.0`) and manifest-tracked staging
//!   with per-engine crash-recovery journals and user preset/config preservation on exit.

use crate::config::{app_data_dir, dlss5_dir, runtimes_dir, write_atomic};
use crate::guards::{is_device_name, lock_recover, retrying, stays_in_root_on_disk};
use crate::models::{Dlss5AddonStatus, Dlss5ComponentStatus, Dlss5ImportResult, Dlss5Status};
use crate::runtimes::{read_pe_file_version, signer_subject};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

mod brought;
mod index;
mod plan;
mod settings;
mod status;
mod import;
mod stage;
mod cleanup;
pub use self::settings::{set_level, try_again};
pub use self::status::inspect_status;
pub use self::import::{import_from_paths, clear_vault, set_addon_enabled};
pub use self::stage::{prepare_for_launch, ready_for_a_game};
pub use self::cleanup::{cleanup_exe_dir_in, replay_pending_dlss5_cleanup, restore_dlss5_session};
pub(crate) use self::status::{missing_components_in};
#[allow(unused_imports)]
use self::settings::*;
#[allow(unused_imports)]
use self::status::*;
#[allow(unused_imports)]
use self::import::*;
#[allow(unused_imports)]
use self::stage::*;
#[allow(unused_imports)]
use self::cleanup::*;

/// The names of the PC's graphics cards; `None` when the system did not say: never taken for a PC without an RTX.
type Cards<'a> = Option<&'a [String]>;

/// Held while the vault is written or laid out: an import, its emptying, the status that sets it out again or puts in
/// place the DLL games get, and a game's start. Never while asking the system for its graphics cards.
static VAULT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Files an import looks at, in all its folders and archives
const MAX_ZIP_ENTRIES: usize = 20_000;
/// One file: NVIDIA's neural rendering DLL alone is 158 MB
const MAX_SINGLE_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// What an import takes out of its archives, all together
const MAX_TOTAL_EXTRACT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_CFG_BYTES: u64 = 1024 * 1024;
const MAX_WALK_DEPTH: usize = 8;

const RESHADE_DLL: &str = "ReShade64.dll";
const DFC_ADDON: &str = "deep-fried-chicken.addon64";
const DFC_CFG: &str = "deep-fried-chicken.cfg";
const DFC_NVNGX: &str = "deep-fried-chicken-nvngx.dll";
/// From 7.0 on, what lets it work on Vulkan: without it, it loads and never runs.
const DFC_PRESENT: &str = "deep-fried-chicken-present-support.dll";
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

/// ReShade's settings for a new player. Its tutorial counts as done: undone, its banner stays over the game.
#[cfg_attr(not(windows), allow(dead_code))]
const DEFAULT_RESHADE_INI: &str = "\
[ADDON]\r\n\
AddonPath=.\\\r\n\
DisabledAddons=\r\n\
\r\n\
[GENERAL]\r\n\
EffectSearchPaths=.\\reshade-shaders\\Shaders\\**\r\n\
TextureSearchPaths=.\\reshade-shaders\\Textures\\**\r\n\
PresetPath=.\\ReShadePreset.ini\r\n\
\r\n\
[OVERLAY]\r\n\
TutorialProgress=4\r\n";

const SHADER_ALLOWED_EXTS: &[&str] = &[
    "fx", "fxh", "addonfx", "png", "jpg", "jpeg", "dds", "bmp", "tga", "lut", "cube",
];

/// Where the Feeder is kept: among the add-ons the player brought, or where an earlier Mango put it and still looks
/// for it, until the vault is set out again.
fn feeder_dir(vault: &Path) -> PathBuf {
    let among_addons = vault.join("addons").join(self::index::FEEDER_ID);
    if among_addons.join(FEEDER_ADDON).is_file() || !vault.join("feeder").join(FEEDER_ADDON).is_file() {
        among_addons
    } else {
        vault.join("feeder")
    }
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
    /// The folders Mango made beside the emulator (`DeepFriedChicken`...): taken away after the game when empty
    #[serde(default)]
    created_dirs: Vec<String>,
    /// The logs the session may write beside the emulator, taken to `logs/<emulator>/` after it
    #[serde(default)]
    logs: Vec<String>,
    /// Those already there before the game: the player's, copied but never taken
    #[serde(default)]
    logs_before: Vec<String>,
    /// When the files were laid out (Unix seconds): a log older than that is not the session's
    #[serde(default)]
    staged_at: u64,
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

/// Settings a game wrote: a file a power cut left empty, or full of zeros, is none (G-4).
fn is_sound_setting(path: &Path) -> bool {
    let fits = fs::metadata(path).is_ok_and(|meta| meta.is_file() && (1..=4 * MAX_CFG_BYTES).contains(&meta.len()));
    fits && fs::read(path).is_ok_and(|bytes| !bytes.contains(&0))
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

#[cfg(test)]
mod tests;
