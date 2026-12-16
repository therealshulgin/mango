//! Cemu, the Wii U engine (MPL-2.0): its settings and its controllers, written by Mango before each game
//! in a folder of its own, and its command line. The player's own Cemu, if there is one, keeps its
//! settings and its saves elsewhere.
//!
//! The buttons go by their place, which on a Wii U are those of a Switch: A on the right, B at the
//! bottom. Cemu 2.6 has no button to leave a game: Mango watches for it (`watch`).

#![cfg_attr(not(windows), allow(dead_code))]

use super::controllers::{self, Controller, Identified};
use super::{Display, Screen};
use crate::models::{CemuSettings, GlobalGraphicsConfig};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Merges optional sparse per-game JSON overrides onto global `CemuSettings`.
pub fn effective_settings(base: &CemuSettings, overrides: Option<&Value>) -> CemuSettings {
    let Some(obj) = overrides.and_then(Value::as_object) else {
        return base.clone();
    };
    if obj.is_empty() {
        return base.clone();
    }
    let Ok(mut merged) = serde_json::to_value(base) else {
        return base.clone();
    };
    if let Some(target) = merged.as_object_mut() {
        for (k, v) in obj {
            target.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(merged).unwrap_or_else(|_| base.clone())
}

pub fn is_fullscreen(cfg: &CemuSettings, display: &Display) -> bool {
    match cfg.fullscreen.as_str() {
        "on" => true,
        "off" => false,
        _ => display.fullscreen,
    }
}

/// Where Cemu keeps everything once this folder is beside its exe on Windows: settings, caches
/// and the console's own storage. On Linux, system/Flatpak Cemu uses XDG or Flatpak sandbox dirs.
pub fn data_dir(engine_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        engine_dir.join("portable")
    }
    #[cfg(not(windows))]
    {
        let is_flatpak = matches!(
            super::linux_engines::detect_linux_engine("Wii U", None, None),
            Some(super::linux_engines::LinuxEngineCommand::Flatpak { .. })
        );
        linux_dirs(engine_dir, is_flatpak).1
    }
}

/// Resolves `(config_dir, data_dir)` for Cemu on Linux (native XDG vs Flathub Flatpak) or portable
/// folder on Windows.
pub fn config_and_data_dirs(engine_dir: &Path, is_flatpak: bool) -> (PathBuf, PathBuf) {
    #[cfg(windows)]
    {
        let _ = is_flatpak;
        let portable = engine_dir.join("portable");
        (portable.clone(), portable)
    }
    #[cfg(not(windows))]
    {
        linux_dirs(engine_dir, is_flatpak)
    }
}

#[cfg(not(windows))]
fn linux_dirs(engine_dir: &Path, is_flatpak: bool) -> (PathBuf, PathBuf) {
    if is_flatpak {
        if let Some(home) = dirs::home_dir() {
            let base = home.join(".var").join("app").join("info.cemu.Cemu");
            return (
                base.join("config").join("Cemu"),
                base.join("data").join("Cemu"),
            );
        }
    }
    let cfg = dirs::config_dir()
        .map(|d| d.join("Cemu"))
        .unwrap_or_else(|| engine_dir.join("portable"));
    let data = dirs::data_local_dir()
        .map(|d| d.join("Cemu"))
        .unwrap_or_else(|| engine_dir.join("portable"));
    (cfg, data)
}

/// One game's saves, in the console's storage: `title` is a game's ID, "0005000010143600".
pub fn saves_dir(engine_dir: &Path, title: &str) -> PathBuf {
    saves_dir_in(&data_dir(engine_dir), title)
}

pub fn saves_dir_in(data_root: &Path, title: &str) -> PathBuf {
    let (kind, game) = title.split_at_checked(8).unwrap_or((title, ""));
    data_root
        .join("mlc01")
        .join("usr")
        .join("save")
        .join(kind)
        .join(game.to_lowercase())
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

fn filter_index(choice: &str) -> u8 {
    match choice {
        "bicubic" => 1,
        "hermite" => 2,
        "nearest" => 3,
        _ => 0,
    }
}

/// Cemu's `settings.xml`: no question asked, full video/audio/system tuning driven by Mango.
pub fn settings_with_options(
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &CemuSettings,
    global: &GlobalGraphicsConfig,
) -> String {
    let fullscreen = is_fullscreen(cfg, display);
    // In full screen, its window opens where the game will be, as large: Cemu shows it half a second
    let (width, height) = match fullscreen {
        true => (screen.width, screen.height),
        false => (screen.height * 7 / 10 * 16 / 9, screen.height * 7 / 10),
    };
    let beside = |whole: u32, part: u32| (whole.saturating_sub(part) / 2) as i32;
    let (x, y) = (screen.x + beside(screen.width, width), screen.y + beside(screen.height, height));

    let lang = if cfg.console_language == "global" {
        language
    } else {
        &cfg.console_language
    };
    let gfx_api = if cfg.graphics_api == "opengl" { 0 } else { 1 };
    let vsync = match cfg.vsync.as_str() {
        "off" => 0,
        "double" => 1,
        "triple" => 2,
        "match" => 3,
        _ => match global.vsync.as_str() {
            "off" => 0,
            "fast" => 2,
            "on" => 1,
            _ => u8::from(display.vsync),
        },
    };
    let upscale = filter_index(&cfg.upscale_filter);
    let downscale = filter_index(&cfg.downscale_filter);
    let scaling = u8::from(cfg.fullscreen_scaling == "stretch");
    let overlay_pos = match cfg.fps_overlay.as_str() {
        "off" => 0,
        "top_left" => 1,
        "top_right" => 2,
        "bottom_left" => 3,
        "bottom_right" => 4,
        _ => if matches!(global.perf_overlay.as_str(), "fps" | "full") { 1 } else { 0 },
    };
    let overlay_fps = overlay_pos > 0;
    let audio_api = match cfg.audio_api.as_str() {
        "xaudio2" => 1,
        "cubeb" => 3,
        _ => 0, // DirectSound
    };
    let tv_channels = match cfg.audio_channels.as_str() {
        "mono" => 0,
        "stereo" => 1,
        "surround" => 2,
        _ => match global.audio_channels.as_str() {
            "5.1" => 2,
            _ => 1,
        },
    };
    let tv_volume = cfg.volume.min(100);

    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n");
    let mut set = |key: &str, value: &dyn std::fmt::Display| text.push_str(&format!("<{key}>{value}</{key}>\n"));
    for off in ["use_discord_presence", "fullscreen_menubar", "check_update", "receive_untested_updates", "play_boot_sound", "open_pad"] {
        set(off, &false);
    }
    // Its questions, as answered: the Vulkan warning, and graphic packs to download
    for on in ["vk_warning", "gp_download", "disable_screensaver"] {
        set(on, &true);
    }
    set("fullscreen", &fullscreen);
    set("console_language", &console_language(lang));
    set("window_position", &format!("<x>{x}</x><y>{y}</y>"));
    set("window_size", &format!("<x>{width}</x><y>{height}</y>"));
    set(
        "Graphic",
        &format!(
            "\n<api>{gfx_api}</api><VSync>{vsync}</VSync><GX2DrawdoneSync>{}</GX2DrawdoneSync>\
             <UpscaleFilter>{upscale}</UpscaleFilter><DownscaleFilter>{downscale}</DownscaleFilter>\
             <FullscreenScaling>{scaling}</FullscreenScaling>\n\
             <AsyncCompile>{}</AsyncCompile><vkAccurateBarriers>{}</vkAccurateBarriers>\n\
             <Overlay><Position>{overlay_pos}</Position><FPS>{overlay_fps}</FPS></Overlay>\n\
             <Notification><Position>0</Position><ControllerProfiles>false</ControllerProfiles>\
             <ControllerBattery>false</ControllerBattery><ShaderCompiling>false</ShaderCompiling>\
             <FriendService>false</FriendService></Notification>\n",
            cfg.gx2_drawdone_sync, cfg.async_compile, cfg.accurate_barriers,
        ),
    );
    // Without a device, no sound: "default" follows Windows
    set(
        "Audio",
        &format!(
            "\n<api>{audio_api}</api><delay>2</delay><TVChannels>{tv_channels}</TVChannels>\
             <TVVolume>{tv_volume}</TVVolume><TVDevice>default</TVDevice>\n"
        ),
    );
    text.push_str("</content>\n");
    text
}

#[cfg(test)]
pub fn settings(display: &Display, screen: &Screen, language: &str) -> String {
    settings_with_options(
        display,
        screen,
        language,
        &CemuSettings::default(),
        &GlobalGraphicsConfig::default(),
    )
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
        let saves = saves_dir_in(&Path::new("cemu").join("portable"), "000500001019E600");
        assert!(saves.ends_with(Path::new("portable/mlc01/usr/save/00050000/1019e600")), "{}", saves.display());
        assert_eq!(launch_args("WWHD.wua", true), ["-f", "-g", "WWHD.wua"]);
        assert_eq!(launch_args("WWHD.wua", false), ["-g", "WWHD.wua"]);
    }

    #[test]
    fn cemu_full_settings_are_written_to_xml() {
        let cfg = CemuSettings {
            fullscreen: "off".into(),
            graphics_api: "opengl".into(),
            vsync: "triple".into(),
            upscale_filter: "bicubic".into(),
            downscale_filter: "hermite".into(),
            fullscreen_scaling: "stretch".into(),
            async_compile: false,
            accurate_barriers: false,
            gx2_drawdone_sync: false,
            fps_overlay: "top_right".into(),
            audio_api: "cubeb".into(),
            audio_channels: "surround".into(),
            volume: 65,
            console_language: "ja".into(),
        };
        let xml = settings_with_options(&DISPLAY, &Screen::default(), "fr", &cfg, &GlobalGraphicsConfig::default());
        for expected in [
            "<fullscreen>false</fullscreen>",
            "<console_language>0</console_language>",
            "<api>0</api>",
            "<VSync>2</VSync>",
            "<UpscaleFilter>1</UpscaleFilter>",
            "<DownscaleFilter>2</DownscaleFilter>",
            "<FullscreenScaling>1</FullscreenScaling>",
            "<AsyncCompile>false</AsyncCompile>",
            "<vkAccurateBarriers>false</vkAccurateBarriers>",
            "<GX2DrawdoneSync>false</GX2DrawdoneSync>",
            "<Position>2</Position><FPS>true</FPS>",
            "<api>3</api>",
            "<TVChannels>2</TVChannels>",
            "<TVVolume>65</TVVolume>",
        ] {
            assert!(xml.contains(expected), "missing {expected} in {xml}");
        }
    }
}
