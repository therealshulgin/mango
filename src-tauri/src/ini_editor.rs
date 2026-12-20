use crate::own_files::{bytes_of, letters_of, Letters};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

/// Serializes every read-modify-write cycle so concurrent IPC calls cannot clobber each other.
static INI_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// A settings file's text, and how it holds its letters: a game started from an account with an accent
/// writes its paths in the Windows code page (`C:\Users\Rémi\...`), another its whole file in two bytes
/// a letter. Each is written again as it was: the game finds its own file. Without one, an empty text.
pub(crate) fn read_text(path: &Path) -> Result<(String, Letters), String> {
    match crate::guards::retrying(|| fs::read(path)) {
        Ok(bytes) => Ok(letters_of(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((String::new(), Letters::Utf8)),
        Err(e) => Err(format!("FILE_READ_FAILED|{}|{e}", path.display())),
    }
}

/// Replaces a game's settings file. One the player made read-only stays as it is, and so does one whose
/// code page has no letter for what it would say.
pub(crate) fn replace_text(path: &Path, text: &str, letters: Letters) -> Result<(), String> {
    if fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly()) {
        return Err(format!("FILE_READ_ONLY|{}", path.display()));
    }
    let bytes = bytes_of(text, letters).ok_or_else(|| format!("INI_REFUSED|{}", path.display()))?;
    crate::config::write_atomic(path, &bytes)
}

/// Splits `"section/key"` -> `(Some("section"), "key")`, or `"key"` -> `(None, "key")`.
fn split_key(spec: &str) -> (Option<&str>, &str) {
    if let Some((sec, k)) = spec.split_once('/') {
        (Some(sec.trim()), k.trim())
    } else {
        (None, spec.trim())
    }
}

/// What comes before a trailing `; comment` or `# comment`: its mark stands alone between two spaces,
/// outside double quotes (`Build #2` is a name).
fn strip_inline_comment(raw: &str) -> &str {
    let mut in_quotes = false;
    let mut prev_ws = false;
    let mut letters = raw.char_indices().peekable();
    while let Some((i, c)) = letters.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            ';' | '#' if !in_quotes && prev_ws && letters.peek().is_none_or(|(_, next)| next.is_whitespace()) => {
                return raw[..i].trim_end();
            }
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
/// Of a key written several times, the last line counts, as in the games that read their file so
/// (Donkey Kong Bananza: "a repeated key: the later line wins"). A bare `"key"` is found in any section.
pub fn read_ini_map(path: &Path) -> Result<HashMap<String, String>, String> {
    let (content, _) = read_text(path)?;
    let mut values = HashMap::new();
    let mut current_section: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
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
            if let Some(sec) = &current_section {
                values.insert(format!("{}/{}", sec, key), val.clone());
            }
            values.insert(key, val);
        }
    }
    Ok(values)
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
    let changes = updates.iter().map(|(name, value)| (name.clone(), Some(value.clone()))).collect();
    change_ini(path, &changes, " = ")
}

/// Where a setting is in a file, by the numbers of its lines.
#[derive(Default)]
struct Place {
    /// Outside any section, and in its own: the last one each time.
    active: Vec<usize>,
    commented: Option<usize>,
    header: Option<usize>,
    first_header: Option<usize>,
}

/// A bare key is looked for in every section. One of a section is looked for outside any too: an earlier
/// Mango wrote some there, and the same setting then stood twice in the file, each with its value (REC-02).
fn place_of(lines: &[String], section: Option<&str>, key: &str) -> Place {
    let mut place = Place::default();
    let (mut outside, mut inside) = (None, None);
    let mut current: Option<String> = None;
    for (i, raw) in lines.iter().enumerate() {
        let line = raw.trim();
        if let Some(name) = section_name(line) {
            place.first_header.get_or_insert(i);
            if section.is_some_and(|wanted| wanted.eq_ignore_ascii_case(&name)) {
                place.header = Some(i);
            }
            current = Some(name);
            continue;
        }
        let text = line.trim_start_matches(['#', ';', ' ']);
        if !text.split_once('=').is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case(key)) {
            continue;
        }
        let here = section.is_none_or(|wanted| current.as_deref().is_some_and(|name| wanted.eq_ignore_ascii_case(name)));
        match (line.starts_with(['#', ';']), &current) {
            (true, _) if here => place.commented = Some(i),
            (false, None) => outside = Some(i),
            (false, Some(_)) if here => inside = Some(i),
            _ => {}
        }
    }
    place.active = outside.into_iter().chain(inside).collect();
    place
}

/// Gives settings their values, or takes them out of the file (`None`), its comments, its blank lines and
/// its order kept. `joiner` stands between a key and its value in a file that has none yet.
pub(crate) fn change_ini(path: &Path, changes: &BTreeMap<String, Option<String>>, joiner: &str) -> Result<(), String> {
    if !is_ini_like(path) {
        return Err(format!("INI_REFUSED|{}", path.display()));
    }
    for (name, value) in changes {
        if name.contains(['\r', '\n']) || value.as_ref().is_some_and(|value| value.contains(['\r', '\n'])) {
            return Err("INI_LINE_BREAK".into());
        }
        let (section, key) = split_key(name);
        if !is_ini_name(key) || section.is_some_and(|s| !is_ini_name(s)) {
            return Err(format!("INI_KEY_INVALID|{}", name));
        }
    }

    let _guard = INI_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let (mut original, letters) = read_text(path)?;
    // Left full of zeros by a power cut: nothing to keep of it but a copy
    if original.contains('\0') {
        crate::own_files::set_aside(path);
        original.clear();
    }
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
        .unwrap_or_else(|| joiner.to_string());

    for (name, value) in changes {
        let (section, key) = split_key(name);
        let place = place_of(&lines, section, key);
        let Some(value) = value else {
            for &line in place.active.iter().rev() {
                lines.remove(line);
            }
            continue;
        };
        if !place.active.is_empty() {
            for &line in &place.active {
                lines[line] = with_value(&lines[line], value);
            }
            continue;
        }
        let written = format!("{key}{file_joiner}{value}");
        if let Some(line) = place.commented {
            // Keep the commented default line intact and insert the active override right beneath it
            lines.insert(line + 1, written);
        } else if let Some(line) = place.header {
            lines.insert(line + 1, written);
        } else if let Some(section) = section {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{section}]"));
            lines.push(written);
        } else {
            // Outside any section: before the first one
            lines.insert(place.first_header.unwrap_or(lines.len()), written);
        }
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let output = if lines.is_empty() { String::new() } else { lines.join(newline) + newline };
    if output == original {
        return Ok(());
    }
    replace_text(path, &output, letters)
}

/// `line` with another value, the rest as the game or the player wrote it: the key's letters, what joins it
/// to its value (HeyListen and Hookshot read no `key = value` where they wrote `key=value`), the comment after.
fn with_value(line: &str, value: &str) -> String {
    let Some((key, old)) = line.split_once('=') else {
        return line.to_string();
    };
    let space = if old.starts_with([' ', '\t']) { " " } else { "" };
    let comment = &old[strip_inline_comment(old).len()..];
    format!("{key}={space}{value}{comment}")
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

    /// `text` once `changes` are made to it, in a file of its own.
    fn changed(text: &str, changes: &[(&str, Option<&str>)]) -> (String, HashMap<String, String>) {
        let path = std::env::temp_dir().join(format!("mango-ini-{}.ini", uuid::Uuid::new_v4()));
        fs::write(&path, text).unwrap();
        for (name, value) in changes {
            change_ini(&path, &BTreeMap::from([(name.to_string(), value.map(String::from))]), " = ").unwrap();
        }
        let read = (fs::read_to_string(&path).unwrap(), read_ini_map(&path).unwrap());
        let _ = fs::remove_file(&path);
        read
    }

    #[test]
    fn a_setting_never_stands_twice_in_its_file() {
        // REC-02: dkb.ini lists its settings, commented, in sections that only group them, and its manifest names them
        // bare. Set in the game's sheet, one went to the top; set by the global graphics, to its section: the game read
        // the last one, the sheet showed the first
        let dkb = "# settings\n\n[display]\n# hdr = 0\n\n[frame rate]\n# fps_limit = 60\n";
        let (text, values) = changed(dkb, &[("hdr", Some("1")), ("display/hdr", Some("0")), ("hdr", Some("1"))]);
        assert_eq!(text, "# settings\n\n[display]\n# hdr = 0\nhdr = 1\n\n[frame rate]\n# fps_limit = 60\n");
        assert_eq!((&*values["hdr"], &*values["display/hdr"]), ("1", "1"));

        // One an earlier Mango left so: both lines say the same from then on, and the sheet shows what the game reads
        let twice = "hdr = 1\n[display]\nhdr = 0\n";
        assert_eq!(changed(twice, &[]).1["hdr"], "0");
        for name in ["hdr", "display/hdr"] {
            assert_eq!(changed(twice, &[(name, Some("2"))]).0, "hdr = 2\n[display]\nhdr = 2\n");
        }
        // The same name in two sections that tell the settings of two players stays two settings
        let players = "[Player1]\nFovY=60\n[Player2]\nFovY=70\n";
        assert_eq!(changed(players, &[("Player1/FovY", Some("90"))]).0, "[Player1]\nFovY=90\n[Player2]\nFovY=70\n");
    }

    #[test]
    fn a_line_keeps_its_comment_and_goes_when_it_is_no_longer_set() {
        let ini = "[display]\nFullScreen = 0 ; the player's note\nname = Build #2\n";
        let (text, values) = changed(ini, &[("display/fullscreen", Some("1"))]);
        assert_eq!(text, "[display]\nFullScreen = 1 ; the player's note\nname = Build #2\n");
        assert_eq!((&*values["fullscreen"], &*values["name"]), ("1", "Build #2"));
        assert_eq!(changed(ini, &[("display/fullscreen", None), ("display/nothing", None)]).0, "[display]\nname = Build #2\n");
    }

    #[test]
    fn a_file_in_two_bytes_a_letter_stays_so() {
        // REC-07: as Windows' own functions write one (Star Fox's lanceur.ini). It was read one byte at a time, and a line
        // in single bytes added to it
        let dir = std::env::temp_dir().join(format!("mango-ini-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for letters in [Letters::Wide, Letters::WideBig, Letters::Marked] {
            let ini = dir.join("game.ini");
            fs::write(&ini, bytes_of("fullscreen=0\r\n[a]\r\nname=é\r\n", letters).unwrap()).unwrap();
            write_ini_updates(&ini, &HashMap::from([("fullscreen".to_string(), "1".to_string())])).unwrap();
            assert_eq!(fs::read(&ini).unwrap(), bytes_of("fullscreen=1\r\n[a]\r\nname=é\r\n", letters).unwrap());
        }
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
