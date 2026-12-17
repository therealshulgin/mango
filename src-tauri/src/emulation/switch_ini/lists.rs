//! The lists of `qt-config.ini`: the add-ons turned off, and the folders the games are looked for in.

use super::*;

/// Parses the `[DisabledAddOns]` Qt array section of a Switch emulator `qt-config.ini`.
pub fn parse_disabled_addons(ini: &QtIni) -> Vec<(u64, Vec<String>)> {
    let max_entries = ini
        .sections
        .iter()
        .find(|(s, _)| s == "DisabledAddOns")
        .map(|(_, lines)| lines.len())
        .unwrap_or(0)
        .min(1_024);
    let size = ini
        .get("DisabledAddOns", "size")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(max_entries);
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
            .unwrap_or(0)
            .min(max_entries);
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
        .filter_map(|(tid, list)| {
            if *tid == 0 {
                return None;
            }
            let filtered: Vec<String> = list
                .iter()
                .map(|name| {
                    name.chars()
                        .filter(|&c| !matches!(c, '\r' | '\n' | '\0'))
                        .collect::<String>()
                })
                .filter(|s| !s.is_empty())
                .collect();
            (!filtered.is_empty()).then_some((*tid, filtered))
        })
        .collect();
    let lines = ini.section_lines_mut("DisabledAddOns");
    lines.clear();
    lines.push(format!("size={}", cleaned.len()));
    // Eden and Lichii read `title_id` and each `d` with a default: without `\default=false` beside
    // it, they take 0 and "" instead of the value (frontend_common/config.cpp)
    for (idx, (tid, list)) in cleaned.iter().enumerate() {
        let slot = idx + 1;
        lines.push(format!("{slot}\\title_id\\default=false"));
        lines.push(format!("{slot}\\title_id={tid}"));
        lines.push(format!("{slot}\\disabled\\size={}", list.len()));
        for (j, name) in list.iter().enumerate() {
            let d_slot = j + 1;
            let safe = quote_ini_raw(name);
            lines.push(format!("{slot}\\disabled\\{d_slot}\\d\\default=false"));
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
        // Read with a default (qt_config.cpp): without `\default=false`, the subfolders are not looked into
        ini.set_global("UI", &format!("Paths\\gamedirs\\{slot}\\deep_scan"), "true");
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\expanded"), "true");
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\path"), dir);
    }
}

/// The game folders an emulator lists, as it reads them (qt_config.cpp, ReadPathValues): path,
/// deep scan (false unless set), shown expanded (true unless set).
fn listed_game_dirs(ini: &QtIni) -> Vec<(String, String, String)> {
    let size = ini
        .get("UI", "Paths\\gamedirs\\size")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0)
        .min(256);
    let flag = |key: String, default: &str| {
        let set = ini
            .get("UI", &format!("{key}\\default"))
            .is_some_and(|d| d.starts_with(['f', 'F', 'n', 'N', '0']) || d.eq_ignore_ascii_case("off"));
        ini.get("UI", &key).filter(|_| set).unwrap_or_else(|| default.to_string())
    };
    (1..=size)
        .filter_map(|i| {
            let path = ini.get("UI", &format!("Paths\\gamedirs\\{i}\\path")).filter(|p| !p.trim().is_empty())?;
            let deep_scan = flag(format!("Paths\\gamedirs\\{i}\\deep_scan"), "false");
            let expanded = flag(format!("Paths\\gamedirs\\{i}\\expanded"), "true");
            Some((path, deep_scan, expanded))
        })
        .collect()
}

/// `write_game_dirs`, and in the player's own emulator (`theirs`) the folders it listed kept after
/// the dump folders, `SDMC`, `UserNAND` and `SysNAND` included: Eden adds those only to an empty
/// list (qt_config.cpp, ReadPathValues).
pub fn write_game_dirs_of(ini: &mut QtIni, dump_dirs: &[String], theirs: bool) {
    let listed = if theirs { listed_game_dirs(ini) } else { Vec::new() };
    write_game_dirs(ini, dump_dirs);
    if listed.is_empty() {
        return;
    }
    let key = |path: &str| {
        let path = path.trim().replace('\\', "/").trim_end_matches('/').to_string();
        if cfg!(windows) { path.to_lowercase() } else { path }
    };
    let dumps: Vec<String> = listed_game_dirs(ini).iter().map(|(path, ..)| key(path)).collect();
    let kept: Vec<_> = listed.into_iter().filter(|(path, ..)| !dumps.contains(&key(path))).collect();
    for (n, (path, deep_scan, expanded)) in kept.iter().enumerate() {
        let slot = dumps.len() + n + 1;
        ini.set_global("UI", &format!("Paths\\gamedirs\\{slot}\\deep_scan"), deep_scan);
        ini.set_global("UI", &format!("Paths\\gamedirs\\{slot}\\expanded"), expanded);
        ini.set_raw("UI", &format!("Paths\\gamedirs\\{slot}\\path"), path);
    }
    ini.set_raw("UI", "Paths\\gamedirs\\size", &(dumps.len() + kept.len()).to_string());
}
