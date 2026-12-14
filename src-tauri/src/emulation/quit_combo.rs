//! Minus and Plus held together quit a game, as gopher64 does by itself for the N64. ares binds one
//! button per hotkey, never two at once, and a recomp has its own idea of both: Mango watches the
//! controllers while a game runs (`watch`), then stops it as « Arrêter » does.
//!
//! Mango only listens: XInput for Xbox pads, and the input reports of Nintendo and PlayStation
//! controllers, which every handle open on them receives. It sends them nothing, so the engine
//! that drives them is not disturbed.

use std::time::Duration;

pub const MINUS: u8 = 1;
pub const PLUS: u8 = 2;
const BOTH: u8 = MINUS | PLUS;

/// Both held this long quit an emulated game: a quick Start then Select in a menu does not.
pub const PRESSED: Duration = Duration::from_millis(100);
/// And this long a recomp, which may open a menu of its own with both, as Super Mario Odyssey and Link's
/// Awakening do: a press is theirs.
pub const HELD: Duration = Duration::from_millis(1500);

const NINTENDO: u16 = 0x057E;
/// Switch Joy-Con (L), Joy-Con (R), Pro Controller, Charging Grip, and the SNES, N64 and Mega
/// Drive controllers of Nintendo Switch Online: they all report their buttons the same way.
const NINTENDO_PADS: [u16; 7] = [0x2006, 0x2007, 0x2009, 0x200E, 0x2017, 0x2019, 0x201E];
const SONY: u16 = 0x054C;
/// The second one by Sony's own wireless adaptor.
const DUALSHOCK4: [u16; 3] = [0x05C4, 0x0BA0, 0x09CC];
/// Half a controller each, with Minus on the left and Plus on the right; the grip shows both.
const JOYCON: [u16; 3] = [0x2006, 0x2007, 0x200E];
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

/// Minus and Plus are both held on one of these controllers: two players who press one each do not quit.
/// `(is half a controller, its buttons)`: the halves count as one.
fn both_on_one(controllers: impl Iterator<Item = (bool, u8)>) -> bool {
    let mut halves = 0;
    for (half, buttons) in controllers {
        if half {
            halves |= buttons;
        } else if buttons & BOTH == BOTH {
            return true;
        }
    }
    halves & BOTH == BOTH
}

/// Tells when Minus and Plus have been held together long enough, from one reading to the next.
pub struct Combo {
    long_enough: Duration,
    since: Option<std::time::Instant>,
    before: Option<u32>,
}

impl Combo {
    pub fn new(long_enough: Duration) -> Self {
        Combo { long_enough, since: None, before: None }
    }

    /// The program they were pressed for, once held long enough: the last one in front before they went
    /// down, `front` being the one in front now, if there is one. Windows takes the two of an Xbox pad for
    /// its Xbox button, and opens its Game Bar over the game as soon as they are down.
    pub fn held(&mut self, both: bool, front: Option<u32>, now: std::time::Instant) -> Option<u32> {
        if !both {
            self.since = None;
            self.before = front.or(self.before);
            return None;
        }
        self.before.filter(|_| now.duration_since(*self.since.get_or_insert(now)) >= self.long_enough)
    }
}

/// Whether a controller Mango can read is plugged in: an Xbox pad, a Nintendo or a PlayStation one.
pub fn plugged() -> bool {
    windows::plugged()
}

pub use self::windows::Pads;

mod windows {
    use super::{both_on_one, family, report_buttons, xinput_buttons, Family, JOYCON, NINTENDO};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
    use std::sync::Arc;
    use crate::emulation::hid::{hid_paths, open_handle};
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetPreparsedData, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
        HIDP_STATUS_SUCCESS,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, ERROR_SUCCESS, GENERIC_READ, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{ReadFile, FILE_FLAG_OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    /// The Back and Start of an XInput pad, if there is one there.
    fn xinput(user: u32) -> Option<u8> {
        let mut state: XINPUT_STATE = unsafe { std::mem::zeroed() };
        let found = unsafe { XInputGetState(user, &mut state) } == ERROR_SUCCESS;
        found.then(|| xinput_buttons(state.Gamepad.wButtons))
    }

    /// An XInput pad, or a Nintendo or PlayStation controller, plugged in now.
    pub fn plugged() -> bool {
        (0..4).any(|user| xinput(user).is_some()) || hid_paths().iter().any(|path| identify(path).is_some())
    }

    /// One controller read in a thread of its own.
    struct Reader {
        half: bool,
        buttons: Arc<AtomicU8>,
        stop: Arc<AtomicBool>,
        alive: Arc<AtomicBool>,
        reports: Arc<AtomicU32>,
    }

    /// The controllers plugged in: Nintendo and PlayStation ones each by its device path, and the numbers
    /// of XInput's. Asking for one that is not there is slow.
    #[derive(Default)]
    pub struct Pads {
        readers: HashMap<String, Reader>,
        xinput: Vec<u32>,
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
            self.xinput = (0..4).filter(|&user| xinput(user).is_some()).collect();
        }

        /// Minus and Plus are held, on one controller.
        pub fn both(&self) -> bool {
            let read = self.readers.values().map(|r| (r.half, r.buttons.load(Ordering::Relaxed)));
            both_on_one(read.chain(self.xinput.iter().filter_map(|&user| Some((false, xinput(user)?)))))
        }

        #[cfg(test)]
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

    /// The controller at `path` if Mango knows it, whether it is half of one, and the length of its input
    /// reports.
    fn identify(path: &str) -> Option<(Family, bool, usize)> {
        // Asking who it is needs no access: keyboards and mice refuse to be opened for reading
        let handle = open_handle(path, 0, 0)?;
        let found = unsafe {
            let mut attributes: HIDD_ATTRIBUTES = std::mem::zeroed();
            attributes.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
            let known = HidD_GetAttributes(handle, &mut attributes)
                .then(|| family(attributes.VendorID, attributes.ProductID))
                .flatten();
            let half = attributes.VendorID == NINTENDO && JOYCON.contains(&attributes.ProductID);
            known.and_then(|family| {
                let mut preparsed = 0;
                if !HidD_GetPreparsedData(handle, &mut preparsed) {
                    return None;
                }
                let mut caps: HIDP_CAPS = std::mem::zeroed();
                let status = HidP_GetCaps(preparsed, &mut caps);
                HidD_FreePreparsedData(preparsed);
                (status == HIDP_STATUS_SUCCESS && caps.InputReportByteLength > 0)
                    .then_some((family, half, caps.InputReportByteLength as usize))
            })
        };
        unsafe { CloseHandle(handle) };
        found
    }

    fn open(path: &str) -> Option<Reader> {
        let (family, half, length) = identify(path)?;
        let handle = open_handle(path, GENERIC_READ, FILE_FLAG_OVERLAPPED)?;
        let reader = Reader {
            half,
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
        assert_eq!(family(0x054C, 0x0BA0), Some(Family::DualShock4));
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

    /// With a controller on which Minus and Plus are held for two seconds, some seconds after this starts.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_minus_and_plus_held_are_seen() {
        let (mut pads, mut combo) = (windows::Pads::default(), Combo::new(HELD));
        let (start, mut scanned) = (Instant::now(), None::<Instant>);
        let (mut seen, mut slowest) = (0, Duration::ZERO);
        while start.elapsed() < Duration::from_secs(20) {
            if scanned.is_none_or(|at| at.elapsed() >= Duration::from_secs(2)) {
                let from = Instant::now();
                pads.rescan();
                slowest = slowest.max(from.elapsed());
                scanned = Some(Instant::now());
            }
            let both = pads.both();
            seen += u32::from(both);
            if combo.held(both, Some(1), Instant::now()).is_some() {
                println!("held after {:?}, {seen} readings, the slowest look for controllers {slowest:?}", start.elapsed());
                pads.close();
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        pads.close();
        panic!("never held: {seen} readings with both, the slowest look for controllers {slowest:?}");
    }

    #[test]
    fn both_must_be_held_a_moment() {
        let start = Instant::now();
        // With the game in front; `readings` are whether both are down, and when
        let held = |long_enough: Duration, readings: &[(bool, u64)]| {
            let mut combo = Combo::new(long_enough);
            combo.held(false, Some(7), start);
            readings.iter().fold(None, |_, &(both, ms)| combo.held(both, Some(7), start + Duration::from_millis(ms)))
        };
        assert_eq!(held(PRESSED, &[(true, 10)]), None);
        assert_eq!(held(PRESSED, &[(true, 10), (true, 60)]), None);
        assert_eq!(held(PRESSED, &[(true, 10), (true, 130)]), Some(7));
        // Released, it starts over
        assert_eq!(held(PRESSED, &[(true, 10), (false, 60), (true, 130)]), None);
        // A recomp keeps the press that opens its own menu
        assert_eq!(held(HELD, &[(true, 10), (true, 800)]), None);
        assert_eq!(held(HELD, &[(true, 10), (true, 1600)]), Some(7));
    }

    #[test]
    fn they_are_for_the_program_in_front_before_they_went_down() {
        let (game, other, start) = (Some(7), Some(9), Instant::now());
        let after = |ms: u64| start + Duration::from_millis(ms);
        // With an Xbox pad, Windows opens its Game Bar over the game, then goes to another window
        let mut combo = Combo::new(HELD);
        assert_eq!(combo.held(false, game, start), None);
        assert_eq!(combo.held(true, None, after(20)), None);
        // Not held long enough: the Game Bar stays there, and the next press is for the game all the same
        assert_eq!(combo.held(false, None, after(400)), None);
        assert_eq!(combo.held(true, None, after(900)), None);
        assert_eq!(combo.held(true, other, after(2500)), game);
        // The player went to another program before: not for the game, even if it comes back meanwhile
        let mut combo = Combo::new(PRESSED);
        assert_eq!(combo.held(false, other, start), None);
        assert_eq!(combo.held(true, game, after(20)), None);
        assert_eq!(combo.held(true, game, after(150)), other);
        // They were down before Mango looked: from the game before, maybe
        let mut combo = Combo::new(PRESSED);
        assert_eq!(combo.held(true, game, start), None);
        assert_eq!(combo.held(true, game, after(500)), None);
    }

    #[test]
    fn one_controller_quits_not_two_players() {
        let both = |controllers: &[(bool, u8)]| both_on_one(controllers.iter().copied());
        assert!(both(&[(false, 0), (false, MINUS | PLUS)]));
        // One pauses while the other looks at the map
        assert!(!both(&[(false, MINUS), (false, PLUS)]));
        // A left and a right Joy-Con, with a button each
        assert!(both(&[(true, MINUS), (true, PLUS)]));
        assert!(!both(&[(true, MINUS), (false, PLUS)]) && !both(&[(true, MINUS)]) && !both(&[]));
    }
}
