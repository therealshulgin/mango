use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Splits `"section/key"` -> `(Some("section"), "key")`, or `"key"` -> `(None, "key")`.
fn split_key(spec: &str) -> (Option<&str>, &str) {
    if let Some((sec, k)) = spec.split_once('/') {
        (Some(sec.trim()), k.trim())
    } else {
        (None, spec.trim())
    }
}

/// Reads active (uncommented) key/value pairs from an INI file.
/// Returns a map keyed both by `"key"` (lowercase) and `"section/key"` (lowercase).
pub fn read_ini_map(path: &Path) -> Result<HashMap<String, String>, String> {
    if !path.is_file() {
        return Ok(HashMap::new());
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut values = HashMap::new();
    let mut current_section: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current_section = Some(line[1..line.len() - 1].trim().to_lowercase());
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_lowercase();
            let val = v.trim().trim_matches('"').to_string();
            values.insert(key.clone(), val.clone());
            if let Some(sec) = &current_section {
                values.insert(format!("{}/{}", sec, key), val);
            }
        }
    }
    Ok(values)
}

/// Non-destructively updates INI keys while preserving all comments, blank lines, and ordering.
pub fn write_ini_updates(path: &Path, updates: &HashMap<String, String>) -> Result<(), String> {
    let original = if path.is_file() {
        fs::read_to_string(path).map_err(|e| e.to_string())?
    } else {
        String::new()
    };

    let mut lines: Vec<String> = original.lines().map(|l| l.to_string()).collect();

    for (raw_spec, new_val) in updates {
        let (target_section, target_key) = split_key(raw_spec);
        let target_key_lc = target_key.to_lowercase();
        let target_sec_lc = target_section.map(|s| s.to_lowercase());

        // 1. Try replacing the last active line matching target_key (and section if specified)
        let mut active_idx: Option<usize> = None;
        let mut commented_idx: Option<usize> = None;
        let mut section_header_idx: Option<usize> = None;
        let mut current_sec: Option<String> = None;

        for (i, raw_line) in lines.iter().enumerate() {
            let trimmed = raw_line.trim().trim_start_matches('\u{feff}');
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                let sec_name = trimmed[1..trimmed.len() - 1].trim().to_lowercase();
                if target_sec_lc.as_deref() == Some(sec_name.as_str()) {
                    section_header_idx = Some(i);
                }
                current_sec = Some(sec_name);
                continue;
            }
            let section_matches = match &target_sec_lc {
                Some(want) => current_sec.as_deref() == Some(want.as_str()),
                None => true,
            };
            if !section_matches {
                continue;
            }
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                let uncommented = trimmed.trim_start_matches(|c| c == '#' || c == ';' || c == ' ');
                if let Some((k, _)) = uncommented.split_once('=') {
                    if k.trim().eq_ignore_ascii_case(&target_key_lc) {
                        commented_idx = Some(i);
                    }
                }
            } else if let Some((k, _)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case(&target_key_lc) {
                    active_idx = Some(i);
                }
            }
        }

        let formatted = format!("{} = {}", target_key, new_val);
        if let Some(idx) = active_idx {
            lines[idx] = formatted;
        } else if let Some(idx) = commented_idx {
            // Keep the commented default line intact and insert the active override right beneath it
            lines.insert(idx + 1, formatted);
        } else if let Some(sec_idx) = section_header_idx {
            lines.insert(sec_idx + 1, formatted);
        } else {
            if !lines.is_empty() && !lines.last().unwrap().trim().is_empty() {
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
    let output = lines.join("\n") + "\n";
    let tmp = path.with_extension("ini.mango.tmp");
    fs::write(&tmp, output).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}
