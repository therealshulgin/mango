//! Takes out of a report what names the player: their folders, their account, their computer, their
//! e-mail addresses and the addresses of the computers on their network, and what would let someone in:
//! the tokens and keys a program may print, the serial number of a disk.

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

/// The same for a name with letters a program may have written its own way: an accent as `\u00e9` in JSON, as the mark
/// of what could not be read (`�`), or as one or two characters of another code page (P-9).
fn replace_however_written(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_ascii() {
        return replace_case_insensitive(haystack, needle, replacement);
    }
    /// The end of `letter` at the start of `text`, in bytes.
    fn written(text: &str, letter: char) -> Option<usize> {
        let first = text.chars().next()?;
        if first.to_lowercase().eq(letter.to_lowercase()) {
            return Some(first.len_utf8());
        }
        if letter.is_ascii() {
            return None;
        }
        // `\u00e9`, its backslash doubled or not
        let escaped = text.strip_prefix('\\').map(|rest| rest.strip_prefix('\\').unwrap_or(rest)).and_then(|rest| rest.strip_prefix('u'));
        if let Some(rest) = escaped.filter(|rest| rest.len() >= 4 && rest.as_bytes()[..4].iter().all(u8::is_ascii_hexdigit)) {
            return Some(text.len() - rest.len() + 4);
        }
        if first.is_ascii() {
            return None;
        }
        // UTF-8 read as another code page: two characters for one
        let second = text[first.len_utf8()..].chars().next().filter(|c| !c.is_ascii()).map_or(0, char::len_utf8);
        Some(first.len_utf8() + second)
    }
    let found = |text: &str| needle.chars().try_fold(0, |at, letter| written(&text[at..], letter).map(|len| at + len));
    let mut out = String::with_capacity(haystack.len());
    let (mut copied, mut at) = (0, 0);
    while at < haystack.len() {
        match found(&haystack[at..]) {
            Some(len) => {
                out.push_str(&haystack[copied..at]);
                out.push_str(replacement);
                at += len;
                copied = at;
            }
            None => at += haystack[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push_str(&haystack[copied..]);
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
            user: ["USERNAME", "USER", "LOGNAME"].iter().find_map(|name| std::env::var(name).ok()),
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
    // B-8, RP-08
    out = redact_secrets(&out);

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
        // As JSON and Rust write a path, its backslashes doubled
        let doubled = win_form.replace('\\', "\\\\");
        for form in [&win_form, &doubled, &slash_form, &url_form] {
            out = replace_however_written(&out, form, "<USER_HOME>");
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
            out = replace_however_written(&out, &pat, rep);
        }
        if u.len() >= 4 {
            out = replace_however_written(&out, u, "<USER>");
        }
    }

    // Once the player's own folders are known: `Users\\J\u00e9r…` is no computer
    out = redact_network_names(&out);

    // 3. What still names someone (DATA-05): a profile folder's 8.3 short form, which spells most
    //    of the account's name (C:\Users\JEAN-B~1), the folder of a renamed account or of another
    //    one, and the computer's name
    out = redact_profile_folders(&out);
    if let Some(host) = me.host.as_deref().map(str::trim).filter(|h| h.len() >= 3) {
        out = replace_case_insensitive(&out, host, "<HOST>");
    }
    out
}

/// Whether `b` starts with a letter as JSON writes it: `\u00e9`.
fn escaped_letter(b: &[u8]) -> bool {
    b.starts_with(b"\\u") && b.len() >= 6 && b[2..6].iter().all(u8::is_ascii_hexdigit)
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
        let mut len = 0;
        loop {
            len += line[len..].find(['\\', '/', '"', '<', '>', '|', ':', '(']).unwrap_or(line.len() - len);
            // A letter as JSON writes it, `\u00e9`, is a letter of the name
            match escaped_letter(&line.as_bytes()[len..]) {
                true => len += 6,
                false => break,
            }
        }
        let end = segment + line[..len].trim_end().len();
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

/// Where a token begins at `at` of `lower`: how much of what is there stays, the word that says a secret
/// follows (`Bearer `), nothing of one that is a token itself (`ghp_`).
fn token_at(lower: &[u8], at: usize) -> Option<usize> {
    const PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
    const NAMES_A_SECRET: [&str; 14] = [
        "access_token", "refresh_token", "id_token", "token", "x-amz-signature", "x-amz-credential", "x-amz-security-token",
        "signature", "sig", "api_key", "apikey", "api-key", "password", "client_secret",
    ];
    let rest = &lower[at..];
    if at > 0 && (lower[at - 1].is_ascii_alphanumeric() || lower[at - 1] == b'_') {
        return None;
    }
    if PREFIXES.iter().any(|prefix| rest.starts_with(prefix.as_bytes())) {
        return Some(0);
    }
    if rest.starts_with(b"bearer ") {
        return Some(7);
    }
    // `token=…`, as an address has it, and `"token": "…"`, as JSON does (P-9)
    let name = NAMES_A_SECRET.iter().find(|name| rest.starts_with(name.as_bytes()))?.len();
    match rest.get(name)? {
        b'=' => Some(name + 1),
        b'"' => {
            let after = name + 1;
            let gap = rest[after..].iter().take_while(|c| b" :".contains(c)).count();
            (rest[after..after + gap].contains(&b':') && rest.get(after + gap) == Some(&b'"')).then_some(after + gap + 1)
        }
        _ => None,
    }
}

/// Whether `said`, what comes before digits on their line, names a key: `header_key`, `titlekek_00`, a `Key:`; not a
/// "Donkey Kong" (P-15).
fn names_a_key(said: &[u8]) -> bool {
    const NO_KEYS: [&[u8]; 8] = [b"don", b"mon", b"tur", b"hoc", b"joc", b"whis", b"mic", b"lac"];
    let ends_a_word = |at: usize| NO_KEYS.iter().any(|start| said[..at].ends_with(start));
    let key = said.windows(3).enumerate().any(|(at, word)| word == b"key" && !ends_a_word(at));
    key || [&b"kek"[..], b"_seed", b"_source", b"_secret"].iter().any(|word| holds(said, word))
}

/// Whether `hay` holds `needle`.
fn holds(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|window| window == needle)
}

/// `token ghp_abc…`, `Authorization: Bearer eyJ…`, `?access_token=…`, a signed URL's signature, a key in
/// hexadecimal after a word that says it is one (`header_key = 0123…`), and a disk's serial number:
/// what would let someone in, or tell this PC apart.
fn redact_secrets(input: &str) -> String {
    // ASCII lowercase keeps every byte offset of `input`
    let lower = input.to_ascii_lowercase();
    let b = input.as_bytes();
    let secret = |c: u8| c.is_ascii_alphanumeric() || b"-._~+/=%".contains(&c);
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut i) = (0, 0);
    let lower = lower.as_bytes();
    while i < b.len() {
        if let Some(said) = token_at(lower, i) {
            let start = i + said;
            let end = start + b[start..].iter().take_while(|c| secret(**c)).count();
            if end - start >= 8 {
                out.push_str(&input[copied..start]);
                out.push_str("<TOKEN>");
                copied = end;
                i = end;
                continue;
            }
        }
        // A run of 32 hexadecimal digits or more, a key when a word before it on its line says so
        let joined = i > 0 && b[i - 1].is_ascii_alphanumeric();
        if !joined && b[i].is_ascii_hexdigit() {
            let end = i + b[i..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            let alone = b.get(end).is_none_or(|c| !c.is_ascii_alphanumeric());
            // Never further back than this: a line of megabytes would be gone over for each of its numbers (P-23)
            let near = &lower[i.saturating_sub(48)..i];
            let said = near.rsplit(|c| matches!(c, b'\n' | b'\r')).next().unwrap_or(near);
            if end - i >= 32 && alone && names_a_key(said) {
                out.push_str(&input[copied..i]);
                out.push_str("<KEY>");
                copied = end;
                i = end;
                continue;
            }
            // `Volume Serial Number is 1A2B-3C4D`, « Le numéro de série du volume est 1A2B-3C4D »
            let serial = end - i == 4 && b.get(end) == Some(&b'-') && b.len() >= end + 5
                && b[end + 1..end + 5].iter().all(u8::is_ascii_hexdigit)
                && b.get(end + 5).is_none_or(|c| !c.is_ascii_alphanumeric())
                && ["serial", "série", "serie", "s\u{82}rie", "s\u{e9}rie"].iter().any(|word| holds(said, word.as_bytes()));
            if serial {
                out.push_str(&input[copied..i]);
                out.push_str("<SERIAL>");
                copied = end + 5;
                i = end + 5;
                continue;
            }
            i = end.max(i + 1);
            continue;
        }
        i += 1;
    }
    out.push_str(&input[copied..]);
    out
}

/// Whether `b[at..end]` stands alone, nothing that makes a word of it on either side.
fn stands_alone(b: &[u8], at: usize, end: usize) -> bool {
    let word = |c: &u8| c.is_ascii_alphanumeric() || b":._".contains(c);
    (at == 0 || !word(&b[at - 1])) && b.get(end).is_none_or(|c| !word(c))
}

/// An IPv6 address (`2a01:cb00:1234:5600::1`) and a network card's address (`00:1A:2B:3C:4D:5E`) ->
/// `<IP>` and `<MAC>`; the host of a shared folder (`\\NAS-DUPONT\jeux`) -> `\\<HOST>\jeux`. Not a time
/// (`12:30:45`), a type of a program's (`std::vector`), nor the computer itself (`::1`).
fn redact_network_names(input: &str) -> String {
    let b = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut i) = (0, 0);
    while i < b.len() {
        let address = |c: &u8| c.is_ascii_hexdigit() || *c == b':' || *c == b'-';
        if address(&b[i]) && (i == 0 || !address(&b[i - 1])) {
            let end = i + b[i..].iter().take_while(|c| address(c)).count();
            let text = &input[i..end];
            let mac = [':', '-'].iter().any(|sep| {
                let parts: Vec<&str> = text.split(*sep).collect();
                parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.bytes().all(|c| c.is_ascii_hexdigit()))
            });
            let groups: Vec<&str> = text.split(':').collect();
            let ipv6 = !text.contains('-')
                && groups.len() >= 3
                && groups.iter().all(|g| g.len() <= 4)
                && (text.contains("::") || groups.len() == 8)
                && groups.iter().any(|g| !g.is_empty())
                && text != "::1";
            if (mac || ipv6) && stands_alone(b, i, end) {
                out.push_str(&input[copied..i]);
                out.push_str(if mac { "<MAC>" } else { "<IP>" });
                copied = end;
            }
            i = end;
            continue;
        }
        // Two backslashes, or four as JSON writes them, then a host: never a drive's (`C:\\Users`), nor
        // Windows' own (`\\?\C:`, `\\.\pipe`)
        if b[i] == b'\\' && (i == 0 || !b":\\>".contains(&b[i - 1])) {
            let slashes = b[i..].iter().take_while(|c| **c == b'\\').count();
            // As Windows gives a path whole: `\\?\UNC\NAS-DUPONT\jeux` (P-9)
            const WHOLE: [&[u8]; 2] = [b"?\\unc\\", b"?\\\\unc\\\\"];
            let whole = WHOLE.iter().find(|start| {
                b.get(i + slashes..i + slashes + start.len()).is_some_and(|here| here.eq_ignore_ascii_case(start))
            });
            let host_at = i + slashes + whole.map_or(0, |start| start.len());
            let host = b[host_at..].iter().take_while(|c| c.is_ascii_alphanumeric() || b"-_.".contains(c)).count();
            let after = b[host_at + host..].iter().take_while(|c| **c == b'\\').count();
            // Joined to what is before it (`-I\\NAS\x`), a host is followed by one backslash: by two, they are a
            // folder's as JSON writes them (`game\\data\\x`)
            let joined = i > 0 && b[i - 1].is_ascii_alphanumeric();
            let unc = matches!(slashes, 2 | 4)
                && host > 0
                && after > 0
                && (!joined || after == 1)
                && !escaped_letter(&b[host_at + host..])
                && &input[host_at..host_at + host] != ".";
            if unc {
                out.push_str(&input[copied..host_at]);
                out.push_str("<HOST>");
                copied = host_at + host;
            }
            i = host_at + host.max(1);
            continue;
        }
        // `//NAS-DUPONT/jeux`, never an address' (`https://`) nor a folder's written with one too many (`a//b`)
        if b[i..].starts_with(b"//") && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b":/.<>_-".contains(&b[i - 1]))) {
            let host_at = i + 2;
            let host = b[host_at..].iter().take_while(|c| c.is_ascii_alphanumeric() || b"-_.".contains(c)).count();
            if host > 0 && b.get(host_at + host) == Some(&b'/') {
                out.push_str(&input[copied..host_at]);
                out.push_str("<HOST>");
                copied = host_at + host;
            }
            i = host_at + host.max(1);
            continue;
        }
        i += 1;
    }
    out.push_str(&input[copied..]);
    out
}

/// Whether the number at `at` is a version's, by what comes before it on its line: a program's file, or the word itself
/// (`nvngx_dlss.dll 3.8.10.0`, P-15).
fn is_a_version(b: &[u8], at: usize) -> bool {
    let near = &b[at.saturating_sub(24)..at];
    let said = near.rsplit(|c| matches!(c, b'\n' | b'\r')).next().unwrap_or(near).to_ascii_lowercase();
    let said = String::from_utf8_lossy(&said).into_owned();
    let before = said.trim_end_matches([' ', '(', '[', ':', '=', '"', '\'', ',', 'v']);
    [".dll", ".exe", ".sys", ".addon64", ".so", ".dylib", "version", "build", "driver", "release"].iter().any(|word| before.ends_with(word))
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
                if !address.starts_with("127.") && address != "0.0.0.0" && !is_a_version(b, i) {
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
        // P-9: its accents as JSON, a console and other code pages write them
        for (line, clean) in [
            (r#"{"path": "C:\\Users\\J\u00e9r\u00f4me\\x"}"#, r#"{"path": "<USER_HOME>\\x"}"#),
            ("D:\\J\u{fffd}r\u{fffd}me\\roms", "D:\\<USER>\\roms"),
            ("D:\\J\u{82}r\u{93}me\\roms", "D:\\<USER>\\roms"),
            ("D:\\J\u{c3}\u{a9}r\u{c3}\u{b4}me\\roms", "D:\\<USER>\\roms"),
            ("Jerome and J\u{e9}r\u{f4}m", "Jerome and J\u{e9}r\u{f4}m"),
            (r#""C:\\Users\\Zo\u00e9\\x", "<USER_HOME>\\a\\b""#, r#""<USER_HOME>\\x", "<USER_HOME>\\a\\b""#),
        ] {
            assert_eq!(anonymize_as(line, &me), clean, "{line}");
        }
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

    /// B-8, RP-08: what would let someone in, or tell this PC or its network apart.
    #[test]
    fn a_report_holds_no_secret_and_no_address_of_the_network() {
        let me = Identity { profiles: vec![], user: None, host: None };
        for (line, clean) in [
            ("token ghp_abcdefghijklmnopqrstuvwxyz0123456789", "token <TOKEN>"),
            ("GITHUB_TOKEN=github_pat_11ABCDEFG0123456789_abcdefghij", "GITHUB_TOKEN=<TOKEN>"),
            ("Authorization: Bearer eyJhbGciOi.x.y_z-1234567", "Authorization: Bearer <TOKEN>"),
            ("GET https://x.org/a.zip?access_token=abcdef0123456789&b=1", "GET https://x.org/a.zip?access_token=<TOKEN>&b=1"),
            ("https://s3.example/a?X-Amz-Signature=0123456789abcdef0123", "https://s3.example/a?X-Amz-Signature=<TOKEN>"),
            ("header_key = 0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789abcdef", "header_key = <KEY>"),
            ("Volume Serial Number is 1A2B-3C4D", "Volume Serial Number is <SERIAL>"),
            ("connect to 2a01:cb00:1234:5600::1 port 443 failed", "connect to <IP> port 443 failed"),
            ("from fe80::1c2b:3c4d:5e6f:7a8b%12", "from <IP>%12"),
            ("2001:0db8:0000:0000:0000:ff00:0042:8329 down", "<IP> down"),
            ("card 00:1A:2B:3C:4D:5E up, and 00-1a-2b-3c-4d-5e", "card <MAC> up, and <MAC>"),
            (r"open \\NAS-DUPONT\jeux\x.nup", r"open \\<HOST>\jeux\x.nup"),
            (r#"open "\\\\NAS-DUPONT\\jeux""#, r#"open "\\\\<HOST>\\jeux""#),
            // P-9
            (r"open \\?\UNC\NAS-DUPONT\jeux\x.nup", r"open \\?\UNC\<HOST>\jeux\x.nup"),
            (r"cl -I\\NAS-DUPONT\jeux\include", r"cl -I\\<HOST>\jeux\include"),
            ("open //NAS-DUPONT/jeux/x.nup", "open //<HOST>/jeux/x.nup"),
            ("Le numéro de série du volume est 1A2B-3C4D", "Le numéro de série du volume est <SERIAL>"),
            (r#"{"access_token": "abcdef0123456789", "b": 1}"#, r#"{"access_token": "<TOKEN>", "b": 1}"#),
            ("titlekek_00 = 0123456789abcdef0123456789abcdef", "titlekek_00 = <KEY>"),
            ("Key: 0123456789abcdef0123456789abcdef", "Key: <KEY>"),
        ] {
            assert_eq!(anonymize_as(line, &me), clean, "{line}");
        }
        // What says nothing of anyone stays as it is
        for line in [
            "12:30:45 ready, 2026-12-18",
            "std::vector<int> and Foo::Bar::baz",
            "listening on ::1 port 80",
            r"D:\Games\x and \\?\C:\long and \\.\pipe\x",
            "sha256 085e5397a3487357c263dfa159fb0fe20a5f3ea8ef82d7af6a7e848d3b9364e8",
            "crc d445f698, size 40960, version 1.0.2-beta",
            "token=short",
            // P-15
            "Donkey Kong Country 2 (USA).sfc: expected MD5 98458530599b9dff8a7414a7f20b777a",
            "nvngx_dlss.dll 3.8.10.0 found, nvngx_dlssg.dll (version 1.2.3.4)",
            r#"{"path": "game\\data\\x"}"#,
            "https://github.com/x/y and a//b/c // a comment",
            "unexpected token: identifier",
        ] {
            assert_eq!(anonymize_as(line, &me), line, "{line}");
        }
        // P-23: a line of megabytes is gone over once
        let long = "12 ab34 ".repeat(400_000);
        let started = std::time::Instant::now();
        assert_eq!(anonymize_as(&long, &me).len(), long.len());
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }
}
