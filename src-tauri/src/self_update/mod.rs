//! Mango's own updates. Each release publishes `Mango.exe` and `mango-update.json`, whose
//! signature by the release key covers the exe's version, size and SHA-256. Mango reads the latest
//! one at start; a newer version is downloaded beside its exe, checked, then put in its place. It
//! starts at the next launch, or at once through `restart`.
//!
//! The Linux beta does the same with its AppImage, from a release of its own whose files each new
//! beta replaces. A Mango installed another way is updated that way.

mod manifest;
mod swap;
#[cfg(test)]
mod tests;

use crate::net;
use futures_util::StreamExt;
use manifest::{Manifest, Version, RELEASE_KEY};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// Where the releases are published.
const RELEASES: &str = "https://github.com/therealshulgin/mango/releases";
#[cfg(windows)]
const MANIFEST_ASSET: &str = "mango-update.json";
#[cfg(windows)]
const FILE_ASSET: &str = "Mango.exe";
#[cfg(not(windows))]
const MANIFEST_ASSET: &str = "mango-update-linux.json";
#[cfg(not(windows))]
const FILE_ASSET: &str = "Mango-x86_64.AppImage";
/// The tag of the Linux beta's release.
#[cfg(not(windows))]
const BETA: &str = "linux-beta";
/// A manifest is a few hundred bytes.
const MAX_MANIFEST: usize = 16 * 1024;
/// Given to the Mango a restart starts, with the process id of the one that leaves.
const AFTER_UPDATE: &str = "--after-update";

/// A newer Mango, as the top bar shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MangoUpdate {
    pub version: String,
    /// Mango may write beside its exe. Where it may not, the release page is opened instead.
    pub can_install: bool,
    /// The new exe is in place, and starts at the next launch.
    pub ready: bool,
}

/// The newer release the check found, its signature checked.
static FOUND: Mutex<Option<Manifest>> = Mutex::new(None);
/// The version put in place, and the path of the exe it replaced, which a restart starts.
static READY: Mutex<Option<(Version, PathBuf)>> = Mutex::new(None);
static INSTALLING: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the releases are read: GitHub, or for the tests of the real build a server on this PC
/// (`MANGO_UPDATE_URL=http://127.0.0.1:<port>`), whose files the same key must have signed.
struct Source {
    base: String,
    local: bool,
}

impl Source {
    fn get() -> Self {
        match std::env::var("MANGO_UPDATE_URL") {
            Ok(url) if is_loopback_http(&url) => Source {
                base: url.trim().trim_end_matches('/').to_string(),
                local: true,
            },
            _ => Source { base: RELEASES.to_string(), local: false },
        }
    }

    #[cfg(windows)]
    fn manifest_url(&self) -> String {
        format!("{}/latest/download/{MANIFEST_ASSET}", self.base)
    }

    #[cfg(windows)]
    fn file_url(&self, version: Version) -> String {
        format!("{}/download/v{version}/{FILE_ASSET}", self.base)
    }

    #[cfg(not(windows))]
    fn manifest_url(&self) -> String {
        format!("{}/download/{BETA}/{MANIFEST_ASSET}", self.base)
    }

    #[cfg(not(windows))]
    fn file_url(&self, _version: Version) -> String {
        format!("{}/download/{BETA}/{FILE_ASSET}", self.base)
    }

    /// A server on this PC is reached directly: no proxy, and no check that its address is public.
    fn client(&self, timeout_secs: Option<u64>) -> Result<reqwest::Client, String> {
        if !self.local {
            return match timeout_secs {
                Some(secs) => net::http_client(secs),
                None => net::http_client_download(),
            };
        }
        let builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none());
        match timeout_secs {
            Some(secs) => builder.timeout(Duration::from_secs(secs)),
            None => builder.read_timeout(Duration::from_secs(60)),
        }
        .build()
        .map_err(|e| e.to_string())
    }
}

fn is_loopback_http(raw: &str) -> bool {
    reqwest::Url::parse(raw.trim()).is_ok_and(|url| {
        url.scheme() == "http"
            && url.host_str() == Some("127.0.0.1")
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn hex_upper(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn ready(version: Version) -> MangoUpdate {
    MangoUpdate { version: version.to_string(), can_install: true, ready: true }
}

/// The latest release's manifest, checked with `key`. `None` for a release without one.
async fn latest_manifest(source: &Source, key: &[u8; 32]) -> Result<Option<Manifest>, String> {
    let resp = source
        .client(Some(20))?
        .get(source.manifest_url())
        .send()
        .await
        .map_err(|e| format!("NETWORK_FAILED|{e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let resp = resp.error_for_status().map_err(|e| format!("NETWORK_FAILED|{e}"))?;
    let bytes = net::read_body_limited(resp, MAX_MANIFEST).await?;
    manifest::verify(&bytes, key).map(Some)
}

/// Downloads the exe `found` describes to `dest`, never more bytes than it says, and checks its
/// size and SHA-256 against it: `SELF_UPDATE_FILE` when they differ.
async fn download(source: &Source, found: &Manifest, dest: &Path) -> Result<(), String> {
    let resp = source
        .client(None)?
        .get(source.file_url(found.version))
        .send()
        .await
        .and_then(|resp| resp.error_for_status())
        .map_err(|e| format!("DOWNLOAD_FAILED|{e}"))?;
    if resp.content_length().is_some_and(|len| len != found.size) {
        return Err("SELF_UPDATE_FILE".into());
    }
    let failed = |e: std::io::Error| format!("FILE_WRITE_FAILED|{}|{}", dest.display(), e);
    // What an earlier try left there goes, and no link there is followed
    let _ = std::fs::remove_file(dest);
    let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(dest).await.map_err(failed)?;
    let mut stream = resp.bytes_stream();
    let mut hasher = Sha256::new();
    let mut size: u64 = 0;
    loop {
        let next = tokio::time::timeout(Duration::from_secs(60), stream.next())
            .await
            .map_err(|_| "DOWNLOAD_STALLED".to_string())?;
        let Some(chunk) = next else {
            break;
        };
        let bytes = chunk.map_err(|e| format!("DOWNLOAD_INTERRUPTED|{e}"))?;
        size = size.saturating_add(bytes.len() as u64);
        if size > found.size {
            return Err("SELF_UPDATE_FILE".into());
        }
        hasher.update(&bytes);
        file.write_all(&bytes).await.map_err(failed)?;
    }
    // On the disk before it takes the exe's place
    file.sync_all().await.map_err(failed)?;
    if size != found.size || hex_upper(&hasher.finalize()) != found.sha256 {
        return Err("SELF_UPDATE_FILE".into());
    }
    Ok(())
}

/// Looks for a newer Mango. `None` when this one is the latest, and when the latest release says
/// nothing of itself, as those published before Mango updated itself.
pub async fn check() -> Result<Option<MangoUpdate>, String> {
    if let Some((version, _)) = lock(&READY).clone() {
        return Ok(Some(ready(version)));
    }
    let source = Source::get();
    // A build being worked on is never replaced
    if cfg!(debug_assertions) && !source.local {
        return Ok(None);
    }
    let (Some(current), Some(exe)) = (Version::current(), crate::system::own_update_file()) else {
        return Ok(None);
    };
    let Some(found) = latest_manifest(&source, &RELEASE_KEY).await? else {
        return Ok(None);
    };
    if found.version <= current {
        return Ok(None);
    }
    let update = MangoUpdate {
        version: found.version.to_string(),
        can_install: swap::can_write_beside(&exe),
        ready: false,
    };
    *lock(&FOUND) = Some(found);
    Ok(Some(update))
}

/// One install at a time: another one is refused while the first runs.
struct Installing;

impl Installing {
    fn start() -> Option<Self> {
        (!INSTALLING.swap(true, Ordering::SeqCst)).then_some(Installing)
    }
}

impl Drop for Installing {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

/// Downloads the version the check found and puts it in place of this exe, once checked.
pub async fn install() -> Result<MangoUpdate, String> {
    let _installing = Installing::start().ok_or("SELF_UPDATE_BUSY")?;
    if let Some((version, _)) = lock(&READY).clone() {
        return Ok(ready(version));
    }
    let found = lock(&FOUND).clone().ok_or("SELF_UPDATE_NONE")?;
    let exe = crate::system::own_update_file().ok_or("SELF_UPDATE_NONE")?;
    let part = swap::download_path(&exe);
    let put_in_place = async {
        download(&Source::get(), &found, &part).await?;
        let (exe, part) = (exe.clone(), part.clone());
        tokio::task::spawn_blocking(move || swap::replace(&exe, &part))
            .await
            .map_err(|e| e.to_string())?
    };
    if let Err(e) = put_in_place.await {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    *lock(&READY) = Some((found.version, exe));
    Ok(ready(found.version))
}

/// Starts the new Mango, which waits for this one to end, then ends this one.
pub fn restart(app: &tauri::AppHandle) -> Result<(), String> {
    let (_, exe) = lock(&READY).clone().ok_or("SELF_UPDATE_NONE")?;
    let mut command = std::process::Command::new(&exe);
    crate::system::own_env(&mut command);
    command
        .arg(AFTER_UPDATE)
        .arg(std::process::id().to_string())
        .spawn()
        .map_err(|e| format!("PROGRAM_START_FAILED|{}|{}", exe.display(), e))?;
    app.exit(0);
    Ok(())
}

fn pid_after_update(args: &[String]) -> Option<u32> {
    args.windows(2)
        .find(|pair| pair[0] == AFTER_UPDATE)
        .and_then(|pair| pair[1].parse().ok())
}

/// The Mango a restart started waits for the one that left: until it ends, that one holds the
/// data folder (`instance`), and this one would only call it to the front and leave.
pub fn wait_for_previous() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pid) = pid_after_update(&args) {
        wait_for_exit(pid, Duration::from_secs(20));
    }
}

#[cfg(windows)]
fn wait_for_exit(pid: u32, limit: Duration) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: a handle opened, waited on and closed here; null when the process has already ended
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !process.is_null() {
            WaitForSingleObject(process, millis);
            CloseHandle(process);
        }
    }
}

#[cfg(not(windows))]
fn wait_for_exit(pid: u32, limit: Duration) {
    // "4242 (mango) S 1 ...": `Z` once ended, until the program that started it takes note
    let runs = || {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        stat.rsplit_once(") ").is_some_and(|(_, state)| !state.starts_with(['Z', 'X']))
    };
    let until = std::time::Instant::now() + limit;
    while runs() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the last update left beside the exe goes, in the background.
pub fn clean_up() {
    if let Some(exe) = crate::system::own_update_file() {
        std::thread::spawn(move || swap::clean_leftovers(&exe));
    }
}
