//! The settings files of recomps without a Switch-style `.ini`, and what Mango's global graphics settings write there.

use super::*;

/// Extra config targets for recomps that don't use a Switch-style `.ini` (N64Recomp/RT64
/// `graphics.json`, SNES recomp `config.ini` / `launcher.cfg`, Wii U recomp `settings.ini`,
/// GameCube recomp `config.json` / `launcher.cfg`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NonIniTarget {
    Rt64Json(std::path::PathBuf),
    SnesIni(std::path::PathBuf),
    DkcCfg(std::path::PathBuf),
    WiiuIni(std::path::PathBuf),
    NookeryJson(std::path::PathBuf),
    MeleeCfg(std::path::PathBuf),
    /// Harbour Masters' ports (Ship of Harkinian, 2 Ship 2 Harkinian): the JSON beside the program,
    /// `Window.Fullscreen.Enabled`
    ShipJson(std::path::PathBuf),
    /// LAS Recomp's `larecomp.ini`, one `key = value` a line: `fullscreen = 1`
    SettingsKv(std::path::PathBuf),
    /// Xenoblade 2's `controls.ini`: `[display] window_mode = windowed | borderless | exclusive`
    NxrtControls(std::path::PathBuf),
    /// The Perfect Dark port's `pd.ini`: `DefaultFullscreen=1`, `ExclusiveFullscreen=0` in `[Video]`, written as it
    /// writes them
    PdIni(std::path::PathBuf),
    /// sm64coopdx's `sm64config.txt`, `key value` a line: `fullscreen true`
    Sm64Config(std::path::PathBuf),
    /// DKR-R's `dkr-port-settings.ini` in its data folder: `window_mode=1` (0, a window)
    DkrSettings(std::path::PathBuf),
    /// An NES recomp's `config.ini` beside its program: `[Display] Fullscreen = 1` (0, a window)
    NesIni(std::path::PathBuf),
}

impl NonIniTarget {
    /// The file, and how it names its settings.
    pub(super) fn file(&self) -> (&Path, Form) {
        match self {
            Self::Rt64Json(path) | Self::NookeryJson(path) => (path, Form::Json),
            Self::ShipJson(path) => (path, Form::JsonPaths),
            Self::MeleeCfg(path) | Self::Sm64Config(path) => (path, Form::Words),
            Self::DkcCfg(path) | Self::WiiuIni(path) | Self::PdIni(path) | Self::DkrSettings(path) => (path, Form::Ini("=")),
            Self::SnesIni(path) | Self::SettingsKv(path) | Self::NxrtControls(path) | Self::NesIni(path) => (path, Form::Ini(" = ")),
        }
    }
}

/// The settings file of a port or recomp known by its program, which it reads at its start. Harbour
/// Masters' ports write their whole JSON at their first start: it is left alone until then.
fn own_settings_file(game: &GameEntry, exe_dir: &Path) -> Option<NonIniTarget> {
    let program = Path::new(&game.exe_path).file_name()?.to_str()?.to_ascii_lowercase();
    let ship = match program.as_str() {
        "soh.exe" | "soh" => Some("shipofharkinian.json"),
        "2ship.exe" | "2ship" => Some("2ship2harkinian.json"),
        _ => None,
    };
    if let Some(name) = ship {
        let json = exe_dir.join(name);
        return json.is_file().then_some(NonIniTarget::ShipJson(json));
    }
    if game.adapter == AdapterKind::LasRecomp {
        return las_data_root(exe_dir).map(|root| NonIniTarget::SettingsKv(root.join("larecomp.ini")));
    }
    // Written by its Set up, beside the runtime's own nxrt.ini
    if exe_dir.join("nxrt.ini").is_file() && exe_dir.join("controls.ini").is_file() {
        return Some(NonIniTarget::NxrtControls(exe_dir.join("controls.ini")));
    }
    // pd.x86_64.exe, pd.pal.x86_64.exe, pd.jpn.x86_64.exe: pd.ini beside them, written whole at their first start
    if game.platform == "N64" && program.starts_with("pd.") {
        let ini = exe_dir.join("pd.ini");
        return ini.is_file().then_some(NonIniTarget::PdIni(ini));
    }
    if program.starts_with("sm64coopdx") {
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        } else {
            dirs::data_dir()
        }?;
        let data = base.join("sm64coopdx");
        return data.is_dir().then(|| NonIniTarget::Sm64Config(data.join("sm64config.txt")));
    }
    let dkr = |repo: &str| repo.to_ascii_lowercase().contains("dkr-r");
    if program == "dkr-r.exe" || game.repo.as_deref().is_some_and(dkr) {
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        } else {
            dirs::data_dir()
        }?;
        let settings = base.join("DKRPort").join("dkr-port-settings.ini");
        return settings.is_file().then_some(NonIniTarget::DkrSettings(settings));
    }
    None
}

/// Where LAS Recomp keeps its settings: beside its program on Windows, unless the player moved its data
/// (Settings > System > Data folder), which `data_root.txt` there then names.
fn las_data_root(exe_dir: &Path) -> Option<std::path::PathBuf> {
    let default = if cfg!(windows) {
        exe_dir.to_path_buf()
    } else {
        dirs::data_dir()?.join("lasrecomp")
    };
    let moved = std::fs::read_to_string(default.join("data_root.txt"))
        .ok()
        .map(|text| std::path::PathBuf::from(text.trim()))
        .filter(|path| path.is_absolute() && path.is_dir());
    Some(moved.unwrap_or(default))
}

fn known_rt64_app_folders(game: &GameEntry) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(stem) = Path::new(&game.exe_path).file_stem().and_then(|s| s.to_str()) {
        names.push(stem.to_string());
        if let Some(base) = stem.strip_suffix("Recomp") {
            names.push(format!("{base}Recompiled"));
        }
    }
    if let Some(repo) = game.repo.as_deref() {
        let lower = repo.to_ascii_lowercase();
        if lower.contains("zelda64recomp") {
            names.push("Zelda64Recompiled".into());
        } else if lower.contains("banjorecomp") {
            names.push("BanjoRecompiled".into());
        } else if lower.contains("banjotooie") {
            names.push("BanjoTooieRecompiled".into());
        } else if lower.contains("donkey-kong-64") || lower.contains("dk64") {
            names.push("DK64Recompiled".into());
        } else if lower.contains("starfox64") {
            names.push("StarFox64Recompiled".into());
        } else if lower.contains("goemon64") {
            names.push("Goemon64Recompiled".into());
        } else if lower.contains("conker") {
            names.push("ConkerBFDReloaded".into());
        } else if lower.contains("dkr-r") {
            names.push("DKR-R".into());
        }
    }
    names
}

/// Resolves a non-INI recomp's real settings file path on disk (portable or AppData).
pub fn detect_non_ini_target(game: &GameEntry) -> Option<NonIniTarget> {
    if game.adapter == AdapterKind::Emulated || game.ini_path.is_some() {
        return None;
    }
    let exe_dir = Path::new(&game.exe_path).parent().filter(|p| p.is_dir())?;
    let install_dir = Path::new(&game.install_dir);
    let setup = game
        .repo
        .as_deref()
        .and_then(crate::catalog::find_by_repo)
        .and_then(|item| item.setup)
        .and_then(|s| crate::recomp_setup::Setup::named(&s));

    if let Some(setup) = setup {
        use crate::recomp_setup::Setup;
        match setup {
            Setup::SnesRecomp | Setup::FZeroRecomp => {
                return Some(NonIniTarget::SnesIni(exe_dir.join("config.ini")));
            }
            Setup::Dkc => {
                return Some(NonIniTarget::DkcCfg(exe_dir.join("launcher.cfg")));
            }
            Setup::NesRecomp => {
                return Some(NonIniTarget::NesIni(exe_dir.join("config.ini")));
            }
            Setup::WindWakerHd => {
                let p = install_dir.join("data").join("user").join("settings.ini");
                if p.parent().is_some_and(Path::is_dir) {
                    return Some(NonIniTarget::WiiuIni(p));
                }
            }
            Setup::Nsmbu => {
                let p = install_dir.join("data").join("nsmbu").join("settings.ini");
                if p.parent().is_some_and(Path::is_dir) {
                    return Some(NonIniTarget::WiiuIni(p));
                }
            }
            Setup::Nookery => {
                let p = if cfg!(windows) {
                    exe_dir.join("config.json")
                } else {
                    dirs::data_dir().map(|d| d.join("Nookery").join("config.json"))?
                };
                return Some(NonIniTarget::NookeryJson(p));
            }
            Setup::MeleePc => {
                let base = if cfg!(windows) {
                    std::env::var_os("APPDATA").map(std::path::PathBuf::from)
                } else {
                    dirs::data_dir()
                }?;
                return Some(NonIniTarget::MeleeCfg(base.join("melee-pc").join("launcher.cfg")));
            }
            _ => {}
        }
    }

    if let Some(target) = own_settings_file(game, exe_dir) {
        return Some(target);
    }

    // N64Recomp / RT64 JSON (`graphics.json` portable or in %LOCALAPPDATA%\<AppName>\)
    if game.platform == "N64" {
        let portable = exe_dir.join("graphics.json");
        if portable.is_file() {
            return Some(NonIniTarget::Rt64Json(portable));
        }
        if let Some(local) = dirs::data_local_dir() {
            for name in known_rt64_app_folders(game) {
                let candidate = local.join(&name).join("graphics.json");
                if candidate.is_file() {
                    return Some(NonIniTarget::Rt64Json(candidate));
                }
            }
            // Even before first run, if portable.txt is absent and it's a known RT64 recomp,
            // point to its LocalAppData graphics.json if its parent folder exists.
            for name in known_rt64_app_folders(game) {
                let dir = local.join(&name);
                if dir.is_dir() {
                    return Some(NonIniTarget::Rt64Json(dir.join("graphics.json")));
                }
            }
        }
    }

    // Generic SNES recomp with config.ini beside exe
    if game.platform == "SNES" && exe_dir.join("config.ini").is_file() {
        return Some(NonIniTarget::SnesIni(exe_dir.join("config.ini")));
    }

    None
}

/// Computes key/value overrides for non-INI recomps (RT64 JSON, SNES/Wii U/GameCube configs).
pub fn compute_non_ini_overrides(
    target: &NonIniTarget,
    cfg: &GlobalGraphicsConfig,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    match target {
        NonIniTarget::Rt64Json(_) => {
            if is_active(&cfg.display_mode) {
                let wm = if cfg.display_mode == "windowed" {
                    "Windowed"
                } else {
                    "Fullscreen"
                };
                out.insert("wm_option".into(), wm.into());
            }
            if is_active(&cfg.resolution) {
                let res = match cfg.resolution.as_str() {
                    "720p" => "Original2x",
                    "1080p" | "1440p" | "2160p" | "3440x1440" | "5120x1440" => "Auto",
                    _ => "Auto",
                };
                out.insert("res_option".into(), res.into());
            }
            if is_active(&cfg.aspect_ratio) {
                let ar = if cfg.aspect_ratio == "4:3" {
                    "Original"
                } else {
                    "Expand"
                };
                out.insert("ar_option".into(), ar.into());
            }
            if is_active(&cfg.fps_limit) {
                match cfg.fps_limit.as_str() {
                    "display" => {
                        out.insert("rr_option".into(), "Display".into());
                    }
                    "unlimited" => {
                        out.insert("rr_option".into(), "Manual".into());
                        out.insert("rr_manual_value".into(), "240".into());
                    }
                    num if num.parse::<u32>().is_ok() => {
                        out.insert("rr_option".into(), "Manual".into());
                        out.insert("rr_manual_value".into(), num.into());
                    }
                    _ => {}
                }
            }
        }
        NonIniTarget::SnesIni(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "Graphics/Fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.vsync) {
                out.insert(
                    "Graphics/VSync".into(),
                    if cfg.vsync == "off" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.aspect_ratio) {
                let wide = cfg.aspect_ratio != "4:3";
                out.insert("Graphics/Widescreen".into(), if wide { "1" } else { "0" }.into());
            }
            if is_active(&cfg.perf_overlay) {
                out.insert(
                    "General/DisplayPerfInTitle".into(),
                    if cfg.perf_overlay == "off" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::DkcCfg(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "Fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::WiiuIni(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "tvFullScreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.game_language) {
                let lang = crate::emulation::cemu::console_language(&cfg.game_language);
                out.insert("language".into(), lang.to_string());
            }
        }
        NonIniTarget::NookeryJson(_) => {
            if is_active(&cfg.display_mode) {
                let mode = match cfg.display_mode.as_str() {
                    "windowed" => "0",
                    "fullscreen" => "2",
                    _ => "1",
                };
                out.insert("video.windowMode".into(), mode.into());
            }
        }
        NonIniTarget::MeleeCfg(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::ShipJson(_) | NonIniTarget::Sm64Config(_) => {
            if is_active(&cfg.display_mode) {
                let full = cfg.display_mode != "windowed";
                let key = if matches!(target, NonIniTarget::ShipJson(_)) { "Window.Fullscreen.Enabled" } else { "fullscreen" };
                out.insert(key.into(), full.to_string());
            }
        }
        NonIniTarget::SettingsKv(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::NxrtControls(_) => {
            if is_active(&cfg.display_mode) {
                let mode = match cfg.display_mode.as_str() {
                    "windowed" => "windowed",
                    "borderless" => "borderless",
                    _ => "exclusive",
                };
                out.insert("display/window_mode".into(), mode.into());
            }
        }
        NonIniTarget::DkrSettings(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "window_mode".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::NesIni(_) => {
            // Borderless for any full screen (1): Mango's Stop closes it as a window, an exclusive one (2) not
            if is_active(&cfg.display_mode) {
                out.insert("Display/Fullscreen".into(), if cfg.display_mode == "windowed" { "0" } else { "1" }.into());
            }
        }
        NonIniTarget::PdIni(_) => {
            if is_active(&cfg.display_mode) {
                let full = cfg.display_mode != "windowed";
                out.insert("Video/DefaultFullscreen".into(), if full { "1" } else { "0" }.into());
                if full {
                    let exclusive = cfg.display_mode == "fullscreen";
                    out.insert("Video/ExclusiveFullscreen".into(), if exclusive { "1" } else { "0" }.into());
                }
            }
        }
    }
    out
}
