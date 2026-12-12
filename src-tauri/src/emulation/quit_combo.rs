//! Minus and Plus held together quit an emulated game, as gopher64 does by itself for the N64.
//! ares binds one button per hotkey, never two at once, so Mango watches the controllers while
//! one of its games runs, then stops it as « Arrêter » does.
//!
//! Mango only listens: XInput for Xbox pads, and the input reports of Nintendo and PlayStation
//! controllers, which every handle open on them receives. It sends them nothing, so the engine
//! that drives them is not disturbed.

use std::time::Duration;

pub const MINUS: u8 = 1;
pub const PLUS: u8 = 2;
const BOTH: u8 = MINUS | PLUS;

/// Both held this long: a quick Start then Select in a menu does not quit.
const HOLD: Duration = Duration::from_millis(100);
const POLL: Duration = Duration::from_millis(16);
/// Controllers plugged in during the game are found again this often.
const RESCAN: Duration = Duration::from_secs(2);
/// The game's window gets an empty message this often, which keeps the taskbar behind it.
const KEEP: Duration = Duration::from_secs(1);

const NINTENDO: u16 = 0x057E;
/// Switch Joy-Con (L), Joy-Con (R), Pro Controller, Charging Grip, and the SNES, N64 and Mega
/// Drive controllers of Nintendo Switch Online: they all report their buttons the same way.
const NINTENDO_PADS: [u16; 7] = [0x2006, 0x2007, 0x2009, 0x200E, 0x2017, 0x2019, 0x201E];
const SONY: u16 = 0x054C;
const DUALSHOCK4: [u16; 2] = [0x05C4, 0x09CC];
const DUALSENSE: [u16; 2] = [0x0CE6, 0x0DF2];

/// The controllers whose reports Mango knows how to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Nintendo,
    DualShock4,
    DualSense,
}

pub fn family(vendor: u16, product: u16) -> Option<Family> {
    match vendor {
        NINTENDO if NINTENDO_PADS.contains(&product) => Some(Family::Nintendo),
        SONY if DUALSHOCK4.contains(&product) => Some(Family::DualShock4),
        SONY if DUALSENSE.contains(&product) => Some(Family::DualSense),
        _ => None,
    }
}

/// Minus and Plus (Share or Create and Options on a PlayStation pad) in one input report, its
/// report ID first, as Windows hands it over.
pub fn report_buttons(family: Family, report: &[u8]) -> u8 {
    let (index, minus, plus) = match (family, report.first()) {
        // Full reports, and replies to commands, once the engine has set the controller up
        (Family::Nintendo, Some(0x21 | 0x30 | 0x31 | 0x32 | 0x33)) => (4, 0x01, 0x02),
        // The simple report it sends before
        (Family::Nintendo, Some(0x3F)) => (2, 0x01, 0x02),
        // USB, and Bluetooth before the engine asks for full reports
        (Family::DualShock4, Some(0x01)) => (6, 0x10, 0x20),
        (Family::DualShock4, Some(0x11)) => (8, 0x10, 0x20),
        (Family::DualSense, Some(0x01)) if report.len() > 10 => (9, 0x10, 0x20),
        (Family::DualSense, Some(0x01)) => (6, 0x10, 0x20),
        (Family::DualSense, Some(0x31)) => (10, 0x10, 0x20),
        _ => return 0,
    };
    let Some(&byte) = report.get(index) else {
        return 0;
    };
    (if byte & minus != 0 { MINUS } else { 0 }) | (if byte & plus != 0 { PLUS } else { 0 })
}

/// XInput's Back and Start, as Minus and Plus.
pub fn xinput_buttons(buttons: u16) -> u8 {
    const START: u16 = 0x0010;
    const BACK: u16 = 0x0020;
    (if buttons & BACK != 0 { MINUS } else { 0 }) | (if buttons & START != 0 { PLUS } else { 0 })
}

/// Tells when Minus and Plus have been held together long enough, from one reading to the next.
#[derive(Default)]
pub struct Combo {
    since: Option<std::time::Instant>,
}

impl Combo {
    pub fn held(&mut self, buttons: u8, now: std::time::Instant) -> bool {
        if buttons & BOTH != BOTH {
            self.since = None;
            return false;
        }
        now.duration_since(*self.since.get_or_insert(now)) >= HOLD
    }
}

/// While `game_id` runs, stops it when Minus and Plus are held together.
#[cfg(windows)]
pub fn watch(app: tauri::AppHandle, game_id: String) {
    use crate::guards::lock_recover;
    use crate::launcher::AppState;
    use tauri::Manager;

    std::thread::spawn(move || {
        let mut pads = windows::Pads::default();
        let mut combo = Combo::default();
        let mut scanned: Option<std::time::Instant> = None;
        let (mut window, mut kept) = (None, None::<std::time::Instant>);
        loop {
            let Some(pid) = lock_recover(&app.state::<AppState>().running).get(&game_id).map(|r| r.pid) else {
                break;
            };
            if pid != 0 && kept.is_none_or(|at| at.elapsed() >= KEEP) {
                kept = Some(std::time::Instant::now());
                crate::front::keep_full_screen(&mut window, pid);
            }
            if scanned.is_none_or(|at| at.elapsed() >= RESCAN) {
                pads.rescan();
                scanned = Some(std::time::Instant::now());
            }
            if combo.held(pads.buttons() | windows::xinput(), std::time::Instant::now()) {
                let (app, id) = (app.clone(), game_id.clone());
                tauri::async_runtime::spawn(async move {
                    let _ = crate::launcher::stop_game_process(&app, &id).await;
                });
                break;
            }
            std::thread::sleep(POLL);
        }
        pads.close();
    });
}

#[cfg(not(windows))]
pub fn watch(_app: tauri::AppHandle, _game_id: String) {}

/// Whether a controller Mango can read is plugged in: an Xbox pad, a Nintendo or a PlayStation one.
#[cfg(windows)]
pub fn plugged() -> bool {
    windows::plugged()
}

#[cfg(not(windows))]
pub fn plugged() -> bool {
    false
}

#[cfg(windows)]
mod windows {
    use super::{family, report_buttons, xinput_buttons, Family};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
    use std::sync::Arc;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps,
        HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, ERROR_SUCCESS, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    /// The Back and Start of the four XInput pads.
    pub fn xinput() -> u8 {
        (0..4).fold(0, |held, user| {
            let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
            if unsafe { XInputGetState(user, &mut state) } == ERROR_SUCCESS {
                held | xinput_buttons(state.Gamepad.wButtons)
            } else {
                held
            }
        })
    }

    /// An XInput pad, or a Nintendo or PlayStation controller, plugged in now.
    pub fn plugged() -> bool {
        let xinput = (0..4).any(|user| {
            let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
            let result = unsafe { XInputGetState(user, &mut state) };
            result == ERROR_SUCCESS
        });
        xinput || hid_paths().iter().any(|path| identify(path).is_some())
    }

    /// One controller read in a thread of its own.
    struct Reader {
        buttons: Arc<AtomicU8>,
        stop: Arc<AtomicBool>,
        alive: Arc<AtomicBool>,
        reports: Arc<AtomicU32>,
    }

    /// The Nintendo and PlayStation controllers plugged in, each by its device path.
    #[derive(Default)]
    pub struct Pads {
        readers: HashMap<String, Reader>,
    }

    impl Pads {
        pub fn rescan(&mut self) {
            self.readers.retain(|_, reader| reader.alive.load(Ordering::Relaxed));
            for path in hid_paths() {
                if self.readers.contains_key(&path) {
                    continue;
                }
                if let Some(reader) = open(&path) {
                    self.readers.insert(path, reader);
                }
            }
        }

        pub fn buttons(&self) -> u8 {
            self.readers.values().fold(0, |held, r| held | r.buttons.load(Ordering::Relaxed))
        }

        /// Reports received so far, from every controller.
        #[cfg(test)]
        pub fn reports(&self) -> u32 {
            self.readers.values().map(|r| r.reports.load(Ordering::Relaxed)).sum()
        }

        pub fn close(&mut self) {
            for reader in self.readers.values() {
                reader.stop.store(true, Ordering::Relaxed);
            }
            self.readers.clear();
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The device paths of every HID interface present.
    fn hid_paths() -> Vec<String> {
        let mut paths = Vec::new();
        unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let set = SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if set == -1 {
                return paths;
            }
            for index in 0.. {
                let mut data: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
                data.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, index, &mut data) == 0 {
                    break;
                }
                let mut needed = 0u32;
                SetupDiGetDeviceInterfaceDetailW(set, &data, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut());
                if needed < 8 {
                    continue;
                }
                // u32 words: the structure needs their alignment
                let mut buffer = vec![0u32; needed.div_ceil(4) as usize];
                let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &data, detail, needed, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                    continue;
                }
                let start = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
                let count = (needed as usize - 4) / 2;
                let units = std::slice::from_raw_parts(start, count);
                let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
                paths.push(String::from_utf16_lossy(&units[..end]));
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        paths
    }

    fn open_handle(path: &str, access: u32, flags: u32) -> Option<HANDLE> {
        let handle = unsafe {
            CreateFileW(
                wide(path).as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                flags,
                std::ptr::null_mut(),
            )
        };
        (handle != INVALID_HANDLE_VALUE).then_some(handle)
    }

    /// The controller at `path` if Mango knows it, and the length of its input reports.
    fn identify(path: &str) -> Option<(Family, usize)> {
        // Asking who it is needs no access: keyboards and mice refuse to be opened for reading
        let handle = open_handle(path, 0, 0)?;
        let found = unsafe {
            let mut attributes: HIDD_ATTRIBUTES = std::mem::zeroed();
            attributes.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
            let known = HidD_GetAttributes(handle, &mut attributes)
                .then(|| family(attributes.VendorID, attributes.ProductID))
                .flatten();
            known.and_then(|family| {
                let mut preparsed = 0;
                if !HidD_GetPreparsedData(handle, &mut preparsed) {
                    return None;
                }
                let mut caps: HIDP_CAPS = std::mem::zeroed();
                let status = HidP_GetCaps(preparsed, &mut caps);
                HidD_FreePreparsedData(preparsed);
                (status == HIDP_STATUS_SUCCESS && caps.InputReportByteLength > 0)
                    .then_some((family, caps.InputReportByteLength as usize))
            })
        };
        unsafe { CloseHandle(handle) };
        found
    }

    fn open(path: &str) -> Option<Reader> {
        let (family, length) = identify(path)?;
        let handle = open_handle(path, GENERIC_READ, FILE_FLAG_OVERLAPPED)?;
        let reader = Reader {
            buttons: Arc::new(AtomicU8::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(true)),
            reports: Arc::new(AtomicU32::new(0)),
        };
        let (buttons, stop, alive) = (reader.buttons.clone(), reader.stop.clone(), reader.alive.clone());
        let reports = reader.reports.clone();
        // The handle goes to the thread, as a number: it is the only one to use it
        let raw = handle as usize;
        std::thread::spawn(move || {
            read_reports(raw as HANDLE, family, length, &buttons, &stop, &reports);
            buttons.store(0, Ordering::Relaxed);
            alive.store(false, Ordering::Relaxed);
        });
        Some(reader)
    }

    /// Reads the controller's reports until told to stop or until it is unplugged.
    fn read_reports(handle: HANDLE, family: Family, length: usize, buttons: &AtomicU8, stop: &AtomicBool, reports: &AtomicU32) {
        unsafe {
            let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
            if event.is_null() {
                CloseHandle(handle);
                return;
            }
            let mut report = vec![0u8; length];
            'reports: while !stop.load(Ordering::Relaxed) {
                let mut overlapped: OVERLAPPED = std::mem::zeroed();
                overlapped.hEvent = event;
                ResetEvent(event);
                let started = ReadFile(handle, report.as_mut_ptr(), length as u32, std::ptr::null_mut(), &mut overlapped);
                if started == 0 && GetLastError() != ERROR_IO_PENDING {
                    break;
                }
                loop {
                    match WaitForSingleObject(event, 50) {
                        WAIT_OBJECT_0 => break,
                        WAIT_TIMEOUT if !stop.load(Ordering::Relaxed) => continue,
                        _ => {
                            // Stopped, or failed: the read is taken back before its buffer goes
                            CancelIoEx(handle, &overlapped);
                            let mut read = 0u32;
                            GetOverlappedResult(handle, &overlapped, &mut read, 1);
                            break 'reports;
                        }
                    }
                }
                let mut read = 0u32;
                if GetOverlappedResult(handle, &overlapped, &mut read, 0) == 0 {
                    break;
                }
                let read = (read as usize).min(report.len());
                buttons.store(report_buttons(family, &report[..read]), Ordering::Relaxed);
                reports.fetch_add(1, Ordering::Relaxed);
            }
            CloseHandle(event);
            CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn nintendo_reports_give_minus_and_plus() {
        // Full report of a Pro Controller: Minus and Plus are the shared byte, after the timer and
        // the battery
        let mut full = [0u8; 64];
        full[0] = 0x30;
        full[4] = 0x03;
        assert_eq!(report_buttons(Family::Nintendo, &full), MINUS | PLUS);
        full[4] = 0x10; // Home alone
        assert_eq!(report_buttons(Family::Nintendo, &full), 0);
        full[3] = 0xFF; // every face button, which is not Minus or Plus
        assert_eq!(report_buttons(Family::Nintendo, &full), 0);
        // A Joy-Con (L) carries Minus only, a Joy-Con (R) Plus only
        full[4] = 0x01;
        assert_eq!(report_buttons(Family::Nintendo, &full), MINUS);
        // The simple report sent before the engine sets the controller up
        let mut simple = [0u8; 12];
        simple[0] = 0x3F;
        simple[2] = 0x02;
        assert_eq!(report_buttons(Family::Nintendo, &simple), PLUS);
        // A reply to a command carries the buttons too; other reports do not
        full[0] = 0x21;
        full[4] = 0x03;
        assert_eq!(report_buttons(Family::Nintendo, &full), MINUS | PLUS);
        full[0] = 0x81;
        assert_eq!(report_buttons(Family::Nintendo, &full), 0);
        // Cut short: nothing
        assert_eq!(report_buttons(Family::Nintendo, &[0x30, 0, 0]), 0);
    }

    #[test]
    fn playstation_reports_give_share_and_options() {
        let mut usb = [0u8; 64];
        usb[0] = 0x01;
        usb[6] = 0x30;
        assert_eq!(report_buttons(Family::DualShock4, &usb), MINUS | PLUS);
        let mut bluetooth = [0u8; 78];
        bluetooth[0] = 0x11;
        bluetooth[8] = 0x20;
        assert_eq!(report_buttons(Family::DualShock4, &bluetooth), PLUS);
        let mut dualsense = [0u8; 64];
        dualsense[0] = 0x01;
        dualsense[9] = 0x10;
        assert_eq!(report_buttons(Family::DualSense, &dualsense), MINUS);
        let mut basic = [0u8; 10];
        basic[0] = 0x01;
        basic[6] = 0x30;
        assert_eq!(report_buttons(Family::DualSense, &basic), MINUS | PLUS);
        let mut enhanced = [0u8; 78];
        enhanced[0] = 0x31;
        enhanced[10] = 0x30;
        assert_eq!(report_buttons(Family::DualSense, &enhanced), MINUS | PLUS);
    }

    #[test]
    fn only_known_controllers_are_read() {
        assert_eq!(family(0x057E, 0x2009), Some(Family::Nintendo));
        assert_eq!(family(0x057E, 0x2017), Some(Family::Nintendo));
        assert_eq!(family(0x054C, 0x09CC), Some(Family::DualShock4));
        assert_eq!(family(0x054C, 0x0CE6), Some(Family::DualSense));
        // A Nintendo device that is no controller, a keyboard
        assert_eq!(family(0x057E, 0x0337), None);
        assert_eq!(family(0x046D, 0xC52B), None);
    }

    #[test]
    fn xinput_back_and_start_are_minus_and_plus() {
        assert_eq!(xinput_buttons(0x0030), MINUS | PLUS);
        assert_eq!(xinput_buttons(0x0010), PLUS);
        assert_eq!(xinput_buttons(0x1000), 0); // A
    }

    /// With a Pro Controller plugged in, and the SDL3.dll of ares or of a recomp in `MANGO_SDL3`:
    /// while SDL drives the controller, as ares does, its reports reach Mango too.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_controller_reports_reach_mango_while_sdl_drives_it() {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH};
        let Some(dll) = std::env::var_os("MANGO_SDL3") else {
            println!("skipped: no MANGO_SDL3");
            return;
        };
        let path: Vec<u16> = dll.encode_wide().chain([0]).collect();
        let module = unsafe { LoadLibraryExW(path.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        assert!(!module.is_null(), "SDL3.dll");
        macro_rules! function {
            ($name:literal, $kind:ty) => {{
                let found = unsafe { GetProcAddress(module, concat!($name, "\0").as_ptr()) }.expect($name);
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(found) }
            }};
        }
        let init = function!("SDL_Init", unsafe extern "C" fn(u32) -> bool);
        let pump = function!("SDL_PumpEvents", unsafe extern "C" fn());
        let gamepads = function!("SDL_GetGamepads", unsafe extern "C" fn(*mut i32) -> *mut u32);
        let open = function!("SDL_OpenGamepad", unsafe extern "C" fn(u32) -> *mut std::ffi::c_void);
        let quit = function!("SDL_Quit", unsafe extern "C" fn());
        unsafe {
            assert!(init(0x4000 | 0x0200 | 0x2000));
            for _ in 0..5 {
                pump();
                std::thread::sleep(Duration::from_millis(100));
            }
            let mut count = 0;
            let ids = gamepads(&mut count);
            assert!(count > 0, "no controller");
            assert!(!open(*ids).is_null());
        }
        let mut pads = windows::Pads::default();
        pads.rescan();
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            unsafe { pump() };
            std::thread::sleep(Duration::from_millis(16));
        }
        let (reports, buttons) = (pads.reports(), pads.buttons());
        pads.close();
        unsafe { quit() };
        println!("{reports} reports in 2 s, buttons held: {buttons}");
        assert!(reports > 20, "reports seen: {reports}");
        assert_eq!(buttons, 0, "nobody presses Minus or Plus");
    }

    #[test]
    fn both_must_be_held_a_moment() {
        let mut combo = Combo::default();
        let start = Instant::now();
        assert!(!combo.held(MINUS | PLUS, start));
        assert!(!combo.held(MINUS | PLUS, start + Duration::from_millis(50)));
        assert!(combo.held(MINUS | PLUS, start + Duration::from_millis(120)));
        // Released, it starts over; one button alone never quits
        let mut combo = Combo::default();
        assert!(!combo.held(MINUS | PLUS, start));
        assert!(!combo.held(MINUS, start + Duration::from_millis(60)));
        assert!(!combo.held(MINUS | PLUS, start + Duration::from_millis(120)));
        assert!(!combo.held(PLUS, start + Duration::from_millis(500)));
    }
}
