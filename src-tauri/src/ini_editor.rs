use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

/// Serializes every read-modify-write cycle so concurrent IPC calls cannot clobber each other.
static INI_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// A settings file's text, and whether it is in the Windows code page rather than in UTF-8: a game
/// started from an account with an accent writes its paths so (`C:\Users\Rémi\...`). Each byte is
/// then the character of the same number, and goes back as that byte: the game finds its own file.
fn read_ini_text(path: &Path) -> Result<(String, bool), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    Ok(match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => (e.into_bytes().into_iter().map(char::from).collect(), true),
    })
}

/// Splits `"section/key"` -> `(Some("section"), "key")`, or `"key"` -> `(None, "key")`.
fn split_key(spec: &str) -> (Option<&str>, &str) {
    if let Some((sec, k)) = spec.split_once('/') {
        (Some(sec.trim()), k.trim())
    } else {
        (None, spec.trim())
    }
}

/// Removes a trailing `; comment` / `# comment` that is preceded by whitespace and outside double quotes.
fn strip_inline_comment(raw: &str) -> &str {
    let mut in_quotes = false;
    let mut prev_ws = false;
    for (i, c) in raw.char_indices() {
        match c {
            '"' => in_quotes = !in_quotes,
            ';' | '#' if !in_quotes && prev_ws => return raw[..i].trim_end(),
            _ => {}
        }
        prev_ws = c.is_whitespace();
    }
    raw
}

fn section_name(trimmed: &str) -> Option<String> {
    if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
        Some(trimmed[1..trimmed.len() - 1].trim().to_lowercase())
    } else {
        None
    }
}

/// Reads active (uncommented) key/value pairs from an INI file.
/// Returns a map keyed both by `"key"` (lowercase) and `"section/key"` (lowercase).
/// A bare `"key"` resolves to the global (section-less) value if any, else the first occurrence.
pub fn read_ini_map(path: &Path) -> Result<HashMap<String, String>, String> {
    if !path.is_file() {
        return Ok(HashMap::new());
    }
    let (content, _) = read_ini_text(path)?;
    let mut values = HashMap::new();
    let mut current_section: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(sec) = section_name(line) {
            current_section = Some(sec);
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_lowercase();
            let val = strip_inline_comment(v.trim()).trim().trim_matches('"').to_string();
            match &current_section {
                Some(sec) => {
                    values.insert(format!("{}/{}", sec, key), val.clone());
                    values.entry(key).or_insert(val);
                }
                None => {
                    values.insert(key, val);
                }
            }
        }
    }
    Ok(values)
}

/// Replaces a game's settings file. One the player made read-only stays as it is.
fn replace(path: &Path, output: &[u8]) -> Result<(), String> {
    if fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly()) {
        return Err(format!("FILE_READ_ONLY|{}", path.display()));
    }
    crate::config::write_atomic(path, output)
}

/// True for the settings files Mango may write into (`.ini`, `.cfg`, `.conf`): never a script
/// or a file another program runs (`.pth`, `.js`, `.bat`...), whatever a manifest or an older
/// library entry names.
pub fn is_ini_like(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["ini", "cfg", "conf"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Section and key names Mango writes: plain identifiers such as `frame rate` or `fps_limit`.
fn is_ini_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ' '))
}

/// Non-destructively updates INI keys while preserving all comments, blank lines, and ordering.
pub fn write_ini_updates(path: &Path, updates: &HashMap<String, String>) -> Result<(), String> {
    if !is_ini_like(path) {
        return Err(format!("INI_REFUSED|{}", path.display()));
    }
    for (k, v) in updates {
        if k.contains(['\r', '\n']) || v.contains(['\r', '\n']) {
            return Err("INI_LINE_BREAK".into());
        }
        let (section, key) = split_key(k);
        if !is_ini_name(key) || section.is_some_and(|s| !is_ini_name(s)) {
            return Err(format!("INI_KEY_INVALID|{}", k));
        }
    }

    let _guard = INI_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let (original, code_page) = if path.is_file() {
        read_ini_text(path)?
    } else {
        (String::new(), false)
    };
    let newline = if original.contains("\r\n") || (original.is_empty() && cfg!(windows)) {
        "\r\n"
    } else {
        "\n"
    };

    let mut lines: Vec<String> = original.lines().map(|l| l.to_string()).collect();
    // A key the file does not have yet is written as its other keys are: `key=value` or `key = value`
    let file_joiner = lines
        .iter()
        .map(|l| l.trim())
        .filter(|t| !t.starts_with(['#', ';', '[']))
        .find_map(joiner_of)
        .unwrap_or_else(|| " = ".to_string());

    // Apply in a stable order so repeated runs produce identical files
    let mut specs: Vec<(&String, &String)> = updates.iter().collect();
    specs.sort_by(|a, b| a.0.cmp(b.0));

    for (raw_spec, new_val) in specs {
        let (target_section, target_key) = split_key(raw_spec);
        let target_sec_lc = target_section.map(|s| s.to_lowercase());

        let mut active_idx: Option<usize> = None;
        let mut commented_idx: Option<usize> = None;
        // Section-less specs prefer a global key, then fall back to the first match in any section
        let mut global_active: Option<usize> = None;
        let mut global_commented: Option<usize> = None;
        let mut any_active: Option<usize> = None;
        let mut section_header_idx: Option<usize> = None;
        let mut first_section_idx: Option<usize> = None;
        let mut current_sec: Option<String> = None;

        for (i, raw_line) in lines.iter().enumerate() {
            let trimmed = raw_line.trim().trim_start_matches('\u{feff}');
            if let Some(sec_name) = section_name(trimmed) {
                if first_section_idx.is_none() {
                    first_section_idx = Some(i);
                }
                if target_sec_lc.as_deref() == Some(sec_name.as_str()) {
                    section_header_idx = Some(i);
                }
                current_sec = Some(sec_name);
                continue;
            }
            let in_target = match &target_sec_lc {
                Some(want) => current_sec.as_deref() == Some(want.as_str()),
                None => current_sec.is_none(),
            };
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                let uncommented = trimmed.trim_start_matches(['#', ';', ' ']);
                if let Some((k, _)) = uncommented.split_once('=') {
                    if k.trim().eq_ignore_ascii_case(target_key) && in_target {
                        if target_sec_lc.is_some() {
                            commented_idx = Some(i);
                        } else {
                            global_commented = Some(i);
                        }
                    }
                }
            } else if let Some((k, _)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case(target_key) {
                    if in_target {
                        if target_sec_lc.is_some() {
                            active_idx = Some(i);
                        } else {
                            global_active = Some(i);
                        }
                    } else if target_sec_lc.is_none() && any_active.is_none() {
                        any_active = Some(i);
                    }
                }
            }
        }
        if target_sec_lc.is_none() {
            active_idx = global_active.or(any_active);
            commented_idx = global_commented;
        }

        // As the line it replaces was written: a game may not read `key = value` where it wrote `key=value`
        // (HeyListen and Hookshot's hookshot_options.ini kept their window for that)
        let joiner = active_idx.and_then(|i| joiner_of(lines[i].trim())).unwrap_or_else(|| file_joiner.clone());
        let formatted = format!("{target_key}{joiner}{new_val}");
        if let Some(idx) = active_idx {
            lines[idx] = formatted;
        } else if let Some(idx) = commented_idx {
            // Keep the commented default line intact and insert the active override right beneath it
            lines.insert(idx + 1, formatted);
        } else if let Some(sec_idx) = section_header_idx {
            lines.insert(sec_idx + 1, formatted);
        } else if target_section.is_none() {
            // Global keys must live before the first [section] header
            match first_section_idx {
                Some(0) if lines[0].starts_with('\u{feff}') => {
                    lines[0] = lines[0].trim_start_matches('\u{feff}').to_string();
                    lines.insert(0, format!("\u{feff}{}", formatted));
                }
                Some(first) => lines.insert(first, formatted),
                None => lines.push(formatted),
            }
        } else {
            if lines.last().map(|l| !l.trim().is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            if let Some(sec) = target_section {
                lines.push(format!("[{}]", sec));
            }
            lines.push(formatted);
        }
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let output = lines.join(newline) + newline;
    if !code_page {
        return replace(path, output.as_bytes());
    }
    let bytes: Result<Vec<u8>, _> = output.chars().map(u8::try_from).collect();
    replace(path, &bytes.map_err(|_| format!("INI_REFUSED|{}", path.display()))?)
}

/// What stands between a key and its value in `line`: `=`, ` = `, `= ` or ` =`.
fn joiner_of(line: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    let before = if key.ends_with([' ', '\t']) { " " } else { "" };
    let after = if value.starts_with([' ', '\t']) { " " } else { "" };
    Some(format!("{before}={after}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_the_way_its_file_writes_it() {
        let dir = std::env::temp_dir().join(format!("mango-ini-style-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let set = |file: &Path, key: &str, value: &str| {
            write_ini_updates(file, &HashMap::from([(key.to_string(), value.to_string())])).unwrap();
            fs::read_to_string(file).unwrap()
        };
        // HeyListen writes key=value and reads nothing else
        let tight = dir.join("hookshot_options.ini");
        fs::write(&tight, "quality_preset=0\nfullscreen=0\nvsync=0\n").unwrap();
        assert_eq!(set(&tight, "fullscreen", "1"), "quality_preset=0\nfullscreen=1\nvsync=0\n");
        assert_eq!(set(&tight, "hdr", "0"), "quality_preset=0\nfullscreen=1\nvsync=0\nhdr=0\n", "a new key as the others");
        // Savage Wind and the Switch recomps write key = value
        let spaced = dir.join("savagewind.ini");
        fs::write(&spaced, "# settings\nfullscreen = 0\nvsync = fast\n").unwrap();
        assert_eq!(set(&spaced, "fullscreen", "1"), "# settings\nfullscreen = 1\nvsync = fast\n");
        // A section written tight keeps it too; an empty file gets key = value
        let sectioned = dir.join("pd.ini");
        fs::write(&sectioned, "[Video]\nDefaultFullscreen=0\n").unwrap();
        assert_eq!(set(&sectioned, "Video/DefaultFullscreen", "1"), "[Video]\nDefaultFullscreen=1\n");
        assert_eq!(set(&dir.join("new.ini"), "display/fullscreen", "1").replace("\r\n", "\n"), "[display]\nfullscreen = 1\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_settings_file_in_the_windows_code_page_stays_in_it() {
        // A game started by Rémi: neither its graphics nor the order of its mods could be set, and
        // saving it in UTF-8 would have broken the path for the game (R2-EXEC-10)
        let dir = std::env::temp_dir().join(format!("mango-ini-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("game.ini");
        fs::write(&ini, b"data = C:\\Users\\R\xe9mi\r\nfullscreen = 0\r\n").unwrap();
        let map = read_ini_map(&ini).unwrap();
        assert_eq!((&*map["data"], &*map["fullscreen"]), ("C:\\Users\\Rémi", "0"));

        let set = |value: &str| HashMap::from([("fullscreen".to_string(), value.to_string())]);
        write_ini_updates(&ini, &set("1")).unwrap();
        let saved = b"data = C:\\Users\\R\xe9mi\r\nfullscreen = 1\r\n";
        assert_eq!(fs::read(&ini).unwrap(), saved);
        // What the code page has no letter for is refused, and the file left as it was
        assert!(write_ini_updates(&ini, &set("ポ")).unwrap_err().starts_with("INI_REFUSED|"));
        assert_eq!(fs::read(&ini).unwrap(), saved);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_only_plain_keys_into_settings_files() {
        // A manifest chooses these keys: they must stay identifiers (EXEC-01)
        let dir = std::env::temp_dir().join(format!("mango-ini-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("game.ini");
        let ok: HashMap<String, String> = [
            ("display/fullscreen", "1"),
            ("frame rate/fps_limit", "60"),
            ("quality_preset", "high"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert!(write_ini_updates(&ini, &ok).is_ok());
        for key in ["import os;os.system('calc');x", "calc & rem", "a]x/fps", "display/a=b"] {
            let bad: HashMap<String, String> = [(key.to_string(), "1".to_string())].into();
            assert!(write_ini_updates(&ini, &bad).is_err(), "{key}");
        }
        // Never a file another program runs
        let pth = dir.join("zz.pth");
        assert!(write_ini_updates(&pth, &ok).is_err());
        assert!(!pth.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
