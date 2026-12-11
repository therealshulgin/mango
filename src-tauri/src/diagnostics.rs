use crate::config::{app_data_dir, is_portable_mode};
use crate::graphics;
use crate::models::{
    GameEntry, GameLogsResponse, GlobalGraphicsConfig, GpuInfo, LogFileInfo, LogLine,
    SystemDiagnostics,
};
use crate::runtimes;
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const MAX_LOG_READ_BYTES: u64 = 16 * 1024 * 1024;

static GPU_CACHE: OnceLock<Vec<GpuInfo>> = OnceLock::new();

fn detect_gpus() -> Vec<GpuInfo> {
    GPU_CACHE
        .get_or_init(|| {
            let mut cmd = std::process::Command::new("powershell.exe");
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion, AdapterRAM | ConvertTo-Json -Compress",
            ]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let Ok(output) = cmd.output() else {
                return Vec::new();
            };
            if !output.status.success() {
                return Vec::new();
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let trimmed = stdout.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                return Vec::new();
            };
            let arr = if let Some(a) = val.as_array() {
                a.clone()
            } else if val.is_object() {
                vec![val]
            } else {
                Vec::new()
            };
            arr.into_iter()
                .filter_map(|item| {
                    let name = item.get("Name").and_then(|v| v.as_str())?.trim().to_string();
                    let driver_version = item
                        .get("DriverVersion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .trim()
                        .to_string();
                    let ram = item.get("AdapterRAM").and_then(|v| v.as_u64()).unwrap_or(0);
                    Some(GpuInfo {
                        name,
                        driver_version,
                        vram_mb: ram / (1024 * 1024),
                    })
                })
                .collect()
        })
        .clone()
}

pub fn collect_system_diagnostics() -> SystemDiagnostics {
    let cpu_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let vulkan_present = Path::new(r"C:\Windows\System32\vulkan-1.dll").is_file();
    let vcredist_present = Path::new(r"C:\Windows\System32\vcruntime140_1.dll").is_file()
        || Path::new(r"C:\Windows\System32\vcruntime140.dll").is_file();

    let os_info = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);

    SystemDiagnostics {
        mango_version: env!("CARGO_PKG_VERSION").to_string(),
        portable_mode: is_portable_mode(),
        data_dir: app_data_dir().to_string_lossy().to_string(),
        os_info,
        cpu_threads,
        vulkan_present,
        vcredist_present,
        gpus: detect_gpus(),
    }
}

fn classify_log_line(line: &str) -> &'static str {
    let lc = line.to_lowercase();
    if lc.contains("[error]")
        || lc.contains("error:")
        || lc.contains("fatal")
        || lc.contains("crash")
        || lc.contains("vk_error")
        || lc.contains("exception")
        || lc.contains("panic")
        || lc.contains("failed to ")
        || lc.contains("assertion failed")
    {
        "error"
    } else if lc.contains("[warn]")
        || lc.contains("warning:")
        || lc.contains("warn:")
        || lc.contains("fallback")
        || lc.contains("missing ")
    {
        "warn"
    } else {
        "info"
    }
}

fn collect_game_log_files(game: &GameEntry) -> Vec<LogFileInfo> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(ld) = &game.logs_dir {
        dirs.push(PathBuf::from(ld));
    }
    dirs.push(PathBuf::from(&game.data_dir).join("logs"));
    dirs.push(PathBuf::from(&game.install_dir).join("logs"));
    dirs.push(PathBuf::from(&game.data_dir));
    dirs.push(PathBuf::from(&game.install_dir));

    let mut seen = HashSet::new();
    let mut files: Vec<(std::time::SystemTime, LogFileInfo)> = Vec::new();

    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_file() {
                continue;
            }
            let p = entry.path();
            let ext_ok = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("log"))
                .unwrap_or(false);
            if !ext_ok {
                continue;
            }
            let path_str = p.to_string_lossy().to_string();
            let norm = path_str.to_lowercase();
            if !seen.insert(norm) {
                continue;
            }
            let meta = fs::metadata(&p).ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime = meta
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            let dt: DateTime<Utc> = mtime.into();
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            files.push((
                mtime,
                LogFileInfo {
                    name,
                    path: path_str,
                    size_bytes,
                    modified_iso: dt.to_rfc3339(),
                },
            ));
        }
    }

    // Newest log first
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, info)| info).collect()
}

fn read_log_tail_bytes(path: &Path) -> Vec<u8> {
    let Ok(mut f) = fs::File::open(path) else {
        return Vec::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    if len > MAX_LOG_READ_BYTES {
        let _ = f.seek(SeekFrom::End(-(MAX_LOG_READ_BYTES as i64)));
    }
    let mut buf = Vec::with_capacity(len.min(MAX_LOG_READ_BYTES) as usize);
    let _ = (&mut f).take(MAX_LOG_READ_BYTES).read_to_end(&mut buf);
    buf
}

/// A log's text. C and C++ programs often write their paths in the Windows code page, whose Western
/// letters are Latin-1's: read as UTF-8, they lost the accents that tell the player's folder.
fn decode_log(raw: &[u8]) -> String {
    raw.split_inclusive(|&b| b == b'\n')
        .map(|line| match std::str::from_utf8(line) {
            Ok(line) => line.to_string(),
            Err(_) => line.iter().map(|&b| b as char).collect(),
        })
        .collect()
}

pub fn read_game_logs(
    game: &GameEntry,
    selected_path: Option<&str>,
    max_lines: usize,
) -> GameLogsResponse {
    let files = collect_game_log_files(game);
    // Only paths discovered inside this game's log directories are ever opened.
    let target_path = match selected_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sel) => {
            let sel_canon = fs::canonicalize(sel).ok();
            files
                .iter()
                .find(|f| {
                    f.path.eq_ignore_ascii_case(sel)
                        || (sel_canon.is_some() && fs::canonicalize(&f.path).ok() == sel_canon)
                })
                .or_else(|| files.first())
                .map(|f| f.path.clone())
        }
        None => files.first().map(|f| f.path.clone()),
    };

    let Some(path_str) = target_path else {
        return GameLogsResponse {
            files,
            selected_path: None,
            lines: Vec::new(),
            error_count: 0,
            warn_count: 0,
            total_lines: 0,
        };
    };

    let text = decode_log(&read_log_tail_bytes(Path::new(&path_str)));
    let all_lines: Vec<&str> = text.lines().collect();
    let total_lines = all_lines.len();

    let mut error_count = 0usize;
    let mut warn_count = 0usize;
    for l in &all_lines {
        match classify_log_line(l) {
            "error" => error_count += 1,
            "warn" => warn_count += 1,
            _ => {}
        }
    }

    let keep = max_lines.clamp(50, 2000);
    let start_idx = total_lines.saturating_sub(keep);
    let lines: Vec<LogLine> = all_lines[start_idx..]
        .iter()
        .enumerate()
        .map(|(i, l)| LogLine {
            line_no: start_idx + i + 1,
            level: classify_log_line(l).to_string(),
            text: (*l).to_string(),
        })
        .collect();

    GameLogsResponse {
        files,
        selected_path: Some(path_str),
        lines,
        error_count,
        warn_count,
        total_lines,
    }
}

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
            host: std::env::var("COMPUTERNAME").ok(),
        }
    }
}

fn anonymize_user(input: &str) -> String {
    anonymize_as(input, &Identity::current())
}

fn anonymize_as(input: &str, me: &Identity) -> String {
    // E-mail addresses first: an account name replaced inside one would leave the rest of it
    let mut out = redact_emails(input);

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

/// `C:\Users\JEAN-B~1\...` -> `<USER_HOME>\...`, whoever's folder it is.
fn redact_profile_folders(input: &str) -> String {
    // ASCII lowercase keeps every byte offset of `input`
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = String::with_capacity(input.len());
    let (mut copied, mut from) = (0, 0);
    // JSON and Rust double the backslashes
    while let Some((at, len)) = ["\\\\users\\\\", "\\users\\", "/users/"]
        .iter()
        .filter_map(|n| lower[from..].find(n).map(|i| (from + i, n.len())))
        .min()
    {
        let segment = at + len;
        // A name may hold spaces and apostrophes, up to what no file name can hold
        let end = lower[segment..]
            .find(['\\', '/', '"', '<', '>', '|', ':'])
            .filter(|&i| i <= 64)
            .or_else(|| lower[segment..].find(char::is_whitespace))
            .map_or(lower.len(), |i| segment + i);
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

/// Builds a clean, anonymized Markdown diagnostic report suitable for bug reports or Discord support.
pub fn build_diagnostic_report(game: &GameEntry, global_gfx: &GlobalGraphicsConfig) -> String {
    let sys = collect_system_diagnostics();
    let rt = runtimes::inspect_game_runtimes(game);
    let logs = read_game_logs(game, None, 200);
    let overrides = if game.use_global_graphics {
        graphics::compute_overrides_for_game(game, global_gfx)
    } else {
        std::collections::BTreeMap::new()
    };

    let mut out = String::new();
    out.push_str(&format!("## Mango Diagnostic Report - {}\n\n", game.name));
    out.push_str(&format!(
        "- **Mango**: v{} ({})\n",
        sys.mango_version,
        if sys.portable_mode { "Portable" } else { "Standard" }
    ));
    out.push_str(&format!(
        "- **Game**: {} ({}) | Adapter: `{:?}` | Version: `{}`\n",
        game.name,
        game.platform,
        game.adapter,
        game.installed_version.as_deref().unwrap_or("unknown")
    ));
    if let Some(repo) = &game.repo {
        out.push_str(&format!("- **Repository**: `{}`\n", repo));
    }
    out.push_str(&format!(
        "- **System**: {} | {} CPU threads | Vulkan: {} | VC++: {}\n",
        sys.os_info,
        sys.cpu_threads,
        if sys.vulkan_present { "OK" } else { "MISSING" },
        if sys.vcredist_present { "OK" } else { "MISSING" }
    ));
    for g in &sys.gpus {
        out.push_str(&format!(
            "- **GPU**: {} (Driver `{}`)\n",
            g.name, g.driver_version
        ));
    }

    out.push_str("\n### Upscaling Runtimes\n");
    out.push_str(&format!(
        "- `nvngx_dlss.dll`: {}\n",
        if rt.dlss.present {
            format!("Present (v{})", rt.dlss.version.as_deref().unwrap_or("?"))
        } else {
            "Not present".into()
        }
    ));
    out.push_str(&format!(
        "- `nvngx_dlssg.dll`: {}\n",
        if rt.dlss_fg.present {
            format!("Present (v{})", rt.dlss_fg.version.as_deref().unwrap_or("?"))
        } else {
            "Not present".into()
        }
    ));
    out.push_str(&format!(
        "- `amd_fidelityfx_upscaler_vk.dll`: {}\n",
        if rt.fsr4.present {
            format!("Present (v{})", rt.fsr4.version.as_deref().unwrap_or("?"))
        } else {
            "Not present".into()
        }
    ));

    if !overrides.is_empty() {
        out.push_str("\n### Active Mango Global Graphics Overrides\n```ini\n");
        for (k, v) in overrides {
            out.push_str(&format!("{} = {}\n", k, anonymize_user(&v)));
        }
        out.push_str("```\n");
    }

    if let Some(sel) = &logs.selected_path {
        let fname = anonymize_user(
            &Path::new(sel)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
        out.push_str(&format!(
            "\n### Latest Log (`{}` - {} errors, {} warnings)\n",
            fname, logs.error_count, logs.warn_count
        ));

        let err_lines: Vec<&LogLine> = logs
            .lines
            .iter()
            .filter(|l| l.level == "error" || l.level == "warn")
            .take(25)
            .collect();
        if !err_lines.is_empty() {
            out.push_str("#### Errors & Warnings\n```text\n");
            for l in err_lines {
                out.push_str(&format!("L{}: {}\n", l.line_no, anonymize_user(&l.text)));
            }
            out.push_str("```\n");
        }

        let tail_start = logs.lines.len().saturating_sub(35);
        out.push_str("#### Log Tail\n```text\n");
        for l in &logs.lines[tail_start..] {
            out.push_str(&format!("{}\n", anonymize_user(&l.text)));
        }
        out.push_str("```\n");
    } else {
        out.push_str("\n### Logs\nNo `.log` files found for this game yet.\n");
    }

    out
}

#[cfg(test)]
mod tests {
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
            (r"C:\Users\Public\Documents\x.ini", r"C:\Users\Public\Documents\x.ini"),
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
}
