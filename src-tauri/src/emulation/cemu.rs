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
    folders(engine_dir).1
}

/// `(config_dir, data_dir)` of the Cemu Mango drives: its own on Windows, the player's on Linux.
fn folders(engine_dir: &Path) -> (PathBuf, PathBuf) {
    #[cfg(windows)]
    {
        config_and_data_dirs(engine_dir, false)
    }
    #[cfg(not(windows))]
    {
        let is_flatpak = matches!(
            super::linux_engines::detect_linux_engine("Wii U", None, None),
            Some(super::linux_engines::LinuxEngineCommand::Flatpak { .. })
        );
        linux_dirs(engine_dir, is_flatpak)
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
    let (cfg_dir, data_dir) = folders(engine_dir);
    saves_dir_in(&mlc_dir(&cfg_dir, &data_dir), title)
}

/// The console's storage (MLC). On Linux the Cemu is the player's: the folder its settings name, when
/// they name one, where its saves, updates and add-ons are.
pub fn mlc_dir(cfg_dir: &Path, data_dir: &Path) -> PathBuf {
    let named = cfg!(not(windows))
        .then(|| std::fs::read_to_string(cfg_dir.join("settings.xml")).ok())
        .flatten()
        .and_then(|xml| named_mlc(&xml));
    named.unwrap_or_else(|| data_dir.join("mlc01"))
}

/// The `<mlc_path>` of a `settings.xml`, when it names a folder.
fn named_mlc(xml: &str) -> Option<PathBuf> {
    let content = elements(xml)?.into_iter().find(|e| e.name == "content")?.inner?;
    let inside = &xml[content];
    let mlc = elements(inside)?.into_iter().find(|e| e.name == "mlc_path")?.inner?;
    let path = xml_unescape_attr(inside[mlc].trim());
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// One game's saves in the console's storage `mlc`.
pub fn saves_dir_in(mlc: &Path, title: &str) -> PathBuf {
    let (kind, game) = title.split_at_checked(8).unwrap_or((title, ""));
    mlc.join("usr")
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

/// A key of `INPUTS`, by its Windows number, as Cemu knows it here: on Linux, by GTK's number for it (its
/// keyval), that of a letter in lower case, as it is typed.
fn key_code(windows: u8) -> u32 {
    if cfg!(windows) {
        return u32::from(windows);
    }
    match windows {
        b'A'..=b'Z' => u32::from(windows.to_ascii_lowercase()),
        0x0D => 0xFF0D, // Return
        0x08 => 0xFF08, // BackSpace
        0x25 => 0xFF51, // the arrows: left, up, right, down
        0x26 => 0xFF52,
        0x27 => 0xFF53,
        0x28 => 0xFF54,
        other => u32::from(other),
    }
}

fn device_xml(device: &Device, gamepad: bool) -> String {
    let (api, uuid, name) = match device {
        Device::Pad(Identified::Xbox(number)) => ("XInput", number.to_string(), format!("Controller {}", number + 1)),
        Device::Pad(Identified::Sdl { guid, rank, name }) => ("SDLController", format!("{rank}_{guid}"), name.to_string()),
        Device::Keyboard => ("Keyboard", "keyboard".to_string(), "Keyboard".to_string()),
    };
    let mut inputs: Vec<(usize, u32)> = INPUTS
        .iter()
        .enumerate()
        .map(|(i, &(sdl, xinput, key))| {
            let button = match device {
                // SDL 2 tells the buttons of a Nintendo controller by their letters: those of the Wii U, at
                // the same places
                Device::Pad(Identified::Sdl { name, .. }) if i < 4 && name.starts_with("Nintendo") => u32::from(sdl ^ 1),
                Device::Pad(Identified::Sdl { .. }) => u32::from(sdl),
                Device::Pad(Identified::Xbox(_)) => u32::from(xinput),
                Device::Keyboard => key_code(key),
            };
            (if gamepad { i + 1 } else { on_pro_controller(i + 1) }, button)
        })
        .collect();
    if gamepad && matches!(device, Device::Pad(Identified::Sdl { .. })) {
        inputs.push((GAMEPAD_SCREEN.0, u32::from(GAMEPAD_SCREEN.1)));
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
    let mut usual = vec![
        said(PRO_CONTROLLER_ID, 0x0200, "Nintendo Co., Ltd. Pro Controller"),
        said(DUALSENSE_ID, 0x0100, ""),
        said(DUALSHOCK_4_ID, 0x0100, ""),
    ];
    // XInput is Windows' alone
    if cfg!(windows) {
        usual.push(Controller::Xbox(0));
    }
    controllers::identified(&usual)
}

/// Cemu's controller files, one per player: the first one holds the GamePad, on the keyboard too, the
/// others a Pro Controller each. A player without a controller has no file.
pub fn profiles(plugged: &[Controller]) -> Vec<(String, Option<String>)> {
    // On Linux, a controller that passes for an Xbox one has no name Mango knows: XInput is Windows' alone
    let pads: Vec<Identified> =
        controllers::identified(plugged).into_iter().filter(|c| cfg!(windows) || !matches!(c, Identified::Xbox(_))).collect();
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
    // Cemu's numbers (IAudioAPI.h): DirectSound 0, XAudio 2.7 1, XAudio 2.9 2, Cubeb 3. It opens
    // XAudio 2.7 only where 2.9 is missing, and DirectSound and XAudio on Windows alone: with an
    // API it lacks, the game plays without sound
    let audio_api = match cfg.audio_api.as_str() {
        "cubeb" => 3,
        _ if cfg!(not(windows)) => 3,
        "xaudio2" => 2,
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

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn xml_unescape_attr(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Finds the byte span `(start, end, is_self_closing)` of the first uncommented
/// `<GraphicPack>...</GraphicPack>` or `<GraphicPack/>` element in `xml`.
fn find_graphic_pack_span(xml: &str) -> Option<(usize, usize, bool)> {
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            if let Some(rel) = xml[i + 4..].find("-->") {
                i += 4 + rel + 3;
                continue;
            }
            return None;
        }
        if bytes[i..].starts_with(b"<GraphicPack") {
            let after = i + "<GraphicPack".len();
            let next_ok = bytes
                .get(after)
                .is_some_and(|&b| matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'));
            if next_ok {
                let gt = find_tag_close(xml, after)?;
                let open_tag = &xml[i..=gt];
                if open_tag.trim_end().ends_with("/>") {
                    return Some((i, gt + 1, true));
                }
                let mut j = gt + 1;
                while j < bytes.len() {
                    if bytes[j..].starts_with(b"<!--") {
                        if let Some(rel) = xml[j + 4..].find("-->") {
                            j += 4 + rel + 3;
                            continue;
                        }
                        return None;
                    }
                    if bytes[j..].starts_with(b"</GraphicPack>") {
                        return Some((i, j + "</GraphicPack>".len(), false));
                    }
                    j += 1;
                }
                return None;
            }
        }
        i += 1;
    }
    None
}

/// Finds the byte index of the closing `>` of an XML tag starting at `from`, ignoring `>` inside
/// single- or double-quoted attribute values.
fn find_tag_close(xml: &str, from: usize) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut i = from;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

/// Extracts the `<GraphicPack>...</GraphicPack>` (or self-closing `<GraphicPack/>`) block from
/// an existing Cemu `settings.xml`, ignoring commented-out blocks.
fn extract_graphic_pack_block(xml: &str) -> Option<&str> {
    let (start, end, _) = find_graphic_pack_span(xml)?;
    Some(&xml[start..end])
}

/// Preserves an existing `<GraphicPack>...</GraphicPack>` section when Mango regenerates Cemu's
/// `settings.xml` so enabled Wii U Graphic Packs survive launches and emulator setting changes.
pub fn preserve_graphic_packs(new_xml: String, existing_xml: Option<&str>) -> String {
    let Some(block) = existing_xml.and_then(extract_graphic_pack_block) else {
        return new_xml;
    };
    if let Some((start, end, _)) = find_graphic_pack_span(&new_xml) {
        let mut out = String::with_capacity(new_xml.len() + block.len());
        out.push_str(&new_xml[..start]);
        out.push_str(block);
        out.push_str(&new_xml[end..]);
        out
    } else if let Some(pos) = new_xml.rfind("</content>") {
        let mut out = String::with_capacity(new_xml.len() + block.len() + 2);
        out.push_str(&new_xml[..pos]);
        out.push_str(block);
        out.push('\n');
        out.push_str(&new_xml[pos..]);
        out
    } else {
        new_xml
    }
}

/// Reads an existing Cemu `settings.xml` for safe read-modify-write: returns `Ok(None)` ONLY on
/// `NotFound`, retries on Windows sharing/lock violations, and errors on unreadable/invalid files.
pub(crate) fn read_settings_for_write(path: &Path) -> Result<Option<String>, String> {
    let mut tries = 0u64;
    loop {
        match std::fs::read_to_string(path) {
            Ok(text) => return Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if crate::guards::held_open(&e) && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150 * tries));
            }
            Err(e) => return Err(format!("FILE_READ_FAILED|{}|{e}", path.display())),
        }
    }
}

/// One element right inside a piece of XML: its name, where it is, and where what it holds is (none for
/// `<name/>`).
struct Element<'a> {
    name: &'a str,
    span: std::ops::Range<usize>,
    inner: Option<std::ops::Range<usize>>,
}

/// The elements right inside `xml`, its text, comments and declarations aside: `None` when it is not
/// well formed enough to tell.
fn elements(xml: &str) -> Option<Vec<Element<'_>>> {
    let mut found = Vec::new();
    // The elements open there: name, where it starts, where what it holds starts
    let mut open: Vec<(&str, usize, usize)> = Vec::new();
    let mut at = 0;
    while let Some(rel) = xml[at..].find('<') {
        let start = at + rel;
        let rest = &xml[start..];
        let past = |from: usize, end: &str| xml[from..].find(end).map(|i| from + i + end.len());
        at = if rest.starts_with("<!--") {
            past(start + 4, "-->")?
        } else if rest.starts_with("<![CDATA[") {
            past(start + 9, "]]>")?
        } else if rest.starts_with("<?") {
            past(start + 2, "?>")?
        } else if rest.starts_with("<!") {
            find_tag_close(xml, start)? + 1
        } else {
            let close = find_tag_close(xml, start)?;
            let closing = rest.starts_with("</");
            let named = &xml[start + if closing { 2 } else { 1 }..close];
            let name = named.split(|c: char| c == '/' || c.is_ascii_whitespace()).next()?;
            if name.is_empty() {
                return None;
            }
            if closing {
                let (opened, from, holds) = open.pop()?;
                if opened != name {
                    return None;
                }
                if open.is_empty() {
                    found.push(Element { name, span: from..close + 1, inner: Some(holds..start) });
                }
            } else if named.ends_with('/') {
                if open.is_empty() {
                    found.push(Element { name, span: start..close + 1, inner: None });
                }
            } else {
                open.push((name, start, close + 1));
            }
            close + 1
        };
    }
    open.is_empty().then_some(found)
}

/// Mango's elements in `theirs`, both what one element holds: each one Mango writes takes the place of
/// the player's of that name, or comes last; one that holds others is merged the same way (`<Graphic>`
/// keeps the player's `<device>`); every other one stays as it was.
fn merge_elements(theirs: &str, mango: &str) -> Option<String> {
    let mut merged = theirs.to_string();
    for wanted in elements(mango)? {
        let text = &mango[wanted.span.clone()];
        let parts = wanted.inner.filter(|inner| elements(&mango[inner.clone()]).is_some_and(|e| !e.is_empty()));
        let there = elements(&merged)?.into_iter().find(|e| e.name == wanted.name).map(|e| (e.span, e.inner));
        match (there, parts) {
            (Some((_, Some(inner))), Some(parts)) => {
                let within = merge_elements(&merged[inner.clone()], &mango[parts])?;
                merged.replace_range(inner, &within);
            }
            (Some((span, _)), _) => merged.replace_range(span, text),
            (None, _) => {
                if !merged.ends_with('\n') {
                    merged.push('\n');
                }
                merged.push_str(text);
                merged.push('\n');
            }
        }
    }
    Some(merged)
}

/// Cemu's `settings.xml` for a game, from Mango's (`settings_with_options`) and the one there. In a Cemu of
/// the player's own (`players`: Linux), Mango's settings go over theirs and all the others stay: their MLC
/// folder, game folders, account. In Mango's own, its settings alone, with the graphic packs turned on.
pub fn settings_over(mango: String, existing: Option<&str>, players: bool) -> String {
    let content = |xml: &str| elements(xml)?.into_iter().find(|e| e.name == "content")?.inner;
    let merged = existing.filter(|_| players).and_then(|theirs| {
        let (at, from) = (content(theirs)?, content(&mango)?);
        let within = merge_elements(&theirs[at.clone()], &mango[from])?;
        Some(format!("{}{within}{}", &theirs[..at.start], &theirs[at.end..]))
    });
    merged.unwrap_or_else(|| preserve_graphic_packs(mango, existing))
}

/// In a Cemu of the player's own (Linux), when Mango names none of the controllers plugged in (an Xbox one or
/// the Steam Deck's, whose names there it does not know yet), the first player's file stays the player's:
/// Mango's would give the keyboard alone. One Mango put there before gives back theirs, kept beside then.
pub fn leave_first_to_the_player(
    dir: &Path,
    files: &mut [(String, Option<String>)],
    plugged: &[Controller],
) -> Result<(), String> {
    let named = controllers::identified(plugged).iter().any(|c| matches!(c, Identified::Sdl { .. }));
    let Some((name, ours)) = files.first_mut().filter(|_| !plugged.is_empty() && !named) else {
        return Ok(());
    };
    let path = dir.join(&*name);
    let kept = dir.join(name.replace(".xml", "-before-mango.xml"));
    let there = std::fs::read_to_string(&path).ok();
    if kept.is_file() && (there.is_none() || there == *ours) {
        std::fs::copy(&kept, &path).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", path.display(), e))?;
        *ours = None;
    } else if there.is_some() {
        *ours = None;
    }
    Ok(())
}

/// Cemu's controller files for a game (`profiles`) in its `controllerProfiles` folder. In Mango's own Cemu,
/// a player without a controller has none. In a Cemu of the player's own (`players`: Linux), none of theirs
/// is taken away, and one Mango replaces is kept beside the first time: `controller0-before-mango.xml`.
pub fn write_profiles(dir: &Path, profiles: Vec<(String, Option<String>)>, players: bool) -> Result<(), String> {
    for (name, text) in profiles {
        let path = dir.join(&name);
        match text {
            Some(text) => {
                let kept = dir.join(name.replace(".xml", "-before-mango.xml"));
                if players && path.is_file() && !kept.exists() {
                    std::fs::copy(&path, &kept).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", kept.display(), e))?;
                }
                crate::config::write_atomic(&path, text.as_bytes())?;
            }
            // Left by a game with more controllers, it would keep a player there
            None if !players => drop(std::fs::remove_file(&path)),
            None => {}
        }
    }
    Ok(())
}

fn normalize_pack_key(raw: &str) -> String {
    raw.trim().replace('\\', "/").to_ascii_lowercase()
}

/// Extracts `filename="..."` or `filename='...'` from an `<Entry ...>` opening tag.
fn extract_entry_filename(open_tag: &str) -> Option<String> {
    for (needle, quote) in [("filename=\"", '"'), ("filename='", '\'')] {
        if let Some(pos) = open_tag.find(needle) {
            let after = &open_tag[pos + needle.len()..];
            if let Some(end) = after.find(quote) {
                return Some(xml_unescape_attr(&after[..end]));
            }
        }
    }
    None
}

/// Parses individual `<Entry filename="...">...</Entry>` or `<Entry filename="..."/>` elements
/// inside `<GraphicPack>...</GraphicPack>`, returning `(normalized_key, raw_element_xml)` pairs.
fn parse_graphic_pack_entries(xml: &str) -> Vec<(String, String)> {
    let Some((start, end, is_self_closing)) = find_graphic_pack_span(xml) else {
        return Vec::new();
    };
    if is_self_closing {
        return Vec::new();
    }
    let block = &xml[start..end];
    let Some(open_gt) = find_tag_close(block, 0) else {
        return Vec::new();
    };
    let inner = &block[open_gt + 1..block.len() - "</GraphicPack>".len()];
    let mut entries = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"<!--") {
            if let Some(rel) = inner[i + 4..].find("-->") {
                i += 4 + rel + 3;
                continue;
            }
            break;
        }
        if bytes[i..].starts_with(b"<Entry")
            && bytes
                .get(i + 6)
                .is_some_and(|&b| matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n'))
        {
            let Some(gt) = find_tag_close(inner, i + 6) else {
                break;
            };
            let open_tag = &inner[i..=gt];
            let elem_end = if open_tag.trim_end().ends_with("/>") {
                gt + 1
            } else if let Some(close_rel) = inner[gt + 1..].find("</Entry>") {
                gt + 1 + close_rel + "</Entry>".len()
            } else {
                break;
            };
            let elem = &inner[i..elem_end];
            if let Some(raw_name) = extract_entry_filename(open_tag) {
                entries.push((normalize_pack_key(&raw_name), elem.to_string()));
            }
            i = elem_end;
            continue;
        }
        i += 1;
    }
    entries
}

fn strip_rules_comment(val: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in val.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '#' | ';' if !in_quotes => return val[..idx].trim_end(),
            _ => {}
        }
    }
    val.trim()
}

fn unquote_rules_val(val: &str) -> String {
    let trimmed = strip_rules_comment(val).trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parses a Cemu Graphic Pack `rules.txt` `[Definition]` header and returns
/// `Some((name, category_path, description))` when `titleIds` includes `wanted_tid_upper`.
fn parse_rules_txt(text: &str, wanted_tid_upper: &str) -> Option<(String, String, String)> {
    let mut in_def = false;
    let mut matches_title = false;
    let mut name = String::new();
    let mut category = String::new();
    let mut description = String::new();

    for raw_line in text.lines().take(200) {
        let line = raw_line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_def = line.eq_ignore_ascii_case("[Definition]");
            continue;
        }
        if !in_def {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = strip_rules_comment(v).trim();
        if key.eq_ignore_ascii_case("titleIds") {
            for part in val.split(',') {
                let clean = part
                    .trim()
                    .trim_matches('"')
                    .trim_start_matches("0x")
                    .trim_start_matches("0X")
                    .to_ascii_uppercase();
                if clean == wanted_tid_upper {
                    matches_title = true;
                }
            }
        } else if key.eq_ignore_ascii_case("name") && name.is_empty() {
            name = unquote_rules_val(v);
        } else if key.eq_ignore_ascii_case("path") && category.is_empty() {
            category = unquote_rules_val(v);
        } else if key.eq_ignore_ascii_case("description") && description.is_empty() {
            description = unquote_rules_val(v);
        }
    }
    if !matches_title {
        return None;
    }
    if name.is_empty() {
        name = category
            .rsplit('/')
            .next()
            .unwrap_or("Graphic Pack")
            .to_string();
    }
    Some((name, category, description))
}

/// Lists all Cemu Graphic Packs under `data_dir/graphicPacks` matching `title_id` (16 hex chars),
/// annotated with their enabled state from `cfg_dir/settings.xml`.
pub fn list_graphic_packs_in(
    cfg_dir: &Path,
    data_dir: &Path,
    title_id: &str,
) -> crate::models::CemuGraphicPacksResponse {
    let packs_root = data_dir.join("graphicPacks");
    let wanted = title_id.trim().to_ascii_uppercase();
    if wanted.len() != 16 || !wanted.bytes().all(|b| b.is_ascii_hexdigit()) {
        return crate::models::CemuGraphicPacksResponse {
            packs_dir: packs_root.to_string_lossy().into_owned(),
            packs: Vec::new(),
        };
    }

    let settings_xml = std::fs::read_to_string(cfg_dir.join("settings.xml")).unwrap_or_default();
    let enabled_keys: std::collections::HashSet<String> = parse_graphic_pack_entries(&settings_xml)
        .into_iter()
        .map(|(k, _)| k)
        .collect();

    let mut packs = Vec::new();
    if packs_root.is_dir()
        && !std::fs::symlink_metadata(&packs_root).is_ok_and(|m| m.file_type().is_symlink())
    {
        let mut visited = 0usize;
        for entry in walkdir::WalkDir::new(&packs_root)
            .max_depth(6)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            visited += 1;
            if visited > 10_000 {
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            if !entry.file_name().to_string_lossy().eq_ignore_ascii_case("rules.txt") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(raw_bytes) = std::fs::read(entry.path()) else {
                continue;
            };
            let text = String::from_utf8_lossy(&raw_bytes);
            let Some((name, category, description)) = parse_rules_txt(&text, &wanted) else {
                continue;
            };
            let Ok(rel) = entry.path().strip_prefix(data_dir) else {
                continue;
            };
            let filename = rel.to_string_lossy().replace('\\', "/");
            let enabled = enabled_keys.contains(&normalize_pack_key(&filename));
            packs.push(crate::models::CemuGraphicPack {
                filename,
                name,
                category,
                description,
                enabled,
            });
        }
    }
    packs.sort_by(|a, b| a.category.cmp(&b.category).then_with(|| a.name.cmp(&b.name)));
    crate::models::CemuGraphicPacksResponse {
        packs_dir: packs_root.to_string_lossy().into_owned(),
        packs,
    }
}

/// Enables or disables a verified Cemu Graphic Pack for `title_id` inside `cfg_dir/settings.xml`,
/// preserving all other settings and all other Graphic Pack entries/presets intact.
pub fn set_graphic_pack_enabled_in(
    cfg_dir: &Path,
    data_dir: &Path,
    title_id: &str,
    rel_filename: &str,
    enabled: bool,
) -> Result<crate::models::CemuGraphicPacksResponse, String> {
    let current = list_graphic_packs_in(cfg_dir, data_dir, title_id);
    let wanted_key = normalize_pack_key(rel_filename);
    let Some(matched) = current
        .packs
        .iter()
        .find(|p| normalize_pack_key(&p.filename) == wanted_key)
    else {
        return Err("PATH_NOT_ALLOWED".into());
    };
    let canonical_filename = matched.filename.clone();

    let settings_path = cfg_dir.join("settings.xml");
    let existing = match read_settings_for_write(&settings_path)? {
        Some(text) => text,
        None => "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n</content>\n".into(),
    };
    let mut entries = parse_graphic_pack_entries(&existing);
    if enabled {
        if !entries.iter().any(|(k, _)| *k == wanted_key) {
            let escaped = xml_escape_attr(&canonical_filename);
            entries.push((
                wanted_key,
                format!("<Entry filename=\"{escaped}\"/>"),
            ));
        }
    } else {
        entries.retain(|(k, _)| *k != wanted_key);
    }

    let mut new_block = String::from("<GraphicPack>\n");
    for (_, elem) in &entries {
        new_block.push_str("    ");
        new_block.push_str(elem);
        new_block.push('\n');
    }
    new_block.push_str("</GraphicPack>");

    let updated_xml = if let Some((start, end, _)) = find_graphic_pack_span(&existing) {
        let mut out = String::with_capacity(existing.len() + new_block.len());
        out.push_str(&existing[..start]);
        out.push_str(&new_block);
        out.push_str(&existing[end..]);
        out
    } else if let Some(pos) = existing.rfind("</content>") {
        let mut out = String::with_capacity(existing.len() + new_block.len() + 2);
        out.push_str(&existing[..pos]);
        out.push_str(&new_block);
        out.push('\n');
        out.push_str(&existing[pos..]);
        out
    } else {
        return Err(format!(
            "FILE_READ_FAILED|{}|missing </content> root tag",
            settings_path.display()
        ));
    };

    crate::config::write_atomic(&settings_path, updated_xml.as_bytes())?;
    Ok(list_graphic_packs_in(cfg_dir, data_dir, title_id))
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
        // XInput is Windows' alone: on Linux, the Xbox controller has no player
        if cfg!(windows) {
            let second = files[1].1.as_ref().unwrap();
            assert!(second.contains("<type>Wii U Pro Controller</type>") && second.contains("<api>XInput</api>"));
            assert!(!second.contains("<api>Keyboard</api>") && button(second, 11).is_none());
            // Its cross comes after Home, and XInput counts a stick upwards
            assert_eq!((button(second, 12), button(second, 18), button(second, 19)), (Some("0"), Some("39"), Some("45")));
        } else {
            assert!(files[1].1.is_none() && !first.contains("<api>XInput</api>"));
        }
        // The others have none: the files of a game played with more controllers go
        assert!(files[2..].iter().all(|(_, text)| text.is_none()));
        assert_eq!(files[4].0, "controller4.xml");
    }

    #[test]
    fn the_player_s_own_cemu_keeps_what_mango_does_not_set() {
        // NET-01: on Linux the Cemu is the player's; its settings.xml was written anew, their MLC folder,
        // game folders and account gone, outside any game too
        let theirs = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n\
            <!-- <fullscreen>false</fullscreen> -->\n<mlc_path>/mnt/games/WiiU/mlc01</mlc_path>\n\
            <check_update>true</check_update>\n<fullscreen/>\n\
            <GamePaths>\n<Entry>/mnt/games/WiiU/games</Entry>\n</GamePaths>\n\
            <Account>\n<PersistentId>2147483650</PersistentId>\n</Account>\n\
            <GraphicPack>\n<Entry filename=\"graphicPacks/BotW/rules.txt\" a='>'/>\n</GraphicPack>\n\
            <Graphic>\n<device>9a4f0c</device>\n<api>0</api>\n<VSync>3</VSync>\n<Overlay><Position>4</Position><TextScale>150</TextScale></Overlay>\n</Graphic>\n\
            <Audio>\n<api>3</api>\n<PadDevice>hdmi</PadDevice>\n</Audio>\n</content>\n";
        let mango = settings(&DISPLAY, &Screen::default(), "fr");
        let merged = settings_over(mango.clone(), Some(theirs), true);
        for kept in [
            "<mlc_path>/mnt/games/WiiU/mlc01</mlc_path>", "<Entry>/mnt/games/WiiU/games</Entry>",
            "<PersistentId>2147483650</PersistentId>", "graphicPacks/BotW/rules.txt", "<device>9a4f0c</device>",
            "<TextScale>150</TextScale>", "<PadDevice>hdmi</PadDevice>", "<!-- <fullscreen>false</fullscreen> -->",
        ] {
            assert!(merged.contains(kept), "{kept} lost:\n{merged}");
        }
        // Mango's own over theirs, once each
        for set in ["<check_update>false</check_update>", "<VSync>1</VSync>", "<console_language>2</console_language>",
            "<fullscreen>true</fullscreen>", "<TVDevice>default</TVDevice>", "<Overlay><Position>0</Position>"] {
            assert_eq!(merged.matches(set).count(), 1, "{set}:\n{merged}");
        }
        for gone in ["<check_update>true</check_update>", "<VSync>3</VSync>", "<fullscreen/>", "<Position>4</Position>"] {
            assert!(!merged.contains(gone), "{gone}:\n{merged}");
        }
        assert!(merged.starts_with('\u{feff}') && elements(&merged).is_some());
        // Written again over itself, nothing moves
        assert_eq!(settings_over(mango.clone(), Some(&merged), true), merged);
        // Mango's own Cemu, a file to read or none: as before
        assert_eq!(settings_over(mango.clone(), Some(theirs), false), preserve_graphic_packs(mango.clone(), Some(theirs)));
        assert_eq!(settings_over(mango.clone(), None, true), mango);
        let broken = "<content><mlc_path>/x</content>";
        assert_eq!(settings_over(mango.clone(), Some(broken), true), preserve_graphic_packs(mango, Some(broken)));
    }

    #[test]
    fn the_saves_are_in_the_mlc_folder_the_player_s_cemu_names() {
        // Their <mlc_path> stays theirs on Linux: Mango's backups look for the saves there
        let theirs = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n\
            <!-- <mlc_path>/old</mlc_path> -->\n<mlc_path> /mnt/games/Wii U &amp; more/mlc01 </mlc_path>\n</content>\n";
        assert_eq!(named_mlc(theirs), Some(PathBuf::from("/mnt/games/Wii U & more/mlc01")));
        for none in ["<content><mlc_path></mlc_path></content>", "<content><mlc_path/></content>", "<content>"] {
            assert_eq!(named_mlc(none), None, "{none}");
        }
        assert_eq!(named_mlc(&settings(&DISPLAY, &Screen::default(), "fr")), None);
        let saves = saves_dir_in(Path::new("/mnt/games/WiiU/mlc01"), "000500001019E600");
        assert!(saves.ends_with(Path::new("WiiU/mlc01/usr/save/00050000/1019e600")), "{}", saves.display());
        // Mango's own Cemu, on Windows: its own storage, whatever a file says
        let dir = std::env::temp_dir().join(format!("mango-cemu-mlc-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.xml"), theirs).unwrap();
        let expected = if cfg!(windows) { dir.join("mlc01") } else { PathBuf::from("/mnt/games/Wii U & more/mlc01") };
        assert_eq!(mlc_dir(&dir, &dir), expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_controller_mango_cannot_name_leaves_the_player_s_own_profile() {
        // On Linux, an Xbox controller or the Steam Deck's: Mango does not know their names in Cemu there
        let dir = std::env::temp_dir().join(format!("mango-cemu-theirs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        let xbox = [Controller::Xbox(0)];
        let given = |plugged: &[Controller]| {
            let mut files = profiles(plugged);
            leave_first_to_the_player(&dir, &mut files, plugged).unwrap();
            write_profiles(&dir, files, true).unwrap();
        };
        // Theirs, set in Cemu: it stays, and nothing is kept beside
        std::fs::write(dir.join("controller0.xml"), "theirs").unwrap();
        given(&xbox);
        assert_eq!(read("controller0.xml").as_deref(), Some("theirs"));
        assert_eq!(read("controller0-before-mango.xml"), None);
        // One Mango put there, theirs kept beside: theirs comes back
        let ours = profiles(&xbox)[0].1.clone().unwrap();
        std::fs::write(dir.join("controller0.xml"), &ours).unwrap();
        std::fs::write(dir.join("controller0-before-mango.xml"), "theirs").unwrap();
        given(&xbox);
        assert_eq!(read("controller0.xml").as_deref(), Some("theirs"));
        // A controller Mango names: Mango's, as before. And with no file there, Mango's: the keyboard at least
        given(&[pro_controller()]);
        assert!(read("controller0.xml").unwrap().contains("SDLController"));
        std::fs::remove_file(dir.join("controller0.xml")).unwrap();
        std::fs::remove_file(dir.join("controller0-before-mango.xml")).unwrap();
        given(&xbox);
        assert_eq!(read("controller0.xml"), Some(ours));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_player_s_own_controller_files_are_never_taken_away() {
        // NET-01: those of the players without a controller were deleted, the others replaced
        let dir = std::env::temp_dir().join(format!("mango-cemu-pads-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        for n in 0..3 {
            std::fs::write(dir.join(format!("controller{n}.xml")), format!("theirs {n}")).unwrap();
        }
        write_profiles(&dir, profiles(&[]), true).unwrap();
        assert!(read("controller0.xml").unwrap().contains("Wii U GamePad"));
        assert_eq!(read("controller0-before-mango.xml").as_deref(), Some("theirs 0"));
        assert_eq!((read("controller1.xml").as_deref(), read("controller2.xml").as_deref()), (Some("theirs 1"), Some("theirs 2")));
        // Kept once: the next game does not put Mango's own there
        write_profiles(&dir, profiles(&[]), true).unwrap();
        assert_eq!(read("controller0-before-mango.xml").as_deref(), Some("theirs 0"));
        // Mango's own Cemu has nobody else's
        write_profiles(&dir, profiles(&[]), false).unwrap();
        assert_eq!((read("controller1.xml"), read("controller2.xml")), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_controller_turned_on_later_plays_too() {
        let files = profiles(&[]);
        let first = files[0].1.as_ref().unwrap();
        assert_eq!(first.matches("<api>SDLController</api>").count(), 3);
        assert_eq!(first.contains("<api>XInput</api>\n<uuid>0</uuid>"), cfg!(windows));
        assert!(first.contains("<api>Keyboard</api>"));
        assert!(files[1].1.is_none());
    }

    /// Cemu on Linux: no XInput, which is Windows' alone, and the keys by GTK's numbers.
    #[cfg(not(windows))]
    #[test]
    fn on_linux_nothing_goes_through_xinput_and_the_keys_are_gtk_s() {
        // An Xbox controller on a Linux PC, as the kernel lists it
        let xbox_like = controllers::parse_proc_input_devices(
            "I: Bus=0003 Vendor=045e Product=0b12 Version=0517\nN: Name=\"Microsoft Xbox Series S|X Controller\"\nH: Handlers=event20 js0\n",
        );
        let files = profiles(&xbox_like);
        let first = files[0].1.as_ref().unwrap();
        assert!(!first.contains("<api>XInput</api>"), "{first}");
        let keyboard = first.split("<api>Keyboard</api>").nth(1).unwrap();
        // A on X, Plus on Return, the left stick up on the arrow: as GTK numbers them for Cemu
        assert_eq!((button(keyboard, 1), button(keyboard, 9), button(keyboard, 17)), (Some("120"), Some("65293"), Some("65362")));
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
        let saves = saves_dir_in(&Path::new("cemu").join("portable").join("mlc01"), "000500001019E600");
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
            dlss5: false,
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

    /// The sound API as Cemu 2.6 numbers and opens it (IAudioAPI.h, IAudioAPI.cpp): "XAudio2" is its
    /// XAudio 2.9, number 2; number 1, XAudio 2.7, is opened only where 2.9 is missing, and DirectSound
    /// and XAudio exist under Windows alone. An API it cannot open, and the game is silent.
    #[test]
    fn the_sound_api_is_one_cemu_opens() {
        let audio_api = |choice: &str| {
            let cfg = CemuSettings { audio_api: choice.into(), ..CemuSettings::default() };
            let xml = settings_with_options(&DISPLAY, &Screen::default(), "fr", &cfg, &GlobalGraphicsConfig::default());
            let audio = &xml[xml.find("<Audio>").unwrap()..];
            let api = &audio[audio.find("<api>").unwrap() + 5..];
            api[..api.find('<').unwrap()].parse::<u8>().unwrap()
        };
        let (directsound, xaudio2, cubeb) = (audio_api("directsound"), audio_api("xaudio2"), audio_api("cubeb"));
        assert_eq!(cubeb, 3);
        assert_eq!(audio_api(&CemuSettings::default().audio_api), directsound);
        if cfg!(windows) {
            assert_eq!((directsound, xaudio2), (0, 2));
        } else {
            assert_eq!((directsound, xaudio2), (3, 3), "Cubeb alone under Linux");
        }
    }

    #[test]
    fn cemu_graphic_packs_toggle_and_survive_settings_regeneration() {
        let root = std::env::temp_dir().join(format!("mango-cemu-packs-{}", uuid::Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let data_dir = root.join("data");
        let pack_a = data_dir.join("graphicPacks/downloadedGraphicPacks/BotW/Mods/FPS++");
        let pack_other = data_dir.join("graphicPacks/downloadedGraphicPacks/Other/Enhancement");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&pack_a).unwrap();
        std::fs::create_dir_all(&pack_other).unwrap();

        std::fs::write(
            pack_a.join("rules.txt"),
            "[Definition]\ntitleIds = 00050000101C9400,00050000101C9500\nname = FPS++\npath = The Legend of Zelda: Breath of the Wild/Mods/FPS++\ndescription = Dynamic framerate unlock\n",
        )
        .unwrap();
        std::fs::write(
            pack_other.join("rules.txt"),
            "[Definition]\ntitleIds = 000500001010EC00\nname = MK8 Resolution\npath = Mario Kart 8/Graphics/Resolution\n",
        )
        .unwrap();

        // Existing settings.xml with a preset-bearing entry for another pack
        let initial_xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n<GraphicPack>\n    <Entry filename=\"graphicPacks/downloadedGraphicPacks/Other/Enhancement/rules.txt\">\n        <Preset><category>Resolution</category><preset>2560x1440</preset></Preset>\n    </Entry>\n</GraphicPack>\n</content>\n";
        std::fs::write(cfg_dir.join("settings.xml"), initial_xml).unwrap();

        let listed = list_graphic_packs_in(&cfg_dir, &data_dir, "00050000101C9500");
        assert_eq!(listed.packs.len(), 1);
        assert_eq!(listed.packs[0].name, "FPS++");
        assert!(!listed.packs[0].enabled);

        // Traversal / unknown pack is rejected
        assert_eq!(
            set_graphic_pack_enabled_in(&cfg_dir, &data_dir, "00050000101C9500", "../../evil.txt", true)
                .unwrap_err(),
            "PATH_NOT_ALLOWED"
        );

        // Enable FPS++ and confirm sibling <Preset> entry stays untouched
        let enabled = set_graphic_pack_enabled_in(
            &cfg_dir,
            &data_dir,
            "00050000101C9500",
            &listed.packs[0].filename,
            true,
        )
        .unwrap();
        assert!(enabled.packs[0].enabled);
        let xml_after_enable = std::fs::read_to_string(cfg_dir.join("settings.xml")).unwrap();
        assert!(xml_after_enable.contains("FPS++/rules.txt"));
        assert!(xml_after_enable.contains("<preset>2560x1440</preset>"));

        // Regenerating settings.xml via preserve_graphic_packs keeps both entries
        let fresh_xml = settings_with_options(
            &DISPLAY,
            &Screen::default(),
            "en",
            &CemuSettings::default(),
            &GlobalGraphicsConfig::default(),
        );
        let merged = preserve_graphic_packs(fresh_xml, Some(&xml_after_enable));
        assert!(merged.contains("FPS++/rules.txt"));
        assert!(merged.contains("<preset>2560x1440</preset>"));

        // Disabling FPS++ removes only FPS++
        std::fs::write(cfg_dir.join("settings.xml"), &merged).unwrap();
        let disabled = set_graphic_pack_enabled_in(
            &cfg_dir,
            &data_dir,
            "00050000101C9500",
            &listed.packs[0].filename,
            false,
        )
        .unwrap();
        assert!(!disabled.packs[0].enabled);
        let xml_after_disable = std::fs::read_to_string(cfg_dir.join("settings.xml")).unwrap();
        assert!(!xml_after_disable.contains("FPS++/rules.txt"));
        assert!(xml_after_disable.contains("<preset>2560x1440</preset>"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn graphic_packs_replace_self_closing_tag_and_refuse_corrupt_settings_xml() {
        let root = std::env::temp_dir().join(format!("mango-cemu-selfclose-{}", uuid::Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let data_dir = root.join("data");
        let pack_dir = data_dir.join("graphicPacks/BotW/Mods/PackA");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&pack_dir).unwrap();
        std::fs::write(
            pack_dir.join("rules.txt"),
            "[Definition]\ntitleIds = 00050000101C9500\nname = PackA\npath = BotW/Mods/PackA\n",
        )
        .unwrap();

        // Existing settings.xml has a commented-out <GraphicPack> AND a self-closing <GraphicPack />
        let xml_self_closing = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<content>\n<!-- <GraphicPack><Entry filename=\"fake\"/></GraphicPack> -->\n<GraphicPack />\n</content>\n";
        std::fs::write(cfg_dir.join("settings.xml"), xml_self_closing).unwrap();

        let enabled = set_graphic_pack_enabled_in(
            &cfg_dir,
            &data_dir,
            "00050000101C9500",
            "graphicPacks/BotW/Mods/PackA/rules.txt",
            true,
        )
        .unwrap();
        assert!(enabled.packs[0].enabled);
        let written = std::fs::read_to_string(cfg_dir.join("settings.xml")).unwrap();
        assert_eq!(
            written.matches("<GraphicPack>").count(),
            2,
            "only the commented block plus one real <GraphicPack> should exist: {written}"
        );
        assert!(!written.contains("<GraphicPack />"), "self-closing tag must be replaced");

        // Corrupt settings.xml without </content> must fail explicitly rather than clobbering
        std::fs::write(cfg_dir.join("settings.xml"), "not-xml-at-all").unwrap();
        let err = set_graphic_pack_enabled_in(
            &cfg_dir,
            &data_dir,
            "00050000101C9500",
            "graphicPacks/BotW/Mods/PackA/rules.txt",
            false,
        )
        .unwrap_err();
        assert!(err.starts_with("FILE_READ_FAILED|"), "unexpected err: {err}");
        assert_eq!(
            std::fs::read_to_string(cfg_dir.join("settings.xml")).unwrap(),
            "not-xml-at-all"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_rules_txt_strips_quotes_inline_comments_bom_and_latin1() {
        let root = std::env::temp_dir().join(format!("mango-cemu-rules-{}", uuid::Uuid::new_v4()));
        let cfg_dir = root.join("config");
        let data_dir = root.join("data");
        let pack_dir = data_dir.join("graphicPacks/BotW/Visuals");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&pack_dir).unwrap();

        // BOM + quoted strings + inline # comment + Latin-1 non-UTF-8 byte 0xE9 in description
        let mut raw = Vec::new();
        raw.extend_from_slice("\u{feff}[Definition]\n".as_bytes());
        raw.extend_from_slice(b"titleIds = 0x00050000101c9500, 00050000101C9400 # EU & US\n");
        raw.extend_from_slice(b"name = \"Clarity Preset\" ; inline comment\n");
        raw.extend_from_slice(b"path = \"The Legend of Zelda/Graphics/Clarity\"\n");
        raw.extend_from_slice(b"description = \"Am\xe9liore les couleurs\"\n");
        std::fs::write(pack_dir.join("rules.txt"), &raw).unwrap();

        let listed = list_graphic_packs_in(&cfg_dir, &data_dir, "00050000101C9500");
        assert_eq!(listed.packs.len(), 1);
        assert_eq!(listed.packs[0].name, "Clarity Preset");
        assert_eq!(listed.packs[0].category, "The Legend of Zelda/Graphics/Clarity");
        assert!(listed.packs[0].description.contains("liore les couleurs"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
