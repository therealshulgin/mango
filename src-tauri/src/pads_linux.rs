//! The controllers of a Linux PC, for Mango's interface. WebKit leaves the D-pad of a Switch Pro
//! Controller unread, and takes the left and top buttons for each other: Mango reads them from the
//! kernel, which every program may do at once, and hands the page what its own gamepads would be.
//!
//! One controller at a time: Steam shows a second one, its own, for each it handles, and every
//! press would count twice.

use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Mango's window has the keyboard: what is pressed is for it. A game gets the controllers alone.
static IN_FRONT: AtomicBool = AtomicBool::new(true);

/// Rung as Mango comes back to the front, to tell the page at once what is held down then. It went
/// by what was held as Mango left until then, for half a second: the selection moved by itself.
static BELL: OnceLock<Option<File>> = OnceLock::new();

fn new_bell() -> Option<File> {
    // SAFETY: takes nothing, and gives a file of its own or a negative number
    let bell = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    // SAFETY: just opened, for this `File` alone
    (bell >= 0).then(|| unsafe { File::from_raw_fd(bell) })
}

/// Whether Mango has the front. Without its window (`backstage`: started by a game's shortcut, or closed while
/// the game was on), never: no window tells it then, and Minus and Plus were not watched.
fn has_the_front() -> bool {
    IN_FRONT.load(Ordering::Relaxed) && !crate::backstage::is_unseen()
}

/// Mango's window came to the front, or left it.
pub fn set_in_front(now: bool) {
    IN_FRONT.store(now, Ordering::Relaxed);
    if let Some(mut bell) = BELL.get_or_init(new_bell).as_ref().filter(|_| now) {
        let _ = bell.write_all(&1u64.to_ne_bytes());
    }
}

/// Controllers are looked for this often: one just plugged in, one the session just opened to the
/// player.
const RESCAN: Duration = Duration::from_millis(1500);
/// The state is told again this often, for a page that was not listening yet.
const REPEAT: Duration = Duration::from_secs(1);
/// A controller left alone this long gives its place to another one.
const IDLE: Duration = Duration::from_millis(700);

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
/// The kernel kept no more events for Mango: some are lost.
const SYN_DROPPED: u16 = 3;
const BTN_SOUTH: u16 = 0x130;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_HAT0X: u16 = 16;
const ABS_HAT0Y: u16 = 17;

const NINTENDO: u16 = 0x057E;
const SONY: u16 = 0x054C;

/// A controller as a web page knows one, in the "standard" layout: its buttons by their place.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Pad {
    pub id: String,
    /// One bit a button: 0 bottom, 1 right, 2 left, 3 top, 12 to 15 the D-pad...
    pub buttons: u32,
    /// The left stick, from -1 to 1.
    pub axes: [f32; 2],
}

/// The place, in the standard layout, of a button of the kernel's. The kernel names them by their
/// place too, but for Xbox pads and their like, whose X it calls north and Y west.
fn standard_button(code: u16, vendor: u16) -> Option<u32> {
    let by_place = vendor == NINTENDO || vendor == SONY;
    Some(match code {
        0x130 => 0,
        0x131 => 1,
        0x133 => if by_place { 3 } else { 2 },
        0x134 => if by_place { 2 } else { 3 },
        0x136..=0x13B => u32::from(code - 0x136) + 4, // L, R, ZL, ZR, minus, plus
        0x13D => 10,
        0x13E => 11,
        0x220..=0x223 => u32::from(code - 0x220) + 12, // a D-pad of buttons
        0x13C => 16,
        _ => return None,
    })
}

/// An axis' least and greatest values.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Range(i32, i32);

impl Range {
    fn place(self, value: i32) -> f32 {
        let (low, high) = (f64::from(self.0), f64::from(self.1));
        if high <= low {
            return 0.0;
        }
        ((f64::from(value) - low) / (high - low) * 2.0 - 1.0).clamp(-1.0, 1.0) as f32
    }
}

/// A controller's layout and what it is doing.
#[derive(Debug, Default)]
struct State {
    vendor: u16,
    sticks: [Range; 2],
    pad: Pad,
}

impl State {
    /// One event of the kernel's. True when it changes something for the page.
    fn take(&mut self, kind: u16, code: u16, value: i32) -> bool {
        let before = (self.pad.buttons, self.pad.axes);
        let mut set = |bit: u32, down: bool| match down {
            true => self.pad.buttons |= 1 << bit,
            false => self.pad.buttons &= !(1 << bit),
        };
        match (kind, code) {
            (EV_KEY, _) => {
                if let Some(bit) = standard_button(code, self.vendor) {
                    set(bit, value != 0);
                }
            }
            (EV_ABS, ABS_HAT0X) => {
                set(14, value < 0);
                set(15, value > 0);
            }
            (EV_ABS, ABS_HAT0Y) => {
                set(12, value < 0);
                set(13, value > 0);
            }
            // In steps: a stick at rest never stops trembling
            (EV_ABS, ABS_X | ABS_Y) => {
                let at = usize::from(code);
                self.pad.axes[at] = (self.sticks[at].place(value) * 20.0).round() / 20.0;
            }
            _ => {}
        }
        (self.pad.buttons, self.pad.axes) != before
    }
}

/// What a device of the kernel's answers to a request (`ioctl`), in `LEN` bytes at most.
fn ask<const LEN: usize>(file: &File, number: u32) -> Option<[u8; LEN]> {
    const READ: u32 = 2 << 30;
    const INPUT: u32 = (b'E' as u32) << 8;
    let mut answer = [0u8; LEN];
    let request = READ | (LEN as u32) << 16 | INPUT | number;
    // SAFETY: the kernel writes at most `LEN` bytes, in `answer`, which outlives the call
    let told = unsafe { libc::ioctl(file.as_raw_fd(), request as libc::Ioctl, answer.as_mut_ptr().cast::<libc::c_void>()) };
    (told >= 0).then_some(answer)
}

/// Whether the kernel's `bits` hold the one of `code`.
fn has(bits: &[u8], code: u16) -> bool {
    bits.get(usize::from(code / 8)).is_some_and(|b| b & (1 << (code % 8)) != 0)
}

struct Device {
    path: PathBuf,
    file: File,
    state: State,
    /// When it was last touched.
    used: Option<Instant>,
}

impl Device {
    /// Opens `path` when it is a controller, with the buttons held down now.
    fn open(path: &Path) -> Option<Self> {
        let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
        ask::<96>(&file, 0x20 + u32::from(EV_KEY)).filter(|keys| has(keys, BTN_SOUTH))?;
        let id = ask::<8>(&file, 0x02).unwrap_or_default(); // bus, vendor, product, version
        let (vendor, product) = (u16::from_ne_bytes([id[2], id[3]]), u16::from_ne_bytes([id[4], id[5]]));
        let name = ask::<128>(&file, 0x06).unwrap_or([0; 128]);
        let name = String::from_utf8_lossy(name.split(|&b| b == 0).next().unwrap_or_default()).into_owned();

        let mut state = State { vendor, ..Default::default() };
        // As a browser writes it: the interface tells a Nintendo controller by its maker's number
        state.pad.id = format!("{name} (Vendor: {vendor:04x} Product: {product:04x})");
        let mut device = Device { path: path.to_path_buf(), file, state, used: None };
        device.look();
        Some(device)
    }

    /// Takes the stick and the buttons as they are now, whatever was told of them. True when it
    /// changes something for the page.
    fn look(&mut self) -> bool {
        let before = self.state.pad.clone();
        for code in [ABS_X, ABS_Y, ABS_HAT0X, ABS_HAT0Y] {
            // Its value, the least and the greatest, then three more Mango has no use for
            if let Some(axis) = ask::<24>(&self.file, 0x40 + u32::from(code)) {
                let number = |at: usize| i32::from_ne_bytes([axis[at], axis[at + 1], axis[at + 2], axis[at + 3]]);
                if let Some(stick) = self.state.sticks.get_mut(usize::from(code)) {
                    *stick = Range(number(4), number(8));
                }
                self.state.take(EV_ABS, code, number(0));
            }
        }
        if let Some(down) = ask::<96>(&self.file, 0x18) {
            for code in (BTN_SOUTH..0x140).chain(0x220..0x224) {
                self.state.take(EV_KEY, code, i32::from(has(&down, code)));
            }
        }
        self.state.pad != before
    }

    /// Reads what the controller did since. `None` once it is gone.
    fn read(&mut self) -> Option<bool> {
        const EVENT: usize = size_of::<libc::input_event>();
        let (mut changed, mut lost) = (false, false);
        let mut events = [0u8; EVENT * 32];
        loop {
            match self.file.read(&mut events) {
                Ok(0) => return None,
                Ok(read) => {
                    for event in events[..read].chunks_exact(EVENT) {
                        // After its time: the kind, the code and the value
                        let field = &event[EVENT - 8..];
                        let (kind, code) =
                            (u16::from_ne_bytes([field[0], field[1]]), u16::from_ne_bytes([field[2], field[3]]));
                        let value = i32::from_ne_bytes([field[4], field[5], field[6], field[7]]);
                        changed |= self.state.take(kind, code, value);
                        lost |= (kind, code) == (EV_SYN, SYN_DROPPED);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        // A PC kept busy by a game: a direction let go among what was lost stayed held down
        if lost {
            changed |= self.look();
        }
        if changed {
            self.used = Some(Instant::now());
        }
        Some(changed)
    }
}

/// Opens the controllers of `folder` that are not yet.
fn look_for(devices: &mut Vec<Device>, folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("event"))
        .map(|e| e.path())
        .filter(|path| !devices.iter().any(|d| d.path == *path))
        .collect();
    paths.sort();
    devices.extend(paths.iter().filter_map(|path| Device::open(path)));
}

/// Waits until one of the controllers has something to say, the bell rings, or `limit`.
fn wait(devices: &[Device], bell: Option<&File>, limit: Duration) {
    let mut watched: Vec<libc::pollfd> = devices
        .iter()
        .map(|d| &d.file)
        .chain(bell)
        .map(|file| libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 })
        .collect();
    // SAFETY: as many entries as told, alive for the call
    unsafe { libc::poll(watched.as_mut_ptr(), watched.len() as libc::nfds_t, limit.as_millis() as i32) };
    // Heard: it is silent again until the next time
    if let Some(mut bell) = bell {
        let _ = bell.read(&mut [0; 8]);
    }
}

/// Tells the page (`pad`) what the controller in hand does while Mango is in front, and watches
/// `-` + `+` (Select + Start) while a game runs in the background (desktop Linux & Steam Deck
/// Gamescope) to close the active game gracefully.
pub fn watch(app: AppHandle) {
    use tauri::Manager;
    std::thread::spawn(move || {
        let mut devices: Vec<Device> = Vec::new();
        // The controller in hand, by the path of its device
        let mut hand: Option<PathBuf> = None;
        let mut told: Option<Pad> = None;
        let mut quit_hold = crate::system::QuitHold::default();
        let (mut scanned, mut repeated) = (None::<Instant>, Instant::now());
        loop {
            if scanned.is_none_or(|at| at.elapsed() >= RESCAN) {
                look_for(&mut devices, Path::new("/dev/input"));
                scanned = Some(Instant::now());
            }
            // Behind a game, the controller is watched more often, for minus and plus held together
            let poll_ms = if has_the_front() { 500 } else { 100 };
            wait(&devices, BELL.get_or_init(new_bell).as_ref(), Duration::from_millis(poll_ms));
            // Read once the wait is over: the bell that ended it may say Mango is back, and the page is
            // told at once what is held now (taken before the wait, it waited half a second more)
            let in_front = has_the_front();
            let mut touched = None;
            devices.retain_mut(|device| match device.read() {
                Some(changed) => {
                    if changed {
                        touched = Some(device.path.clone());
                    }
                    true
                }
                None => false,
            });

            let held = hand.as_ref().and_then(|path| devices.iter().find(|d| d.path == *path));
            let left_alone = held.is_none_or(|d| d.used.is_none_or(|at| at.elapsed() >= IDLE));
            if held.is_none() || touched.is_some() && left_alone {
                hand = touched.or_else(|| devices.first().map(|d| d.path.clone()));
            }
            if !in_front {
                // Bit 8 = Select/Minus, Bit 9 = Start/Plus
                const QUIT_MASK: u32 = (1 << 8) | (1 << 9);
                let both_held = devices
                    .iter()
                    .any(|d| (d.state.pad.buttons & QUIT_MASK) == QUIT_MASK);
                // Pick the most recently started running game, and apply 1500 ms to recomps
                // (whose short Select+Start can open an in-game menu) vs 600 ms to emulated games.
                let target = {
                    let state = app.state::<crate::launcher::AppState>();
                    let latest_id = {
                        let map = crate::guards::lock_recover(&state.running);
                        map.iter()
                            .max_by_key(|(_, proc)| proc.started_at)
                            .map(|(id, _)| id.clone())
                    };
                    latest_id.map(|gid| {
                        let is_emulated = crate::guards::lock_recover(&state.library)
                            .iter()
                            .find(|g| g.id == gid)
                            .is_some_and(crate::emulation::library::is_emulated);
                        (gid, is_emulated)
                    })
                };
                let hold = match &target {
                    Some((_, true)) => Duration::from_millis(600),
                    _ => Duration::from_millis(1500),
                };
                if quit_hold.tick(both_held, Instant::now(), hold) {
                    if let Some((gid, _)) = target {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = crate::launcher::stop_game_process(&app_handle, &gid).await;
                        });
                    }
                }
                continue;
            }
            let _ = quit_hold.tick(false, Instant::now(), Duration::from_millis(600));
            let now = hand.as_ref().and_then(|path| devices.iter().find(|d| d.path == *path)).map(|d| d.state.pad.clone());
            if now != told || now.is_some() && repeated.elapsed() >= REPEAT {
                let _ = app.emit("pad", &now);
                told = now;
                repeated = Instant::now();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(vendor: u16) -> State {
        State { vendor, sticks: [Range(-32767, 32767), Range(0, 255)], ..Default::default() }
    }

    #[test]
    fn buttons_go_by_their_place_whoever_made_the_controller() {
        // (the kernel's code, its place on a Switch one, on an Xbox one)
        for (code, nintendo, xbox) in [(0x130, 0, 0), (0x131, 1, 1), (0x133, 3, 2), (0x134, 2, 3), (0x13A, 8, 8), (0x13B, 9, 9)] {
            assert_eq!(standard_button(code, NINTENDO), Some(nintendo), "{code:x}");
            assert_eq!(standard_button(code, SONY), Some(nintendo), "{code:x}");
            assert_eq!(standard_button(code, 0x045E), Some(xbox), "{code:x}");
        }
        assert_eq!(standard_button(0x135, NINTENDO), None, "the capture button");
    }

    #[test]
    fn the_d_pad_is_four_buttons_however_it_is_made() {
        let mut state = pad(NINTENDO);
        assert!(state.take(EV_ABS, ABS_HAT0X, -1));
        assert_eq!(state.pad.buttons, 1 << 14);
        assert!(state.take(EV_ABS, ABS_HAT0X, 1) && state.take(EV_ABS, ABS_HAT0Y, 1));
        assert_eq!(state.pad.buttons, 1 << 15 | 1 << 13);
        assert!(state.take(EV_ABS, ABS_HAT0X, 0) && state.take(EV_ABS, ABS_HAT0Y, 0));
        assert!(state.take(EV_KEY, 0x220, 1));
        assert_eq!(state.pad.buttons, 1 << 12);
    }

    #[test]
    fn the_bell_ends_a_wait_once() {
        let bell = new_bell().unwrap();
        let waited = |limit: u64| {
            let from = Instant::now();
            wait(&[], Some(&bell), Duration::from_millis(limit));
            from.elapsed()
        };
        for _ in 0..2 {
            (&bell).write_all(&1u64.to_ne_bytes()).unwrap();
        }
        assert!(waited(5000) < Duration::from_secs(1));
        assert!(waited(60) >= Duration::from_millis(50));
    }

    #[test]
    fn without_its_window_mango_watches_minus_and_plus() {
        // Started by a game's shortcut: no window, so none ever came to the front or left it
        crate::backstage::begin();
        assert!(!has_the_front(), "taken for in front, Mango never watched Minus and Plus");
    }

    #[test]
    fn a_stick_at_rest_says_nothing() {
        let mut state = pad(0x045E);
        assert!(!state.take(EV_ABS, ABS_X, 300) && !state.take(EV_ABS, ABS_X, -420));
        assert!(state.take(EV_ABS, ABS_X, 32767));
        assert_eq!(state.pad.axes[0], 1.0);
        // Another range: its middle is at rest
        assert!(state.take(EV_ABS, ABS_Y, 0));
        assert_eq!(state.pad.axes[1], -1.0);
        assert!(state.take(EV_ABS, ABS_Y, 128));
        assert_eq!(state.pad.axes[1], 0.0);
        // A button already down, and what Mango does not use
        assert!(state.take(EV_KEY, BTN_SOUTH, 1) && !state.take(EV_KEY, BTN_SOUTH, 2));
        assert!(!state.take(EV_ABS, 2, 200) && !state.take(0, 0, 0));
    }
}
