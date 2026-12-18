//! Finding covers online: the catalog, the Nintendo eShop, libretro's N64 boxes and SteamGridDB.

use super::*;
use crate::models::AdapterKind;

pub async fn sgdb_search(api_key: &str, query: &str) -> Result<Vec<SteamGridGame>, String> {
    if api_key.trim().is_empty() {
        return Err("NO_API_KEY".into());
    }
    let client = crate::net::http_client(15)?;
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
    let http_resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {}", api_key.trim()))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("SGDB_FAILED|{}", e))?;
    let body = crate::net::read_body_limited(http_resp, 2 * 1024 * 1024).await?;
    let resp: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;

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
        return Err("NO_API_KEY".into());
    }
    let client = crate::net::http_client(15)?;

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
            if let Ok(body) = crate::net::read_body_limited(ok_resp, 2 * 1024 * 1024).await {
                if let Ok(json) = serde_json::from_slice::<Value>(&body) {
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

/// True when an eShop title names the game called `name`: the same words, or the words of the
/// one whole and in order within the other's (an edition, a subtitle), two words at least. A
/// game whose name the eShop does not know got the first box it answered with.
fn same_game_title(title: &str, name: &str) -> bool {
    let (title, name) = (normalize_title_for_match(title), normalize_title_for_match(name));
    if title.is_empty() || name.is_empty() {
        return false;
    }
    if title == name {
        return true;
    }
    let (short, long) = if title.len() < name.len() { (&title, &name) } else { (&name, &title) };
    short.contains(' ') && format!(" {long} ").contains(&format!(" {short} "))
}

/// The eShop sells Switch and Switch 2 games only: for an older console's game, emulated or a
/// port, it answers with a Switch remake's box (Paper Mario, Ocarina of Time...), never the
/// game's own.
fn eshop_sells(game: &GameEntry) -> bool {
    !["N64", "SNES", "NES", "GameCube", "Wii", "Wii U"]
        .iter()
        .any(|console| game.platform.eq_ignore_ascii_case(console))
}

/// Searches Nintendo of Europe's public eShop catalog for official 1:1 Switch & Switch 2 artwork.
/// Requires ZERO API key.
pub async fn nintendo_search_artwork(
    query: &str,
    preferred_platform: Option<&str>,
) -> Result<Vec<SteamGridAsset>, String> {
    let found = nintendo_search(query, preferred_platform).await?;
    Ok(found.into_iter().map(|(_, asset)| asset).collect())
}

/// The eShop's boxes for `query`, best first, each with the title of the game it shows.
async fn nintendo_search(
    query: &str,
    preferred_platform: Option<&str>,
) -> Result<Vec<(String, SteamGridAsset)>, String> {
    let cleaned = clean_sgdb_query(query);
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    let client = crate::net::http_client(15)?;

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

    let http_resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("ESHOP_FAILED|{}", e))?
        .error_for_status()
        .map_err(|e| format!("ESHOP_FAILED|{}", e))?;
    let body = crate::net::read_body_limited(http_resp, 2 * 1024 * 1024).await?;
    let resp: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;

    let target_norm = normalize_title_for_match(&cleaned);
    let want_sw2 = preferred_platform
        .map(|p| p.to_lowercase().contains("switch 2"))
        .unwrap_or(false);
    let want_sw1 = preferred_platform
        .map(|p| p.to_lowercase() == "switch")
        .unwrap_or(false);

    let mut scored: Vec<(i32, String, SteamGridAsset)> = Vec::new();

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
                if scored.iter().any(|(_, _, a)| a.url == full_url) {
                    continue;
                }
                scored.push((
                    base_score + kind_bonus - (idx as i32),
                    title.to_string(),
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
    Ok(scored.into_iter().map(|(_, title, a)| (title, a)).take(20).collect())
}

/// The catalog's cover for a game: its project's, found by repository or by name (matching the
/// console first, then uniquely across consoles). Retro emulated games get their own region's box
/// from libretro instead; Switch / Switch 2 games share official 1:1 eShop covers.
pub fn catalog_cover(game: &GameEntry) -> Option<String> {
    if game.adapter == AdapterKind::Emulated && !eshop_sells(game) {
        return None;
    }
    game.repo
        .as_deref()
        .and_then(crate::catalog::find_by_repo)
        .or_else(|| crate::catalog::find_by_name_and_platform(&game.name, &game.platform))
        .or_else(|| crate::catalog::find_by_name(&game.name))
        .and_then(|item| item.cover_url)
}

/// Automatically searches for a game cover using Official Nintendo eShop (no API key required)
/// and/or SteamGridDB (optional API key), downloads it, and builds its HD multi-size `.ico`.
pub async fn auto_fetch_artwork_for_game(
    api_key: &str,
    provider: &str,
    game: &GameEntry,
) -> Result<(String, String), String> {
    let mut last_err = format!("ARTWORK_NOT_FOUND|{}", game.name);

    // 0. A catalog project comes with a checked cover (eShop for Switch, box art for the others)
    if provider == "auto" {
        if let Some(url) = catalog_cover(game) {
            match download_artwork(&game.id, &url).await {
                Ok(paths) => return Ok(paths),
                Err(e) => last_err = e,
            }
        }
    }

    // 0b. A retro emulated game (N64, SNES, NES, GameCube, Wii U): its original box from libretro, by
    // the name No-Intro or Redump gives it. Switch / Switch 2 emulated games skip this and use the
    // Nintendo eShop below.
    let rom = game
        .rom
        .as_ref()
        .filter(|_| game.adapter == AdapterKind::Emulated && !eshop_sells(game));
    if let Some(rom) = rom {
        if provider == "auto" || provider == "nintendo" {
            // Its own name's box first, then the same title's in libretro's list, and the same
            // game's box from the catalog (found by cartridge ID: "1080 TenEighty" in Europe is
            // "1080° Snowboarding" in the catalog)
            let cartridge = rom.game_code.get(1..3).filter(|_| game.platform == "N64");
            let known = cartridge.and_then(crate::catalog::cover_by_n64_id);
            // Thousands of boxes to weigh, away from the tasks that answer the window
            let (name, platform) = (boxes::name_of(rom, &game.platform), game.platform.clone());
            let urls = tokio::task::spawn_blocking(move || boxes::box_urls(&name, &platform, known)).await.unwrap_or_default();
            for url in urls {
                match download_artwork(&game.id, &url).await {
                    Ok(paths) => return Ok(paths),
                    Err(e) => last_err = e,
                }
            }
            // None by its name: a hack shows the box of the game it changes. An NES ROM has no
            // title of its own: its file's name alone tells which
            if game.platform == "SNES" || game.platform == "NES" {
                let (path, platform) = (rom.path.clone(), game.platform.clone());
                let urls = tokio::task::spawn_blocking(move || {
                    let header = (platform == "SNES").then(|| crate::emulation::snes::read_header(std::path::Path::new(&path)).map(|h| h.title));
                    boxes::fallback_box_urls(&path, &platform, header.flatten().as_deref())
                })
                .await
                .unwrap_or_default();
                for url in urls {
                    match download_artwork(&game.id, &url).await {
                        Ok(paths) => return Ok(paths),
                        Err(e) => last_err = e,
                    }
                }
            }
            if provider == "nintendo" {
                return Err(last_err);
            }
        }
    }

    // 1. Keyless Nintendo eShop official 1:1 covers (used for "auto" or "nintendo"), for a game
    // the eShop sells
    if eshop_sells(game) && (provider == "auto" || provider == "nintendo") {
        let primary = clean_sgdb_query(&game.name);
        let mut queries = vec![primary.clone()];
        if let Some((_, sub)) = game.name.split_once(':') {
            let sub_clean = clean_sgdb_query(sub);
            if sub_clean.len() >= 4 && !queries.contains(&sub_clean) {
                queries.push(sub_clean);
            }
        }

        for q in queries {
            match nintendo_search(&q, Some(&game.platform)).await {
                Ok(found) => {
                    // A box of this very game only, whatever else the eShop answers with
                    let fitting = found
                        .iter()
                        .filter(|(title, _)| same_game_title(title, &primary))
                        .take(3);
                    for (_, asset) in fitting {
                        match download_artwork(&game.id, &asset.url).await {
                            Ok(paths) => return Ok(paths),
                            Err(e) => last_err = e,
                        }
                    }
                }
                Err(e) => last_err = e,
            }
        }
    }
    if provider == "nintendo" {
        return Err(last_err);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_eshop_box_is_taken_for_the_same_game_only() {
        // Test entries ("Jeu sur disque externe", "Port maison") got unrelated boxes
        let wonder = "Super Mario Bros.\u{2122} Wonder \u{2013} Nintendo Switch 2 Edition + Meetup";
        let totk = "The Legend of Zelda: Tears of the Kingdom";
        for (title, name) in [
            (totk, totk),
            (totk, "Tears of the Kingdom"),
            (wonder, "Super Mario Bros. Wonder"),
            (wonder, "Super Mario Bros. Wonder - Nintendo Switch 2 Edition"),
            ("Super Mario Bros. Wonder", "Super Mario Bros Wonder"),
            ("Donkey Kong Bananza", "Donkey Kong Bananza PC"),
            ("Pokémon Legends: Z-A", "Pokémon Legends Z-A"),
            ("Celeste", "Celeste"),
        ] {
            assert!(same_game_title(title, name), "{title} / {name}");
        }
        for (title, name) in [
            ("Donkey Kong Bananza", "Jeu sur disque externe"),
            ("Mario Kart World", "Port maison"),
            ("Super Mario Odyssey", "Mario"),
            ("Splatoon 3", "Splatoon"),
            ("Mario Kart 8 Deluxe", "Mario Kart World"),
            ("Hyrule Warriors: Age of Calamity", "Hyrule Warriors: Age of Imprisonment"),
        ] {
            assert!(!same_game_title(title, name), "{title} / {name}");
        }
    }

    #[test]
    fn the_eshop_is_asked_for_switch_games_only() {
        // It has no N64 box: for an N64 port it answered with a Switch remake's
        let game = |platform: &str, adapter: &str| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "game-1", "name": "Paper Mario", "platform": platform, "adapter": adapter,
                "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [],
                "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
                "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        assert!(!eshop_sells(&game("N64", "recomp_manifest")));
        assert!(!eshop_sells(&game("N64", "manual")));
        assert!(!eshop_sells(&game("N64", "emulated")));
        assert!(!eshop_sells(&game("SNES", "recomp_manifest")));
        assert!(!eshop_sells(&game("SNES", "emulated")));
        assert!(!eshop_sells(&game("GameCube", "recomp_manifest")));
        assert!(!eshop_sells(&game("GameCube", "emulated")));
        assert!(!eshop_sells(&game("Wii U", "manual")));
        assert!(!eshop_sells(&game("Wii U", "emulated")));
        assert!(eshop_sells(&game("Switch", "recomp_manifest")));
        assert!(eshop_sells(&game("Switch", "emulated")));
        assert!(eshop_sells(&game("Switch 2", "manual")));
        assert!(eshop_sells(&game("Switch 2", "emulated")));
    }

    #[test]
    fn emulated_switch_games_can_use_platform_matched_catalog_covers() {
        let make = |name: &str, platform: &str| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "sw-test", "name": name, "platform": platform, "adapter": "emulated",
                "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [],
                "launch_env": {}, "accent_color": "#E60012", "playtime_seconds": 0,
                "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        assert!(catalog_cover(&make("Super Mario Bros. Wonder", "Switch")).is_some());
        assert!(catalog_cover(&make("Donkey Kong Bananza", "Switch 2")).is_some());
        assert!(catalog_cover(&make("Mario Kart World", "Switch 2")).is_some());
        let oot_sw2 = catalog_cover(&make("The Legend of Zelda: Ocarina of Time", "Switch 2"));
        assert!(oot_sw2.as_deref().is_some_and(|u| u.contains("nintendo_switch_2")), "{oot_sw2:?}");
        // Retro emulated games still skip catalog covers and take their region's box from libretro
        assert!(catalog_cover(&make("The Legend of Zelda: Ocarina of Time", "N64")).is_none());
    }

    #[test]
    fn covers_are_recognised_in_both_kept_formats() {
        assert!(is_cover_file_of("n64-a03cf036bcc1c5d2-1765371234567.jpg", "n64-a03cf036bcc1c5d2"));
        assert!(is_cover_file_of("game-1-1765371234567.png", "game-1"));
        assert!(is_cover_file_of("game-1.png", "game-1"));
        assert!(!is_cover_file_of("game-1-recomp-1765371234567.png", "game-1"));
        assert!(!is_cover_file_of("game-1-1765371234567.gif", "game-1"));
    }
}
