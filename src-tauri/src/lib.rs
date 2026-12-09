mod artwork;
mod backups;
mod catalog;
mod config;
mod diagnostics;
mod dumps;
mod graphics;
mod ini_editor;
mod launcher;
mod models;
mod mods;
pub mod net {
    use futures_util::StreamExt;
    use std::net::IpAddr;
    use std::time::Duration;

    pub fn is_disallowed_ip(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => {
                let o = v4.octets();
                v4.is_unspecified()
                    || o[0] == 0
                    || v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_broadcast()
                    || v4.is_multicast()
                    || v4.is_documentation()
                    // CGNAT 100.64.0.0/10
                    || (o[0] == 100 && (o[1] & 0xC0) == 64)
                    // Benchmarking 198.18.0.0/15 & reserved 240.0.0.0/4
                    || (o[0] == 198 && (o[1] & 0xFE) == 18)
                    || o[0] >= 240
            }
            IpAddr::V6(v6) => {
                if let Some(mapped) = v6.to_ipv4_mapped() {
                    return is_disallowed_ip(IpAddr::V4(mapped));
                }
                let seg0 = v6.segments()[0];
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    // Unique local fc00::/7 & link-local fe80::/10
                    || (seg0 & 0xfe00) == 0xfc00
                    || (seg0 & 0xffc0) == 0xfe80
            }
        }
    }

    /// Synchronous URL syntax, HTTPS scheme, and literal host/IP check (also used on redirects).
    pub fn check_https_url(raw: &str) -> Result<reqwest::Url, String> {
        let parsed =
            reqwest::Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {}", e))?;
        if parsed.scheme() != "https" {
            return Err("Only https:// URLs are allowed.".into());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("Credentials in URLs are not allowed.".into());
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| "URL is missing a host.".to_string())?;
        let host_lc = host.trim_matches(['[', ']']).to_ascii_lowercase();
        if host_lc.is_empty()
            || host_lc == "localhost"
            || host_lc.ends_with(".localhost")
            || host_lc.ends_with(".local")
            || host_lc.ends_with(".internal")
        {
            return Err("Local or internal hostnames are not allowed.".into());
        }
        if let Ok(ip) = host_lc.parse::<IpAddr>() {
            if is_disallowed_ip(ip) {
                return Err("Private or loopback IP addresses are not allowed.".into());
            }
        } else if !host_lc.contains('.') {
            return Err("Single-label internal hostnames are not allowed.".into());
        }
        Ok(parsed)
    }

    /// Validates `https://` syntax and verifies via DNS lookup that no resolved IP is private/local.
    pub async fn validate_public_https_url(raw: &str) -> Result<reqwest::Url, String> {
        let parsed = check_https_url(raw)?;
        let host = parsed
            .host_str()
            .ok_or_else(|| "URL is missing a host.".to_string())?
            .trim_matches(['[', ']'])
            .to_string();
        if let Ok(ip) = host.parse::<IpAddr>() {
            if is_disallowed_ip(ip) {
                return Err("Private or loopback IP addresses are not allowed.".into());
            }
            return Ok(parsed);
        }
        let port = parsed.port_or_known_default().unwrap_or(443);
        let addrs = tokio::time::timeout(
            Duration::from_secs(6),
            tokio::net::lookup_host((host.as_str(), port)),
        )
        .await
        .map_err(|_| format!("DNS lookup timed out for {}", host))?
        .map_err(|e| format!("DNS lookup failed for {}: {}", host, e))?;

        let mut count = 0usize;
        for sock in addrs {
            count += 1;
            if is_disallowed_ip(sock.ip()) {
                return Err(format!(
                    "Host {} resolves to a non-public IP address.",
                    host
                ));
            }
        }
        if count == 0 {
            return Err(format!("Host {} did not resolve to any address.", host));
        }
        Ok(parsed)
    }

    fn client_builder(timeout_secs: u64) -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .user_agent(concat!(
                "Mango-Recomp-Launcher/",
                env!("CARGO_PKG_VERSION")
            ))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(timeout_secs.max(5)))
    }

    /// Builds an HTTP client with connect/request timeouts and redirect target validation.
    pub fn http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
        let policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 6 {
                return attempt.error("Too many HTTP redirects");
            }
            match check_https_url(attempt.url().as_str()) {
                Ok(_) => attempt.follow(),
                Err(e) => attempt.error(e),
            }
        });
        client_builder(timeout_secs)
            .redirect(policy)
            .build()
            .map_err(|e| e.to_string())
    }

    /// Same client, but redirects are returned as-is so their target can be read.
    pub fn http_client_no_redirect(timeout_secs: u64) -> Result<reqwest::Client, String> {
        client_builder(timeout_secs)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())
    }

    /// Reads an HTTP response body while enforcing an upper byte limit across streamed chunks.
    pub async fn read_body_limited(
        resp: reqwest::Response,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        if let Some(len) = resp.content_length() {
            if len > max_bytes as u64 {
                return Err(format!(
                    "Remote response too large ({} bytes, limit {} bytes)",
                    len, max_bytes
                ));
            }
        }
        let mut buf = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| e.to_string())?;
            if buf.len().saturating_add(bytes.len()) > max_bytes {
                return Err(format!(
                    "Remote response exceeded maximum size of {} bytes",
                    max_bytes
                ));
            }
            buf.extend_from_slice(&bytes);
        }
        Ok(buf)
    }
}
mod runtimes;
mod scanner;
mod updater;

use crate::launcher::AppState;
use crate::models::{
    AdapterKind, AddManualGameRequest, ApplyGraphicsResult, AutoFetchResult, CatalogItem,
    CatalogItemStatus, CatalogResponse, DiscoveredFolder, DllInfo, DumpCandidate, GameEntry, GameGraphicsPreview, GameLogsResponse,
    GlobalGraphicsConfig, MangoConfig, ModListResponse, RuntimeDeployResult, RuntimeOverview,
    SaveBackupInfo, SteamGridAsset, SteamGridGame, SystemDiagnostics, UpdateInfo,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tauri::{AppHandle, Manager, State};

const NETWORK_CONCURRENCY: usize = 4;

static BUSY_GAMES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

fn busy_set() -> &'static Mutex<HashSet<String>> {
    BUSY_GAMES.get_or_init(|| Mutex::new(HashSet::new()))
}

fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct GameOpGuard {
    key: String,
}

impl Drop for GameOpGuard {
    fn drop(&mut self) {
        lock_recover(busy_set()).remove(&self.key);
    }
}

fn acquire_game_op(key: &str) -> Result<GameOpGuard, String> {
    let mut set = lock_recover(busy_set());
    if !set.insert(key.to_string()) {
        return Err("GAME_BUSY".into());
    }
    Ok(GameOpGuard {
        key: key.to_string(),
    })
}

fn is_game_busy(game_id: &str) -> bool {
    lock_recover(busy_set()).contains(game_id)
}

fn ensure_not_running_and_lock_op(state: &AppState, game_id: &str) -> Result<GameOpGuard, String> {
    if lock_recover(&state.running).contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    let guard = acquire_game_op(game_id)?;
    // Re-check after reserving the op slot to close any race with `launch_game`
    if lock_recover(&state.running).contains_key(game_id) {
        return Err("GAME_RUNNING".into());
    }
    Ok(guard)
}

/// Resolves `path` via OS `canonicalize` on its deepest existing ancestor, rejecting `..` in
/// any non-existent trailing segments so confinement checks remain symlink- and traversal-safe.
fn resolve_canonical_or_missing(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    if path.exists() {
        return std::fs::canonicalize(path).ok();
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    let mut cur = path;
    let mut missing: Vec<OsString> = Vec::new();
    while !cur.exists() {
        let name = cur.file_name()?;
        missing.push(name.to_os_string());
        cur = cur.parent()?;
    }
    let mut resolved = std::fs::canonicalize(cur).ok()?;
    for seg in missing.into_iter().rev() {
        resolved.push(seg);
    }
    Some(resolved)
}

fn path_starts_with_ci(candidate: &Path, root: &Path) -> bool {
    let mut cand_it = candidate.components();
    for root_comp in root.components() {
        let Some(cand_comp) = cand_it.next() else {
            return false;
        };
        if !cand_comp
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&root_comp.as_os_str().to_string_lossy())
        {
            return false;
        }
    }
    true
}

fn path_equals_ci(a: &Path, b: &Path) -> bool {
    path_starts_with_ci(a, b) && path_starts_with_ci(b, a)
}

/// Registers Mango's artwork/icon cache directories and each game's active cover/icon file
/// in Tauri's runtime `asset://` scope (handles both `%APPDATA%` and portable `data/` mode).
fn sync_asset_scope(app: &AppHandle, games: &[GameEntry]) {
    let scope = app.asset_protocol_scope();
    let _ = scope.allow_directory(config::artwork_dir(), true);
    let _ = scope.allow_directory(config::icons_dir(), true);
    for g in games {
        for maybe in [&g.cover_path, &g.icon_path] {
            if let Some(p) = maybe {
                let path = Path::new(p);
                if path.is_file() {
                    let _ = scope.allow_file(path);
                }
            }
        }
    }
}

fn ensure_registered_ini_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let target = resolve_canonical_or_missing(Path::new(raw_path)).ok_or("PATH_NOT_ALLOWED")?;
    let lib = lock_recover(&state.library);
    let allowed = lib.iter().any(|g| {
        g.ini_path
            .as_deref()
            .and_then(|ini| resolve_canonical_or_missing(Path::new(ini)))
            .map(|reg| path_equals_ci(&target, &reg))
            .unwrap_or(false)
    });
    if allowed {
        Ok(target)
    } else {
        Err("PATH_NOT_ALLOWED".into())
    }
}

fn ensure_allowed_folder_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let raw = Path::new(raw_path);
    if raw.exists() && !raw.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    let target = resolve_canonical_or_missing(raw).ok_or("PATH_NOT_ALLOWED")?;

    let mut roots: Vec<PathBuf> = vec![config::app_data_dir()];
    if let Some(local) = dirs::data_local_dir() {
        roots.push(local.join("RecompLauncher"));
    }
    {
        let cfg = lock_recover(&state.config);
        if !cfg.default_install_dir.trim().is_empty() {
            roots.push(PathBuf::from(&cfg.default_install_dir));
        }
        for d in &cfg.scan_dirs {
            if !d.trim().is_empty() {
                roots.push(PathBuf::from(d));
            }
        }
    }
    {
        let lib = lock_recover(&state.library);
        for g in lib.iter() {
            roots.push(PathBuf::from(&g.install_dir));
            roots.push(PathBuf::from(&g.data_dir));
            for opt in [&g.saves_dir, &g.mods_dir, &g.logs_dir] {
                if let Some(p) = opt {
                    if !p.trim().is_empty() {
                        roots.push(PathBuf::from(p));
                    }
                }
            }
        }
    }

    let allowed = roots
        .iter()
        .filter_map(|r| resolve_canonical_or_missing(r))
        .any(|canon_root| path_starts_with_ci(&target, &canon_root));

    if allowed {
        Ok(target)
    } else {
        Err("PATH_NOT_ALLOWED".into())
    }
}

fn ensure_allowed_image_path(state: &AppState, raw_path: &str) -> Result<PathBuf, String> {
    let raw = Path::new(raw_path);
    if !raw.is_file() {
        return Err("File not found".into());
    }
    let target = std::fs::canonicalize(raw).map_err(|_| "PATH_NOT_ALLOWED".to_string())?;

    for cache_dir in [config::artwork_dir(), config::icons_dir()] {
        if let Ok(canon_cache) = std::fs::canonicalize(&cache_dir) {
            if path_starts_with_ci(&target, &canon_cache) {
                return Ok(target);
            }
        }
    }

    let lib = lock_recover(&state.library);
    for g in lib.iter() {
        for exact in [&g.cover_path, &g.icon_path] {
            if let Some(p) = exact {
                if let Ok(cp) = std::fs::canonicalize(p) {
                    if path_equals_ci(&target, &cp) {
                        return Ok(target);
                    }
                }
            }
        }
        for dir_str in [&g.install_dir, &g.data_dir] {
            if let Ok(cd) = std::fs::canonicalize(dir_str) {
                if path_starts_with_ci(&target, &cd) {
                    return Ok(target);
                }
            }
        }
    }

    Err("PATH_NOT_ALLOWED".into())
}

fn is_allowed_game_executable(exe: &Path, install_dir: &str, data_dir: &str) -> bool {
    if !exe.is_file() {
        return false;
    }
    let ext_ok = exe
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| {
            s.eq_ignore_ascii_case("exe")
                || s.eq_ignore_ascii_case("cmd")
                || s.eq_ignore_ascii_case("bat")
        })
        .unwrap_or(false);
    if !ext_ok {
        return false;
    }
    let Ok(canon_exe) = std::fs::canonicalize(exe) else {
        return false;
    };
    [install_dir, data_dir]
        .iter()
        .filter(|d| !d.trim().is_empty())
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|root| path_starts_with_ci(&canon_exe, &root))
}

#[tauri::command]
fn get_config(state: State<AppState>) -> Result<MangoConfig, String> {
    Ok(lock_recover(&state.config).clone())
}

#[tauri::command]
fn save_config(state: State<AppState>, new_config: MangoConfig) -> Result<MangoConfig, String> {
    let trimmed_url = new_config.catalog_url.trim();
    if !trimmed_url.is_empty() {
        net::check_https_url(trimmed_url)?;
    }
    let mut cfg = lock_recover(&state.config);
    config::save_config(&new_config)?;
    *cfg = new_config.clone();
    Ok(new_config)
}

#[tauri::command]
fn get_library(state: State<AppState>) -> Result<Vec<GameEntry>, String> {
    Ok(lock_recover(&state.library).clone())
}

#[tauri::command]
async fn scan_library(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<GameEntry>, String> {
    let scan_dirs = lock_recover(&state.config).scan_dirs.clone();
    let snapshot = lock_recover(&state.library).clone();

    let mut merged =
        tokio::task::spawn_blocking(move || scanner::scan_and_merge(&scan_dirs, &snapshot))
            .await
            .map_err(|e| e.to_string())?;

    let final_lib = {
        let mut lib = lock_recover(&state.library);
        // Preserve any playtime/artwork/flags updated concurrently while the disk scan was running
        let live_by_id: HashMap<String, &GameEntry> =
            lib.iter().map(|g| (g.id.clone(), g)).collect();
        for entry in &mut merged {
            if let Some(live) = live_by_id.get(&entry.id) {
                if live.playtime_seconds > entry.playtime_seconds {
                    entry.playtime_seconds = live.playtime_seconds;
                    entry.last_played = live.last_played.clone();
                }
                if entry.cover_path.is_none() && live.cover_path.is_some() {
                    entry.cover_path = live.cover_path.clone();
                }
                if entry.icon_path.is_none() && live.icon_path.is_some() {
                    entry.icon_path = live.icon_path.clone();
                }
            }
        }
        config::save_library(&merged)?;
        *lib = merged.clone();
        merged
    };

    sync_asset_scope(&app, &final_lib);
    Ok(final_lib)
}

#[tauri::command]
async fn add_manual_game(
    app: AppHandle,
    state: State<'_, AppState>,
    req: AddManualGameRequest,
) -> Result<Vec<GameEntry>, String> {
    let clean_repo = match req.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if catalog::is_valid_repo(r) => Some(r.to_string()),
        Some(_) => return Err("Invalid repository format (expected owner/repo).".into()),
        None => None,
    };

    let install_dir_trimmed = req.install_dir.trim().to_string();
    let exe_trimmed = req.exe_path.trim().to_string();
    if !exe_trimmed.is_empty() {
        let exe_p = Path::new(&exe_trimmed);
        if !exe_p.is_file() {
            return Err(format!("Executable not found: {}", exe_trimmed));
        }
    }

    let req_clone = req.clone();
    let mut entry = tokio::task::spawn_blocking(move || {
        let dir = Path::new(req_clone.install_dir.trim());
        scanner::scan_single_folder(dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .unwrap_or_else(|| GameEntry {
        id: format!("manual-{}", uuid::Uuid::new_v4()),
        name: req.name.clone(),
        platform: req.platform.clone(),
        adapter: AdapterKind::Manual,
        install_dir: install_dir_trimmed.clone(),
        data_dir: install_dir_trimmed.clone(),
        exe_path: exe_trimmed.clone(),
        launch_args: req.launch_args.clone(),
        launch_env: HashMap::new(),
        repo: clean_repo.clone(),
        installed_version: None,
        game_version: None,
        ini_path: None,
        saves_dir: None,
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: "#FF6B4A".into(),
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        needs_prepare: false,
        prepared_version: None,
        manual: true,
        hidden: false,
        use_global_graphics: true,
        offline: false,
    });

    if !req.name.trim().is_empty() {
        entry.name = req.name.trim().chars().take(160).collect();
    }
    if !exe_trimmed.is_empty() {
        entry.exe_path = exe_trimmed;
    }
    if !req.launch_args.is_empty() {
        entry.launch_args = req.launch_args;
    }
    if clean_repo.is_some() {
        entry.repo = clean_repo;
    }
    if let Some(ini) = req.ini_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(canon_ini) = resolve_canonical_or_missing(Path::new(ini)) {
            let inside = [&entry.install_dir, &entry.data_dir]
                .iter()
                .filter_map(|d| resolve_canonical_or_missing(Path::new(d)))
                .any(|root| path_starts_with_ci(&canon_ini, &root));
            if inside {
                entry.ini_path = Some(ini.to_string());
            }
        }
    }
    if let Some(ac) = req.accent_color.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if catalog::is_valid_accent(ac) {
            entry.accent_color = ac.to_string();
        }
    }
    if !req.platform.trim().is_empty() {
        entry.platform = req.platform.trim().chars().take(40).collect();
    }
    entry.manual = true;

    let out = {
        let mut lib = lock_recover(&state.library);
        upsert_manual_entry(&mut lib, entry);
        config::save_library(&lib)?;
        lib.clone()
    };
    sync_asset_scope(&app, &out);
    Ok(out)
}

/// Re-adding a folder Mango already tracks keeps the player's own data (play time, last session,
/// artwork, graphics opt-out) and shows the game again, while the name, executable and arguments
/// typed in the dialog still win.
fn upsert_manual_entry(lib: &mut Vec<GameEntry>, entry: GameEntry) {
    if let Some(existing) = lib.iter_mut().find(|g| g.id == entry.id) {
        // Not manual for the merge, so that the values just typed are the ones kept
        let prev = GameEntry {
            manual: false,
            ..existing.clone()
        };
        let mut merged = scanner::merge_one(entry, Some(prev));
        merged.manual = true;
        merged.hidden = false;
        *existing = merged;
    } else {
        lib.push(entry);
    }
}

#[tauri::command]
fn update_game_metadata(state: State<AppState>, game: GameEntry) -> Result<Vec<GameEntry>, String> {
    let clean_repo = match game.repo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(r) if catalog::is_valid_repo(r) => Some(r.to_string()),
        Some(_) => return Err("Invalid repository format (expected owner/repo).".into()),
        None => None,
    };

    let mut lib = lock_recover(&state.library);
    let slot = lib
        .iter_mut()
        .find(|g| g.id == game.id)
        .ok_or("Jeu introuvable")?;

    // Only patch user-editable presentation & launch fields; filesystem roots and prepare
    // pipelines stay anchored to the scanned installation.
    let trimmed_name = game.name.trim();
    if !trimmed_name.is_empty() {
        slot.name = trimmed_name.chars().take(160).collect();
    }
    let trimmed_exe = game.exe_path.trim();
    if !trimmed_exe.is_empty() && trimmed_exe != slot.exe_path {
        if !is_allowed_game_executable(Path::new(trimmed_exe), &slot.install_dir, &slot.data_dir) {
            return Err("PATH_NOT_ALLOWED".into());
        }
        slot.exe_path = trimmed_exe.to_string();
    }
    slot.launch_args = game
        .launch_args
        .into_iter()
        .take(64)
        .map(|a| a.chars().take(1024).collect())
        .collect();
    slot.repo = clean_repo;
    if !game.platform.trim().is_empty() {
        slot.platform = game.platform.trim().chars().take(40).collect();
    }
    if catalog::is_valid_accent(game.accent_color.trim()) {
        slot.accent_color = game.accent_color.trim().to_string();
    }
    slot.hidden = game.hidden;
    slot.use_global_graphics = game.use_global_graphics;
    slot.manual = true;

    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn remove_game(state: State<AppState>, game_id: String) -> Result<Vec<GameEntry>, String> {
    if lock_recover(&state.running).contains_key(&game_id) {
        return Err("GAME_RUNNING".into());
    }
    if is_game_busy(&game_id) {
        return Err("GAME_BUSY".into());
    }
    let mut lib = lock_recover(&state.library);
    lib.retain(|g| g.id != game_id);
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
fn get_running_games(state: State<AppState>) -> Result<Vec<String>, String> {
    let running = lock_recover(&state.running);
    Ok(running.keys().cloned().collect())
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<(), String> {
    if is_game_busy(&game_id) {
        return Err("GAME_BUSY".into());
    }
    let (minimize, global_graphics) = {
        let cfg = lock_recover(&state.config);
        (cfg.minimize_on_launch, cfg.global_graphics.clone())
    };
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };

    // Apply Mango global graphics overrides automatically right before launching
    let game_for_gfx = game.clone();
    let gfx_res =
        tokio::task::spawn_blocking(move || graphics::apply_to_game(&game_for_gfx, &global_graphics))
            .await
            .map_err(|e| e.to_string())?;
    if let Err(e) = gfx_res {
        eprintln!(
            "[mango] failed to apply global graphics overrides for {}: {}",
            game.name, e
        );
    }

    launcher::launch_game_process(app, game, minimize).await
}

#[tauri::command]
async fn stop_game(app: AppHandle, game_id: String) -> Result<(), String> {
    launcher::stop_game_process(&app, &game_id).await
}

#[tauri::command]
async fn read_ini(
    state: State<'_, AppState>,
    path: String,
) -> Result<HashMap<String, String>, String> {
    let target = ensure_registered_ini_path(&state, &path)?;
    tokio::task::spawn_blocking(move || ini_editor::read_ini_map(&target))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn write_ini(
    state: State<'_, AppState>,
    path: String,
    updates: HashMap<String, String>,
) -> Result<(), String> {
    let target = ensure_registered_ini_path(&state, &path)?;
    tokio::task::spawn_blocking(move || ini_editor::write_ini_updates(&target, &updates))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_folder(state: State<AppState>, path: String) -> Result<(), String> {
    let target = ensure_allowed_folder_path(&state, &path)?;
    if !target.exists() {
        std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    }
    if !target.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&target)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn check_game_update(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<UpdateInfo, String> {
    let (repo, current) = {
        let lib = lock_recover(&state.library);
        let g = lib
            .iter()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        (
            g.repo
                .clone()
                .ok_or("Aucun dépôt configuré pour ce jeu")?,
            g.installed_version.clone(),
        )
    };
    updater::fetch_latest_release(&repo, current.as_deref()).await
}

#[tauri::command]
async fn check_all_updates(
    state: State<'_, AppState>,
) -> Result<HashMap<String, UpdateInfo>, String> {
    let targets: Vec<(String, String, Option<String>)> = {
        let lib = lock_recover(&state.library);
        // Hidden games are left alone, and an offline one cannot be updated
        lib.iter()
            .filter(|g| !g.hidden && !g.offline)
            .filter_map(|g| {
                g.repo
                    .clone()
                    .map(|r| (g.id.clone(), r, g.installed_version.clone()))
            })
            .collect()
    };

    let sem = Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for (id, repo, cur) in targets {
        let sem_clone = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
            // Up to date according to the public release page: no API request. Its anonymous
            // quota (60 an hour) is then left for real updates and installs
            if let Some(c) = cur.as_deref() {
                if let Some((tag, date)) = catalog::github_latest_stable(&repo).await {
                    if !updater::is_newer(Some(c), &tag) {
                        return (id, Ok(updater::up_to_date_info(&repo, c, &tag, date)));
                    }
                }
            }
            let res = updater::fetch_latest_release(&repo, cur.as_deref()).await;
            (id, res)
        }));
    }

    let mut out = HashMap::new();
    for h in handles {
        if let Ok((id, Ok(info))) = h.await {
            out.insert(id, info);
        }
    }
    Ok(out)
}

#[tauri::command]
async fn run_update_pipeline(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    let updated = updater::run_game_update(app.clone(), game).await?;
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
fn get_catalog() -> Vec<CatalogItem> {
    catalog::builtin_catalog()
}

#[tauri::command]
async fn fetch_catalog(
    state: State<'_, AppState>,
    force_refresh: bool,
) -> Result<CatalogResponse, String> {
    let url = lock_recover(&state.config).catalog_url.clone();
    Ok(catalog::fetch_catalog(&url, force_refresh).await)
}

#[tauri::command]
fn export_catalog_json() -> String {
    catalog::export_builtin_catalog_json()
}

#[tauri::command]
async fn check_catalog_status(
    state: State<'_, AppState>,
    force: bool,
) -> Result<HashMap<String, CatalogItemStatus>, String> {
    let url = lock_recover(&state.config).catalog_url.clone();
    let items = catalog::fetch_catalog(&url, false).await.items;
    Ok(catalog::check_catalog_status(&items, force).await)
}

#[tauri::command]
async fn discover_recomp_folders(
    state: State<'_, AppState>,
) -> Result<Vec<DiscoveredFolder>, String> {
    let existing = lock_recover(&state.config).scan_dirs.clone();
    tokio::task::spawn_blocking(move || scanner::discover_recomp_folders(&existing))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn inspect_runtimes(state: State<'_, AppState>) -> Result<RuntimeOverview, String> {
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || runtimes::inspect_overview(&snapshot))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_runtime_dll(file_path: String) -> Result<DllInfo, String> {
    tokio::task::spawn_blocking(move || runtimes::import_dll_to_vault(Path::new(&file_path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn sync_runtimes_from_library(state: State<'_, AppState>) -> Result<usize, String> {
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || runtimes::harvest_newest_from_library(&snapshot))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn deploy_runtimes_to_game(
    state: State<'_, AppState>,
    game_id: String,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<usize, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    tokio::task::spawn_blocking(move || {
        runtimes::deploy_to_game(&game, include_dlss, include_dlssg, include_fsr)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn deploy_runtimes_all(
    state: State<'_, AppState>,
    include_dlss: bool,
    include_dlssg: bool,
    include_fsr: bool,
) -> Result<RuntimeDeployResult, String> {
    let snapshot = lock_recover(&state.library).clone();
    let running_ids: HashSet<String> = lock_recover(&state.running).keys().cloned().collect();
    let busy_ids: HashSet<String> = lock_recover(busy_set()).clone();

    let eligible: Vec<GameEntry> = snapshot
        .into_iter()
        .filter(|g| !running_ids.contains(&g.id) && !busy_ids.contains(&g.id))
        .collect();

    tokio::task::spawn_blocking(move || {
        runtimes::deploy_to_all(&eligible, include_dlss, include_dlssg, include_fsr)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_system_diagnostics() -> Result<SystemDiagnostics, String> {
    tokio::task::spawn_blocking(diagnostics::collect_system_diagnostics)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn read_game_logs(
    state: State<'_, AppState>,
    game_id: String,
    file_path: Option<String>,
    max_lines: Option<usize>,
) -> Result<GameLogsResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    let limit = max_lines.unwrap_or(400);
    tokio::task::spawn_blocking(move || {
        diagnostics::read_game_logs(&game, file_path.as_deref(), limit)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn build_diagnostic_report(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<String, String> {
    let global_gfx = lock_recover(&state.config).global_graphics.clone();
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Game not found")?
    };
    tokio::task::spawn_blocking(move || diagnostics::build_diagnostic_report(&game, &global_gfx))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_from_catalog(
    app: AppHandle,
    state: State<'_, AppState>,
    catalog_id: String,
    custom_install_dir: Option<String>,
) -> Result<GameEntry, String> {
    let _op_guard = acquire_game_op(&format!("catalog:{}", catalog_id))?;
    let (catalog_url, default_install_dir) = {
        let cfg = lock_recover(&state.config);
        (cfg.catalog_url.clone(), cfg.default_install_dir.clone())
    };
    let cat_resp = catalog::fetch_catalog(&catalog_url, false).await;
    let item = cat_resp
        .items
        .into_iter()
        .find(|c| c.id == catalog_id)
        .ok_or("Project not found in catalog")?;
    let parent_dir = match custom_install_dir.filter(|s| !s.trim().is_empty()) {
        Some(d) => d,
        None => default_install_dir,
    };
    let entry = updater::install_catalog_project(app.clone(), item, parent_dir).await?;
    sync_asset_scope(&app, std::slice::from_ref(&entry));
    Ok(entry)
}

#[tauri::command]
async fn sgdb_search_games(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SteamGridGame>, String> {
    let key = lock_recover(&state.config).steamgriddb_api_key.clone();
    artwork::sgdb_search(&key, &query).await
}

#[tauri::command]
async fn sgdb_get_artwork(
    state: State<'_, AppState>,
    sgdb_game_id: u64,
) -> Result<Vec<SteamGridAsset>, String> {
    let key = lock_recover(&state.config).steamgriddb_api_key.clone();
    artwork::sgdb_get_assets(&key, sgdb_game_id).await
}

#[tauri::command]
async fn apply_artwork_url(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    url: String,
) -> Result<GameEntry, String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }

    let (cover, icon) = artwork::download_artwork(&game_id, &url).await?;
    let updated = {
        let mut lib = lock_recover(&state.library);
        let entry = lib
            .iter_mut()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        let cloned = entry.clone();
        config::save_library(&lib)?;
        cloned
    };
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
async fn nintendo_search_artwork(
    query: String,
    platform: Option<String>,
) -> Result<Vec<SteamGridAsset>, String> {
    artwork::nintendo_search_artwork(&query, platform.as_deref()).await
}

#[tauri::command]
async fn auto_fetch_missing_artwork(
    app: AppHandle,
    state: State<'_, AppState>,
    force: bool,
    provider: Option<String>,
) -> Result<AutoFetchResult, String> {
    let provider_str = provider.unwrap_or_else(|| "auto".into());
    let api_key = lock_recover(&state.config)
        .steamgriddb_api_key
        .trim()
        .to_string();

    if provider_str == "steamgriddb" && api_key.is_empty() {
        return Err("NO_API_KEY".into());
    }

    let snapshot = lock_recover(&state.library).clone();
    let targets: Vec<GameEntry> = tokio::task::spawn_blocking(move || {
        snapshot
            .into_iter()
            .filter(|g| {
                if g.hidden || !artwork::is_safe_game_id(&g.id) {
                    return false;
                }
                if force {
                    return true;
                }
                if let Some(c) = &g.cover_path {
                    if Path::new(c).is_file() {
                        return false;
                    }
                }
                if let Some(ic) = &g.icon_path {
                    if artwork::can_decode_local_image(Path::new(ic)) {
                        return false;
                    }
                }
                true
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?;

    if targets.is_empty() {
        let lib = lock_recover(&state.library).clone();
        return Ok(AutoFetchResult {
            library: lib,
            updated_count: 0,
            failed: Vec::new(),
        });
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(NETWORK_CONCURRENCY));
    let mut handles = Vec::with_capacity(targets.len());
    for game in targets {
        let key = api_key.clone();
        let prov = provider_str.clone();
        let sem_clone = Arc::clone(&sem);
        handles.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire().await;
            let res = artwork::auto_fetch_artwork_for_game(&key, &prov, &game).await;
            (game.id, game.name, res)
        }));
    }

    let mut fetched: HashMap<String, (String, String)> = HashMap::new();
    let mut failed: Vec<String> = Vec::new();

    for h in handles {
        if let Ok((gid, gname, res)) = h.await {
            match res {
                Ok(paths) => {
                    fetched.insert(gid, paths);
                }
                Err(_) => {
                    failed.push(gname);
                }
            }
        }
    }

    let updated_count = fetched.len();
    let library = {
        let mut lib = lock_recover(&state.library);
        for entry in lib.iter_mut() {
            if let Some((cover, icon)) = fetched.remove(&entry.id) {
                entry.cover_path = Some(cover);
                entry.icon_path = Some(icon);
            }
        }
        config::save_library(&lib)?;
        lib.clone()
    };

    sync_asset_scope(&app, &library);
    Ok(AutoFetchResult {
        library,
        updated_count,
        failed,
    })
}

#[tauri::command]
async fn preview_global_graphics(
    state: State<'_, AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<Vec<GameGraphicsPreview>, String> {
    let cfg = match override_cfg {
        Some(c) => c,
        None => lock_recover(&state.config).global_graphics.clone(),
    };
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || graphics::preview_for_library(&snapshot, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn apply_global_graphics_all(
    state: State<'_, AppState>,
    override_cfg: Option<GlobalGraphicsConfig>,
) -> Result<ApplyGraphicsResult, String> {
    let cfg = if let Some(c) = override_cfg {
        let mut state_cfg = lock_recover(&state.config);
        let mut updated_cfg = state_cfg.clone();
        updated_cfg.global_graphics = c.clone();
        config::save_config(&updated_cfg)?;
        *state_cfg = updated_cfg;
        c
    } else {
        lock_recover(&state.config).global_graphics.clone()
    };
    let snapshot = lock_recover(&state.library).clone();
    tokio::task::spawn_blocking(move || graphics::apply_to_library(&snapshot, &cfg))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_game_use_global_graphics(
    state: State<AppState>,
    game_id: String,
    enabled: bool,
) -> Result<Vec<GameEntry>, String> {
    let mut lib = lock_recover(&state.library);
    if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
        entry.use_global_graphics = enabled;
    }
    config::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
async fn apply_artwork_file(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    file_path: String,
) -> Result<GameEntry, String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }

    let gid = game_id.clone();
    let (cover, icon) = tokio::task::spawn_blocking(move || {
        artwork::import_local_artwork(&gid, Path::new(&file_path))
    })
    .await
    .map_err(|e| e.to_string())??;

    let updated = {
        let mut lib = lock_recover(&state.library);
        let entry = lib
            .iter_mut()
            .find(|g| g.id == game_id)
            .ok_or("Jeu introuvable")?;
        entry.cover_path = Some(cover);
        entry.icon_path = Some(icon);
        let cloned = entry.clone();
        config::save_library(&lib)?;
        cloned
    };
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[tauri::command]
async fn create_shortcut(
    state: State<'_, AppState>,
    game_id: String,
    rounded_icon: bool,
) -> Result<String, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || artwork::create_desktop_shortcut(&game, rounded_icon))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn read_image_data_url(
    state: State<'_, AppState>,
    path: String,
) -> Result<String, String> {
    let allowed_path = ensure_allowed_image_path(&state, &path)?;
    tokio::task::spawn_blocking(move || artwork::read_image_as_data_url(&allowed_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_game_mods(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::list_game_mods(&game))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_mod_enabled(
    state: State<'_, AppState>,
    game_id: String,
    mod_name: String,
    enabled: bool,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::set_mod_enabled(&game, &mod_name, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reorder_game_mods(
    state: State<'_, AppState>,
    game_id: String,
    ordered_names: Vec<String>,
) -> Result<ModListResponse, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::reorder_game_mods(&game, ordered_names))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_mod_from_path(
    state: State<'_, AppState>,
    game_id: String,
    source_path: String,
) -> Result<ModListResponse, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::install_mod_from_path(&game, Path::new(&source_path)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_game_mod(
    state: State<'_, AppState>,
    game_id: String,
    mod_name: String,
) -> Result<ModListResponse, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || mods::delete_game_mod(&game, &mod_name))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_save_backups(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || backups::list_save_backups(&game))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn create_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    label: Option<String>,
) -> Result<SaveBackupInfo, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::create_save_backup(&game, label.as_deref(), false)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn restore_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::restore_save_backup(&game, Path::new(&backup_path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn delete_save_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_path: String,
) -> Result<Vec<SaveBackupInfo>, String> {
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        backups::delete_save_backup(&game, Path::new(&backup_path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_backups_folder(state: State<AppState>, game_id: String) -> Result<(), String> {
    if !artwork::is_safe_game_id(&game_id) {
        return Err("INVALID_GAME_ID".into());
    }
    let exists = lock_recover(&state.library).iter().any(|g| g.id == game_id);
    if !exists {
        return Err("Jeu introuvable".into());
    }
    let dir = backups::game_backups_dir(&game_id);
    if !dir.is_dir() {
        return Err("PATH_NOT_ALLOWED".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The player's files that fit each input of a game's prepare wizard, found in the dump folders
/// (subfolders included) and, for keys, in the emulators' folders.
#[tauri::command]
async fn find_dump_candidates(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<HashMap<String, Vec<DumpCandidate>>, String> {
    let dirs = lock_recover(&state.config).dump_dirs.clone();
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    tokio::task::spawn_blocking(move || {
        dumps::find_candidates(
            &game.name,
            Path::new(&game.install_dir),
            &game.prepare_inputs,
            &dirs,
        )
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_prepare_wizard(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let _op_guard = ensure_not_running_and_lock_op(&state, &game_id)?;
    let game = {
        let lib = lock_recover(&state.library);
        lib.iter()
            .find(|g| g.id == game_id)
            .cloned()
            .ok_or("Jeu introuvable")?
    };
    let updated = updater::run_prepare_wizard(app.clone(), game, inputs, option_ids).await?;
    sync_asset_scope(&app, std::slice::from_ref(&updated));
    Ok(updated)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cfg = config::load_config();
    let existing = config::load_library();
    let initial_library = scanner::scan_and_merge(&cfg.scan_dirs, &existing);
    if let Err(e) = config::save_library(&initial_library) {
        eprintln!("[mango] failed to persist initial library: {}", e);
    }

    let scope_seed = initial_library.clone();
    let app_state = AppState {
        config: Mutex::new(cfg),
        library: Mutex::new(initial_library),
        running: Arc::new(Mutex::new(HashMap::new())),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .setup(move |app| {
            sync_asset_scope(app.handle(), &scope_seed);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            find_dump_candidates,
            get_library,
            scan_library,
            add_manual_game,
            update_game_metadata,
            remove_game,
            get_running_games,
            launch_game,
            stop_game,
            read_ini,
            write_ini,
            open_folder,
            check_game_update,
            check_all_updates,
            run_update_pipeline,
            get_catalog,
            fetch_catalog,
            export_catalog_json,
            check_catalog_status,
            discover_recomp_folders,
            inspect_runtimes,
            import_runtime_dll,
            sync_runtimes_from_library,
            deploy_runtimes_to_game,
            deploy_runtimes_all,
            get_system_diagnostics,
            read_game_logs,
            build_diagnostic_report,
            install_from_catalog,
            sgdb_search_games,
            sgdb_get_artwork,
            nintendo_search_artwork,
            apply_artwork_url,
            apply_artwork_file,
            auto_fetch_missing_artwork,
            preview_global_graphics,
            apply_global_graphics_all,
            set_game_use_global_graphics,
            create_shortcut,
            read_image_data_url,
            list_game_mods,
            set_mod_enabled,
            reorder_game_mods,
            install_mod_from_path,
            delete_game_mod,
            list_save_backups,
            create_save_backup,
            restore_save_backup,
            delete_save_backup,
            open_backups_folder,
            run_prepare_wizard,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mango");
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn re_adding_a_tracked_folder_keeps_the_player_s_data() {
        // EXEC-03: play time, last session, artwork and graphics opt-out used to be reset
        let dir = std::env::temp_dir().join(format!("mango-manual-{}", uuid::Uuid::new_v4()));
        let game_dir = dir.join("Donkey Kong Bananza");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(game_dir.join("dkb.exe"), b"MZ").unwrap();
        let cover = dir.join("cover.png");
        std::fs::write(&cover, b"png").unwrap();

        let mut tracked = scanner::scan_single_folder(&game_dir).unwrap();
        tracked.playtime_seconds = 36_000;
        tracked.last_played = Some("2026-12-01T20:00:00+00:00".into());
        tracked.cover_path = Some(cover.to_string_lossy().to_string());
        tracked.use_global_graphics = false;
        tracked.hidden = true;
        let mut lib = vec![tracked.clone()];

        // The same folder, added again with a name and arguments typed in the dialog
        let mut typed = scanner::scan_single_folder(&game_dir).unwrap();
        typed.name = "DKB".into();
        typed.launch_args = vec!["--fullscreen".into()];
        typed.manual = true;
        upsert_manual_entry(&mut lib, typed);

        assert_eq!(lib.len(), 1);
        let g = &lib[0];
        assert_eq!(g.name, "DKB");
        assert_eq!(g.launch_args, vec!["--fullscreen".to_string()]);
        assert_eq!(g.playtime_seconds, 36_000);
        assert_eq!(g.last_played, tracked.last_played);
        assert_eq!(g.cover_path, tracked.cover_path);
        assert!(!g.use_global_graphics && g.manual && !g.hidden);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
