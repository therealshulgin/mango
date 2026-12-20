//! Starting a game and following it until it ends.

#[cfg(windows)]
mod at_once;
#[cfg(windows)]
mod elevated;
#[cfg(windows)]
mod heir;
pub mod its_screen;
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

pub struct AppState {
    pub config: Mutex<crate::models::MangoConfig>,
    pub library: Mutex<Vec<GameEntry>>,
    pub running: Arc<Mutex<HashMap<String, RunningProcess>>>,
}

fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    /// What the player does to their library: on the disk, then in memory. Refused there, it has not
    /// happened: it showed nowhere, and came out with the next change that was saved (FIC-11).
    pub fn change_library<T>(
        &self,
        change: impl FnOnce(&mut Vec<GameEntry>) -> Result<T, String>,
    ) -> Result<(T, Vec<GameEntry>), String> {
        let mut library = lock_recover(&self.library);
        let mut next = library.clone();
        let done = change(&mut next)?;
        save_library(&next)?;
        *library = next.clone();
        Ok((done, next))
    }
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
    /// Snapshot of Linux/Proton settings from `state.config` (avoids re-reading `config.json` from disk).
    #[cfg_attr(windows, allow(dead_code))]
    pub use_proton: bool,
    #[cfg_attr(windows, allow(dead_code))]
    pub proton_path: Option<String>,
    #[cfg_attr(windows, allow(dead_code))]
    pub linux_game_options: Option<crate::models::LinuxGameOptions>,
    /// Optional one-shot MangoHud override on Linux / Steam Deck.
    #[cfg_attr(windows, allow(dead_code))]
    pub mangohud_override: Option<bool>,
    /// Temporary Switch session restore snapshot (`disable_mods` and/or `switch_docked`) to replay
    /// when the session exits or fails to start.
    pub restore_switch_addons: Option<crate::emulation::SwitchSessionRestore>,
    /// Trusted Mango-generated environment variables (e.g. Vulkan layer injection for DLSS 5).
    /// Applied after `game.launch_env` filtering without weakening untrusted manifest env guards.
    pub trusted_env: HashMap<String, String>,
    /// Temporary DLSS 5 staging restore snapshot to clean up and preserve user edits on exit.
    pub restore_dlss5: Option<crate::enhancements::Dlss5SessionRestore>,
    /// Said to the player as the game starts, as a coded message (DLSS 5 not applied, and why)
    pub note: Option<String>,
    /// Where an emulated game was taken out of its archive: the next start may clear it once this one is over
    pub unpacked: Option<PathBuf>,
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

/// Windows starts no program whose path is longer than this, with what ends it, nor any in a folder whose path is: it
/// answered "invalid folder name", or that the path is nowhere (REC-14).
fn too_long(exe: &Path, folder: &Path) -> bool {
    const MAX_PATH: usize = 260;
    let letters = |path: &Path| path.to_string_lossy().encode_utf16().count();
    cfg!(windows) && (letters(folder) + 2 > MAX_PATH || letters(exe) + 1 > MAX_PATH)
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
            // A program that takes nothing but its ROM ends at once on anything else
            .filter(|item| !item.setup.as_deref().and_then(crate::recomp_setup::Setup::named).is_some_and(|setup| setup.takes_only_its_rom()))
            .map(|item| item.play_args)
            .unwrap_or_default(),
    }
}

/// The arguments that start a game past its project's own screen: its ROM, which an early Linux
/// build and the NES recomps know as the first one, what the player typed, then `direct`. What the
/// player typed already (`--game bt`, `--game=bt`) is not said twice. On a disc, what they typed comes
/// last, for a program that reads an option twice to end on theirs (REC-04).
pub fn past_its_screen(typed: Vec<String>, rom: Option<String>, direct: Vec<String>, on_disc: bool) -> Vec<String> {
    let is_rom = |arg: &String| [".sfc", ".smc", ".nes"].iter().any(|ext| arg.to_lowercase().ends_with(ext));
    let rom = rom.filter(|_| !typed.iter().any(is_rom));
    let says = |first: &String| typed.iter().any(|arg| arg.strip_prefix(first.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('=')));
    let direct = if direct.first().is_some_and(says) { Vec::new() } else { direct };
    let (first, last) = if on_disc { (direct, typed) } else { (typed, direct) };
    rom.into_iter().chain(first).chain(last).collect()
}

/// Applies per-game Linux / Steam Deck launch options (`MANGOHUD=1`/`0`, optional `gamescope -r <fps>`
/// wrapper when not already running inside Gamescope). When Gamescope wraps AND MangoHud is enabled,
/// `MANGOHUD=1` is passed via `/usr/bin/env` AFTER `--` so MangoHud hooks the game rather than the
/// Gamescope compositor process itself.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn apply_linux_game_options(
    program: PathBuf,
    args: Vec<String>,
    env: &mut HashMap<String, String>,
    opts: Option<&crate::models::LinuxGameOptions>,
    mangohud_override: Option<bool>,
    gamescope_bin: Option<PathBuf>,
    already_in_gamescope: bool,
) -> (PathBuf, Vec<String>) {
    let want_mangohud = match mangohud_override {
        Some(false) => {
            // Explicitly disable ambient MANGOHUD=1 inherited from SteamOS / user session
            env.insert("MANGOHUD".into(), "0".into());
            false
        }
        Some(true) => true,
        None => opts.is_some_and(|o| o.mangohud),
    };

    let prog_is_gamescope = program
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "gamescope");

    if let Some(fps) = opts
        .and_then(|o| o.gamescope_fps)
        .filter(|&f| (15..=240).contains(&f))
    {
        if !already_in_gamescope && !prog_is_gamescope {
            if let Some(gs) = gamescope_bin {
                let mut wrapped = vec!["-r".to_string(), fps.to_string(), "--".to_string()];
                if want_mangohud {
                    wrapped.push("/usr/bin/env".to_string());
                    wrapped.push("MANGOHUD=1".to_string());
                    // `env` takes any word holding a `=` for a variable: a program whose path holds one did not
                    // start, its first argument did in its place. A shell starts it
                    if program.to_string_lossy().contains('=') {
                        wrapped.extend(["/bin/sh", "-c", "exec \"$0\" \"$@\""].map(String::from));
                    }
                }
                wrapped.push(program.to_string_lossy().into_owned());
                wrapped.extend(args);
                return (gs, wrapped);
            }
        }
    }

    if want_mangohud {
        env.insert("MANGOHUD".into(), "1".into());
    }
    (program, args)
}

#[cfg(not(windows))]
fn find_gamescope_bin() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path_var = std::env::var_os("PATH")?;
    let appdir = std::env::var_os("APPDIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    for dir in std::env::split_paths(&path_var) {
        if !dir.is_absolute() {
            continue;
        }
        if let Some(ref ad) = appdir {
            if dir.starts_with(ad) {
                continue;
            }
        }
        let cand = dir.join("gamescope");
        if let Ok(meta) = std::fs::metadata(&cand) {
            if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
                return Some(cand);
            }
        }
    }
    None
}

/// Starts the game's program: it, its number, and whether Windows asked for an administrator.
async fn start(game: &GameEntry, how: &Start) -> Result<(Child, u32, bool), String> {
    let exe_path = Path::new(&game.exe_path);
    let work_dir = how.folder.as_deref().unwrap_or_else(|| resolve_working_directory(exe_path, game));
    if too_long(exe_path, work_dir) {
        return Err(format!("PATH_TOO_LONG|{}", work_dir.display()));
    }
    let safe_game_env: HashMap<String, String> = game
        .launch_env
        .iter()
        .filter(|(k, _)| crate::guards::is_safe_game_env_key(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    #[cfg(not(windows))]
    let (mut cmd, launched_prog) = {
        let (base_prog, base_args, mut env_map) = if how.use_proton && proton::is_windows_pe(exe_path) {
            let protons = proton::detect_protons();
            let runtime = proton::pick_runtime(how.proton_path.as_deref(), &protons)
                .ok_or_else(|| "EMU_ENGINE_FAILED|Proton".to_string())?;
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
            how.linux_game_options.as_ref(),
            how.mangohud_override,
            find_gamescope_bin(),
            system::in_gamescope(),
        );
        env_map.extend(how.trusted_env.iter().map(|(k, v)| (k.clone(), v.clone())));
        let mut c = Command::new(&final_prog);
        system::own_env(c.as_std_mut());
        c.current_dir(work_dir).args(&final_args).envs(&env_map);
        (c, final_prog)
    };
    #[cfg(windows)]
    let merged_win_env: HashMap<String, String> = {
        let mut env = safe_game_env.clone();
        env.extend(how.trusted_env.iter().map(|(k, v)| (k.clone(), v.clone())));
        env
    };
    #[cfg(windows)]
    let mut cmd = {
        system::let_run(exe_path);
        let mut c = Command::new(exe_path);
        system::own_env(c.as_std_mut());
        c.current_dir(work_dir).args(&game.launch_args).envs(&merged_win_env);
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
            // Windows Vulkan Loader ignores explicit VK_ADD_LAYER_PATH on elevated processes, so
            // avoid forwarding trusted_env (or DISABLE_VK_LAYER_reshade_1 alone) across UAC.
            let (child, pid) =
                elevated::spawn_elevated(exe_path, work_dir, &game.launch_args, &safe_game_env).await?;
            Ok((child, pid, true))
        }
        Err(e) => {
            #[cfg(not(windows))]
            if let Some(why) = output::not_started(&launched_prog, &e) {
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
    // Capture temporary session restores immediately so ANY early return (EXE_NOT_FOUND,
    // ALREADY_RUNNING, or spawn error) replays cleanups instead of leaving mutated files behind.
    let restore_addons = how.restore_switch_addons.clone();
    let restore_dlss5 = how.restore_dlss5.clone();
    let mut note = how.note.clone();
    let unpacked_place = how.unpacked.clone();
    let exe_path = Path::new(&game.exe_path);
    if !exe_path.is_file() {
        if let Some(snap) = restore_addons {
            crate::emulation::restore_switch_session(snap).await;
        }
        if let Some(snap) = restore_dlss5 {
            crate::enhancements::restore_dlss5_session(snap).await;
        }
        return Err(format!("EXE_NOT_FOUND|{}", game.exe_path));
    }
    let state = app.state::<AppState>();
    let maybe_reservation = {
        let mut running = lock_recover(&state.running);
        if running.contains_key(&game.id) {
            None
        } else {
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
            Some(LaunchReservation {
                running: Arc::clone(&state.running),
                game_id: game.id.clone(),
                committed: false,
            })
        }
    };
    let Some(mut reservation) = maybe_reservation else {
        if let Some(snap) = restore_addons {
            crate::emulation::restore_switch_session(snap).await;
        }
        if let Some(snap) = restore_dlss5 {
            crate::enhancements::restore_dlss5_session(snap).await;
        }
        return Err("ALREADY_RUNNING".into());
    };

    let (mut child, pid, elevated) = match start(&game, &how).await {
        Ok(res) => res,
        Err(e) => {
            if let Some(snap) = restore_addons {
                crate::emulation::restore_switch_session(snap).await;
            }
            if let Some(snap) = restore_dlss5 {
                crate::enhancements::restore_dlss5_session(snap).await;
            }
            return Err(e);
        }
    };
    // Windows does not hand the layers to a program run as administrator: DLSS 5 does not run there (G-8)
    if elevated && restore_dlss5.is_some() {
        note = Some("DLSS5_ADMINISTRATOR".into());
    }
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
            note: note.clone(),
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
        #[cfg(windows)]
        let status = if restore_dlss5.is_some() {
            let running = Arc::clone(&app_clone.state::<AppState>().running);
            let ended_by_mango = || {
                if let Some(r) = lock_recover(&running).get_mut(&gid) {
                    r.asked_to_close.get_or_insert_with(Instant::now);
                }
            };
            stop::until_over(&mut child, pid, ended_by_mango).await
        } else {
            child.wait().await
        };
        #[cfg(not(windows))]
        let status = child.wait().await;
        let state = app_clone.state::<AppState>();
        // A launcher may be over while its game starts
        #[cfg(windows)]
        let mut last = None;
        #[cfg(windows)]
        if let Some(ended) = held.filter(|_| !crate::emulation::library::is_emulated(&game)) {
            let lived = lock_recover(&state.running).get(&gid).map(|r| r.started_at.elapsed()).unwrap_or_default();
            // Added by its program alone, long ago, a game may have no folder noted
            let folder = crate::scanner::game_folder(&game.install_dir, &game.exe_path);
            let folders = [folder.as_path(), Path::new(&game.data_dir)];
            last = heir::follow(ended, lived, &folders, |heir| {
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
        // On Linux, if a wrapper (Gamescope/script/Proton) exited slightly ahead of its child
        // game flushing saves, wait briefly while descendants in its process group are still alive.
        #[cfg(not(windows))]
        if pid > 1 {
            for _ in 0..30 {
                if !crate::close::has_descendants(pid) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
        // Reserve `BUSY_GAMES` in canonical order (`__engine__:<eng>` FIRST, then `game_id`) while
        // `gid` is still in `state.running` so auto-sync and Switch restore never race a relaunch.
        let eng_key = crate::guards::engine_op_key(&game);
        let mut _sync_engine_guard = None;
        let mut _sync_game_guard = None;
        for _ in 0..10 {
            if _sync_engine_guard.is_none() {
                if let Some(ref k) = eng_key {
                    _sync_engine_guard = crate::guards::acquire_game_op(k).ok();
                }
            }
            if _sync_game_guard.is_none() && (eng_key.is_none() || _sync_engine_guard.is_some()) {
                _sync_game_guard = crate::guards::acquire_game_op(&gid).ok();
            }
            if _sync_game_guard.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        // Over before Mango says so: the next start finds it free to clear
        if let Some(place) = &unpacked_place {
            crate::emulation::unpacked::ended(place);
        }
        let ended = lock_recover(&state.running).remove(&gid);
        let played = ended.as_ref().map(|r| r.started_at.elapsed()).unwrap_or_default();
        let elapsed = played.as_secs();
        #[cfg(windows)]
        let error = ended.and_then(|r| {
            let (code, lived) = last.unwrap_or_else(|| (status.as_ref().ok().and_then(|s| s.code()), played));
            r.failed.or_else(|| at_once::failure(&game, code, lived, r.asked_to_close.is_some()))
        });
        #[cfg(not(windows))]
        let error = ended
            .filter(|r| r.asked_to_close.is_none())
            .and_then(|_| output::failure(&gid, &status, played));

        let (total_playtime, last_played, current_name) = {
            let mut lib = lock_recover(&state.library);
            let mut pt = 0u64;
            let mut lp = None;
            let mut name = game.name.clone();
            if let Some(entry) = lib.iter_mut().find(|g| g.id == gid) {
                entry.playtime_seconds = entry.playtime_seconds.saturating_add(elapsed);
                pt = entry.playtime_seconds;
                lp = entry.last_played.clone();
                name = entry.name.clone();
            }
            let _ = save_library(&lib);
            (pt, lp, name)
        };
        // Counted: the note of its last minute goes at once. Mango closed while the saves are sent or
        // the emulator's settings put back, the note stayed and was counted again at the next start
        played::done(noting, &gid).await;
        if elapsed >= 10 {
            let ended_iso = Utc::now().to_rfc3339();
            let s_gid = gid.clone();
            let s_name = current_name;
            let s_plat = game.platform.clone();
            let s_start = started_iso.clone();
            let _ = tokio::task::spawn_blocking(move || {
                crate::sessions::record_session(&s_gid, &s_name, &s_plat, &s_start, &ended_iso, elapsed);
            })
            .await;
        }

        // The files DLSS 5 had laid out, then the game is over for the player: its settings are put back behind,
        // under ENGINE_LOCK, which another emulator being installed may hold for minutes (G-12). Its emulator
        // stays taken until then
        if let Some(snap) = restore_dlss5 {
            crate::enhancements::restore_dlss5_session(snap).await;
        }
        // Said as it started, behind the game: said again now that Mango is seen (G-10)
        if let Some(note) = note.as_deref().filter(|_| crate::backstage::is_unseen()) {
            crate::backstage::leave_note(note);
        }
        let _ = app_clone.emit(
            "game-status",
            GameStatusEvent {
                game_id: gid,
                running: false,
                playtime_seconds: total_playtime,
                last_played,
                error: error.clone(),
                note: note.filter(|_| error.is_none()),
            },
        );
        if let Some(snap) = restore_addons {
            crate::emulation::restore_switch_session(snap).await;
        }
        drop(_sync_engine_guard);
        crate::emulation::apply_waiting_settings(&app_clone).await;

        // Then the saves to the shared folder, when the player asked for it: shown ended first, the game
        // no longer looks on for the 20 s a NAS turned off takes to answer. It stays busy until they are
        // sent, and Mango without its window leaves after them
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
        drop(_sync_game_guard);

        let failed = error.is_some();
        match error {
            Some(error) if crate::backstage::is_unseen() => crate::backstage::tell(&app_clone, error),
            _ => crate::backstage::leave_with_the_last(&app_clone),
        }

        // Avoid stealing focus back from a real game window if `exe_path` was a fast-exiting bootstrapper.
        // A game that never started has none, and why it did not is said in Mango's window
        if minimize && (elapsed >= 5 || failed) {
            if let Some(win) = app_clone.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
    });

    Ok(())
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

    #[cfg(windows)]
    #[test]
    fn a_folder_too_deep_for_windows_is_told_before_it_refuses() {
        let deep = |length: usize| PathBuf::from(format!("C:\\{}", "a".repeat(length - 3)));
        let program = |length: usize, name: &str| too_long(&deep(length).join(name), &deep(length));
        // 259 letters for the program, 260, then a folder of 259
        assert_eq!([program(250, "game.exe"), program(251, "game.exe"), program(259, "g")], [false, cfg!(windows), cfg!(windows)]);
    }

    #[test]
    fn a_rom_comes_first_and_nothing_is_said_twice() {
        let list = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let told = |typed: &[&str], rom: Option<&str>, direct: &[&str]| {
            past_its_screen(list(typed), rom.map(String::from), list(direct), false)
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
        assert_eq!(told(&["--game=bk"], None, &["--game", "bt"]), ["--game=bk"]);
        // A disc, named first by the catalog, is told to a player who typed the rest
        assert_eq!(told(&["--play"], None, &["--disc=1.iso", "--play"]), ["--play", "--disc=1.iso", "--play"]);
        // And what they typed has the last word
        let (typed, direct) = (list(&["--cvar", "video.enableFullscreen=false"]), list(&["--dvd", "1.iso", "--cvar", "video.enableFullscreen=true"]));
        let said = past_its_screen(typed, None, direct, true);
        assert_eq!(said.join(" "), "--dvd 1.iso --cvar video.enableFullscreen=true --cvar video.enableFullscreen=false");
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
            None,
            Some(PathBuf::from("/usr/bin/gamescope")),
            false,
        );
        assert_eq!(prog, PathBuf::from("/usr/bin/gamescope"));
        assert_eq!(
            args,
            vec!["-r", "40", "--", "/usr/bin/env", "MANGOHUD=1", "/games/recomp", "--play"]
        );
        assert!(
            !env.contains_key("MANGOHUD"),
            "MANGOHUD must not be injected into gamescope's own environment"
        );

        // Inside SteamOS Game Mode (already running under Gamescope): do not nest gamescope
        let mut env_nested = HashMap::new();
        let (prog_nested, args_nested) = apply_linux_game_options(
            PathBuf::from("/games/recomp"),
            vec!["--play".into()],
            &mut env_nested,
            Some(&opts),
            None,
            Some(PathBuf::from("/usr/bin/gamescope")),
            true,
        );
        assert_eq!(prog_nested, PathBuf::from("/games/recomp"));
        assert_eq!(args_nested, vec!["--play"]);
        assert_eq!(env_nested.get("MANGOHUD").map(String::as_str), Some("1"));
    }

    /// Started through Gamescope with MangoHud, by `env`: a folder named "Zelda=OoT" is no variable.
    #[cfg(not(windows))]
    #[test]
    fn a_program_whose_path_holds_an_equals_sign_starts_under_gamescope_and_mangohud() {
        let root = std::env::temp_dir().join(format!("mango-env-{}", uuid::Uuid::new_v4()));
        let dir = root.join("Zelda=OoT");
        std::fs::create_dir_all(&dir).unwrap();
        let (game, said) = (dir.join("game"), dir.join("said"));
        std::fs::write(&game, format!("#!/bin/sh\necho \"$MANGOHUD $*\" > '{}'\n", said.display())).unwrap();
        crate::system::let_run(&game);
        // Written here: the time it is let go
        std::thread::sleep(std::time::Duration::from_millis(200));
        let opts = crate::models::LinuxGameOptions { mangohud: true, gamescope_fps: Some(40) };
        let gamescope = Some(PathBuf::from("/usr/bin/gamescope"));
        let (_, args) = apply_linux_game_options(game, vec!["--play".into()], &mut HashMap::new(), Some(&opts), None, gamescope, false);
        // What Gamescope starts, after its own options
        let after = args.iter().position(|arg| arg == "--").unwrap() + 1;
        let status = std::process::Command::new(&args[after]).args(&args[after + 1..]).status().unwrap();
        let told = std::fs::read_to_string(&said).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&root);
        assert!(status.success() && told.trim() == "1 --play", "{status} {told:?}: {:?}", &args[after..]);
    }

    #[test]
    fn linux_options_isolate_mangohud_from_gamescope_honor_false_override_and_validate_discs() {
        let opts_on = crate::models::LinuxGameOptions {
            mangohud: true,
            gamescope_fps: Some(60),
        };

        // Explicit mangohud_override=Some(false) forces MANGOHUD=0 even when per-game mangohud=true
        let mut env_off = HashMap::new();
        let (prog_off, args_off) = apply_linux_game_options(
            PathBuf::from("/games/recomp"),
            vec!["--play".into()],
            &mut env_off,
            Some(&opts_on),
            Some(false),
            Some(PathBuf::from("/usr/bin/gamescope")),
            false,
        );
        assert_eq!(prog_off, PathBuf::from("/usr/bin/gamescope"));
        assert_eq!(args_off, vec!["-r", "60", "--", "/games/recomp", "--play"]);
        assert_eq!(env_off.get("MANGOHUD").map(String::as_str), Some("0"));

        // Program already named `gamescope` is never double-wrapped
        let mut env_gs = HashMap::new();
        let (prog_gs, args_gs) = apply_linux_game_options(
            PathBuf::from("/usr/bin/gamescope"),
            vec!["--".into(), "/games/recomp".into()],
            &mut env_gs,
            Some(&opts_on),
            None,
            Some(PathBuf::from("/usr/bin/gamescope")),
            false,
        );
        assert_eq!(prog_gs, PathBuf::from("/usr/bin/gamescope"));
        assert_eq!(args_gs, vec!["--", "/games/recomp"]);
        assert_eq!(env_gs.get("MANGOHUD").map(String::as_str), Some("1"));
    }
}
