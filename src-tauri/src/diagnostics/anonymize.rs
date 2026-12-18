//! Takes out of a report what names the player: their folders, their account, their computer, their
//! e-mail addresses and the addresses of the computers on their network.

/// Case-insensitive UTF-8 substring replacement without repeated lowercase allocations.
fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let needle_folded: Vec<char> = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    if needle_folded.is_empty() {
        return haystack.to_string();
    }
    let chars: Vec<(usize, char)> = haystack.char_indices().collect();
    let mut out = String::with_capacity(haystack.len());
    let mut last_copied = 0usize;
    let mut i = 0usize;

    while i < chars.len() {
        let mut matched_end = None;
        let mut nf_idx = 0usize;
        let mut j = i;
        while j < chars.len() && nf_idx < needle_folded.len() {
            let mut ok = true;
            for lc in chars[j].1.to_lowercase() {
                if nf_idx >= needle_folded.len() || lc != needle_folded[nf_idx] {
                    ok = false;
                    break;
                }
                nf_idx += 1;
            }
            if !ok {
                break;
            }
            j += 1;
            if nf_idx == needle_folded.len() {
                matched_end = Some(j);
                break;
            }
        }

        if let Some(end_idx) = matched_end {
            let start_b = chars[i].0;
            let end_b = chars
                .get(end_idx)
                .map(|&(b, _)| b)
                .unwrap_or(haystack.len());
            out.push_str(&haystack[last_copied..start_b]);
            out.push_str(replacement);
            last_copied = end_b;
            i = end_idx;
        } else {
            i += 1;
        }
    }
    out.push_str(&haystack[last_copied..]);
    out
}

/// What names the player in a report: their profile folders, their account and their computer.
struct Identity {
    profiles: Vec<String>,
    user: Option<String>,
    host: Option<String>,
}

impl Identity {
    fn current() -> Self {
        // Microsoft accounts: the profile folder may differ from %USERNAME%, and its drive
        // letter or casing from what logs print
        let mut profiles: Vec<String> = Vec::new();
        if let Ok(up) = std::env::var("USERPROFILE") {
            let trimmed = up.trim().trim_end_matches(['\\', '/']);
            if trimmed.len() >= 4 {
                profiles.push(trimmed.to_string());
            }
        }
        if let Some(home) = dirs::home_dir() {
            let hs = home.to_string_lossy();
            let trimmed = hs.trim().trim_end_matches(['\\', '/']);
            if trimmed.len() >= 4 && !profiles.iter().any(|p| p.eq_ignore_ascii_case(trimmed)) {
                profiles.push(trimmed.to_string());
            }
        }
        Identity {
            profiles,
            user: std::env::var("USERNAME").or_else(|_| std::env::var("USER")).ok(),
            host: super::here::computer_name(),
        }
    }
}

pub(super) fn anonymize_user(input: &str) -> String {
    anonymize_as(input, &Identity::current())
}

fn anonymize_as(input: &str, me: &Identity) -> String {
    // E-mail addresses first: an account name replaced inside one would leave the rest of it
    let mut out = redact_ip_addresses(&redact_emails(input));

    // 1. Full profile folders, as paths and as file:/// URLs (a space written %20, an é %C3%A9)
    for prof in &me.profiles {
        let win_form = prof.replace('/', "\\");
        let slash_form = prof.replace('\\', "/");
        let url_form: String = slash_form
            .bytes()
            .map(|b| match b {
                b if b.is_ascii_alphanumeric() || b"/:._-~".contains(&b) => (b as char).to_string(),
                b => format!("%{b:02X}"),
            })
            .collect();
        for form in [&win_form, &slash_form, &url_form] {
            out = replace_case_insensitive(&out, form, "<USER_HOME>");
        }
    }

    // 2. Redact path-delimited username occurrences case-insensitively without corrupting
    //    unrelated words when %USERNAME% is short (e.g. "Al", "Ed").
    if let Some(u) = me.user.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        for (pat, rep) in [
            (format!("\\{}\\", u), "\\<USER>\\"),
            (format!("/{}/", u), "/<USER>/"),
            (format!("\\{}/", u), "\\<USER>/"),
            (format!("/{}\\", u), "/<USER>\\"),
        ] {
            out = replace_case_insensitive(&out, &pat, rep);
        }
        if u.len() >= 4 {
            out = replace_case_insensitive(&out, u, "<USER>");
        }
    }

    // 3. What still names someone (DATA-05): a profile folder's 8.3 short form, which spells most
    //    of the account's name (C:\Users\JEAN-B~1), the folder of a renamed account or of another
    //    one, and the computer's name
    out = redact_profile_folders(&out);
    if let Some(host) = me.host.as_deref().map(str::trim).filter(|h| h.len() >= 3) {
        out = replace_case_insensitive(&out, host, "<HOST>");
    }
    out
}

/// `C:\Users\JEAN-B~1\...` or `/home/jean/...` -> `<USER_HOME>\...`, whoever's folder it is.
fn redact_profile_folders(input: &str) -> String {
    // ASCII lowercase keeps every byte offset of `input`
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut from) = (0, 0);
    // JSON and Rust double the backslashes
    while let Some((at, len)) = ["\\\\users\\\\", "\\users\\", "/users/", "/home/"]
        .iter()
        .filter_map(|n| lower[from..].find(n).map(|i| (from + i, n.len())))
        .min()
    {
        let segment = at + len;
        // A name may hold spaces and apostrophes, up to what no file name can hold. Nothing of the
        // sort on its line, and the words that follow may be the rest of it
        let line = lower[segment..].split(['\r', '\n']).next().unwrap_or_default();
        let name = line.split(['\\', '/', '"', '<', '>', '|', ':', '(']).next().unwrap_or_default();
        let end = segment + name.trim_end().len();
        if end > segment && !matches!(&lower[segment..end], "public" | "default" | "all users") {
            // With its drive letter
            let drive = at >= 2 && bytes[at - 1] == b':' && bytes[at - 2].is_ascii_alphabetic();
            let start = if drive { at - 2 } else { at };
            out.push_str(&input[copied..start.max(copied)]);
            out.push_str("<USER_HOME>");
            copied = end;
        }
        from = end;
    }
    out.push_str(&input[copied..]);
    out
}

/// `name@example.com` -> `<EMAIL>`.
fn redact_emails(input: &str) -> String {
    let b = input.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
    let domain = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'-';
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'@' {
            let mut start = i;
            while start > copied && local(b[start - 1]) {
                start -= 1;
            }
            let mut end = i + 1;
            while end < b.len() && domain(b[end]) {
                end += 1;
            }
            while end > i + 1 && b[end - 1] == b'.' {
                end -= 1;
            }
            if start < i && input[i + 1..end].contains('.') {
                out.push_str(&input[copied..start]);
                out.push_str("<EMAIL>");
                copied = end;
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&input[copied..]);
    out
}

/// `192.168.1.23` -> `<IP>`: a computer on the network, the player's own included. Not a version with
/// as many numbers (`v1.2.3.4`, `10.0.26200.0`), nor the computer itself (`127.0.0.1`).
fn redact_ip_addresses(input: &str) -> String {
    let b = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut i) = (0, 0);
    while i < b.len() {
        // A number that nothing joins to what comes before
        let joined = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b"._".contains(&b[i - 1]));
        if b[i].is_ascii_digit() && !joined {
            if let Some(end) = ipv4_at(b, i) {
                let address = &input[i..end];
                if !address.starts_with("127.") && address != "0.0.0.0" {
                    out.push_str(&input[copied..i]);
                    out.push_str("<IP>");
                    copied = end;
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&input[copied..]);
    out
}

/// The end of the IPv4 address at `start`: four numbers up to 255 joined by dots, and nothing after
/// them that makes them something else.
fn ipv4_at(b: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    for part in 0..4 {
        let digits = b[at..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 3 {
            return None;
        }
        let value: u32 = std::str::from_utf8(&b[at..at + digits]).ok()?.parse().ok()?;
        if value > 255 {
            return None;
        }
        at += digits;
        if part < 3 {
            if b.get(at) != Some(&b'.') {
                return None;
            }
            at += 1;
        }
    }
    // A fifth number, or a letter joined to the fourth: a version, a name
    let joined = b.get(at).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let fifth = b.get(at) == Some(&b'.') && b.get(at + 1).is_some_and(u8::is_ascii_digit);
    (!joined && !fifth).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::super::decode_log;
    use super::*;

    #[test]
    fn a_report_names_no_account_of_the_computer() {
        let me = Identity {
            profiles: vec![r"C:\Users\Jérôme".into()],
            user: Some("Jérôme".into()),
            host: None,
        };
        for (line, clean) in [
            ("missing file:///C:/Users/J%C3%A9r%C3%B4me/a.toml", "missing file:///<USER_HOME>/a.toml"),
            (r"open C:\Users\Sophie Dupont\Documents\x.sav", r"open <USER_HOME>\Documents\x.sav"),
            (r"open C:\Users\O'Brien\x.sav", r"open <USER_HOME>\x.sav"),
            // An account renamed since keeps its folder, here as JSON writes it
            (r#"open "C:\\Users\\kevin.dupont\\x.sav""#, r#"open "<USER_HOME>\\x.sav""#),
            (r"home: C:\Users\kevin.dupont", "home: <USER_HOME>"),
            (r"home: C:\Users\Sophie Dupont", "home: <USER_HOME>"),
            ("C:\\Users\\kevin (os error 5)\r\n12:30 ready", "<USER_HOME> (os error 5)\r\n12:30 ready"),
            (r"C:\Users\Public\Documents\x.ini", r"C:\Users\Public\Documents\x.ini"),
            ("open /home/sophie/.local/share/x.sav", "open <USER_HOME>/.local/share/x.sav"),
        ] {
            assert_eq!(anonymize_as(line, &me), clean);
        }
        // A path in the Windows code page, on a line of its own
        let log = decode_log(b"C:\\Users\\J\xe9r\xf4me\\x.sav\nUTF-8: \xc3\xa9");
        assert_eq!(anonymize_as(&log, &me), "<USER_HOME>\\x.sav\nUTF-8: \u{e9}");
    }

    #[test]
    fn a_report_names_neither_the_player_nor_the_computer() {
        // DATA-05: the 8.3 short name, the computer's name, e-mails and file:/// URLs got through
        let me = Identity {
            profiles: vec![r"C:\Users\Jean-Baptiste Martin".into()],
            user: Some("Jean-Baptiste Martin".into()),
            host: Some("JBM-GAMING-PC".into()),
        };
        for line in [
            r"[error] failed to open C:\Users\Jean-Baptiste Martin\Documents\x.sav",
            r"[error] failed to open C:\Users\JEAN-B~1\AppData\Local\Temp\shader_cache.bin",
            "[warn] loading file:///C:/Users/Jean-Baptiste%20Martin/AppData/Roaming/game/a.toml",
            "[warn] fallback: host JBM-GAMING-PC, account jean.baptiste.martin@example.com",
            "[error] crash dump written to C:/Users/JEAN-B~1/AppData/Local/CrashDumps/game.dmp",
        ] {
            let out = anonymize_as(line, &me);
            for leak in ["JEAN-B", "Jean-Baptiste", "jean.baptiste", "JBM-GAMING", "example.com"] {
                assert!(!out.contains(leak), "{line} -> {out}");
            }
        }
        assert_eq!(anonymize_as(r"C:\Users\JEAN-B~1\x.log", &me), r"<USER_HOME>\x.log");
        assert_eq!(anonymize_as("write to me@example.com.", &me), "write to <EMAIL>.");
        // What says nothing of the player stays as it is, other alphabets included
        let neutral =
            ["[info] 12 shaders, 3 missing", "vsync @ 144 Hz", r"D:\Mods~2\a.pak", "ü@ünï ~1"];
        for line in neutral {
            assert_eq!(anonymize_as(line, &me), line);
        }
    }

    #[test]
    fn a_report_names_no_computer_on_the_network() {
        let me = Identity { profiles: vec![], user: None, host: None };
        for (line, clean) in [
            ("connecting to 192.168.1.23:8080", "connecting to <IP>:8080"),
            ("GET http://10.0.0.5/setup.txt failed.", "GET http://<IP>/setup.txt failed."),
            ("no answer from 203.0.113.7.", "no answer from <IP>."),
        ] {
            assert_eq!(anonymize_as(line, &me), clean);
        }
        // Versions with as many numbers, and the computer itself, stay
        for line in [
            "Windows 11 Pro 10.0.26200.0",
            "driver 32.0.15.6094",
            "v1.2.3.4",
            "1.2.3.4.5",
            "a1.2.3.4",
            "listening on 127.0.0.1:5000",
            "bound to 0.0.0.0",
            "256.1.1.1",
        ] {
            assert_eq!(anonymize_as(line, &me), line);
        }
    }
}
