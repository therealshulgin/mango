//! The controllers as ares sees them. ares reads them through its own SDL3.dll and names each one
//! by its SDL GUID; before a game, Mango asks the same DLL for each controller's GUID and the
//! layout SDL knows of it, then binds the buttons by their place. Nothing is asked of the player.
//! The SNES recomps that come with an SDL 3 of their own are asked the same way.
//!
//! The library is loaded in a short-lived copy of Mango (`--sdl-pads <library>`), never in Mango
//! itself: what SDL starts to read the controllers ends with that process.

use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Starts Mango as the probe that prints the controllers.
const PROBE: &str = "--sdl-pads";

/// A controller as ares will see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pad {
    /// ares's identifier: the SDL GUID (or vendor and product, when the GUID says nothing), then
    /// the rank among the controllers that share it.
    pub device: String,
    /// SDL's mapping fields, "a:b0,b:b1,dpup:h0.1,...": empty when SDL knows none.
    pub mapping: String,
}

/// ares's identifiers for controllers found in this order: the same identity twice gets ranks
/// 0 and 1.
pub fn devices(identities: &[String]) -> Vec<String> {
    identities
        .iter()
        .enumerate()
        .map(|(i, identity)| {
            let slot = identities[..i].iter().filter(|other| *other == identity).count();
            format!("{identity}/{slot}")
        })
        .collect()
}

/// The pads from the probe's lines: `identity<TAB>mapping`.
fn parse(output: &str) -> Vec<Pad> {
    let (identities, mappings): (Vec<String>, Vec<String>) = output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(identity, mapping)| (identity.trim().to_string(), mapping.trim().to_string()))
        .filter(|(identity, _)| !identity.is_empty())
        .unzip();
    devices(&identities)
        .into_iter()
        .zip(mappings)
        .map(|(device, mapping)| Pad { device, mapping })
        .collect()
}

/// The DLL the probe is asked to load, when Mango was started as one.
pub fn probe_arg() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2).find(|pair| pair[0] == PROBE).map(|pair| PathBuf::from(&pair[1]))
}

/// The SDL 3 a program comes with: beside its exe, or in the folder Linux projects keep theirs in.
fn sdl_of(dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(dir.join("SDL3.dll"));
    }
    ["lib/libSDL3.so.0", "libSDL3.so.0", "lib/libSDL3.so", "libSDL3.so"]
        .iter()
        .map(|name| dir.join(name))
        .find(|library| library.is_file())
}

/// The controllers plugged in now, as ares will see them, from the SDL3.dll next to its exe.
pub async fn pads(engine_dir: &Path) -> Result<Vec<Pad>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    let dll = sdl_of(engine_dir).ok_or("EMU_ENGINE_FAILED|SDL")?;
    let mut command = tokio::process::Command::new(exe);
    command
        .arg(PROBE)
        .arg(&dll)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .map_err(|_| "EMU_ENGINE_FAILED|SDL".to_string())?
        .map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

/// Confines `--sdl-pads` strictly to real non-UNC `SDL3.dll` / `libSDL3.so*` libraries inside
/// Mango's `engines/` directory or a registered library game's `install_dir`/`data_dir`.
fn is_allowed_sdl_library(dll: &Path) -> bool {
    let text = dll.to_string_lossy();
    if text.starts_with(r"\\") || text.starts_with("//") {
        return false;
    }
    if matches!(
        dll.components().next(),
        Some(std::path::Component::Prefix(p))
            if matches!(
                p.kind(),
                std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..)
            )
    ) {
        return false;
    }
    let Some(name) = dll.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let expected_name = if cfg!(windows) {
        name.eq_ignore_ascii_case("SDL3.dll")
    } else {
        name == "libSDL3.so" || name == "libSDL3.so.0" || name.starts_with("libSDL3.so.")
    };
    if !expected_name {
        return false;
    }
    if !std::fs::symlink_metadata(dll)
        .map(|m| m.is_file() && !m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return false;
    }
    let Ok(canon) = std::fs::canonicalize(dll) else {
        return false;
    };
    let mut allowed_roots = vec![crate::config::engines_dir()];
    for g in crate::config::load_library() {
        if !g.install_dir.trim().is_empty() {
            allowed_roots.push(PathBuf::from(&g.install_dir));
        }
        if !g.data_dir.trim().is_empty() {
            allowed_roots.push(PathBuf::from(&g.data_dir));
        }
    }
    allowed_roots
        .iter()
        .filter_map(|r| std::fs::canonicalize(r).ok())
        .any(|root| crate::guards::path_starts_with_ci(&canon, &root))
}

/// The probe itself: loads `dll`, lists the controllers as ares does, prints one line each.
pub fn print_pads(dll: &Path) {
    use std::io::Write;
    if !is_allowed_sdl_library(dll) {
        return;
    }
    let lines = probe(dll).unwrap_or_default();
    let mut out = std::io::stdout();
    for (identity, mapping) in lines {
        let _ = writeln!(out, "{identity}\t{mapping}");
    }
    let _ = out.flush();
}

/// A library opened for the probe, which ends right after: it is never closed.
#[cfg(windows)]
struct Library(windows_sys::Win32::Foundation::HMODULE);

#[cfg(windows)]
impl Library {
    fn open(path: &Path) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a zero-terminated path, alive for the call
        let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        (!module.is_null()).then_some(Library(module))
    }

    fn symbol(&self, name: &CStr) -> Option<*const c_void> {
        use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
        // SAFETY: an open library and a zero-terminated name
        unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }.map(|found| found as *const c_void)
    }
}

/// A library opened for the probe, which ends right after: it is never closed.
#[cfg(not(windows))]
struct Library(*mut c_void);

#[cfg(not(windows))]
impl Library {
    fn open(path: &Path) -> Option<Self> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: a zero-terminated path, alive for the call
        let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        (!library.is_null()).then_some(Library(library))
    }

    fn symbol(&self, name: &CStr) -> Option<*const c_void> {
        // SAFETY: an open library and a zero-terminated name
        let found = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        (!found.is_null()).then_some(found.cast_const())
    }
}

fn probe(dll: &Path) -> Option<Vec<(String, String)>> {
    use std::ffi::{c_char, c_int};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid([u8; 16]);
    const INIT_JOYSTICK: u32 = 0x0200;
    const INIT_GAMEPAD: u32 = 0x2000;
    const INIT_EVENTS: u32 = 0x4000;

    let library = Library::open(dll)?;
    macro_rules! function {
        ($name:literal, $kind:ty) => {{
            let found = library.symbol($name)?;
            // SAFETY: the type is SDL 3's own for this function
            unsafe { std::mem::transmute::<*const c_void, $kind>(found) }
        }};
    }
    let init = function!(c"SDL_Init", unsafe extern "C" fn(u32) -> bool);
    let pump = function!(c"SDL_PumpEvents", unsafe extern "C" fn());
    let joysticks = function!(c"SDL_GetJoysticks", unsafe extern "C" fn(*mut c_int) -> *mut u32);
    let guid_for = function!(c"SDL_GetJoystickGUIDForID", unsafe extern "C" fn(u32) -> Guid);
    let guid_text = function!(c"SDL_GUIDToString", unsafe extern "C" fn(Guid, *mut c_char, c_int));
    let vendor = function!(c"SDL_GetJoystickVendorForID", unsafe extern "C" fn(u32) -> u16);
    let product = function!(c"SDL_GetJoystickProductForID", unsafe extern "C" fn(u32) -> u16);
    let mapping_for = function!(c"SDL_GetGamepadMappingForGUID", unsafe extern "C" fn(Guid) -> *mut c_char);
    let free = function!(c"SDL_free", unsafe extern "C" fn(*mut c_void));
    let quit = function!(c"SDL_Quit", unsafe extern "C" fn());

    // SAFETY: SDL 3's documented calls, each pointer it returns read then given back to SDL_free
    unsafe {
        if !init(INIT_EVENTS | INIT_JOYSTICK | INIT_GAMEPAD) {
            return None;
        }
        // Controllers that answer a moment late are listed too, as ares lists them once started
        for _ in 0..3 {
            pump();
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut count: c_int = 0;
        let ids = joysticks(&mut count);
        let listed = if ids.is_null() { 0 } else { usize::try_from(count).unwrap_or(0) };
        let mut found = Vec::new();
        for i in 0..listed {
            let id = *ids.add(i);
            let guid = guid_for(id);
            let mut text = [0 as c_char; 64];
            guid_text(guid, text.as_mut_ptr(), text.len() as c_int);
            let text = CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned();
            // ares: the GUID, or the vendor and product when it is all zeros
            let identity = if !text.is_empty() && text.bytes().any(|b| b != b'0') {
                text
            } else {
                format!("VID:{}|PID:{}", vendor(id), product(id))
            };
            let raw = mapping_for(guid);
            let mapping = if raw.is_null() {
                String::new()
            } else {
                let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
                free(raw.cast());
                text
            };
            // The GUID and the name come first: the fields after them are the layout
            let fields = mapping.splitn(3, ',').nth(2).unwrap_or("").to_string();
            found.push((identity, fields));
        }
        if !ids.is_null() {
            free(ids.cast());
        }
        quit();
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_controllers_alike_get_two_ranks() {
        let ids = |list: &[&str]| devices(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            ids(&["0300aaaa", "0300bbbb", "0300aaaa", "VID:1118|PID:767"]),
            ["0300aaaa/0", "0300bbbb/0", "0300aaaa/1", "VID:1118|PID:767/0"]
        );
    }

    #[test]
    fn the_probe_s_lines_become_controllers() {
        let pads = parse("03004c8a7e0500000920000000006800\ta:b0,b:b1\n\nbad line\n03004c8a7e0500000920000000006800\t\n");
        assert_eq!(
            pads,
            [
                Pad { device: "03004c8a7e0500000920000000006800/0".into(), mapping: "a:b0,b:b1".into() },
                Pad { device: "03004c8a7e0500000920000000006800/1".into(), mapping: String::new() },
            ]
        );
    }
}
