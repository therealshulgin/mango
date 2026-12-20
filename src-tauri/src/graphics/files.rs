//! A game's settings file, whatever its form: the values Mango sets there, read and written by name.

use crate::ini_editor::{self, read_text, replace_text};
use crate::own_files::Letters;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// How a settings file names its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    /// `key = value` lines, in sections (`section/key`) or not, and what joins the two in a file that has
    /// none yet
    Ini(&'static str),
    /// `key value` lines
    Words,
    /// A JSON object, by the names at its top
    Json,
    /// A JSON object, by the way to the value: `Window.Fullscreen.Enabled`
    JsonPaths,
}

/// Settings by name, `None` for one the file does not have, or must lose.
pub(super) type Values = BTreeMap<String, Option<String>>;

/// The values the settings `names` have in the file now.
pub(super) fn values_of<'a>(path: &Path, form: Form, names: impl Iterator<Item = &'a String>) -> Result<Values, String> {
    Ok(match form {
        Form::Ini(_) => {
            let all = ini_editor::read_ini_map(path)?;
            names.map(|name| (name.clone(), all.get(&name.to_lowercase()).cloned())).collect()
        }
        Form::Words => {
            let (text, _) = read_text(path)?;
            let of = |name: &String| text.lines().find_map(|line| word_after(line, name)).map(String::from);
            names.map(|name| (name.clone(), of(name))).collect()
        }
        Form::Json | Form::JsonPaths => {
            let root = object_in(path)?;
            names.map(|name| (name.clone(), at(&root, &way(form, name)).map(text_in))).collect()
        }
    })
}

/// Gives the settings their values in the file, the rest of it as it was.
pub(super) fn change(path: &Path, form: Form, changes: &Values) -> Result<(), String> {
    match form {
        Form::Ini(joiner) => ini_editor::change_ini(path, changes, joiner),
        Form::Words => change_words(path, changes),
        Form::Json | Form::JsonPaths => {
            let mut root = object_in(path)?;
            for (name, value) in changes {
                put(&mut root, &way(form, name), value.as_deref().map(json_of));
            }
            replace_text(path, &laid_out(&root, &read_text(path)?.0)?, Letters::Utf8)
        }
    }
}

/// `root` as JSON, laid out as it `was`: on one line or several, and set in by as much.
fn laid_out(root: &Value, was: &str) -> Result<String, String> {
    if !was.trim().is_empty() && !was.trim().contains('\n') {
        return serde_json::to_string(root).map_err(|e| e.to_string());
    }
    let margin = |line: &str| line.chars().take_while(|c| matches!(c, ' ' | '\t')).collect::<String>();
    let margin = was.lines().map(margin).find(|margin| !margin.is_empty()).unwrap_or_else(|| "  ".into());
    let mut text = Vec::new();
    let mut to = serde_json::Serializer::with_formatter(&mut text, serde_json::ser::PrettyFormatter::with_indent(margin.as_bytes()));
    root.serialize(&mut to).map_err(|e| e.to_string())?;
    let mut text = String::from_utf8(text).map_err(|e| e.to_string())?;
    if was.trim().is_empty() || was.ends_with('\n') {
        text.push('\n');
    }
    Ok(if was.contains("\r\n") { text.replace('\n', "\r\n") } else { text })
}

fn way(form: Form, name: &str) -> Vec<String> {
    match form {
        Form::JsonPaths => name.split('.').map(String::from).collect(),
        _ => vec![name.to_string()],
    }
}

/// The file's JSON, empty when there is none yet. One that is damaged stays as it is: emptied, it lost
/// every setting of the game for the one Mango wrote (REC-01).
fn object_in(path: &Path) -> Result<Value, String> {
    let (text, _) = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let damaged = || format!("GAME_SETTINGS_DAMAGED|{}", path.display());
    serde_json::from_str::<Value>(&text).ok().filter(Value::is_object).ok_or_else(damaged)
}

fn at<'a>(root: &'a Value, way: &[String]) -> Option<&'a Value> {
    way.iter().try_fold(root, |node, part| node.get(part))
}

fn put(root: &mut Value, way: &[String], value: Option<Value>) {
    let Some((last, parts)) = way.split_last() else {
        return;
    };
    let mut node = root;
    for part in parts {
        let Some(object) = node.as_object_mut() else {
            return;
        };
        node = object.entry(part.clone()).or_insert_with(|| json!({}));
    }
    if let Some(object) = node.as_object_mut() {
        match value {
            Some(value) => object.insert(last.clone(), value),
            None => object.remove(last),
        };
    }
}

fn json_of(text: &str) -> Value {
    match text {
        "true" => json!(true),
        "false" => json!(false),
        _ => text.parse::<i64>().map_or_else(|_| json!(text), |number| json!(number)),
    }
}

fn text_in(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), String::from)
}

/// What follows `name` on its line.
fn word_after<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (key, value) = line.trim().split_once(' ')?;
    key.eq_ignore_ascii_case(name).then(|| value.trim())
}

fn change_words(path: &Path, changes: &Values) -> Result<(), String> {
    let (text, letters) = read_text(path)?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (name, value) in changes {
        let line = lines.iter().position(|line| word_after(line, name).is_some());
        match (line, value) {
            (Some(line), Some(value)) => lines[line] = format!("{name} {value}"),
            (Some(line), None) => {
                lines.remove(line);
            }
            (None, Some(value)) => lines.push(format!("{name} {value}")),
            (None, None) => {}
        }
    }
    let text = if lines.is_empty() { String::new() } else { lines.join(newline) + newline };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    replace_text(path, &text, letters)
}
