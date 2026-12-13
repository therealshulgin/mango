//! ares, the SNES engine (ISC): its settings, written by Mango before each game, and its command
//! line. ares reads the controllers by their place, as Mango does: on any controller the bottom
//! button is the SNES B, the right one its A.

use super::sdl::Pad;
use std::path::{Path, PathBuf};

/// The settings file Mango writes before each game, next to ares's exe.
pub fn settings_path(engine_dir: &Path) -> PathBuf {
    engine_dir.join("settings.bml")
}

/// One game's own saves folder: ares puts a "Super Famicom" folder in it.
pub fn saves_dir(engine_dir: &Path, game_id: &str) -> PathBuf {
    engine_dir.join("saves").join(game_id)
}

/// ares's name for the console.
pub const SYSTEM: &str = "Super Famicom";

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

/// ares's settings for one game: the controllers by their place (the first one also on the
/// keyboard), the Home or Guide button and Escape to quit, and the game's own saves folder.
pub fn settings(pads: &[Pad], saves: &Path) -> String {
    let saves = saves_path(saves);
    let mut text = String::new();
    text.push_str("Input\n  Driver: SDL\n  Defocus: Allow\n");
    text.push_str("General\n  AutoSaveMemory: true\n");
    text.push_str(&format!("Paths\n  Saves: {saves}\n"));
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
/// last one Mango had started. It brings its own saves folder.
pub fn launch_args(rom: &str, settings: &Path, saves: &Path, fullscreen: bool) -> Vec<String> {
    let mut args = if fullscreen {
        vec!["--kiosk".to_string(), "--pseudofullscreen".to_string()]
    } else {
        vec!["--no-file-prompt".to_string()]
    };
    args.extend([
        "--system".to_string(),
        SYSTEM.to_string(),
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
        let args = launch_args(r"F:\SNES\Super Metroid.zip", settings, saves, true);
        assert_eq!(
            args,
            [
                "--kiosk", "--pseudofullscreen", "--system", "Super Famicom", "--settings-file", r"C:\ares\settings.bml",
                "--setting", "Paths/Saves=C:/ares/saves/snes-1/", r"F:\SNES\Super Metroid.zip"
            ]
        );
        assert_eq!(launch_args("rom.sfc", settings, saves, false)[0], "--no-file-prompt");
    }
}
