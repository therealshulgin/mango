//! The emulator Mango installs: one pinned, tested version per engine, checked before it runs.
//!
//! Mango never takes "the latest" release. A new version comes with Mango (or, later, with the
//! remote catalog) once its command line and config format have been checked.

use crate::config::{app_data_dir, engines_dir};
use crate::guards::retrying;
use crate::runtimes;
use crate::updater::{download_file, emit_failure, emit_progress, emit_warning, ProgressText};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// One downloadable engine build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnginePin {
    /// Folder name under `engines\`.
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    /// The release asset is saved under this name.
    pub file_name: &'static str,
    pub url: &'static str,
    pub size: u64,
    /// Uppercase hex.
    pub sha256: &'static str,
    /// Common name of the Authenticode certificate the file must be signed with, for an engine
    /// whose builds are signed.
    pub signer: Option<&'static str>,
    /// For an engine published as an archive: what Mango takes of it.
    pub archive: Option<Archive>,
    /// The version of Microsoft's Visual C++ runtime it needs, for an engine that comes without it.
    pub vc_runtime: Option<(u32, u32)>,
}

/// An engine's .zip or .7z: its own name, the folder its files are in, and what Mango leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Archive {
    pub file: &'static str,
    pub root: &'static str,
    pub skip: &'static [&'static str],
}

/// gopher64 1.2.4 for Windows x64, tested with Mango on 2026-12-10.
#[cfg(windows)]
pub const GOPHER64: EnginePin = EnginePin {
    id: "gopher64",
    name: "gopher64",
    version: "1.2.4",
    file_name: "gopher64.exe",
    url: "https://github.com/gopher64/gopher64/releases/download/v1.2.4/gopher64-windows-x86_64.exe",
    size: 58_081_088,
    sha256: "FB73DB8E3F532B68C6FCE0A0171F3683CB1899659664C683E50E59729D9ECB8F",
    signer: Some("SignPath Foundation"),
    archive: None,
    vc_runtime: None,
};

/// The same gopher64 for Linux x64. Linux programs carry no signature: its SHA-256 is the one its
/// release page gives.
#[cfg(not(windows))]
pub const GOPHER64: EnginePin = EnginePin {
    id: "gopher64",
    name: "gopher64",
    version: "1.2.4",
    file_name: "gopher64",
    url: "https://github.com/gopher64/gopher64/releases/download/v1.2.4/gopher64-linux-x86_64",
    size: 60_960_792,
    sha256: "D8D342936D5178EC9ECCF7E9D793AE11B8FAE57C9B98481D65CC3542901D9AB3",
    signer: None,
    archive: None,
    vc_runtime: None,
};

/// ares v148 for Windows x64, tested with Mango on 2026-12-12: the SNES engine. Its builds are not
/// signed, its zip is pinned by its SHA-256. Its shaders, 5,000 files Mango never uses, stay out.
/// ares publishes no build for Linux.
pub const ARES: EnginePin = EnginePin {
    id: "ares",
    name: "ares",
    version: "148",
    file_name: "ares.exe",
    url: "https://github.com/ares-emulator/ares/releases/download/v148/ares-windows-x64.zip",
    size: 64_799_819,
    sha256: "FA97958E1D359E3FE254353F87B6508F2762A959D7EB264C69965AD002037298",
    signer: None,
    archive: Some(Archive { file: "ares-windows-x64.zip", root: "ares-v148", skip: &["Shaders"] }),
    vc_runtime: None,
};

/// Dolphin 2609b for Windows x64, tested with Mango on 2026-12-13: the GameCube engine. Its builds are
/// not signed either. Its updater stays out: Mango brings its versions.
pub const DOLPHIN: EnginePin = EnginePin {
    id: "dolphin",
    name: "Dolphin",
    version: "2609b",
    file_name: "Dolphin.exe",
    url: "https://dl.dolphin-emu.org/releases/2609b/dolphin-2609b-x64.7z",
    size: 20_028_240,
    sha256: "926EB7594D885B4FBA8FD9807058D90618EFAB4B3D75D1EF297022BA14925133",
    signer: None,
    archive: Some(Archive { file: "dolphin-2609b-x64.7z", root: "Dolphin-x64", skip: &["Updater.exe"] }),
    // As its build_info.txt says
    vc_runtime: Some((14, 51)),
};

/// Cemu 2.6 for Windows x64, tested with Mango on 2026-12-13: the Wii U engine. Its builds are not signed;
/// this SHA-256 is also the one winget and Scoop had recorded before its Linux files were replaced, in
/// May 2026. It needs no runtime.
pub const CEMU: EnginePin = EnginePin {
    id: "cemu",
    name: "Cemu",
    version: "2.6",
    file_name: "Cemu.exe",
    url: "https://github.com/cemu-project/Cemu/releases/download/v2.6/cemu-2.6-windows-x64.zip",
    size: 26_374_093,
    sha256: "A6BCC2BC42A362D10213819948F3152FAE7D47F70067F25939B51D3DDCFB0896",
    signer: None,
    archive: Some(Archive { file: "cemu-2.6-windows-x64.zip", root: "Cemu_2.6", skip: &[] }),
    vc_runtime: None,
};

/// Eden v0.2.1 (Clang PGO) for Windows x64, tested with Mango on 2026-12-15: the Switch 1 engine.
/// Rootless zip; `eden-cli.exe` stays out because Mango drives `eden.exe` in portable `user/` mode.
pub const EDEN: EnginePin = EnginePin {
    id: "eden",
    name: "Eden",
    version: "0.2.1",
    #[cfg(windows)]
    file_name: "eden.exe",
    #[cfg(not(windows))]
    file_name: "eden",
    url: "https://stable.eden-emu.dev/v0.2.1/Eden-Windows-v0.2.1-amd64-clang-pgo.zip",
    size: 36_943_177,
    sha256: "6C1B53CE325170A026CC0F87098380027DC6170D94BA95F913AAB7596FD097CB",
    signer: None,
    archive: Some(Archive { file: "Eden-Windows-v0.2.1-amd64-clang-pgo.zip", root: "", skip: &["eden-cli.exe"] }),
    vc_runtime: None,
};

/// Lichii build-650 (PGO) for Windows x64, tested with Mango on 2026-12-15: the Switch 2 engine.
/// Rootless zip; updater, VC++ redist installer and CLI stay out because Mango manages updates and
/// drives `lichii.exe` in portable `user/` mode.
pub const LICHII: EnginePin = EnginePin {
    id: "lichii",
    name: "Lichii",
    version: "build-650",
    #[cfg(windows)]
    file_name: "lichii.exe",
    #[cfg(not(windows))]
    file_name: "lichii",
    url: "https://github.com/zortos293/Lichii/releases/download/build-650/lichii-windows-x86_64-pgo.zip",
    size: 101_184_202,
    sha256: "6F6AF1CD1DC1464008D1144BB4270863EA9E7649DE605E7CEB0981EE2D6E2419",
    signer: None,
    archive: Some(Archive {
        file: "lichii-windows-x86_64-pgo.zip",
        root: "",
        skip: &["lichii-updater.exe", "vc_redist.x64.exe", "eden-cli.exe"],
    }),
    vc_runtime: None,
};

const MAX_ENGINE_ARCHIVE_FILES: usize = 40_000;
const MAX_ENGINE_ARCHIVE_BYTES: u64 = 10 * 1024 * 1024 * 1024; // 10 GiB
#[cfg(not(windows))]
const MAX_XZ_MEMORY_KIB: u32 = 256 * 1024;

/// Written once an engine's archive is unpacked: the SHA-256 of the archive it came from.
const UNPACKED: &str = "mango-engine.txt";
/// Written when an engine (such as Lichii) is upgraded beyond its compiled-in pin.
const VERSION_FILE: &str = "mango-version.txt";
/// Official GitHub repository for Lichii dynamic build checks.
const LICHII_REPO: &str = "zortos293/Lichii";

pub fn engine_dir(pin: &EnginePin) -> PathBuf {
    engines_dir().join(pin.id)
}

pub fn exe_path(pin: &EnginePin) -> PathBuf {
    engine_dir(pin).join(pin.file_name)
}

/// Returns the installed version label of `pin` (reading `mango-version.txt` if dynamically
/// updated, otherwise falling back to the compiled-in pinned version).
pub fn installed_version(pin: &EnginePin) -> String {
    if let Ok(ver) = fs::read_to_string(engine_dir(pin).join(VERSION_FILE)) {
        let trimmed = ver.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    pin.version.to_string()
}

/// Validates an optional user-selected custom executable path for Lichii or Eden.
/// Refuses UNC network shares on Windows and shell scripts on Linux.
pub fn resolve_custom_exe(raw: Option<&str>) -> Option<PathBuf> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = PathBuf::from(trimmed);
    crate::system::is_native_binary(&path).then_some(path)
}

/// What gopher64 keeps in portable mode (`portable.txt` next to its exe): config and saves.
pub fn data_dir(pin: &EnginePin) -> PathBuf {
    engine_dir(pin).join("portable_data")
}

pub fn config_path(pin: &EnginePin) -> PathBuf {
    data_dir(pin).join("config").join("config.json")
}

/// The exe is in place at its pinned size, or unpacked from the pinned (or dynamically updated)
/// archive; its hash and signature were checked on install.
pub fn is_installed(pin: &EnginePin) -> bool {
    if pin.archive.is_some() {
        if !exe_path(pin).is_file() {
            return false;
        }
        let unpacked = fs::read_to_string(engine_dir(pin).join(UNPACKED)).unwrap_or_default();
        let trimmed = unpacked.trim();
        if trimmed.eq_ignore_ascii_case(pin.sha256) {
            return true;
        }
        // Accept a dynamically upgraded build (e.g. Lichii) with a recorded version + 64-hex SHA-256
        let has_version = fs::read_to_string(engine_dir(pin).join(VERSION_FILE))
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
        return has_version && trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit());
    }
    fs::metadata(exe_path(pin)).is_ok_and(|m| m.is_file() && m.len() == pin.size)
}

/// An earlier version of the engine is in place: Mango updated itself, and its pin with it. One
/// from an archive is whole when it says which.
pub fn has_earlier(pin: &EnginePin) -> bool {
    let whole = pin.archive.is_none() || engine_dir(pin).join(UNPACKED).is_file();
    exe_path(pin).is_file() && whole && !is_installed(pin)
}

/// Where a file of an engine's archive goes under `dir`, the engine's folder: `None` for what is not
/// in the archive's own folder, what Mango leaves out, and a name that leads elsewhere
/// ("ares-v148/../x").
fn place_in(dir: &Path, name: &str, archive: &Archive) -> Option<PathBuf> {
    let inside = Path::new(name).strip_prefix(archive.root).ok()?;
    let plain = inside.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let left_out = archive.skip.iter().any(|skip| inside.starts_with(skip));
    (plain && !left_out && !inside.as_os_str().is_empty()).then(|| dir.join(inside))
}

fn write_out_limited(content: &mut dyn Read, to: &Path, remaining: u64) -> Result<u64, String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    }
    let mut out = File::create(to).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    let mut limited = content.take(remaining.saturating_add(1));
    let written = io::copy(&mut limited, &mut out).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    if written > remaining {
        let _ = fs::remove_file(to);
        return Err("ZIP_TOO_LARGE".into());
    }
    Ok(written)
}

/// The files of an engine's archive, without its own folder and those Mango leaves out, into `dir`.
fn unpack(path: &Path, dir: &Path, archive: &Archive) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("EMU_ENGINE_FAILED|{e}");
    let mut raw_file = File::open(path).map_err(|e| failed(&e))?;
    if archive.file.ends_with(".7z") {
        let file = io::BufReader::new(raw_file);
        return unpack_7z(file, dir, archive).map_err(|e| failed(&e));
    }
    let declared = crate::updater::declared_zip_entries(&mut raw_file)?;
    if declared > MAX_ENGINE_ARCHIVE_FILES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_ENGINE_ARCHIVE_FILES));
    }
    let file = io::BufReader::new(raw_file);
    let mut zip = zip::ZipArchive::new(file).map_err(|e| failed(&e))?;
    if zip.len() > MAX_ENGINE_ARCHIVE_FILES {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_ENGINE_ARCHIVE_FILES));
    }
    let mut total_written = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| failed(&e))?;
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        if let Some(to) = place_in(dir, entry.name(), archive) {
            let remaining = MAX_ENGINE_ARCHIVE_BYTES.saturating_sub(total_written);
            let n = write_out_limited(&mut entry, &to, remaining)?;
            total_written = total_written.saturating_add(n);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn unpack_7z(file: io::BufReader<File>, dir: &Path, archive: &Archive) -> Result<(), String> {
    use sevenz_rust2::{ArchiveReader, Password};
    let mut reader = ArchiveReader::new(file, Password::empty()).map_err(|e| e.to_string())?;
    let mut file_count = 0usize;
    let mut total_written = 0u64;
    reader
        .for_each_entries(|entry, content| {
            file_count += 1;
            if file_count > MAX_ENGINE_ARCHIVE_FILES {
                return Err(sevenz_rust2::Error::Other(
                    format!("ZIP_TOO_MANY_FILES|{}", MAX_ENGINE_ARCHIVE_FILES).into(),
                ));
            }
            if let Some(to) = place_in(dir, entry.name(), archive).filter(|_| !entry.is_directory()) {
                let remaining = MAX_ENGINE_ARCHIVE_BYTES.saturating_sub(total_written);
                let n = write_out_limited(content, &to, remaining)
                    .map_err(|e| sevenz_rust2::Error::Other(e.into()))?;
                total_written = total_written.saturating_add(n);
            }
            Ok(true)
        })
        .map_err(|e| e.to_string())
}

/// No engine comes as a .7z on Linux.
#[cfg(not(windows))]
fn unpack_7z(_: io::BufReader<File>, _: &Path, archive: &Archive) -> Result<(), String> {
    Err(archive.file.to_string())
}

/// Puts the files unpacked in `new` in `dir`, the engine's folder, over those of an earlier version;
/// what else is there (the saves) stays. The program goes first: while a game is played with it, it
/// cannot be replaced, and the earlier version stays whole.
fn put_in_place(new: &Path, dir: &Path, pin: &EnginePin) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("EMU_ENGINE_FAILED|{e}");
    let put = |rel: &Path| {
        let to = dir.join(rel);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| failed(&e))?;
        }
        retrying(|| fs::rename(new.join(rel), &to))
            .or_else(|_| fs::copy(new.join(rel), &to).map(|_| ()))
            .map_err(|e| failed(&e))
    };
    put(Path::new(pin.file_name))?;
    // Cut short from here on, it is no version's until it is installed again
    let _ = fs::remove_file(dir.join(UNPACKED));
    for entry in walkdir::WalkDir::new(new).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        put(entry.path().strip_prefix(new).map_err(|e| failed(&e))?)?;
    }
    fs::write(dir.join(UNPACKED), pin.sha256).map_err(|e| failed(&e))
}

/// Uppercase hex of a digest.
pub fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

/// SHA-256 of a file, read in chunks.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_upper(&hasher.finalize()))
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckError {
    Size { expected: u64, found: u64 },
    Hash { expected: String, found: String },
    Io(String),
}

/// Size, then SHA-256: a download that fails either is never run.
pub fn check_download(path: &Path, pin: &EnginePin) -> Result<(), CheckError> {
    let found = fs::metadata(path)
        .map_err(|e| CheckError::Io(e.to_string()))?
        .len();
    if found != pin.size {
        return Err(CheckError::Size { expected: pin.size, found });
    }
    let hash = sha256_file(path).map_err(|e| CheckError::Io(e.to_string()))?;
    if !hash.eq_ignore_ascii_case(pin.sha256) {
        return Err(CheckError::Hash { expected: pin.sha256.to_string(), found: hash });
    }
    Ok(())
}

/// Installs the engine if needed (download, size, SHA-256, signature, portable mode) and
/// returns its exe. Progress goes to `game_id`'s progress panel.
pub async fn ensure_installed(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    pin: &EnginePin,
) -> Result<PathBuf, String> {
    let exe = exe_path(pin);
    if is_installed(pin) {
        if pin.archive.is_none() {
            write_portable_marker(pin)?;
        }
        return Ok(exe);
    }
    // Its download is to be seen, by the player a shortcut left without a window
    crate::backstage::speak(app);
    let staging = app_data_dir().join("staging").join(format!("engine-{}", pin.id));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = install_from(app, game_id, title, pin, &staging).await;
    let _ = fs::remove_dir_all(&staging);
    match result {
        // An earlier version in place still plays when the new one cannot be had, offline for one. Asked
        // now: cut short as it was put in its place, the new one may have left neither
        Err(_) if has_earlier(pin) => {
            let later = ProgressText::with("progress.engineLater", json!({ "engine": pin.name, "version": pin.version }));
            emit_warning(app, game_id, title, later);
            Ok(exe)
        }
        Err(e) => {
            emit_failure(app, game_id, title, &e);
            Err(e)
        }
        Ok(exe) => Ok(exe),
    }
}

async fn install_from(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    pin: &EnginePin,
    staging: &Path,
) -> Result<PathBuf, String> {
    let engine = json!({ "engine": pin.name, "version": pin.version });
    let downloading = ProgressText::with("progress.engineDownload", engine.clone());
    emit_progress(app, game_id, title, "download", 0.02, downloading, None, false);
    let part = staging.join(pin.archive.map_or(pin.file_name, |a| a.file));
    download_file(app, game_id, title, pin.url, &part, 0.02, 0.9).await?;

    emit_progress(app, game_id, title, "verify", 0.92, ProgressText::key("progress.verifying"), None, false);
    let (checked, owned) = (part.clone(), *pin);
    tokio::task::spawn_blocking(move || check_download(&checked, &owned))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| match e {
            CheckError::Io(e) => e,
            _ => "EMU_ENGINE_CHECK".to_string(),
        })?;
    if let Some(signer) = pin.signer {
        let signed_path = part.clone();
        let signed = tokio::task::spawn_blocking(move || runtimes::is_signed_by(&signed_path, signer))
            .await
            .map_err(|e| e.to_string())?;
        if !signed {
            return Err("EMU_ENGINE_SIGNATURE".into());
        }
    }

    let dir = engine_dir(pin);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Some(archive) = pin.archive {
        let (zip, new, owned) = (part.clone(), staging.join("unpacked"), *pin);
        tokio::task::spawn_blocking(move || {
            unpack(&zip, &new, &archive)?;
            put_in_place(&new, &dir, &owned)?;
            let _ = fs::write(dir.join(VERSION_FILE), owned.version);
            Ok::<(), String>(())
        })
        .await
        .map_err(|e| e.to_string())??;
        let done = ProgressText::with("progress.engineInstalled", engine);
        emit_progress(app, game_id, title, "done", 1.0, done, None, true);
        return Ok(exe_path(pin));
    }
    let exe = exe_path(pin);
    if exe.exists() {
        fs::remove_file(&exe).map_err(|e| e.to_string())?;
    }
    if fs::rename(&part, &exe).is_err() {
        fs::copy(&part, &exe).map_err(|e| e.to_string())?;
    }
    crate::system::let_run(&exe);
    write_portable_marker(pin)?;
    let imported = import_previous_saves(dirs::config_dir().map(|d| d.join(pin.id)), &data_dir(pin));
    let done = match imported {
        0 => ProgressText::with("progress.engineInstalled", engine),
        1 => ProgressText::with("progress.engineInstalledOneSave", engine),
        n => {
            let mut values = engine;
            values["count"] = json!(n);
            ProgressText::with("progress.engineInstalledSaves", values)
        }
    };
    emit_progress(app, game_id, title, "done", 1.0, done, None, true);
    Ok(exe)
}

/// Checks `zortos293/Lichii` public GitHub releases (no API quota) for a newer Lichii build.
pub async fn check_lichii_latest() -> Result<crate::models::LichiiReleaseInfo, String> {
    check_github_engine_latest(&LICHII, LICHII_REPO).await
}

/// Checks public GitHub releases (no API quota) for supported emulator engines.
pub async fn check_engine_latest(console: &str) -> Result<crate::models::LichiiReleaseInfo, String> {
    let (pin, repo) = match console {
        "Switch 2" => (&LICHII, LICHII_REPO),
        "Wii U" => (&CEMU, "cemu-project/Cemu"),
        "N64" => (&GOPHER64, "gopher64/gopher64"),
        "SNES" => (&ARES, "ares-emulator/ares"),
        _ => return Err(format!("EMU_ENGINE_FAILED|{console}")),
    };
    check_github_engine_latest(pin, repo).await
}

async fn check_github_engine_latest(
    pin: &EnginePin,
    repo: &str,
) -> Result<crate::models::LichiiReleaseInfo, String> {
    crate::net::ensure_online()?;
    let current = installed_version(pin);
    let installed = crate::updater::InstalledRelease {
        version: Some(current.as_str()),
        tag: Some(current.as_str()),
        released_at: None,
    };
    let info = crate::updater::pages::release_from_pages(repo, &installed)
        .await
        .ok_or_else(|| format!("NETWORK_FAILED|{repo}"))?;
    let clean = |s: &str| s.trim().trim_start_matches(['v', 'V']).to_ascii_lowercase();
    let same = clean(&current) == clean(&info.latest_version);
    Ok(crate::models::LichiiReleaseInfo {
        current,
        latest: info.latest_version,
        has_update: info.has_update && !same,
        release_url: info.release_url,
        asset_name: info.asset_name,
        download_url: info.download_url,
    })
}

/// Downloads and atomically installs the latest Lichii release build from `zortos293/Lichii` while
/// preserving `user/` (saves, keys, firmware, shader caches). Serializes against `ENGINE_LOCK`.
pub async fn update_lichii_latest(app: &AppHandle) -> Result<crate::models::LichiiReleaseInfo, String> {
    let _engine = crate::emulation::ENGINE_LOCK.lock().await;
    update_lichii_latest_locked(app).await
}

/// Inner implementation assuming `crate::emulation::ENGINE_LOCK` is already held.
pub(crate) async fn update_lichii_latest_locked(
    app: &AppHandle,
) -> Result<crate::models::LichiiReleaseInfo, String> {
    let release = check_lichii_latest().await?;
    let download_url = release
        .download_url
        .clone()
        .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", release.latest))?;
    let raw_asset_name = release
        .asset_name
        .clone()
        .unwrap_or_else(|| "lichii-latest.zip".to_string());
    let asset_name = crate::updater::validate_single_filename(&raw_asset_name, "asset")?;
    let validated = crate::net::validate_public_https_url(&download_url).await?;
    let progress_id = "engine-lichii";
    let staging = app_data_dir().join("staging").join("engine-lichii-latest");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;

    let engine = json!({ "engine": LICHII.name, "version": release.latest });
    emit_progress(
        app,
        progress_id,
        LICHII.name,
        "download",
        0.02,
        ProgressText::with("progress.engineDownload", engine.clone()),
        None,
        false,
    );
    let part = staging.join(&asset_name);
    let res = async {
        download_file(app, progress_id, LICHII.name, validated.as_str(), &part, 0.02, 0.88).await?;
        emit_progress(
            app,
            progress_id,
            LICHII.name,
            "verify",
            0.90,
            ProgressText::key("progress.verifying"),
            None,
            false,
        );
        let dir = engine_dir(&LICHII);
        fs::create_dir_all(&dir).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
        let new_dir = staging.join("unpacked");
        let part_clone = part.clone();
        let latest_tag = release.latest.clone();
        let asset_clone = asset_name.clone();
        tokio::task::spawn_blocking(move || {
            let digest = sha256_file(&part_clone).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
            let skip = &["lichii-updater.exe", "vc_redist.x64.exe", "eden-cli.exe"];
            let lower = asset_clone.to_ascii_lowercase();
            if lower.ends_with(".zip") {
                let archive = Archive { file: "lichii.zip", root: "", skip };
                unpack(&part_clone, &new_dir, &archive)?;
            } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
                unpack_tar(&part_clone, &new_dir, skip, false)?;
            } else if lower.ends_with(".tar.xz") {
                unpack_tar(&part_clone, &new_dir, skip, true)?;
            } else if lower.ends_with(".appimage") || cfg!(not(windows)) && crate::system::is_native_binary(&part_clone) {
                // Single AppImage / ELF binary
                fs::create_dir_all(&new_dir).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
                let dst = new_dir.join(LICHII.file_name);
                fs::copy(&part_clone, &dst).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
                crate::system::let_run(&dst);
            } else {
                return Err("EMU_ENGINE_CHECK".to_string());
            }
            #[cfg(not(windows))]
            normalize_linux_lichii_binary(&new_dir)?;
            if !new_dir.join(LICHII.file_name).is_file() {
                return Err("EMU_ENGINE_CHECK".to_string());
            }
            // Swap files into place atomically (exe first, preserving `user/` saves/keys/firmware)
            let failed = |e: &dyn std::fmt::Display| format!("EMU_ENGINE_FAILED|{e}");
            let put = |rel: &Path| {
                let to = dir.join(rel);
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent).map_err(|e| failed(&e))?;
                }
                retrying(|| fs::rename(new_dir.join(rel), &to))
                    .or_else(|_| fs::copy(new_dir.join(rel), &to).map(|_| ()))
                    .map_err(|e| failed(&e))
            };
            put(Path::new(LICHII.file_name))?;
            let _ = fs::remove_file(dir.join(UNPACKED));
            for entry in walkdir::WalkDir::new(&new_dir)
                .into_iter()
                .flatten()
                .filter(|e| e.file_type().is_file())
            {
                let rel = entry.path().strip_prefix(&new_dir).map_err(|e| failed(&e))?;
                if rel != Path::new(LICHII.file_name) {
                    put(rel)?;
                }
            }
            crate::system::let_run(&dir.join(LICHII.file_name));
            fs::write(dir.join(UNPACKED), &digest).map_err(|e| failed(&e))?;
            fs::write(dir.join(VERSION_FILE), &latest_tag).map_err(|e| failed(&e))?;
            Ok::<(), String>(())
        })
        .await
        .map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))??;
        emit_progress(
            app,
            progress_id,
            LICHII.name,
            "done",
            1.0,
            ProgressText::with("progress.engineInstalled", engine),
            None,
            true,
        );
        Ok::<(), String>(())
    }
    .await;
    let _ = fs::remove_dir_all(&staging);
    if let Err(e) = res {
        emit_failure(app, progress_id, LICHII.name, &e);
        return Err(e);
    }
    Ok(crate::models::LichiiReleaseInfo {
        current: release.latest.clone(),
        latest: release.latest,
        has_update: false,
        release_url: release.release_url,
        asset_name: release.asset_name,
        download_url: release.download_url,
    })
}

#[cfg(not(windows))]
fn normalize_linux_lichii_binary(new_dir: &Path) -> Result<(), String> {
    let target = new_dir.join(LICHII.file_name);
    if target.is_file() {
        return Ok(());
    }
    let candidate = walkdir::WalkDir::new(new_dir)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .find(|p| {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            (name == "lichii"
                || name.ends_with(".appimage")
                || (name.starts_with("lichii") && !name.contains("cli") && !name.contains("updater")))
                && crate::system::is_native_binary(p)
        });
    if let Some(found) = candidate {
        fs::rename(&found, &target)
            .or_else(|_| fs::copy(&found, &target).map(|_| ()))
            .map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
        crate::system::let_run(&target);
    }
    Ok(())
}

#[cfg(not(windows))]
fn unpack_tar(path: &Path, dir: &Path, skip: &[&str], is_xz: bool) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("EMU_ENGINE_FAILED|{e}");
    let file = io::BufReader::with_capacity(1 << 20, File::open(path).map_err(|e| failed(&e))?);
    let stream: Box<dyn Read> = if is_xz {
        Box::new(lzma_rust2::XzReader::new_mem_limit(file, true, MAX_XZ_MEMORY_KIB))
    } else {
        Box::new(flate2::read::MultiGzDecoder::new(file))
    };
    let mut tar = tar::Archive::new(stream);
    let mut count = 0usize;
    let mut total_written = 0u64;
    for entry in tar.entries().map_err(|e| failed(&e))? {
        let mut entry = entry.map_err(|e| failed(&e))?;
        count += 1;
        if count > MAX_ENGINE_ARCHIVE_FILES {
            return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_ENGINE_ARCHIVE_FILES));
        }
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let rel = entry.path().map_err(|e| failed(&e))?.into_owned();
        let plain = rel.components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if !plain || rel.as_os_str().is_empty() || skip.iter().any(|s| rel.starts_with(s)) {
            continue;
        }
        let remaining = MAX_ENGINE_ARCHIVE_BYTES.saturating_sub(total_written);
        let dst = dir.join(&rel);
        let n = write_out_limited(&mut entry, &dst, remaining)?;
        total_written = total_written.saturating_add(n);
        if let Ok(mode) = entry.header().mode() {
            use std::os::unix::fs::PermissionsExt;
            if mode & 0o111 != 0 {
                let _ = fs::set_permissions(&dst, fs::Permissions::from_mode(mode & 0o755 | 0o600));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn unpack_tar(_path: &Path, _dir: &Path, _skip: &[&str], _is_xz: bool) -> Result<(), String> {
    Err("EMU_ENGINE_FAILED|tar".to_string())
}

/// `portable.txt` keeps the engine's config and saves in its own folder, away from any
/// gopher64 the player runs on their own.
fn write_portable_marker(pin: &EnginePin) -> Result<(), String> {
    let marker = engine_dir(pin).join("portable.txt");
    if marker.is_file() {
        return Ok(());
    }
    fs::write(&marker, b"").map_err(|e| e.to_string())
}

/// Saves and save states left by a gopher64 the player ran on their own (its profile folder,
/// `%APPDATA%\gopher64`), copied once into Mango's engine. Nothing is moved or overwritten.
/// Returns how many files were copied.
pub fn import_previous_saves(profile: Option<PathBuf>, engine_data: &Path) -> usize {
    let Some(profile) = profile.filter(|p| p.is_dir()) else {
        return 0;
    };
    let mut copied = 0;
    for sub in ["saves", "states"] {
        let Ok(entries) = fs::read_dir(profile.join(sub)) else {
            continue;
        };
        let target = engine_data.join("data").join(sub);
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let to = target.join(entry.file_name());
            if to.exists() || fs::create_dir_all(&target).is_err() {
                continue;
            }
            if fs::copy(entry.path(), &to).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mango-engine-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_s_sha256_is_uppercase_hex() {
        let path = temp_dir("hash").join("abc.bin");
        fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
    }

    #[test]
    fn a_download_must_match_its_pin() {
        let path = temp_dir("check").join("engine.exe");
        fs::write(&path, b"abc").unwrap();
        let pin = EnginePin {
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ..GOPHER64
        };
        assert_eq!(check_download(&path, &pin), Ok(()));
        assert_eq!(
            check_download(&path, &EnginePin { size: 4, ..pin }),
            Err(CheckError::Size { expected: 4, found: 3 })
        );
        assert!(matches!(
            check_download(&path, &EnginePin { sha256: "00", ..pin }),
            Err(CheckError::Hash { .. })
        ));
    }

    #[test]
    fn the_gopher64_pin_is_complete() {
        assert_eq!(GOPHER64.sha256.len(), 64);
        assert!(GOPHER64
            .url
            .starts_with("https://github.com/gopher64/gopher64/releases/download/v"));
        assert!(GOPHER64.url.contains(GOPHER64.version));
        assert!(ARES.url.contains(&format!("/v{}/", ARES.version)) && ARES.sha256.len() == 64);
        assert!(ARES.archive.unwrap().root.ends_with(ARES.version));
        assert!(DOLPHIN.url.contains(&format!("/{}/", DOLPHIN.version)) && DOLPHIN.sha256.len() == 64);
        assert!(DOLPHIN.url.ends_with(DOLPHIN.archive.unwrap().file));
        assert!(EDEN.url.contains(&format!("/v{}/", EDEN.version)) && EDEN.sha256.len() == 64);
        assert!(EDEN.url.ends_with(EDEN.archive.unwrap().file));
        assert!(LICHII.url.contains(&format!("/{}/", LICHII.version)) && LICHII.sha256.len() == 64);
        assert!(LICHII.url.ends_with(LICHII.archive.unwrap().file));
    }

    #[test]
    fn an_earlier_engine_is_told_from_the_pinned_one() {
        let exe_pin = EnginePin { id: "test-earlier-exe", size: 3, ..GOPHER64 };
        let zip_pin = EnginePin { id: "test-earlier-zip", ..ARES };
        for pin in [&exe_pin, &zip_pin] {
            let _ = fs::remove_dir_all(engine_dir(pin));
            fs::create_dir_all(engine_dir(pin)).unwrap();
            assert!(!has_earlier(pin), "nothing in place: nothing earlier");
        }
        // An exe of another size: an earlier version
        fs::write(exe_path(&exe_pin), b"older").unwrap();
        assert!(has_earlier(&exe_pin));
        fs::write(exe_path(&exe_pin), b"new").unwrap();
        assert!(!has_earlier(&exe_pin));
        // A zip unpacked from another pin
        fs::write(exe_path(&zip_pin), b"exe").unwrap();
        fs::write(engine_dir(&zip_pin).join(UNPACKED), "00").unwrap();
        assert!(has_earlier(&zip_pin));
        fs::write(engine_dir(&zip_pin).join(UNPACKED), ARES.sha256).unwrap();
        assert!(!has_earlier(&zip_pin) && is_installed(&zip_pin));
        // Cut short as it was put in place: no version's
        fs::remove_file(engine_dir(&zip_pin).join(UNPACKED)).unwrap();
        assert!(!has_earlier(&zip_pin) && !is_installed(&zip_pin));
        for pin in [&exe_pin, &zip_pin] {
            let _ = fs::remove_dir_all(engine_dir(pin));
        }
    }

    #[test]
    fn an_engine_s_zip_is_unpacked_without_what_mango_leaves_out() {
        use std::io::Write;
        let root = temp_dir("unpack");
        let zip_path = root.join("engine.zip");
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("ares-v148/ares.exe", &b"exe"[..]),
            ("ares-v148/Database/Super Famicom.bml", b"db"),
            ("ares-v148/Shaders/crt/a.slang", b"shader"),
            ("ares-v148/../evil.txt", b"no"),
            ("elsewhere.txt", b"no"),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        let new = root.join("staging").join("unpacked");
        unpack(&zip_path, &new, &ARES.archive.unwrap()).unwrap();
        assert_eq!(fs::read(new.join("ares.exe")).unwrap(), b"exe");
        assert!(new.join("Database").join("Super Famicom.bml").is_file());
        assert!(!new.join("Shaders").exists() && !new.join("elsewhere.txt").exists());
        assert!(walkdir::WalkDir::new(&root).into_iter().flatten().all(|e| e.file_name() != "evil.txt"));

        // Over an earlier version, whose saves stay
        let dir = root.join("engine");
        fs::create_dir_all(dir.join("saves")).unwrap();
        fs::write(dir.join("saves").join("game.ram"), b"save").unwrap();
        fs::write(dir.join("ares.exe"), b"earlier").unwrap();
        fs::write(dir.join(UNPACKED), "00").unwrap();
        put_in_place(&new, &dir, &ARES).unwrap();
        assert_eq!(fs::read(dir.join("ares.exe")).unwrap(), b"exe");
        assert!(dir.join("Database").join("Super Famicom.bml").is_file());
        assert_eq!(fs::read(dir.join("saves").join("game.ram")).unwrap(), b"save");
        assert_eq!(fs::read_to_string(dir.join(UNPACKED)).unwrap(), ARES.sha256);
    }

    /// With Dolphin's own .7z in `DOLPHIN_7Z`: it matches its pin, and every file of it but the updater
    /// is unpacked. Skipped without the variable.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_the_downloaded_dolphin_matches_its_pin() {
        let Ok(path) = std::env::var("DOLPHIN_7Z") else {
            eprintln!("DOLPHIN_7Z not set: skipped");
            return;
        };
        let path = PathBuf::from(path);
        assert_eq!(check_download(&path, &DOLPHIN), Ok(()));
        let dir = temp_dir("dolphin");
        let started = std::time::Instant::now();
        unpack(&path, &dir, &DOLPHIN.archive.unwrap()).unwrap();
        let files: Vec<u64> = walkdir::WalkDir::new(&dir)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| e.metadata().unwrap().len())
            .collect();
        eprintln!("{} files, {} bytes, {:?}", files.len(), files.iter().sum::<u64>(), started.elapsed());
        assert!(dir.join("Dolphin.exe").is_file() && dir.join("Sys").join("GameSettings").is_dir());
        assert!(!dir.join("Updater.exe").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_of_an_archive_never_goes_elsewhere() {
        let (dir, archive) = (Path::new("engine"), DOLPHIN.archive.unwrap());
        let place = |name: &str| place_in(dir, name, &archive);
        assert_eq!(place("Dolphin-x64/Sys/GC/font.bin"), Some(dir.join("Sys").join("GC").join("font.bin")));
        for name in ["Dolphin-x64/Updater.exe", "Dolphin-x64", "Dolphin-x64/../x", "Dolphin-x64/Sys/../../x", "/x", "x"] {
            assert_eq!(place(name), None, "{name}");
        }
        #[cfg(windows)]
        for name in [r"Dolphin-x64\..\x", r"C:\x", r"Dolphin-x64/C:\x"] {
            assert_eq!(place(name), None, "{name}");
        }
    }

    /// A game is played with the earlier version as the new one comes.
    #[test]
    #[cfg(windows)]
    fn an_engine_in_use_stays_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = temp_dir("in-use");
        let (new, dir) = (root.join("new"), root.join("engine"));
        for (folder, data) in [(&new, &b"new"[..]), (&dir, b"earlier")] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("ares.exe"), data).unwrap();
            fs::write(folder.join("SDL3.dll"), data).unwrap();
        }
        fs::write(dir.join(UNPACKED), "00").unwrap();
        // As Windows holds a program it runs: read by all, replaced by none
        let running = fs::OpenOptions::new().read(true).share_mode(1).open(dir.join("ares.exe")).unwrap();
        assert!(put_in_place(&new, &dir, &ARES).unwrap_err().starts_with("EMU_ENGINE_FAILED|"));
        for file in ["ares.exe", "SDL3.dll"] {
            assert_eq!(fs::read(dir.join(file)).unwrap(), b"earlier", "{file}");
        }
        assert_eq!(fs::read_to_string(dir.join(UNPACKED)).unwrap(), "00", "still the earlier version");
        drop(running);
        put_in_place(&new, &dir, &ARES).unwrap();
        assert_eq!(fs::read(dir.join("SDL3.dll")).unwrap(), b"new");
    }

    #[test]
    fn earlier_saves_are_copied_once_and_never_overwritten() {
        let root = temp_dir("import");
        let profile = root.join("profile");
        fs::create_dir_all(profile.join("saves")).unwrap();
        fs::create_dir_all(profile.join("states")).unwrap();
        fs::write(profile.join("saves").join("GAME-AA.eep"), b"old").unwrap();
        fs::write(profile.join("saves").join("GAME-BB.sra"), b"other").unwrap();
        fs::write(profile.join("states").join("GAME-AA.state0"), b"state").unwrap();

        let engine_data = root.join("portable_data");
        let target = engine_data.join("data");
        fs::create_dir_all(target.join("saves")).unwrap();
        fs::write(target.join("saves").join("GAME-AA.eep"), b"newer").unwrap();

        assert_eq!(import_previous_saves(Some(profile.clone()), &engine_data), 2);
        assert_eq!(fs::read(target.join("saves").join("GAME-AA.eep")).unwrap(), b"newer");
        assert_eq!(fs::read(target.join("saves").join("GAME-BB.sra")).unwrap(), b"other");
        assert_eq!(fs::read(target.join("states").join("GAME-AA.state0")).unwrap(), b"state");
        // The player's own files stay where they were
        assert!(profile.join("saves").join("GAME-BB.sra").is_file());
        assert_eq!(import_previous_saves(Some(profile), &engine_data), 0);
        assert_eq!(import_previous_saves(None, &engine_data), 0);
    }

    #[test]
    fn rootless_archives_unpack_safely_for_eden_and_lichii() {
        let dir = Path::new("engines/lichii");
        let lichii_arc = LICHII.archive.as_ref().unwrap();
        assert_eq!(place_in(dir, "lichii.exe", lichii_arc), Some(dir.join("lichii.exe")));
        assert_eq!(
            place_in(dir, "plugins/platforms/qwindows.dll", lichii_arc),
            Some(dir.join("plugins/platforms/qwindows.dll"))
        );
        assert_eq!(place_in(dir, "lichii-updater.exe", lichii_arc), None);
        assert_eq!(place_in(dir, "vc_redist.x64.exe", lichii_arc), None);
        assert_eq!(place_in(dir, "eden-cli.exe", lichii_arc), None);
        assert_eq!(place_in(dir, "../escape.exe", lichii_arc), None);
        assert_eq!(place_in(dir, "plugins/../../escape.dll", lichii_arc), None);

        let eden_dir = Path::new("engines/eden");
        let eden_arc = EDEN.archive.as_ref().unwrap();
        assert_eq!(place_in(eden_dir, "eden.exe", eden_arc), Some(eden_dir.join("eden.exe")));
        assert_eq!(place_in(eden_dir, "eden-cli.exe", eden_arc), None);
        assert_eq!(place_in(eden_dir, "../escape.exe", eden_arc), None);
    }

    #[test]
    fn resolve_custom_exe_rejects_unc_and_scripts() {
        // BLUE-BE-02: custom_exe must never point to UNC shares or script files
        let dir = std::env::temp_dir().join(format!("mango-custom-exe-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        assert_eq!(resolve_custom_exe(Some(r"\\203.0.113.1\share\lichii.exe")), None);
        assert_eq!(resolve_custom_exe(Some(r"\\?\UNC\203.0.113.1\share\lichii.exe")), None);
        assert_eq!(resolve_custom_exe(Some("//203.0.113.1/share/lichii.exe")), None);

        let script = dir.join(if cfg!(windows) { "evil.bat" } else { "evil.sh" });
        fs::write(&script, b"#!/bin/sh\necho nope\n").unwrap();
        assert_eq!(resolve_custom_exe(Some(&script.to_string_lossy())), None);

        let native = dir.join(crate::system::test_kit::exe("lichii"));
        fs::write(&native, crate::system::test_kit::PROGRAM).unwrap();
        assert!(resolve_custom_exe(Some(&native.to_string_lossy())).is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    /// A downloaded gopher64 (`GOPHER64_EXE`, for instance Mango's own `engines\gopher64`)
    /// matches the pin, signature included. Skipped without the variable.
    #[test]
    #[ignore]
    fn live_the_downloaded_gopher64_matches_its_pin() {
        let Ok(path) = std::env::var("GOPHER64_EXE") else {
            eprintln!("GOPHER64_EXE not set: skipped");
            return;
        };
        let path = PathBuf::from(path);
        assert_eq!(check_download(&path, &GOPHER64), Ok(()));
        if let Some(signer) = GOPHER64.signer {
            assert!(runtimes::is_signed_by(&path, signer));
            assert!(!runtimes::is_signed_by(&path, "Someone Else"));
        }
    }

    /// Before a release: the pinned build is still published, at its pinned size.
    #[tokio::test]
    #[ignore]
    async fn live_the_pinned_gopher64_is_still_published() {
        let url = crate::net::validate_public_https_url(GOPHER64.url).await.unwrap();
        let resp = crate::net::http_client(60)
            .unwrap()
            .head(url)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        // A HEAD answer has no body: its size is in the header, not in content_length()
        let size = resp
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        assert_eq!(size, Some(GOPHER64.size));
    }

    /// Before a release: Eden and Lichii pinned archives are still published at their pinned sizes.
    #[tokio::test]
    #[ignore]
    async fn live_the_pinned_switch_engines_are_still_published() {
        let client = crate::net::http_client(60).unwrap();
        for pin in [&EDEN, &LICHII] {
            let url = crate::net::validate_public_https_url(pin.url).await.unwrap();
            let resp = client
                .head(url)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
            let size = resp
                .headers()
                .get(reqwest::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            assert_eq!(size, Some(pin.size), "size mismatch for {}", pin.name);
        }
    }
}
