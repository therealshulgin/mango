//! The controllers plugged in, given to the players by the place of their buttons.

use super::*;

/// Zeroes bytes 2 and 3 (chars 4..8) of a 32-hex SDL GUID, matching `SDLDriver::GetGUID` in
/// Lichii & Eden (`memset(data + 2, 0, 2)`).
pub fn zero_sdl_guid_crc(guid: &str) -> Option<String> {
    let clean = guid.trim().to_ascii_lowercase();
    if clean.len() != 32 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("{}0000{}", &clean[..4], &clean[8..]))
}

pub(super) fn pad_field<'a>(mapping: &'a str, name: &str) -> Option<&'a str> {
    mapping
        .split(',')
        .filter_map(|f| f.split_once(':'))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim())
}

/// Translates one SDL gamepad mapping token (`b1`, `h0.1`, `a4`, `+a4`) into a Lichii/Eden
/// `engine:sdl` ParamPackage string.
pub(super) fn sdl_token_to_param(guid: &str, port: usize, token: &str) -> Option<String> {
    let token = token.trim().trim_end_matches('~');
    if let Some(btn) = token.strip_prefix('b') {
        let idx: u32 = btn.parse().ok()?;
        return Some(format!("engine:sdl,button:{idx},port:{port},guid:{guid}"));
    }
    if let Some(hat) = token.strip_prefix('h') {
        let (h, mask) = hat.split_once('.')?;
        let h: u32 = h.parse().ok()?;
        let dir = match mask {
            "1" => "up",
            "2" => "right",
            "4" => "down",
            "8" => "left",
            _ => return None,
        };
        return Some(format!(
            "engine:sdl,direction:{dir},port:{port},guid:{guid},hat:{h}"
        ));
    }
    let (invert, rest) = match token.as_bytes().first()? {
        b'-' => ("-", &token[1..]),
        b'+' => ("+", &token[1..]),
        _ => ("+", token),
    };
    let axis: u32 = rest.strip_prefix('a')?.parse().ok()?;
    Some(format!(
        "engine:sdl,invert:{invert},port:{port},guid:{guid},axis:{axis},threshold:0.500000"
    ))
}

pub(super) fn sdl_axis_index(token: &str) -> Option<(u32, &'static str)> {
    let inverted = token.ends_with('~');
    let clean = token.trim().trim_end_matches('~').trim_start_matches(['+', '-']);
    let idx: u32 = clean.strip_prefix('a')?.parse().ok()?;
    Some((idx, if inverted { "-" } else { "+" }))
}

/// The controllers to bind when ares's SDL 3 cannot be asked: Nintendo and Sony ones by the identifier SDL 2
/// gives them, and Xbox ones (XInput) by the one `xbox` makes of what Windows says of them, with the layout SDL
/// gives XInput. Before, an Xbox controller was bound to nothing and the game answered the keyboard alone.
pub(super) fn without_probe(plugged: &[Controller], xbox: impl Fn(u32) -> Option<String>) -> Vec<(String, Option<String>)> {
    controllers::identified(plugged)
        .into_iter()
        .take(4)
        .filter_map(|id| match id {
            Identified::Sdl { guid, .. } => Some((guid, None)),
            Identified::Xbox(number) => xbox(number).map(|guid| (guid, Some(controllers::XINPUT_MAPPING.to_string()))),
        })
        .collect()
}

// Nintendo positional mapping: Switch A = East (SDL `b`), Switch B = South (SDL `a`),
// Switch X = North (SDL `y`), Switch Y = West (SDL `x`)
const BUTTON_MAP: [(&str, &str); 22] = [
    ("button_a", "b"),
    ("button_b", "a"),
    ("button_x", "y"),
    ("button_y", "x"),
    ("button_lstick", "leftstick"),
    ("button_rstick", "rightstick"),
    ("button_l", "leftshoulder"),
    ("button_r", "rightshoulder"),
    ("button_zl", "lefttrigger"),
    ("button_zr", "righttrigger"),
    ("button_plus", "start"),
    ("button_minus", "back"),
    ("button_dleft", "dpleft"),
    ("button_dup", "dpup"),
    ("button_dright", "dpright"),
    ("button_ddown", "dpdown"),
    ("button_slleft", "leftshoulder"),
    ("button_srleft", "rightshoulder"),
    ("button_home", "guide"),
    ("button_screenshot", "misc1"),
    ("button_slright", "leftshoulder"),
    ("button_srright", "rightshoulder"),
];

/// With no controller plugged in, the first player is on the keyboard again. The buttons of one that is gone were left
/// in its place, and the game answered nothing (EMU-08). What the player gave to anything else stays.
fn give_back_the_keyboard(ini: &mut QtIni) {
    let buttons = BUTTON_MAP.iter().map(|(name, _)| *name);
    for name in buttons.chain(["lstick", "rstick", "motionleft", "motionright"]) {
        let key = format!("player_0_{name}");
        if ini.get("Controls", &key).is_some_and(|way| way.contains("engine:sdl")) {
            ini.set_raw("Controls", &format!("{key}\\default"), "true");
        }
    }
}

/// Writes `[Controls]` global settings and auto-configures `player_0..3` from SDL3 pads or Windows
/// HID controllers, the keyboard when there is none.
/// `sdl2`: the emulator is built with SDL 2 (Eden v0.2.1), which numbers the buttons of the
/// controllers it drives itself otherwise than SDL 3 (Lichii).
pub fn write_controls(
    ini: &mut QtIni,
    plugged: &[Controller],
    sdl_pads: &[Pad],
    docked_mode: bool,
    vibration_enabled: bool,
    motion_enabled: bool,
    sdl2: bool,
) {
    ini.set_global("Controls", "vibration_enabled", bool_str(vibration_enabled));
    ini.set_global("Controls", "motion_enabled", bool_str(motion_enabled));
    ini.set_global("Controls", "controller_navigation", "true");
    // Always use Pro Controller (0) for Player 0; Handheld (4) forces docked mode OFF in Switch emulators
    let _ = docked_mode;
    ini.set_global("Controls", "player_0_type", "0");
    ini.set_global("Controls", "player_0_connected", "true");

    // Prefer live SDL3 probe mappings (exact joystick indices + covers Xbox, Switch Pro, DualSense)
    let mut configured: Vec<(String, usize, Option<String>)> = Vec::new();
    let mut guid_counts: HashMap<String, usize> = HashMap::new();

    if !sdl_pads.is_empty() {
        for pad in sdl_pads.iter().take(4) {
            let raw_guid = pad.device.split('/').next().unwrap_or("");
            if let Some(guid) = zero_sdl_guid_crc(raw_guid) {
                let port = *guid_counts.get(&guid).unwrap_or(&0);
                guid_counts.insert(guid.clone(), port + 1);
                let map = (!pad.mapping.is_empty()).then(|| pad.mapping.clone());
                configured.push((guid, port, map));
            }
        }
    } else {
        // Without ares's probe (the SNES off): Nintendo and Sony pads by their SDL 2 GUID, Xbox ones by
        // what Windows says of them
        for (guid, mapping) in without_probe(plugged, controllers::xbox_sdl_guid) {
            if let Some(zeroed) = zero_sdl_guid_crc(&guid) {
                let port = *guid_counts.get(&zeroed).unwrap_or(&0);
                guid_counts.insert(zeroed.clone(), port + 1);
                configured.push((zeroed, port, mapping));
            }
        }
    }

    // Standard HIDAPI layout fallback (Switch Pro / DualSense / standard gamepad)
    const FALLBACK_MAPPING: &str = "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b11";
    // The same controllers under SDL 2: no hat, the cross on buttons 11 to 14 and Capture on 15
    // (SDL_hidapi_switch.c, SDL_gamecontroller.c: SDL_CreateMappingForHIDAPIController, 2.30)
    const SDL2_HIDAPI_MAPPING: &str = "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:b11,dpdown:b12,dpleft:b13,dpright:b14,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b15";

    if configured.is_empty() {
        give_back_the_keyboard(ini);
    }
    for (player, (guid, port, mapping_opt)) in configured.iter().enumerate() {
        let prefix = format!("player_{player}_");
        // A controller SDL drives itself (HIDAPI) has `h` as byte 14 of its identifier: SDL 3's
        // mapping, probed with ares, is not SDL 2's for it
        let hidapi = guid.get(28..30) == Some("68");
        let mapping = match sdl2 && hidapi {
            true => SDL2_HIDAPI_MAPPING,
            false => mapping_opt.as_deref().unwrap_or(FALLBACK_MAPPING),
        };
        ini.set_global("Controls", &format!("{prefix}connected"), "true");
        ini.set_global("Controls", &format!("{prefix}type"), "0");
        ini.set_global(
            "Controls",
            &format!("{prefix}vibration_enabled"),
            bool_str(vibration_enabled),
        );

        for (ini_btn, sdl_name) in BUTTON_MAP {
            let token = pad_field(mapping, sdl_name)
                .or_else(|| pad_field(FALLBACK_MAPPING, sdl_name));
            if let Some(param) = token.and_then(|t| sdl_token_to_param(guid, *port, t)) {
                ini.set_global("Controls", &format!("{prefix}{ini_btn}"), &param);
            }
        }

        let (lx, lix) = pad_field(mapping, "leftx")
            .and_then(sdl_axis_index)
            .unwrap_or((0, "+"));
        let (ly, liy) = pad_field(mapping, "lefty")
            .and_then(sdl_axis_index)
            .unwrap_or((1, "+"));
        let (rx, rix) = pad_field(mapping, "rightx")
            .and_then(sdl_axis_index)
            .unwrap_or((2, "+"));
        let (ry, riy) = pad_field(mapping, "righty")
            .and_then(sdl_axis_index)
            .unwrap_or((3, "+"));

        let lstick = format!(
            "engine:sdl,axis_x:{lx},axis_y:{ly},invert_x:{lix},invert_y:{liy},deadzone:0.150000,range:0.950000,port:{port},guid:{guid}"
        );
        let rstick = format!(
            "engine:sdl,axis_x:{rx},axis_y:{ry},invert_x:{rix},invert_y:{riy},deadzone:0.150000,range:0.950000,port:{port},guid:{guid}"
        );
        ini.set_global("Controls", &format!("{prefix}lstick"), &lstick);
        ini.set_global("Controls", &format!("{prefix}rstick"), &rstick);

        let motion = format!("engine:sdl,motion:0,port:{port},guid:{guid}");
        ini.set_global("Controls", &format!("{prefix}motionleft"), &motion);
        ini.set_global("Controls", &format!("{prefix}motionright"), &motion);
    }

    // Disconnect unused players 1..3 cleanly
    for player in configured.len()..4 {
        if player > 0 {
            ini.set_global("Controls", &format!("player_{player}_connected"), "false");
        }
    }
}

