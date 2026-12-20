//! What a game's settings were before Mango's global graphics took their place. A setting the player leaves
//! to the game again gets back what it had: Mango's values stayed in the files for good (REC-05).

use super::files::{change, values_of, Form, Values};
use crate::own_files;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One setting: what the game had, if it had it, and what Mango put there since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Was {
    #[serde(default)]
    before: Option<String>,
    set: String,
}

type Kept = BTreeMap<String, Was>;

fn notes() -> PathBuf {
    crate::config::app_data_dir().join("graphics-before.json")
}

/// Gives the settings of a game's file the values the player `wanted` for every game, and puts back those
/// they no longer want there. True when there was something to see to.
pub(super) fn settle(path: &Path, form: Form, wanted: &BTreeMap<String, String>) -> Result<bool, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    settle_in(&notes(), path, form, wanted)
}

fn settle_in(notes: &Path, path: &Path, form: Form, wanted: &BTreeMap<String, String>) -> Result<bool, String> {
    let mut all = read(notes)?;
    let file = path.to_string_lossy().into_owned();
    let mut kept = all.get(&file).cloned().unwrap_or_default();
    if wanted.is_empty() && kept.is_empty() {
        return Ok(false);
    }
    if matches!(form, Form::Ini(_)) {
        rename(&mut kept, wanted);
    }
    let now = values_of(path, form, wanted.keys().chain(kept.keys()))?;
    let changes = plan(&mut kept, &now, wanted);
    let given_back = kept.is_empty();
    // Noted first: cut short between the two, Mango finds another value than its own, the game's
    if all.get(&file).unwrap_or(&Kept::new()) != &kept {
        if kept.is_empty() {
            all.remove(&file);
        } else {
            all.insert(file, kept);
        }
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        crate::config::write_atomic(notes, text.as_bytes())?;
    }
    if !changes.is_empty() {
        change(path, form, &changes)?;
        // Nothing is left in it: the game had no file yet, and makes its own
        if given_back && std::fs::read_to_string(path).is_ok_and(|text| matches!(text.trim(), "" | "{}")) {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(true)
}

/// Gives the notes of settings the name they are `wanted` under. One is named with its section at times, at others
/// without: Mango's own value passed for the game's, and stayed (Mario Kart World's upscaler).
fn rename(kept: &mut Kept, wanted: &BTreeMap<String, String>) {
    let of = |name: &str| name.split_once('/').map_or((None, name.to_lowercase()), |(section, key)| (Some(section.to_lowercase()), key.to_lowercase()));
    let same = |a: &str, b: &str| {
        let ((section, key), (other, name)) = (of(a), of(b));
        key == name && (section.is_none() || other.is_none() || section == other)
    };
    for name in wanted.keys() {
        let known = kept.keys().find(|known| !wanted.contains_key(*known) && same(known, name)).cloned();
        if let Some(was) = known.filter(|_| !kept.contains_key(name)).and_then(|known| kept.remove(&known)) {
            kept.insert(name.clone(), was);
        }
    }
}

fn read(notes: &Path) -> Result<BTreeMap<String, Kept>, String> {
    let (own_files::Held::Whole(values, _) | own_files::Held::FromCopy(values, _)) = own_files::read_json(notes)? else {
        return Ok(BTreeMap::new());
    };
    Ok(own_files::mend(values, &serde_json::json!({})).map(|(all, _)| all).unwrap_or_default())
}

/// What to change in a file whose settings are `now`. A value that is no longer the one Mango put there was
/// chosen in the game since: it is the one the game goes back to.
fn plan(kept: &mut Kept, now: &Values, wanted: &BTreeMap<String, String>) -> Values {
    let current = |name: &String| now.get(name).cloned().flatten();
    let mut changes = Values::new();
    for (name, value) in wanted {
        let there = current(name);
        let ours = kept.get(name).filter(|was| there.as_ref() == Some(&was.set));
        let before = ours.map_or(there.clone(), |was| was.before.clone());
        kept.insert(name.clone(), Was { before, set: value.clone() });
        if there.as_ref() != Some(value) {
            changes.insert(name.clone(), Some(value.clone()));
        }
    }
    kept.retain(|name, was| {
        if wanted.contains_key(name) {
            return true;
        }
        if current(name).as_ref() == Some(&was.set) && was.before.as_ref() != Some(&was.set) {
            changes.insert(name.clone(), was.before.take());
        }
        false
    });
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_left_to_the_game_again_gets_back_what_it_had() {
        let dir = std::env::temp_dir().join(format!("mango-before-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let notes = dir.join("notes.json");
        let want = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
        let files = [
            ("game.ini", Form::Ini(" = "), "[display]\nfullscreen = 0 ; mine\nhdr = 1\n", "display/fullscreen", "display/vsync", "display/hdr"),
            ("game.cfg", Form::Words, "fullscreen 0\nhdr 1\n", "fullscreen", "vsync", "hdr"),
            ("game.json", Form::Json, "{\n  \"fullscreen\": 0,\n  \"hdr\": 1\n}\n", "fullscreen", "vsync", "hdr"),
            ("ship.json", Form::JsonPaths, "{\n  \"Window\": {\n    \"Full\": 0,\n    \"Hdr\": 1\n  }\n}\n", "Window.Full", "Window.Vsync", "Window.Hdr"),
        ];
        for (name, form, text, full, vsync, hdr) in files {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            let settle = |pairs: &[(&str, &str)]| settle_in(&notes, &path, form, &want(pairs)).unwrap();
            let now = || std::fs::read_to_string(&path).unwrap();
            let value = |name: &str| values_of(&path, form, [name.to_string()].iter()).unwrap()[name].clone();
            assert!(!settle(&[]), "{name}: nothing was asked for, nothing is touched");

            assert!(settle(&[(full, "1"), (vsync, "1")]));
            assert_eq!((value(full).as_deref(), value(vsync).as_deref()), (Some("1"), Some("1")));
            // Asked for another value, then for none: what the game had, and not what Mango had put there
            assert!(settle(&[(full, "2"), (vsync, "1")]));
            assert!(settle(&[]));
            assert_eq!(now(), text, "{name}");
            assert!(!settle(&[]));

            // Changed in the game since: the player's own choice stays
            settle(&[(hdr, "0")]);
            change(&path, form, &BTreeMap::from([(hdr.to_string(), Some("2".to_string()))])).unwrap();
            settle(&[]);
            assert_eq!(value(hdr).as_deref(), Some("2"), "{name}");
            // And is the one to go back to when Mango's comes over it
            settle(&[(hdr, "0")]);
            assert_eq!(value(hdr).as_deref(), Some("0"));
            settle(&[]);
            assert_eq!(value(hdr).as_deref(), Some("2"), "{name}");
        }
        assert_eq!(std::fs::read_to_string(&notes).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_setting_named_with_its_section_or_without_is_one() {
        let dir = std::env::temp_dir().join(format!("mango-named-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (notes, path) = (dir.join("notes.json"), dir.join("mkw.ini"));
        let was = "\r\n[display]\r\nfullscreen = 1\r\n\r\n[input]\r\nbind_a = key:default\r\n";
        std::fs::write(&path, was).unwrap();
        for (name, value) in [("display/upscaler", "dlss"), ("upscaler", "bilinear"), ("Display/Upscaler", "fsr")] {
            settle_in(&notes, &path, Form::Ini(" = "), &BTreeMap::from([(name.to_string(), value.to_string())])).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!((text.matches("pscaler").count(), text.contains(&format!(" = {value}"))), (1, true), "{text}");
        }
        settle_in(&notes, &path, Form::Ini(" = "), &BTreeMap::new()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), was);
        // A game that has not made its file yet has none again
        for (name, form) in [("new.ini", Form::Ini(" = ")), ("new.json", Form::Json), ("new.cfg", Form::Words)] {
            let path = dir.join(name);
            settle_in(&notes, &path, form, &BTreeMap::from([("fullscreen".to_string(), "1".to_string())])).unwrap();
            assert!(path.is_file());
            settle_in(&notes, &path, form, &BTreeMap::new()).unwrap();
            assert!(!path.exists(), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_json_file_keeps_its_layout() {
        let dir = std::env::temp_dir().join(format!("mango-layout-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (notes, path) = (dir.join("notes.json"), dir.join("ship.json"));
        let want = BTreeMap::from([("Window.Full".to_string(), "true".to_string())]);
        for was in ["{\n    \"CVars\": {\n        \"a\": 1\n    },\n    \"Window\": {\n        \"Full\": false\n    }\n}", "{\r\n\t\"Window\": {\r\n\t\t\"Full\": false\r\n\t}\r\n}\r\n", "{\"Window\":{\"Full\":false}}"] {
            std::fs::write(&path, was).unwrap();
            settle_in(&notes, &path, Form::JsonPaths, &want).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), was.replace("false", "true"));
            settle_in(&notes, &path, Form::JsonPaths, &BTreeMap::new()).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), was);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_json_is_left_as_it_is() {
        // REC-01: a mark at its start, or a comma too many, and every setting of the game was gone
        let dir = std::env::temp_dir().join(format!("mango-damaged-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (notes, path) = (dir.join("notes.json"), dir.join("graphics.json"));
        let want = BTreeMap::from([("wm_option".to_string(), "Fullscreen".to_string())]);
        std::fs::write(&path, "\u{feff}{ \"res_option\": \"Auto\", \"wm_option\": \"Windowed\" }").unwrap();
        assert!(settle_in(&notes, &path, Form::Json, &want).unwrap());
        let read: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(read, serde_json::json!({ "res_option": "Auto", "wm_option": "Fullscreen" }));

        let damaged = "{ \"res_option\": \"Auto\", }";
        std::fs::write(&path, damaged).unwrap();
        assert!(settle_in(&notes, &path, Form::Json, &want).unwrap_err().starts_with("GAME_SETTINGS_DAMAGED|"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), damaged);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
