//! Starting a game and following it until it ends.

#[cfg(windows)]
mod elevated;
#[cfg(windows)]
mod heir;
#[cfg(not(windows))]
#[path = "output_linux.rs"]
pub mod output;
pub mod played;
pub mod proton;
mod stop;

pub use self::stop::stop_game_process;
pub(crate) use self::stop::force_to_close;
use crate::config::save_library;
use crate::models::{AdapterKind, GameEntry, GameStatusEvent};
use crate::system;
use chrono::Utc;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};
use tokio::process::{Child, Command};

pub struct RunningProcess {
    pub pid: u32,
    pub started_at: Instant,
    pub elevated: bool,
    /// When the game was asked to close: asked again later, it is forced to.
    pub asked_to_close: Option<Instant>,
    /// Why Mango ended it: its emulator could not start it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub failed: Option<String>,
}

/// A game over this soon never started.
#[cfg(windows)]
const AT_ONCE: std::time::Duration = std::time::Duration::from_secs(20);

pub struct AppState {
    pub config: Mutex<crate::models::MangoConfig>,
    pub library: Mutex<Vec<GameEntry>>,
    pub running: Arc<Mutex<HashMap<String, RunningProcess>>>,
}

fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Removes an uncommitted launch reservation from `state.running` if spawning or UAC fails/cancels.
struct LaunchReservation {
    running: Arc<Mutex<HashMap<String, RunningProcess>>>,
    game_id: String,
    committed: bool,
}

impl Drop for LaunchReservation {
    fn drop(&mut self) {
        if !self.committed {
            lock_recover(&self.running).remove(&self.game_id);
        }
    }
}

/// How a game is started, beyond what the library says of it.
#[derive(Debug, Default)]
pub struct Start {
    /// Mango leaves its place to the game.
    pub minimize: bool,
    /// The window of a console program is not shown.
    pub hide_console: bool,
    /// Where the program runs, when it is not beside itself.
    pub folder: Option<PathBuf>,
    /// Optional one-shot MangoHud override on Linux / Steam Deck.
    #[cfg_attr(windows, allow(dead_code))]
    pub mangohud_override: Option<bool>,
    /// Temporary Switch `[DisabledAddOns]` snapshot to restore when the session exits (or fails to start).
    pub restore_switch_addons: Option<(PathBuf, u64, Vec<String>)>,
}

fn resolve_working_directory<'a>(exe_path: &'a Path, game: &'a GameEntry) -> &'a Path {
    if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty() && p.is_dir()) {
        return parent;
    }
    let data = Path::new(&game.data_dir);
    if !data.as_os_str().is_empty() && data.is_dir() {
        return data;
    }
    let install = Path::new(&game.install_dir);
    if !install.as_os_str().is_empty() && install.is_dir() {
        return install;
    }
    Path::new(".")
}

/// What starts `game` past its project's own screen: LASRecomp's `--play`, or the command the
/// catalog checked for its project (`--game dk64` skips an N64 recomp's menu). Nothing for an
/// emulated game, which gopher64 opens straight away.
pub fn direct_args(game: &GameEntry) -> Vec<String> {
    match game.adapter {
        AdapterKind::Emulated => Vec::new(),
        AdapterKind::LasRecomp => vec!["--play".into()],
        _ => game
            .repo
            .as_deref()
            .and_then(crate::catalog::find_by_repo)
            .map(|item| item.play_args)
            .unwrap_or_default(),
    }
}

/// The arguments that start a game past its project's own screen: its ROM, which an early Linux
/// build only knows as the first one, what the player typed, then `direct`. What the player typed
/// already is not said twice.
pub fn past_its_screen(typed: Vec<String>, rom: Option<String>, direct: Vec<String>) -> Vec<String> {
    let is_rom = |arg: &String| [".sfc", ".smc"].iter().any(|ext| arg.to_lowercase().ends_with(ext));
    let rom = rom.filter(|_| !typed.iter().any(is_rom));
    let said = direct.first().is_some_and(|first| typed.contains(first));
    let direct = if said { Vec::new() } else { direct };
    rom.into_iter().chain(typed).chain(direct).collect()
}

/// Applies per-game Linux / Steam Deck launch options (`MANGOHUD=1`, optional `gamescope -r <fps>`
/// wrapper when not already running inside Gamescope).
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn apply_linux_game_options(
    program: PathBuf,
    args: Vec<String>,
    env: &mut HashMap<String, String>,
    opts: Option<&crate::models::LinuxGameOptions>,
    gamescope_bin: Option<PathBuf>,
    already_in_gamescope: bool,
) -> (PathBuf, Vec<String>) {
    let Some(opts) = opts else {
        return (program, args);
    };
    if opts.mangohud {
        env.insert("MANGOHUD".into(), "1".into());
    }
    if let Some(fps) = opts.gamescope_fps.filter(|&f| (15..=240).contains(&f)) {
        if !already_in_gamescope {
            if let Some(gs) = gamescope_bin {
                let mut wrapped = vec![
                    "-r".to_string(),
                    fps.to_string(),
                    "--".to_string(),
                    program.to_string_lossy().into_owned(),
                ];
                wrapped.extend(args);
                return (gs, wrapped);
            }
        }
    }
    (program, args)
}

#[cfg(not(windows))]
fn find_gamescope_bin() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join("gamescope");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Starts the game's program: it, its number, and whether Windows asked for an administrator.
async fn start(game: &GameEntry, how: &Start) -> Result<(Child, u32, bool), String> {
    let exe_path = Path::new(&game.exe_path);
    let work_dir = how.folder.as_deref().unwrap_or_else(|| resolve_working_directory(exe_path, game));
    let safe_game_env: HashMap<String, String> = game
        .launch_env
        .iter()
        .filter(|(k, _)| crate::guards::is_safe_game_env_key(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    #[cfg(not(windows))]
    let mut cmd = {
        let cfg = crate::config::load_config();
        let mut merged_linux = cfg.linux_game_options.get(&game.id).cloned();
        if let Some(mh) = how.mangohud_override {
            let entry = merged_linux.get_or_insert_with(Default::default);
            entry.mangohud = mh;
        }
        let linux_opts = merged_linux.as_ref();
        let (base_prog, base_args, mut env_map) = if cfg.use_proton && proton::is_windows_pe(exe_path) {
            let protons = proton::detect_protons();
            let runtime = proton::pick_runtime(cfg.proton_path.as_deref(), &protons)
                .ok_or_else(|| format!("EMU_ENGINE_FAILED|Proton"))?;
            let prefix = proton::prefix_dir(&crate::config::app_data_dir(), &game.id);
            let _ = std::fs::create_dir_all(&prefix);
            let launch = proton::build_launch(&runtime, exe_path, &game.launch_args, &prefix);
            system::let_run(&launch.program);
            // Filtered game env first so Proton's own `STEAM_COMPAT_*` always takes precedence.
            let mut merged = safe_game_env;
            merged.extend(launch.env);
            (launch.program, launch.args, merged)
        } else {
            system::let_run(exe_path);
            (exe_path.to_path_buf(), game.launch_args.clone(), safe_game_env)
        };
        let (final_prog, final_args) = apply_linux_game_options(
            base_prog,
            base_args,
            &mut env_map,
            linux_opts,
            find_gamescope_bin(),
            system::in_gamescope(),
        );
        let mut c = Command::new(&final_prog);
        system::own_env(c.as_std_mut());
        c.current_dir(work_dir).args(&final_args).envs(&env_map);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        system::let_run(exe_path);
        let mut c = Command::new(exe_path);
        system::own_env(c.as_std_mut());
        c.current_dir(work_dir).args(&game.launch_args).envs(&safe_game_env);
        c
    };
    #[cfg(windows)]
    if how.hide_console || exe_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat")) {
        cmd.creation_flags(0x08000000);
    }
    // A group of its own: what the game starts is found again, even once its parent has ended
    #[cfg(not(windows))]
    {
        cmd.process_group(0);
        if system::must_unpack_itself(exe_path) {
            cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        }
        output::keep(&mut cmd, &game.id);
    }
    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id().unwrap_or(0);
            Ok((child, pid, false))
        }
        #[cfg(windows)]
        Err(e) if e.raw_os_error() == Some(elevated::NEEDS_ELEVATION) => {
            let (child, pid) =
                elevated::spawn_elevated(exe_path, work_dir, &game.launch_args, &safe_game_env).await?;
            Ok((child, pid, true))
        }
        Err(e) => {
            #[cfg(not(windows))]
            if let Some(why) = output::not_started(exe_path, &e) {
                return Err(why);
            }
            Err(format!("{} : {}", game.name, e))
        }
    }
}

pub async fn launch_game_process(
    app: AppHandle,
    game: GameEntry,
    how: Start,
) -> Result<(), String> {
    let exe_path = Path::new(&game.exe_path);
    if !exe_path.is_file() {
        return Err(format!("EXE_NOT_FOUND|{}", game.exe_path));
    }

    let state = app.state::<AppState>();
    let mut reservation = {
        let mut running = lock_recover(&state.running);
        if running.contains_key(&game.id) {
            return Err("ALREADY_RUNNING".into());
        }
        running.insert(
            game.id.clone(),
            RunningProcess {
                pid: 0,
                started_at: Instant::now(),
                elevated: false,
                asked_to_close: None,
                failed: None,
            },
        );
        LaunchReservation {
            running: Arc::clone(&state.running),
            game_id: game.id.clone(),
            committed: false,
        }
    };

    let restore_addons = how.restore_switch_addons.clone();
    let (mut child, pid, elevated) = match start(&game, &how).await {
        Ok(res) => res,
        Err(e) => {
            if let Some((ini_path, tid, prev)) = restore_addons {
                let _ = restore_switch_disabled_addons(&ini_path, tid, prev);
            }
            return Err(e);
        }
    };
    // Its window may open behind Mango if the player touched the mouse meanwhile
    #[cfg(windows)]
    if pid != 0 {
        crate::front::hand_over(pid);
    }

    let now_iso = Utc::now().to_rfc3339();
    let game_id = game.id.clone();

    let current_playtime = {
        let mut lib = lock_recover(&state.library);
        let mut pt = game.playtime_seconds;
        if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
            entry.last_played = Some(now_iso.clone());
            pt = entry.playtime_seconds;
        }
        let _ = save_library(&lib);
        pt
    };

    {
        let mut running = lock_recover(&state.running);
        running.insert(
            game_id.clone(),
            RunningProcess {
                pid,
                started_at: Instant::now(),
                elevated,
                asked_to_close: None,
                failed: None,
            },
        );
        reservation.committed = true;
    }

    let _ = app.emit(
        "game-status",
        GameStatusEvent {
            game_id: game_id.clone(),
            running: true,
            playtime_seconds: current_playtime,
            last_played: Some(now_iso),
            error: None,
        },
    );

    // Never minimize Mango under SteamOS Gamescope Game Mode (compositor manages surfaces directly)
    let minimize = how.minimize && !system::in_gamescope();
    if minimize {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.minimize();
        }
    }

    let app_clone = app.clone();
    let gid = game_id.clone();
    let started_iso = Utc::now().to_rfc3339();
    let noting = tokio::spawn(played::keep_noting(game_id.clone(), Instant::now()));
    tokio::spawn(async move {
        // Before it ends: its number would go to another program
        #[cfg(windows)]
        let held = heir::Held::new(pid);
        let status = child.wait().await;
        let state = app_clone.state::<AppState>();
        // A launcher may be over while its game starts
        #[cfg(windows)]
        if let Some(ended) = held.filter(|_| !crate::emulation::library::is_emulated(&game)) {
            let lived = lock_recover(&state.running).get(&gid).map(|r| r.started_at.elapsed()).unwrap_or_default();
            // Added by its program alone, long ago, a game may have no folder noted
            let folder = crate::scanner::game_folder(&game.install_dir, &game.exe_path);
            heir::follow(ended, lived, &folder, |heir| {
                let stopped = lock_recover(&state.running).get_mut(&gid).is_some_and(|running| {
                    running.pid = heir;
                    running.asked_to_close.is_some()
                });
                // Stopped while it was starting again: nobody was there to hear it
                if stopped {
                    crate::close::ask_to_close(heir);
                } else {
                    crate::front::hand_over(heir);
                }
            })
            .await;
        }
        // Reserve `BUSY_GAMES` (canonical order: BUSY_GAMES -> state.running) before releasing
        // `state.running` so auto-sync cannot race with a user-initiated restore/backup/launch.
        let _sync_game_guard = crate::guards::acquire_game_op(&gid).ok();
        let _sync_engine_guard = crate::guards::engine_op_key(&game)
            .and_then(|k| crate::guards::acquire_game_op(&k).ok());
        let ended = lock_recover(&state.running).remove(&gid);
        let played = ended.as_ref().map(|r| r.started_at.elapsed()).unwrap_or_default();
        let elapsed = played.as_secs();
        #[cfg(windows)]
        let error = ended.and_then(|r| {
            let alone = r.asked_to_close.is_none() && played < AT_ONCE;
            let code = status.as_ref().ok().and_then(|s| s.code());
            r.failed.or_else(|| crate::emulation::failure(&game, code).filter(|_| alone))
        });
        #[cfg(not(windows))]
        let error = ended
            .filter(|r| r.asked_to_close.is_none())
            .and_then(|_| output::failure(&gid, &status, played));

        let (total_playtime, last_played) = {
            let mut lib = lock_recover(&state.library);
            let mut pt = 0u64;
            let mut lp = None;
            if let Some(entry) = lib.iter_mut().find(|g| g.id == gid) {
                entry.playtime_seconds = entry.playtime_seconds.saturating_add(elapsed);
                pt = entry.playtime_seconds;
                lp = entry.last_played.clone();
            }
            let _ = save_library(&lib);
            (pt, lp)
        };
        noting.abort();
        if elapsed >= 10 {
            let ended_iso = Utc::now().to_rfc3339();
            let s_gid = gid.clone();
            let s_name = game.name.clone();
            let s_plat = game.platform.clone();
            let s_start = started_iso.clone();
            let _ = tokio::task::spawn_blocking(move || {
                crate::sessions::record_session(&s_gid, &s_name, &s_plat, &s_start, &ended_iso, elapsed);
            })
            .await;
        }

        // Optional BYO auto-push to shared save sync folder when the game closes cleanly
        let sync_target = {
            let cfg = lock_recover(&state.config);
            cfg.save_sync_auto
                .then(|| cfg.save_sync_dir.clone())
                .flatten()
                .filter(|s| !s.trim().is_empty())
        };
        if let Some(dir) = sync_target {
            if _sync_game_guard.is_some() {
                let game_for_sync = game.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(e) = crate::save_sync::push_game_saves(&game_for_sync, Path::new(&dir)) {
                        eprintln!("[mango] auto save sync skipped for {}: {e}", game_for_sync.name);
                    }
                })
                .await;
            }
        }
        // Restore temporary per-session Switch DisabledAddOns (e.g. "Launch without mods")
        if let Some((ini_path, tid, prev)) = restore_addons {
            let _ = tokio::task::spawn_blocking(move || {
                restore_switch_disabled_addons(&ini_path, tid, prev)
            })
            .await;
        }
        drop(_sync_engine_guard);
        drop(_sync_game_guard);
        played::forget(&gid);

        let _ = app_clone.emit(
            "game-status",
            GameStatusEvent {
                game_id: gid,
                running: false,
                playtime_seconds: total_playtime,
                last_played,
                error: error.clone(),
            },
        );

        match error {
            Some(error) if crate::backstage::is_unseen() => crate::backstage::tell(&app_clone, error),
            _ => crate::backstage::leave_with_the_last(&app_clone),
        }

        // Avoid stealing focus back from a real game window if `exe_path` was a fast-exiting bootstrapper
        if minimize && elapsed >= 5 {
            if let Some(win) = app_clone.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
    });

    Ok(())
}

fn restore_switch_disabled_addons(ini_path: &Path, title_id: u64, previous: Vec<String>) -> Result<(), String> {
    let mut ini = crate::emulation::switch_ini::QtIni::load_or_empty(ini_path);
    crate::emulation::switch_ini::set_disabled_addons_for_title(&mut ini, title_id, previous);
    crate::config::write_atomic(ini_path, ini.render().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_starts_past_its_project_s_screen_where_mango_knows_how() {
        let game = |adapter: &str, repo: Option<&str>| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "game-1", "name": "Game", "platform": "N64", "adapter": adapter,
                "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [], "repo": repo,
                "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
                "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        // Checked in the project's code: its menu is skipped once its ROM was chosen there
        assert_eq!(direct_args(&game("recomp_manifest", Some("Vidanox/BanjoTooieRecompiled"))), ["--game", "bt"]);
        assert_eq!(direct_args(&game("las_recomp", None)), ["--play"]);
        // Not known how, or nothing to skip
        assert!(direct_args(&game("recomp_manifest", Some("Zelda64Recomp/Zelda64Recomp"))).is_empty());
        assert!(direct_args(&game("recomp_manifest", Some("someone/unknown"))).is_empty());
        assert!(direct_args(&game("emulated", None)).is_empty());
    }

    #[test]
    fn a_rom_comes_first_and_nothing_is_said_twice() {
        let list = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let told = |typed: &[&str], rom: Option<&str>, direct: &[&str]| {
            past_its_screen(list(typed), rom.map(String::from), list(direct))
        };
        let rom = Some("/games/smw/smw.sfc");
        assert_eq!(told(&[], rom, &["--no-launcher"]), ["/games/smw/smw.sfc", "--no-launcher"]);
        assert_eq!(told(&["--fullscreen"], rom, &["--no-launcher"]), ["/games/smw/smw.sfc", "--fullscreen", "--no-launcher"]);
        // Typed already, or nothing more to say: the ROM is told all the same
        assert_eq!(told(&["--no-launcher"], rom, &["--no-launcher"]), ["/games/smw/smw.sfc", "--no-launcher"]);
        assert_eq!(told(&[], rom, &[]), ["/games/smw/smw.sfc"]);
        // The player's own ROM stays the one
        assert_eq!(told(&["/hacks/Kaizo.SMC"], rom, &["--no-launcher"]), ["/hacks/Kaizo.SMC", "--no-launcher"]);
        // Windows, and the N64 recomps
        assert_eq!(told(&[], None, &["--game", "bt"]), ["--game", "bt"]);
        assert_eq!(told(&["--game", "bk"], None, &["--game", "bt"]), ["--game", "bk"]);
        // A disc, named first by the catalog, is told to a player who typed the rest
        assert_eq!(told(&["--play"], None, &["--disc=1.iso", "--play"]), ["--play", "--disc=1.iso", "--play"]);
    }

    #[test]
    fn linux_game_options_apply_mangohud_and_gamescope_without_double_wrapping() {
        let opts = crate::models::LinuxGameOptions {
            mangohud: true,
            gamescope_fps: Some(40),
        };
        let mut env = HashMap::new();
        let (prog, args) = apply_linux_game_options(
            PathBuf::from("/games/recomp"),
            vec!["--play".into()],
            &mut env,
            Some(&opts),
            Some(PathBuf::from("/usr/bin/gamescope")),
            false,
        );
        assert_eq!(prog, PathBuf::from("/usr/bin/gamescope"));
        assert_eq!(args, vec!["-r", "40", "--", "/games/recomp", "--play"]);
        assert_eq!(env.get("MANGOHUD").map(String::as_str), Some("1"));

        // Inside SteamOS Game Mode (already running under Gamescope): do not nest gamescope
        let mut env_nested = HashMap::new();
        let (prog_nested, args_nested) = apply_linux_game_options(
            PathBuf::from("/games/recomp"),
            vec!["--play".into()],
            &mut env_nested,
            Some(&opts),
            Some(PathBuf::from("/usr/bin/gamescope")),
            true,
        );
        assert_eq!(prog_nested, PathBuf::from("/games/recomp"));
        assert_eq!(args_nested, vec!["--play"]);
        assert_eq!(env_nested.get("MANGOHUD").map(String::as_str), Some("1"));
    }
}
