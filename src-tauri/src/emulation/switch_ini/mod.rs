//! Shared INI, keys/firmware sync, title lookup, and SDL controller configuration for Switch 1
//! (Eden) and Switch 2 (Lichii).
//!
//! Both Eden v0.2.1 and Lichii build-715 share the yuzu/CSimpleIniA `qt-config.ini` format:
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

mod settings;
mod controls;
mod keys;
mod lists;
mod titles;
pub use self::settings::{
    fsr_sharpness_to_raw,
    resolution_setup_index,
    aspect_ratio_index,
    fullscreen_mode_index,
    wants_fullscreen,
    vsync_mode_index,
    anisotropy_index,
    language_index,
    region_index,
    audio_mode_index,
    cpu_accuracy_index,
    memory_layout_index,
    dma_accuracy_index,
    astc_decode_index,
    astc_recompression_index,
    vram_usage_index,
    nvdec_index,
    frame_pacing_index,
    dyna_state_index,
    bool_str,
};
pub use self::controls::{write_controls};
pub use self::keys::{
    has_keys,
    keys_dir,
    firmware_dir,
    firmware_count,
    has_firmware,
    sync_keys,
    sync_keys_and_firmware,
};
pub use self::lists::{
    get_disabled_addons,
    set_disabled_addons_for_title,
    set_disabled_addon,
    write_game_dirs_of,
};
// The dump folders alone, as Mango's own copy lists them: its tests read it
#[cfg(test)]
pub use self::lists::write_game_dirs;
pub use self::titles::{known_switch_title};
pub(crate) use self::keys::{emulators_data, import_keys_file_named, import_firmware_source, improves, key_names};
#[allow(unused_imports)]
use self::settings::*;
#[allow(unused_imports)]
use self::controls::*;
#[allow(unused_imports)]
use self::keys::*;
#[allow(unused_imports)]
use self::lists::*;
#[allow(unused_imports)]
use self::titles::*;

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

/// Quotes a non-path INI value (such as a mod folder name in `[DisabledAddOns]`) without altering
/// backslashes: strips `\r`, `\n`, `\0` and wraps in `"..."` escaping `"` when containing special
/// INI delimiters or leading/trailing whitespace.
pub fn quote_ini_raw(value: &str) -> String {
    let stripped: String = value
        .chars()
        .filter(|&c| !matches!(c, '\r' | '\n' | '\0'))
        .collect();
    let needs_quote = stripped.starts_with(char::is_whitespace)
        || stripped.ends_with(char::is_whitespace)
        || stripped
            .chars()
            .any(|c| matches!(c, ',' | ';' | '#' | '=' | '"'));
    if needs_quote {
        let escaped = stripped.replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        stripped
    }
}

/// True for a Windows UNC / network share path (`\\server\share`, `//server/share`, `\\?\UNC\...`).
pub(crate) fn is_unc_path(path: &Path) -> bool {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix(r"\\.\")) {
        return rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("UNC\\");
    }
    s.starts_with(r"\\") || s.starts_with("//")
}

/// Section-preserving Qt/CSimpleIniA editor for `qt-config.ini` and `custom/<TID>.ini`.
#[derive(Debug, Clone, Default)]
pub struct QtIni {
    /// Ordered sections: `(section_name, lines)`. `section_name == ""` holds preamble lines.
    sections: Vec<(String, Vec<String>)>,
}

impl QtIni {
    /// A section written twice, by a tool or an older version, is one: the emulator reads the last values, and
    /// Mango's were in the first (EMU-07).
    pub fn parse(text: &str) -> Self {
        let mut ini = Self::default();
        let mut current = String::new();
        for raw_line in text.trim_start_matches('\u{feff}').lines() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 3 {
                current = trimmed[1..trimmed.len() - 1].to_string();
                ini.section_lines_mut(&current);
            } else {
                ini.section_lines_mut(&current).push(raw_line.trim_end_matches('\r').to_string());
            }
        }
        ini
    }

    /// Reads an existing `qt-config.ini` for read-modify-write: an empty one only when there is none, an error while
    /// another program keeps it, so that the player's settings are never clobbered. One with a letter of a Windows
    /// page is read all the same: it stopped every game (EMU-03).
    pub fn load_for_write(path: &Path) -> Result<Self, String> {
        crate::own_files::read_settings(path).map(|text| Self::parse(&text))
    }

    pub fn load_or_empty(path: &Path) -> Self {
        fs::read(path).map(|bytes| Self::parse(&crate::own_files::text_of(&bytes))).unwrap_or_default()
    }

    /// Sets a single raw `key=value` inside `[section]` without touching `\default`.
    pub fn set_raw(&mut self, section: &str, key: &str, value: &str) {
        let formatted = format_ini_value(value);
        let new_line = format!("{key}={formatted}");
        let lines = self.section_lines_mut(section);
        let is_it = |line: &String| line.split_once('=').is_some_and(|(k, _)| k.trim() == key);
        if let Some(first) = lines.iter().position(is_it) {
            lines[first] = new_line;
            // Written twice, its last value is the one that counts
            let mut at = 0;
            lines.retain(|line| {
                at += 1;
                at <= first + 1 || !is_it(line)
            });
        } else {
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
        for line in lines.iter().rev() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == key {
                    let v = v.trim();
                    if let Some(inner) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                        return Some(inner.replace("\\\"", "\""));
                    }
                    return Some(v.to_string());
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

#[cfg(test)]
mod tests;
