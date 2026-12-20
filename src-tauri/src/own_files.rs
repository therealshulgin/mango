//! The files Mango keeps for the player: their settings, their library, what it knows of its builds. One
//! is read value by value: what this Mango cannot read takes the value a new player has, and the rest
//! stays. A copy is kept of a file read in part, and the player is told. None is written over unread.

use crate::config::{app_data_dir, write_atomic};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// How long a file another program holds (a backup, an antivirus) is waited for.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);
/// The copies kept of one file that could not be read whole, the latest ones.
const COPIES: usize = 5;

/// What the player is told once the window is there: codes the interface words.
static NOTES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn tell(note: String) {
    NOTES.lock().unwrap_or_else(|e| e.into_inner()).push(note);
}

/// True when there is something to tell them of a kind, by how its code starts.
pub fn told_of(kind: &str) -> bool {
    NOTES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|note| note.starts_with(kind))
}

/// What there is to tell the player, each once.
pub fn take_notes() -> Vec<String> {
    std::mem::take(&mut *NOTES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// How a text file holds its letters: in UTF-8, with a mark at its start or not, in two bytes each, or in
/// those of a Windows page, where a byte is the letter of its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Letters {
    Utf8,
    Marked,
    Page,
    Wide,
    WideBig,
}

/// The text of a file, however an editor or a game saved it, and how it did.
pub fn letters_of(bytes: &[u8]) -> (String, Letters) {
    let wide = |number: fn([u8; 2]) -> u16| {
        let letters: Vec<u16> = bytes[2..].chunks_exact(2).map(|pair| number([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&letters)
    };
    match bytes {
        [0xFF, 0xFE, ..] => (wide(u16::from_le_bytes), Letters::Wide),
        [0xFE, 0xFF, ..] => (wide(u16::from_be_bytes), Letters::WideBig),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => match text.strip_prefix('\u{feff}') {
                Some(text) => (text.to_string(), Letters::Marked),
                None => (text.to_string(), Letters::Utf8),
            },
            Err(_) => (bytes.iter().map(|&byte| char::from(byte)).collect(), Letters::Page),
        },
    }
}

/// `text` as a file that holds its letters so. `None` when its page has no letter for one of them.
pub fn bytes_of(text: &str, letters: Letters) -> Option<Vec<u8>> {
    let wide = |mark: [u8; 2], bytes: fn(u16) -> [u8; 2]| mark.into_iter().chain(text.encode_utf16().flat_map(bytes)).collect();
    Some(match letters {
        Letters::Utf8 => text.as_bytes().to_vec(),
        Letters::Marked => [b"\xEF\xBB\xBF", text.as_bytes()].concat(),
        Letters::Page => return text.chars().map(|letter| u8::try_from(letter).ok()).collect(),
        Letters::Wide => wide([0xFF, 0xFE], u16::to_le_bytes),
        Letters::WideBig => wide([0xFE, 0xFF], u16::to_be_bytes),
    })
}

pub fn text_of(bytes: &[u8]) -> String {
    letters_of(bytes).0
}

/// The text of the file, `None` when there is none. One that stays out of reach is an error, never taken
/// for missing: the values of a new player would replace it.
pub fn read(path: &Path) -> Result<Option<String>, String> {
    let until = std::time::Instant::now() + PATIENCE;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(text_of(&bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if std::time::Instant::now() >= until => {
                let code = if crate::guards::held_open(&e) { "FILE_IN_USE" } else { "FILE_READ_FAILED" };
                return Err(format!("{code}|{}|{e}", path.display()));
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// The text of an emulator's settings, empty without any. Of a file a power cut left full of zeros nothing is read,
/// and a copy is kept: it stopped each game of that emulator (EMU-03).
pub fn read_settings(path: &Path) -> Result<String, String> {
    let text = read(path)?.unwrap_or_default();
    if text.contains('\0') {
        set_aside(path);
        return Ok(String::new());
    }
    Ok(text)
}

/// Where the last copy of a file that was read whole is.
fn last_good(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    app_data_dir().join("last-good").join(name.as_ref())
}

/// Keeps `text`, just read whole, for the day the file is damaged. Away from the launch: it may be long to
/// write on a key.
pub fn remember(path: &Path, text: String) {
    let copy = last_good(path);
    std::thread::spawn(move || {
        if fs::read(&copy).map_or(true, |kept| kept != text.as_bytes()) {
            if let Err(e) = write_atomic(&copy, text.as_bytes()) {
                eprintln!("[mango] no copy kept of {}: {e}", copy.display());
            }
        }
    });
}

/// What one of Mango's files holds.
pub enum Held {
    Missing,
    /// Its values, and its text.
    Whole(Value, String),
    /// It is damaged: the values of its last good copy, and the name of the copy kept of it.
    FromCopy(Value, Option<String>),
    /// It is damaged, with no good copy of it.
    Lost(Option<String>),
}

/// The values of the file, or of its last good copy when it is damaged: it is then kept aside.
pub fn read_json(path: &Path) -> Result<Held, String> {
    let Some(text) = read(path)? else {
        return Ok(Held::Missing);
    };
    if let Ok(value) = serde_json::from_str(&text) {
        return Ok(Held::Whole(value, text));
    }
    let aside = set_aside(path);
    let copy = fs::read(last_good(path)).ok().and_then(|bytes| serde_json::from_str(&text_of(&bytes)).ok());
    Ok(match copy {
        Some(value) => Held::FromCopy(value, aside),
        None => Held::Lost(aside),
    })
}

/// What the player is told of a file read in part, taken from its last good copy, or lost.
pub struct Codes {
    pub part: &'static str,
    pub copy: &'static str,
    pub lost: &'static str,
}

/// What the file holds, as `take` reads its values, and whether it was read whole: `take` says whether it
/// left any out. `None` when there is nothing to read: no file, or a damaged one without a good copy.
pub fn load<T>(path: &Path, codes: &Codes, take: impl Fn(Value) -> Option<(T, bool)>) -> Result<Option<(T, bool)>, String> {
    let told = |code: &str, aside: Option<String>| {
        let own = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        tell(format!("{code}|{}", aside.unwrap_or_else(own)));
    };
    Ok(match read_json(path)? {
        Held::Missing => None,
        Held::Lost(aside) => {
            told(codes.lost, aside);
            None
        }
        Held::FromCopy(value, aside) => {
            let taken = take(value);
            told(if taken.is_some() { codes.copy } else { codes.lost }, aside);
            taken.map(|(held, _)| (held, false))
        }
        Held::Whole(value, text) => {
            let taken = take(value);
            match &taken {
                Some((_, true)) => remember(path, text),
                Some((_, false)) => told(codes.part, set_aside(path)),
                None => told(codes.lost, set_aside(path)),
            }
            taken
        }
    })
}

/// Keeps a copy of a file that could not be read whole, named after the day. Its name, if one was made.
pub fn set_aside(path: &Path) -> Option<String> {
    let (stem, kind) = (path.file_stem()?.to_string_lossy().into_owned(), path.extension()?.to_string_lossy().into_owned());
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = format!("{stem}.corrupt-{stamp}.{kind}");
    // Nothing in it (a disk that failed, a power cut): no copy to keep
    if fs::metadata(path).ok()?.len() == 0 {
        return None;
    }
    if let Err(e) = fs::copy(path, path.with_file_name(&name)) {
        eprintln!("[mango] {} could not be read whole, nor copied: {e}", path.display());
        return None;
    }
    eprintln!("[mango] {} could not be read whole: copied as {name}", path.display());
    let mut copies = copies_of(path.parent()?, &stem, &kind);
    copies.sort();
    let extra = copies.len().saturating_sub(COPIES);
    for old in &copies[..extra] {
        let _ = fs::remove_file(old);
    }
    Some(name)
}

fn copies_of(dir: &Path, stem: &str, kind: &str) -> Vec<PathBuf> {
    let (start, end) = (format!("{stem}.corrupt-"), format!(".{kind}"));
    let Ok(files) = fs::read_dir(dir) else {
        return Vec::new();
    };
    files
        .flatten()
        .filter(|file| {
            let name = file.file_name().to_string_lossy().into_owned();
            name.starts_with(&start) && name.ends_with(&end)
        })
        .map(|file| file.path())
        .collect()
}

/// `read` as a `T`, and whether all of it could be read. What could not takes its value in `base`, a whole
/// `T`; in a list or a map, where there is none, it is left out. `None` when `read` is nothing like a `T`.
pub fn mend<T: DeserializeOwned>(read: Value, base: &Value) -> Option<(T, bool)> {
    if let Ok(whole) = T::deserialize(&read) {
        return Some((whole, true));
    }
    if std::mem::discriminant(&read) != std::mem::discriminant(base) {
        return None;
    }
    let mended = mended(&read, Some(base), &|value| T::deserialize(value).is_ok())?;
    Some((T::deserialize(mended).ok()?, false))
}

/// `read` without what does not fit. `fits` tells of a value whether it can be where `read` is.
fn mended(read: &Value, base: Option<&Value>, fits: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if fits(read) {
        return Some(read.clone());
    }
    let whole = match read {
        Value::Object(fields) => object(fields, base.and_then(Value::as_object), fits),
        Value::Array(items) => {
            let alone = |item: &Value| fits(&Value::Array(vec![item.clone()]));
            Some(Value::Array(items.iter().filter_map(|item| mended(item, None, &alone)).collect()))
        }
        _ => None,
    };
    whole.filter(|whole| fits(whole)).or_else(|| base.cloned())
}

fn object(fields: &Map<String, Value>, base: Option<&Map<String, Value>>, fits: &dyn Fn(&Value) -> bool) -> Option<Value> {
    let with = |start: &Map<String, Value>, name: &str, value: &Value| {
        let mut tried = start.clone();
        tried.insert(name.to_string(), value.clone());
        fits(&Value::Object(tried))
    };
    // Begun from what is known to fit, each value added is the only one in question
    let start = base.cloned().unwrap_or_default();
    if base.is_some() || fits(&Value::Object(start.clone())) {
        let mut out = start;
        for (name, value) in fields {
            let kept = mended(value, out.get(name), &|value| with(&out, name, value));
            if let Some(kept) = kept {
                out.insert(name.clone(), kept);
            }
        }
        // A value the file does not have is for `T` to say: an older Mango's settings have fewer
        let more: Vec<String> = out.keys().filter(|name| !fields.contains_key(*name)).cloned().collect();
        for name in more {
            let without: Map<String, Value> = out.iter().filter(|(n, _)| **n != name).map(|(n, v)| (n.clone(), v.clone())).collect();
            if fits(&Value::Object(without.clone())) {
                out = without;
            }
        }
        return Some(Value::Object(out));
    }
    // An item of a list, which needs several values: whole but for one, left out or mended
    fields.iter().find_map(|(name, value)| {
        let mut rest = fields.clone();
        rest.remove(name);
        if !fits(&Value::Object(rest.clone())) {
            let kept = mended(value, None, &|value| with(&rest, name, value))?;
            rest.insert(name.clone(), kept);
        }
        Some(Value::Object(rest))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use std::collections::HashMap;

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Group {
        name: String,
        games: Vec<String>,
    }

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Settings {
        #[serde(default = "older")]
        set_up: bool,
        theme: String,
        sounds: bool,
        size: u8,
        folders: Vec<String>,
        groups: Vec<Group>,
        screen: HashMap<String, u32>,
        inner: Inner,
    }

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Inner {
        fps: u32,
        mode: String,
    }

    fn older() -> bool {
        true
    }

    fn base() -> Value {
        json!({ "set_up": false, "theme": "dark", "sounds": true, "size": 1, "folders": [], "groups": [], "screen": {}, "inner": { "fps": 60, "mode": "game" } })
    }

    #[test]
    fn one_value_that_cannot_be_read_costs_that_value_alone() {
        let read = json!({
            "theme": "light", "sounds": null, "size": 900,
            "folders": ["C:\\games", 3, "D:\\games"],
            "groups": [{ "name": "Zelda", "games": ["a"] }, { "name": null, "games": [] }, { "name": "Mario", "games": ["b", null] }],
            "screen": { "a": 3, "b": "wide" },
            "inner": { "fps": "many", "mode": "window" },
            "later": { "kept": false }
        });
        let (settings, whole): (Settings, bool) = mend(read, &base()).unwrap();
        assert!(!whole);
        assert_eq!(settings.theme, "light");
        assert!(settings.set_up, "what an older file does not have is read as ever");
        assert!(settings.sounds, "a value that is not one takes a new player's");
        assert_eq!(settings.size, 1, "so does a number too big");
        assert_eq!(settings.folders, ["C:\\games", "D:\\games"]);
        // A group without a name is none; one with a game that is not keeps the others
        let group = |name: &str, game: &str| Group { name: name.into(), games: vec![game.into()] };
        assert_eq!(settings.groups, [group("Zelda", "a"), group("Mario", "b")]);
        assert_eq!(settings.screen, HashMap::from([("a".to_string(), 3)]));
        assert_eq!(settings.inner, Inner { fps: 60, mode: "window".into() });

        // Nothing wrong, nothing lost
        assert!(mend::<Settings>(base(), &base()).unwrap().1);
        // A file that holds something else altogether
        assert!(mend::<Settings>(json!([1, 2]), &base()).is_none());
    }

    #[test]
    fn a_file_is_read_however_an_editor_saved_it() {
        let wide: Vec<u8> = [0xFF, 0xFE].into_iter().chain("é=1".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(text_of(&wide), "é=1");
        // And goes back as it was
        assert_eq!(bytes_of("é=1", Letters::Wide).unwrap(), wide);
        let other: Vec<u8> = [0xFE, 0xFF].into_iter().chain("é=1".encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert_eq!(text_of(&other), "é=1");
        for bytes in [&other[..], "\u{feff}é=1".as_bytes(), b"\xe9=1", "é=1".as_bytes()] {
            let (text, letters) = letters_of(bytes);
            assert_eq!(text, "é=1");
            assert_eq!(bytes_of(&text, letters).unwrap(), bytes, "{letters:?}");
        }
        assert_eq!(bytes_of("ポ", Letters::Page), None);
        assert_eq!(text_of(b""), "");
    }

    #[test]
    fn a_damaged_file_gives_its_last_good_copy_and_stays_aside() {
        let dir = app_data_dir().join(format!("own-files-{}", uuid::Uuid::new_v4()));
        let path = dir.join(format!("{}.json", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        assert!(matches!(read_json(&path), Ok(Held::Missing)));
        fs::write(&path, "{").unwrap();
        assert!(matches!(read_json(&path), Ok(Held::Lost(Some(_)))));
        for old in copies_of(&dir, &path.file_stem().unwrap().to_string_lossy(), "json") {
            fs::remove_file(old).unwrap();
        }

        fs::write(&path, "{ \"a\": 1 }").unwrap();
        let Ok(Held::Whole(value, text)) = read_json(&path) else { panic!("whole") };
        assert_eq!(value, json!({ "a": 1 }));
        write_atomic(&last_good(&path), text.as_bytes()).unwrap();

        // Cut short, then emptied, as by a disk that failed: the copy of the last time it was whole
        for damaged in ["{ \"a\": ", ""] {
            fs::write(&path, damaged).unwrap();
            let Ok(Held::FromCopy(value, _)) = read_json(&path) else { panic!("{damaged:?}") };
            assert_eq!(value, json!({ "a": 1 }));
        }
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let aside = copies_of(&dir, &stem, "json");
        assert_eq!(aside.len(), 1, "nothing to keep of an empty file");
        assert_eq!(fs::read_to_string(&aside[0]).unwrap(), "{ \"a\": ");

        // Damaged every day, only the last copies stay
        for day in 10..20 {
            fs::write(dir.join(format!("{stem}.corrupt-201001{day}-000000.json")), "old").unwrap();
        }
        fs::write(&path, "{").unwrap();
        set_aside(&path);
        assert_eq!(copies_of(&dir, &stem, "json").len(), COPIES);
        let _ = fs::remove_file(last_good(&path));
        let _ = fs::remove_dir_all(&dir);
    }
}
