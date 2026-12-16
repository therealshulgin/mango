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

/// Serializes read-modify-write mutations to Steam's `shortcuts.vdf`.
static STEAM_VDF_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Binary VDF node keeping raw byte keys and string payloads intact so third-party Steam shortcuts
/// with non-UTF-8 (CP1252 / Latin-1) titles or extended scalar types round-trip losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
enum VdfVal {
    Map(Vec<(Vec<u8>, VdfVal)>),
    Str(Vec<u8>),
    U32(u32),
    /// 4-byte scalar types (`0x03` float32, `0x04` ptr, `0x05` wstring/alt, `0x06` color).
    Fixed4(u8, [u8; 4]),
    /// 8-byte scalar types (`0x07` uint64, `0x0A` int64).
    Fixed8(u8, [u8; 8]),
}

fn read_cstr_bytes(data: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    let start = *pos;
    let rel_end = data[start..]
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| "SHORTCUTS_VDF_INVALID".to_string())?;
    *pos = start + rel_end + 1;
    Ok(data[start..start + rel_end].to_vec())
}

const MAX_VDF_DEPTH: usize = 16;

fn parse_map(data: &[u8], pos: &mut usize) -> Result<Vec<(Vec<u8>, VdfVal)>, String> {
    parse_map_depth(data, pos, 0)
}

fn parse_map_depth(
    data: &[u8],
    pos: &mut usize,
    depth: usize,
) -> Result<Vec<(Vec<u8>, VdfVal)>, String> {
    if depth > MAX_VDF_DEPTH {
        return Err("SHORTCUTS_VDF_INVALID".into());
    }
    let mut entries = Vec::new();
    while *pos < data.len() {
        let tag = data[*pos];
        *pos += 1;
        if tag == VDF_END {
            return Ok(entries);
        }
        let key = read_cstr_bytes(data, pos)?;
        let val = match tag {
            VDF_MAP => VdfVal::Map(parse_map_depth(data, pos, depth + 1)?),
            VDF_STR => VdfVal::Str(read_cstr_bytes(data, pos)?),
            VDF_U32 => {
                if *pos + 4 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let n = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                VdfVal::U32(n)
            }
            0x03..=0x06 => {
                if *pos + 4 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let raw: [u8; 4] = data[*pos..*pos + 4].try_into().unwrap();
                *pos += 4;
                VdfVal::Fixed4(tag, raw)
            }
            0x07 | 0x0A => {
                if *pos + 8 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let raw: [u8; 8] = data[*pos..*pos + 8].try_into().unwrap();
                *pos += 8;
                VdfVal::Fixed8(tag, raw)
            }
            _ => return Err("SHORTCUTS_VDF_INVALID".into()),
        };
        entries.push((key, val));
    }
    if depth > 0 {
        return Err("SHORTCUTS_VDF_INVALID".into());
    }
    Ok(entries)
}

fn write_cstr_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    for &byte in bytes {
        if byte != 0 {
            out.push(byte);
        }
    }
    out.push(0);
}

fn write_map(out: &mut Vec<u8>, entries: &[(Vec<u8>, VdfVal)]) {
    for (k, v) in entries {
        match v {
            VdfVal::Map(children) => {
                out.push(VDF_MAP);
                write_cstr_bytes(out, k);
                write_map(out, children);
            }
            VdfVal::Str(s) => {
                out.push(VDF_STR);
                write_cstr_bytes(out, k);
                write_cstr_bytes(out, s);
            }
            VdfVal::U32(n) => {
                out.push(VDF_U32);
                write_cstr_bytes(out, k);
                out.extend_from_slice(&n.to_le_bytes());
            }
            VdfVal::Fixed4(tag, raw) => {
                out.push(*tag);
                write_cstr_bytes(out, k);
                out.extend_from_slice(raw);
            }
            VdfVal::Fixed8(tag, raw) => {
                out.push(*tag);
                write_cstr_bytes(out, k);
                out.extend_from_slice(raw);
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

fn b(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn build_shortcut_entry(
    app_name: &str,
    quoted_exe: &str,
    quoted_dir: &str,
    icon_path: &str,
    launch_options: &str,
    app_id: u32,
    tags: &[&str],
) -> VdfVal {
    let tag_entries: Vec<(Vec<u8>, VdfVal)> = tags
        .iter()
        .enumerate()
        .map(|(i, t)| (b(&i.to_string()), VdfVal::Str(b(t))))
        .collect();
    VdfVal::Map(vec![
        (b("appid"), VdfVal::U32(app_id)),
        (b("AppName"), VdfVal::Str(b(app_name))),
        (b("Exe"), VdfVal::Str(b(quoted_exe))),
        (b("StartDir"), VdfVal::Str(b(quoted_dir))),
        (b("icon"), VdfVal::Str(b(icon_path))),
        (b("ShortcutPath"), VdfVal::Str(Vec::new())),
        (b("LaunchOptions"), VdfVal::Str(b(launch_options))),
        (b("IsHidden"), VdfVal::U32(0)),
        (b("AllowDesktopConfig"), VdfVal::U32(1)),
        (b("AllowOverlay"), VdfVal::U32(1)),
        (b("OpenVR"), VdfVal::U32(0)),
        (b("Devkit"), VdfVal::U32(0)),
        (b("DevkitGameID"), VdfVal::Str(Vec::new())),
        (b("DevkitOverrideAppID"), VdfVal::U32(0)),
        (b("LastPlayTime"), VdfVal::U32(0)),
        (b("FlatpakAppID"), VdfVal::Str(Vec::new())),
        (b("tags"), VdfVal::Map(tag_entries)),
    ])
}

fn build_mango_entry(quoted_exe: &str, quoted_dir: &str, icon_path: &str, app_id: u32) -> VdfVal {
    build_shortcut_entry("Mango", quoted_exe, quoted_dir, icon_path, "", app_id, &["Mango"])
}

fn key_eq_ci(key: &[u8], expected: &str) -> bool {
    key.eq_ignore_ascii_case(expected.as_bytes())
}

fn entry_has_play_token(fields: &[(Vec<u8>, VdfVal)], expected_id: Option<&str>) -> bool {
    fields.iter().any(|(k, v)| {
        if !key_eq_ci(k, "LaunchOptions") {
            return false;
        }
        let VdfVal::Str(opts) = v else {
            return false;
        };
        let Ok(text) = std::str::from_utf8(opts) else {
            return false;
        };
        let mut iter = text.split_whitespace();
        while let Some(tok) = iter.next() {
            if tok == crate::backstage::PLAY {
                return match expected_id {
                    Some(id) => iter.next() == Some(id),
                    None => true,
                };
            }
        }
        false
    })
}

fn entry_is_mango(val: &VdfVal) -> bool {
    let VdfVal::Map(fields) = val else {
        return false;
    };
    let named_mango = fields.iter().any(|(k, v)| {
        key_eq_ci(k, "AppName") && matches!(v, VdfVal::Str(name) if key_eq_ci(name, "Mango"))
    });
    named_mango && !entry_has_play_token(fields, None)
}

fn existing_nonzero_appid(fields: &[(Vec<u8>, VdfVal)]) -> Option<u32> {
    fields.iter().find_map(|(k, v)| {
        if key_eq_ci(k, "appid") {
            if let VdfVal::U32(id) = v {
                return (*id != 0).then_some(*id);
            }
        }
        None
    })
}

/// Reads an existing `shortcuts.vdf` strictly for read-modify-write: returns `Ok(None)` ONLY on
/// `NotFound`, retries on Windows sharing/lock violations, and fails explicitly on any other I/O
/// error so an unreadable or locked Steam shortcuts file is NEVER truncated or overwritten.
fn read_vdf_for_write(vdf_path: &Path) -> Result<Option<Vec<u8>>, String> {
    let mut tries = 0u64;
    loop {
        match fs::read(vdf_path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if crate::guards::held_open(&e) && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150 * tries));
            }
            Err(e) => return Err(format!("FILE_READ_FAILED|{}|{e}", vdf_path.display())),
        }
    }
}

fn write_grid_file_safe(grid_dir: &Path, file_name: &str, bytes: &[u8], overwrite: bool) {
    if fs::symlink_metadata(grid_dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let path = grid_dir.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() || !overwrite {
            return;
        }
    }
    let _ = fs::write(&path, bytes);
}

fn set_or_push_field(fields: &mut Vec<(Vec<u8>, VdfVal)>, name: &str, val: VdfVal) {
    if let Some((_, existing)) = fields.iter_mut().find(|(k, _)| key_eq_ci(k, name)) {
        *existing = val;
    } else {
        fields.push((b(name), val));
    }
}

fn sanitize_vdf_path(raw: &str) -> String {
    raw.chars().filter(|&c| c != '"' && c != '\0').collect()
}

fn upsert_shortcut_bytes(
    existing: Option<&[u8]>,
    exe: &Path,
    icon_path: &Path,
) -> Result<(Vec<u8>, u32), String> {
    let exe_str = sanitize_vdf_path(&exe.to_string_lossy());
    let dir_str = sanitize_vdf_path(
        &exe.parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let quoted_exe = format!("\"{}\"", exe_str);
    let quoted_dir = format!("\"{}\"", dir_str);
    let icon_str = sanitize_vdf_path(&icon_path.to_string_lossy());
    let app_id = steam_shortcut_appid(&quoted_exe, "Mango");

    let mut shortcuts_list: Vec<(Vec<u8>, VdfVal)> = if let Some(bytes) = existing.filter(|b| !b.is_empty()) {
        let mut pos = 0;
        let root = parse_map(bytes, &mut pos)?;
        root.into_iter()
            .find_map(|(k, v)| {
                if key_eq_ci(&k, "shortcuts") {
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

    let final_app_id = if let Some((_, VdfVal::Map(existing_fields))) =
        shortcuts_list.iter_mut().find(|(_, v)| entry_is_mango(v))
    {
        // Patch only path/icon fields and preserve existing non-zero appid so Steam grid art &
        // Steam Input bindings stay linked alongside LaunchOptions, tags, IsHidden and LastPlayTime.
        let kept_id = existing_nonzero_appid(existing_fields).unwrap_or(app_id);
        set_or_push_field(existing_fields, "appid", VdfVal::U32(kept_id));
        set_or_push_field(existing_fields, "Exe", VdfVal::Str(b(&quoted_exe)));
        set_or_push_field(existing_fields, "StartDir", VdfVal::Str(b(&quoted_dir)));
        set_or_push_field(existing_fields, "icon", VdfVal::Str(b(&icon_str)));
        kept_id
    } else {
        let next_num = shortcuts_list
            .iter()
            .filter_map(|(k, _)| std::str::from_utf8(k).ok()?.parse::<u64>().ok())
            .max()
            .map_or(0, |m| m.saturating_add(1));
        shortcuts_list.push((
            b(&next_num.to_string()),
            build_mango_entry(&quoted_exe, &quoted_dir, &icon_str, app_id),
        ));
        app_id
    };

    let root = vec![(b("shortcuts"), VdfVal::Map(shortcuts_list))];
    let mut out = Vec::new();
    write_map(&mut out, &root);
    Ok((out, final_app_id))
}

fn detect_steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen_canon = std::collections::HashSet::new();
    let mut push_unique = |p: PathBuf| {
        if !p.is_dir() {
            return;
        }
        let canon = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        let key = crate::scanner::path_key(&canon);
        if seen_canon.insert(key) {
            roots.push(canon);
        }
    };
    if let Ok(env_root) = std::env::var("STEAM_DIR") {
        let p = PathBuf::from(env_root.trim());
        push_unique(p);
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
            push_unique(PathBuf::from(base).join("Steam"));
        }
        for drive in ["C", "D", "E", "F"] {
            push_unique(PathBuf::from(format!("{drive}:\\Steam")));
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
            push_unique(home.join(rel));
        }
    }
    roots
}

/// Installs or updates the Mango non-Steam shortcut in every user profile under `steam_root`.
pub fn install_in_steam_root(steam_root: &Path, exe: &Path) -> Result<SteamShortcutResult, String> {
    let _vdf_guard = STEAM_VDF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

    // Prepare every profile in memory before mutating disk so a corrupt/locked VDF fails cleanly
    let mut prepared = Vec::with_capacity(config_dirs.len());
    for cfg_dir in config_dirs {
        let grid_dir = cfg_dir.join("grid");
        let icon_file = grid_dir.join("mango-icon.png");
        let vdf_path = cfg_dir.join("shortcuts.vdf");
        let existing = read_vdf_for_write(&vdf_path)?;
        let (bytes, app_id) = upsert_shortcut_bytes(existing.as_deref(), exe, &icon_file)?;
        prepared.push((cfg_dir, grid_dir, vdf_path, existing.is_some(), bytes, app_id));
    }

    let mut updated = 0usize;
    let mut final_app_id = 0u32;
    for (cfg_dir, grid_dir, vdf_path, had_existing, bytes, app_id) in prepared {
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", cfg_dir.display(), e))?;
        let _ = fs::create_dir_all(&grid_dir);
        write_grid_file_safe(&grid_dir, "mango-icon.png", MANGO_ICON_PNG, true);

        if had_existing {
            let bak = cfg_dir.join("shortcuts.vdf.bak");
            if !bak.exists() {
                let _ = fs::copy(&vdf_path, &bak);
            }
        }

        write_atomic(&vdf_path, &bytes)?;

        // Drop clean portrait & logo grid art for Steam Deck / Big Picture without clobbering custom art
        for suffix in ["p.png", "_logo.png"] {
            write_grid_file_safe(&grid_dir, &format!("{app_id}{suffix}"), MANGO_ICON_PNG, false);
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

fn entry_matches_mango_game(val: &VdfVal, quoted_exe: &str, game_id: &str) -> bool {
    let VdfVal::Map(fields) = val else {
        return false;
    };
    if !entry_has_play_token(fields, Some(game_id)) {
        return false;
    }
    let exe_is_mango = fields.iter().any(|(k, v)| {
        if !key_eq_ci(k, "Exe") {
            return false;
        }
        let VdfVal::Str(raw) = v else {
            return false;
        };
        let Ok(s) = std::str::from_utf8(raw) else {
            return false;
        };
        if s == quoted_exe {
            return true;
        }
        let unquoted = s.trim_matches('"');
        Path::new(unquoted)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_ascii_lowercase().contains("mango"))
    });
    let tagged_mango = fields.iter().any(|(k, v)| {
        key_eq_ci(k, "tags")
            && matches!(v, VdfVal::Map(tags) if tags.iter().any(|(_, tv)| {
                matches!(tv, VdfVal::Str(t) if key_eq_ci(t, "Mango"))
            }))
    });
    exe_is_mango || tagged_mango
}

fn upsert_game_shortcut_bytes(
    existing: Option<&[u8]>,
    exe: &Path,
    icon_path: &Path,
    app_name: &str,
    game_id: &str,
    launch_options: &str,
    platform: &str,
) -> Result<(Vec<u8>, u32), String> {
    let clean_name: String = app_name.chars().filter(|c| !c.is_control()).collect();
    let app_name = if clean_name.trim().is_empty() { "Mango Game" } else { clean_name.trim() };
    let clean_platform: String = platform.chars().filter(|c| !c.is_control()).collect();
    let exe_str = sanitize_vdf_path(&exe.to_string_lossy());
    let dir_str = sanitize_vdf_path(
        &exe.parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let quoted_exe = format!("\"{}\"", exe_str);
    let quoted_dir = format!("\"{}\"", dir_str);
    let icon_str = sanitize_vdf_path(&icon_path.to_string_lossy());
    let computed_app_id = steam_shortcut_appid(&quoted_exe, app_name);

    let mut shortcuts_list: Vec<(Vec<u8>, VdfVal)> = if let Some(bytes) = existing.filter(|b| !b.is_empty()) {
        let mut pos = 0;
        let root = parse_map(bytes, &mut pos)?;
        root.into_iter()
            .find_map(|(k, v)| {
                if key_eq_ci(&k, "shortcuts") {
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

    let final_app_id = if let Some((_, VdfVal::Map(existing_fields))) = shortcuts_list
        .iter_mut()
        .find(|(_, v)| entry_matches_mango_game(v, &quoted_exe, game_id))
    {
        let kept_id = existing_nonzero_appid(existing_fields).unwrap_or(computed_app_id);
        set_or_push_field(existing_fields, "appid", VdfVal::U32(kept_id));
        set_or_push_field(existing_fields, "AppName", VdfVal::Str(b(app_name)));
        set_or_push_field(existing_fields, "Exe", VdfVal::Str(b(&quoted_exe)));
        set_or_push_field(existing_fields, "StartDir", VdfVal::Str(b(&quoted_dir)));
        set_or_push_field(existing_fields, "icon", VdfVal::Str(b(&icon_str)));
        set_or_push_field(existing_fields, "LaunchOptions", VdfVal::Str(b(launch_options)));
        kept_id
    } else {
        let next_num = shortcuts_list
            .iter()
            .filter_map(|(k, _)| std::str::from_utf8(k).ok()?.parse::<u64>().ok())
            .max()
            .map_or(0, |m| m.saturating_add(1));
        let mut tags: Vec<&str> = vec!["Mango"];
        let plat_trimmed = clean_platform.trim();
        if !plat_trimmed.is_empty() {
            tags.push(plat_trimmed);
        }
        shortcuts_list.push((
            b(&next_num.to_string()),
            build_shortcut_entry(
                app_name,
                &quoted_exe,
                &quoted_dir,
                &icon_str,
                launch_options,
                computed_app_id,
                &tags,
            ),
        ));
        computed_app_id
    };

    let root = vec![(b("shortcuts"), VdfVal::Map(shortcuts_list))];
    let mut out = Vec::new();
    write_map(&mut out, &root);
    Ok((out, final_app_id))
}

fn current_mango_exe() -> Result<PathBuf, String> {
    crate::system::own_file().ok_or_else(|| "STEAM_NOT_FOUND".to_string())
}

fn read_game_cover_png(game: &crate::models::GameEntry) -> Option<Vec<u8>> {
    let raw = game.cover_path.as_deref().or(game.icon_path.as_deref())?;
    let path = Path::new(raw);
    if !crate::guards::is_confined_game_image(path, &game.install_dir, &game.data_dir) {
        return None;
    }
    let (bytes, img) = crate::artwork::open_image_with_bytes(path).ok()?;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(bytes);
    }
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// Installs or updates a single Mango game as a non-Steam shortcut (`Mango --play <id>`) in every
/// user profile under `steam_root`, including Steam grid artwork from the game's cover.
pub fn install_game_in_steam_root(
    steam_root: &Path,
    exe: &Path,
    game: &crate::models::GameEntry,
) -> Result<SteamShortcutResult, String> {
    if !crate::artwork::is_safe_game_id(&game.id) {
        return Err("INVALID_GAME_ID".into());
    }
    let _vdf_guard = STEAM_VDF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
            if name != "0" && !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()) {
                config_dirs.push(path.join("config"));
            }
        }
    }
    if config_dirs.is_empty() {
        return Err("STEAM_NOT_FOUND".into());
    }

    let launch_options = format!("{} {}", crate::backstage::PLAY, game.id);
    let cover_png = read_game_cover_png(game);
    let has_real_cover = cover_png.is_some();
    let icon_bytes: &[u8] = cover_png.as_deref().unwrap_or(MANGO_ICON_PNG);

    // Prepare every profile in memory before mutating disk so a corrupt/locked VDF fails cleanly
    let mut prepared = Vec::with_capacity(config_dirs.len());
    for cfg_dir in config_dirs {
        let grid_dir = cfg_dir.join("grid");
        let icon_file = grid_dir.join(format!("mango-game-{}.png", game.id));
        let vdf_path = cfg_dir.join("shortcuts.vdf");
        let existing = read_vdf_for_write(&vdf_path)?;
        let (bytes, app_id) = upsert_game_shortcut_bytes(
            existing.as_deref(),
            exe,
            &icon_file,
            &game.name,
            &game.id,
            &launch_options,
            &game.platform,
        )?;
        prepared.push((cfg_dir, grid_dir, vdf_path, existing.is_some(), bytes, app_id));
    }

    let mut updated = 0usize;
    let mut final_app_id = 0u32;
    let icon_name = format!("mango-game-{}.png", game.id);
    for (cfg_dir, grid_dir, vdf_path, had_existing, bytes, app_id) in prepared {
        fs::create_dir_all(&cfg_dir)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", cfg_dir.display(), e))?;
        let _ = fs::create_dir_all(&grid_dir);
        write_grid_file_safe(&grid_dir, &icon_name, icon_bytes, has_real_cover);

        if had_existing {
            let bak = cfg_dir.join("shortcuts.vdf.bak");
            if !bak.exists() {
                let _ = fs::copy(&vdf_path, &bak);
            }
        }

        write_atomic(&vdf_path, &bytes)?;

        for suffix in ["p.png", ".png"] {
            write_grid_file_safe(
                &grid_dir,
                &format!("{app_id}{suffix}"),
                icon_bytes,
                has_real_cover,
            );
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
    let exe = current_mango_exe()?;
    let mut first_real_err: Option<String> = None;
    for root in detect_steam_roots() {
        match install_in_steam_root(&root, &exe) {
            Ok(res) => return Ok(res),
            Err(e) if e != "STEAM_NOT_FOUND" && first_real_err.is_none() => first_real_err = Some(e),
            Err(_) => {}
        }
    }
    Err(first_real_err.unwrap_or_else(|| "STEAM_NOT_FOUND".into()))
}

/// Adds or updates a single library game in Steam via `Mango --play <game.id>`.
pub fn add_game_to_steam(game: &crate::models::GameEntry) -> Result<SteamShortcutResult, String> {
    if !crate::artwork::is_safe_game_id(&game.id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exe = current_mango_exe()?;
    let mut first_real_err: Option<String> = None;
    for root in detect_steam_roots() {
        match install_game_in_steam_root(&root, &exe, game) {
            Ok(res) => return Ok(res),
            Err(e) if e != "STEAM_NOT_FOUND" && first_real_err.is_none() => first_real_err = Some(e),
            Err(_) => {}
        }
    }
    Err(first_real_err.unwrap_or_else(|| "STEAM_NOT_FOUND".into()))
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
            (b("appid"), VdfVal::U32(0x8000_1234)),
            (b("AppName"), VdfVal::Str(b("Other Game"))),
            (b("Exe"), VdfVal::Str(b("\"/opt/other\""))),
        ]);
        let mut seed = Vec::new();
        write_map(
            &mut seed,
            &[(b("shortcuts"), VdfVal::Map(vec![(b("0"), existing_entry)]))],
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
            .find_map(|(k, v)| key_eq_ci(k, "Exe").then_some(v))
            .unwrap();
        assert_eq!(exe_field, &VdfVal::Str(b(&format!("\"{}\"", exe2.display()))));

        // Empty root without userdata fails cleanly with coded error
        let missing = root.join("no-steam");
        assert_eq!(install_in_steam_root(&missing, &exe2).unwrap_err(), "STEAM_NOT_FOUND");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preserves_sparse_indices_cp1252_bytes_and_custom_mango_fields() {
        // BLUE-BE-04: Sparse keys ["0", "2"] with raw CP1252 bytes and typed fields must never
        // collide on index "2" or corrupt non-UTF-8 bytes; updating Mango preserves LaunchOptions & tags.
        let root = std::env::temp_dir().join(format!("mango-steam-sparse-{}", uuid::Uuid::new_v4()));
        let profile = root.join("userdata/999999/config");
        fs::create_dir_all(&profile).unwrap();

        let cp1252_name = b"Pok\xe9mon Colosseum".to_vec(); // raw 0xE9 byte (invalid UTF-8)
        let entry0 = VdfVal::Map(vec![
            (b("appid"), VdfVal::U32(0x8000_0001)),
            (b("AppName"), VdfVal::Str(b("Zero"))),
            (b("Exe"), VdfVal::Str(b("\"/opt/zero\""))),
        ]);
        let entry2 = VdfVal::Map(vec![
            (b("appid"), VdfVal::U32(0x8000_0002)),
            (b("AppName"), VdfVal::Str(cp1252_name.clone())),
            (b("Exe"), VdfVal::Str(b("\"/opt/poke\""))),
            (b("CustomFloat"), VdfVal::Fixed4(0x03, [0x00, 0x00, 0x80, 0x3F])),
        ]);
        let mut seed = Vec::new();
        write_map(
            &mut seed,
            &[(
                b("shortcuts"),
                VdfVal::Map(vec![(b("0"), entry0), (b("2"), entry2)]),
            )],
        );
        fs::write(profile.join("shortcuts.vdf"), &seed).unwrap();

        let exe1 = root.join("Mango-1.exe");
        install_in_steam_root(&root, &exe1).unwrap();

        // Read back, verify Mango got key "3", entry "2" still holds raw CP1252 bytes untouched,
        // and inject user LaunchOptions + tags into Mango's entry before re-running.
        let bytes1 = fs::read(profile.join("shortcuts.vdf")).unwrap();
        let mut pos = 0;
        let mut parsed1 = parse_map(&bytes1, &mut pos).unwrap();
        {
            let VdfVal::Map(shortcuts) = &mut parsed1[0].1 else {
                panic!("expected shortcuts map");
            };
            assert_eq!(shortcuts.len(), 3);
            assert_eq!(shortcuts[1].0, b("2"));
            assert_eq!(shortcuts[2].0, b("3"), "sparse indices [0, 2] must place Mango at 3");
            let VdfVal::Map(fields2) = &shortcuts[1].1 else {
                panic!("expected map for entry 2");
            };
            let raw_name = fields2
                .iter()
                .find_map(|(k, v)| key_eq_ci(k, "AppName").then_some(v))
                .unwrap();
            assert_eq!(raw_name, &VdfVal::Str(cp1252_name.clone()));

            // Customize Mango's entry with user-set LaunchOptions and tags
            let VdfVal::Map(mango_fields) = &mut shortcuts[2].1 else {
                panic!("expected mango map");
            };
            set_or_push_field(mango_fields, "LaunchOptions", VdfVal::Str(b("PROTON_LOG=1 %command%")));
            set_or_push_field(
                mango_fields,
                "tags",
                VdfVal::Map(vec![(b("0"), VdfVal::Str(b("Nintendo")))]),
            );
        }
        let mut customized = Vec::new();
        write_map(&mut customized, &parsed1);
        fs::write(profile.join("shortcuts.vdf"), &customized).unwrap();

        // Updating Mango's path must preserve LaunchOptions, tags, and entry "2"'s CP1252 bytes
        let exe2 = root.join("Mango-2.exe");
        install_in_steam_root(&root, &exe2).unwrap();

        let bytes2 = fs::read(profile.join("shortcuts.vdf")).unwrap();
        let mut pos2 = 0;
        let parsed2 = parse_map(&bytes2, &mut pos2).unwrap();
        let VdfVal::Map(shortcuts2) = &parsed2[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts2.len(), 3);
        let VdfVal::Map(mango_after) = &shortcuts2[2].1 else {
            panic!("expected mango map");
        };
        assert_eq!(
            mango_after.iter().find_map(|(k, v)| key_eq_ci(k, "LaunchOptions").then_some(v)),
            Some(&VdfVal::Str(b("PROTON_LOG=1 %command%")))
        );
        assert_eq!(
            mango_after.iter().find_map(|(k, v)| key_eq_ci(k, "tags").then_some(v)),
            Some(&VdfVal::Map(vec![(b("0"), VdfVal::Str(b("Nintendo")))]))
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn adds_and_updates_individual_game_shortcut_in_steam() {
        let root = std::env::temp_dir().join(format!("mango-steam-game-{}", uuid::Uuid::new_v4()));
        let profile = root.join("userdata/424242/config");
        let game_dir = root.join("game");
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(&game_dir).unwrap();

        let cover = game_dir.join("cover.png");
        fs::write(&cover, MANGO_ICON_PNG).unwrap();

        let mut game: crate::models::GameEntry = serde_json::from_value(serde_json::json!({
            "id": "sw2-040074a01bf12000",
            "name": "Donkey Kong Bananza",
            "platform": "Switch 2",
            "adapter": "emulated",
            "install_dir": game_dir.to_string_lossy(),
            "data_dir": game_dir.to_string_lossy(),
            "exe_path": "",
            "launch_args": [],
            "launch_env": {},
            "cover_path": cover.to_string_lossy(),
            "accent_color": "#FF6B4A",
            "playtime_seconds": 0,
            "settings_schema": [],
            "prepare_args": [],
            "manual": false,
            "hidden": false
        }))
        .unwrap();

        let exe = root.join("Mango.exe");
        let res1 = install_game_in_steam_root(&root, &exe, &game).unwrap();
        assert_eq!(res1.updated_profiles, 1);
        assert!(profile.join(format!("grid/{}p.png", res1.app_id)).is_file());
        assert!(profile.join(format!("grid/{}.png", res1.app_id)).is_file());

        // Renaming the game updates the same --play <id> entry in-place without duplicating it
        game.name = "DK Bananza".into();
        let res2 = install_game_in_steam_root(&root, &exe, &game).unwrap();
        assert_eq!(res2.updated_profiles, 1);

        let bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
        let mut pos = 0;
        let parsed = parse_map(&bytes, &mut pos).unwrap();
        let VdfVal::Map(shortcuts) = &parsed[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts.len(), 1);
        let VdfVal::Map(fields) = &shortcuts[0].1 else {
            panic!("expected game map");
        };
        assert_eq!(
            fields.iter().find_map(|(k, v)| key_eq_ci(k, "AppName").then_some(v)),
            Some(&VdfVal::Str(b("DK Bananza")))
        );
        assert_eq!(
            fields.iter().find_map(|(k, v)| key_eq_ci(k, "LaunchOptions").then_some(v)),
            Some(&VdfVal::Str(b("--play sw2-040074a01bf12000")))
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_overwrite_when_shortcuts_vdf_unreadable_and_propagates_real_errors() {
        let root = std::env::temp_dir().join(format!("mango-steam-unreadable-{}", uuid::Uuid::new_v4()));
        let profile = root.join("userdata/111111/config");
        fs::create_dir_all(&profile).unwrap();

        // Replacing shortcuts.vdf with a directory simulates an unreadable path (IsADirectory / AccessDenied)
        let vdf_dir = profile.join("shortcuts.vdf");
        fs::create_dir_all(&vdf_dir).unwrap();
        let exe = root.join("Mango.exe");
        let err = install_in_steam_root(&root, &exe).unwrap_err();
        assert!(err.starts_with("FILE_READ_FAILED|"), "unexpected err: {err}");
        assert!(vdf_dir.is_dir(), "unreadable shortcuts.vdf must not be replaced");

        // Second profile corrupt VDF stops first profile from being mutated (two-phase write)
        let root2 = std::env::temp_dir().join(format!("mango-steam-2phase-{}", uuid::Uuid::new_v4()));
        let p1 = root2.join("userdata/100001/config");
        let p2 = root2.join("userdata/100002/config");
        fs::create_dir_all(&p1).unwrap();
        fs::create_dir_all(&p2).unwrap();
        fs::write(p2.join("shortcuts.vdf"), b"\x00shortcuts\x00\xFFinvalid").unwrap();
        let err2 = install_in_steam_root(&root2, &exe).unwrap_err();
        assert_eq!(err2, "SHORTCUTS_VDF_INVALID");
        assert!(
            !p1.join("shortcuts.vdf").exists(),
            "first profile must remain untouched when second profile fails parse"
        );

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }

    #[test]
    fn sanitizes_nul_in_tags_bounds_vdf_depth_and_rejects_truncated_nested_map() {
        // Depth > 16 is rejected cleanly without stack overflow
        let mut deep = Vec::new();
        for _ in 0..20 {
            deep.push(VDF_MAP);
            deep.extend_from_slice(b"a\0");
        }
        let mut pos = 0;
        assert_eq!(parse_map(&deep, &mut pos).unwrap_err(), "SHORTCUTS_VDF_INVALID");

        // Truncated nested map missing VDF_END before EOF is rejected
        let truncated = b"\x00shortcuts\x00\x000\x00\x01AppName\x00Game\x00";
        let mut pos2 = 0;
        assert_eq!(parse_map(truncated, &mut pos2).unwrap_err(), "SHORTCUTS_VDF_INVALID");

        // Embedded NULs in write_cstr_bytes and control chars in platform are stripped
        let mut out = Vec::new();
        write_cstr_bytes(&mut out, b"bad\0tag");
        assert_eq!(out, b"badtag\0");

        let (vdf_bytes, _) = upsert_game_shortcut_bytes(
            None,
            Path::new("/opt/Mango"),
            Path::new("/opt/icon.png"),
            "Game\0Name",
            "game-1",
            "--play game-1",
            "Switch\0\n2",
        )
        .unwrap();
        let mut pos3 = 0;
        assert!(parse_map(&vdf_bytes, &mut pos3).is_ok());
    }

    #[test]
    fn preserves_existing_appid_avoids_mango_game_collision_and_caps_cover_image() {
        let root = std::env::temp_dir().join(format!("mango-steam-collide-{}", uuid::Uuid::new_v4()));
        let profile = root.join("userdata/55555/config");
        fs::create_dir_all(&profile).unwrap();

        let game: crate::models::GameEntry = serde_json::from_value(serde_json::json!({
            "id": "game-mango-title",
            "name": "Mango",
            "platform": "N64",
            "adapter": "recomp_manifest",
            "install_dir": root.to_string_lossy(),
            "data_dir": root.to_string_lossy(),
            "exe_path": "",
            "launch_args": [],
            "launch_env": {},
            "accent_color": "#FF6B4A",
            "playtime_seconds": 0,
            "settings_schema": [],
            "prepare_args": [],
            "manual": false,
            "hidden": false
        }))
        .unwrap();

        let exe1 = root.join("Mango-v1.exe");
        let exe2 = root.join("Mango-v2.exe");

        // Add a game literally named "Mango", then add Mango itself -> MUST stay 2 separate entries!
        let g1 = install_game_in_steam_root(&root, &exe1, &game).unwrap();
        let m1 = install_in_steam_root(&root, &exe1).unwrap();
        // Updating Mango to a new path preserves its original appid
        let m2 = install_in_steam_root(&root, &exe2).unwrap();
        assert_eq!(m2.app_id, m1.app_id, "existing non-zero appid must be preserved on move");

        // Updating the game with a new name preserves its original appid too
        let mut renamed = game.clone();
        renamed.name = "Mango DX".into();
        let g2 = install_game_in_steam_root(&root, &exe2, &renamed).unwrap();
        assert_eq!(g2.app_id, g1.app_id, "existing game appid must be preserved on rename");

        let bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
        let mut pos = 0;
        let parsed = parse_map(&bytes, &mut pos).unwrap();
        let VdfVal::Map(shortcuts) = &parsed[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts.len(), 2, "game named Mango and Mango launcher must never collide");

        // Oversized cover (> 20 MiB) or invalid cover returns None instead of panicking/OOM
        let mut bad_cover_game = game.clone();
        let bad_png = root.join("corrupt.png");
        fs::write(&bad_png, b"not-a-valid-image").unwrap();
        bad_cover_game.cover_path = Some(bad_png.to_string_lossy().into_owned());
        assert!(read_game_cover_png(&bad_cover_game).is_none());

        let _ = fs::remove_dir_all(&root);
    }
}
