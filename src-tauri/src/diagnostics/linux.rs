//! What a report says of a Linux PC: its distribution, its session, its graphics cards.

use crate::models::GpuInfo;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

static GPU_CACHE: OnceLock<Vec<GpuInfo>> = OnceLock::new();

/// The cards, when the system already gave them this session.
pub(super) fn gpus_if_asked() -> Option<Vec<GpuInfo>> {
    GPU_CACHE.get().cloned()
}

/// The graphics cards the system's drivers hold, the one the screen is on first.
pub(super) fn gpus() -> Vec<GpuInfo> {
    GPU_CACHE.get_or_init(|| cards_in(Path::new("/sys/class/drm"))).clone()
}

fn cards_in(drm: &Path) -> Vec<GpuInfo> {
    let text = |path: std::path::PathBuf| {
        fs::read_to_string(path).map(|t| t.trim().to_string()).ok().filter(|t| !t.is_empty())
    };
    // card0, card1...: card0-HDMI-A-1 is one of its screens
    let mut cards: Vec<_> = fs::read_dir(drm)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|e| e.path().join("device"))
        .collect();
    cards.sort_by_key(|card| text(card.join("boot_vga")).as_deref() != Some("1"));
    cards
        .into_iter()
        .filter_map(|card| {
            let maker = match text(card.join("vendor"))?.as_str() {
                "0x10de" => "NVIDIA",
                "0x1002" => "AMD",
                "0x8086" => "Intel",
                _ => return None,
            };
            let driver = fs::canonicalize(card.join("driver"))
                .ok()
                .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()));
            let version = text(card.join("driver/module/version"));
            let slot = fs::canonicalize(&card).ok().and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()));
            Some(GpuInfo {
                name: slot.and_then(|slot| name_of(&slot)).unwrap_or_else(|| maker.to_string()),
                driver_version: [driver, version].into_iter().flatten().collect::<Vec<_>>().join(" "),
                vram_mb: text(card.join("mem_info_vram_total"))
                    .and_then(|bytes| bytes.parse::<u64>().ok())
                    .map_or(0, |bytes| bytes / (1024 * 1024)),
            })
        })
        .collect()
}

/// The name `lspci`, where there is one, gives the card of a PCI slot.
fn name_of(slot: &str) -> Option<String> {
    let mut command = Command::new("lspci");
    command.args(["-mm", "-s", slot]);
    crate::system::own_env(&mut command);
    let out = command.output().ok().filter(|out| out.status.success())?;
    card_name(&String::from_utf8_lossy(&out.stdout))
}

/// `04:00.0 "VGA compatible controller" "Advanced Micro Devices, Inc. [AMD/ATI]" "VanGogh [AMD Custom
/// GPU 0405]" ...`: the maker and the model, by their usual names when the list has them.
fn card_name(line: &str) -> Option<String> {
    let fields: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
    let usual = |text: &str| match (text.rfind('['), text.rfind(']')) {
        (Some(a), Some(b)) if a + 1 < b => text[a + 1..b].to_string(),
        _ => text.split([',', ' ']).next().unwrap_or(text).to_string(),
    };
    let (maker, model) = (usual(fields.get(1)?), fields.get(2)?.trim());
    let model = if model.contains('[') { usual(model) } else { model.to_string() };
    (!model.is_empty()).then(|| format!("{maker} {model}"))
}

pub(super) fn vulkan_present() -> bool {
    ["/lib/x86_64-linux-gnu", "/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib64"]
        .iter()
        .any(|dir| Path::new(dir).join("libvulkan.so.1").exists())
}

/// A Windows matter.
pub(super) fn vcredist_present() -> bool {
    false
}

/// `SteamOS Holo, Linux 6.11.11, KDE, wayland, AppImage (x86_64)`: what a bug often depends on.
pub(super) fn os_info() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|name| name.trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into());
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let parts = [
        Some(name),
        Some(format!("Linux {}", kernel.trim())),
        set("XDG_CURRENT_DESKTOP"),
        set("XDG_SESSION_TYPE"),
        crate::system::in_gamescope().then(|| "Gamescope".to_string()),
        crate::system::is_steam_deck().then(|| "Steam Deck".to_string()),
        set("APPIMAGE").map(|_| "AppImage".to_string()),
    ];
    format!("{} ({})", parts.into_iter().flatten().collect::<Vec<_>>().join(", "), std::env::consts::ARCH)
}

pub(super) fn computer_name() -> Option<String> {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    Some(name.trim().to_string()).filter(|name| !name.is_empty() && name != "localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_goes_by_its_usual_name() {
        let name = |line: &str| card_name(line).unwrap_or_default();
        assert_eq!(
            name(r#"01:00.0 "VGA compatible controller" "NVIDIA Corporation" "AD102 [GeForce RTX 4090]" -ra1 "x" "y""#),
            "NVIDIA GeForce RTX 4090"
        );
        assert_eq!(
            name(r#"04:00.0 "VGA compatible controller" "Advanced Micro Devices, Inc. [AMD/ATI]" "VanGogh [AMD Custom GPU 0405]" "" """#),
            "AMD/ATI AMD Custom GPU 0405"
        );
        assert_eq!(
            name(r#"00:02.0 "VGA compatible controller" "Intel Corporation" "HD Graphics 620" "" """#),
            "Intel HD Graphics 620"
        );
        assert_eq!(card_name("nothing"), None);
    }
}
