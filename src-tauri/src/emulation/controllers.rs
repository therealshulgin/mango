//! The controllers plugged in now, as Windows lists them, for the emulators that want each one by its
//! name: Dolphin for the GameCube. Nothing is asked of the player, nor sent to the controllers.

#![cfg_attr(not(windows), allow(dead_code))]

/// A controller plugged in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Controller {
    /// An Xbox controller, or one that passes for one, by its XInput number.
    Xbox(u32),
    /// Any other, by its vendor and product.
    Hid { vendor: u16, product: u16 },
}

/// A player's controller, as an emulator built with SDL 3 knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Xbox(u32),
    Sdl(&'static str),
}

const NINTENDO: u16 = 0x057E;
const SONY: u16 = 0x054C;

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

/// One controller per player, in this order: those Mango cannot name are left out.
pub fn named(plugged: &[Controller]) -> Vec<Named> {
    let count = |wanted: u16| {
        let same = |c: &&Controller| **c == Controller::Hid { vendor: NINTENDO, product: wanted };
        plugged.iter().filter(same).count()
    };
    let (left, right) = (count(JOYCON_LEFT), count(JOYCON_RIGHT));
    let pairs = left.min(right);
    let mut players: Vec<Named> = plugged
        .iter()
        .filter_map(|controller| match *controller {
            Controller::Xbox(number) => Some(Named::Xbox(number)),
            Controller::Hid { vendor, product } => {
                SDL_NAMES.iter().find(|(v, p, _)| (*v, *p) == (vendor, product)).map(|(.., name)| Named::Sdl(name))
            }
        })
        .collect();
    let more = [
        (JOYCON_PAIR, pairs + count(CHARGING_GRIP) / 2),
        ("Nintendo Switch Joy-Con (L)", left - pairs),
        ("Nintendo Switch Joy-Con (R)", right - pairs),
    ];
    for (name, how_many) in more {
        players.extend(std::iter::repeat_n(Named::Sdl(name), how_many));
    }
    players
}

/// The controllers plugged in now.
#[cfg(windows)]
pub fn plugged() -> Vec<Controller> {
    use super::hid::{hid_paths, open_handle};
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{HidD_GetAttributes, HIDD_ATTRIBUTES};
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
        // SAFETY: an open handle, closed right after, and a structure of numbers
        unsafe {
            let mut ids: HIDD_ATTRIBUTES = std::mem::zeroed();
            ids.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
            let known = HidD_GetAttributes(handle, &mut ids);
            CloseHandle(handle);
            known.then_some(Controller::Hid { vendor: ids.VendorID, product: ids.ProductID })
        }
    });
    xbox.map(Controller::Xbox).chain(hid).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYBOARD: Controller = Controller::Hid { vendor: 0x046D, product: 0xC52B };
    fn nintendo(product: u16) -> Controller {
        Controller::Hid { vendor: NINTENDO, product }
    }

    #[test]
    fn each_controller_is_a_player_by_the_name_sdl_gives_it() {
        let dualsense = Controller::Hid { vendor: SONY, product: 0x0CE6 };
        assert_eq!(
            named(&[Controller::Xbox(0), KEYBOARD, nintendo(0x2009), dualsense, nintendo(0x2009)]),
            [Named::Xbox(0), Named::Sdl(SWITCH_PRO), Named::Sdl(DUALSENSE), Named::Sdl(SWITCH_PRO)]
        );
        assert!(named(&[KEYBOARD]).is_empty());
    }

    #[test]
    fn two_joycon_are_one_controller() {
        let (left, right, grip) = (nintendo(JOYCON_LEFT), nintendo(JOYCON_RIGHT), nintendo(CHARGING_GRIP));
        assert_eq!(named(&[left, right]), [Named::Sdl(JOYCON_PAIR)]);
        assert_eq!(named(&[right, left, left]), [Named::Sdl(JOYCON_PAIR), Named::Sdl("Nintendo Switch Joy-Con (L)")]);
        assert_eq!(named(&[grip, grip]), [Named::Sdl(JOYCON_PAIR)]);
        assert_eq!(named(&[right]), [Named::Sdl("Nintendo Switch Joy-Con (R)")]);
    }

    /// What is plugged in now, and how Dolphin will name it.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_the_controllers_plugged_in_are_named() {
        let plugged = plugged();
        println!("{plugged:x?}\n{:?}", named(&plugged));
    }
}
