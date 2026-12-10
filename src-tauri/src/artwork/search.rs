//! Finding covers online: the catalog, the Nintendo eShop, libretro's N64 boxes and SteamGridDB.

use super::*;
use crate::models::AdapterKind;

/// libretro's N64 box arts, named after No-Intro dumps (the catalog's N64 covers come from here).
const LIBRETRO_N64_BOXARTS: &str =
    "https://raw.githubusercontent.com/libretro-thumbnails/Nintendo_-_Nintendo_64/master/Named_Boxarts/";

/// libretro's file name for a No-Intro name: `&*/:\`<>?\|"` become `_`, then URL-encoded.
fn libretro_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c })
        .collect::<String>()
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Box URLs to try for an N64 ROM: its own No-Intro name, then the same game from the USA and
/// from Europe, for dumps named after another region.
pub(super) fn libretro_boxart_urls(rom_path: &str) -> Vec<String> {
    let Some(stem) = Path::new(rom_path).file_stem().map(|s| s.to_string_lossy().into_owned())
    else {
        return Vec::new();
    };
    let title = stem.split(" (").next().unwrap_or(&stem).trim().to_string();
    let mut names = vec![stem.clone()];
    for region in ["USA", "Europe"] {
        let name = format!("{title} ({region})");
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
        .iter()
        .map(|n| format!("{LIBRETRO_N64_BOXARTS}{}.png", libretro_file_name(n)))
        .collect()
}

pub async fn sgdb_search(api_key: &str, query: &str) -> Result<Vec<SteamGridGame>, String> {
    if api_key.trim().is_empty() {
        return Err("Clé API SteamGridDB manquante : l'ajouter dans les Paramètres.".into());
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

/// True when an eShop title names the game called `name`: the same words, or the words of the
/// one whole and in order within the other's (an edition, a subtitle), two words at least. A
/// game whose name the eShop does not know got the first box it answered with (HANDOVER-15).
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

/// The eShop sells Switch games only: for an N64 game, emulated or a port, it answers with a
/// Switch remake's box (Paper Mario, Ocarina of Time...), never the game's own.
fn eshop_sells(game: &GameEntry) -> bool {
    game.adapter != AdapterKind::Emulated && !game.platform.eq_ignore_ascii_case("N64")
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

/// Automatically searches for a game cover using Official Nintendo eShop (no API key required)
/// and/or SteamGridDB (optional API key), downloads it, and builds its HD multi-size `.ico`.
pub async fn auto_fetch_artwork_for_game(
    api_key: &str,
    provider: &str,
    game: &GameEntry,
) -> Result<(String, String), String> {
    let mut last_err = format!("No artwork found for {}", game.name);

    // 0. A catalog project comes with a checked cover (eShop for Switch, box art for N64)
    if provider == "auto" {
        let catalog_cover = game
            .repo
            .as_deref()
            .and_then(crate::catalog::find_builtin_by_repo)
            .and_then(|item| item.cover_url.clone());
        if let Some(url) = catalog_cover {
            match download_artwork(&game.id, &url).await {
                Ok(paths) => return Ok(paths),
                Err(e) => last_err = e,
            }
        }
    }

    // 0b. An emulated N64 game: its original box, by the ROM's No-Intro name. The eShop has no
    // N64 boxes (it would answer with Switch remakes), so only SteamGridDB comes after
    let rom = game
        .rom
        .as_ref()
        .filter(|_| game.adapter == AdapterKind::Emulated);
    if let Some(rom) = rom {
        if provider == "auto" || provider == "nintendo" {
            // Its own region's box first, then the same game's box from the catalog (found by
            // cartridge ID: "1080 TenEighty" in Europe is "1080° Snowboarding" in the catalog)
            let mut urls = libretro_boxart_urls(&rom.path);
            let cartridge = rom.game_code.get(1..3).unwrap_or("");
            if let Some(url) = crate::catalog::builtin_cover_by_n64_id(cartridge) {
                if !urls.contains(&url) {
                    urls.insert(1.min(urls.len()), url);
                }
            }
            for url in urls {
                match download_artwork(&game.id, &url).await {
                    Ok(paths) => return Ok(paths),
                    Err(e) => last_err = e,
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
    fn an_n64_rom_finds_its_libretro_box_by_its_no_intro_name() {
        let urls = libretro_boxart_urls(r"F:\ROMS N64\Super Mario 64 (Europe) (En,Fr,De).n64");
        assert_eq!(
            urls[0],
            format!("{LIBRETRO_N64_BOXARTS}Super%20Mario%2064%20%28Europe%29%20%28En%2CFr%2CDe%29.png")
        );
        assert_eq!(urls[1], format!("{LIBRETRO_N64_BOXARTS}Super%20Mario%2064%20%28USA%29.png"));
        assert_eq!(urls[2], format!("{LIBRETRO_N64_BOXARTS}Super%20Mario%2064%20%28Europe%29.png"));
        // A dump already named after the USA is not tried twice
        assert_eq!(libretro_boxart_urls(r"C:\Mario Kart 64 (USA).z64").len(), 2);
    }

    #[test]
    fn an_eshop_box_is_taken_for_the_same_game_only() {
        // HANDOVER-15: test entries ("Jeu sur disque externe", "Port maison") got unrelated boxes
        let wonder = "Super Mario Bros.\u{2122} Wonder \u{2013} Nintendo Switch 2 Edition + Meetup";
        let totk = "The Legend of Zelda: Tears of the Kingdom";
        for (title, name) in [
            (totk, totk),
            (totk, "Tears of the Kingdom"),
            (wonder, "Super Mario Bros. Wonder"),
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
        assert!(eshop_sells(&game("Switch", "recomp_manifest")));
        assert!(eshop_sells(&game("Switch 2", "manual")));
    }

    #[test]
    fn libretro_replaces_the_characters_windows_forbids() {
        assert_eq!(libretro_file_name("Tom & Jerry: Fists?"), "Tom%20_%20Jerry_%20Fists_");
        assert_eq!(libretro_file_name("Bug's Life, A (Europe)"), "Bug%27s%20Life%2C%20A%20%28Europe%29");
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
