use crate::config::{catalog_cache_path, write_atomic};
use crate::models::{AdapterKind, CatalogItem, CatalogResponse};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::time::Duration;

const MAX_CATALOG_BYTES: usize = 2 * 1024 * 1024;
const MAX_CATALOG_ITEMS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RemoteCatalogEnvelope {
    #[serde(default)]
    updated_at: Option<String>,
    items: Vec<CatalogItem>,
}

fn is_valid_catalog_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// True when `name` is a single, plain Windows folder name (no separators, drive prefix,
/// `..`, reserved device name or trailing dot/space).
pub fn is_safe_folder_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 120 || name.trim() != name {
        return false;
    }
    if name.starts_with('.') || name.ends_with('.') {
        return false;
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    let reserved_numbered = stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.as_bytes()[3].is_ascii_digit();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") && !reserved_numbered
}

fn is_repo_segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s != "."
        && s != ".."
        && s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Accepts `owner/name` (GitHub) or `forgejo:<public host>/owner/name`.
pub fn is_valid_repo(repo: &str) -> bool {
    if let Some(rest) = repo.strip_prefix("forgejo:") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() != 3 || !is_repo_segment(parts[1]) || !is_repo_segment(parts[2]) {
            return false;
        }
        let host = parts[0];
        host.contains('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            && crate::net::check_https_url(&format!("https://{}/", host)).is_ok()
    } else {
        let parts: Vec<&str> = repo.split('/').collect();
        parts.len() == 2 && is_repo_segment(parts[0]) && is_repo_segment(parts[1])
    }
}

pub fn is_valid_accent(color: &str) -> bool {
    let hex = color.strip_prefix('#').unwrap_or("");
    matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Drops remote entries that could escape the install folder or point at a non-public source.
fn sanitize_remote_item(mut item: CatalogItem) -> Option<CatalogItem> {
    if !is_valid_catalog_id(&item.id)
        || !is_safe_folder_name(&item.default_folder_name)
        || !is_valid_repo(&item.repo)
        || item.name.trim().is_empty()
    {
        return None;
    }
    item.website = item
        .website
        .filter(|w| crate::net::check_https_url(w).is_ok());
    if !is_valid_accent(&item.accent_color) {
        item.accent_color = "#FF6B4A".into();
    }
    item.name = truncate_chars(&item.name, 160);
    item.project_name = truncate_chars(&item.project_name, 160);
    item.platform = truncate_chars(&item.platform, 40);
    item.description = truncate_chars(&item.description, 2000);
    item.tags = item
        .tags
        .into_iter()
        .take(12)
        .map(|t| truncate_chars(&t, 40))
        .collect();
    Some(item)
}

fn sanitize_remote_items(items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .take(MAX_CATALOG_ITEMS)
        .filter_map(sanitize_remote_item)
        .filter(|i| seen.insert(i.id.clone()))
        .collect()
}

fn merge_catalog(builtin: Vec<CatalogItem>, remote: Vec<CatalogItem>) -> Vec<CatalogItem> {
    let mut merged = builtin;
    for item in remote {
        if let Some(slot) = merged.iter_mut().find(|x| x.id == item.id) {
            // A remote catalog may refresh presentation fields of a built-in project, but never
            // redirect where it is downloaded from or how it is installed.
            let repo = std::mem::take(&mut slot.repo);
            let adapter = slot.adapter.clone();
            let folder = std::mem::take(&mut slot.default_folder_name);
            *slot = item;
            slot.repo = repo;
            slot.adapter = adapter;
            slot.default_folder_name = folder;
        } else {
            merged.push(item);
        }
    }
    merged
}

fn parse_catalog_json(raw: &str) -> Result<(Vec<CatalogItem>, Option<String>), String> {
    let raw = raw.trim_start_matches('\u{feff}');
    if let Ok(env) = serde_json::from_str::<RemoteCatalogEnvelope>(raw) {
        return Ok((sanitize_remote_items(env.items), env.updated_at));
    }
    if let Ok(list) = serde_json::from_str::<Vec<CatalogItem>>(raw) {
        return Ok((sanitize_remote_items(list), None));
    }
    Err("Invalid catalog JSON schema (expected { items: [...] } or [...])".into())
}

pub fn export_builtin_catalog_json() -> String {
    let env = RemoteCatalogEnvelope {
        updated_at: Some(Utc::now().to_rfc3339()),
        items: builtin_catalog(),
    };
    serde_json::to_string_pretty(&env).unwrap_or_else(|_| "{}".into())
}

/// Loads the catalog from a remote JSON URL when configured, with local cache & built-in offline fallback.
pub async fn fetch_catalog(remote_url: &str, force_refresh: bool) -> CatalogResponse {
    let builtin = builtin_catalog();
    let url = remote_url.trim();

    if url.is_empty() {
        return CatalogResponse {
            items: builtin,
            source: "builtin".into(),
            source_url: None,
            updated_at: None,
            warning: None,
        };
    }

    let cache_path = catalog_cache_path();

    // Use recent local cache (< 6 hours) when not forcing a manual refresh
    if !force_refresh && cache_path.is_file() {
        if let Ok(meta) = fs::metadata(&cache_path) {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = modified.elapsed() {
                    if age < Duration::from_secs(6 * 3600) {
                        if let Ok(raw) = fs::read_to_string(&cache_path) {
                            if let Ok((items, updated_at)) = parse_catalog_json(&raw) {
                                return CatalogResponse {
                                    items: merge_catalog(builtin, items),
                                    source: "cache".into(),
                                    source_url: Some(url.to_string()),
                                    updated_at,
                                    warning: None,
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    // Fetch live remote catalog.json (public https only, bounded size)
    if let Err(e) = crate::net::validate_public_https_url(url).await {
        return fallback_catalog(builtin, url, &cache_path, e);
    }
    let client = match crate::net::http_client(10) {
        Ok(c) => c,
        Err(e) => {
            return CatalogResponse {
                items: builtin,
                source: "builtin".into(),
                source_url: Some(url.to_string()),
                updated_at: None,
                warning: Some(e),
            };
        }
    };

    match client.get(url).send().await {
        Ok(resp) if resp.status().is_success() => {
            match crate::net::read_body_limited(resp, MAX_CATALOG_BYTES).await {
                Ok(bytes) => match parse_catalog_json(&String::from_utf8_lossy(&bytes)) {
                    Ok((items, updated_at)) => {
                        let stamp = updated_at.unwrap_or_else(|| Utc::now().to_rfc3339());
                        let cached = RemoteCatalogEnvelope {
                            updated_at: Some(stamp.clone()),
                            items: items.clone(),
                        };
                        if let Ok(json) = serde_json::to_string_pretty(&cached) {
                            if let Err(e) = write_atomic(&cache_path, json.as_bytes()) {
                                eprintln!("[mango] catalog cache write failed: {}", e);
                            }
                        }
                        CatalogResponse {
                            items: merge_catalog(builtin, items),
                            source: "remote".into(),
                            source_url: Some(url.to_string()),
                            updated_at: Some(stamp),
                            warning: None,
                        }
                    }
                    Err(parse_err) => fallback_catalog(builtin, url, &cache_path, parse_err),
                },
                Err(e) => fallback_catalog(builtin, url, &cache_path, e),
            }
        }
        Ok(resp) => fallback_catalog(
            builtin,
            url,
            &cache_path,
            format!("HTTP {}", resp.status()),
        ),
        Err(e) => fallback_catalog(builtin, url, &cache_path, e.to_string()),
    }
}

fn fallback_catalog(
    builtin: Vec<CatalogItem>,
    url: &str,
    cache_path: &std::path::Path,
    err: String,
) -> CatalogResponse {
    if let Ok(raw) = fs::read_to_string(cache_path) {
        if let Ok((items, updated_at)) = parse_catalog_json(&raw) {
            return CatalogResponse {
                items: merge_catalog(builtin, items),
                source: "cache".into(),
                source_url: Some(url.to_string()),
                updated_at,
                warning: Some(err),
            };
        }
    }
    CatalogResponse {
        items: builtin,
        source: "builtin".into(),
        source_url: Some(url.to_string()),
        updated_at: None,
        warning: Some(err),
    }
}

pub fn builtin_catalog() -> Vec<CatalogItem> {
    vec![
        CatalogItem {
            id: "totk-recomp".into(),
            name: "The Legend of Zelda: Tears of the Kingdom".into(),
            project_name: "TotK Recomp".into(),
            platform: "Switch".into(),
            description: "Recompilation statique PC native (Vulkan, 60-240 FPS, DLSS/DLAA, FSR 3/4, HDR, mods, ultrawide).".into(),
            repo: "valentderah/totk-pc-recomp".into(),
            website: Some("https://github.com/valentderah/totk-pc-recomp".into()),
            adapter: AdapterKind::TotkRecomp,
            default_folder_name: "The Legend of Zelda Tears of the Kingdom".into(),
            accent_color: "#22C58B".into(),
            tags: vec!["Zelda".into(), "Vulkan".into(), "DLSS".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "dkb-recomp".into(),
            name: "Donkey Kong Bananza".into(),
            project_name: "DKB Recomp".into(),
            platform: "Switch 2".into(),
            description: "Port PC natif de Donkey Kong Bananza (Vulkan, DLSS + Frame Gen, HDR natif, RenHDrum, UltraWide).".into(),
            repo: "Lucas-blip-png/dkb-pc-recomp".into(),
            website: Some("https://github.com/Lucas-blip-png/dkb-pc-recomp".into()),
            adapter: AdapterKind::DkbRecomp,
            default_folder_name: "Donkey Kong Bananza".into(),
            accent_color: "#F59E0B".into(),
            tags: vec!["Switch 2".into(), "DLSS".into(), "Frame Gen".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "longshot".into(),
            name: "The Legend of Zelda: Ocarina of Time".into(),
            project_name: "Longshot".into(),
            platform: "Switch 2".into(),
            description: "Recompilation native PC du remake Switch 2 d'Ocarina of Time (Ray Tracing, DLSS/FSR 4, profils, mods).".into(),
            repo: "forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher".into(),
            website: Some("https://longshot.magicbean.dev/".into()),
            adapter: AdapterKind::Longshot,
            default_folder_name: "Longshot".into(),
            accent_color: "#38BDF8".into(),
            tags: vec!["Switch 2".into(), "Ray Tracing".into(), "Zelda".into()],
        },
        CatalogItem {
            id: "heylisten".into(),
            name: "The Legend of Zelda: Ocarina of Time (HeyListen)".into(),
            project_name: "HeyListen".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC Switch 2 d'Ocarina of Time basée sur Hookshot (DLSS 4/4.5, FSR 4, Frame Gen, HDR RenoDX, ultrawide).".into(),
            repo: "Sacrappy/HeyListen".into(),
            website: Some("https://github.com/Sacrappy/HeyListen".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Ocarina of Time HeyListen".into(),
            accent_color: "#0EA5E9".into(),
            tags: vec!["Switch 2".into(), "DLSS".into(), "Frame Gen".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "mkw-recomp".into(),
            name: "Mario Kart World".into(),
            project_name: "MKW Recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique PC de Mario Kart World avec résolution jusqu'en 5K, HDR et ultrawide.".into(),
            repo: "adriadam10/mkw-recomp".into(),
            website: Some("https://github.com/adriadam10/mkw-recomp".into()),
            adapter: AdapterKind::MkwRecomp,
            default_folder_name: "Mario Kart World".into(),
            accent_color: "#EF4444".into(),
            tags: vec!["Switch 2".into(), "Course".into(), "5K".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "odyssey-recomp".into(),
            name: "Super Mario Odyssey".into(),
            project_name: "Super Odyssey PC Recomp".into(),
            platform: "Switch".into(),
            description: "Port PC natif de Super Mario Odyssey (haut FPS, SMAA/FXAA, ombres/textures améliorées, ultrawide).".into(),
            repo: "Simon3Sarkis/super-odyssey-pc-recomp".into(),
            website: Some("https://github.com/Simon3Sarkis/super-odyssey-pc-recomp".into()),
            adapter: AdapterKind::OdysseyRecomp,
            default_folder_name: "Super Mario Odyssey".into(),
            accent_color: "#E11D48".into(),
            tags: vec!["Mario".into(), "144 FPS".into(), "Auto-MAJ".into()],
        },
        CatalogItem {
            id: "wondershot".into(),
            name: "Super Mario Bros. Wonder (Switch 2 Edition)".into(),
            project_name: "Wondershot".into(),
            platform: "Switch 2".into(),
            description: "Recompilation Switch 2 Edition basée sur l'architecture Longshot (haut FPS, ultrawide, HDR).".into(),
            repo: "Kendoismebutmaybenot/wondershot".into(),
            website: Some("https://github.com/Kendoismebutmaybenot/wondershot".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Super Mario Bros Wonder".into(),
            accent_color: "#FB7185".into(),
            tags: vec!["Switch 2".into(), "Mario".into(), "Plateforme".into()],
        },
        CatalogItem {
            id: "mtf-recomp".into(),
            name: "Mario Tennis Fever".into(),
            project_name: "MTF-Recomp".into(),
            platform: "Switch 2".into(),
            description: "Port statique natif Windows x86-64 de Mario Tennis Fever (4K, 60 FPS, Vulkan, DLSS/FSR, HDR10).".into(),
            repo: "kayochiaradia/mtf-recomp".into(),
            website: Some("https://github.com/kayochiaradia/mtf-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Mario Tennis Fever".into(),
            accent_color: "#84CC16".into(),
            tags: vec!["Switch 2".into(), "Sport".into(), "4K".into()],
        },
        CatalogItem {
            id: "space-animals".into(),
            name: "Star Fox (Switch 2)".into(),
            project_name: "SpaceAnimalsRecomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC native de Star Fox (Switch 2) traduisant ARM64/NVN2 vers Vulkan/SPIR-V.".into(),
            repo: "SerenityG4K/SpaceAnimalsRecomp".into(),
            website: Some("https://github.com/SerenityG4K/SpaceAnimalsRecomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Star Fox".into(),
            accent_color: "#60A5FA".into(),
            tags: vec!["Switch 2".into(), "Action".into(), "Vulkan".into()],
        },
        CatalogItem {
            id: "recompia".into(),
            name: "Pokémon Pokopia".into(),
            project_name: "Recompia".into(),
            platform: "Switch 2".into(),
            description: "Recompilation native Windows/Linux/macOS de Pokémon Pokopia avec support Link Play.".into(),
            repo: "Dittobyte/Recompia".into(),
            website: Some("https://github.com/Dittobyte/Recompia".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Pokemon Pokopia".into(),
            accent_color: "#34D399".into(),
            tags: vec!["Switch 2".into(), "Pokémon".into(), "Cozy".into()],
        },
        CatalogItem {
            id: "fefw-recomp".into(),
            name: "Fire Emblem: Fortune's Weave".into(),
            project_name: "fefw-recomp".into(),
            platform: "Switch 2".into(),
            description: "Port PC natif de Fire Emblem: Fortune's Weave via recompilation statique et backend Vulkan.".into(),
            repo: "metrist38/fefw-recomp".into(),
            website: Some("https://github.com/metrist38/fefw-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Fire Emblem Fortunes Weave".into(),
            accent_color: "#818CF8".into(),
            tags: vec!["Switch 2".into(), "Tactical RPG".into()],
        },
        CatalogItem {
            id: "hwaoi-recomp".into(),
            name: "Hyrule Warriors: Age of Imprisonment".into(),
            project_name: "hwaoi-recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique Windows/Linux avec rendu Vulkan pour Hyrule Warriors: Age of Imprisonment.".into(),
            repo: "Alano6678/hwaoi-recomp".into(),
            website: Some("https://github.com/Alano6678/hwaoi-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Hyrule Warriors Age of Imprisonment".into(),
            accent_color: "#FBBF24".into(),
            tags: vec!["Switch 2".into(), "Zelda".into(), "Action".into()],
        },
        CatalogItem {
            id: "xc2-ns2-recomp".into(),
            name: "Xenoblade Chronicles 2 (Switch 2 Edition)".into(),
            project_name: "xc2-ns2-recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation statique PC de Xenoblade Chronicles 2 — Nintendo Switch 2 Edition.".into(),
            repo: "weile10000/xc2-ns2-recomp".into(),
            website: Some("https://github.com/weile10000/xc2-ns2-recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Xenoblade Chronicles 2".into(),
            accent_color: "#06B6D4".into(),
            tags: vec!["Switch 2".into(), "JRPG".into()],
        },
        CatalogItem {
            id: "lza-recomp".into(),
            name: "Pokémon Legends: Z-A".into(),
            project_name: "LZA-Recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC native de Pokémon Legends: Z-A avec support des mises à jour et DLC.".into(),
            repo: "MrWifi1143/LZA-Recomp".into(),
            website: Some("https://github.com/MrWifi1143/LZA-Recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Pokemon Legends Z-A".into(),
            accent_color: "#10B981".into(),
            tags: vec!["Switch 2".into(), "Pokémon".into()],
        },
        CatalogItem {
            id: "kirby-air-riders".into(),
            name: "Kirby Air Riders".into(),
            project_name: "Kirby-Air-Riders-Recomp".into(),
            platform: "Switch 2".into(),
            description: "Recompilation PC de Kirby Air Riders basée sur la chaîne switch2-recomp.".into(),
            repo: "voerasdotcom/Kirby-Air-Riders-Recomp".into(),
            website: Some("https://github.com/voerasdotcom/Kirby-Air-Riders-Recomp".into()),
            adapter: AdapterKind::RecompManifest,
            default_folder_name: "Kirby Air Riders".into(),
            accent_color: "#F472B6".into(),
            tags: vec!["Switch 2".into(), "Course".into()],
        },
    ]
}
