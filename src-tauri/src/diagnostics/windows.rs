//! What a report says of a Windows PC.

use crate::models::GpuInfo;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The graphics cards, once Windows named them.
static CARDS: OnceLock<Vec<GpuInfo>> = OnceLock::new();

/// How long it has to: with its management service stuck, it never answered, nor did the report.
const LIMIT: Duration = Duration::from_secs(15);

const CARDS_SCRIPT: &str =
    "Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion, AdapterRAM | ConvertTo-Json -Compress";

pub(super) fn gpus() -> Vec<GpuInfo> {
    if let Some(cards) = CARDS.get() {
        return cards.clone();
    }
    // Asked again the next time
    let Some(answer) = answer_to(CARDS_SCRIPT, LIMIT) else {
        return Vec::new();
    };
    CARDS.get_or_init(|| cards_in(&answer)).clone()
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

pub(super) fn os_info() -> String {
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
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
