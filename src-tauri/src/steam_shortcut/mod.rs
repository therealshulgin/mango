//! Adds or updates Mango as a non-Steam shortcut in Steam's binary `shortcuts.vdf` so players on
//! Windows Big Picture, Linux, and Steam Deck (Gaming Mode) can launch Mango straight from Steam.
//!
//! Uses a clean, self-contained binary VDF parser/writer that preserves every existing non-Steam
//! shortcut untouched and writes atomically with a one-time `.bak` safety copy.

use crate::config::write_atomic;
use crate::models::SteamShortcutResult;
use std::fs;
use std::path::{Path, PathBuf};

mod vdf;
#[allow(unused_imports)]
use self::vdf::*;

const MANGO_ICON_PNG: &[u8] = include_bytes!("../../icons/128x128@2x.png");

/// Serializes read-modify-write mutations to Steam's `shortcuts.vdf`.
static STEAM_VDF_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
        // The picture Mango gave the shortcut the last time: another one was chosen in Steam, and stays
        let given_before = fs::read(grid_dir.join(&icon_name)).ok();
        write_grid_file_safe(&grid_dir, &icon_name, icon_bytes, has_real_cover);

        if had_existing {
            let bak = cfg_dir.join("shortcuts.vdf.bak");
            if !bak.exists() {
                let _ = fs::copy(&vdf_path, &bak);
            }
        }

        write_atomic(&vdf_path, &bytes)?;

        for suffix in ["p.png", ".png"] {
            let name = format!("{app_id}{suffix}");
            let ours = fs::read(grid_dir.join(&name))
                .map_or(true, |now| now == MANGO_ICON_PNG || given_before.as_deref() == Some(&now[..]));
            write_grid_file_safe(&grid_dir, &name, icon_bytes, has_real_cover && ours);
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
mod tests;
