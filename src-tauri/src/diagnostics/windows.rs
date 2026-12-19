//! What a report says of a Windows PC.

use crate::models::GpuInfo;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The graphics cards, once Windows named them.
static CARDS: OnceLock<Vec<GpuInfo>> = OnceLock::new();

/// How long it has to: with its management service stuck, it never answered, nor did the report.
const LIMIT: Duration = Duration::from_secs(15);

/// When it last did not answer: the card that asks as the player comes back to Mango would wait as long each time.
static NO_ANSWER: Mutex<Option<Instant>> = Mutex::new(None);
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(60);

const CARDS_SCRIPT: &str =
    "Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion, AdapterRAM | ConvertTo-Json -Compress";

/// The cards, when the system already gave them this session.
pub(super) fn gpus_if_asked() -> Option<Vec<GpuInfo>> {
    CARDS.get().cloned()
}

pub(super) fn gpus() -> Vec<GpuInfo> {
    if let Some(cards) = CARDS.get() {
        return cards.clone();
    }
    let mut no_answer = NO_ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cards) = CARDS.get() {
        return cards.clone();
    }
    if no_answer.is_some_and(|when| when.elapsed() < ASKED_AGAIN_AFTER) {
        return Vec::new();
    }
    // Asked again later when it fails, or names none: a PC has one at least
    match answer_to(CARDS_SCRIPT, LIMIT).map(|answer| cards_in(&answer)).filter(|cards| !cards.is_empty()) {
        Some(cards) => CARDS.get_or_init(|| cards).clone(),
        None => {
            *no_answer = Some(Instant::now());
            Vec::new()
        }
    }
}

/// What a PowerShell script prints. `None` when it fails, or takes longer than `limit`.
fn answer_to(script: &str, limit: Duration) -> Option<String> {
    let mut child = Command::new(crate::system::tool("powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .ok()?;
    let until = Instant::now() + limit;
    let ended = loop {
        match child.try_wait() {
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Ok(ended) => break ended,
            Err(_) => break None,
        }
    };
    let Some(ended) = ended else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let mut answer = Vec::new();
    child.stdout.take()?.read_to_end(&mut answer).ok()?;
    ended.success().then(|| String::from_utf8_lossy(&answer).into_owned())
}

/// One card, or a list of them.
fn cards_in(answer: &str) -> Vec<GpuInfo> {
    let cards = match serde_json::from_str::<Value>(answer.trim()) {
        Ok(Value::Array(cards)) => cards,
        Ok(card @ Value::Object(_)) => vec![card],
        _ => return Vec::new(),
    };
    let text = |card: &Value, key: &str| card.get(key).and_then(Value::as_str).map(|v| v.trim().to_string());
    cards
        .iter()
        .filter_map(|card| {
            Some(GpuInfo {
                name: text(card, "Name")?,
                driver_version: text(card, "DriverVersion").unwrap_or_else(|| "unknown".into()),
                vram_mb: card.get("AdapterRAM").and_then(Value::as_u64).unwrap_or(0) / (1024 * 1024),
            })
        })
        .collect()
}

pub(super) fn vulkan_present() -> bool {
    Path::new(r"C:\Windows\System32\vulkan-1.dll").is_file()
}

/// Visual C++'s libraries, which many recomps are built against.
pub(super) fn vcredist_present() -> bool {
    Path::new(r"C:\Windows\System32\vcruntime140_1.dll").is_file()
        || Path::new(r"C:\Windows\System32\vcruntime140.dll").is_file()
}

/// The Windows a report names, once asked.
static NAMED: OnceLock<String> = OnceLock::new();

pub(super) fn os_info() -> String {
    NAMED
        .get_or_init(|| {
            let ver = Command::new(crate::system::tool("cmd.exe"))
                .args(["/d", "/c", "ver"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x08000000) // CREATE_NO_WINDOW
                .output()
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
                .unwrap_or_default();
            windows_named(&ver)
        })
        .clone()
}

/// `Microsoft Windows [version 10.0.26200.7462]`, in any language, -> `Windows 11 (10.0.26200.7462,
/// x86_64)`: Windows 11 still says 10.0, its build tells it apart.
fn windows_named(ver: &str) -> String {
    let arch = std::env::consts::ARCH;
    let number = ver
        .split(['[', ']'])
        .nth(1)
        .and_then(|inside| inside.split_whitespace().last())
        .filter(|n| n.split('.').count() >= 3 && n.chars().all(|c| c.is_ascii_digit() || c == '.'));
    let Some(number) = number else {
        return format!("Windows ({arch})");
    };
    let build: u32 = number.split('.').nth(2).and_then(|b| b.parse().ok()).unwrap_or(0);
    let name = match number.starts_with("10.0.") {
        true if build >= 22000 => "Windows 11",
        true => "Windows 10",
        false => "Windows",
    };
    format!("{name} ({number}, {arch})")
}

pub(super) fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_windows_does_not_answer_is_given_up() {
        let from = Instant::now();
        assert_eq!(answer_to("Start-Sleep 30; 'late'", Duration::from_millis(1500)), None);
        assert!(from.elapsed() < Duration::from_secs(10));
        assert_eq!(answer_to("'in time'", LIMIT).as_deref().map(str::trim), Some("in time"));
        assert_eq!(answer_to("'in time'; exit 3", LIMIT), None);
    }

    #[test]
    fn a_report_names_the_windows_with_its_build() {
        let arch = std::env::consts::ARCH;
        let named = windows_named("\r\nMicrosoft Windows [version 10.0.26200.7462]\r\n");
        assert_eq!(named, format!("Windows 11 (10.0.26200.7462, {arch})"));
        let named = windows_named("Microsoft Windows [Version 10.0.19045.5965]");
        assert_eq!(named, format!("Windows 10 (10.0.19045.5965, {arch})"));
        assert_eq!(windows_named(""), format!("Windows ({arch})"));
        assert!(os_info().starts_with("Windows 1"), "{}", os_info());
    }

    #[test]
    fn one_graphics_card_or_several_are_read() {
        let names = |answer: &str| cards_in(answer).into_iter().map(|c| (c.name, c.driver_version, c.vram_mb)).collect::<Vec<_>>();
        let card = r#"{"Name":"AMD Radeon RX 9070 ","DriverVersion":"32.0.1","AdapterRAM":4293918720}"#;
        let amd = ("AMD Radeon RX 9070".to_string(), "32.0.1".to_string(), 4095);
        assert_eq!(names(card), [amd.clone()]);
        let other = ("Screen".to_string(), "unknown".to_string(), 0);
        assert_eq!(names(&format!(r#"[{card},{{"Name":"Screen","DriverVersion":null,"AdapterRAM":null}}]"#)), [amd, other]);
        assert!(names("").is_empty() && names("null").is_empty());
    }
}
