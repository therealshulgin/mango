use crate::config::{artwork_dir, icons_dir};
use crate::models::{GameEntry, SteamGridAsset, SteamGridGame};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};
use serde_json::Value;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Applies a clean Nintendo Switch–style rounded-square alpha mask to a square RGBA image.
fn apply_rounded_corners(img: &mut RgbaImage, radius_ratio: f32) {
    let (w, h) = img.dimensions();
    let r = (w.min(h) as f32) * radius_ratio;
    let wf = w as f32;
    let hf = h as f32;

    for y in 0..h {
        for x in 0..w {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let dx = if px < r {
                r - px
            } else if px > wf - r {
                px - (wf - r)
            } else {
                0.0
            };
            let dy = if py < r {
                r - py
            } else if py > hf - r {
                py - (hf - r)
            } else {
                0.0
            };

            if dx > 0.0 && dy > 0.0 {
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > r + 0.5 {
                    img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                } else if dist > r - 0.5 {
                    let alpha_scale = (r + 0.5 - dist).clamp(0.0, 1.0);
                    let mut p = *img.get_pixel(x, y);
                    p[3] = ((p[3] as f32) * alpha_scale) as u8;
                    img.put_pixel(x, y, p);
                }
            }
        }
    }
}

/// Extracts the highest-resolution embedded PNG frame from a Windows `.ico` file.
/// Handles non-standard headers (such as `planes == 0`) that `image::codecs::ico` rejects.
fn extract_largest_ico_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let ico_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 || bytes.len() < 6 + count * 16 {
        return None;
    }

    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if bytes[base] == 0 { 256u32 } else { bytes[base] as u32 };
        let h = if bytes[base + 1] == 0 { 256u32 } else { bytes[base + 1] as u32 };
        let size = u32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]) as usize;
        if size >= 8 && offset.saturating_add(size) <= bytes.len() {
            let slice = &bytes[offset..offset + size];
            if slice.starts_with(b"\x89PNG\r\n\x1a\n") {
                let area = w * h;
                if best.map(|b| area > b.0).unwrap_or(true) {
                    best = Some((area, offset, size));
                }
            }
        }
    }

    best.map(|(_, offset, size)| bytes[offset..offset + size].to_vec())
}

fn open_image_robust(path: &Path) -> Result<DynamicImage, String> {
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("ico"))
        .unwrap_or(false)
    {
        if let Ok(raw) = fs::read(path) {
            if let Some(png_bytes) = extract_largest_ico_png(&raw) {
                if let Ok(img) = image::load_from_memory(&png_bytes) {
                    return Ok(img);
                }
            }
        }
    }
    image::open(path).map_err(|e| format!("Invalid image: {}", e))
}

pub fn can_decode_local_image(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    open_image_robust(path).is_ok()
}

/// Center-crops any image to a square and produces a high-DPI multi-resolution Windows `.ico`
/// (256, 128, 64, 48, 32, 16 px PNG-in-ICO frames).
pub fn generate_hd_ico(src_image_path: &Path, game_id: &str, rounded: bool) -> Result<PathBuf, String> {
    let img = open_image_robust(src_image_path)?;
    let (w, h) = img.dimensions();
    let side = w.min(h);
    let x0 = (w - side) / 2;
    let y0 = (h - side) / 2;
    let cropped = img.crop_imm(x0, y0, side, side);

    let sizes: [u32; 6] = [256, 128, 64, 48, 32, 16];
    let mut png_frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for sz in sizes {
        let resized = cropped.resize_exact(sz, sz, FilterType::Lanczos3);
        let mut rgba = resized.to_rgba8();
        if rounded {
            apply_rounded_corners(&mut rgba, 0.16);
        }
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut buf, ImageFormat::Png)
            .map_err(|e| format!("Encodage PNG échoué: {}", e))?;
        png_frames.push((sz, buf.into_inner()));
    }

    // Build standard ICO binary header + directory + PNG payloads
    let count = png_frames.len() as u16;
    let mut ico_bytes = Vec::new();
    // ICONDIR: reserved(2)=0, type(2)=1, count(2)
    ico_bytes.extend_from_slice(&0u16.to_le_bytes());
    ico_bytes.extend_from_slice(&1u16.to_le_bytes());
    ico_bytes.extend_from_slice(&count.to_le_bytes());

    let mut offset: u32 = 6 + (16 * png_frames.len() as u32);
    for (sz, data) in &png_frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico_bytes.push(dim); // width
        ico_bytes.push(dim); // height
        ico_bytes.push(0);   // color palette
        ico_bytes.push(0);   // reserved
        ico_bytes.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico_bytes.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico_bytes.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in &png_frames {
        ico_bytes.extend_from_slice(data);
    }

    let out_path = icons_dir().join(format!("{}.ico", game_id));
    fs::write(&out_path, ico_bytes).map_err(|e| format!("Écriture .ico échouée: {}", e))?;
    Ok(out_path)
}

fn save_cover_png(game_id: &str, img: &DynamicImage) -> Result<PathBuf, String> {
    let dir = artwork_dir();
    let prefix = format!("{}-", game_id);
    let legacy = format!("{}.png", game_id);
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().to_string();
            if fname == legacy || (fname.starts_with(&prefix) && fname.ends_with(".png")) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let cover_path = dir.join(format!("{}-{}.png", game_id, stamp));
    img.save_with_format(&cover_path, ImageFormat::Png)
        .map_err(|e| format!("Failed to save cover: {}", e))?;
    Ok(cover_path)
}

/// Imports a local image file as the game's cover (saved as PNG in Mango cache) and creates its HD .ico.
pub fn import_local_artwork(game_id: &str, source_path: &Path) -> Result<(String, String), String> {
    let img = open_image_robust(source_path)?;
    let cover_path = save_cover_png(game_id, &img)?;
    let ico_path = generate_hd_ico(&cover_path, game_id, true)?;
    Ok((
        cover_path.to_string_lossy().to_string(),
        ico_path.to_string_lossy().to_string(),
    ))
}

/// Downloads an image from URL into Mango artwork cache and generates its HD .ico.
pub async fn download_artwork(game_id: &str, url: &str) -> Result<(String, String), String> {
    let client = reqwest::Client::builder()
        .user_agent("Mango-Recomp-Launcher/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e))?
        .error_for_status()
        .map_err(|e| format!("HTTP error: {}", e))?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;

    let img = image::load_from_memory(&bytes).map_err(|e| format!("Image decode failed: {}", e))?;
    let cover_path = save_cover_png(game_id, &img)?;
    let ico_path = generate_hd_ico(&cover_path, game_id, true)?;
    Ok((
        cover_path.to_string_lossy().to_string(),
        ico_path.to_string_lossy().to_string(),
    ))
}

/// Creates a Windows Desktop `.lnk` shortcut with HD `.ico`, TargetPath, Arguments, and WorkingDirectory.
pub fn create_desktop_shortcut(game: &GameEntry, rounded_icon: bool) -> Result<String, String> {
    let desktop = dirs::desktop_dir().ok_or("Impossible de trouver le dossier Bureau")?;
    let safe_name: String = game
        .name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            _ => c,
        })
        .collect();
    let safe_name = safe_name.split_whitespace().collect::<Vec<_>>().join(" ");
    let lnk_path = desktop.join(format!("{}.lnk", safe_name));

    // Ensure an HD .ico exists (generate from cover_path if available, else existing icon_path)
    let icon_location: Option<String> = if let Some(cover) = &game.cover_path {
        let cp = Path::new(cover);
        if cp.is_file() {
            generate_hd_ico(cp, &game.id, rounded_icon)
                .ok()
                .map(|p| p.to_string_lossy().to_string())
        } else {
            game.icon_path.clone()
        }
    } else {
        game.icon_path.clone()
    };

    let exe = Path::new(&game.exe_path);
    let working_dir = exe
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| game.data_dir.clone());

    let args_str = game
        .launch_args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{}\"", a)
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    let esc = |s: &str| s.replace('\'', "''");
    let mut ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; ",
        esc(&lnk_path.to_string_lossy()),
        esc(&game.exe_path),
        esc(&working_dir)
    );
    if !args_str.is_empty() {
        ps.push_str(&format!("$s.Arguments = '{}'; ", esc(&args_str)));
    }
    if let Some(ico) = icon_location {
        if Path::new(&ico).is_file() {
            ps.push_str(&format!("$s.IconLocation = '{},0'; ", esc(&ico)));
        }
    }
    ps.push_str("$s.Save()");

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &ps])
        .output()
        .map_err(|e| format!("Impossible d'exécuter PowerShell: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Création du raccourci échouée: {}", stderr.trim()));
    }
    Ok(lnk_path.to_string_lossy().to_string())
}

pub async fn sgdb_search(api_key: &str, query: &str) -> Result<Vec<SteamGridGame>, String> {
    if api_key.trim().is_empty() {
        return Err("Configure d'abord ta clé API SteamGridDB dans les Paramètres (gratuite sur steamgriddb.com/profile/preferences/api).".into());
    }
    let client = reqwest::Client::builder()
        .user_agent("Mango-Recomp-Launcher/0.1")
        .build()
        .map_err(|e| e.to_string())?;
    let encoded: String = query
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{:02X}", b),
        })
        .collect();
    let url = format!(
        "https://www.steamgriddb.com/api/v2/search/autocomplete/{}",
        encoded
    );
    let resp: Value = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("Erreur API SteamGridDB: {}", e))?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let mut games = Vec::new();
    if let Some(arr) = resp.get("data").and_then(|v| v.as_array()) {
        for item in arr {
            if let (Some(id), Some(name)) = (
                item.get("id").and_then(|v| v.as_u64()),
                item.get("name").and_then(|v| v.as_str()),
            ) {
                games.push(SteamGridGame {
                    id,
                    name: name.to_string(),
                    release_date: item.get("release_date").and_then(|v| v.as_i64()),
                });
            }
        }
    }
    Ok(games)
}

pub async fn sgdb_get_assets(api_key: &str, sgdb_game_id: u64) -> Result<Vec<SteamGridAsset>, String> {
    if api_key.trim().is_empty() {
        return Err("Clé API SteamGridDB manquante.".into());
    }
    let client = reqwest::Client::builder()
        .user_agent("Mango-Recomp-Launcher/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let mut results = Vec::new();

    // Fetch square grids (512x512 / 1024x1024 — ideal for Switch 2 square tiles!) + official icons
    let endpoints = [
        (
            "grid_square",
            format!(
                "https://www.steamgriddb.com/api/v2/grids/game/{}?dimensions=512x512,1024x1024&types=static&nsfw=false&humor=false&limit=18",
                sgdb_game_id
            ),
        ),
        (
            "icon",
            format!(
                "https://www.steamgriddb.com/api/v2/icons/game/{}?types=static&nsfw=false&humor=false&limit=18",
                sgdb_game_id
            ),
        ),
        (
            "grid",
            format!(
                "https://www.steamgriddb.com/api/v2/grids/game/{}?types=static&nsfw=false&humor=false&limit=12",
                sgdb_game_id
            ),
        ),
    ];

    for (kind, url) in endpoints {
        let resp = client
            .get(&url)
            .header("Authorization", format!("Bearer {}", api_key.trim()))
            .send()
            .await;
        if let Ok(ok_resp) = resp {
            if let Ok(json) = ok_resp.json::<Value>().await {
                if let Some(arr) = json.get("data").and_then(|v| v.as_array()) {
                    for item in arr {
                        let Some(id) = item.get("id").and_then(|v| v.as_u64()) else {
                            continue;
                        };
                        let Some(u) = item.get("url").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        if u.to_lowercase().ends_with(".gif") {
                            continue;
                        }
                        let thumb = item
                            .get("thumb")
                            .and_then(|v| v.as_str())
                            .unwrap_or(u);
                        let width = item.get("width").and_then(|v| v.as_u64()).unwrap_or(512) as u32;
                        let height = item.get("height").and_then(|v| v.as_u64()).unwrap_or(512) as u32;
                        let style = item
                            .get("style")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        if !results.iter().any(|r: &SteamGridAsset| r.url == u) {
                            results.push(SteamGridAsset {
                                id,
                                url: u.to_string(),
                                thumb: thumb.to_string(),
                                width,
                                height,
                                style,
                                kind: kind.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(results)
}

fn normalize_title_for_match(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_sgdb_query(name: &str) -> String {
    let mut cleaned = String::new();
    let mut depth = 0usize;
    for ch in name.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => cleaned.push(if ch == ':' { ' ' } else { ch }),
            _ => {}
        }
    }
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn pick_best_sgdb_game<'a>(query: &str, candidates: &'a [SteamGridGame]) -> Option<&'a SteamGridGame> {
    let target = normalize_title_for_match(query);
    if let Some(exact) = candidates
        .iter()
        .find(|g| normalize_title_for_match(&g.name) == target)
    {
        return Some(exact);
    }
    if let Some(starts) = candidates
        .iter()
        .find(|g| normalize_title_for_match(&g.name).starts_with(&target))
    {
        return Some(starts);
    }
    candidates.first()
}

/// Searches Nintendo of Europe's public eShop catalog for official 1:1 Switch & Switch 2 artwork.
/// Requires ZERO API key.
pub async fn nintendo_search_artwork(
    query: &str,
    preferred_platform: Option<&str>,
) -> Result<Vec<SteamGridAsset>, String> {
    let cleaned = clean_sgdb_query(query);
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    let client = reqwest::Client::builder()
        .user_agent("Mango-Recomp-Launcher/0.2")
        .build()
        .map_err(|e| e.to_string())?;

    let encoded: String = cleaned
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect();

    let url = format!(
        "https://search.nintendo-europe.com/en/select?q={}&wt=json&rows=14&fq=type:GAME",
        encoded
    );

    let resp: Value = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Nintendo eShop search failed: {}", e))?
        .error_for_status()
        .map_err(|e| format!("Nintendo eShop HTTP error: {}", e))?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let target_norm = normalize_title_for_match(&cleaned);
    let want_sw2 = preferred_platform
        .map(|p| p.to_lowercase().contains("switch 2"))
        .unwrap_or(false);
    let want_sw1 = preferred_platform
        .map(|p| p.to_lowercase() == "switch")
        .unwrap_or(false);

    let mut scored: Vec<(i32, SteamGridAsset)> = Vec::new();

    if let Some(docs) = resp
        .get("response")
        .and_then(|r| r.get("docs"))
        .and_then(|d| d.as_array())
    {
        for (idx, doc) in docs.iter().enumerate() {
            let title = doc.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let title_norm = normalize_title_for_match(title);

            let systems: Vec<String> = doc
                .get("system_type")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_lowercase()))
                        .collect()
                })
                .unwrap_or_default();

            let is_sw2 = systems.iter().any(|s| s.contains("switch2"));
            let is_sw1 = systems
                .iter()
                .any(|s| s.contains("nintendoswitch") && !s.contains("switch2"));

            let mut base_score = 0i32;
            if title_norm == target_norm {
                base_score += 120;
            } else if title_norm.starts_with(&target_norm) || target_norm.starts_with(&title_norm)
            {
                base_score += 70;
            } else if title_norm.contains(&target_norm) {
                base_score += 45;
            }

            if want_sw2 && is_sw2 {
                base_score += 90;
            } else if want_sw1 && is_sw1 {
                base_score += 75;
            } else if is_sw2 {
                base_score += 45;
            } else if is_sw1 {
                base_score += 35;
            }

            let platform_label = if is_sw2 {
                "Nintendo Switch 2"
            } else if is_sw1 {
                "Nintendo Switch"
            } else {
                "Nintendo"
            };

            let candidates = [
                ("nintendo_sq", doc.get("image_url_sq_s").and_then(|v| v.as_str()), 30),
                ("nintendo_box", doc.get("image_url").and_then(|v| v.as_str()), 10),
            ];

            for (kind, maybe_url, kind_bonus) in candidates {
                let Some(raw_u) = maybe_url else {
                    continue;
                };
                if raw_u.trim().is_empty() {
                    continue;
                }
                let full_url = if raw_u.starts_with("//") {
                    format!("https:{}", raw_u)
                } else {
                    raw_u.to_string()
                };
                if scored.iter().any(|(_, a)| a.url == full_url) {
                    continue;
                }
                scored.push((
                    base_score + kind_bonus - (idx as i32),
                    SteamGridAsset {
                        id: 900_000 + scored.len() as u64,
                        url: full_url.clone(),
                        thumb: full_url,
                        width: 500,
                        height: 500,
                        style: Some(format!("{} · {}", title, platform_label)),
                        kind: kind.to_string(),
                    },
                ));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(scored.into_iter().map(|(_, a)| a).take(20).collect())
}

/// Automatically searches for a game cover using Official Nintendo eShop (no API key required)
/// and/or SteamGridDB (optional API key), downloads it, and builds its HD multi-size `.ico`.
pub async fn auto_fetch_artwork_for_game(
    api_key: &str,
    provider: &str,
    game: &GameEntry,
) -> Result<(String, String), String> {
    let mut last_err = format!("No artwork found for {}", game.name);

    // 1. Keyless Nintendo eShop official 1:1 covers (used for "auto" or "nintendo")
    if provider == "auto" || provider == "nintendo" {
        let primary = clean_sgdb_query(&game.name);
        let mut queries = vec![primary.clone()];
        if let Some((_, sub)) = game.name.split_once(':') {
            let sub_clean = clean_sgdb_query(sub);
            if sub_clean.len() >= 4 && !queries.contains(&sub_clean) {
                queries.push(sub_clean);
            }
        }

        for q in queries {
            match nintendo_search_artwork(&q, Some(&game.platform)).await {
                Ok(assets) if !assets.is_empty() => {
                    for asset in assets.iter().take(3) {
                        match download_artwork(&game.id, &asset.url).await {
                            Ok(paths) => return Ok(paths),
                            Err(e) => last_err = e,
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => last_err = e,
            }
        }

        if provider == "nintendo" {
            return Err(last_err);
        }
    }

    // 2. SteamGridDB (explicit "steamgriddb" or fallback from "auto" if API key is configured)
    if api_key.trim().is_empty() {
        return Err(last_err);
    }

    let primary = clean_sgdb_query(&game.name);
    let mut queries = vec![primary.clone()];
    if let Some((_, sub)) = game.name.split_once(':') {
        let sub_clean = clean_sgdb_query(sub);
        if sub_clean.len() >= 4 && !queries.contains(&sub_clean) {
            queries.push(sub_clean);
        }
    }

    for q in queries {
        let games = match sgdb_search(api_key, &q).await {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => continue,
            Err(e) => {
                last_err = e;
                continue;
            }
        };

        let Some(best) = pick_best_sgdb_game(&q, &games) else {
            continue;
        };
        let assets = match sgdb_get_assets(api_key, best.id).await {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => continue,
            Err(e) => {
                last_err = e;
                continue;
            }
        };

        // Prefer square grids (512/1024), then icons, then regular grids; try up to 4 candidates
        let mut ordered: Vec<&SteamGridAsset> = assets
            .iter()
            .filter(|a| a.kind == "grid_square")
            .chain(assets.iter().filter(|a| a.kind == "icon"))
            .chain(assets.iter().filter(|a| a.kind == "grid"))
            .collect();
        ordered.truncate(4);

        for asset in ordered {
            match download_artwork(&game.id, &asset.url).await {
                Ok(paths) => return Ok(paths),
                Err(e) => last_err = e,
            }
        }
    }

    Err(last_err)
}

/// Reads an image file (including `.ico` with non-standard headers) and returns a browser-ready data URL.
pub fn read_image_as_data_url(path: &Path) -> Result<String, String> {
    use base64::Engine;
    if !path.is_file() {
        return Err("File not found".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == "png" || ext == "jpg" || ext == "jpeg" || ext == "webp" {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let mime = match ext.as_str() {
            "png" => "image/png",
            "webp" => "image/webp",
            _ => "image/jpeg",
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        return Ok(format!("data:{};base64,{}", mime, b64));
    }
    if ext == "ico" {
        let raw = fs::read(path).map_err(|e| e.to_string())?;
        if let Some(png_bytes) = extract_largest_ico_png(&raw) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
            return Ok(format!("data:image/png;base64,{}", b64));
        }
        if let Ok(img) = image::load_from_memory(&raw) {
            let mut buf = Cursor::new(Vec::new());
            if img.write_to(&mut buf, ImageFormat::Png).is_ok() {
                let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
                return Ok(format!("data:image/png;base64,{}", b64));
            }
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
        return Ok(format!("data:image/x-icon;base64,{}", b64));
    }
    let img = open_image_robust(path)?;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(format!("data:image/png;base64,{}", b64))
}
