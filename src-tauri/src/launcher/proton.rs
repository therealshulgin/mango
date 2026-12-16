//! Automatic Steam Proton & GE-Proton discovery and isolated prefix launching for Windows-only
//! recompilations on Linux and Steam Deck.
//!
//! All discovery, version ranking, PE detection, and command-building logic is cross-platform so
//! it is unit-tested on both Windows and Linux CI runners.

#![cfg_attr(windows, allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// One installed Proton or GE-Proton compatibility tool found on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtonRuntime {
    pub name: String,
    pub proton_script: String,
    pub steam_root: String,
    /// `"ge"` | `"experimental"` | `"hotfix"` | `"stable"` | `"custom"`
    pub kind: String,
}

/// Prepared launch specification wrapping a Windows `.exe` through Proton.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtonLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
}

/// Returns `true` when `path` is a Windows PE executable (`MZ` magic when the file exists on disk;
/// falls back to the `.exe` extension only when inspecting a non-existent path).
pub fn is_windows_pe(path: &Path) -> bool {
    if path.is_file() {
        let Ok(mut file) = File::open(path) else {
            return false;
        };
        let mut magic = [0u8; 2];
        return file.read_exact(&mut magic).is_ok() && &magic == b"MZ";
    }
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Parses extra Steam library paths from `<steam_root>/steamapps/libraryfolders.vdf`.
pub fn parse_steam_library_folders(vdf_text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in vdf_text.lines() {
        let Some((_, after)) = line.split_once("\"path\"") else {
            continue;
        };
        let after = after.trim_start();
        let Some(rest) = after.strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let unescaped = rest[..end].replace("\\\\", "\\");
        if !unescaped.is_empty() {
            paths.push(PathBuf::from(unescaped));
        }
    }
    paths
}

fn classify_proton(name: &str) -> (&'static str, (u8, u32, u32)) {
    let lower = name.to_ascii_lowercase();
    let nums: Vec<u32> = lower
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    let major = nums.first().copied().unwrap_or(0);
    let minor = nums.get(1).copied().unwrap_or(0);
    if lower.contains("ge-proton") || lower.contains("proton-ge") {
        ("ge", (4, major, minor))
    } else if lower.contains("experimental") {
        ("experimental", (3, major, minor))
    } else if lower.contains("hotfix") {
        ("hotfix", (2, major, minor))
    } else {
        ("stable", (1, major, minor))
    }
}

/// Scans `steam_roots` (plus any extra libraries declared in `libraryfolders.vdf`) for valid
/// Proton / GE-Proton runtimes containing a `proton` launcher script, sorted best-first.
pub fn find_protons_in(steam_roots: &[PathBuf]) -> Vec<ProtonRuntime> {
    let mut found: Vec<(ProtonRuntime, (u8, u32, u32))> = Vec::new();
    let mut seen_scripts: Vec<PathBuf> = Vec::new();

    for root in steam_roots {
        if !root.is_dir() {
            continue;
        }
        let mut library_roots = vec![root.clone()];
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(text) = fs::read_to_string(&vdf) {
            for extra in parse_steam_library_folders(&text) {
                if extra.is_dir() && !library_roots.contains(&extra) {
                    library_roots.push(extra);
                }
            }
        }

        let mut candidate_dirs: Vec<PathBuf> = Vec::new();
        // Custom compatibility tools (GE-Proton etc.)
        candidate_dirs.push(root.join("compatibilitytools.d"));
        for lib in &library_roots {
            candidate_dirs.push(lib.join("steamapps").join("common"));
        }

        for parent in candidate_dirs {
            let Ok(entries) = fs::read_dir(&parent) else {
                continue;
            };
            for entry in entries.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let is_proton_dir = name
                    .to_ascii_lowercase()
                    .split(|c: char| matches!(c, ' ' | '-' | '_' | '.'))
                    .any(|part| part.starts_with("proton"));
                if !is_proton_dir {
                    continue;
                }
                let script = dir.join("proton");
                if !script.is_file() || seen_scripts.contains(&script) {
                    continue;
                }
                seen_scripts.push(script.clone());
                let (kind, rank) = classify_proton(&name);
                found.push((
                    ProtonRuntime {
                        name,
                        proton_script: script.to_string_lossy().into_owned(),
                        steam_root: root.to_string_lossy().into_owned(),
                        kind: kind.to_string(),
                    },
                    rank,
                ));
            }
        }
    }

    found.sort_by(|(a, ra), (b, rb)| rb.cmp(ra).then_with(|| a.name.cmp(&b.name)));
    found.into_iter().map(|(rt, _)| rt).collect()
}

/// Discovers installed Steam / Flatpak Steam Proton runtimes on the current machine.
pub fn detect_protons() -> Vec<ProtonRuntime> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(env_root) = std::env::var("STEAM_DIR") {
        if !env_root.trim().is_empty() {
            roots.push(PathBuf::from(env_root));
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.steam/steam",
        ] {
            let p = home.join(rel);
            if p.is_dir() && !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    find_protons_in(&roots)
}

/// Selects the configured Proton runtime (if valid), otherwise the best auto-detected one.
pub fn pick_runtime(preferred: Option<&str>, available: &[ProtonRuntime]) -> Option<ProtonRuntime> {
    if let Some(raw) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(exact) = available
            .iter()
            .find(|r| r.proton_script == raw || r.name == raw)
        {
            return Some(exact.clone());
        }
        let p = Path::new(raw);
        let script = if p.is_dir() { p.join("proton") } else { p.to_path_buf() };
        if script.is_file() {
            let steam_root = available
                .first()
                .map(|r| r.steam_root.clone())
                .unwrap_or_else(|| {
                    dirs::home_dir()
                        .map(|h| h.join(".local/share/Steam").to_string_lossy().into_owned())
                        .unwrap_or_default()
                });
            let name = script
                .parent()
                .and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Custom Proton".into());
            return Some(ProtonRuntime {
                name,
                proton_script: script.to_string_lossy().into_owned(),
                steam_root,
                kind: "custom".into(),
            });
        }
    }
    available.first().cloned()
}

/// Isolated per-game Proton compatdata prefix directory under Mango's data folder.
pub fn prefix_dir(base_data_dir: &Path, game_id: &str) -> PathBuf {
    let safe: String = game_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .take(96)
        .collect();
    let folder = if safe.is_empty() { "game".to_string() } else { safe };
    base_data_dir.join("proton-prefixes").join(folder)
}

/// Builds the command, arguments, and environment to run `exe_path` under `runtime`.
pub fn build_launch(
    runtime: &ProtonRuntime,
    exe_path: &Path,
    game_args: &[String],
    prefix: &Path,
) -> ProtonLaunch {
    let mut args = Vec::with_capacity(game_args.len() + 2);
    args.push("run".to_string());
    args.push(exe_path.to_string_lossy().into_owned());
    args.extend(game_args.iter().cloned());

    let mut env = HashMap::new();
    env.insert(
        "STEAM_COMPAT_DATA_PATH".to_string(),
        prefix.to_string_lossy().into_owned(),
    );
    env.insert(
        "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_string(),
        runtime.steam_root.clone(),
    );
    env.insert("STEAM_COMPAT_APP_ID".to_string(), "0".to_string());
    env.insert("SteamAppId".to_string(), "0".to_string());
    ProtonLaunch {
        program: PathBuf::from(&runtime.proton_script),
        args,
        env,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_and_ranks_ge_experimental_and_stable_protons() {
        let root = std::env::temp_dir().join(format!("mango-proton-{}", uuid::Uuid::new_v4()));
        let steam = root.join("Steam");
        let extra = root.join("SDCard");
        for dir in [
            steam.join("steamapps/common/Proton 8.0"),
            steam.join("steamapps/common/Proton 9.0"),
            steam.join("steamapps/common/Proton - Experimental"),
            steam.join("compatibilitytools.d/GE-Proton9-20"),
            steam.join("compatibilitytools.d/GE-Proton8-32"),
            extra.join("steamapps/common/Proton 10.0"),
            steam.join("steamapps/common/NotAProtonTool"),
        ] {
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("proton"), b"#!/usr/bin/env python3\n").unwrap();
        }
        // Broken folder missing `proton` script must be ignored
        fs::create_dir_all(steam.join("steamapps/common/Proton 99.0")).unwrap();
        fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n  \"0\" {{ \"path\" \"{}\" }}\n  \"1\" {{ \"path\" \"{}\" }}\n}}\n",
                steam.to_string_lossy().replace('\\', "\\\\"),
                extra.to_string_lossy().replace('\\', "\\\\"),
            ),
        )
        .unwrap();

        let found = find_protons_in(&[steam.clone()]);
        let names: Vec<&str> = found.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "GE-Proton9-20",
                "GE-Proton8-32",
                "Proton - Experimental",
                "Proton 10.0",
                "Proton 9.0",
                "Proton 8.0",
            ]
        );
        assert_eq!(found[0].kind, "ge");
        assert_eq!(found[2].kind, "experimental");

        let picked = pick_runtime(Some("Proton 9.0"), &found).unwrap();
        assert_eq!(picked.name, "Proton 9.0");

        let prefix = prefix_dir(&root, "totk/recomp:1");
        assert!(prefix.ends_with(Path::new("proton-prefixes").join("totk_recomp_1")));

        let launch = build_launch(
            &found[0],
            Path::new("/games/TotK/totk.exe"),
            &["--fullscreen".into()],
            &prefix,
        );
        assert_eq!(launch.args, ["run", "/games/TotK/totk.exe", "--fullscreen"]);
        assert_eq!(
            launch.env.get("STEAM_COMPAT_CLIENT_INSTALL_PATH").map(String::as_str),
            Some(steam.to_string_lossy().as_ref())
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_pe_detection_checks_extension_and_mz_header() {
        let dir = std::env::temp_dir().join(format!("mango-pe-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mz = dir.join("game.bin");
        let elf = dir.join("game_linux");
        let elf_named_exe = dir.join("lichii.exe");
        fs::write(&mz, b"MZ\x90\x00").unwrap();
        fs::write(&elf, b"\x7fELF\x02\x01").unwrap();
        fs::write(&elf_named_exe, b"\x7fELF\x02\x01").unwrap();
        assert!(is_windows_pe(&mz));
        // Non-existent path still falls back to extension heuristic
        assert!(is_windows_pe(Path::new("anything.EXE")));
        assert!(!is_windows_pe(&elf));
        // BLUE-BE-04: An existing Linux ELF binary named .exe must NEVER be misrouted through Proton
        assert!(!is_windows_pe(&elf_named_exe));
        let _ = fs::remove_dir_all(&dir);
    }
}
