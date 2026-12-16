//! Emulation in Mango: one engine per console, driven without ever showing itself.
//!
//! The rule: a console enters Mango only if a mature emulator can be driven
//! invisibly. The game starts in one click, straight in full screen; the controllers work
//! without setup, Switch ones included; quitting the game hands back to Mango. Engines are
//! downloaded on demand from their official releases and never bundled with Mango:
//! Lichii (GPL-3.0-or-later, Switch 2), Eden (GPL-3.0-or-later, Switch), Cemu (MPL-2.0, Wii U),
//! Dolphin (GPL-2.0-or-later, Wii & GameCube), gopher64 (GPL-3.0, N64), and ares (ISC, SNES).
//! On Linux / Steam Deck, Mango supports Switch 2, Switch, Wii U, Wii, GameCube, and N64
//! (ares currently publishes Windows builds only).

pub mod ares;
pub mod cache;
pub mod cemu;
pub mod controllers;
pub mod dolphin;
pub mod eden;
pub mod engine;
pub mod gopher64;
#[cfg(windows)]
mod hid;
pub mod library;
pub mod lichii;
pub mod linux_engines;
#[cfg(all(test, windows))]
mod live_verify_tests;
#[cfg(windows)]
pub mod quit_combo;
pub mod rom;
pub mod sdl;
pub mod snes;
pub mod switch_ini;
mod unpacked;
#[cfg(windows)]
pub mod vcredist;
#[cfg(windows)]
pub mod watch;

use crate::config::write_atomic;
use crate::models::{EmulatorStatus, GameEntry, GlobalGraphicsConfig, MangoConfig};
use serde_json::Value;
use std::path::Path;
use tauri::{AppHandle, Manager};

/// One engine operation at a time: installing it, or getting it ready for a game.
pub(crate) static ENGINE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Crash-safe snapshot of temporary Switch session mutations (`disable_mods` and/or one-shot
/// `switch_docked` override) persisted to disk before modifying `qt-config.ini` so a crash or
/// sudden power loss never leaves mods disabled or docked mode altered permanently.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SwitchSessionRestore {
    pub ini_path: std::path::PathBuf,
    pub title_id: Option<u64>,
    pub previous_disabled: Option<Vec<String>>,
    pub previous_docked: Option<String>,
}

pub(crate) fn pending_switch_restore_path() -> std::path::PathBuf {
    crate::config::app_data_dir().join("pending-switch-addons-restore.json")
}

/// Applies `restore` back onto its `qt-config.ini` using safe read-modify-write (`load_for_write`).
pub fn apply_switch_restore(restore: &SwitchSessionRestore) -> Result<(), String> {
    let mut ini = switch_ini::QtIni::load_for_write(&restore.ini_path)?;
    if let (Some(tid), Some(prev)) = (restore.title_id, &restore.previous_disabled) {
        switch_ini::set_disabled_addons_for_title(&mut ini, tid, prev.clone());
    }
    if let Some(docked) = &restore.previous_docked {
        ini.set_global("System", "use_docked_mode", docked);
    }
    write_atomic(&restore.ini_path, ini.render().as_bytes())
}

/// Replays and deletes any pending Switch session restore journal left behind by an abrupt crash.
pub fn replay_pending_switch_restore_at(journal_path: &Path) {
    let Ok(bytes) = std::fs::read(journal_path) else {
        return;
    };
    match serde_json::from_slice::<SwitchSessionRestore>(&bytes) {
        Ok(restore) => {
            if apply_switch_restore(&restore).is_ok() {
                let _ = std::fs::remove_file(journal_path);
            }
        }
        Err(_) => {
            let _ = std::fs::remove_file(journal_path);
        }
    }
}

pub fn replay_pending_switch_restore() {
    replay_pending_switch_restore_at(&pending_switch_restore_path());
}

/// Restores a Switch session snapshot under `ENGINE_LOCK` on a blocking thread and clears the journal.
pub async fn restore_switch_session(restore: SwitchSessionRestore) {
    let _engine = ENGINE_LOCK.lock().await;
    let journal = pending_switch_restore_path();
    let _ = tokio::task::spawn_blocking(move || {
        if apply_switch_restore(&restore).is_ok() {
            let _ = std::fs::remove_file(&journal);
        }
    })
    .await;
}

/// Sanitizes per-game emulator setting overrides: accepts only a flat JSON object of at most 64
/// scalar entries (`bool`, `number`, or short `string` <= 128 chars) and ALWAYS strips `custom_exe`
/// so per-game overrides (and imported portable profiles) can never redirect executables or keys.
pub fn sanitize_emulator_overrides(raw: Option<Value>) -> Option<Value> {
    let map = raw?.as_object()?.clone();
    let mut clean = serde_json::Map::new();
    for (k, v) in map {
        if clean.len() >= 64 {
            break;
        }
        if k.is_empty()
            || k.len() > 64
            || k.eq_ignore_ascii_case("custom_exe")
            || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        let ok_val = match &v {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(s) => s.len() <= 128 && !s.chars().any(|c| c.is_control()),
            _ => false,
        };
        if ok_val {
            clean.insert(k, v);
        }
    }
    if clean.is_empty() {
        None
    } else {
        Some(Value::Object(clean))
    }
}

/// The engine Mango installs or drives for a console it emulates.
pub fn engine_for(console: &str) -> Option<&'static engine::EnginePin> {
    match console {
        library::PLATFORM => Some(&engine::GOPHER64),
        "SNES" if cfg!(windows) => Some(&engine::ARES),
        "GameCube" | "Wii" => Some(&engine::DOLPHIN),
        "Wii U" => Some(&engine::CEMU),
        "Switch" => Some(&engine::EDEN),
        "Switch 2" => Some(&engine::LICHII),
        _ => None,
    }
}

/// Live status of every supported emulator on this platform (installed, version, keys/firmware).
pub fn list_emulator_statuses() -> Vec<EmulatorStatus> {
    let cfg = crate::config::load_config();
    let mut out = Vec::new();
    for console in library::CONSOLES {
        let Some(pin) = engine_for(console.platform) else {
            continue;
        };
        let dir = engine::engine_dir(pin);
        let custom = match console.platform {
            "Switch 2" => engine::resolve_custom_exe(cfg.emulator_settings.lichii.custom_exe.as_deref()),
            "Switch" => engine::resolve_custom_exe(cfg.emulator_settings.eden.custom_exe.as_deref()),
            _ => None,
        };
        #[cfg(windows)]
        let (installed, version) = {
            let inst = custom.is_some() || engine::is_installed(pin);
            let ver = if custom.is_some() {
                "custom".to_string()
            } else {
                engine::installed_version(pin)
            };
            (inst, ver)
        };
        #[cfg(not(windows))]
        let (installed, version) = if console.platform == library::PLATFORM {
            (engine::is_installed(pin), engine::installed_version(pin))
        } else {
            let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
            match linux_engines::detect_linux_engine(
                console.platform,
                custom.as_deref(),
                managed.as_deref(),
            ) {
                Some(linux_engines::LinuxEngineCommand::Flatpak { .. }) => (true, "Flatpak".to_string()),
                Some(linux_engines::LinuxEngineCommand::Binary(_)) if custom.is_some() => {
                    (true, "custom".to_string())
                }
                Some(linux_engines::LinuxEngineCommand::Binary(_)) if managed.is_some() => {
                    (true, engine::installed_version(pin))
                }
                Some(linux_engines::LinuxEngineCommand::Binary(_)) => (true, "system".to_string()),
                None => (false, engine::installed_version(pin)),
            }
        };
        let (has_keys, has_firmware, keys_dir, firmware_dir, firmware_count, cfg_path) =
            match console.platform {
                "Switch 2" => {
                    let u = switch_user_dir("Switch 2", custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        switch_config_path("Switch 2", custom.as_deref(), &dir),
                    )
                }
                "Switch" => {
                    let u = switch_user_dir("Switch", custom.as_deref(), &dir);
                    (
                        Some(switch_ini::has_keys(&u)),
                        Some(switch_ini::has_firmware(&u)),
                        Some(switch_ini::keys_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_dir(&u).to_string_lossy().into_owned()),
                        Some(switch_ini::firmware_count(&u)),
                        switch_config_path("Switch", custom.as_deref(), &dir),
                    )
                }
                "Wii U" => {
                    let is_flatpak = version == "Flatpak";
                    let (cemu_cfg_dir, _) = cemu::config_and_data_dirs(&dir, is_flatpak);
                    (None, None, None, None, None, cemu_cfg_dir.join("settings.xml"))
                }
                "GameCube" | "Wii" => (
                    None,
                    None,
                    None,
                    None,
                    None,
                    dolphin::user_dir(&dir).join("Config").join("Dolphin.ini"),
                ),
                "N64" => (None, None, None, None, None, engine::config_path(pin)),
                "SNES" => (None, None, None, None, None, ares::settings_path(&dir)),
                _ => (None, None, None, None, None, dir),
            };
        out.push(EmulatorStatus {
            console: console.platform.to_string(),
            engine_id: pin.id.to_string(),
            engine_name: pin.name.to_string(),
            version,
            installed,
            has_keys,
            has_firmware,
            keys_dir,
            firmware_dir,
            firmware_count,
            custom_exe: custom.map(|p| p.to_string_lossy().into_owned()),
            config_path: cfg_path.to_string_lossy().into_owned(),
        });
    }
    out
}

fn is_appimage_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
}

fn is_system_bin_dir(dir: &Path) -> bool {
    #[cfg(not(windows))]
    {
        let s = dir.to_string_lossy();
        ["/usr", "/bin", "/sbin", "/opt", "/snap", "/nix"]
            .iter()
            .any(|p| s == *p || s.starts_with(&format!("{p}/")))
    }
    #[cfg(windows)]
    {
        let _ = dir;
        false
    }
}

fn switch_app_name(console: &str) -> &'static str {
    if console == "Switch 2" {
        "lichii"
    } else {
        "eden"
    }
}

/// Unified Switch `user/` resolver for Lichii & Eden:
/// - For a local writable non-AppImage `custom_exe`, targets `<custom_dir>/user` (even before the
///   folder is created) so portable mode activates on first run and matches `scan_with_roms`.
/// Resolves Cemu's `(config_dir, data_dir)` on the active OS (portable on Windows, XDG or Flatpak on Linux).
pub fn cemu_dirs() -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = engine::engine_dir(&engine::CEMU);
    #[cfg(windows)]
    {
        cemu::config_and_data_dirs(&dir, false)
    }
    #[cfg(not(windows))]
    {
        let is_flatpak = matches!(
            linux_engines::detect_linux_engine(library::WIIU.platform, None, None),
            Some(linux_engines::LinuxEngineCommand::Flatpak { .. })
        );
        cemu::config_and_data_dirs(&dir, is_flatpak)
    }
}

/// - For an AppImage or read-only Linux system binary (`/usr/bin/eden`), targets the real XDG
///   application data directory instead of an unused `engines/*/user`.
/// - Otherwise uses Mango's managed `<engine_dir>/user`.
pub(crate) fn switch_user_dir(
    console: &str,
    custom_exe: Option<&Path>,
    engine_dir: &Path,
) -> std::path::PathBuf {
    let app_name = switch_app_name(console);
    if let Some(exe) = custom_exe {
        if let Some(custom_dir) = exe.parent().filter(|p| !p.as_os_str().is_empty()) {
            let portable = custom_dir.join("user");
            if portable.is_dir() {
                return portable;
            }
            if !is_appimage_path(exe)
                && !is_system_bin_dir(custom_dir)
                && std::fs::metadata(custom_dir).is_ok_and(|m| m.is_dir() && !m.permissions().readonly())
            {
                return portable;
            }
        }
        return dirs::data_local_dir()
            .or_else(dirs::config_dir)
            .map(|d| d.join(app_name))
            .unwrap_or_else(|| engine_dir.join("user"));
    }
    #[cfg(not(windows))]
    {
        let pin = if console == "Switch 2" {
            &engine::LICHII
        } else {
            &engine::EDEN
        };
        let managed_exe = engine::is_installed(pin).then(|| engine::exe_path(pin));
        if managed_exe.is_none() {
            if let Some(linux_engines::LinuxEngineCommand::Binary(sys_exe)) =
                linux_engines::detect_linux_engine(console, None, None)
            {
                return switch_user_dir(console, Some(&sys_exe), engine_dir);
            }
        }
    }
    engine_dir.join("user")
}

/// Resolves the `qt-config.ini` path corresponding to `switch_user_dir`.
pub(crate) fn switch_config_path(
    console: &str,
    custom_exe: Option<&Path>,
    engine_dir: &Path,
) -> std::path::PathBuf {
    let user = switch_user_dir(console, custom_exe, engine_dir);
    if user.file_name().is_some_and(|n| n == "user") {
        return user.join("config").join("qt-config.ini");
    }
    let app_name = switch_app_name(console);
    dirs::config_dir()
        .map(|d| d.join(app_name).join("qt-config.ini"))
        .unwrap_or_else(|| user.join("config").join("qt-config.ini"))
}

/// Updates `exe_path`, `data_dir`, `saves_dir`, `mods_dir` and `logs_dir` on all emulated Switch 1 /
/// Switch 2 entries in `library` when `custom_exe` changes in emulator settings.
pub(crate) fn refresh_switch_library_paths(library: &mut [GameEntry], config: &MangoConfig) -> bool {
    let mut changed = false;
    for g in library.iter_mut() {
        if !library::is_emulated(g) {
            continue;
        }
        let (pin, custom_raw) = match g.platform.as_str() {
            "Switch 2" => (&engine::LICHII, config.emulator_settings.lichii.custom_exe.as_deref()),
            "Switch" => (&engine::EDEN, config.emulator_settings.eden.custom_exe.as_deref()),
            _ => continue,
        };
        let custom = engine::resolve_custom_exe(custom_raw);
        let dir = engine::engine_dir(pin);
        let user = switch_user_dir(&g.platform, custom.as_deref(), &dir);
        let next_exe = custom
            .unwrap_or_else(|| engine::exe_path(pin))
            .to_string_lossy()
            .into_owned();
        let next_data = user.to_string_lossy().into_owned();
        let next_saves = Some(
            user.join("nand")
                .join("user")
                .join("save")
                .join("0000000000000000")
                .to_string_lossy()
                .into_owned(),
        );
        let next_mods = g.rom.as_ref().and_then(|r| {
            let code = r.game_code.trim();
            (code.len() == 16 && code.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| user.join("load").join(code.to_ascii_uppercase()).to_string_lossy().into_owned())
        });
        let next_logs = Some(user.join("log").to_string_lossy().into_owned());
        if g.exe_path != next_exe
            || g.data_dir != next_data
            || g.saves_dir != next_saves
            || g.mods_dir != next_mods
            || g.logs_dir != next_logs
        {
            g.exe_path = next_exe;
            g.data_dir = next_data;
            g.saves_dir = next_saves;
            g.mods_dir = next_mods;
            g.logs_dir = next_logs;
            changed = true;
        }
    }
    changed
}

/// Persists Mango's emulator settings immediately to the on-disk config files of every installed
/// emulator (or one specific console), so settings take effect even outside a direct launch.
pub async fn apply_settings_to_installed(
    config: &MangoConfig,
    target_console: Option<&str>,
) -> Result<Vec<String>, String> {
    let _engine = ENGINE_LOCK.lock().await;
    let screen = Screen::default();
    let display = display_for(&config.global_graphics, screen.height);
    let language = match config.global_graphics.game_language.as_str() {
        "game" => config.language.as_str(),
        chosen => chosen,
    };
    let mut updated = Vec::new();
    let wants = |c: &str| target_console.is_none_or(|t| t == c);

    // Switch 2 (Lichii)
    if wants(library::SWITCH2.platform) {
        let custom = engine::resolve_custom_exe(config.emulator_settings.lichii.custom_exe.as_deref());
        let dir = engine::engine_dir(&engine::LICHII);
        if custom.is_some() || engine::is_installed(&engine::LICHII) || dir.is_dir() {
            let user = switch_user_dir(library::SWITCH2.platform, custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii");
            let cfg_file = switch_config_path(library::SWITCH2.platform, custom.as_deref(), &dir);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
            lichii::apply_to_ini(
                &mut ini,
                &config.emulator_settings.lichii,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH2.platform.to_string());
        }
    }

    // Switch 1 (Eden)
    if wants(library::SWITCH.platform) {
        let custom = engine::resolve_custom_exe(config.emulator_settings.eden.custom_exe.as_deref());
        let dir = engine::engine_dir(&engine::EDEN);
        if custom.is_some() || engine::is_installed(&engine::EDEN) || dir.is_dir() {
            let user = switch_user_dir(library::SWITCH.platform, custom.as_deref(), &dir);
            switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden");
            let cfg_file = switch_config_path(library::SWITCH.platform, custom.as_deref(), &dir);
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            let pads = probe_sdl_pads_if_available().await;
            let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
            eden::apply_to_ini(
                &mut ini,
                &config.emulator_settings.eden,
                &config.global_graphics,
                &config.language,
                &plugged,
                &pads,
            );
            switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
            write_atomic(&cfg_file, ini.render().as_bytes())?;
            updated.push(library::SWITCH.platform.to_string());
        }
    }

    // Wii U (Cemu)
    if wants(library::WIIU.platform) {
        let dir = engine::engine_dir(&engine::CEMU);
        #[cfg(windows)]
        let cemu_cfg_dir = engine::is_installed(&engine::CEMU).then(|| cemu::data_dir(&dir));
        #[cfg(not(windows))]
        let cemu_cfg_dir = linux_engines::detect_linux_engine("Wii U", None, None).map(|cmd| {
            let is_fp = matches!(cmd, linux_engines::LinuxEngineCommand::Flatpak { .. });
            cemu::config_and_data_dirs(&dir, is_fp).0
        });
        if let Some(cfg_dir) = cemu_cfg_dir {
            let settings_file = cfg_dir.join("settings.xml");
            let existing = cemu::read_settings_for_write(&settings_file)?;
            let xml = cemu::preserve_graphic_packs(
                cemu::settings_with_options(
                    &display,
                    &screen,
                    language,
                    &config.emulator_settings.cemu,
                    &config.global_graphics,
                ),
                existing.as_deref(),
            );
            write_atomic(&settings_file, xml.as_bytes())?;
            updated.push(library::WIIU.platform.to_string());
        }
    }

    // GameCube & Wii (Dolphin)
    if wants(library::GAMECUBE.platform) || wants(library::WII.platform) {
        let dir = engine::engine_dir(&engine::DOLPHIN);
        if engine::is_installed(&engine::DOLPHIN) || (cfg!(not(windows)) && dir.is_dir()) {
            let cfg_dir = dolphin::user_dir(&dir).join("Config");
            let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
            for (name, text) in dolphin::settings_with_options(
                &plugged,
                &display,
                &screen,
                language,
                &config.emulator_settings.dolphin,
                &config.global_graphics,
            ) {
                write_atomic(&cfg_dir.join(name), text.as_bytes())?;
            }
            if wants(library::GAMECUBE.platform) {
                updated.push(library::GAMECUBE.platform.to_string());
            }
            if wants(library::WII.platform) {
                updated.push(library::WII.platform.to_string());
            }
        }
    }

    // N64 (gopher64)
    if wants(library::N64.platform) && engine::is_installed(&engine::GOPHER64) {
        let cfg_file = engine::config_path(&engine::GOPHER64);
        if cfg_file.is_file() {
            let resolved = gopher64::resolve(&config.emulator_settings.gopher64, &display, 1);
            write_engine_config(&cfg_file, &resolved)?;
            updated.push(library::N64.platform.to_string());
        }
    }

    // SNES (ares)
    #[cfg(windows)]
    if wants(library::SNES.platform) && engine::is_installed(&engine::ARES) {
        let dir = engine::engine_dir(&engine::ARES);
        let pads = sdl::pads(&dir).await.unwrap_or_default();
        let saves = dir.join("saves");
        let settings = ares::settings_path(&dir);
        let text = ares::settings_with_options(&pads, &saves, &config.emulator_settings.ares, &display);
        write_atomic(&settings, text.as_bytes())?;
        updated.push(library::SNES.platform.to_string());
    }

    Ok(updated)
}

/// Probes SDL3 controllers when an engine directory holding `SDL3.dll` (such as ares) is present.
async fn probe_sdl_pads_if_available() -> Vec<sdl::Pad> {
    let ares_dir = engine::engine_dir(&engine::ARES);
    if ares_dir.join("SDL3.dll").is_file() {
        return sdl::pads(&ares_dir).await.unwrap_or_default();
    }
    Vec::new()
}

/// Why an emulated game that ended as soon as it started did: Dolphin leaves with an error when it
/// cannot read a disc, and shows nothing. Cemu asks, which `watch` sees, or crashes.
#[cfg(windows)]
pub fn failure(game: &GameEntry, code: Option<i32>) -> Option<String> {
    let telling = [library::GAMECUBE.platform, library::WII.platform, library::WIIU.platform];
    let pin = engine_for(&game.platform).filter(|_| telling.contains(&game.platform.as_str()))?;
    (code != Some(0)).then(|| format!("EMU_GAME_FAILED|{}", pin.name))
}

/// After Mango updated itself, the engines of the consoles emulated catch up with its pins, in the
/// background: a game then starts at once, with no download first.
pub async fn update_engines(app: &AppHandle, emulated: &[String]) {
    for console in emulated {
        let Some(pin) = engine_for(console) else {
            continue;
        };
        if engine::has_earlier(pin) {
            let progress = format!("engine-{}", pin.id);
            let _ = install_engine(app, &progress, pin.name, pin).await;
        }
    }
}

/// Installs the engine if it is missing, with progress shown under `game_id`.
pub async fn install_engine(app: &AppHandle, game_id: &str, title: &str, pin: &engine::EnginePin) -> Result<(), String> {
    let _engine = ENGINE_LOCK.lock().await;
    engine::ensure_installed(app, game_id, title, pin).await.map(|_| ())
}

/// The runtime an engine needs and Windows does not have: said before its first game, the player
/// installs it.
pub fn check_runtime(pin: &engine::EnginePin) -> Result<(), String> {
    #[cfg(windows)]
    if vcredist::is_missing(pin.vc_runtime) {
        return Err(format!("EMU_VCREDIST|{}", pin.name));
    }
    let _ = pin;
    Ok(())
}

/// How one emulated game is shown, from Mango's graphics settings (global, unless the game
/// keeps its own) and the screen it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    pub fullscreen: bool,
    pub widescreen: bool,
    pub vsync: bool,
    pub upscale: u8,
    /// The lines of the picture the player chose; none, and it follows the screen.
    pub height: Option<u32>,
}

pub fn display_for(graphics: &GlobalGraphicsConfig, screen_height: u32) -> Display {
    Display {
        // Borderless and exclusive full screen look the same here: gopher64 draws borderless
        fullscreen: graphics.display_mode != "windowed",
        // gopher64 only knows 4:3 and 16:9; the wider formats keep the original picture
        widescreen: graphics.aspect_ratio == "16:9",
        vsync: graphics.vsync != "off",
        upscale: match graphics.resolution.as_str() {
            "720p" => 2,
            "1080p" | "1440p" | "3440x1440" => 4,
            "2160p" | "5120x1440" => 8,
            _ => gopher64::upscale_for(screen_height),
        },
        height: match graphics.resolution.as_str() {
            "720p" => Some(720),
            "1080p" => Some(1080),
            "1440p" | "3440x1440" | "5120x1440" => Some(1440),
            "2160p" => Some(2160),
            _ => None,
        },
    }
}

/// The screen Mango is on, where its games open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Its rank as Qt programs count them: the main screen is 0, the others follow.
    pub rank: i32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// How much Windows enlarges what is drawn there: 2.5 for 250 %.
    pub scale: f64,
}

impl Default for Screen {
    fn default() -> Self {
        Screen { rank: 0, x: 0, y: 0, width: 1920, height: 1080, scale: 1.0 }
    }
}

fn screen_of(app: &AppHandle) -> Screen {
    let main = app.primary_monitor().ok().flatten();
    let its_own = app.get_webview_window("main").and_then(|window| window.current_monitor().ok().flatten());
    // Without a window, there for a game alone: the main one
    let Some(here) = its_own.or_else(|| main.clone()) else {
        return Screen::default();
    };
    let main = main.map(|m| *m.position());
    let mut others = app.available_monitors().unwrap_or_default();
    others.retain(|m| Some(*m.position()) != main);
    let rank = others.iter().position(|m| m.position() == here.position()).map_or(0, |i| i + 1);
    Screen {
        rank: rank as i32,
        x: here.position().x,
        y: here.position().y,
        width: here.size().width,
        height: here.size().height,
        scale: here.scale_factor(),
    }
}

/// Prepared emulator launch bundle ready for `launcher::launch_game_process`.
pub struct PreparedEmulation {
    pub game: GameEntry,
    pub restore_switch_addons: Option<SwitchSessionRestore>,
    pub trusted_env: std::collections::HashMap<String, String>,
    pub restore_dlss5: Option<crate::enhancements::Dlss5SessionRestore>,
}

/// Gets an emulated game ready: engine installed, controllers given to the players, settings
/// written, and optional Vulkan DLSS 5 enhancement staged cleanly for this session.
pub async fn prepare_launch(
    app: &AppHandle,
    mut game: GameEntry,
    config: &MangoConfig,
    other_emulated_running: bool,
    session: &crate::models::LaunchSessionOptions,
) -> Result<PreparedEmulation, String> {
    if !crate::artwork::is_safe_game_id(&game.id) {
        return Err("INVALID_GAME_ID".into());
    }
    let rom = game.rom.clone().ok_or("EMU_ROM_MISSING")?;
    if !Path::new(&rom.path).exists() {
        return Err(format!("EMU_ROM_MISSING|{}", rom.path));
    }
    if let Some(idx) = session.disc_index {
        let total_discs = 1 + rom.discs.len();
        if idx >= total_discs {
            return Err("INVALID_REQUEST".into());
        }
        if idx > 0 {
            let chosen = &rom.discs[idx - 1];
            if !Path::new(chosen).exists() {
                return Err(format!("EMU_ROM_MISSING|{chosen}"));
            }
        }
    }
    // A library brought from Windows may hold games of a console that nothing plays here
    let pin = engine_for(&game.platform).ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", game.platform))?;
    let _engine = ENGINE_LOCK.lock().await;
    let rom = unpacked::ready(app, &game, rom, other_emulated_running).await?;
    let defaults = GlobalGraphicsConfig::default();
    let graphics = if game.use_global_graphics {
        &config.global_graphics
    } else {
        &defaults
    };
    let screen = screen_of(app);
    let display = display_for(graphics, screen.height);
    let overrides = game.emulator_overrides.clone();
    if game.platform == library::SNES.platform {
        let ares_cfg = ares::effective_settings(&config.emulator_settings.ares, overrides.as_ref());
        let prepared = prepare_snes(app, game, &rom.path, &ares_cfg, &display).await?;
        return Ok(PreparedEmulation {
            game: prepared,
            restore_switch_addons: None,
            trusted_env: std::collections::HashMap::new(),
            restore_dlss5: None,
        });
    }
    let language = match graphics.game_language.as_str() {
        "game" => &config.language,
        chosen => chosen,
    };

    let (prepared_game, restore_switch_addons, dlss5_plan) =
        if game.platform == library::GAMECUBE.platform || game.platform == library::WII.platform {
            let dolphin_cfg =
                dolphin::effective_settings(&config.emulator_settings.dolphin, overrides.as_ref());
            let is_wii = game.platform == library::WII.platform;
            let g = prepare_dolphin(
                app,
                game,
                &rom,
                &display,
                &screen,
                language,
                &dolphin_cfg,
                graphics,
                is_wii,
                session.disc_index,
            )
            .await?;
            (g, None, ("dolphin", dolphin_cfg.dlss5, dolphin_cfg.backend == "vulkan"))
        } else if game.platform == library::WIIU.platform {
            let cemu_cfg = cemu::effective_settings(&config.emulator_settings.cemu, overrides.as_ref());
            let g = prepare_wiiu(app, game, &rom, &display, &screen, language, &cemu_cfg, graphics).await?;
            (g, None, ("cemu", cemu_cfg.dlss5, cemu_cfg.graphics_api == "vulkan"))
        } else if game.platform == library::SWITCH.platform {
            let mut eden_cfg = eden::effective_settings(&config.emulator_settings.eden, overrides.as_ref());
            let restore_docked = session
                .switch_docked
                .is_some()
                .then(|| if eden_cfg.docked_mode { "true".into() } else { "false".into() });
            if let Some(docked) = session.switch_docked {
                eden_cfg.docked_mode = docked;
            }
            let (g, restore) = prepare_switch(
                app,
                game,
                &rom,
                config,
                &eden_cfg,
                graphics,
                session.disable_mods,
                restore_docked,
            )
            .await?;
            (g, restore, ("eden", eden_cfg.dlss5, eden_cfg.backend == "vulkan"))
        } else if game.platform == library::SWITCH2.platform {
            let mut lichii_cfg =
                lichii::effective_settings(&config.emulator_settings.lichii, overrides.as_ref());
            let restore_docked = session
                .switch_docked
                .is_some()
                .then(|| if lichii_cfg.docked_mode { "true".into() } else { "false".into() });
            if let Some(docked) = session.switch_docked {
                lichii_cfg.docked_mode = docked;
            }
            let (g, restore) = prepare_switch2(
                app,
                game,
                &rom,
                config,
                &lichii_cfg,
                graphics,
                session.disable_mods,
                restore_docked,
            )
            .await?;
            (g, restore, ("lichii", lichii_cfg.dlss5, true))
        } else {
            let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;

            // The controllers plugged in now go to players 1 to 4
            let controllers = gopher64::list_controllers(&exe).await?;
            let plan = gopher64::port_plan(&controllers);
            for &(number, port) in &plan {
                gopher64::assign_controller(&exe, number, port).await?;
            }

            let g64_cfg = gopher64::effective_settings(&config.emulator_settings.gopher64, overrides.as_ref());
            let settings = gopher64::resolve(&g64_cfg, &display, plan.len());
            write_engine_config(&engine::config_path(pin), &settings)?;

            game.exe_path = exe.to_string_lossy().into_owned();
            game.launch_args = gopher64::launch_args(&rom.path, settings.fullscreen);
            game.launch_env.clear();
            (game, None, ("gopher64", g64_cfg.dlss5, true))
        };

    let (engine_id, dlss5_on, is_vulkan) = dlss5_plan;
    let exe_buf = std::path::PathBuf::from(&prepared_game.exe_path);
    let dlss5_res = tokio::task::spawn_blocking(move || {
        crate::enhancements::dlss5::prepare_for_launch(engine_id, &exe_buf, dlss5_on, is_vulkan)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);

    let (trusted_env, restore_dlss5) = match dlss5_res {
        Ok(pair) => pair,
        Err(err) => {
            // Roll back any Switch session restore while ENGINE_LOCK is still held (no deadlock!)
            if let Some(snap) = restore_switch_addons {
                let journal = pending_switch_restore_path();
                let _ = tokio::task::spawn_blocking(move || {
                    if apply_switch_restore(&snap).is_ok() {
                        let _ = std::fs::remove_file(&journal);
                    }
                })
                .await;
            }
            return Err(err);
        }
    };

    Ok(PreparedEmulation {
        game: prepared_game,
        restore_switch_addons,
        trusted_env,
        restore_dlss5,
    })
}

/// An SNES game: ares installed, the controllers plugged in now bound by their place, the game's
/// own saves folder given.
async fn prepare_snes(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &str,
    cfg: &crate::models::AresSettings,
    display: &Display,
) -> Result<GameEntry, String> {
    let pin = &engine::ARES;
    let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
    let dir = engine::engine_dir(pin);
    // No controller read: the keyboard still plays
    let pads = sdl::pads(&dir).await.unwrap_or_default();
    let saves = ares::saves_dir(&dir, &game.id);
    std::fs::create_dir_all(&saves).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", saves.display(), e))?;
    let settings = ares::settings_path(&dir);
    let text = ares::settings_with_options(&pads, &saves, cfg, display);
    write_atomic(&settings, text.as_bytes())?;
    let fullscreen = ares::is_fullscreen(cfg, display);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.launch_args = ares::launch_args(rom, &settings, &saves, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A GameCube or Wii game: Dolphin installed (managed on Windows, system/Flatpak on Linux),
/// controllers bound by position (GCPad + Wiimote), per-game saves.
#[allow(clippy::too_many_arguments)]
async fn prepare_dolphin(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &crate::models::DolphinSettings,
    global: &GlobalGraphicsConfig,
    is_wii: bool,
    disc_index: Option<usize>,
) -> Result<GameEntry, String> {
    let pin = &engine::DOLPHIN;
    let dir = engine::engine_dir(pin);
    let user = dolphin::user_dir(&dir);
    let config = user.join("Config");
    std::fs::create_dir_all(&config)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", config.display(), e))?;
    let saves = if is_wii {
        dolphin::wii_saves_dir(&dir, &rom.game_code)
    } else {
        let gc_saves = dolphin::saves_dir(&dir, &game.id);
        std::fs::create_dir_all(&gc_saves)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", gc_saves.display(), e))?;
        gc_saves
    };
    #[cfg(windows)]
    let (exe_str, prefix_args) = {
        check_runtime(pin)?;
        let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
        (exe.to_string_lossy().into_owned(), Vec::<String>::new())
    };
    #[cfg(not(windows))]
    let (exe_str, prefix_args) = {
        let _ = app;
        let cmd = linux_engines::detect_linux_engine(&game.platform, None, None)
            .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", pin.name))?;
        let mut extra_fs: Vec<&Path> = vec![&user, &saves];
        if let Some(rom_dir) = Path::new(&rom.path).parent().filter(|p| !p.as_os_str().is_empty()) {
            extra_fs.push(rom_dir);
        }
        for disc in &rom.discs {
            if let Some(d_dir) = Path::new(disc).parent().filter(|p| !p.as_os_str().is_empty()) {
                extra_fs.push(d_dir);
            }
        }
        cmd.split_with_filesystems(&extra_fs)
    };
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in dolphin::settings_with_options(&plugged, display, screen, language, cfg, global) {
        write_atomic(&config.join(name), text.as_bytes())?;
    }
    let mut discs: Vec<String> = std::iter::once(&rom.path).chain(&rom.discs).cloned().collect();
    if let Some(idx) = disc_index {
        if idx > 0 && idx < discs.len() {
            let chosen = discs.remove(idx);
            discs.insert(0, chosen);
        }
    }
    // Keep the validated primary disc at index 0 and drop any missing secondary discs
    if discs.len() > 1 {
        let primary = discs.remove(0);
        discs.retain(|p| Path::new(p).exists());
        discs.insert(0, primary);
    }
    let mut launch_args = prefix_args;
    launch_args.extend(if is_wii {
        dolphin::wii_launch_args(&discs, &user)
    } else {
        dolphin::launch_args(&discs, &user, &saves)
    });
    game.exe_path = exe_str;
    game.launch_args = launch_args;
    game.launch_env.clear();
    game.saves_dir = Some(saves.to_string_lossy().into_owned());
    Ok(game)
}

/// A Wii U game: Cemu installed (managed on Windows, system/Flathub Flatpak on Linux), controllers
/// bound by position.
#[allow(clippy::too_many_arguments)]
async fn prepare_wiiu(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    display: &Display,
    screen: &Screen,
    language: &str,
    cfg: &crate::models::CemuSettings,
    global: &GlobalGraphicsConfig,
) -> Result<GameEntry, String> {
    let pin = &engine::CEMU;
    let dir = engine::engine_dir(pin);
    #[cfg(windows)]
    let (exe_str, prefix_args, cfg_dir, data_dir) = {
        let exe = engine::ensure_installed(app, &game.id, &game.name, pin).await?;
        let (c, d) = cemu::config_and_data_dirs(&dir, false);
        (exe.to_string_lossy().into_owned(), Vec::<String>::new(), c, d)
    };
    #[cfg(not(windows))]
    let (exe_str, prefix_args, cfg_dir, data_dir) = {
        let _ = app;
        let cmd = linux_engines::detect_linux_engine(&game.platform, None, None)
            .ok_or_else(|| format!("EMU_ENGINE_FAILED|{}", pin.name))?;
        let is_flatpak = matches!(cmd, linux_engines::LinuxEngineCommand::Flatpak { .. });
        let (c, d) = cemu::config_and_data_dirs(&dir, is_flatpak);
        let mut extra_fs: Vec<&Path> = Vec::new();
        if let Some(rom_dir) = Path::new(&rom.path).parent().filter(|p| !p.as_os_str().is_empty()) {
            extra_fs.push(rom_dir);
        }
        let (exe, prefix) = cmd.split_with_filesystems(&extra_fs);
        (exe, prefix, c, d)
    };
    let profiles = cfg_dir.join("controllerProfiles");
    std::fs::create_dir_all(&profiles).map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", profiles.display(), e))?;
    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    for (name, text) in cemu::profiles(&plugged) {
        match text {
            Some(text) => write_atomic(&profiles.join(name), text.as_bytes())?,
            // Left by a game with more controllers, it would keep a player there
            None => drop(std::fs::remove_file(profiles.join(name))),
        }
    }
    let settings_file = cfg_dir.join("settings.xml");
    let existing = cemu::read_settings_for_write(&settings_file)?;
    let xml = cemu::preserve_graphic_packs(
        cemu::settings_with_options(display, screen, language, cfg, global),
        existing.as_deref(),
    );
    write_atomic(&settings_file, xml.as_bytes())?;
    let fullscreen = cemu::is_fullscreen(cfg, display);
    let mut launch_args = prefix_args;
    launch_args.extend(cemu::launch_args(&rom.path, fullscreen));
    game.exe_path = exe_str;
    game.launch_args = launch_args;
    game.launch_env.clear();
    game.saves_dir = Some(cemu::saves_dir_in(&data_dir, &rom.game_code).to_string_lossy().into_owned());
    Ok(game)
}

/// Temporarily adds every active mod folder name under `<user>/load/<GAME_CODE_UPPER>` (+ `"SDMC"`)
/// to `[DisabledAddOns]` for a single "launch without mods" session, returning `(tid, prev_list)`.
fn apply_session_disable_switch_mods(
    ini: &mut switch_ini::QtIni,
    user: &Path,
    game_code: &str,
) -> Result<(u64, Vec<String>), String> {
    let code_upper = game_code.trim().to_ascii_uppercase();
    let tid = u64::from_str_radix(&code_upper, 16)
        .ok()
        .filter(|&n| n != 0)
        .ok_or_else(|| "INVALID_REQUEST".to_string())?;
    let prev = switch_ini::get_disabled_addons(ini, tid);
    let mut next = prev.clone();
    let mods_root = user.join("load").join(&code_upper);
    if let Ok(entries) = std::fs::read_dir(&mods_root) {
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.is_empty() && !name.starts_with('.') && !next.iter().any(|s| s == &name) {
                next.push(name);
            }
        }
    }
    if !next.iter().any(|s| s == "SDMC") {
        next.push("SDMC".into());
    }
    switch_ini::set_disabled_addons_for_title(ini, tid, next);
    Ok((tid, prev))
}

fn persist_switch_restore_journal(
    journal_path: &Path,
    restore: &SwitchSessionRestore,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(restore).map_err(|e| e.to_string())?;
    write_atomic(journal_path, &bytes)
}

/// A Switch 1 game: Eden installed in portable `user/` mode, keys/firmware synced, controllers
/// bound and all Mango settings written to `qt-config.ini`.
#[allow(clippy::too_many_arguments)]
async fn prepare_switch(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::EdenSettings,
    global: &GlobalGraphicsConfig,
    disable_mods: bool,
    restore_docked: Option<String>,
) -> Result<(GameEntry, Option<SwitchSessionRestore>), String> {
    // Finish any interrupted restore from a prior crash before reading `qt-config.ini`
    replay_pending_switch_restore();
    let pin = &engine::EDEN;
    let custom = engine::resolve_custom_exe(cfg.custom_exe.as_deref());
    #[cfg(windows)]
    let exe = match &custom {
        Some(path) => path.clone(),
        None => engine::ensure_installed(app, &game.id, &game.name, pin).await?,
    };
    #[cfg(not(windows))]
    let exe = {
        let _ = app;
        let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
        match linux_engines::detect_linux_engine("Switch", custom.as_deref(), managed.as_deref()) {
            Some(linux_engines::LinuxEngineCommand::Binary(p)) => p,
            _ => return Err(format!("EMU_ENGINE_FAILED|{}", pin.name)),
        }
    };
    let dir = engine::engine_dir(pin);
    let user = switch_user_dir("Switch", custom.as_deref(), &dir);
    let cfg_file = switch_config_path("Switch", custom.as_deref(), &dir);
    if let Some(parent) = cfg_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    std::fs::create_dir_all(&user)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "eden");

    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
    eden::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
    let disabled_snap = if disable_mods {
        Some(apply_session_disable_switch_mods(&mut ini, &user, &rom.game_code)?)
    } else {
        None
    };
    let restore = if disabled_snap.is_some() || restore_docked.is_some() {
        Some(SwitchSessionRestore {
            ini_path: cfg_file.clone(),
            title_id: disabled_snap.as_ref().map(|(tid, _)| *tid),
            previous_disabled: disabled_snap.map(|(_, prev)| prev),
            previous_docked: restore_docked,
        })
    } else {
        None
    };
    let journal = pending_switch_restore_path();
    if let Some(ref snap) = restore {
        persist_switch_restore_journal(&journal, snap)?;
    }
    if let Err(e) = write_atomic(&cfg_file, ini.render().as_bytes()) {
        if restore.is_some() {
            let _ = std::fs::remove_file(&journal);
        }
        return Err(e);
    }

    let fullscreen = eden::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.data_dir = user.to_string_lossy().into_owned();
    game.launch_args = eden::launch_args(&rom.path, fullscreen);
    game.launch_env.clear();
    game.saves_dir = Some(
        user.join("nand")
            .join("user")
            .join("save")
            .join("0000000000000000")
            .to_string_lossy()
            .into_owned(),
    );
    let code_upper = rom.game_code.trim().to_ascii_uppercase();
    if !code_upper.is_empty() {
        game.mods_dir = Some(user.join("load").join(&code_upper).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok((game, restore))
}

/// A Switch 2 game: Lichii installed in portable `user/` mode, keys/firmware synced, controllers
/// bound, all Mango settings written to `qt-config.ini`, and NX2 switches passed via env.
#[allow(clippy::too_many_arguments)]
async fn prepare_switch2(
    app: &AppHandle,
    mut game: GameEntry,
    rom: &crate::models::RomRef,
    config: &MangoConfig,
    cfg: &crate::models::LichiiSettings,
    global: &GlobalGraphicsConfig,
    disable_mods: bool,
    restore_docked: Option<String>,
) -> Result<(GameEntry, Option<SwitchSessionRestore>), String> {
    replay_pending_switch_restore();
    let pin = &engine::LICHII;
    let custom = engine::resolve_custom_exe(cfg.custom_exe.as_deref());
    #[cfg(windows)]
    let exe = match &custom {
        Some(path) => path.clone(),
        None => engine::ensure_installed(app, &game.id, &game.name, pin).await?,
    };
    #[cfg(not(windows))]
    let exe = {
        let _ = app;
        let managed = engine::is_installed(pin).then(|| engine::exe_path(pin));
        match linux_engines::detect_linux_engine("Switch 2", custom.as_deref(), managed.as_deref()) {
            Some(linux_engines::LinuxEngineCommand::Binary(p)) => p,
            // Require explicit installation via EmulatorsView rather than silently downloading
            // an unpinned Linux release on first game launch.
            _ => return Err(format!("EMU_ENGINE_FAILED|{}", pin.name)),
        }
    };
    let dir = engine::engine_dir(pin);
    let user = switch_user_dir("Switch 2", custom.as_deref(), &dir);
    let cfg_file = switch_config_path("Switch 2", custom.as_deref(), &dir);
    if let Some(parent) = cfg_file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", parent.display(), e))?;
    }
    std::fs::create_dir_all(&user)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", user.display(), e))?;
    switch_ini::sync_keys_and_firmware(&user, &config.dump_dirs, "lichii");

    let plugged = tokio::task::spawn_blocking(controllers::plugged).await.unwrap_or_default();
    let pads = probe_sdl_pads_if_available().await;
    let mut ini = switch_ini::QtIni::load_for_write(&cfg_file)?;
    lichii::apply_to_ini(&mut ini, cfg, global, &config.language, &plugged, &pads);
    switch_ini::write_game_dirs(&mut ini, &config.dump_dirs);
    let disabled_snap = if disable_mods {
        Some(apply_session_disable_switch_mods(&mut ini, &user, &rom.game_code)?)
    } else {
        None
    };
    let restore = if disabled_snap.is_some() || restore_docked.is_some() {
        Some(SwitchSessionRestore {
            ini_path: cfg_file.clone(),
            title_id: disabled_snap.as_ref().map(|(tid, _)| *tid),
            previous_disabled: disabled_snap.map(|(_, prev)| prev),
            previous_docked: restore_docked,
        })
    } else {
        None
    };
    let journal = pending_switch_restore_path();
    if let Some(ref snap) = restore {
        persist_switch_restore_journal(&journal, snap)?;
    }
    if let Err(e) = write_atomic(&cfg_file, ini.render().as_bytes()) {
        if restore.is_some() {
            let _ = std::fs::remove_file(&journal);
        }
        return Err(e);
    }

    let fullscreen = lichii::is_fullscreen(cfg, global);
    game.exe_path = exe.to_string_lossy().into_owned();
    game.data_dir = user.to_string_lossy().into_owned();
    game.launch_args = lichii::launch_args(&rom.path, fullscreen);
    game.launch_env = lichii::launch_env(cfg);
    game.saves_dir = Some(
        user.join("nand")
            .join("user")
            .join("save")
            .join("0000000000000000")
            .to_string_lossy()
            .into_owned(),
    );
    let code_upper = rom.game_code.trim().to_ascii_uppercase();
    if !code_upper.is_empty() {
        game.mods_dir = Some(user.join("load").join(&code_upper).to_string_lossy().into_owned());
    }
    game.logs_dir = Some(user.join("log").to_string_lossy().into_owned());
    Ok((game, restore))
}

/// gopher64 writes its `config.json` on first run (`--list-controllers` is enough); Mango then
/// changes only its own keys in it.
fn write_engine_config(path: &Path, settings: &gopher64::Settings) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    let mut config: Value =
        serde_json::from_str(&text).map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    gopher64::patch_config(&mut config, settings)
        .map_err(|e| format!("EMU_ENGINE_FAILED|{e:?}"))?;
    let text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graphics(display_mode: &str, resolution: &str, aspect: &str, vsync: &str) -> GlobalGraphicsConfig {
        GlobalGraphicsConfig {
            display_mode: display_mode.into(),
            resolution: resolution.into(),
            aspect_ratio: aspect.into(),
            vsync: vsync.into(),
            ..GlobalGraphicsConfig::default()
        }
    }

    #[test]
    fn mango_s_defaults_play_in_full_screen_at_the_screen_s_resolution() {
        let d = display_for(&GlobalGraphicsConfig::default(), 2160);
        assert_eq!(d, Display { fullscreen: true, widescreen: false, vsync: true, upscale: 8, height: None });
        assert_eq!(display_for(&GlobalGraphicsConfig::default(), 1080).upscale, 4);
    }

    #[test]
    fn the_global_graphics_settings_reach_the_emulator() {
        let d = display_for(&graphics("windowed", "720p", "16:9", "off"), 2160);
        assert_eq!(d, Display { fullscreen: false, widescreen: true, vsync: false, upscale: 2, height: Some(720) });
        let d = display_for(&graphics("borderless", "1440p", "21:9", "fast"), 1080);
        assert_eq!(d, Display { fullscreen: true, widescreen: false, vsync: true, upscale: 4, height: Some(1440) });
    }

    #[test]
    fn switch_user_dir_uses_sibling_user_folder_even_before_it_exists() {
        // BLUE-BE-04: custom_exe pointing to an external Lichii/Eden without a pre-existing `user/`
        // directory still resolves its portable user dir & qt-config.ini next to the executable.
        let root = std::env::temp_dir().join(format!("mango-sw-udir-{}", uuid::Uuid::new_v4()));
        let ext_dir = root.join("external-lichii");
        let managed_dir = root.join("managed-lichii");
        std::fs::create_dir_all(&ext_dir).unwrap();
        let custom_exe = ext_dir.join(if cfg!(windows) { "lichii.exe" } else { "lichii" });
        std::fs::write(&custom_exe, b"bin").unwrap();

        let user = switch_user_dir("Switch 2", Some(&custom_exe), &managed_dir);
        assert_eq!(user, ext_dir.join("user"));
        let cfg_ini = switch_config_path("Switch 2", Some(&custom_exe), &managed_dir);
        assert_eq!(cfg_ini, ext_dir.join("user").join("config").join("qt-config.ini"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disable_switch_mods_uppercases_tid_and_persists_crash_recovery_journal() {
        let root = std::env::temp_dir().join(format!("mango-sw-journal-{}", uuid::Uuid::new_v4()));
        let user = root.join("user");
        let upper_mods = user.join("load/010015100B514000");
        std::fs::create_dir_all(upper_mods.join("60FPS, HDR")).unwrap();
        std::fs::write(upper_mods.join("readme.txt"), b"ignore file").unwrap();
        let ini_path = user.join("config/qt-config.ini");
        std::fs::create_dir_all(ini_path.parent().unwrap()).unwrap();

        // Seed qt-config.ini with Update disabled and docked mode true
        let mut ini = switch_ini::QtIni::default();
        let tid = 0x0100_1510_0B51_4000u64;
        switch_ini::set_disabled_addon(&mut ini, tid, "Update", true);
        ini.set_global("System", "use_docked_mode", "true");
        write_atomic(&ini_path, ini.render().as_bytes()).unwrap();

        // Empty game_code fails explicitly
        assert_eq!(
            apply_session_disable_switch_mods(&mut ini, &user, "").unwrap_err(),
            "INVALID_REQUEST"
        );

        // Lowercase game_code resolves uppercase load/<TID>, skips files, quotes comma-mod name
        let (got_tid, prev) =
            apply_session_disable_switch_mods(&mut ini, &user, "010015100b514000").unwrap();
        assert_eq!(got_tid, tid);
        assert_eq!(prev, vec!["Update".to_string()]);
        let during = switch_ini::get_disabled_addons(&ini, tid);
        assert!(during.contains(&"60FPS, HDR".to_string()));
        assert!(during.contains(&"SDMC".to_string()));
        assert!(!during.contains(&"readme.txt".to_string()));

        // Mutate qt-config.ini with temporary handheld + disabled mods, write journal, replay crash recovery
        ini.set_global("System", "use_docked_mode", "false");
        write_atomic(&ini_path, ini.render().as_bytes()).unwrap();
        let journal = root.join("pending-restore.json");
        let snap = SwitchSessionRestore {
            ini_path: ini_path.clone(),
            title_id: Some(tid),
            previous_disabled: Some(prev),
            previous_docked: Some("true".into()),
        };
        persist_switch_restore_journal(&journal, &snap).unwrap();
        assert!(journal.is_file());

        replay_pending_switch_restore_at(&journal);
        assert!(!journal.exists(), "journal should be removed after replay");
        let restored = switch_ini::QtIni::load_for_write(&ini_path).unwrap();
        assert_eq!(switch_ini::get_disabled_addons(&restored, tid), vec!["Update"]);
        assert_eq!(restored.get("System", "use_docked_mode").as_deref(), Some("true"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
