//! Microsoft's Visual C++ runtime, which Dolphin is built against and Windows does not come with. When
//! it is missing, Mango installs Microsoft's own, on the player's word and with Windows' agreement.

use crate::config::app_data_dir;
use crate::runtimes;
use crate::system::tool;
use crate::updater::{download_file, emit_failure, emit_progress, ProgressText};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Its current version, at the address Microsoft gives for it. Its signature is checked.
const URL: &str = "https://aka.ms/vc14/vc_redist.x64.exe";
const NAME: &str = "Microsoft Visual C++";
const SIGNER: &str = "Microsoft Corporation";
/// What its progress is shown under.
const PROGRESS: &str = "vcredist";
/// One at a time: a second one would take the installer of the first away.
static INSTALLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One number of what the runtime's installer notes in Windows' registry.
fn noted(name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64"), wide(name));
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: zero-terminated names and a buffer given with its size, alive for the call
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (read == 0).then_some(value)
}

/// The version in place, 64-bit: (14, 51).
fn installed() -> Option<(u32, u32)> {
    (noted("Installed")? == 1).then_some((noted("Major")?, noted("Minor")?))
}

/// No runtime, or an older one than the engine was built against: it would crash as it starts.
pub fn is_missing(needed: Option<(u32, u32)>) -> bool {
    older(installed(), needed)
}

fn older(there: Option<(u32, u32)>, needed: Option<(u32, u32)>) -> bool {
    needed.is_some_and(|needed| there.is_none_or(|there| there < needed))
}

/// Downloads Microsoft's installer and runs it: Windows asks the player first.
pub async fn install(app: &AppHandle, needed: Option<(u32, u32)>) -> Result<(), String> {
    let _one = INSTALLING.lock().await;
    if !is_missing(needed) {
        return Ok(());
    }
    let staging = app_data_dir().join("staging").join(PROGRESS);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", staging.display(), e))?;
    let done = install_from(app, &staging, needed).await;
    let _ = std::fs::remove_dir_all(&staging);
    match &done {
        Ok(()) => {
            let text = ProgressText::key("progress.vcredistInstalled");
            emit_progress(app, PROGRESS, NAME, "done", 1.0, text, None, true);
        }
        Err(e) => emit_failure(app, PROGRESS, NAME, e),
    }
    done
}

async fn install_from(app: &AppHandle, staging: &Path, needed: Option<(u32, u32)>) -> Result<(), String> {
    let setup = staging.join("vc_redist.x64.exe");
    download_file(app, PROGRESS, NAME, URL, &setup, 0.02, 0.8).await?;
    let text = ProgressText::key("progress.vcredistInstalling");
    emit_progress(app, PROGRESS, NAME, "install", 0.85, text, None, false);
    let code = tokio::task::spawn_blocking(move || run(setup)).await.map_err(|e| e.to_string())??;
    // 3010: in place, Windows would like to restart. 1638: a newer one was there
    match is_missing(needed) {
        false => Ok(()),
        true => Err(format!("EMU_VCREDIST_FAILED|{code}")),
    }
}

/// Where an open file really is, whatever links led to it.
fn real_path(file: &std::fs::File) -> Option<PathBuf> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED};
    let mut path = [0u16; 1024];
    // SAFETY: an open handle, and a buffer given with its length
    let len = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, FILE_NAME_NORMALIZED) };
    let found = String::from_utf16_lossy(path.get(..len as usize).filter(|found| !found.is_empty())?);
    // As PowerShell takes it: on a disk of this PC, where Mango keeps its files
    found.strip_prefix(r"\\?\").filter(|local| !local.starts_with("UNC")).map(PathBuf::from)
}

/// Runs the installer as an administrator, once its signature is checked. 1223: the player said no.
fn run(setup: PathBuf) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    const SCRIPT: &str = "try { $p = Start-Process -FilePath $env:MANGO_SETUP -ArgumentList '/install','/quiet','/norestart' \
        -Verb RunAs -PassThru -Wait; exit $p.ExitCode } catch { exit 1223 }";
    // Held until it has run: nothing can take its place once it is checked
    const READ_ONLY: u32 = 1;
    let held = std::fs::OpenOptions::new().read(true).share_mode(READ_ONLY).open(&setup);
    let held = held.map_err(|e| format!("EMU_VCREDIST_FAILED|{e}"))?;
    // By its real path: a folder on the way there may be made to lead elsewhere while Windows asks
    let setup = real_path(&held).ok_or("EMU_VCREDIST_FAILED|path")?;
    if !runtimes::is_signed_by(&setup, SIGNER) {
        return Err("EMU_ENGINE_SIGNATURE".into());
    }
    let ran = std::process::Command::new(tool("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("MANGO_SETUP", &setup)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .map_err(|e| format!("EMU_VCREDIST_FAILED|{e}"))?;
    drop(held);
    match ran.code() {
        Some(1223) => Err("EMU_VCREDIST_REFUSED".into()),
        code => Ok(code.unwrap_or(-1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_runtime_is_not_enough() {
        let needed = Some((14, 51));
        assert!(older(None, needed) && older(Some((14, 38)), needed));
        assert!(!older(Some((14, 51)), needed) && !older(Some((14, 60)), needed) && !older(Some((15, 0)), needed));
        assert!(!older(None, None), "an engine that asks for none");
    }

    #[test]
    fn a_file_is_run_from_where_it_really_is() {
        use std::os::windows::process::CommandExt;
        let dir = std::env::temp_dir().join(format!("mango-vcredist-{}", uuid::Uuid::new_v4()));
        let (real, link) = (dir.join("real"), dir.join("link"));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("setup.exe"), "MZ").unwrap();
        // A junction, which takes no right to make
        let made = std::process::Command::new(tool("cmd.exe"))
            .raw_arg(format!("/C mklink /J \"{}\" \"{}\"", link.display(), real.display()))
            .creation_flags(0x0800_0000)
            .output()
            .unwrap();
        assert!(made.status.success());
        let open = std::fs::File::open(link.join("setup.exe")).unwrap();
        let expected = std::fs::canonicalize(real.join("setup.exe")).unwrap();
        let found = real_path(&open).unwrap();
        assert_eq!(found, PathBuf::from(expected.to_string_lossy().strip_prefix(r"\\?\").unwrap()));
        assert!(!found.to_string_lossy().contains("link"));
        drop(open);
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The address Mango downloads from is Microsoft's still, and the installers it left on this PC
    /// are signed by the name Mango asks for.
    #[tokio::test]
    #[ignore]
    async fn live_microsoft_s_runtime_is_where_mango_looks() {
        println!("in place: {:?}", installed());
        let url = crate::net::validate_public_https_url(URL).await.unwrap();
        let answer = crate::net::http_client(60).unwrap().head(url).send().await.unwrap().error_for_status().unwrap();
        println!("{} {:?}", answer.url(), answer.headers().get(reqwest::header::CONTENT_LENGTH));
        assert!(answer.url().host_str().unwrap().ends_with(".microsoft.com"));
        let cache = std::env::var_os("ProgramData").map(|dir| PathBuf::from(dir).join("Package Cache")).unwrap();
        let kept = walkdir::WalkDir::new(cache).max_depth(2).into_iter().flatten();
        let setups: Vec<_> = kept.filter(|e| e.file_name().eq_ignore_ascii_case("vc_redist.x64.exe")).collect();
        for setup in &setups {
            println!("{}", setup.path().display());
            assert!(runtimes::is_signed_by(setup.path(), SIGNER));
            assert!(!runtimes::is_signed_by(setup.path(), "Someone Else"));
        }
        println!("{} installers checked", setups.len());
    }
}
