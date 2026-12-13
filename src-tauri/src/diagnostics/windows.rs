//! What a report says of a Windows PC.

use crate::models::GpuInfo;
use serde_json::Value;
use std::path::Path;
use std::sync::OnceLock;

static GPU_CACHE: OnceLock<Vec<GpuInfo>> = OnceLock::new();

pub(super) fn gpus() -> Vec<GpuInfo> {
    GPU_CACHE
        .get_or_init(|| {
            let mut cmd = std::process::Command::new(crate::system::tool("powershell.exe"));
            cmd.args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion, AdapterRAM | ConvertTo-Json -Compress",
            ]);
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
