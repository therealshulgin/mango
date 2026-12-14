//! Cemu, the Wii U engine (MPL-2.0): its settings and its controllers, written by Mango before each game
//! in a folder of its own, and its command line. The player's own Cemu, if there is one, keeps its
//! settings and its saves elsewhere.
//!
//! The buttons go by their place, which on a Wii U are those of a Switch: A on the right, B at the
//! bottom. Cemu 2.6 has no button to leave a game: Mango watches for it (`watch`).

#![cfg_attr(not(windows), allow(dead_code))]

use super::controllers::{self, Controller, Identified};
use super::{Display, Screen};
use std::path::{Path, PathBuf};

/// Where Cemu keeps everything once this folder is beside its exe: settings, caches and the console's
/// own storage.
pub fn data_dir(engine_dir: &Path) -> PathBuf {
    engine_dir.join("portable")
}

/// One game's saves, in the console's storage: `title` is a game's ID, "0005000010143600".
pub fn saves_dir(engine_dir: &Path, title: &str) -> PathBuf {
    let (kind, game) = title.split_at_checked(8).unwrap_or((title, ""));
    data_dir(engine_dir).join("mlc01").join("usr").join("save").join(kind).join(game.to_lowercase())
}

/// The GamePad, then four controllers.
const PLAYERS: usize = 5;

/// Cemu's numbers for what a controller has beyond its buttons: the sticks and triggers one way, then
/// the other.
const LEFT_X: [u8; 2] = [44, 38];
const LEFT_Y: [u8; 2] = [45, 39];
const RIGHT_X: [u8; 2] = [46, 40];
const RIGHT_Y: [u8; 2] = [47, 41];
const TRIGGERS: [u8; 2] = [42, 43];

/// What each input of the console is on a controller, as Cemu numbers them: with SDL by their places, by
/// XInput, and on a keyboard. In the order of the GamePad's inputs, from 1.
const INPUTS: [(u8, u8, u8); 24] = [
    (1, 13, b'X'),                          // A, on the right
    (0, 12, b'Z'),                          // B, at the bottom
    (3, 15, b'S'),                          // X, at the top
    (2, 14, b'A'),                          // Y, on the left
    (9, 8, b'Q'),                           // L
    (10, 9, b'W'),                          // R
    (TRIGGERS[0], TRIGGERS[0], b'1'),       // ZL
    (TRIGGERS[1], TRIGGERS[1], b'2'),       // ZR
    (6, 4, 0x0D),                           // Plus: Enter
    (4, 5, 0x08),                           // Minus: Backspace
    (11, 0, b'T'),                          // the cross
    (12, 1, b'G'),
    (13, 2, b'F'),
    (14, 3, b'H'),
    (7, 6, b'E'),                           // the sticks, pressed
    (8, 7, b'R'),
    // XInput counts upwards, SDL downwards
    (LEFT_Y[0], LEFT_Y[1], 0x26),           // the left stick: the arrows
    (LEFT_Y[1], LEFT_Y[0], 0x28),
    (LEFT_X[0], LEFT_X[0], 0x25),
    (LEFT_X[1], LEFT_X[1], 0x27),
    (RIGHT_Y[0], RIGHT_Y[1], b'I'),         // the right one
    (RIGHT_Y[1], RIGHT_Y[0], b'K'),
    (RIGHT_X[0], RIGHT_X[0], b'J'),
    (RIGHT_X[1], RIGHT_X[1], b'L'),
];
/// The GamePad's input that shows its screen on the TV, then the game again, and the SDL button that
/// gives it: Capture on a Switch controller, the microphone on a DualSense.
const GAMEPAD_SCREEN: (usize, u8) = (26, 15);

/// The number of the `n`th input on a Wii U Pro Controller, which has Home between Minus and the cross.
fn on_pro_controller(n: usize) -> usize {
    if n > 10 { n + 1 } else { n }
}

enum Device<'a> {
    Pad(&'a Identified),
    Keyboard,
}

fn device_xml(device: &Device, gamepad: bool) -> String {
    let (api, uuid, name) = match device {
        Device::Pad(Identified::Xbox(number)) => ("XInput", number.to_string(), format!("Controller {}", number + 1)),
        Device::Pad(Identified::Sdl { guid, rank, name }) => ("SDLController", format!("{rank}_{guid}"), name.to_string()),
        Device::Keyboard => ("Keyboard", "keyboard".to_string(), "Keyboard".to_string()),
    };
    let mut inputs: Vec<(usize, u8)> = INPUTS
        .iter()
        .enumerate()
        .map(|(i, &(sdl, xinput, key))| {
            let button = match device {
                // SDL 2 tells the buttons of a Nintendo controller by their letters: those of the Wii U, at
                // the same places
                Device::Pad(Identified::Sdl { name, .. }) if i < 4 && name.starts_with("Nintendo") => sdl ^ 1,
                Device::Pad(Identified::Sdl { .. }) => sdl,
                Device::Pad(Identified::Xbox(_)) => xinput,
                Device::Keyboard => key,
            };
            (if gamepad { i + 1 } else { on_pro_controller(i + 1) }, button)
        })
        .collect();
    if gamepad && matches!(device, Device::Pad(Identified::Sdl { .. })) {
        inputs.push(GAMEPAD_SCREEN);
    }
    let entries: String = inputs
        .iter()
        .map(|(input, button)| format!("<entry><mapping>{input}</mapping><button>{button}</button></entry>\n"))
        .collect();
    // A worn stick rests a little aside
    let stick = "<deadzone>0.15</deadzone><range>1</range>";
    format!(
        "<controller>\n<api>{api}</api>\n<uuid>{uuid}</uuid>\n<display_name>{name}</display_name>\n\
         <rumble>0.5</rumble>\n<motion>true</motion>\n<axis>{stick}</axis>\n<rotation>{stick}</rotation>\n\
         <trigger>{stick}</trigger>\n<mappings>\n{entries}</mappings>\n</controller>\n"
    )
}

/// What the first player gets when no controller is plugged in: those that may be turned on later.
fn usual() -> Vec<Identified> {
    use controllers::{Hid, DUALSENSE_ID, DUALSHOCK_4_ID, PRO_CONTROLLER_ID};
    let said = |(vendor, product): (u16, u16), version: u16, label: &str| {
        Controller::Hid(Hid { vendor, product, version, label: label.into() })
    };
    controllers::identified(&[
        said(PRO_CONTROLLER_ID, 0x0200, "Nintendo Co., Ltd. Pro Controller"),
        said(DUALSENSE_ID, 0x0100, ""),
        said(DUALSHOCK_4_ID, 0x0100, ""),
        Controller::Xbox(0),
    ])
}

/// Cemu's controller files, one per player: the first one holds the GamePad, on the keyboard too, the
/// others a Pro Controller each. A player without a controller has no file.
pub fn profiles(plugged: &[Controller]) -> Vec<(String, Option<String>)> {
    let pads = controllers::identified(plugged);
    let usual = usual();
    (0..PLAYERS)
        .map(|player| {
            let gamepad = player == 0;
            let mut devices: Vec<Device> = pads.get(player).map(Device::Pad).into_iter().collect();
            if gamepad {
                if devices.is_empty() {
                    devices.extend(usual.iter().map(Device::Pad));
                }
                devices.push(Device::Keyboard);
            }
            let kind = if gamepad { "Wii U GamePad" } else { "Wii U Pro Controller" };
            let toggle = if gamepad { "<toggle_display>1</toggle_display>\n" } else { "" };
            let devices: String = devices.iter().map(|device| device_xml(device, gamepad)).collect();
            let text = (!devices.is_empty()).then(|| {
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<emulated_controller>\n<type>{kind}</type>\n{toggle}{devices}</emulated_controller>\n")
            });
            (format!("controller{player}.xml"), text)
        })
        .collect()
}

/// The Wii U's number for a language, which its games follow, from the player's: "fr", "en-GB"...
pub fn console_language(language: &str) -> u8 {
    match language.split('-').next().unwrap_or_default() {
        "ja" => 0,
        "fr" => 2,
        "de" => 3,
        "it" => 4,
        "es" => 5,
        "zh" => 6,
        "ko" => 7,
        "nl" => 8,
        "pt" => 9,
        "ru" => 10,
        _ => 1,
    }
}

/// Cemu's `settings.xml`: no question asked, nothing written over the picture, nothing sent.
pub fn settings(display: &Display, screen: &Screen, language: &str) -> String {
    // In full screen, its window opens where the game will be, as large: Cemu shows it half a second
    let (width, height) = match display.fullscreen {
        true => (screen.width, screen.height),
        false => (screen.height * 7 / 10 * 16 / 9, screen.height * 7 / 10),
    };
    let beside = |whole: u32, part: u32| (whole.saturating_sub(part) / 2) as i32;
    let (x, y) = (screen.x + beside(screen.width, width), screen.y + beside(screen.height, height));
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n");
    let mut set = |key: &str, value: &dyn std::fmt::Display| text.push_str(&format!("<{key}>{value}</{key}>\n"));
    for off in ["use_discord_presence", "fullscreen_menubar", "check_update", "receive_untested_updates", "play_boot_sound", "open_pad"] {
        set(off, &false);
    }
    // Its questions, as answered: the Vulkan warning, and graphic packs to download
    for on in ["vk_warning", "gp_download", "disable_screensaver"] {
        set(on, &true);
    }
    set("fullscreen", &display.fullscreen);
    set("console_language", &console_language(language));
    set("window_position", &format!("<x>{x}</x><y>{y}</y>"));
    set("window_size", &format!("<x>{width}</x><y>{height}</y>"));
    // Vulkan, its shaders made beside the game, not while it waits; the picture keeps its shape
    set(
        "Graphic",
        &format!(
            "\n<api>1</api><VSync>{}</VSync><GX2DrawdoneSync>true</GX2DrawdoneSync><FullscreenScaling>0</FullscreenScaling>\n\
             <AsyncCompile>true</AsyncCompile><vkAccurateBarriers>true</vkAccurateBarriers>\n\
             <Overlay><Position>0</Position></Overlay>\n\
             <Notification><Position>0</Position><ControllerProfiles>false</ControllerProfiles>\
             <ControllerBattery>false</ControllerBattery><ShaderCompiling>false</ShaderCompiling>\
             <FriendService>false</FriendService></Notification>\n",
            u8::from(display.vsync)
        ),
    );
    // Without a device, no sound: "default" follows Windows
    set(
        "Audio",
        &"\n<api>0</api><delay>2</delay><TVChannels>1</TVChannels><TVVolume>100</TVVolume><TVDevice>default</TVDevice>\n",
    );
    text.push_str("</content>\n");
    text
}

/// The command line of one game: a `.wua`, or the program of an extracted one. It comes last, which a
/// desktop shortcut is known by.
pub fn launch_args(game: &str, fullscreen: bool) -> Vec<String> {
    let full = fullscreen.then(|| "-f".to_string());
    full.into_iter().chain(["-g".to_string(), game.to_string()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use controllers::{Hid, PRO_CONTROLLER_ID};

    const DISPLAY: Display = Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: None };

    fn pro_controller() -> Controller {
        let (vendor, product) = PRO_CONTROLLER_ID;
        Controller::Hid(Hid { vendor, product, version: 0x0200, label: "Nintendo Co., Ltd. Pro Controller".into() })
    }

    fn button(profile: &str, input: usize) -> Option<&str> {
        profile.split(&format!("<mapping>{input}</mapping><button>")).nth(1)?.split('<').next()
    }

    #[test]
    fn the_first_player_holds_the_gamepad() {
        let files = profiles(&[pro_controller(), Controller::Xbox(0)]);
        assert_eq!(files.len(), PLAYERS);
        let first = files[0].1.as_ref().unwrap();
        assert!(first.contains("<type>Wii U GamePad</type>"));
        assert!(first.contains("<uuid>0_0300bb977e0500000920000000026803</uuid>"), "{first}");
        // By their letters, which are at the same places: A on the right, B at the bottom
        assert_eq!([1, 2, 3, 4].map(|input| button(first, input)), [Some("0"), Some("1"), Some("2"), Some("3")]);
        // A PlayStation controller tells its buttons by their places: the right one, then the bottom one
        let sony = Controller::Hid(Hid { vendor: controllers::DUALSENSE_ID.0, product: controllers::DUALSENSE_ID.1, ..Hid::default() });
        let other = profiles(&[sony])[0].1.clone().unwrap();
        assert_eq!([1, 2, 3, 4].map(|input| button(&other, input)), [Some("1"), Some("0"), Some("3"), Some("2")]);
        assert_eq!((button(first, 11), button(first, 26)), (Some("11"), Some("15")));
        assert!(first.contains("<api>Keyboard</api>"));
        let second = files[1].1.as_ref().unwrap();
        assert!(second.contains("<type>Wii U Pro Controller</type>") && second.contains("<api>XInput</api>"));
        assert!(!second.contains("<api>Keyboard</api>") && button(second, 11).is_none());
        // Its cross comes after Home, and XInput counts a stick upwards
        assert_eq!((button(second, 12), button(second, 18), button(second, 19)), (Some("0"), Some("39"), Some("45")));
        // The others have none: the files of a game played with more controllers go
        assert!(files[2..].iter().all(|(_, text)| text.is_none()));
        assert_eq!(files[4].0, "controller4.xml");
    }

    #[test]
    fn a_controller_turned_on_later_plays_too() {
        let files = profiles(&[]);
        let first = files[0].1.as_ref().unwrap();
        assert_eq!(first.matches("<api>SDLController</api>").count(), 3);
        assert!(first.contains("<api>XInput</api>\n<uuid>0</uuid>") && first.contains("<api>Keyboard</api>"));
        assert!(files[1].1.is_none());
    }

    #[test]
    fn cemu_asks_nothing_and_follows_the_player() {
        let screen = Screen { x: 3840, width: 3840, height: 2160, scale: 2.5, ..Screen::default() };
        let text = settings(&DISPLAY, &screen, "fr");
        for said in [
            "<check_update>false</check_update>", "<vk_warning>true</vk_warning>", "<gp_download>true</gp_download>",
            "<console_language>2</console_language>", "<VSync>1</VSync>", "<TVDevice>default</TVDevice>",
            "<window_position><x>3840</x><y>0</y></window_position>", "<window_size><x>3840</x><y>2160</y></window_size>",
        ] {
            assert!(text.contains(said), "{said}");
        }
        let windowed = Display { fullscreen: false, vsync: false, ..DISPLAY };
        let text = settings(&windowed, &Screen::default(), "en-GB");
        assert!(text.contains("<fullscreen>false</fullscreen>") && text.contains("<VSync>0</VSync>"));
        assert!(text.contains("<window_size><x>1344</x><y>756</y></window_size>"), "{text}");
        assert!(text.contains("<console_language>1</console_language>"));
    }

    #[test]
    fn a_game_has_its_saves_and_its_command() {
        let saves = saves_dir(Path::new("cemu"), "000500001019E600");
        assert!(saves.ends_with(Path::new("portable/mlc01/usr/save/00050000/1019e600")), "{}", saves.display());
        assert_eq!(launch_args("WWHD.wua", true), ["-f", "-g", "WWHD.wua"]);
        assert_eq!(launch_args("WWHD.wua", false), ["-g", "WWHD.wua"]);
    }
}
