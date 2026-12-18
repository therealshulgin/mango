//! The interface words what the backend sends as keys (`progress.*`) and codes (`CODE|value`):
//! each one must have its text there, or a player reads a bare key or code.

use std::path::{Path, PathBuf};

fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("project folder").to_path_buf()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The backend's own sources, each with its path.
fn backend_sources() -> Vec<(PathBuf, String)> {
    walkdir::WalkDir::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "rs"))
        .filter(|e| e.path().file_name().is_some_and(|n| n != "wording_tests.rs"))
        .map(|e| (e.path().to_path_buf(), read(e.path())))
        .collect()
}

/// `"progress.<name>"` keys in a source.
fn progress_keys(text: &str) -> Vec<String> {
    text.match_indices("\"progress.")
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let end = rest.find('"')?;
            let key = &rest[..end];
            key["progress.".len()..].chars().all(|c| c.is_ascii_alphanumeric()).then(|| key.to_string())
        })
        .collect()
}

/// Codes at the start of a string literal: `"GAME_RUNNING"`, `"COPY_FAILED|{}|{}"`.
fn codes(text: &str) -> Vec<String> {
    text.match_indices('"')
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let len = rest
                .find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                .unwrap_or(rest.len());
            let code = &rest[..len];
            let ends_well = matches!(rest[len..].chars().next(), Some('"') | Some('|'));
            let shaped = code.starts_with(|c: char| c.is_ascii_uppercase())
                && code.contains('_')
                && !code.ends_with('_');
            (ends_well && shaped).then(|| code.to_string())
        })
        .collect()
}

/// Names shaped like codes that are not errors: environment variables, test data.
fn not_an_error(code: &str) -> bool {
    // What a Linux session, its desktop, Steam/Gamescope and an AppImage set
    const LINUX: [&str; 13] = [
        "LC_", "LD_", "XDG_", "GDK_", "GIO_", "GST_", "GTK_", "GSETTINGS_", "WEBKIT_", "APPIMAGE_",
        "__NV_", "STEAM_", "GAMESCOPE_",
    ];
    // The variables two Wii U projects read (recomp_setup)
    const WIIU: [&str; 2] = ["WWHD_", "NSMBU_"];
    code.starts_with("MANGO_")
        || code.starts_with("EDEN_")
        || code.starts_with("VK_")
        || WIIU.iter().any(|start| code.starts_with(start))
        || LINUX.iter().any(|start| code.starts_with(start))
        || matches!(
            code,
            "ALL_PROXY" | "HTTPS_PROXY" | "CARGO_PKG_VERSION" | "GOPHER64_EXE" | "N64_TEST_ROM" | "BUILDER_HOME" | "NOT_TEXT"
                | "DOLPHIN_7Z"
                // What Mango sets in a game's environment (recomp_setup)
                | "SNESRECOMP_NO_LAUNCHER" | "NESRECOMP_NO_LAUNCHER" | "SDL_GAMECONTROLLER_USE_BUTTON_LABELS"
        )
}

#[test]
fn every_progress_key_has_its_text_in_both_languages() {
    let fr = read(&project().join("src/lib/i18n/fr.ts"));
    let en = read(&project().join("src/lib/i18n/en.ts"));
    let mut missing = Vec::new();
    let mut seen = 0;
    for (path, text) in backend_sources() {
        for key in progress_keys(&text) {
            seen += 1;
            let entry = format!("\"{key}\":");
            if !fr.contains(&entry) || !en.contains(&entry) {
                missing.push(format!("{key} ({})", path.display()));
            }
        }
    }
    assert!(seen >= 20, "progress keys not found in the sources: {seen}");
    assert!(missing.is_empty(), "no text in fr.ts or en.ts for: {missing:#?}");
}

#[test]
fn every_error_code_is_worded_by_the_interface() {
    let index = read(&project().join("src/lib/i18n/index.ts"));
    let mut missing = Vec::new();
    let mut seen = 0;
    for (path, text) in backend_sources() {
        for code in codes(&text).into_iter().filter(|c| !not_an_error(c)) {
            seen += 1;
            if !index.contains(&format!("\n  {code}: [\"err.")) {
                missing.push(format!("{code} ({})", path.display()));
            }
        }
    }
    assert!(seen >= 40, "codes not found in the sources: {seen}");
    assert!(
        missing.is_empty(),
        "missing from CODED_ERRORS in src/lib/i18n/index.ts (or from not_an_error here, for a \
         name that is not an error): {missing:#?}"
    );
}

/// A source without its inline test module (`#[cfg(test)]` before `mod tests {`, at its end).
fn without_tests(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines.windows(2).position(|w| {
        let (attr, item) = (w[0].trim(), w[1].trim());
        (attr.starts_with("#[cfg(test)]") || attr.starts_with("#[cfg(all(test"))
            && (item.starts_with("mod ") || item.starts_with("pub mod "))
            && item.ends_with('{')
    });
    lines[..cut.unwrap_or(lines.len())].join("\n")
}

/// Errors written as a sentence, `Err("Jeu introuvable")`: worded in one language only.
fn sentence_errors(text: &str) -> Vec<String> {
    // `Err(format!(` with its text on the next line reads as `Err(format!("`
    let mut flat = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        flat.push(c);
        if c == '(' {
            while chars.peek().is_some_and(|n| n.is_whitespace()) {
                chars.next();
            }
        }
    }
    let starts = [
        "Err(\"",
        "Err(format!(\"",
        "ok_or(\"",
        "ok_or_else(|| \"",
        "ok_or_else(|| format!(\"",
        "map_err(|_| \"",
        "map_err(|_| format!(\"",
        "map_err(|e| format!(\"",
    ];
    let mut found = Vec::new();
    for start in starts {
        for (at, _) in flat.match_indices(start) {
            let rest = &flat[at + start.len()..];
            let mut letters = rest.chars();
            let sentence = matches!(
                (letters.next(), letters.next()),
                (Some(a), Some(b)) if a.is_uppercase() && b.is_lowercase()
            );
            if sentence {
                found.push(rest.split('"').next().unwrap_or_default().to_string());
            }
        }
    }
    found
}

#[test]
fn no_error_of_the_backend_is_a_sentence() {
    let mut sentences = Vec::new();
    for (path, text) in backend_sources() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with("tests.rs") {
            continue;
        }
        for found in sentence_errors(&without_tests(&text)) {
            sentences.push(format!("{} : {found}", path.display()));
        }
    }
    assert!(
        sentences.is_empty(),
        "errors written as a sentence, to turn into a code of CODED_ERRORS: {sentences:#?}"
    );
}

#[test]
fn keys_and_codes_are_read_from_string_literals() {
    let text = r#"emit(ProgressText::key("progress.searchRelease")); Err("GAME_RUNNING".into());
        format!("COPY_FAILED|{}|{}", a, b); "progress.not-a-key"; "Not_A_CODE"; "TRAILING_"|"#;
    assert_eq!(progress_keys(text), vec!["progress.searchRelease"]);
    assert_eq!(codes(text), vec!["GAME_RUNNING", "COPY_FAILED"]);

    let errors = "return Err(format!(\n    \"Échec : {}\",\n e));\n .ok_or(\"GAME_NOT_FOUND\")?;\n \
        Err(\"Jeu introuvable\".into())\n.map_err(|e| format!(\"{}: {}\", p, e))\n";
    assert_eq!(sentence_errors(errors), vec!["Jeu introuvable", "Échec : {}"]);
    let module = "fn a() {}\n#[cfg(test)]\nmod tests {\n    Err(\"Not shipped\")\n}\n";
    assert_eq!(without_tests(module), "fn a() {}");
}
