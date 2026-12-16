//! Shared INI, keys/firmware sync, title lookup, and SDL controller configuration for Switch 1
//! (Eden) and Switch 2 (Lichii).
//!
//! Both Eden v0.2.1 and Lichii build-650 share the yuzu/CSimpleIniA `qt-config.ini` format:
//! - No spaces around `=` (`key=value`).
//! - Spaces in section/key names are `%20`-encoded (`[Data%20Storage]`).
//! - EVERY setting MUST carry `<key>\default=false` alongside `<key>=<value>`, otherwise the
//!   emulator ignores the value and resets it to its C++ default.
//! - Per-game configs live in `<user>/config/custom/<16-HEX-UPPER>.ini` and require all three
//!   lines: `<key>\use_global=false`, `<key>\default=false`, and `<key>=<value>`.

use super::controllers::{self, Controller, Identified};
use super::sdl::Pad;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Special characters that cause CSimpleIniA / `Config::AdjustOutputString` to quote a value.
const SPECIAL_CHARS: &[char] = &[
    '!', '#', '$', '%', '^', '&', '*', '|', ';', '\'', '"', ',', '<', '>', '?', '`', '~', '=',
];

/// Wraps `value` in double quotes when it contains any special character, stripping line breaks
/// and escaping embedded double quotes so untrusted paths cannot inject INI keys or sections.
pub fn format_ini_value(value: &str) -> String {
    let stripped: String = value
        .chars()
        .filter(|&c| !matches!(c, '\r' | '\n' | '\0'))
        .collect();
    let normalized = stripped.replace('\\', "/");
    if normalized.chars().any(|c| SPECIAL_CHARS.contains(&c)) {
        let escaped = normalized.replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        normalized
    }
}

/// Section-preserving Qt/CSimpleIniA editor for `qt-config.ini` and `custom/<TID>.ini`.
#[derive(Debug, Clone, Default)]
pub struct QtIni {
    /// Ordered sections: `(section_name, lines)`. `section_name == ""` holds preamble lines.
    sections: Vec<(String, Vec<String>)>,
}

impl QtIni {
    pub fn parse(text: &str) -> Self {
        let mut sections: Vec<(String, Vec<String>)> = Vec::new();
        let mut current = String::new();
        let mut lines: Vec<String> = Vec::new();

        for raw_line in text.lines() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
                if !current.is_empty() || !lines.is_empty() {
                    sections.push((current, lines));
                }
                current = trimmed[1..trimmed.len() - 1].to_string();
                lines = Vec::new();
            } else {
                lines.push(raw_line.trim_end_matches('\r').to_string());
            }
        }
        if !current.is_empty() || !lines.is_empty() {
            sections.push((current, lines));
        }
        Self { sections }
    }

    pub fn load_or_empty(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    /// Sets a single raw `key=value` inside `[section]` without touching `\default`.
    pub fn set_raw(&mut self, section: &str, key: &str, value: &str) {
        let formatted = format_ini_value(value);
        let new_line = format!("{key}={formatted}");
        let lines = self.section_lines_mut(section);
        let mut replaced = false;
        for line in lines.iter_mut() {
            if let Some((k, _)) = line.split_once('=') {
                if k.trim() == key {
                    *line = new_line.clone();
                    replaced = true;
                    break;
                }
            }
        }
        if !replaced {
            // Insert before trailing blank lines inside the section for tidy formatting
            let pos = lines
                .iter()
                .rposition(|l| !l.trim().is_empty())
                .map_or(0, |i| i + 1);
            lines.insert(pos, new_line);
        }
    }

    /// Sets a global setting: writes `<key>\default=false` AND `<key>=<value>`.
    pub fn set_global(&mut self, section: &str, key: &str, value: &str) {
        self.set_raw(section, &format!("{key}\\default"), "false");
        self.set_raw(section, key, value);
    }

    /// Sets a per-game override in `custom/<TITLEID>.ini`: writes `use_global=false`,
    /// `default=false`, and `<key>=<value>`.
    #[cfg(test)]
    pub fn set_custom(&mut self, section: &str, key: &str, value: &str) {
        self.set_raw(section, &format!("{key}\\use_global"), "false");
        self.set_raw(section, &format!("{key}\\default"), "false");
        self.set_raw(section, key, value);
    }

    /// Reads the raw string value for `(section, key)` (stripping optional surrounding quotes).
    pub fn get(&self, section: &str, key: &str) -> Option<String> {
        let (_, lines) = self.sections.iter().find(|(s, _)| s == section)?;
        for line in lines {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    let v = v.trim();
                    let unquoted = v
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(v);
                    return Some(unquoted.to_string());
                }
            }
        }
        None
    }

    fn section_lines_mut(&mut self, section: &str) -> &mut Vec<String> {
        if let Some(pos) = self.sections.iter().position(|(s, _)| s == section) {
            return &mut self.sections[pos].1;
        }
        self.sections.push((section.to_string(), Vec::new()));
        &mut self.sections.last_mut().expect("just pushed").1
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for (idx, (section, lines)) in self.sections.iter().enumerate() {
            if !section.is_empty() {
                if idx > 0 && !out.ends_with("\n\n") {
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                    out.push('\n');
                }
                out.push('[');
                out.push_str(section);
                out.push_str("]\n");
            }
            // Trim trailing empty lines so sections stay cleanly separated
            let end = lines
                .iter()
                .rposition(|l| !l.trim().is_empty())
                .map_or(0, |i| i + 1);
            for line in &lines[..end] {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }
}

/// Converts UI FSR sharpness percentage (`0..=100`, 100 = sharpest) to Lichii/Eden's inverted
/// `fsr_sharpening_slider` (`0..=200`, 0 = 100% sharp, 200 = 0% sharp).
pub fn fsr_sharpness_to_raw(percent: u8) -> u16 {
    let clamped = u16::from(percent.min(100));
    200 - 2 * clamped
}

pub fn resolution_setup_index(choice: &str, global_res: &str) -> u8 {
    let effective = if choice == "global" {
        match global_res {
            "720p" => "1x",
            "1080p" => "1x",
            "1440p" | "3440x1440" | "5120x1440" => "1.5x",
            "2160p" => "2x",
            _ => "1x",
        }
    } else {
        choice
    };
    match effective {
        "0.25x" => 0,
        "0.5x" => 1,
        "0.75x" => 2,
        "1x" => 3,
        "1.25x" => 4,
        "1.5x" => 5,
        "2x" => 6,
        "3x" => 7,
        "4x" => 8,
        "5x" => 9,
        "6x" => 10,
        _ => 3,
    }
}

pub fn aspect_ratio_index(choice: &str, global_aspect: &str) -> u8 {
    let effective = if choice == "global" {
        match global_aspect {
            "16:9" => "16:9",
            "16:10" => "16:10",
            "21:9" | "32:9" => "21:9",
            "auto" => "stretch",
            _ => "16:9",
        }
    } else {
        choice
    };
    match effective {
        "4:3" => 1,
        "21:9" => 2,
        "16:10" => 3,
        "stretch" => 4,
        _ => 0,
    }
}

pub fn fullscreen_mode_index(choice: &str, global_display: &str) -> u8 {
    let effective = if choice == "global" {
        if global_display == "fullscreen" {
            "exclusive"
        } else {
            "borderless"
        }
    } else {
        choice
    };
    u8::from(effective == "exclusive")
}

pub fn wants_fullscreen(choice: &str, global_display: &str) -> bool {
    match choice {
        "on" => true,
        "off" => false,
        _ => global_display != "windowed",
    }
}

pub fn vsync_mode_index(choice: &str, global_vsync: &str) -> u8 {
    let effective = if choice == "global" {
        match global_vsync {
            "off" => "off",
            "fast" => "mailbox",
            "on" => "fifo",
            _ => "fifo",
        }
    } else {
        choice
    };
    match effective {
        "off" | "immediate" => 0,
        "mailbox" => 1,
        "fifo_relaxed" => 3,
        _ => 2,
    }
}

pub fn anisotropy_index(choice: &str, global_aniso: &str) -> u8 {
    let effective = if choice == "global" {
        match global_aniso {
            "4" => "4x",
            "8" => "8x",
            "16" => "16x",
            _ => "auto",
        }
    } else {
        choice
    };
    match effective {
        "default" => 1,
        "2x" => 2,
        "4x" => 3,
        "8x" => 4,
        "16x" => 5,
        _ => 0,
    }
}

pub fn language_index(choice: &str, global_lang: &str, app_lang: &str) -> u8 {
    let raw = if choice == "global" {
        if global_lang == "game" {
            app_lang
        } else {
            global_lang
        }
    } else {
        choice
    };
    match raw {
        "ja" => 0,
        "en-US" => 1,
        "fr" => 2,
        "de" => 3,
        "it" => 4,
        "es" => 5,
        "zh" => 6,
        "ko" => 7,
        "nl" => 8,
        "pt" => 9,
        "ru" => 10,
        "en-GB" => 12,
        "fr-CA" => 13,
        "pl" => 18,
        "en" => 1,
        _ => match raw.split('-').next().unwrap_or("") {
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
        },
    }
}

pub fn region_index(choice: &str) -> u8 {
    match choice {
        "japan" => 0,
        "usa" => 1,
        "europe" => 2,
        "australia" => 3,
        "china" => 4,
        "korea" => 5,
        "taiwan" => 6,
        _ => 2,
    }
}

pub fn audio_mode_index(choice: &str, global_audio: &str) -> u8 {
    let effective = if choice == "global" {
        match global_audio {
            "stereo" => "stereo",
            "5.1" => "surround",
            _ => "stereo",
        }
    } else {
        choice
    };
    match effective {
        "mono" => 0,
        "surround" => 2,
        _ => 1,
    }
}

pub fn cpu_accuracy_index(choice: &str) -> u8 {
    match choice {
        "accurate" => 1,
        "unsafe" => 2,
        "paranoid" => 3,
        _ => 0,
    }
}

pub fn memory_layout_index(choice: &str) -> u8 {
    match choice {
        "6gb" => 1,
        "8gb" => 2,
        "10gb" => 3,
        "12gb" => 4,
        _ => 0,
    }
}

pub fn dma_accuracy_index(choice: &str) -> u8 {
    match choice {
        "unsafe" => 1,
        "safe" => 2,
        _ => 0,
    }
}

pub fn astc_decode_index(choice: &str) -> u8 {
    match choice {
        "cpu" => 0,
        "cpu_async" => 2,
        _ => 1,
    }
}

pub fn astc_recompression_index(choice: &str) -> u8 {
    match choice {
        "uncompressed" => 0,
        "bc1" => 1,
        _ => 2,
    }
}

pub fn vram_usage_index(choice: &str) -> u8 {
    u8::from(choice == "aggressive")
}

pub fn nvdec_index(choice: &str) -> u8 {
    match choice {
        "off" => 0,
        "cpu" => 1,
        _ => 2,
    }
}

pub fn frame_pacing_index(choice: &str) -> u8 {
    match choice {
        "30" => 1,
        "60" => 2,
        "90" => 3,
        "120" => 4,
        _ => 0,
    }
}

pub fn dyna_state_index(choice: &str) -> u8 {
    match choice {
        "disabled" => 0,
        "eds1" => 1,
        "eds3" => 3,
        _ => 2,
    }
}

pub fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

/// Zeroes bytes 2 and 3 (chars 4..8) of a 32-hex SDL GUID, matching `SDLDriver::GetGUID` in
/// Lichii & Eden (`memset(data + 2, 0, 2)`).
pub fn zero_sdl_guid_crc(guid: &str) -> Option<String> {
    let clean = guid.trim().to_ascii_lowercase();
    if clean.len() != 32 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("{}0000{}", &clean[..4], &clean[8..]))
}

fn pad_field<'a>(mapping: &'a str, name: &str) -> Option<&'a str> {
    mapping
        .split(',')
        .filter_map(|f| f.split_once(':'))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim())
}

/// Translates one SDL gamepad mapping token (`b1`, `h0.1`, `a4`, `+a4`) into a Lichii/Eden
/// `engine:sdl` ParamPackage string.
fn sdl_token_to_param(guid: &str, port: usize, token: &str) -> Option<String> {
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

fn sdl_axis_index(token: &str) -> Option<(u32, &'static str)> {
    let inverted = token.ends_with('~');
    let clean = token.trim().trim_end_matches('~').trim_start_matches(['+', '-']);
    let idx: u32 = clean.strip_prefix('a')?.parse().ok()?;
    Some((idx, if inverted { "-" } else { "+" }))
}

/// Writes `[Controls]` global settings and auto-configures `player_0..3` from SDL3 pads or Windows
/// HID controllers. Preserves existing manual controller bindings when no pad is connected.
pub fn write_controls(
    ini: &mut QtIni,
    plugged: &[Controller],
    sdl_pads: &[Pad],
    docked_mode: bool,
    vibration_enabled: bool,
    motion_enabled: bool,
) {
    ini.set_global("Controls", "vibration_enabled", bool_str(vibration_enabled));
    ini.set_global("Controls", "motion_enabled", bool_str(motion_enabled));
    ini.set_global("Controls", "controller_navigation", "true");
    // Ensure Player 0 is Pro Controller (0) when docked; Handheld (4) forces docked mode OFF!
    let p0_type = if docked_mode { "0" } else { "0" };
    ini.set_global("Controls", "player_0_type", p0_type);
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
        // Pure-Win32 fallback when no SDL3.dll was probed: HID Nintendo/Sony pads via SDL2 GUID
        for id in controllers::identified(plugged).into_iter().take(4) {
            if let Identified::Sdl { guid, .. } = id {
                if let Some(zeroed) = zero_sdl_guid_crc(&guid) {
                    let port = *guid_counts.get(&zeroed).unwrap_or(&0);
                    guid_counts.insert(zeroed.clone(), port + 1);
                    configured.push((zeroed, port, None));
                }
            }
        }
    }

    if configured.is_empty() {
        // Keep any existing user controller bindings untouched; keyboard defaults remain active.
        return;
    }

    // Standard HIDAPI layout fallback (Switch Pro / DualSense / standard gamepad)
    const FALLBACK_MAPPING: &str = "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b11";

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

    for (player, (guid, port, mapping_opt)) in configured.iter().enumerate() {
        let prefix = format!("player_{player}_");
        let mapping = mapping_opt.as_deref().unwrap_or(FALLBACK_MAPPING);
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

/// Checks whether `prod.keys` is present in `<user_dir>/keys/`.
pub fn has_keys(user_dir: &Path) -> bool {
    user_dir.join("keys").join("prod.keys").is_file()
}

/// Folder where Switch decryption keys live (`<user_dir>/keys`).
pub fn keys_dir(user_dir: &Path) -> PathBuf {
    user_dir.join("keys")
}

/// Folder where Switch registered firmware NCAs live (`<user_dir>/nand/system/Contents/registered`).
pub fn firmware_dir(user_dir: &Path) -> PathBuf {
    user_dir
        .join("nand")
        .join("system")
        .join("Contents")
        .join("registered")
}

/// Counts registered firmware entries (`.nca` files or subdirectories) in `<user_dir>/nand/system/Contents/registered/`.
pub fn firmware_count(user_dir: &Path) -> usize {
    fs::read_dir(firmware_dir(user_dir))
        .ok()
        .map(|entries| entries.flatten().count())
        .unwrap_or(0)
}

/// Checks whether at least one firmware `.nca` is registered in `<user_dir>/nand/system/Contents/registered/`.
pub fn has_firmware(user_dir: &Path) -> bool {
    firmware_count(user_dir) > 0
}

/// Parses the `[DisabledAddOns]` Qt array section of a Switch emulator `qt-config.ini`.
pub fn parse_disabled_addons(ini: &QtIni) -> Vec<(u64, Vec<String>)> {
    let size = ini
        .get("DisabledAddOns", "size")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut out = Vec::new();
    for i in 1..=size {
        let Some(tid) = ini
            .get("DisabledAddOns", &format!("{i}\\title_id"))
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&id| id != 0)
        else {
            continue;
        };
        let d_size = ini
            .get("DisabledAddOns", &format!("{i}\\disabled\\size"))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let mut list = Vec::new();
        for j in 1..=d_size {
            if let Some(val) = ini.get("DisabledAddOns", &format!("{i}\\disabled\\{j}\\d")) {
                if !val.is_empty() && !list.contains(&val) {
                    list.push(val);
                }
            }
        }
        out.push((tid, list));
    }
    out
}

/// Replaces the `[DisabledAddOns]` section in `ini` with `entries` in Lichii/Eden's Qt array layout.
pub fn write_disabled_addons(ini: &mut QtIni, entries: &[(u64, Vec<String>)]) {
    let cleaned: Vec<(u64, Vec<String>)> = entries
        .iter()
        .filter(|(tid, list)| *tid != 0 && !list.is_empty())
        .cloned()
        .collect();
    let lines = ini.section_lines_mut("DisabledAddOns");
    lines.clear();
    lines.push(format!("size={}", cleaned.len()));
    for (idx, (tid, list)) in cleaned.iter().enumerate() {
        let slot = idx + 1;
        lines.push(format!("{slot}\\title_id={tid}"));
        lines.push(format!("{slot}\\disabled\\size={}", list.len()));
        for (j, name) in list.iter().enumerate() {
            let d_slot = j + 1;
            let safe: String = name.chars().filter(|&c| c != '\r' && c != '\n').collect();
            lines.push(format!("{slot}\\disabled\\{d_slot}\\d={safe}"));
        }
    }
}

/// Returns the list of disabled addon tokens (`"Update"`, `"DLC"`, or mod folder names) for `title_id`.
pub fn get_disabled_addons(ini: &QtIni, title_id: u64) -> Vec<String> {
    parse_disabled_addons(ini)
        .into_iter()
        .find(|(tid, _)| *tid == title_id)
        .map(|(_, list)| list)
        .unwrap_or_default()
}

/// Replaces the disabled addon list for `title_id` while keeping all other titles untouched.
pub fn set_disabled_addons_for_title(ini: &mut QtIni, title_id: u64, addons: Vec<String>) {
    let mut entries = parse_disabled_addons(ini);
    if let Some(pos) = entries.iter().position(|(tid, _)| *tid == title_id) {
        if addons.is_empty() {
            entries.remove(pos);
        } else {
            entries[pos].1 = addons;
        }
    } else if !addons.is_empty() {
        entries.push((title_id, addons));
    }
    write_disabled_addons(ini, &entries);
}

/// Enables (`disabled = false`) or disables (`disabled = true`) one addon token (`"Update"` or `"DLC"`)
/// for `title_id` in `[DisabledAddOns]`, preserving other titles and mod entries.
pub fn set_disabled_addon(ini: &mut QtIni, title_id: u64, addon: &str, disabled: bool) {
    let mut list = get_disabled_addons(ini, title_id);
    if disabled {
        if !list.iter().any(|s| s == addon) {
            list.push(addon.to_string());
        }
    } else {
        list.retain(|s| s != addon);
    }
    set_disabled_addons_for_title(ini, title_id, list);
}

/// Registers configured dump folders in `[UI]` `Paths\gamedirs` so Eden/Lichii see base games,
/// updates, and DLCs without extra setup. Clears stale `Paths\gamedirs\*` entries first so removed
/// folders do not linger in `qt-config.ini`.
pub fn write_game_dirs(ini: &mut QtIni, dump_dirs: &[String]) {
    let lines = ini.section_lines_mut("UI");
    lines.retain(|line| {
        let Some((k, _)) = line.split_once('=') else {
            return true;
        };
        !k.trim().starts_with("Paths\\gamedirs\\")
    });
    let valid: Vec<&str> = dump_dirs
        .iter()
        .map(String::as_str)
        .filter(|d| !d.trim().is_empty() && Path::new(d).is_dir())
        .collect();
    ini.set_raw("UI", "Paths\\gamedirs\\size", &valid.len().to_string());
    for (idx, dir) in valid.iter().enumerate() {
        let slot = idx + 1;
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\deep_scan"), "true");
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\expanded"), "true");
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\path"), dir);
    }
}

/// Auto-syncs missing Switch keys (`prod.keys`, `title.keys`, `console.keys`, `key_retail.bin`)
/// and firmware NCAs into `<user_dir>` from `dump_dirs` (recursively, including firmware `.zip`
/// archives) or existing emulator installs in AppData. Never overwrites existing files.
pub fn sync_keys_and_firmware(user_dir: &Path, dump_dirs: &[String], prefer_appdata_dir: &str) {
    let dest_keys = keys_dir(user_dir);
    let _ = fs::create_dir_all(&dest_keys);

    let key_files = ["prod.keys", "title.keys", "console.keys", "key_retail.bin"];
    let mut key_sources: Vec<PathBuf> = Vec::new();

    if let Some(appdata) = dirs::config_dir() {
        // Preferred emulator's own AppData first (e.g. %APPDATA%\lichii or %APPDATA%\eden)
        key_sources.push(appdata.join(prefer_appdata_dir).join("keys"));
        for (folder, sub) in [
            ("lichii", "keys"),
            ("eden", "keys"),
            ("Ryujinx", "system"),
            ("citron", "keys"),
            ("sudachi", "keys"),
            ("suyu", "keys"),
            ("yuzu", "keys"),
        ] {
            let p = appdata.join(folder).join(sub);
            if !key_sources.contains(&p) {
                key_sources.push(p);
            }
        }
    }
    for dir in dump_dirs {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            key_sources.push(p.clone());
            key_sources.push(p.join("keys"));
        }
    }

    // Collect nested key files in dump_dirs (bounded depth/entry walk) if any key is still missing
    let mut nested_keys: HashMap<String, PathBuf> = HashMap::new();
    for name in key_files {
        let target = dest_keys.join(name);
        if target.is_file() {
            continue;
        }
        let mut copied = false;
        for src_dir in &key_sources {
            let candidate = src_dir.join(name);
            if candidate.is_file() {
                if fs::copy(&candidate, &target).is_ok() {
                    copied = true;
                }
                break;
            }
        }
        if !copied && nested_keys.is_empty() {
            nested_keys = find_keys_in_dump_dirs(dump_dirs, &key_files);
        }
        if !copied {
            if let Some(found) = nested_keys.get(name) {
                let _ = fs::copy(found, &target);
            }
        }
    }

    // Firmware NCAs: copy once from existing Lichii/Eden/yuzu NAND or dump folders / firmware zips
    if !has_firmware(user_dir) {
        let dest_fw = firmware_dir(user_dir);
        let mut fw_sources: Vec<PathBuf> = Vec::new();
        if let Some(appdata) = dirs::config_dir() {
            fw_sources.push(
                appdata
                    .join(prefer_appdata_dir)
                    .join("nand")
                    .join("system")
                    .join("Contents")
                    .join("registered"),
            );
            for folder in ["lichii", "eden", "citron", "sudachi", "suyu", "yuzu"] {
                let p = appdata
                    .join(folder)
                    .join("nand")
                    .join("system")
                    .join("Contents")
                    .join("registered");
                if !fw_sources.contains(&p) {
                    fw_sources.push(p);
                }
            }
        }
        for src in fw_sources {
            if copy_firmware_dir(&src, &dest_fw) {
                return;
            }
        }
        // Fallback: inspect configured dump_dirs for an extracted firmware folder or firmware `.zip`
        sync_firmware_from_dump_dirs(dump_dirs, &dest_fw);
    }
}

fn find_keys_in_dump_dirs(dump_dirs: &[String], key_files: &[&str]) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    let mut visited = 0usize;
    for dir in dump_dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).max_depth(4).into_iter().flatten() {
            visited += 1;
            if visited > 5_000 {
                return found;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy();
            for &wanted in key_files {
                if name.eq_ignore_ascii_case(wanted) && !found.contains_key(wanted) {
                    found.insert(wanted.to_string(), entry.path().to_path_buf());
                }
            }
            if found.len() == key_files.len() {
                return found;
            }
        }
    }
    found
}

fn copy_firmware_dir(src: &Path, dest_fw: &Path) -> bool {
    if !src.is_dir() {
        return false;
    }
    let Ok(entries) = fs::read_dir(src) else {
        return false;
    };
    let items: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    if items.is_empty() {
        return false;
    }
    if fs::create_dir_all(dest_fw).is_err() {
        return false;
    }
    let mut copied = 0usize;
    for item in items {
        if let Some(name) = item.file_name() {
            let dst = dest_fw.join(name);
            if item.is_file() && !dst.exists() {
                if fs::copy(&item, &dst).is_ok() {
                    copied += 1;
                }
            } else if item.is_dir() && !dst.exists() && copy_dir_shallow(&item, &dst).is_ok() {
                copied += 1;
            }
        }
    }
    copied > 0
}

fn is_safe_nca_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".nca")
        && lower.len() > 4
        && lower.len() <= 128
        && !name.contains(['/', '\\', '\0'])
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn looks_like_firmware_dir(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut ncas = 0usize;
    for entry in entries.flatten().take(128) {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(".nca") {
            ncas += 1;
            if ncas >= 20 {
                return true;
            }
        }
    }
    false
}

/// Extracts `.nca` entries from a Switch firmware `.zip` archive into `dest_fw` (strictly
/// flat-named, no path traversal, pre-counted <= 2 000 entries and streamed via `Read::take`
/// bounded to 1 GiB actual written bytes). Returns `true` when >= 20 NCAs were extracted.
pub(crate) fn extract_firmware_zip(zip_path: &Path, dest_fw: &Path) -> bool {
    use std::io::Read;
    const MAX_FIRMWARE_FILES: usize = 2_000;
    const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
    let Ok(mut file) = fs::File::open(zip_path) else {
        return false;
    };
    let Ok(declared) = crate::updater::declared_zip_entries(&mut file) else {
        return false;
    };
    if declared > MAX_FIRMWARE_FILES as u64 {
        return false;
    }
    let Ok(mut archive) = zip::ZipArchive::new(std::io::BufReader::new(file)) else {
        return false;
    };
    if archive.len() > MAX_FIRMWARE_FILES {
        return false;
    }
    let mut nca_indices: Vec<(usize, String)> = Vec::new();
    for i in 0..archive.len() {
        let Ok(entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let Some(fname) = Path::new(entry.name()).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if is_safe_nca_filename(fname) {
            nca_indices.push((i, fname.to_string()));
        }
    }
    if nca_indices.len() < 20 {
        return false;
    }
    if fs::create_dir_all(dest_fw).is_err() {
        return false;
    }
    let mut total = 0u64;
    let mut extracted = 0usize;
    for (idx, fname) in nca_indices {
        let dst = dest_fw.join(&fname);
        if dst.exists() {
            continue;
        }
        let Ok(mut entry) = archive.by_index(idx) else {
            continue;
        };
        let remaining = MAX_TOTAL_BYTES.saturating_sub(total);
        let mut limited = (&mut entry).take(remaining.saturating_add(1));
        if let Ok(mut out) = fs::File::create(&dst) {
            match std::io::copy(&mut limited, &mut out) {
                Ok(n) if total.saturating_add(n) <= MAX_TOTAL_BYTES => {
                    total = total.saturating_add(n);
                    extracted += 1;
                }
                _ => {
                    drop(out);
                    let _ = fs::remove_file(&dst);
                    if total >= MAX_TOTAL_BYTES {
                        break;
                    }
                    return false;
                }
            }
        }
    }
    extracted >= 20
}

fn firmware_version_key(path: &Path) -> Vec<u32> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut nums = Vec::new();
    let mut cur: Option<u32> = None;
    for ch in name.chars() {
        if let Some(d) = ch.to_digit(10) {
            cur = Some(cur.unwrap_or(0).saturating_mul(10).saturating_add(d));
        } else if let Some(n) = cur.take() {
            nums.push(n);
        }
    }
    if let Some(n) = cur {
        nums.push(n);
    }
    nums
}

fn sync_firmware_from_dump_dirs(dump_dirs: &[String], dest_fw: &Path) {
    let mut visited = 0usize;
    let mut zips: Vec<PathBuf> = Vec::new();
    for dir in dump_dirs {
        let root = Path::new(dir);
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).max_depth(4).into_iter().flatten() {
            visited += 1;
            if visited > 5_000 {
                break;
            }
            let p = entry.path();
            if entry.file_type().is_dir() && looks_like_firmware_dir(p) {
                if copy_firmware_dir(p, dest_fw) {
                    return;
                }
            } else if entry.file_type().is_file() {
                let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if lower.ends_with(".zip") && (lower.contains("firmware") || lower.contains("fw")) {
                    zips.push(p.to_path_buf());
                }
            }
        }
    }
    // Prefer highest numeric firmware version (e.g. Firmware 20.0.1.zip > Firmware 9.2.0.zip)
    zips.sort_by(|a, b| firmware_version_key(a).cmp(&firmware_version_key(b)).then_with(|| a.cmp(b)));
    for zip_path in zips.into_iter().rev() {
        if extract_firmware_zip(&zip_path, dest_fw) {
            return;
        }
    }
}

/// Imports a player-selected `prod.keys` (or `title.keys`) file into `dest_user/keys/`, also
/// copying a sibling `title.keys` when present next to `prod.keys`. Refuses symlinks and invalid files.
pub(crate) fn import_keys_file(source: &Path, dest_user: &Path) -> Result<usize, String> {
    const MAX_KEYS_BYTES: u64 = 1024 * 1024; // 1 MiB
    let meta = fs::symlink_metadata(source).map_err(|_| "FILE_NOT_FOUND".to_string())?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    if meta.len() == 0 || meta.len() > MAX_KEYS_BYTES {
        return Err("INVALID_REQUEST".into());
    }
    let ext_ok = source
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("keys"));
    if !ext_ok {
        return Err("INVALID_REQUEST".into());
    }
    let bytes = fs::read(source)
        .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", source.display()))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "INVALID_REQUEST".to_string())?;
    let looks_valid = text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#') && trimmed.contains('=')
    });
    if !looks_valid {
        return Err("INVALID_REQUEST".into());
    }

    let is_title = source
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("title.keys"));
    let target_name = if is_title { "title.keys" } else { "prod.keys" };
    let dst_dir = keys_dir(dest_user);
    crate::config::write_atomic(&dst_dir.join(target_name), &bytes)?;
    let mut imported = 1usize;

    if !is_title {
        if let Some(sibling) = source.parent().map(|p| p.join("title.keys")) {
            if let Ok(sm) = fs::symlink_metadata(&sibling) {
                if !sm.file_type().is_symlink() && sm.is_file() && sm.len() > 0 && sm.len() <= MAX_KEYS_BYTES {
                    if let Ok(title_bytes) = fs::read(&sibling) {
                        if crate::config::write_atomic(&dst_dir.join("title.keys"), &title_bytes).is_ok() {
                            imported += 1;
                        }
                    }
                }
            }
        }
    }
    Ok(imported)
}

/// Imports a Switch firmware `.zip` archive or extracted `.nca` directory into `dest_user`'s
/// registered firmware folder via atomic staging, returning the number of `.nca` files installed.
pub(crate) fn import_firmware_source(source: &Path, dest_user: &Path) -> Result<usize, String> {
    const MAX_FIRMWARE_FILES: usize = 2_000;
    const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
    let meta = fs::symlink_metadata(source).map_err(|_| "FILE_NOT_FOUND".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("PATH_NOT_ALLOWED".into());
    }

    let dest_fw = firmware_dir(dest_user);
    let parent = dest_fw
        .parent()
        .ok_or_else(|| format!("PATH_INVALID|{}", dest_fw.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", parent.display()))?;

    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let staging = parent.join(format!(".fw-stage-{nonce}"));
    fs::create_dir_all(&staging)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", staging.display()))?;

    let staged_ok = if meta.is_file() {
        let is_zip = source
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            let _ = fs::remove_dir_all(&staging);
            return Err("ZIP_INVALID".into());
        }
        extract_firmware_zip(source, &staging)
    } else if meta.is_dir() {
        let mut total = 0u64;
        let mut copied = 0usize;
        let mut ok = true;
        if let Ok(entries) = fs::read_dir(source) {
            for entry in entries.flatten() {
                if copied >= MAX_FIRMWARE_FILES {
                    ok = false;
                    break;
                }
                let p = entry.path();
                let Ok(em) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if em.file_type().is_symlink() || !em.is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy().into_owned();
                if !is_safe_nca_filename(&fname) {
                    continue;
                }
                if total.saturating_add(em.len()) > MAX_TOTAL_BYTES {
                    ok = false;
                    break;
                }
                if fs::copy(&p, staging.join(&fname)).is_ok() {
                    total = total.saturating_add(em.len());
                    copied += 1;
                }
            }
        }
        ok && copied >= 20
    } else {
        false
    };

    if !staged_ok {
        let _ = fs::remove_dir_all(&staging);
        return Err("INVALID_REQUEST".into());
    }

    let count = fs::read_dir(&staging)
        .ok()
        .map(|entries| entries.flatten().count())
        .unwrap_or(0);
    let aside = parent.join(format!(".fw-old-{nonce}"));
    let had_old = dest_fw.exists();
    if had_old {
        if let Err(e) = fs::rename(&dest_fw, &aside) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("FILE_IN_USE|{}|{e}", dest_fw.display()));
        }
    }
    if let Err(e) = fs::rename(&staging, &dest_fw) {
        if had_old {
            let _ = fs::rename(&aside, &dest_fw);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("FILE_WRITE_FAILED|{}|{e}", dest_fw.display()));
    }
    if had_old {
        let _ = fs::remove_dir_all(&aside);
    }
    Ok(count)
}

fn copy_dir_shallow(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)?.flatten() {
        let p = entry.path();
        if p.is_file() {
            fs::copy(&p, dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Looks up a clean game title for known Switch 1 and Switch 2 Title IDs.
pub fn known_switch_title(title_id: u64) -> Option<&'static str> {
    match title_id {
        0x0400_74A0_1BF1_2000 => Some("Donkey Kong Bananza"),
        0x0400_7720_1BE5_0000 => Some("Kirby Air Riders"),
        0x0400_D420_1C6E_A000 => Some("Mario Tennis Fever"),
        0x0400_E880_25B1_A000 => Some("Star Fox"),
        0x0400_7EF0_1F8A_E000 => Some("Fire Emblem: Fortune's Weave"),
        0x0400_C3F0_0006_E000 => Some("Mario Kart World"),
        0x0400_8E00_1F09_8000 => Some("Nintendo Switch Sports Resort"),
        0x0400_A3A0_1EE4_C000 => Some("Pokémon Pokopia"),
        0x0400_41E0_212A_E000 => Some("Fast Fusion"),
        0x0400_8A90_274E_C000 => Some("Minecraft: Nintendo Switch 2 Edition"),
        0x0400_57C0_2159_A000 => Some("Nintendo Switch 2 Welcome Tour"),
        0x0400_4860_24DE_C000 => Some("The Legend of Zelda: Ocarina of Time"),
        0x0400_2450_21D2_C000 => Some("Yoshi and the Mysterious Book"),
        0x0400_DDB0_2064_8000 => Some("Cyberpunk 2077: Ultimate Edition"),
        0x0400_32B0_23CA_4000 => Some("Orbitals"),
        0x0400_9210_25B3_2000 => Some("Sonic Frontiers: Nintendo Switch 2 Edition"),
        0x0400_3F40_232D_E000 => Some("Hyrule Warriors: Age of Imprisonment"),
        0x0400_1510_0B51_4001 => Some("Super Mario Bros. Wonder - Nintendo Switch 2 Edition"),
        0x0400_4D30_0C5A_E001 => Some("Kirby and the Forgotten Land - Nintendo Switch 2 Edition"),
        0x0400_F2C0_115B_6001 => Some("The Legend of Zelda: Tears of the Kingdom - Nintendo Switch 2 Edition"),
        0x0400_FF50_0E34_A001 => Some("Xenoblade Chronicles: Definitive Edition - Nintendo Switch 2 Edition"),
        0x0400_E950_0403_8001 => Some("Xenoblade Chronicles 2 - Nintendo Switch 2 Edition"),
        0x0400_4530_19AA_8001 => Some("Xenoblade Chronicles X: Definitive Edition - Nintendo Switch 2 Edition"),
        0x0100_0000_0001_0000 => Some("Super Mario Odyssey"),
        0x0100_7EF0_0011_E000 => Some("The Legend of Zelda: Breath of the Wild"),
        0x0100_F2C0_115B_6000 => Some("The Legend of Zelda: Tears of the Kingdom"),
        0x0100_6BB0_0C6F_0000 => Some("The Legend of Zelda: Link's Awakening"),
        0x0100_2DA0_1348_4000 => Some("The Legend of Zelda: Skyward Sword HD"),
        0x0100_1520_0002_2000 => Some("Mario Kart 8 Deluxe"),
        0x0100_1510_0B51_4000 => Some("Super Mario Bros. Wonder"),
        0x0100_EA80_032E_A000 => Some("New Super Mario Bros. U Deluxe"),
        0x0100_4D30_0C5A_E000 => Some("Kirby and the Forgotten Land"),
        0x0100_6A80_0016_E000 => Some("Super Smash Bros. Ultimate"),
        0x0100_6F80_0232_6000 => Some("Animal Crossing: New Horizons"),
        0x0100_19A0_1E2F_2000 => Some("Metroid Prime 4: Beyond"),
        0x0100_C250_0FC2_0000 => Some("Splatoon 3"),
        0x0100_6D00_17F7_A000 => Some("Mario & Luigi: Brothership"),
        0x0100_F430_08C4_4000 => Some("Pokémon Legends: Z-A"),
        0x0100_1F50_10DF_A000 => Some("Pokémon Legends: Arceus"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qt_ini_writes_default_false_and_preserves_unknown_sections() {
        let original = "[DisabledAddOns]\nsize=1\n1\\title_id=123\n\n[Renderer]\nresolution_setup\\default=true\nresolution_setup=3\ncustom_note=keep\n";
        let mut ini = QtIni::parse(original);
        ini.set_global("Renderer", "resolution_setup", "6");
        ini.set_global("UI", "confirmStop", "2");
        let rendered = ini.render();

        let parsed = QtIni::parse(&rendered);
        assert_eq!(parsed.get("DisabledAddOns", "size").as_deref(), Some("1"));
        assert_eq!(parsed.get("Renderer", "custom_note").as_deref(), Some("keep"));
        assert_eq!(parsed.get("Renderer", "resolution_setup").as_deref(), Some("6"));
        assert_eq!(
            parsed.get("Renderer", "resolution_setup\\default").as_deref(),
            Some("false")
        );
        assert_eq!(parsed.get("UI", "confirmStop").as_deref(), Some("2"));
        assert_eq!(parsed.get("UI", "confirmStop\\default").as_deref(), Some("false"));
    }

    #[test]
    fn custom_ini_writes_all_three_override_keys() {
        let mut ini = QtIni::default();
        ini.set_custom("Renderer", "resolution_setup", "6");
        let text = ini.render();
        assert!(text.contains("resolution_setup\\use_global=false\n"));
        assert!(text.contains("resolution_setup\\default=false\n"));
        assert!(text.contains("resolution_setup=6\n"));
    }

    #[test]
    fn fsr_sharpness_formula_matches_lichii_and_eden() {
        assert_eq!(fsr_sharpness_to_raw(0), 200);
        assert_eq!(fsr_sharpness_to_raw(88), 24);
        assert_eq!(fsr_sharpness_to_raw(100), 0);
        assert_eq!(fsr_sharpness_to_raw(150), 0);
    }

    #[test]
    fn sdl_guid_crc_zeroing_and_controls_binding() {
        assert_eq!(
            zero_sdl_guid_crc("0300bb977e0500000920000000026803").as_deref(),
            Some("030000007e0500000920000000026803")
        );
        let pad = Pad {
            device: "0300bb977e0500000920000000026803/0".into(),
            mapping: "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b11".into(),
        };
        let mut ini = QtIni::default();
        write_controls(&mut ini, &[], &[pad], true, true, true);
        assert_eq!(
            ini.get("Controls", "player_0_button_a").as_deref(),
            Some("engine:sdl,button:1,port:0,guid:030000007e0500000920000000026803")
        );
        assert_eq!(
            ini.get("Controls", "player_0_button_zl").as_deref(),
            Some("engine:sdl,invert:+,port:0,guid:030000007e0500000920000000026803,axis:4,threshold:0.500000")
        );
        assert_eq!(
            ini.get("Controls", "player_0_button_dup").as_deref(),
            Some("engine:sdl,direction:up,port:0,guid:030000007e0500000920000000026803,hat:0")
        );
        assert_eq!(ini.get("Controls", "player_0_type").as_deref(), Some("0"));
        assert_eq!(ini.get("Controls", "player_1_connected").as_deref(), Some("false"));
    }

    #[test]
    fn recursive_keys_and_firmware_zip_sync_safely() {
        use std::io::Write;

        let root = std::env::temp_dir().join(format!("mango-sw-sync-{}", uuid::Uuid::new_v4()));
        let dumps = root.join("dumps");
        let nested_keys = dumps.join("Switch").join("System").join("Keys");
        fs::create_dir_all(&nested_keys).unwrap();
        fs::write(nested_keys.join("prod.keys"), b"master_key_00 = 00").unwrap();

        // Build a firmware zip with 22 valid .nca entries plus a malicious traversal entry
        let zip_path = dumps.join("Firmware 19.0.1.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            for i in 0..22 {
                zip.start_file(format!("Firmware/{i:032x}.nca"), opts).unwrap();
                zip.write_all(b"nca").unwrap();
            }
            zip.start_file("../../evil.txt", opts).unwrap();
            zip.write_all(b"bad").unwrap();
            zip.finish().unwrap();
        }

        let user_dir = root.join("user");
        let found_keys = find_keys_in_dump_dirs(&[dumps.to_string_lossy().into_owned()], &["prod.keys"]);
        assert_eq!(found_keys.get("prod.keys"), Some(&nested_keys.join("prod.keys")));

        let dest_fw = firmware_dir(&user_dir);
        assert!(extract_firmware_zip(&zip_path, &dest_fw));
        assert_eq!(firmware_count(&user_dir), 22);
        assert!(!root.join("evil.txt").exists(), "traversal entry was ignored");

        let mut ini = QtIni::default();
        write_game_dirs(&mut ini, &[dumps.to_string_lossy().into_owned()]);
        assert_eq!(ini.get("UI", "Paths\\gamedirs\\size").as_deref(), Some("1"));
        assert_eq!(ini.get("UI", "Paths\\gamedirs\\1\\deep_scan").as_deref(), Some("true"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn import_keys_and_firmware_validate_and_swap_atomically() {
        use std::io::Write;

        let root = std::env::temp_dir().join(format!("mango-sw-import-{}", uuid::Uuid::new_v4()));
        let src_dir = root.join("src");
        let user_dir = root.join("user");
        fs::create_dir_all(&src_dir).unwrap();

        // Reject invalid extension & malformed keys
        let bad_ext = src_dir.join("prod.txt");
        fs::write(&bad_ext, b"master_key_00 = 00").unwrap();
        assert_eq!(import_keys_file(&bad_ext, &user_dir).unwrap_err(), "INVALID_REQUEST");

        let bad_body = src_dir.join("empty.keys");
        fs::write(&bad_body, b"# comment only\n").unwrap();
        assert_eq!(import_keys_file(&bad_body, &user_dir).unwrap_err(), "INVALID_REQUEST");

        // Valid prod.keys + sibling title.keys both imported
        let prod = src_dir.join("prod.keys");
        let title = src_dir.join("title.keys");
        fs::write(&prod, b"master_key_00 = 11223344\n").unwrap();
        fs::write(&title, b"010015100b5140000000000000000000 = aabbccdd\n").unwrap();
        assert_eq!(import_keys_file(&prod, &user_dir).unwrap(), 2);
        assert!(has_keys(&user_dir));
        assert!(keys_dir(&user_dir).join("title.keys").is_file());

        // Valid firmware .zip (>= 20 NCAs) installs atomically
        let good_zip = src_dir.join("Firmware_20.0.1.zip");
        {
            let file = fs::File::create(&good_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            for i in 0..24 {
                zip.start_file(format!("{i:032x}.nca"), opts).unwrap();
                zip.write_all(b"nca-data").unwrap();
            }
            zip.finish().unwrap();
        }
        assert_eq!(import_firmware_source(&good_zip, &user_dir).unwrap(), 24);
        assert_eq!(firmware_count(&user_dir), 24);

        // Invalid firmware .zip (< 20 NCAs) is rejected without clobbering existing firmware
        let small_zip = src_dir.join("small.zip");
        {
            let file = fs::File::create(&small_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            for i in 0..5 {
                zip.start_file(format!("{i:032x}.nca"), opts).unwrap();
                zip.write_all(b"nca").unwrap();
            }
            zip.finish().unwrap();
        }
        assert_eq!(
            import_firmware_source(&small_zip, &user_dir).unwrap_err(),
            "INVALID_REQUEST"
        );
        assert_eq!(firmware_count(&user_dir), 24, "existing firmware kept intact");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn disabled_addons_round_trips_and_toggles_update_and_dlc() {
        let tid_a = 0x0100_1510_0B51_4000u64;
        let tid_b = 0x0400_74A0_1BF1_2000u64;
        let mut ini = QtIni::parse("[Renderer]\nresolution_setup=3\n");

        set_disabled_addon(&mut ini, tid_a, "Update", true);
        set_disabled_addon(&mut ini, tid_a, "DLC", true);
        set_disabled_addon(&mut ini, tid_b, "60FPS_Patch", true);

        let rendered = ini.render();
        let reparsed = QtIni::parse(&rendered);
        assert_eq!(reparsed.get("Renderer", "resolution_setup").as_deref(), Some("3"));
        assert_eq!(get_disabled_addons(&reparsed, tid_a), vec!["Update", "DLC"]);
        assert_eq!(get_disabled_addons(&reparsed, tid_b), vec!["60FPS_Patch"]);

        let mut ini2 = reparsed;
        set_disabled_addon(&mut ini2, tid_a, "Update", false);
        assert_eq!(get_disabled_addons(&ini2, tid_a), vec!["DLC"]);
        assert_eq!(get_disabled_addons(&ini2, tid_b), vec!["60FPS_Patch"]);

        set_disabled_addon(&mut ini2, tid_a, "DLC", false);
        assert!(get_disabled_addons(&ini2, tid_a).is_empty());
        assert_eq!(get_disabled_addons(&ini2, tid_b), vec!["60FPS_Patch"]);
    }
}
