//! What a bug report needs: the PC's checks, a game's logs, and the report itself, which names
//! nobody.

mod anonymize;
#[cfg(windows)]
#[path = "windows.rs"]
mod here;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod here;

use self::anonymize::anonymize_user;
use crate::config::{app_data_dir, is_portable_mode};
use crate::graphics;
use crate::models::{
    GameEntry, GameLogsResponse, GlobalGraphicsConfig, LogFileInfo, LogLine, SystemDiagnostics,
};
#[cfg(windows)]
use crate::runtimes;
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const MAX_LOG_READ_BYTES: u64 = 16 * 1024 * 1024;

pub fn collect_system_diagnostics() -> SystemDiagnostics {
    SystemDiagnostics {
        mango_version: crate::version().to_string(),
        portable_mode: is_portable_mode(),
        data_dir: app_data_dir().to_string_lossy().to_string(),
        os_info: here::os_info(),
        cpu_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        vulkan_present: here::vulkan_present(),
        vcredist_present: here::vcredist_present(),
        gpus: here::gpus(),
    }
}

/// The names of the PC's graphics cards ("NVIDIA GeForce RTX 4090"), asked of the system once a session. `None` when it
/// did not answer, which says nothing of the cards (D-14).
pub fn gpu_names() -> Option<Vec<String>> {
    let names: Vec<String> = here::gpus().into_iter().map(|gpu| gpu.name).collect();
    (!names.is_empty()).then_some(names)
}

/// The names of the PC's graphics cards when the system already gave them this session: never asked here.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn gpu_names_if_asked() -> Option<Vec<String>> {
    here::gpus_if_asked().map(|cards| cards.into_iter().map(|gpu| gpu.name).collect())
}

/// The makers of the PC's graphics cards, as a build option names one: "nvidia", "amd", "intel". Asked of
/// the system once a session.
pub fn gpu_vendors() -> Vec<&'static str> {
    vendors_of(here::gpus().iter().map(|gpu| gpu.name.as_str()))
}

fn vendors_of<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let mut vendors = Vec::new();
    for name in names.map(str::to_lowercase) {
        let vendor = if ["nvidia", "geforce", "quadro", "rtx "].iter().any(|word| name.contains(word)) {
            "nvidia"
        } else if ["amd", "radeon", "ati "].iter().any(|word| name.contains(word)) {
            "amd"
        } else if name.contains("intel") || name.starts_with("arc ") {
            "intel"
        } else {
            continue;
        };
        if !vendors.contains(&vendor) {
            vendors.push(vendor);
        }
    }
    vendors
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
    // An emulated game's last DLSS 5 session: Deep Fried Chicken's and ReShade's logs, kept by emulator
    if let Some(engine) = crate::emulation::engine_for(&game.platform) {
        dirs.push(crate::config::dlss5_dir().join("logs").join(engine.id));
    }

    let mut seen = HashSet::new();
    let mut files: Vec<(std::time::SystemTime, LogFileInfo)> = Vec::new();

    // What it said when Mango started it, which has no window to say it in
    #[cfg(not(windows))]
    if let Some(path) = crate::launcher::output::log_path(&game.id).filter(|path| path.is_file()) {
        if let Ok(meta) = fs::metadata(&path) {
            let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
            let info = LogFileInfo {
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                size_bytes: meta.len(),
                modified_iso: DateTime::<Utc>::from(modified).to_rfc3339(),
            };
            files.push((modified, info));
        }
    }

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
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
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
pub(crate) fn decode_log(raw: &[u8]) -> String {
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

/// The lines of a report on the PC: its system, its checks, its graphics cards.
fn about_the_pc(sys: &SystemDiagnostics) -> String {
    let there = |present: bool| if present { "OK" } else { "MISSING" };
    let mut out = format!(
        "- **System**: {} | {} CPU threads | Vulkan: {}",
        sys.os_info,
        sys.cpu_threads,
        there(sys.vulkan_present),
    );
    if cfg!(windows) {
        out.push_str(&format!(" | VC++: {}", there(sys.vcredist_present)));
    }
    out.push('\n');
    for g in &sys.gpus {
        out.push_str(&format!("- **GPU**: {} (Driver `{}`)\n", g.name, g.driver_version));
    }
    out
}

/// A line of text a report puts in code: a backtick in it would end the block before its end, the
/// colors of a terminal say nothing there, and a compiler's whole command line is cut short (an issue
/// takes 65,536 characters at most).
fn as_code(text: &str) -> String {
    const LONGEST: usize = 400;
    // Cut well past what is kept before the names are looked for: a line of megabytes, a progress bar that
    // never went to the next line, is not read whole, and no name cut at the end can reach what is kept
    let head: String = text.chars().take(LONGEST * 40).collect();
    let line = anonymize_user(&without_colors(&head)).replace('`', "'");
    match line.char_indices().nth(LONGEST) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

/// `\x1b[32mok\x1b[0m` -> `ok`: the colors and moves of a terminal, the titles and links it is given
/// (`\x1b]0;title\x07`), and the characters that are no text: a line break would end a line of the
/// report's code where it must not.
pub(crate) fn without_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // Its numbers, up to the letter that ends it
                Some('[') => {
                    for n in chars.by_ref() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                }
                // A title or a link, up to its bell or to `ESC \`
                Some(']') => {
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            chars.next_if_eq(&'\\');
                            break;
                        }
                    }
                }
                // Any other sequence is a character long
                _ => {}
            },
            '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A game's name in a report. It is Mango's own for the most part: with an account called "Mario", a "Super <USER>
/// Galaxy 2" hid the game and told the account (P-15). One the player typed may hold anything.
fn title_of(game: &GameEntry) -> String {
    if game.manual { anonymize_user(&game.name) } else { game.name.clone() }
}

/// A report of an operation on a game that failed, ready for an issue on its project's page: the
/// game, the PC, the error and the last lines its program printed. It names nobody.
pub fn failure_report(failure: &crate::updater::Failure, game: Option<&GameEntry>) -> String {
    let sys = collect_system_diagnostics();
    let title = game.map_or_else(|| anonymize_user(&failure.title), title_of);
    let mut out = format!("## Mango Failure Report - {title}\n\n");
    out.push_str(&format!(
        "- **Mango**: v{} ({})\n",
        sys.mango_version,
        if sys.portable_mode { "Portable" } else { "Standard" }
    ));
    if let Some(game) = game {
        out.push_str(&format!(
            "- **Game**: {} ({}) | Version: `{}`\n",
            title_of(game),
            game.platform,
            game.installed_version.as_deref().unwrap_or("unknown")
        ));
        if let Some(repo) = &game.repo {
            out.push_str(&format!("- **Repository**: `{}`\n", repo));
        }
    }
    out.push_str(&about_the_pc(&sys));
    out.push_str(&format!("- **Error**: `{}`\n", as_code(&failure.error)));
    if !failure.lines.is_empty() {
        out.push_str("\n### Last Lines\n```text\n");
        for line in &failure.lines {
            out.push_str(&as_code(line));
            out.push('\n');
        }
        out.push_str("```\n");
    }
    out
}

/// Builds a clean, anonymized Markdown diagnostic report suitable for bug reports or Discord support.
pub fn build_diagnostic_report(game: &GameEntry, global_gfx: &GlobalGraphicsConfig) -> String {
    let sys = collect_system_diagnostics();
    // The NVIDIA and AMD libraries a Windows game takes
    #[cfg(windows)]
    let rt = runtimes::inspect_game_runtimes(game);
    let logs = read_game_logs(game, None, 200);
    let overrides = if game.use_global_graphics {
        graphics::compute_overrides_for_game(game, global_gfx)
    } else {
        std::collections::BTreeMap::new()
    };

    let mut out = String::new();
    let name = title_of(game);
    out.push_str(&format!("## Mango Diagnostic Report - {}\n\n", name));
    out.push_str(&format!(
        "- **Mango**: v{} ({})\n",
        sys.mango_version,
        if sys.portable_mode { "Portable" } else { "Standard" }
    ));
    out.push_str(&format!(
        "- **Game**: {} ({}) | Adapter: `{:?}` | Version: `{}`\n",
        name,
        game.platform,
        game.adapter,
        game.installed_version.as_deref().unwrap_or("unknown")
    ));
    if let Some(repo) = &game.repo {
        out.push_str(&format!("- **Repository**: `{}`\n", repo));
    }
    out.push_str(&about_the_pc(&sys));

    #[cfg(windows)]
    {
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
    }
    #[cfg(not(windows))]
    {
        let protons: Vec<(String, String)> = crate::launcher::proton::detect_protons()
            .into_iter()
            .map(|p| (p.name, p.kind))
            .collect();
        let linux_emus: Vec<(&str, &str)> = ["GameCube", "Wii U", "Switch", "Switch 2"]
            .into_iter()
            .filter_map(|console| {
                let cmd = crate::emulation::linux_engines::detect_linux_engine(
                    console, None, None,
                )?;
                let kind = match cmd {
                    crate::emulation::linux_engines::LinuxEngineCommand::Flatpak { .. } => {
                        "flatpak"
                    }
                    crate::emulation::linux_engines::LinuxEngineCommand::Binary(_) => "system",
                };
                Some((console, kind))
            })
            .collect();
        out.push_str(&format_linux_diagnostic_section(
            crate::system::in_gamescope(),
            crate::system::is_steam_deck(),
            &protons,
            &linux_emus,
        ));
    }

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

/// Formats anonymized Linux / Steam Deck details (names & kinds only, never personal paths).
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn format_linux_diagnostic_section(
    in_gamescope: bool,
    is_steam_deck: bool,
    protons: &[(String, String)],
    emulators: &[(&str, &str)],
) -> String {
    let mut out = String::from("\n### Linux & Steam Deck Environment\n");
    out.push_str(&format!(
        "- **Gamescope / Game Mode**: {} | **Steam Deck**: {}\n",
        if in_gamescope { "Yes" } else { "No" },
        if is_steam_deck { "Yes" } else { "No" }
    ));
    if protons.is_empty() {
        out.push_str("- **Proton runtimes**: None detected\n");
    } else {
        let list: Vec<String> = protons
            .iter()
            .take(6)
            .map(|(name, kind)| format!("`{}` ({})", anonymize_user(name), kind))
            .collect();
        out.push_str(&format!("- **Proton runtimes**: {}\n", list.join(", ")));
    }
    if emulators.is_empty() {
        out.push_str("- **System / Flatpak emulators**: None detected\n");
    } else {
        let list: Vec<String> = emulators
            .iter()
            .map(|(id, src)| format!("`{id}` ({src})"))
            .collect();
        out.push_str(&format!("- **System / Flatpak emulators**: {}\n", list.join(", ")));
    }
    out
}

#[cfg(test)]
mod linux_report_tests {
    use super::*;

    #[test]
    fn linux_diagnostic_section_formats_proton_and_emulators_without_paths() {
        let md = format_linux_diagnostic_section(
            true,
            true,
            &[("GE-Proton9-20".into(), "ge".into())],
            &[("dolphin", "flatpak"), ("cemu", "flatpak")],
        );
        assert!(md.contains("Gamescope / Game Mode**: Yes"));
        assert!(md.contains("Steam Deck**: Yes"));
        assert!(md.contains("`GE-Proton9-20` (ge)"));
        assert!(md.contains("`dolphin` (flatpak)"));
        assert!(!md.contains("/home/"));
    }
}

#[cfg(test)]
mod failure_report_tests {
    use super::*;

    #[test]
    fn a_failure_report_is_ready_for_an_issue_and_names_nobody() {
        let home = dirs::home_dir().expect("a home folder").to_string_lossy().to_string();
        let file = Path::new(&home).join("AppData").join("x.bin").to_string_lossy().to_string();
        let failure = crate::updater::Failure {
            title: "HeyListen".into(),
            error: "PREPARE_FAILED|OSError: [Errno 28] No space left on device".into(),
            lines: vec![format!("copying `{file}`"), "connecting to 192.168.1.23:8080".into()],
        };
        let report = failure_report(&failure, None);
        assert!(report.starts_with("## Mango Failure Report - HeyListen\n"), "{report}");
        assert!(report.contains("- **Error**: `PREPARE_FAILED|OSError: [Errno 28] No space left on device`\n"));
        assert!(report.contains("- **System**: "));
        assert!(report.contains("\n### Last Lines\n```text\ncopying '<USER_HOME>"), "{report}");
        assert!(report.contains("connecting to <IP>:8080\n```\n"), "{report}");
        assert!(!report.contains(&home) && !report.contains("192.168"));

        // A terminal's colors, and a compiler's whole command line
        assert_eq!(as_code("\u{1b}[1;32m[2/3]\u{1b}[0m Compiling \u{1b}[Kgame"), "[2/3] Compiling game");
        let long = as_code(&"clang -c x.c ".repeat(100));
        assert_eq!(long.chars().count(), 401);
        assert!(long.ends_with('…'));
        // B-9, RP-06: a terminal's title and link, and what is no text
        assert_eq!(as_code("\u{1b}]0;build\u{7}ok \u{1b}]8;;https://x.org\u{1b}\\here\u{1b}]8;;\u{1b}\\"), "ok here");
        assert_eq!(as_code("PREPARE_FAILED|one\rtwo\nthree\u{0}\ttab"), "PREPARE_FAILED|onetwothree tab");
        // RP-07: a progress bar that never went to the next line is cut before it is read
        let started = std::time::Instant::now();
        assert_eq!(as_code(&"x\r".repeat(2_000_000)).chars().count(), 401);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn gpu_makers_are_told_by_their_cards_names() {
        let names = ["NVIDIA GeForce RTX 4090", "AMD Radeon(TM) Graphics", "Intel(R) Arc(TM) A770", "Microsoft Basic Display Adapter", "NVIDIA RTX A2000"];
        assert_eq!(vendors_of(names.into_iter()), ["nvidia", "amd", "intel"]);
        assert!(vendors_of(["Parsec Virtual Display Adapter"].into_iter()).is_empty());
    }
}
