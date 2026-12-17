//! The controllers plugged in now, as Windows lists them, for the emulators that want each one by its
//! name or its identifier: Dolphin for the GameCube, Cemu for the Wii U. Nothing is asked of the player,
//! nor sent to the controllers.

#![cfg_attr(not(windows), allow(dead_code))]

/// A controller plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Controller {
    /// An Xbox controller, or one that passes for one, by its XInput number.
    Xbox(u32),
    Hid(Hid),
}

/// Any other, by its vendor and product.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hid {
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    /// Its maker then its name, as it says them itself: "Nintendo Co., Ltd. Pro Controller".
    pub label: String,
}

/// A player's controller, as an emulator built with SDL 3 knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Xbox(u32),
    Sdl(&'static str),
}

const NINTENDO: u16 = 0x057E;
const SONY: u16 = 0x054C;

pub const PRO_CONTROLLER_ID: (u16, u16) = (NINTENDO, 0x2009);
pub const DUALSHOCK_4_ID: (u16, u16) = (SONY, 0x09CC);
pub const DUALSENSE_ID: (u16, u16) = (SONY, 0x0CE6);
pub const SWITCH_PRO: &str = "Nintendo Switch Pro Controller";
/// A left and a right Joy-Con are one controller.
pub const JOYCON_PAIR: &str = "Nintendo Switch Joy-Con (L/R)";
pub const DUALSHOCK_4: &str = "PS4 Controller";
pub const DUALSENSE: &str = "DualSense Wireless Controller";
/// The names SDL 3 gives the controllers it drives itself, whatever Windows calls them.
const SDL_NAMES: [(u16, u16, &str); 11] = [
    (NINTENDO, 0x2009, SWITCH_PRO),
    (NINTENDO, 0x2069, SWITCH_PRO),
    (NINTENDO, 0x2073, "Nintendo GameCube Controller"),
    (NINTENDO, 0x2019, "Nintendo N64 Controller"),
    (NINTENDO, 0x2017, "Nintendo SNES Controller"),
    (NINTENDO, 0x201E, "Nintendo SEGA Genesis Controller"),
    (SONY, 0x05C4, DUALSHOCK_4),
    (SONY, 0x09CC, DUALSHOCK_4),
    (SONY, 0x0BA0, DUALSHOCK_4),
    (SONY, 0x0CE6, DUALSENSE),
    (SONY, 0x0DF2, "DualSense Edge Wireless Controller"),
];
const JOYCON_LEFT: u16 = 0x2006;
const JOYCON_RIGHT: u16 = 0x2007;
/// Shows each of the two Joy-Con it holds as a device.
const CHARGING_GRIP: u16 = 0x200E;

fn sdl_name(hid: &Hid) -> Option<&'static str> {
    SDL_NAMES.iter().find(|(v, p, _)| (*v, *p) == (hid.vendor, hid.product)).map(|(.., name)| *name)
}

/// How many Joy-Con make pairs, then how many left and right ones are alone.
fn joycon(plugged: &[Controller]) -> (usize, usize, usize) {
    let count = |wanted: u16| {
        let same = |c: &&Controller| matches!(c, Controller::Hid(hid) if (hid.vendor, hid.product) == (NINTENDO, wanted));
        plugged.iter().filter(same).count()
    };
    let (left, right) = (count(JOYCON_LEFT), count(JOYCON_RIGHT));
    let pairs = left.min(right);
    (pairs + count(CHARGING_GRIP) / 2, left - pairs, right - pairs)
}

/// One controller per player, in this order: those Mango cannot name are left out.
pub fn named(plugged: &[Controller]) -> Vec<Named> {
    let (pairs, left, right) = joycon(plugged);
    let mut players: Vec<Named> = plugged
        .iter()
        .filter_map(|controller| match controller {
            Controller::Xbox(number) => Some(Named::Xbox(*number)),
            Controller::Hid(hid) => sdl_name(hid).map(Named::Sdl),
        })
        .collect();
    let more = [
        (JOYCON_PAIR, pairs),
        ("Nintendo Switch Joy-Con (L)", left),
        ("Nintendo Switch Joy-Con (R)", right),
    ];
    for (name, how_many) in more {
        players.extend(std::iter::repeat_n(Named::Sdl(name), how_many));
    }
    players
}

/// A player's controller, as an emulator built with SDL 2 knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identified {
    Xbox(u32),
    /// Its identifier, made of what the controller says of itself, and its rank among those that have
    /// the same one.
    Sdl { guid: String, rank: usize, name: &'static str },
}

/// CRC-16, as SDL reckons it.
fn crc16(text: &str) -> u16 {
    text.bytes().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u16::from(byte), |crc, _| if crc & 1 != 0 { (crc >> 1) ^ 0xA001 } else { crc >> 1 })
    })
}

/// The identifier SDL 2.30 gives a controller it drives itself, the same by USB and by Bluetooth but
/// for what the controller says of itself. It ends with the kind of a Nintendo one.
fn sdl2_guid(hid: &Hid, said: &str, kind: u8) -> String {
    let words = [3, crc16(said), hid.vendor, 0, hid.product, 0, hid.version];
    let bytes = words.iter().flat_map(|word: &u16| word.to_le_bytes()).chain([b'h', kind]);
    bytes.map(|byte| format!("{byte:02x}")).collect()
}

/// The layout SDL gives every XInput controller, the same under SDL 2 and SDL 3 (SDL_gamecontrollerdb): the
/// cross on a hat, the triggers on axes 2 and 5.
pub const XINPUT_MAPPING: &str = "a:b0,b:b1,back:b6,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b10,leftshoulder:b4,leftstick:b8,lefttrigger:a2,leftx:a0,lefty:a1,rightshoulder:b5,rightstick:b9,righttrigger:a5,rightx:a3,righty:a4,start:b7,x:b2,y:b3";

/// The identifier SDL gives an XInput controller from what Windows says of it: its vendor, product and
/// version, then `x` and its kind (SDL_xinputjoystick.c, SDL_CreateJoystickGUID), SDL 2 and SDL 3 alike.
/// The bytes of its name's CRC are left at zero, as Eden and Lichii read an identifier.
pub fn xinput_sdl_guid(vendor: u16, product: u16, version: u16, kind: u8) -> String {
    let words = [3, 0, vendor, 0, product, 0, version];
    let bytes = words.iter().flat_map(|word: &u16| word.to_le_bytes()).chain([b'x', kind]);
    bytes.map(|byte| format!("{byte:02x}")).collect()
}

/// The SDL identifier of the Xbox controller in XInput slot `number`, from what Windows says of it
/// (XInputGetCapabilitiesEx, which SDL asks too). None when Windows does not say.
#[cfg(windows)]
pub fn xbox_sdl_guid(number: u32) -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    #[repr(C)]
    #[derive(Default)]
    struct CapabilitiesEx {
        kind: u8,
        sub_type: u8,
        flags: u16,
        buttons: u16,
        triggers: [u8; 2],
        thumbs: [i16; 4],
        motors: [u16; 2],
        vendor: u16,
        product: u16,
        version: u16,
        more: [u16; 3],
    }
    type Ask = unsafe extern "system" fn(u32, u32, u32, *mut CapabilitiesEx) -> u32;
    let name: Vec<u16> = "xinput1_4.dll".encode_utf16().chain([0]).collect();
    // SAFETY: a zero-terminated name, the library looked for in System32 alone
    let library = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if library.is_null() {
        return None;
    }
    // It has no name, only its number: 108
    // SAFETY: an open library, and a number in place of a name, as Windows allows
    let found = unsafe { GetProcAddress(library, 108usize as *const u8) }?;
    // SAFETY: the function SDL calls, with the same arguments
    let ask: Ask = unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(found) };
    let mut said = CapabilitiesEx::default();
    // SAFETY: a structure of numbers, of the size Windows fills
    let answered = unsafe { ask(1, number, 0, &mut said) } == 0;
    (answered && said.vendor != 0).then(|| xinput_sdl_guid(said.vendor, said.product, said.version, said.sub_type))
}

/// No XInput outside Windows.
#[cfg(not(windows))]
pub fn xbox_sdl_guid(_number: u32) -> Option<String> {
    None
}

/// One controller per player for an emulator built with SDL 2, in this order.
pub fn identified(plugged: &[Controller]) -> Vec<Identified> {
    let (pairs, ..) = joycon(plugged);
    // Both Joy-Con as one, which SDL makes up
    let pair = Hid { vendor: NINTENDO, product: 0x2008, version: 0, label: JOYCON_PAIR.into() };
    let sdl = |hid: &Hid| {
        let name = sdl_name(hid)?;
        // What a Nintendo controller answers when SDL asks it what it is
        let kind = match (hid.vendor, hid.product) {
            PRO_CONTROLLER_ID => 0x03,
            (NINTENDO, 0x2017) => 0x0B,
            (NINTENDO, 0x2019) => 0x0C,
            (NINTENDO, 0x201E) => 0x0D,
            // Newer than that SDL: it does not know them
            (NINTENDO, _) => return None,
            _ => 0,
        };
        // Sony's are renamed, and known by the new name
        let said = if hid.vendor == SONY { name } else { &hid.label };
        Some((sdl2_guid(hid, said, kind), name))
    };
    let alone = plugged.iter().filter_map(|controller| match controller {
        Controller::Xbox(number) => Some(Err(*number)),
        Controller::Hid(hid) => sdl(hid).map(Ok),
    });
    let mut seen: Vec<String> = Vec::new();
    alone
        .chain(std::iter::repeat_n(Ok((sdl2_guid(&pair, JOYCON_PAIR, 0), JOYCON_PAIR)), pairs))
        .map(|known| match known {
            Err(number) => Identified::Xbox(number),
            Ok((guid, name)) => {
                let rank = seen.iter().filter(|other| **other == guid).count();
                seen.push(guid.clone());
                Identified::Sdl { guid, rank, name }
            }
        })
        .collect()
}

/// The controllers plugged in now.
#[cfg(windows)]
pub fn plugged() -> Vec<Controller> {
    use super::hid::{hid_paths, open_handle};
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_GetAttributes, HidD_GetManufacturerString, HidD_GetProductString, HIDD_ATTRIBUTES,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    let xbox = (0..4).filter(|&number| {
        // SAFETY: a structure of numbers, filled in by the call
        unsafe {
            let mut state: XINPUT_STATE = std::mem::zeroed();
            XInputGetState(number, &mut state) == ERROR_SUCCESS
        }
    });
    let hid = hid_paths().into_iter().filter_map(|path| {
        // Asking who it is needs no access: keyboards and mice refuse to be opened for reading
        let handle = open_handle(&path, 0, 0)?;
        // SAFETY: an open handle, closed right after, a structure of numbers, and texts whose size is said
        unsafe {
            let mut ids: HIDD_ATTRIBUTES = std::mem::zeroed();
            ids.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
            let known = HidD_GetAttributes(handle, &mut ids);
            let mut said = [[0u16; 127]; 2];
            // Asked of controllers alone: some devices take a second to answer
            if known && matches!(ids.VendorID, NINTENDO | SONY) {
                let size = std::mem::size_of_val(&said[0]) as u32;
                HidD_GetManufacturerString(handle, said[0].as_mut_ptr().cast(), size);
                HidD_GetProductString(handle, said[1].as_mut_ptr().cast(), size);
            }
            CloseHandle(handle);
            let [maker, name] = said.map(|text| String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or(&[])));
            let label = format!("{maker} {name}").trim().to_string();
            known.then_some(Controller::Hid(Hid { vendor: ids.VendorID, product: ids.ProductID, version: ids.VersionNumber, label }))
        }
    });
    xbox.map(Controller::Xbox).chain(hid).collect()
}

/// Parses Linux `/proc/bus/input/devices` entries having a joystick handler (`js<N>`) into
/// Mango's `Controller` list so Dolphin, Cemu, Eden, and Lichii receive controller bindings on Linux.
#[cfg_attr(windows, allow(dead_code))]
pub fn parse_proc_input_devices(text: &str) -> Vec<Controller> {
    let mut out = Vec::new();
    let mut xbox_slot = 0u32;
    for block in text.split("\n\n") {
        let mut vendor: Option<u16> = None;
        let mut product: Option<u16> = None;
        let mut version: u16 = 0;
        let mut label = String::new();
        let mut has_js = false;
        for line in block.lines() {
            if let Some(rest) = line.strip_prefix("I:") {
                for part in rest.split_whitespace() {
                    if let Some(hex) = part.strip_prefix("Vendor=") {
                        vendor = u16::from_str_radix(hex, 16).ok();
                    } else if let Some(hex) = part.strip_prefix("Product=") {
                        product = u16::from_str_radix(hex, 16).ok();
                    } else if let Some(hex) = part.strip_prefix("Version=") {
                        version = u16::from_str_radix(hex, 16).unwrap_or(0);
                    }
                }
            } else if let Some(rest) = line.strip_prefix("N: Name=") {
                label = rest.trim().trim_matches('"').to_string();
            } else if let Some(rest) = line.strip_prefix("H: Handlers=") {
                has_js = rest
                    .split_whitespace()
                    .any(|h| h.strip_prefix("js").is_some_and(|n| n.parse::<u32>().is_ok()));
            }
        }
        if !has_js {
            continue;
        }
        if let (Some(v), Some(p)) = (vendor, product) {
            if matches!(v, NINTENDO | SONY) {
                out.push(Controller::Hid(Hid { vendor: v, product: p, version, label }));
            } else {
                out.push(Controller::Xbox(xbox_slot));
                xbox_slot += 1;
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn plugged() -> Vec<Controller> {
    let text = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    parse_proc_input_devices(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hid(vendor: u16, product: u16) -> Controller {
        Controller::Hid(Hid { vendor, product, ..Hid::default() })
    }
    fn nintendo(product: u16) -> Controller {
        hid(NINTENDO, product)
    }

    #[test]
    fn each_controller_is_a_player_by_the_name_sdl_gives_it() {
        let (keyboard, dualsense) = (hid(0x046D, 0xC52B), hid(SONY, 0x0CE6));
        assert_eq!(
            named(&[Controller::Xbox(0), keyboard.clone(), nintendo(0x2009), dualsense, nintendo(0x2009)]),
            [Named::Xbox(0), Named::Sdl(SWITCH_PRO), Named::Sdl(DUALSENSE), Named::Sdl(SWITCH_PRO)]
        );
        assert!(named(&[keyboard.clone()]).is_empty() && identified(&[keyboard]).is_empty());
    }

    #[test]
    fn linux_proc_input_devices_are_parsed_into_controllers() {
        let sample = "\
I: Bus=0003 Vendor=057e Product=2009 Version=0210\n\
N: Name=\"Nintendo Co., Ltd. Pro Controller\"\n\
H: Handlers=event12 js0\n\
\n\
I: Bus=0003 Vendor=045e Product=02ea Version=0301\n\
N: Name=\"Microsoft X-Box One S pad\"\n\
H: Handlers=event13 js1\n\
\n\
I: Bus=0003 Vendor=046d Product=c52b Version=0111\n\
N: Name=\"Logitech Keyboard\"\n\
H: Handlers=sysrq kbd event2\n";
        let pads = parse_proc_input_devices(sample);
        assert_eq!(pads.len(), 2);
        assert_eq!(named(&pads), [Named::Sdl(SWITCH_PRO), Named::Xbox(0)]);
    }

    #[test]
    fn sdl_2_knows_a_controller_by_what_it_says_of_itself() {
        // As SDL 2.30.3 gave it for this very controller, plugged in by USB
        let pro = Controller::Hid(Hid {
            vendor: NINTENDO,
            product: PRO_CONTROLLER_ID.1,
            version: 0x0200,
            label: "Nintendo Co., Ltd. Pro Controller".into(),
        });
        let guid = "0300bb977e0500000920000000026803";
        let sdl = |guid: &str, rank: usize, name: &'static str| Identified::Sdl { guid: guid.into(), rank, name };
        assert_eq!(
            identified(&[pro.clone(), Controller::Xbox(1), pro]),
            [sdl(guid, 0, SWITCH_PRO), Identified::Xbox(1), sdl(guid, 1, SWITCH_PRO)]
        );
        // SDL's own name for a PlayStation controller, whatever it says: crc16("PS4 Controller")
        assert_eq!(crc16("123456789"), 0xBB3D);
        let Identified::Sdl { guid, .. } = &identified(&[hid(SONY, 0x09CC)])[0] else { panic!() };
        assert_eq!(*guid, format!("0300{:04x}4c050000cc09000000006800", crc16(DUALSHOCK_4).swap_bytes()));
        // Both Joy-Con are one, and one alone plays nothing on a Wii U
        let pair = identified(&[nintendo(JOYCON_LEFT), nintendo(JOYCON_RIGHT), nintendo(JOYCON_LEFT)]);
        assert!(matches!(&pair[..], [Identified::Sdl { name: JOYCON_PAIR, guid, .. }] if guid.ends_with("7e0500000820000000006800")));
    }

    #[test]
    fn two_joycon_are_one_controller() {
        let (left, right, grip) = (nintendo(JOYCON_LEFT), nintendo(JOYCON_RIGHT), nintendo(CHARGING_GRIP));
        assert_eq!(named(&[left.clone(), right.clone()]), [Named::Sdl(JOYCON_PAIR)]);
        assert_eq!(named(&[right.clone(), left.clone(), left]), [Named::Sdl(JOYCON_PAIR), Named::Sdl("Nintendo Switch Joy-Con (L)")]);
        assert_eq!(named(&[grip.clone(), grip]), [Named::Sdl(JOYCON_PAIR)]);
        assert_eq!(named(&[right]), [Named::Sdl("Nintendo Switch Joy-Con (R)")]);
    }

    /// What is plugged in now, and how Dolphin and Cemu will know it.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_the_controllers_plugged_in_are_named() {
        let plugged = plugged();
        println!("{plugged:x?}\n{:?}\n{:?}", named(&plugged), identified(&plugged));
    }

    /// The Xbox controllers plugged in now, as SDL names them. With a simulated Xbox 360 controller
    /// (ViGEmBus), SDL 2.30, 2.32 and ares's SDL 3 all say 0300fa675e0400008e02000014017801.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_the_xbox_controllers_plugged_in_as_sdl_names_them() {
        for number in 0..4 {
            println!("XInput {number}: {:?}", xbox_sdl_guid(number));
        }
    }
}
