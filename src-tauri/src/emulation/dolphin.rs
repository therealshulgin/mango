//! Dolphin, the GameCube engine (GPL-2.0-or-later): its settings, written by Mango before each game in
//! a folder of its own, and its command line. The player's own Dolphin, if there is one, keeps its
//! settings and its saves elsewhere.
//!
//! The buttons go by their place, as the GameCube's sit around its big A: A at the bottom, B on the
//! left, X on the right, Y at the top.

#![cfg_attr(not(windows), allow(dead_code))]

use super::controllers::{self, Controller, Named};
use super::{Display, Screen};
use crate::models::{DolphinSettings, GlobalGraphicsConfig};
use std::path::{Path, PathBuf};

/// Dolphin's folder for Mango: settings, caches and logs, next to its exe.
pub fn user_dir(engine_dir: &Path) -> PathBuf {
    engine_dir.join("user")
}

/// One GameCube game's own saves folder, a memory card of which each save is a file.
pub fn saves_dir(engine_dir: &Path, game_id: &str) -> PathBuf {
    engine_dir
        .join("saves")
        .join(crate::backups::sanitize_game_id(game_id))
}

/// The Wii's own storage: the folder the player gave it in Dolphin, when they gave it one.
fn nand_dir(engine_dir: &Path) -> PathBuf {
    let user = user_dir(engine_dir);
    let settings = crate::ini_editor::read_ini_map(&user.join("Config").join("Dolphin.ini")).unwrap_or_default();
    let named = settings.get("general/nandrootpath").map(PathBuf::from).filter(|dir| dir.is_dir());
    named.unwrap_or_else(|| user.join("Wii"))
}

/// One Wii game's NAND save folder in Dolphin: `user/Wii/title/00010000/<hex4>/data`, where `<hex4>`
/// is the lowercase hex of the first 4 ASCII bytes of the disc's 6-char game code (`RMGE01` -> `524d4745`).
/// A disc that comes with a channel of its own keeps its saves under `00010004` (Mario Kart Wii's
/// `rksys.dat`): that folder, when it is the only one there. Before, its backups found no save.
pub fn wii_saves_dir(engine_dir: &Path, game_code: &str) -> PathBuf {
    let prefix = game_code.as_bytes().get(..4).unwrap_or(b"0000");
    let hex: String = prefix.iter().map(|b| format!("{b:02x}")).collect();
    let titles = nand_dir(engine_dir).join("title");
    let disc = titles.join("00010000").join(&hex).join("data");
    let channel = titles.join("00010004").join(&hex).join("data");
    if !disc.is_dir() && channel.is_dir() {
        channel
    } else {
        disc
    }
}

/// The GameCube has four controller ports.
const PLAYERS: usize = 4;
/// The keyboard, as Dolphin names it: DirectInput and XInput are Windows' alone, Linux has X's.
#[cfg(windows)]
const KEYBOARD: &str = "DInput/0/Keyboard Mouse";
#[cfg(not(windows))]
const KEYBOARD: &str = "XInput2/0/Virtual core pointer";

/// A key, from its name on Windows, as Dolphin names it here: on Linux, X's name for it, but for the
/// letters ("Return", "Up", "space").
fn key_name(windows: &str) -> &str {
    if cfg!(windows) {
        return windows;
    }
    match windows {
        "RETURN" => "Return",
        "ESCAPE" => "Escape",
        "UP" => "Up",
        "DOWN" => "Down",
        "LEFT" => "Left",
        "RIGHT" => "Right",
        "SPACE" => "space",
        "BACK" => "BackSpace",
        "LSHIFT" => "Shift_L",
        other => other,
    }
}

/// The GameCube controller's inputs as Dolphin names them, what gives each one on a controller, and
/// its key on a keyboard for the first player.
const INPUTS: [(&str, &str, &str); 20] = [
    ("Buttons/A", "Button A", "X"),
    ("Buttons/B", "Button X", "Z"),
    ("Buttons/X", "Button B", "C"),
    ("Buttons/Y", "Button Y", "S"),
    ("Buttons/Z", "Shoulder R", "D"),
    ("Buttons/Start", "Start", "RETURN"),
    ("Main Stick/Up", "Left Y+", "UP"),
    ("Main Stick/Down", "Left Y-", "DOWN"),
    ("Main Stick/Left", "Left X-", "LEFT"),
    ("Main Stick/Right", "Left X+", "RIGHT"),
    ("C-Stick/Up", "Right Y+", "I"),
    ("C-Stick/Down", "Right Y-", "K"),
    ("C-Stick/Left", "Right X-", "J"),
    ("C-Stick/Right", "Right X+", "L"),
    ("Triggers/L", "Trigger L", "Q"),
    ("Triggers/R", "Trigger R", "W"),
    ("D-Pad/Up", "Pad N", "T"),
    ("D-Pad/Down", "Pad S", "G"),
    ("D-Pad/Left", "Pad W", "F"),
    ("D-Pad/Right", "Pad E", "H"),
];

/// The controllers as Dolphin names its devices, one list per player: "SDL/0/Nintendo Switch Pro
/// Controller". With none plugged in, the first player gets every usual one, to be turned on later.
fn players(plugged: &[Controller]) -> Vec<Vec<String>> {
    let device = |controller: &Named, rank: usize| match controller {
        Named::Xbox(number) => format!("XInput/{number}/Gamepad"),
        Named::Sdl(name) => format!("SDL/{rank}/{name}"),
    };
    // On Linux, a controller that passes for an Xbox one has no name Mango knows: XInput is Windows' alone
    let named: Vec<Named> =
        controllers::named(plugged).into_iter().filter(|c| cfg!(windows) || !matches!(c, Named::Xbox(_))).collect();
    if named.is_empty() {
        use controllers::{DUALSENSE, DUALSHOCK_4, JOYCON_PAIR, SWITCH_PRO};
        let usual = [SWITCH_PRO, JOYCON_PAIR, DUALSENSE, DUALSHOCK_4].map(Named::Sdl);
        let xbox = cfg!(windows).then_some(Named::Xbox(0));
        return vec![usual.iter().chain(&xbox).map(|c| device(c, 0)).collect()];
    }
    // Two controllers alike are told apart by their rank
    let rank = |i: usize| named[..i].iter().filter(|other| **other == named[i]).count();
    (0..named.len().min(PLAYERS)).map(|i| vec![device(&named[i], rank(i))]).collect()
}

/// One input on any of these devices.
fn any(devices: &[String], input: &str) -> String {
    devices.iter().map(|device| format!("`{device}:{input}`")).collect::<Vec<_>>().join(" | ")
}

/// Dolphin's controllers: one port per controller plugged in, the first one also on the keyboard.
fn pads(players: &[Vec<String>]) -> String {
    let mut text = String::new();
    for (i, devices) in players.iter().enumerate() {
        text.push_str(&format!("[GCPad{}]\nDevice = {}\n", i + 1, devices[0]));
        // Connected even when it is turned on once the game runs, or under another name
        text.push_str("Options/Always Connected = True\n");
        for (input, button, key) in INPUTS {
            let mut ways = any(devices, button);
            if i == 0 {
                ways.push_str(&format!(" | `{KEYBOARD}:{}`", key_name(key)));
            }
            text.push_str(&format!("{input} = {ways}\n"));
        }
        text.push_str(&format!("Triggers/L-Analog = {}\n", any(devices, "Trigger L")));
        // A Switch controller's triggers are all or nothing, and some games ask for R held halfway
        // (Sunshine waters on the run): L, which the GameCube has no use for, is that
        let (full, halfway) = (any(devices, "Trigger R"), any(devices, "Shoulder L"));
        text.push_str(&format!("Triggers/R-Analog = {full} | (({halfway}) * 0.6)\n"));
        text.push_str(&format!("Rumble/Motor = {} | {}\n", any(devices, "Motor L"), any(devices, "Motor R")));
        // A worn stick rests a little aside
        text.push_str("Main Stick/Dead Zone = 10.\nC-Stick/Dead Zone = 10.\n");
        text.push_str("Main Stick/Calibration = 100.00\nC-Stick/Calibration = 100.00\n");
    }
    text
}

/// Wii Remote / Nunchuk / Classic Controller bindings for Dolphin (`WiimoteNew.ini`).
/// Supports three profiles selectable in Mango's Dolphin settings (`nunchuk`, `classic`, `sideways`).
fn wiimotes(players: &[Vec<String>], cfg: &DolphinSettings) -> String {
    let profile = cfg.wiimote_profile.as_str();
    let mut text = String::new();
    for (i, devices) in players.iter().enumerate() {
        let port = i + 1;
        let bind = |btn: &str, key: Option<&str>| {
            let mut ways = any(devices, btn);
            if i == 0 {
                if let Some(k) = key {
                    ways.push_str(&format!(" | `{KEYBOARD}:{}`", key_name(k)));
                }
            }
            ways
        };
        // On its side, the Wiimote's 2 is under the thumb and its A is another button: bound to the same one, each
        // jump was an A too. With a Classic Controller, the keyboard's keys are that one's (EMU-06)
        let [a, b, one, two] = match profile {
            "sideways" => [("Button Y", Some("C")), ("Trigger R", Some("V")), ("Button X", Some("Z")), ("Button A", Some("X"))],
            "classic" => [("Button A", None), ("Trigger R", None), ("Button X", None), ("Button B", None)],
            _ => [("Button A", Some("X")), ("Trigger R", Some("Z")), ("Button X", Some("1")), ("Button B", Some("2"))],
        };
        let alone = |key: &'static str| (profile != "classic").then_some(key);
        // The D-pad is what moves the player then, so the stick does too
        let cross = |pad: &str, key: &str, stick: &str| match profile {
            "sideways" => format!("{} | {}", bind(pad, Some(key)), any(devices, stick)),
            _ => bind(pad, Some(key)),
        };
        text.push_str(&format!("[Wiimote{port}]\nDevice = {}\nSource = 1\n", devices[0]));
        text.push_str("Options/Always Connected = True\n");
        for (name, (button, key)) in [("A", a), ("B", b), ("1", one), ("2", two)] {
            text.push_str(&format!("Buttons/{name} = {}\n", bind(button, key)));
        }
        text.push_str(&format!("Buttons/- = {}\n", bind("Back", alone("Q"))));
        text.push_str(&format!("Buttons/+ = {}\n", bind("Start", alone("RETURN"))));
        text.push_str(&format!("Buttons/Home = {}\n", bind("Guide", Some("H"))));
        text.push_str(&format!("D-Pad/Up = {}\n", cross("Pad N", "UP", "Left Y+")));
        text.push_str(&format!("D-Pad/Down = {}\n", cross("Pad S", "DOWN", "Left Y-")));
        text.push_str(&format!("D-Pad/Left = {}\n", cross("Pad W", "LEFT", "Left X-")));
        text.push_str(&format!("D-Pad/Right = {}\n", cross("Pad E", "RIGHT", "Left X+")));
        text.push_str(&format!("IR/Up = {}\n", bind("Right Y+", alone("I"))));
        text.push_str(&format!("IR/Down = {}\n", bind("Right Y-", alone("K"))));
        text.push_str(&format!("IR/Left = {}\n", bind("Right X-", alone("J"))));
        text.push_str(&format!("IR/Right = {}\n", bind("Right X+", alone("L"))));
        text.push_str("IR/Auto-Hide = True\n");
        let shake = bind("Shoulder R", Some("SPACE"));
        text.push_str(&format!("Shake/X = {shake}\nShake/Y = {shake}\nShake/Z = {shake}\n"));
        text.push_str(&format!(
            "Rumble/Motor = {} | {}\n",
            any(devices, "Motor L"),
            any(devices, "Motor R")
        ));

        match profile {
            "classic" => {
                text.push_str("Extension = Classic\n");
                text.push_str(&format!("Classic/Buttons/A = {}\n", bind("Button B", Some("X"))));
                text.push_str(&format!("Classic/Buttons/B = {}\n", bind("Button A", Some("Z"))));
                text.push_str(&format!("Classic/Buttons/X = {}\n", bind("Button Y", Some("C"))));
                text.push_str(&format!("Classic/Buttons/Y = {}\n", bind("Button X", Some("V"))));
                text.push_str(&format!("Classic/Buttons/ZL = {}\n", bind("Shoulder L", Some("Q"))));
                text.push_str(&format!("Classic/Buttons/ZR = {}\n", bind("Shoulder R", Some("E"))));
                text.push_str(&format!("Classic/Buttons/- = {}\n", bind("Back", Some("BACK"))));
                text.push_str(&format!("Classic/Buttons/+ = {}\n", bind("Start", Some("RETURN"))));
                text.push_str(&format!("Classic/Buttons/Home = {}\n", bind("Guide", Some("H"))));
                text.push_str(&format!("Classic/Triggers/L = {}\n", bind("Trigger L", Some("F"))));
                text.push_str(&format!("Classic/Triggers/R = {}\n", bind("Trigger R", Some("G"))));
                text.push_str(&format!("Classic/D-Pad/Up = {}\n", bind("Pad N", Some("UP"))));
                text.push_str(&format!("Classic/D-Pad/Down = {}\n", bind("Pad S", Some("DOWN"))));
                text.push_str(&format!("Classic/D-Pad/Left = {}\n", bind("Pad W", Some("LEFT"))));
                text.push_str(&format!("Classic/D-Pad/Right = {}\n", bind("Pad E", Some("RIGHT"))));
                text.push_str(&format!("Classic/Left Stick/Up = {}\n", bind("Left Y+", Some("W"))));
                text.push_str(&format!("Classic/Left Stick/Down = {}\n", bind("Left Y-", Some("S"))));
                text.push_str(&format!("Classic/Left Stick/Left = {}\n", bind("Left X-", Some("A"))));
                text.push_str(&format!("Classic/Left Stick/Right = {}\n", bind("Left X+", Some("D"))));
                text.push_str(&format!("Classic/Right Stick/Up = {}\n", bind("Right Y+", Some("I"))));
                text.push_str(&format!("Classic/Right Stick/Down = {}\n", bind("Right Y-", Some("K"))));
                text.push_str(&format!("Classic/Right Stick/Left = {}\n", bind("Right X-", Some("J"))));
                text.push_str(&format!("Classic/Right Stick/Right = {}\n", bind("Right X+", Some("L"))));
                text.push_str("Classic/Left Stick/Dead Zone = 10.\nClassic/Right Stick/Dead Zone = 10.\n");
            }
            "sideways" => text.push_str("Extension = None\nOptions/Sideways Wii Remote = True\n"),
            _ => {
                text.push_str("Extension = Nunchuk\n");
                text.push_str(&format!("Nunchuk/Buttons/C = {}\n", bind("Shoulder L", Some("C"))));
                text.push_str(&format!("Nunchuk/Buttons/Z = {}\n", bind("Trigger L", Some("LSHIFT"))));
                text.push_str(&format!("Nunchuk/Stick/Up = {}\n", bind("Left Y+", Some("W"))));
                text.push_str(&format!("Nunchuk/Stick/Down = {}\n", bind("Left Y-", Some("S"))));
                text.push_str(&format!("Nunchuk/Stick/Left = {}\n", bind("Left X-", Some("A"))));
                text.push_str(&format!("Nunchuk/Stick/Right = {}\n", bind("Left X+", Some("D"))));
                text.push_str("Nunchuk/Stick/Dead Zone = 10.\n");
            }
        }
    }
    for port in (players.len() + 1)..=PLAYERS {
        text.push_str(&format!("[Wiimote{port}]\nSource = 0\n"));
    }
    text
}

/// What quits the game: Escape, Home, or Minus and Plus held. Mango watches these two and closes the
/// game first; this is for a game started by its shortcut. No other key does anything.
fn hotkeys(players: &[Vec<String>]) -> String {
    let devices: Vec<String> = players.concat();
    let both: Vec<String> =
        devices.iter().map(|d| format!("hold(`{d}:Back` & `{d}:Start`, 0.6)")).collect();
    format!(
        "[Hotkeys]\nDevice = {KEYBOARD}\nGeneral/Stop = `{KEYBOARD}:{}` | {} | {}\n",
        key_name("ESCAPE"),
        any(&devices, "Guide"),
        both.join(" | ")
    )
}

/// The console's language, which European games follow, from the player's: "fr", "en-GB"...
fn console_language(language: &str) -> u8 {
    match language.split('-').next().unwrap_or_default() {
        "de" => 1,
        "fr" => 2,
        "es" => 3,
        "it" => 4,
        "nl" => 5,
        _ => 0,
    }
}

/// Dolphin's own settings: no question asked, nothing written over the picture, nothing sent.
fn main_settings(
    players: usize,
    display: &Display,
    language: &str,
    cfg: &DolphinSettings,
) -> String {
    let yes = |on: bool| if on { "True" } else { "False" };
    let fullscreen = match cfg.fullscreen.as_str() {
        "on" => true,
        "off" => false,
        _ => display.fullscreen,
    };
    let backend = match cfg.backend.as_str() {
        "d3d12" if cfg!(windows) => "D3D12",
        "d3d11" if cfg!(windows) => "D3D",
        "opengl" => "OGL",
        _ => "Vulkan",
    };
    let lang = if cfg.console_language == "global" {
        language
    } else {
        &cfg.console_language
    };
    let overclock = f64::from(cfg.overclock_percent.clamp(50, 400)) / 100.0;
    let volume = cfg.volume.min(100);

    let mut text = String::from("[Analytics]\nPermissionAsked = True\nEnabled = False\n");
    text.push_str("[General]\nUseDiscordPresence = False\n");
    text.push_str("[Interface]\nConfirmStop = False\nOnScreenDisplayMessages = False\n");
    text.push_str("SkipNKitWarning = True\nUsePanicHandlers = False\n");
    // Nothing to point at on a TV; in a window, the pointer hides once it rests
    text.push_str(&format!("CursorVisibility = {}\n", if fullscreen { 0 } else { 2 }));
    // Full screen from its window's own geometry: told here, it opens in a small one for two seconds
    text.push_str("[Display]\nFullscreen = False\n");
    text.push_str(&format!(
        "[Core]\nGFXBackend = {backend}\nCPUThread = {}\nFastDiscSpeed = {}\nEnableCheats = {}\n\
         OverclockEnable = {}\nOverclock = {overclock:.6}\nSelectedLanguage = {}\nAutoDiscChange = True\n",
        yes(cfg.dual_core),
        yes(cfg.fast_disc_speed),
        yes(cfg.enable_cheats),
        yes(cfg.overclock_enable),
        console_language(lang),
    ));
    for port in 0..PLAYERS {
        // 6 is a GameCube controller, 0 an empty port
        text.push_str(&format!("SIDevice{port} = {}\n", if port < players { 6 } else { 0 }));
    }
    text.push_str(&format!(
        "[DSP]\nVolume = {volume}\nAudioStretch = {}\n",
        yes(cfg.audio_stretch),
    ));
    text
}

/// How the picture is drawn: at the screen's size unless the player chose one, its shaders made
/// beside the game, not while it waits.
fn graphics(display: &Display, cfg: &DolphinSettings, global: &GlobalGraphicsConfig) -> String {
    let yes = |on: bool| if on { "True" } else { "False" };
    // The GameCube draws 528 lines; 0 follows the window
    let scale = match cfg.internal_resolution.as_str() {
        "auto" => 0,
        "1x" => 1,
        "2x" => 2,
        "3x" => 3,
        "4x" => 4,
        "5x" => 5,
        "6x" => 6,
        _ => display.height.map_or(0, |lines| lines.div_ceil(528)),
    };
    let vsync = match cfg.vsync.as_str() {
        "on" => true,
        "off" => false,
        _ => display.vsync,
    };
    let widescreen = display.widescreen;
    let aspect = match cfg.aspect_ratio.as_str() {
        "auto" => 0,
        "16:9" => 1,
        "4:3" => 2,
        "stretch" => 3,
        _ => u8::from(widescreen),
    };
    let msaa = match cfg.msaa.as_str() {
        "2x" => "0x00000002",
        "4x" => "0x00000004",
        "8x" => "0x00000008",
        _ => "0x00000001",
    };
    let shader_mode = match cfg.shader_compilation_mode.as_str() {
        "sync" => 0,
        "uber" => 1,
        "skip" => 3,
        _ => 2,
    };
    let show_fps = match cfg.show_fps.as_str() {
        "on" => true,
        "off" => false,
        _ => matches!(global.perf_overlay.as_str(), "fps" | "full"),
    };
    let aniso = match cfg.max_anisotropy.as_str() {
        "1x" => 0,
        "2x" => 1,
        "4x" => 2,
        "8x" => 3,
        "16x" => 4,
        _ => match global.aniso.as_str() {
            "4" => 2,
            "8" => 3,
            "16" => 4,
            _ => 0,
        },
    };
    format!(
        "[Hardware]\nVSync = {}\n[Settings]\nBorderlessFullscreen = True\nInternalResolution = {scale}\n\
         MSAA = {msaa}\nSSAA = {}\nShaderCompilationMode = {shader_mode}\nWaitForShadersBeforeStarting = {}\n\
         wideScreenHack = {}\nAspectRatio = {aspect}\nShowFPS = {}\nHiresTextures = {}\n\
         [Enhancements]\nMaxAnisotropy = {aniso}\nForceTrueColor = {}\n",
        yes(vsync),
        yes(cfg.ssaa),
        yes(cfg.wait_for_shaders),
        yes(widescreen),
        yes(show_fps),
        yes(cfg.hires_textures),
        yes(cfg.force_true_color),
    )
}

/// Where the game's window opens, as Qt saves it (`QWidget::saveGeometry`, version 3): full screen at
/// once on Mango's screen, or a window in the middle of it.
fn window_geometry(display: &Display, screen: &Screen) -> String {
    let lines = (f64::from(screen.height) / screen.scale * 0.7) as i32;
    let width = if display.widescreen { lines * 16 / 9 } else { lines * 4 / 3 };
    // A screen's corner is where Windows puts it, its size is counted before it is enlarged
    let beside = |whole: u32, part: i32| ((f64::from(whole) / screen.scale) as i32 - part) / 2;
    let (left, top) = (screen.x + beside(screen.width, width), screen.y + beside(screen.height, lines));
    let place: Vec<u8> = [left, top, left + width - 1, top + lines - 1].iter().flat_map(|n| n.to_be_bytes()).collect();

    let mut data = vec![0x01, 0xD9, 0xD0, 0xCB, 0, 3, 0, 0];
    data.extend([place.as_slice(), &place].concat()); // with its frame, then as a window
    data.extend(screen.rank.to_be_bytes());
    data.extend([0, u8::from(display.fullscreen)]); // maximized, full screen
    data.extend([0; 4]); // the width of its screen then: any
    data.extend(&place);
    let written: String = data.iter().map(|byte| format!("\\x{byte:x}")).collect();
    format!("[renderwidget]\ngeometry=@ByteArray({written})\n")
}

/// Dolphin's settings files for one game, by their name in its `Config` folder.
pub fn settings_with_options(
    plugged: &[Controller],
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &DolphinSettings,
    global: &GlobalGraphicsConfig,
) -> [(&'static str, String); 6] {
    let players = players(plugged);
    let effective_display = Display {
        fullscreen: match cfg.fullscreen.as_str() {
            "on" => true,
            "off" => false,
            _ => display.fullscreen,
        },
        widescreen: match cfg.widescreen_hack.as_str() {
            "on" => true,
            "off" => false,
            // A wide picture pressed into the 4:3 the player asked for here (EMU-05)
            _ => display.widescreen && cfg.aspect_ratio != "4:3",
        },
        ..*display
    };
    [
        ("Qt.ini", window_geometry(&effective_display, screen)),
        ("Dolphin.ini", main_settings(players.len(), &effective_display, language, cfg)),
        ("GFX.ini", graphics(&effective_display, cfg, global)),
        ("GCPadNew.ini", pads(&players)),
        ("WiimoteNew.ini", wiimotes(&players, cfg)),
        ("Hotkeys.ini", hotkeys(&players)),
    ]
}

/// Writes these files in Dolphin's `Config` folder. Mango's settings go over those that are there, and what it has
/// no setting for stays as Dolphin or the player left it (EMU-10). The controllers' files are Mango's alone: a
/// button of a controller that is gone would answer still.
pub fn write_settings(config: &Path, files: [(&'static str, String); 6]) -> Result<(), String> {
    for (name, text) in files {
        let path = config.join(name);
        match name {
            "Dolphin.ini" | "GFX.ini" => crate::ini_editor::change_ini(&path, &settings_in(&text), " = ")?,
            "Qt.ini" => crate::ini_editor::change_ini(&path, &settings_in(&text), "=")?,
            _ => crate::config::write_atomic(&path, text.as_bytes())?,
        }
    }
    Ok(())
}

/// The settings of a file Mango made, by section and name.
fn settings_in(text: &str) -> std::collections::BTreeMap<String, Option<String>> {
    let mut section = "";
    let mut all = std::collections::BTreeMap::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            section = name;
        } else if let Some((name, value)) = line.split_once('=') {
            all.insert(format!("{section}/{}", name.trim()), Some(value.trim().to_string()));
        }
    }
    all
}

#[cfg(test)]
pub fn settings(
    plugged: &[Controller],
    display: &Display,
    screen: &Screen,
    language: &str,
) -> [(&'static str, String); 6] {
    settings_with_options(
        plugged,
        display,
        screen,
        language,
        &DolphinSettings::default(),
        &GlobalGraphicsConfig::default(),
    )
}

/// The command line of one game: straight on its disc, without Dolphin's main window. A game in two
/// discs is given both, and changes them by itself.
pub fn launch_args(discs: &[String], user: &Path, saves: &Path) -> Vec<String> {
    let mut args = vec!["-b".to_string(), "-u".to_string(), user.to_string_lossy().into_owned()];
    // Dolphin cuts a value at its second "=": from its own folder, where it starts, the rest is enough
    let saves = saves.to_string_lossy().into_owned();
    let short = match saves.contains('=') {
        true => saves.rsplit(['\\', '/']).next().map(|id| format!("saves{}{id}", std::path::MAIN_SEPARATOR)),
        false => None,
    };
    args.push("-C".to_string());
    args.push(format!("Dolphin.Core.GCIFolderAPathOverride={}", short.unwrap_or(saves)));
    for disc in discs {
        args.push("-e".to_string());
        args.push(disc.clone());
    }
    args
}

/// What the Wii is set to, for a game that starts: the player's language, and a wide TV unless they want its games in
/// 4:3. The console keeps it in its own memory, and nothing of it is read in `Dolphin.ini`: every game was in English.
pub fn wii_console(language: &str, cfg: &DolphinSettings) -> Vec<String> {
    let language = if cfg.console_language == "global" { language } else { &cfg.console_language };
    let number = match language.split('-').next().unwrap_or_default() {
        "ja" => 0,
        "de" => 2,
        "fr" => 3,
        "es" => 4,
        "it" => 5,
        "nl" => 6,
        "ko" => 9,
        _ => 1,
    };
    let wide = u8::from(cfg.aspect_ratio != "4:3");
    [format!("SYSCONF.IPL.LNG={number}"), format!("SYSCONF.IPL.AR={wide}")].into_iter().flat_map(|setting| ["-C".to_string(), setting]).collect()
}

/// The command line of one Wii game: straight on its disc, without Dolphin's main window or GC slot override, its
/// console set as `wii_console` says.
pub fn wii_launch_args(discs: &[String], user: &Path, console: Vec<String>) -> Vec<String> {
    let mut args = vec!["-b".to_string(), "-u".to_string(), user.to_string_lossy().into_owned()];
    args.extend(console);
    for disc in discs {
        args.push("-e".to_string());
        args.push(disc.clone());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pro_controller() -> Controller {
        Controller::Hid(controllers::Hid { vendor: 0x057E, product: 0x2009, ..Default::default() })
    }
    const DISPLAY: Display = Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: None };

    fn file(plugged: &[Controller], name: &str) -> String {
        settings(plugged, &DISPLAY, &Screen::default(), "fr").into_iter().find(|(file, _)| *file == name).unwrap().1
    }

    fn line<'a>(text: &'a str, section: &str, key: &str) -> &'a str {
        let start = text.find(&format!("[{section}]\n")).unwrap();
        text[start..].lines().find_map(|l| l.strip_prefix(&format!("{key} = "))).unwrap()
    }

    #[test]
    fn the_buttons_go_by_their_place() {
        let text = file(&[pro_controller()], "GCPadNew.ini");
        let pro = "SDL/0/Nintendo Switch Pro Controller";
        assert_eq!(line(&text, "GCPad1", "Device"), pro);
        // Dolphin names them as an Xbox controller does: A at the bottom, X on the left
        assert_eq!(line(&text, "GCPad1", "Buttons/A"), format!("`{pro}:Button A` | `{KEYBOARD}:X`"));
        assert_eq!(line(&text, "GCPad1", "Buttons/B"), format!("`{pro}:Button X` | `{KEYBOARD}:Z`"));
        assert_eq!(
            line(&text, "GCPad1", "Triggers/R-Analog"),
            format!("`{pro}:Trigger R` | ((`{pro}:Shoulder L`) * 0.6)")
        );
        assert!(!text.contains("[GCPad2]"));
        let main = file(&[pro_controller()], "Dolphin.ini");
        assert_eq!((line(&main, "Core", "SIDevice0"), line(&main, "Core", "SIDevice1")), ("6", "0"));
        assert_eq!(line(&main, "Core", "SelectedLanguage"), "2");
    }

    #[test]
    fn each_controller_has_its_port() {
        let plugged = [Controller::Xbox(1), pro_controller(), pro_controller()];
        let text = file(&plugged, "GCPadNew.ini");
        // XInput is Windows' alone: on Linux, the Xbox controller has no port
        let xbox = cfg!(windows).then_some("XInput/1/Gamepad");
        let ports: Vec<&str> =
            xbox.into_iter().chain(["SDL/0/Nintendo Switch Pro Controller", "SDL/1/Nintendo Switch Pro Controller"]).collect();
        for (i, device) in ports.iter().enumerate() {
            assert_eq!(line(&text, &format!("GCPad{}", i + 1), "Device"), *device);
        }
        // Only the first player has the keyboard
        let last = ports.len();
        assert_eq!(line(&text, &format!("GCPad{last}"), "Buttons/Start"), "`SDL/1/Nintendo Switch Pro Controller:Start`");
        assert_eq!(line(&file(&plugged, "Dolphin.ini"), "Core", &format!("SIDevice{}", last - 1)), "6");
        // Four ports, whatever is plugged in
        assert!(!file(&vec![pro_controller(); 6], "GCPadNew.ini").contains("[GCPad5]"));
    }

    #[test]
    fn a_controller_turned_on_later_plays_too() {
        let text = file(&[], "GCPadNew.ini");
        let start = line(&text, "GCPad1", "Buttons/Start");
        let xbox = cfg!(windows).then_some("XInput/0/Gamepad");
        for device in ["SDL/0/Nintendo Switch Pro Controller", "SDL/0/DualSense Wireless Controller"].into_iter().chain(xbox) {
            assert!(start.contains(&format!("`{device}:Start`")), "{start}");
        }
        assert!(start.ends_with(&format!("`{KEYBOARD}:{}`", key_name("RETURN"))));
        assert_eq!(line(&file(&[], "Dolphin.ini"), "Core", "SIDevice1"), "0");
    }

    /// Dolphin's devices on Linux: X's keyboard, SDL's and evdev's controllers, never DirectInput's nor
    /// XInput's, which are Windows' alone.
    #[cfg(not(windows))]
    #[test]
    fn on_linux_the_keyboard_is_x_s_and_no_device_is_windows_alone() {
        // An Xbox controller on a Linux PC, as the kernel lists it
        let xbox_like = crate::emulation::controllers::parse_proc_input_devices(
            "I: Bus=0003 Vendor=045e Product=0b12 Version=0517\nN: Name=\"Microsoft Xbox Series S|X Controller\"\nH: Handlers=event20 js0\n",
        );
        let pads = file(&xbox_like, "GCPadNew.ini");
        let start = line(&pads, "GCPad1", "Buttons/Start");
        assert!(start.ends_with("`XInput2/0/Virtual core pointer:Return`"), "{start}");
        assert!(line(&pads, "GCPad1", "Main Stick/Up").ends_with("`XInput2/0/Virtual core pointer:Up`"));
        for name in ["GCPadNew.ini", "WiimoteNew.ini", "Hotkeys.ini"] {
            let text = file(&xbox_like, name);
            assert!(!text.contains("XInput/") && !text.contains("DInput/"), "{name}: {text}");
        }
        let hotkeys = file(&xbox_like, "Hotkeys.ini");
        assert!(line(&hotkeys, "Hotkeys", "General/Stop").starts_with("`XInput2/0/Virtual core pointer:Escape`"));
        assert!(file(&xbox_like, "WiimoteNew.ini").contains("`XInput2/0/Virtual core pointer:Shift_L`"));
    }

    #[test]
    fn the_player_s_graphics_settings_reach_dolphin() {
        let def_cfg = DolphinSettings::default();
        let def_global = GlobalGraphicsConfig::default();
        assert_eq!(line(&graphics(&DISPLAY, &def_cfg, &def_global), "Settings", "InternalResolution"), "0");
        let chosen = Display { fullscreen: false, widescreen: true, vsync: false, upscale: 4, height: Some(1080) };
        let text = graphics(&chosen, &def_cfg, &def_global);
        assert_eq!(line(&text, "Settings", "InternalResolution"), "3");
        assert_eq!((line(&text, "Settings", "wideScreenHack"), line(&text, "Settings", "AspectRatio")), ("True", "1"));
        assert_eq!(line(&text, "Hardware", "VSync"), "False");

        let custom = DolphinSettings {
            fullscreen: "off".into(),
            backend: "d3d12".into(),
            internal_resolution: "4x".into(),
            msaa: "4x".into(),
            ssaa: true,
            max_anisotropy: "16x".into(),
            vsync: "off".into(),
            aspect_ratio: "16:9".into(),
            widescreen_hack: "on".into(),
            shader_compilation_mode: "uber".into(),
            wait_for_shaders: true,
            show_fps: "on".into(),
            hires_textures: true,
            force_true_color: false,
            dual_core: false,
            fast_disc_speed: true,
            enable_cheats: true,
            overclock_enable: true,
            overclock_percent: 150,
            audio_stretch: true,
            volume: 80,
            console_language: "de".into(),
            wiimote_profile: "classic".into(),
            dlss5: false,
        };
        let files = settings_with_options(&[], &DISPLAY, &Screen::default(), "fr", &custom, &def_global);
        let main = &files[1].1;
        let gfx = &files[2].1;
        assert_eq!(
            line(main, "Core", "GFXBackend"),
            if cfg!(windows) { "D3D12" } else { "Vulkan" }
        );
        assert_eq!(line(main, "Core", "CPUThread"), "False");
        assert_eq!(line(main, "Core", "FastDiscSpeed"), "True");
        assert_eq!(line(main, "Core", "EnableCheats"), "True");
        assert_eq!(line(main, "Core", "OverclockEnable"), "True");
        assert_eq!(line(main, "Core", "Overclock"), "1.500000");
        assert_eq!(line(main, "Core", "SelectedLanguage"), "1");
        assert_eq!(line(main, "DSP", "Volume"), "80");
        assert_eq!(line(main, "DSP", "AudioStretch"), "True");
        assert_eq!(line(gfx, "Settings", "InternalResolution"), "4");
        assert_eq!(line(gfx, "Settings", "MSAA"), "0x00000004");
        assert_eq!(line(gfx, "Settings", "SSAA"), "True");
        assert_eq!(line(gfx, "Settings", "ShaderCompilationMode"), "1");
        assert_eq!(line(gfx, "Settings", "WaitForShadersBeforeStarting"), "True");
        assert_eq!(line(gfx, "Settings", "ShowFPS"), "True");
        assert_eq!(line(gfx, "Settings", "HiresTextures"), "True");
        assert_eq!(line(gfx, "Enhancements", "MaxAnisotropy"), "4");
        assert_eq!(line(gfx, "Enhancements", "ForceTrueColor"), "False");
    }

    #[test]
    fn the_game_opens_full_screen_on_mango_s_screen() {
        // The numbers Qt reads back, after the mark and the version
        let read = |text: &str| -> Vec<u8> {
            let (_, bytes) = text.split_once("@ByteArray(").unwrap();
            let bytes = bytes.trim_end().trim_end_matches(')');
            bytes.split("\\x").skip(1).map(|hex| u8::from_str_radix(hex, 16).unwrap()).collect()
        };
        let number = |data: &[u8], at: usize| i32::from_be_bytes(data[at..at + 4].try_into().unwrap());
        // A second screen, on the left of the first, enlarged to 150 %
        let screen = Screen { rank: 1, x: -2560, y: 0, width: 2560, height: 1440, scale: 1.5 };
        let data = read(&window_geometry(&DISPLAY, &screen));
        assert_eq!(data.len(), 66);
        assert_eq!(data[..8], [0x01, 0xD9, 0xD0, 0xCB, 0, 3, 0, 0]);
        let corners: Vec<i32> = (0..4).map(|i| number(&data, 24 + 4 * i)).collect();
        // 672 lines out of 960, 896 columns out of 1706, in the middle
        assert_eq!(corners, [-2560 + 405, 144, -2560 + 405 + 895, 144 + 671]);
        assert_eq!((number(&data, 40), data[44], data[45], number(&data, 46)), (1, 0, 1, 0));
        let windowed = Display { fullscreen: false, ..DISPLAY };
        assert_eq!(read(&window_geometry(&windowed, &screen))[45], 0);
    }

    #[test]
    fn a_game_starts_on_its_discs_with_its_own_saves() {
        let discs = [r"F:\GC\mgs 1.iso".to_string(), r"F:\GC\mgs 2.iso".to_string()];
        let args = launch_args(&discs, Path::new(r"C:\dolphin\user"), Path::new(r"C:\dolphin\saves\gc-ggspa4"));
        assert_eq!(
            args,
            [
                "-b", "-u", r"C:\dolphin\user", "-C",
                r"Dolphin.Core.GCIFolderAPathOverride=C:\dolphin\saves\gc-ggspa4",
                "-e", r"F:\GC\mgs 1.iso", "-e", r"F:\GC\mgs 2.iso"
            ]
        );
        // A folder with an equals sign in its name
        let args = launch_args(&discs[..1], Path::new("u"), &Path::new("a=b").join("saves").join("gc-gz2p01"));
        let short = Path::new("saves").join("gc-gz2p01");
        assert_eq!(args[4], format!("Dolphin.Core.GCIFolderAPathOverride={}", short.display()));
    }

    #[test]
    fn wii_saves_wiimotes_and_launch_args_work_cleanly() {
        let saves = wii_saves_dir(Path::new(r"C:\dolphin"), "RMGE01");
        assert!(saves.ends_with(Path::new("Wii").join("title").join("00010000").join("524d4745").join("data")));
        // Mario Kart Wii keeps its saves under 00010004, where its channel is
        let root = std::env::temp_dir().join(format!("mango-wii-saves-{}", uuid::Uuid::new_v4()));
        let titles = user_dir(&root).join("Wii").join("title");
        let kart = titles.join("00010004").join("524d4350").join("data");
        std::fs::create_dir_all(&kart).unwrap();
        std::fs::write(kart.join("rksys.dat"), b"save").unwrap();
        let found = wii_saves_dir(&root, "RMCP01");
        // A game with both, or with the disc folder alone, keeps the disc one
        let both = titles.join("00010000").join("524d4350").join("data");
        std::fs::create_dir_all(&both).unwrap();
        let with_both = wii_saves_dir(&root, "RMCP01");
        // The player gave their Wii a folder of its own
        let (elsewhere, config) = (root.join("My Wii"), user_dir(&root).join("Config"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("Dolphin.ini"), format!("[General]\nNANDRootPath = {}\n", elsewhere.display())).unwrap();
        assert!(wii_saves_dir(&root, "RMCP01").starts_with(&elsewhere));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, kart);
        assert_eq!(with_both, both);

        let console = wii_console("fr", &DolphinSettings::default());
        let args = wii_launch_args(&[r"F:\Wii\Galaxy.rvz".into()], Path::new(r"C:\dolphin\user"), console);
        // WII-01: the console's own language, which no line of Dolphin.ini sets
        let said = ["-b", "-u", r"C:\dolphin\user", "-C", "SYSCONF.IPL.LNG=3", "-C", "SYSCONF.IPL.AR=1", "-e", r"F:\Wii\Galaxy.rvz"];
        assert_eq!(args, said);
        let own = DolphinSettings { console_language: "de".into(), aspect_ratio: "4:3".into(), ..DolphinSettings::default() };
        assert_eq!(wii_console("fr", &own), ["-C", "SYSCONF.IPL.LNG=2", "-C", "SYSCONF.IPL.AR=0"]);

        let def_global = GlobalGraphicsConfig::default();
        for (profile, expected_ext) in [("nunchuk", "Nunchuk"), ("classic", "Classic"), ("sideways", "None")] {
            let cfg = DolphinSettings { wiimote_profile: profile.into(), ..DolphinSettings::default() };
            let files = settings_with_options(&[pro_controller()], &DISPLAY, &Screen::default(), "fr", &cfg, &def_global);
            let wiimote = &files.iter().find(|(n, _)| *n == "WiimoteNew.ini").unwrap().1;
            assert_eq!(line(wiimote, "Wiimote1", "Source"), "1");
            assert_eq!(line(wiimote, "Wiimote1", "Extension"), expected_ext);
            assert_eq!(line(wiimote, "Wiimote2", "Source"), "0");
            if profile == "sideways" {
                assert_eq!(line(wiimote, "Wiimote1", "Options/Sideways Wii Remote"), "True");
            }
            // EMU-06: each button once, and no button of the pad, nor key, for two of the Wiimote's
            let first: Vec<(&str, &str)> = wiimote.lines().skip(1).take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once(" = ")).collect();
            let names: std::collections::HashSet<&str> = first.iter().map(|(name, _)| *name).collect();
            assert_eq!(names.len(), first.len(), "{profile}: {wiimote}");
            let of = |start: &str| first.iter().filter(|(name, _)| name.starts_with(start)).map(|(_, ways)| *ways).collect::<Vec<_>>();
            for part in if profile == "classic" { vec!["Classic/"] } else { vec!["Buttons/", "Nunchuk/", "D-Pad/"] } {
                let keys: Vec<&str> = of(part).iter().flat_map(|ways| ways.split(" | ")).filter(|way| way.contains("Keyboard")).collect();
                let once: std::collections::HashSet<&&str> = keys.iter().collect();
                assert_eq!(once.len(), keys.len(), "{profile}, {part}: {keys:?}");
            }
            let buttons: std::collections::HashSet<&str> = of("Buttons/").into_iter().collect();
            assert_eq!(buttons.len(), 7, "{profile}: two buttons of the Wiimote on one of the controller's");
        }
    }

    #[test]
    fn what_mango_has_no_setting_for_stays_in_dolphin() {
        // EMU-10: written whole at each start, its files lost what the player had set in Dolphin itself
        let dir = std::env::temp_dir().join(format!("mango-dolphin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Dolphin.ini"), "[Core]\nGFXBackend = D3D\nDSPHLE = False\n[Interface]\nThemeName = Clean Blue\n").unwrap();
        std::fs::write(dir.join("GCPadNew.ini"), "[GCPad4]\nDevice = XInput/0/Gamepad\n").unwrap();
        let write = || write_settings(&dir, settings(&[pro_controller()], &DISPLAY, &Screen::default(), "fr")).unwrap();
        write();
        let text = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        let main = text("Dolphin.ini");
        for (section, name, value) in [("Core", "GFXBackend", "Vulkan"), ("Core", "DSPHLE", "False"), ("Core", "SelectedLanguage", "2"), ("Interface", "ThemeName", "Clean Blue"), ("Analytics", "Enabled", "False")] {
            assert_eq!(line(&main, section, name), value, "{main}");
        }
        assert!(!main.contains("SYSCONF"));
        assert!(text("Qt.ini").contains("geometry=@ByteArray(\\x1\\xd9"), "as Qt writes it");
        assert!(!text("GCPadNew.ini").contains("XInput/0/Gamepad"), "a controller that is gone answers no more");
        // The same again changes nothing
        write();
        assert_eq!(text("Dolphin.ini"), main);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wide_picture_is_not_pressed_into_four_by_three() {
        // EMU-05: 4:3 chosen for Dolphin, every game wide elsewhere
        let cfg = DolphinSettings { aspect_ratio: "4:3".into(), ..DolphinSettings::default() };
        let wide = Display { widescreen: true, ..DISPLAY };
        let files = settings_with_options(&[], &wide, &Screen::default(), "fr", &cfg, &GlobalGraphicsConfig::default());
        let gfx = &files.iter().find(|(name, _)| *name == "GFX.ini").unwrap().1;
        assert_eq!((line(gfx, "Settings", "AspectRatio"), line(gfx, "Settings", "wideScreenHack")), ("2", "False"));
    }
}
