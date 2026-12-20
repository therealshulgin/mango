//! ares, the SNES and NES engine (ISC): its settings, written by Mango before each game, and its
//! command line. ares reads the controllers by their place, as Mango does: on any controller the
//! bottom button is the SNES or NES B, the right one its A.

use super::sdl::Pad;
use super::Display;
use crate::models::AresSettings;
use std::path::{Path, PathBuf};

pub fn is_fullscreen(cfg: &AresSettings, display: &Display) -> bool {
    match cfg.fullscreen.as_str() {
        "on" => true,
        "off" => false,
        _ => display.fullscreen,
    }
}

/// The settings file Mango writes before each game, next to ares's exe.
pub fn settings_path(engine_dir: &Path) -> PathBuf {
    engine_dir.join("settings.bml")
}

/// One game's own saves folder: ares puts a "Super Famicom" or "Famicom" folder in it.
pub fn saves_dir(engine_dir: &Path, game_id: &str) -> PathBuf {
    engine_dir
        .join("saves")
        .join(crate::backups::sanitize_game_id(game_id))
}

/// ares names a game's saves after its ROM's file: renamed, out of its archive or brought from another PC under
/// another name, it started over. The saves of its folder take the ROM's name then (N-3). Those of several games there,
/// as older versions could leave, are not told apart: they stay as they are.
pub fn name_saves_after(saves: &Path, rom: &Path) {
    let Some(name) = rom.file_stem().map(|stem| stem.to_string_lossy().into_owned()) else {
        return;
    };
    let named = |entry: std::fs::DirEntry| {
        let path = entry.path();
        let (stem, ext) = (path.file_stem()?.to_string_lossy().into_owned(), path.extension()?.to_string_lossy().into_owned());
        path.is_file().then_some((stem, ext, path))
    };
    let files: Vec<_> = std::fs::read_dir(saves).into_iter().flatten().flatten().filter_map(named).collect();
    let Some((old, ..)) = files.first() else {
        return;
    };
    if *old == name || files.iter().any(|(stem, ..)| stem != old) {
        return;
    }
    for (_, ext, path) in &files {
        let _ = crate::guards::retrying(|| std::fs::rename(path, saves.join(format!("{name}.{ext}"))));
    }
}

/// ares's name for the console that plays a game of `platform`: its Japanese one.
pub fn system_of(platform: &str) -> &'static str {
    match platform {
        "NES" => "Famicom",
        _ => "Super Famicom",
    }
}

/// The keyboard, as ares names it, and the numbers it gives the keys Mango binds.
const KEYBOARD: &str = "0x1/0";
const KEY_ESCAPE: u32 = 0;
const KEY_UP: u32 = 86;
const KEY_DOWN: u32 = 87;
const KEY_LEFT: u32 = 88;
const KEY_RIGHT: u32 = 89;
const KEY_Z: u32 = 60;
const KEY_X: u32 = 58;
const KEY_A: u32 = 35;
const KEY_S: u32 = 53;
const KEY_Q: u32 = 51;
const KEY_W: u32 = 57;
const KEY_RETURN: u32 = 91;
const KEY_RIGHT_SHIFT: u32 = 94;

/// The SNES controller's inputs, as ares's virtual pad names them, with the SDL layout field
/// that gives each one, and its key on a keyboard for the first player.
const BUTTONS: [(&str, &str, u32); 12] = [
    ("Pad.Up", "dpup", KEY_UP),
    ("Pad.Down", "dpdown", KEY_DOWN),
    ("Pad.Left", "dpleft", KEY_LEFT),
    ("Pad.Right", "dpright", KEY_RIGHT),
    // By place: the bottom button is the SNES B, the right one its A
    ("A..South", "a", KEY_Z),
    ("B..East", "b", KEY_X),
    ("X..West", "x", KEY_A),
    ("Y..North", "y", KEY_S),
    ("L-Bumper", "leftshoulder", KEY_Q),
    ("R-Bumper", "rightshoulder", KEY_W),
    ("Select", "back", KEY_RIGHT_SHIFT),
    ("Start", "start", KEY_RETURN),
];

/// The SNES has two controller ports.
const PLAYERS: usize = 2;

/// ares's binding for one field of an SDL layout on `device`: "b3" (a button), "h0.1" (a hat's
/// direction), "a1", "+a1", "-a1" (an axis, or half of one). `half` says which half of a whole axis
/// is meant, for the D-pad's directions on a stick.
fn binding(device: &str, value: &str, half: Option<&str>) -> Option<String> {
    let value = value.trim();
    // An axis read the other way round: its halves swap
    let (value, half) = match value.strip_suffix('~') {
        Some(value) => (value, half.map(|h| if h == "Lo" { "Hi" } else { "Lo" })),
        None => (value, half),
    };
    if let Some(n) = value.strip_prefix('b') {
        let n: u32 = n.parse().ok()?;
        return Some(format!("{device}/3/{n}"));
    }
    if let Some(hat) = value.strip_prefix('h') {
        let (h, mask) = hat.split_once('.')?;
        let (h, mask): (u32, u32) = (h.parse().ok()?, mask.parse().ok()?);
        // ares splits each hat in two: 2h left (Lo) and right (Hi), 2h+1 up (Lo) and down (Hi)
        let (input, side) = match mask {
            1 => (2 * h + 1, "Lo"),
            4 => (2 * h + 1, "Hi"),
            8 => (2 * h, "Lo"),
            2 => (2 * h, "Hi"),
            _ => return None,
        };
        return Some(format!("{device}/1/{input}/{side}"));
    }
    let (sign, axis) = match value.as_bytes().first()? {
        b'+' => (Some("Hi"), &value[1..]),
        b'-' => (Some("Lo"), &value[1..]),
        _ => (None, value),
    };
    let n: u32 = axis.strip_prefix('a')?.parse().ok()?;
    Some(format!("{device}/0/{n}/{}", sign.or(half)?))
}

/// One player's bindings from their controller's SDL layout: each SNES input with up to three
/// ways to press it, the D-pad also on the left stick.
fn pad_bindings(pad: &Pad) -> Vec<(&'static str, Vec<String>)> {
    let field = |name: &str| pad_field(pad, name);
    BUTTONS
        .iter()
        .map(|&(input, sdl, _)| {
            let mut ways: Vec<String> = field(sdl)
                .and_then(|value| binding(&pad.device, &value, None))
                .into_iter()
                .collect();
            let stick = match sdl {
                "dpup" => Some(("lefty", "Lo")),
                "dpdown" => Some(("lefty", "Hi")),
                "dpleft" => Some(("leftx", "Lo")),
                "dpright" => Some(("leftx", "Hi")),
                _ => None,
            };
            if let Some((axis, half)) = stick {
                ways.extend(field(axis).and_then(|value| binding(&pad.device, &value, Some(half))));
            }
            (input, ways)
        })
        .collect()
}

/// A saves folder as ares writes one.
fn saves_path(saves: &Path) -> String {
    format!("{}/", saves.to_string_lossy().replace('\\', "/").trim_end_matches('/'))
}

/// `value` when ares has it, the first of its `values` otherwise.
fn known<'a>(value: &'a str, values: &[&'a str]) -> &'a str {
    if values.contains(&value) { value } else { values[0] }
}

/// Writes ares's settings file. Mango's settings go over those that are there, and what it has none for (a shader, the
/// sound card) stays as the player or ares left it (EMU-10).
pub fn write_settings(path: &Path, mango: &str) -> Result<(), String> {
    let there = crate::own_files::read_settings(path)?;
    crate::config::write_atomic(path, over(mango, &there).as_bytes())
}

/// The settings `mango` in `theirs`: a section a line, its settings under it, two spaces in, and theirs further in.
fn over(mango: &str, theirs: &str) -> String {
    type Section = (String, Vec<(String, String)>);
    let sections = |text: &str| {
        let mut all: Vec<Section> = Vec::new();
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let deep = line.len() - line.trim_start_matches(' ').len();
            let name = line.trim().split(':').next().unwrap_or_default().to_string();
            match (deep, all.last_mut()) {
                (0, _) => all.push((line.trim_end().to_string(), Vec::new())),
                (2, Some((_, settings))) => settings.push((name, line.to_string())),
                // What a setting holds goes with it
                (_, Some((_, settings))) => {
                    if let Some((_, text)) = settings.last_mut() {
                        *text = format!("{text}\n{line}");
                    }
                }
                (_, None) => {}
            }
        }
        all
    };
    let mut merged = sections(theirs);
    // Each way of playing sound has its own names for the speakers: another one starts on those of Windows
    let way = |all: &[Section]| {
        let (_, audio) = all.iter().find(|(name, _)| name == "Audio")?;
        audio.iter().find(|(name, _)| name == "Driver").map(|(_, line)| line.trim().to_string())
    };
    if way(&merged) != way(&sections(mango)) {
        merged.iter_mut().filter(|(name, _)| name == "Audio").for_each(|(_, audio)| audio.retain(|(name, _)| name != "Device"));
    }
    for (section, settings) in sections(mango) {
        let at = merged.iter().position(|(name, _)| *name == section).unwrap_or_else(|| {
            merged.push((section, Vec::new()));
            merged.len() - 1
        });
        for (name, line) in settings {
            match merged[at].1.iter_mut().find(|(known, _)| *known == name) {
                Some((_, there)) => *there = line,
                None => merged[at].1.push((name, line)),
            }
        }
    }
    let lines = merged.into_iter().flat_map(|(section, settings)| std::iter::once(section).chain(settings.into_iter().map(|(_, line)| line)));
    lines.map(|line| line + "\n").collect()
}

/// ares's settings for one game: the controllers by their place (the first one also on the
/// keyboard), the Home or Guide button and Escape to quit, the game's own saves folder, and all
/// video, audio, boot, and general tuning from Mango.
pub fn settings_with_options(
    pads: &[Pad],
    saves: &Path,
    cfg: &AresSettings,
    display: &Display,
) -> String {
    let saves = saves_path(saves);
    let vsync = match cfg.vsync.as_str() {
        "on" => true,
        "off" => false,
        _ => display.vsync,
    };
    let video_driver = known(&cfg.video_driver, &["OpenGL 3.2", "OpenGL 4.6", "Direct3D 9.0"]);
    let output = known(&cfg.output, &["Scale", "Integer", "Stretch"]);
    let aspect = known(&cfg.aspect_correction, &["Standard", "None", "Anamorphic"]);
    let audio_driver = known(&cfg.audio_driver, &["WASAPI", "DirectSound 7.0"]);
    let prefer = match cfg.region_prefer.as_str() {
        "NTSC-J" => "NTSC-J",
        "PAL" => "PAL",
        _ => "NTSC-U",
    };
    let b = |v: bool| if v { "true" } else { "false" };
    let lum = f64::from(cfg.luminance.clamp(50, 100)) / 100.0;
    let sat = f64::from(cfg.saturation.min(200)) / 100.0;
    let gam = f64::from(cfg.gamma.clamp(100, 200)) / 100.0;
    let vol = f64::from(cfg.audio_volume.min(200)) / 100.0;
    // ares v148 exposes discrete latencies in 20 ms steps (0, 20, 40, 60, 80, 100) for WASAPI/DirectSound
    let lat = ((cfg.audio_latency.min(100) + 10) / 20) * 20;

    let mut text = String::new();
    text.push_str("Input\n  Driver: SDL\n  Defocus: Allow\n");
    text.push_str(&format!(
        "General\n  AutoSaveMemory: true\n  NoFilePrompt: true\n  RunAhead: {}\n  Rewind: {}\n",
        b(cfg.run_ahead),
        b(cfg.rewind),
    ));
    text.push_str(&format!("Paths\n  Saves: {saves}\n"));
    text.push_str(&format!(
        "Video\n  Driver: {video_driver}\n  Blocking: {}\n  Output: {output}\n  AspectCorrectionMode: {aspect}\n  ColorEmulation: {}\n  InterframeBlending: {}\n  Overscan: {}\n  ColorBleed: {}\n  DeepBlackBoost: {}\n  PixelAccuracy: {}\n  Luminance: {lum:.2}\n  Saturation: {sat:.2}\n  Gamma: {gam:.2}\n",
        b(vsync),
        b(cfg.color_emulation),
        b(cfg.interframe_blending),
        b(cfg.overscan),
        b(cfg.color_bleed),
        b(cfg.deep_black_boost),
        b(cfg.pixel_accuracy),
    ));
    text.push_str(&format!(
        "Audio\n  Driver: {audio_driver}\n  Latency: {lat}\n  Volume: {vol:.2}\n"
    ));
    text.push_str(&format!("Boot\n  Prefer: {prefer}\n"));
    for player in 0..PLAYERS {
        text.push_str(&format!("VirtualPad{}\n", player + 1));
        let bound = pads.get(player).map(pad_bindings).unwrap_or_default();
        for (i, &(input, _, key)) in BUTTONS.iter().enumerate() {
            let mut ways = bound.get(i).map(|(_, ways)| ways.clone()).unwrap_or_default();
            if player == 0 {
                ways.push(format!("{KEYBOARD}/{key}"));
            }
            ways.truncate(3);
            text.push_str(&format!("  {input}: {}\n", ways.join(";")));
        }
    }
    let mut quit: Vec<String> = pads
        .iter()
        .take(PLAYERS)
        .filter_map(|pad| {
            pad_field(pad, "guide").and_then(|value| binding(&pad.device, &value, None))
        })
        .take(2)
        .collect();
    quit.push(format!("{KEYBOARD}/{KEY_ESCAPE}"));
    text.push_str(&format!("Hotkey\n  QuitEmulator: {}\n", quit.join(";")));
    text
}

/// Default settings helper kept for backward-compatible tests.
#[cfg(test)]
pub fn settings(pads: &[Pad], saves: &Path) -> String {
    let display = Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: None };
    settings_with_options(pads, saves, &AresSettings::default(), &display)
}

fn pad_field(pad: &Pad, name: &str) -> Option<String> {
    pad.mapping
        .split(',')
        .filter_map(|f| f.split_once(':'))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

/// The command line of one game: straight in full screen without ares's menus, or in a window.
/// Full screen is a borderless window: in exclusive full screen, ares ignores the request to close
/// that Mango's Stop sends, and the game was killed after 15 s, with what it had not saved.
/// The settings file is every game's: started by a shortcut, a game saved in the folder of the
/// last one Mango had started. It brings its own saves folder, and its console (`system_of`).
pub fn launch_args(system: &str, rom: &str, settings: &Path, saves: &Path, fullscreen: bool) -> Vec<String> {
    let mut args = if fullscreen {
        vec!["--kiosk".to_string(), "--pseudofullscreen".to_string()]
    } else {
        vec!["--no-file-prompt".to_string()]
    };
    args.extend([
        "--system".to_string(),
        system.to_string(),
        "--settings-file".to_string(),
        settings.to_string_lossy().into_owned(),
        "--setting".to_string(),
        format!("Paths/Saves={}", saves_path(saves)),
        rom.to_string(),
    ]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    /// N-3: a ROM renamed, or out of its archive, finds its saves again.
    #[test]
    fn the_saves_of_a_game_take_the_name_of_its_rom() {
        let dir = std::env::temp_dir().join(format!("mango-ares-saves-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = || {
            let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        name_saves_after(&dir, Path::new("roms/Dr. Mario.nes"));
        assert!(there().is_empty(), "a game never played");
        std::fs::write(dir.join("Dr. Mario (USA).sav"), b"save").unwrap();
        std::fs::write(dir.join("Dr. Mario (USA).rtc"), b"clock").unwrap();
        name_saves_after(&dir, Path::new("roms/Dr. Mario.nes"));
        assert_eq!(there(), ["Dr. Mario.rtc", "Dr. Mario.sav"]);
        assert_eq!(std::fs::read(dir.join("Dr. Mario.sav")).unwrap(), b"save");
        // Another game's there too: which is which cannot be told
        std::fs::write(dir.join("Zelda.sav"), b"other").unwrap();
        name_saves_after(&dir, Path::new("roms/Mario.nes"));
        assert_eq!(there(), ["Dr. Mario.rtc", "Dr. Mario.sav", "Zelda.sav"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Switch Pro Controller as SDL 3 lays it out through HIDAPI.
    const SWITCH_PRO: &str = "a:b0,b:b1,back:b4,dpdown:b12,dpleft:b13,dpright:b14,dpup:b11,guide:b5,leftshoulder:b9,leftstick:b7,lefttrigger:a4,leftx:a0,lefty:a1,misc1:b15,rightshoulder:b10,rightstick:b8,righttrigger:a5,rightx:a2,righty:a3,start:b6,x:b2,y:b3";
    /// A controller whose D-pad is a hat.
    const HAT_PAD: &str = "a:b0,b:b1,x:b2,y:b3,back:b6,start:b7,guide:b8,leftshoulder:b4,rightshoulder:b5,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1~";

    fn line<'a>(text: &'a str, section: &str, key: &str) -> &'a str {
        let start = text.find(&format!("{section}\n")).unwrap();
        text[start..]
            .lines()
            .find_map(|l| l.trim_start().strip_prefix(&format!("{key}: ")))
            .unwrap()
    }

    #[test]
    fn the_buttons_go_by_their_place() {
        let pad = Pad { device: "0300abcd/0".into(), mapping: SWITCH_PRO.into() };
        let text = settings(&[pad], Path::new(r"C:\Mango\engines\ares\saves\snes-1"));
        // The bottom button (B on a Switch controller) is the SNES B, the right one its A
        assert_eq!(line(&text, "VirtualPad1", "A..South"), "0300abcd/0/3/0;0x1/0/60");
        assert_eq!(line(&text, "VirtualPad1", "B..East"), "0300abcd/0/3/1;0x1/0/58");
        assert_eq!(line(&text, "VirtualPad1", "L-Bumper"), "0300abcd/0/3/9;0x1/0/51");
        // The D-pad, and the left stick
        assert_eq!(line(&text, "VirtualPad1", "Pad.Up"), "0300abcd/0/3/11;0300abcd/0/0/1/Lo;0x1/0/86");
        assert_eq!(line(&text, "VirtualPad1", "Pad.Right"), "0300abcd/0/3/14;0300abcd/0/0/0/Hi;0x1/0/89");
        // Home quits, Escape too
        assert_eq!(line(&text, "Hotkey", "QuitEmulator"), "0300abcd/0/3/5;0x1/0/0");
        assert_eq!(line(&text, "Paths", "Saves"), "C:/Mango/engines/ares/saves/snes-1/");
        assert_eq!(line(&text, "Input", "Driver"), "SDL");
    }

    #[test]
    fn a_hat_and_a_second_player() {
        let pads = [
            Pad { device: "03001111/0".into(), mapping: HAT_PAD.into() },
            Pad { device: "03001111/1".into(), mapping: HAT_PAD.into() },
        ];
        let text = settings(&pads, Path::new("C:/saves"));
        // Its stick's vertical axis is read the other way round
        assert_eq!(line(&text, "VirtualPad1", "Pad.Up"), "03001111/0/1/1/Lo;03001111/0/0/1/Hi;0x1/0/86");
        assert_eq!(line(&text, "VirtualPad1", "Pad.Left"), "03001111/0/1/0/Lo;03001111/0/0/0/Lo;0x1/0/88");
        // The second controller is the second player, without the keyboard
        assert_eq!(line(&text, "VirtualPad2", "A..South"), "03001111/1/3/0");
        assert_eq!(line(&text, "VirtualPad2", "Pad.Down"), "03001111/1/1/1/Hi;03001111/1/0/1/Lo");
        assert_eq!(line(&text, "Hotkey", "QuitEmulator"), "03001111/0/3/8;03001111/1/3/8;0x1/0/0");
    }

    #[test]
    fn without_a_controller_the_keyboard_plays() {
        let text = settings(&[], Path::new("C:/saves"));
        assert_eq!(line(&text, "VirtualPad1", "Start"), "0x1/0/91");
        assert_eq!(line(&text, "VirtualPad2", "Start"), "");
        assert_eq!(line(&text, "Hotkey", "QuitEmulator"), "0x1/0/0");
        // A controller SDL has no layout for is left out
        let unknown = Pad { device: "0300ffff/0".into(), mapping: String::new() };
        assert_eq!(line(&settings(&[unknown], Path::new("C:/saves")), "VirtualPad1", "A..South"), "0x1/0/60");
    }

    #[test]
    fn a_game_starts_in_full_screen_without_ares_menus() {
        let (settings, saves) = (Path::new(r"C:\ares\settings.bml"), Path::new(r"C:\ares\saves\snes-1"));
        let args = launch_args(system_of("SNES"), r"F:\SNES\Super Metroid.zip", settings, saves, true);
        assert_eq!(
            args,
            [
                "--kiosk", "--pseudofullscreen", "--system", "Super Famicom", "--settings-file", r"C:\ares\settings.bml",
                "--setting", "Paths/Saves=C:/ares/saves/snes-1/", r"F:\SNES\Super Metroid.zip"
            ]
        );
        assert_eq!(launch_args(system_of("SNES"), "rom.sfc", settings, saves, false)[0], "--no-file-prompt");
    }

    #[test]
    fn an_nes_game_is_played_by_ares_famicom() {
        let (settings, saves) = (Path::new(r"C:\ares\settings.bml"), Path::new(r"C:\ares\saves\nes-1"));
        let args = launch_args(system_of("NES"), r"F:\NES\Duck Hunt (World).nes", settings, saves, true);
        assert_eq!(&args[2..4], ["--system", "Famicom"]);
        assert_eq!(args.last().unwrap(), r"F:\NES\Duck Hunt (World).nes");
    }

    #[test]
    fn ares_video_audio_boot_and_general_settings_are_written() {
        let cfg = AresSettings {
            fullscreen: "off".into(),
            video_driver: "Direct3D 9.0".into(),
            vsync: "off".into(),
            output: "Stretch".into(),
            aspect_correction: "None".into(),
            color_emulation: false,
            interframe_blending: false,
            overscan: false,
            color_bleed: true,
            deep_black_boost: true,
            pixel_accuracy: true,
            luminance: 85,
            saturation: 125,
            gamma: 120,
            run_ahead: true,
            rewind: true,
            audio_driver: "WASAPI".into(),
            audio_volume: 75,
            audio_latency: 40,
            region_prefer: "PAL".into(),
        };
        let display = Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: None };
        let text = settings_with_options(&[], Path::new("C:/saves"), &cfg, &display);
        assert_eq!(line(&text, "Video", "Driver"), "Direct3D 9.0");
        assert_eq!(line(&text, "Video", "Blocking"), "false");
        assert_eq!(line(&text, "Video", "Output"), "Stretch");
        assert_eq!(line(&text, "Video", "AspectCorrectionMode"), "None");
        assert_eq!(line(&text, "Video", "ColorEmulation"), "false");
        assert_eq!(line(&text, "Video", "InterframeBlending"), "false");
        assert_eq!(line(&text, "Video", "Overscan"), "false");
        assert_eq!(line(&text, "Video", "ColorBleed"), "true");
        assert_eq!(line(&text, "Video", "DeepBlackBoost"), "true");
        assert_eq!(line(&text, "Video", "PixelAccuracy"), "true");
        assert_eq!(line(&text, "Video", "Luminance"), "0.85");
        assert_eq!(line(&text, "Video", "Saturation"), "1.25");
        assert_eq!(line(&text, "Video", "Gamma"), "1.20");
        assert_eq!(line(&text, "General", "RunAhead"), "true");
        assert_eq!(line(&text, "General", "Rewind"), "true");
        assert_eq!(line(&text, "Audio", "Driver"), "WASAPI");
        assert_eq!(line(&text, "Audio", "Latency"), "40");
        assert_eq!(line(&text, "Audio", "Volume"), "0.75");
        assert_eq!(line(&text, "Boot", "Prefer"), "PAL");
        assert!(!is_fullscreen(&cfg, &display));
    }

    #[test]
    fn ares_is_told_nothing_it_does_not_know() {
        // EMU-01: names read in ares.exe v148; `GDI` drew nothing, and `XAudio2` opened no sound
        let written = |video: &str, output: &str, aspect: &str, audio: &str| {
            // As its settings are read from config.json
            let own = serde_json::json!({ "video_driver": video, "output": output, "aspect_correction": aspect, "audio_driver": audio });
            let cfg: AresSettings = serde_json::from_value(own).unwrap();
            let display = Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: None };
            let text = settings_with_options(&[], Path::new("C:/saves"), &cfg, &display);
            [("Video", "Driver"), ("Video", "Output"), ("Video", "AspectCorrectionMode"), ("Audio", "Driver")].map(|(section, name)| line(&text, section, name).to_string())
        };
        assert_eq!(written("GDI", "Center", "Pixel", "XAudio2"), ["OpenGL 3.2", "Integer", "None", "WASAPI"]);
        assert_eq!(written("OpenGL 4.6", "Integer", "Anamorphic", "DirectSound 7.0"), ["OpenGL 4.6", "Integer", "Anamorphic", "DirectSound 7.0"]);
        assert_eq!(written("a later one", "", "", ""), ["OpenGL 3.2", "Scale", "Standard", "WASAPI"]);
    }

    #[test]
    fn what_mango_has_no_setting_for_stays_in_ares() {
        // EMU-10: a shader and the sound card picked in ares were gone at the next game
        let theirs = "Input\n  Driver: XInput\nVideo\n  Driver: OpenGL 3.2\n  Shader: crt/crt-royale.slangp\n    Strength: 2\n  Output: Stretch\nAudio\n  Driver: WASAPI\n  Device: Headphones\n\nNintendo64\n  ExpansionPak: false\n";
        let mango = "Input\n  Driver: SDL\nVideo\n  Output: Scale\n  Gamma: 1.00\nAudio\n  Driver: WASAPI\nBoot\n  Prefer: PAL\n";
        let merged = over(mango, theirs);
        assert_eq!(
            merged,
            "Input\n  Driver: SDL\nVideo\n  Driver: OpenGL 3.2\n  Shader: crt/crt-royale.slangp\n    Strength: 2\n  Output: Scale\n  Gamma: 1.00\nAudio\n  Driver: WASAPI\n  Device: Headphones\nNintendo64\n  ExpansionPak: false\nBoot\n  Prefer: PAL\n"
        );
        // The speakers of another way of playing sound say nothing to this one
        assert!(!over(&mango.replace("WASAPI", "DirectSound 7.0"), theirs).contains("Headphones"));
        assert_eq!(over(mango, &merged), merged);
        assert_eq!(over(mango, ""), mango);
    }
}
