//! Adds or updates Mango as a non-Steam shortcut in Steam's binary `shortcuts.vdf` so players on
//! Windows Big Picture, Linux, and Steam Deck (Gaming Mode) can launch Mango straight from Steam.
//!
//! Uses a clean, self-contained binary VDF parser/writer that preserves every existing non-Steam
//! shortcut untouched and writes atomically with a one-time `.bak` safety copy.

use crate::config::write_atomic;
use crate::models::SteamShortcutResult;
use std::fs;
use std::path::{Path, PathBuf};

const VDF_MAP: u8 = 0x00;
const VDF_STR: u8 = 0x01;
const VDF_U32: u8 = 0x02;
const VDF_END: u8 = 0x08;

const MANGO_ICON_PNG: &[u8] = include_bytes!("../icons/128x128@2x.png");

#[derive(Debug, Clone, PartialEq, Eq)]
enum VdfVal {
    Map(Vec<(String, VdfVal)>),
    Str(String),
    U32(u32),
}

fn read_cstr(data: &[u8], pos: &mut usize) -> Result<String, String> {
    let start = *pos;
    let rel_end = data[start..]
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| "SHORTCUTS_VDF_INVALID".to_string())?;
    *pos = start + rel_end + 1;
    Ok(String::from_utf8_lossy(&data[start..start + rel_end]).into_owned())
}

fn parse_map(data: &[u8], pos: &mut usize) -> Result<Vec<(String, VdfVal)>, String> {
    let mut entries = Vec::new();
    while *pos < data.len() {
        let tag = data[*pos];
        *pos += 1;
        if tag == VDF_END {
            return Ok(entries);
        }
        let key = read_cstr(data, pos)?;
        let val = match tag {
            VDF_MAP => VdfVal::Map(parse_map(data, pos)?),
            VDF_STR => VdfVal::Str(read_cstr(data, pos)?),
            VDF_U32 => {
                if *pos + 4 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let n = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                VdfVal::U32(n)
            }
            _ => return Err("SHORTCUTS_VDF_INVALID".into()),
        };
        entries.push((key, val));
    }
    Ok(entries)
}

fn write_cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn write_map(out: &mut Vec<u8>, entries: &[(String, VdfVal)]) {
    for (k, v) in entries {
        match v {
            VdfVal::Map(children) => {
                out.push(VDF_MAP);
                write_cstr(out, k);
                write_map(out, children);
            }
            VdfVal::Str(s) => {
                out.push(VDF_STR);
                write_cstr(out, k);
                write_cstr(out, s);
            }
            VdfVal::U32(n) => {
                out.push(VDF_U32);
                write_cstr(out, k);
                out.extend_from_slice(&n.to_le_bytes());
            }
        }
    }
    out.push(VDF_END);
}

/// Steam's standard CRC-32 non-Steam shortcut AppID (`crc32(exe + app_name) | 0x80000000`).
pub fn steam_shortcut_appid(quoted_exe: &str, app_name: &str) -> u32 {
    let mut input = Vec::with_capacity(quoted_exe.len() + app_name.len());
    input.extend_from_slice(quoted_exe.as_bytes());
    input.extend_from_slice(app_name.as_bytes());
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in input {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    (!crc) | 0x8000_0000
}

fn build_mango_entry(quoted_exe: &str, quoted_dir: &str, icon_path: &str, app_id: u32) -> VdfVal {
    VdfVal::Map(vec![
        ("appid".into(), VdfVal::U32(app_id)),
        ("AppName".into(), VdfVal::Str("Mango".into())),
        ("Exe".into(), VdfVal::Str(quoted_exe.into())),
        ("StartDir".into(), VdfVal::Str(quoted_dir.into())),
        ("icon".into(), VdfVal::Str(icon_path.into())),
        ("ShortcutPath".into(), VdfVal::Str(String::new())),
        ("LaunchOptions".into(), VdfVal::Str(String::new())),
        ("IsHidden".into(), VdfVal::U32(0)),
        ("AllowDesktopConfig".into(), VdfVal::U32(1)),
        ("AllowOverlay".into(), VdfVal::U32(1)),
        ("OpenVR".into(), VdfVal::U32(0)),
        ("Devkit".into(), VdfVal::U32(0)),
        ("DevkitGameID".into(), VdfVal::Str(String::new())),
        ("DevkitOverrideAppID".into(), VdfVal::U32(0)),
        ("LastPlayTime".into(), VdfVal::U32(0)),
        ("FlatpakAppID".into(), VdfVal::Str(String::new())),
        ("tags".into(), VdfVal::Map(vec![("0".into(), VdfVal::Str("Mango".into()))])),
    ])
}

fn entry_is_mango(val: &VdfVal) -> bool {
    let VdfVal::Map(fields) = val else {
        return false;
    };
    fields.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("AppName")
            && matches!(v, VdfVal::Str(name) if name.eq_ignore_ascii_case("Mango"))
    })
}

fn upsert_shortcut_bytes(
    existing: Option<&[u8]>,
    exe: &Path,
    icon_path: &Path,
) -> Result<(Vec<u8>, u32), String> {
    let exe_str = exe.to_string_lossy().into_owned();
    let dir_str = exe
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let quoted_exe = format!("\"{}\"", exe_str);
    let quoted_dir = format!("\"{}\"", dir_str);
    let icon_str = icon_path.to_string_lossy().into_owned();
    let app_id = steam_shortcut_appid(&quoted_exe, "Mango");

    let mut shortcuts_list: Vec<(String, VdfVal)> = if let Some(bytes) = existing.filter(|b| !b.is_empty()) {
        let mut pos = 0;
        let root = parse_map(bytes, &mut pos)?;
        root.into_iter()
            .find_map(|(k, v)| {
                if k.eq_ignore_ascii_case("shortcuts") {
                    if let VdfVal::Map(list) = v {
                        return Some(list);
                    }
                }
                None
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mango_entry = build_mango_entry(&quoted_exe, &quoted_dir, &icon_str, app_id);
    if let Some((_, existing_entry)) = shortcuts_list.iter_mut().find(|(_, v)| entry_is_mango(v)) {
        *existing_entry = mango_entry;
    } else {
        let next_idx = shortcuts_list.len().to_string();
        shortcuts_list.push((next_idx, mango_entry));
    }

    let root = vec![("shortcuts".to_string(), VdfVal::Map(shortcuts_list))];
    let mut out = Vec::new();
    write_map(&mut out, &root);
    Ok((out, app_id))
}

fn detect_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(env_root) = std::env::var("STEAM_DIR") {
        let p = PathBuf::from(env_root.trim());
        if p.is_dir() {
            roots.push(p);
        }
    }
    #[cfg(windows)]
    {
        for base in [
            std::env::var("ProgramFiles(x86)").ok(),
            std::env::var("ProgramFiles").ok(),
        ]
        .into_iter()
        .flatten()
        {
            let p = PathBuf::from(base).join("Steam");
            if p.is_dir() && !roots.contains(&p) {
                roots.push(p);
            }
        }
        for drive in ["C", "D", "E", "F"] {
            let p = PathBuf::from(format!("{drive}:\\Steam"));
            if p.is_dir() && !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.steam/steam",
        ] {
            let p = home.join(rel);
            if p.is_dir() && !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    roots
}

/// Installs or updates the Mango non-Steam shortcut in every user profile under `steam_root`.
pub fn install_in_steam_root(steam_root: &Path, exe: &Path) -> Result<SteamShortcutResult, String> {
    let userdata = steam_root.join("userdata");
    if !userdata.is_dir() {
        return Err("STEAM_NOT_FOUND".into());
    }
    let mut config_dirs = Vec::new();
    if let Ok(entries) = fs::read_dir(&userdata) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            // Real Steam account folders are numeric SteamID3 folders (skip "0" and "anonymous")
            if name != "0" && !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
                config_dirs.push(path.join("config"));
            }
        }
    }
    if config_dirs.is_empty() {
        return Err("STEAM_NOT_FOUND".into());
    }

    let mut updated = 0usize;
    let mut final_app_id = 0u32;
    for cfg_dir in config_dirs {
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", cfg_dir.display(), e))?;
        let grid_dir = cfg_dir.join("grid");
        let _ = fs::create_dir_all(&grid_dir);
        let icon_file = grid_dir.join("mango-icon.png");
        let _ = fs::write(&icon_file, MANGO_ICON_PNG);

        let vdf_path = cfg_dir.join("shortcuts.vdf");
        let existing = fs::read(&vdf_path).ok();
        if existing.is_some() {
            let bak = cfg_dir.join("shortcuts.vdf.bak");
            if !bak.exists() {
                let _ = fs::copy(&vdf_path, &bak);
            }
        }

        let (bytes, app_id) = upsert_shortcut_bytes(existing.as_deref(), exe, &icon_file)?;
        write_atomic(&vdf_path, &bytes)?;

        // Drop clean portrait & logo grid art for Steam Deck / Big Picture
        for suffix in ["p.png", "_logo.png"] {
            let art = grid_dir.join(format!("{app_id}{suffix}"));
            if !art.exists() {
                let _ = fs::write(&art, MANGO_ICON_PNG);
            }
        }

        final_app_id = app_id;
        updated += 1;
    }

    Ok(SteamShortcutResult {
        updated_profiles: updated,
        app_id: final_app_id,
        steam_root: steam_root.to_string_lossy().into_owned(),
    })
}

/// Discovers the running Mango executable (or `APPIMAGE` on Linux) and adds it to Steam.
pub fn add_current_mango_to_steam() -> Result<SteamShortcutResult, String> {
    let exe = std::env::var("APPIMAGE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .ok_or_else(|| "STEAM_NOT_FOUND".to_string())?;

    for root in detect_steam_roots() {
        if let Ok(res) = install_in_steam_root(&root, &exe) {
            return Ok(res);
        }
    }
    Err("STEAM_NOT_FOUND".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_preserves_and_updates_shortcuts_vdf_idempotently() {
        let root = std::env::temp_dir().join(format!("mango-steam-{}", uuid::Uuid::new_v4()));
        let profile = root.join("userdata/12345678/config");
        fs::create_dir_all(&profile).unwrap();

        // Seed an existing non-Steam game shortcut
        let existing_entry = VdfVal::Map(vec![
            ("appid".into(), VdfVal::U32(0x8000_1234)),
            ("AppName".into(), VdfVal::Str("Other Game".into())),
            ("Exe".into(), VdfVal::Str("\"/opt/other\"".into())),
        ]);
        let mut seed = Vec::new();
        write_map(
            &mut seed,
            &[(
                "shortcuts".into(),
                VdfVal::Map(vec![("0".into(), existing_entry)]),
            )],
        );
        fs::write(profile.join("shortcuts.vdf"), &seed).unwrap();

        let exe1 = root.join("Mango-v1.AppImage");
        let res1 = install_in_steam_root(&root, &exe1).unwrap();
        assert_eq!(res1.updated_profiles, 1);
        assert_ne!(res1.app_id & 0x8000_0000, 0);
        assert!(profile.join("shortcuts.vdf.bak").is_file());
        assert!(profile.join(format!("grid/{}p.png", res1.app_id)).is_file());

        // Re-running with a new Mango path updates Mango in-place without duplicating or losing Other Game
        let exe2 = root.join("Mango-v2.AppImage");
        let res2 = install_in_steam_root(&root, &exe2).unwrap();
        assert_eq!(res2.updated_profiles, 1);

        let final_bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
        let mut pos = 0;
        let parsed = parse_map(&final_bytes, &mut pos).unwrap();
        let VdfVal::Map(shortcuts) = &parsed[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts.len(), 2, "must preserve Other Game and keep exactly one Mango");
        let mango_vdf = &shortcuts[1].1;
        let VdfVal::Map(fields) = mango_vdf else {
            panic!("expected mango map");
        };
        let exe_field = fields
            .iter()
            .find_map(|(k, v)| (k == "Exe").then_some(v))
            .unwrap();
        assert_eq!(exe_field, &VdfVal::Str(format!("\"{}\"", exe2.display())));

        // Empty root without userdata fails cleanly with coded error
        let missing = root.join("no-steam");
        assert_eq!(install_in_steam_root(&missing, &exe2).unwrap_err(), "STEAM_NOT_FOUND");
        let _ = fs::remove_dir_all(&root);
    }
}
