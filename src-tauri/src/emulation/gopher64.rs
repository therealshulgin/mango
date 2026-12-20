//! Driving gopher64 without ever showing it: controllers, settings and the launch command.
//!
//! Checked on gopher64 1.2.4 (2026-12-10), then on 1.2.6 (2026-12-19), whose settings are the same:
//! - `--list-controllers` prints `Controller N: <name>`, line 0 being `None`;
//! - `--assign-controller N --port P` stores the controller as a HID path in `config.json`,
//!   which changes with the USB port or Bluetooth, so it is redone at every launch; a stale
//!   path is harmless (the game starts without that controller);
//! - `--fullscreen <rom>` opens the game straight away; closing its window or ending the game
//!   (Escape, or Select/Minus + Start/Plus) ends the process;
//! - `config.json` is plain JSON: Mango changes only its own keys and keeps the rest.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// One controller as `gopher64 --list-controllers` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Controller {
    pub number: u32,
    pub name: String,
}

pub fn parse_controllers(stdout: &str) -> Vec<Controller> {
    stdout
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("Controller ")?;
            let (number, name) = rest.split_once(':')?;
            let number = number.trim().parse().ok()?;
            let name = name.trim();
            (!name.is_empty() && name != "None")
                .then(|| Controller { number, name: name.to_string() })
        })
        .collect()
}

/// The connected controllers go to players 1 to 4, in gopher64's order.
pub fn port_plan(controllers: &[Controller]) -> Vec<(u32, u8)> {
    controllers
        .iter()
        .take(4)
        .zip(1u8..)
        .map(|(c, port)| (c.number, port))
        .collect()
}

/// What Mango decides for one launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Internal resolution factor: 1, 2, 4 or 8.
    pub upscale: u8,
    pub widescreen: bool,
    pub vsync: bool,
    pub fullscreen: bool,
    pub ssaa: bool,
    pub integer_scaling: bool,
    pub crt: bool,
    pub overclock: bool,
    pub disable_expansion_pak: bool,
    pub rewind: bool,
    /// Stick deadzone percentage (0..=30).
    pub deadzone: u8,
    /// Controllers given to players for this launch; with none, the keyboard plays on port 1. `None` outside a game:
    /// those gopher64 has stay (EMU-10).
    pub players: Option<usize>,
}

/// Resolves Mango's global display + gopher64 settings into concrete launch settings.
pub fn resolve(
    cfg: &crate::models::Gopher64Settings,
    display: &super::Display,
    players: Option<usize>,
) -> Settings {
    let upscale = match cfg.upscale.as_str() {
        "1x" => 1,
        "2x" => 2,
        "4x" => 4,
        "8x" => 8,
        _ => display.upscale,
    };
    let fullscreen = match cfg.fullscreen.as_str() {
        "on" => true,
        "off" => false,
        _ => display.fullscreen,
    };
    let widescreen = match cfg.widescreen.as_str() {
        "on" => true,
        "off" => false,
        _ => display.widescreen,
    };
    let vsync = match cfg.vsync.as_str() {
        "on" => true,
        "off" => false,
        _ => display.vsync,
    };
    Settings {
        upscale,
        widescreen,
        vsync,
        fullscreen,
        ssaa: cfg.ssaa,
        integer_scaling: cfg.integer_scaling,
        crt: cfg.crt,
        overclock: cfg.overclock,
        disable_expansion_pak: cfg.disable_expansion_pak,
        rewind: cfg.rewind,
        deadzone: cfg.deadzone.min(30),
        players,
    }
}

/// Internal resolution factor for a screen: the N64's 240 lines brought close to the screen's.
pub fn upscale_for(screen_height: u32) -> u8 {
    match screen_height {
        0..=900 => 2,
        901..=1600 => 4,
        _ => 8,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PatchError {
    Missing(&'static str),
}

fn section<'a>(
    config: &'a mut Value,
    key: &'static str,
) -> Result<&'a mut serde_json::Map<String, Value>, PatchError> {
    config
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .ok_or(PatchError::Missing(key))
}

/// Writes Mango's choices into gopher64's `config.json` value; every other key is kept. The buttons
/// are gopher64's own, by position: N64 A on the bottom one and B on the left one, as they sit on
/// the N64 controller, whatever the letters there say (B and Y on a Switch one).
pub fn patch_config(config: &mut Value, settings: &Settings) -> Result<(), PatchError> {
    let video = section(config, "video")?;
    video.insert("upscale".into(), json!(settings.upscale));
    video.insert("widescreen".into(), json!(settings.widescreen));
    video.insert("vsync".into(), json!(settings.vsync));
    video.insert("fullscreen".into(), json!(settings.fullscreen));
    video.insert("ssaa".into(), json!(settings.ssaa));
    video.insert("integer_scaling".into(), json!(settings.integer_scaling));
    video.insert("crt".into(), json!(settings.crt));

    if let Some(emulation) = config.get_mut("emulation").and_then(Value::as_object_mut) {
        emulation.insert("overclock".into(), json!(settings.overclock));
        emulation.insert(
            "disable_expansion_pak".into(),
            json!(settings.disable_expansion_pak),
        );
        emulation.insert("rewind".into(), json!(settings.rewind));
    }

    let input = section(config, "input")?;
    if let Some(profile) = input
        .get_mut("input_profiles")
        .and_then(Value::as_object_mut)
        .and_then(|p| p.get_mut("default"))
        .and_then(Value::as_object_mut)
    {
        profile.insert("deadzone".into(), json!(settings.deadzone));
    }
    let Some(players) = settings.players else {
        return Ok(());
    };
    let ports = players.clamp(1, 4);
    input.insert("input_profile_binding".into(), json!(vec!["default"; 4]));
    input.insert(
        "controller_enabled".into(),
        json!((0..4).map(|port| port < ports).collect::<Vec<_>>()),
    );
    if let Some(assigned) = input
        .get_mut("controller_assignment")
        .and_then(Value::as_array_mut)
    {
        for slot in assigned.iter_mut().skip(players) {
            *slot = Value::Null;
        }
    }
    Ok(())
}

/// Command-line arguments for one game. `rom` is an absolute path, so it never reads as an option.
pub fn launch_args(rom: &str, fullscreen: bool) -> Vec<String> {
    let mut args = Vec::with_capacity(2);
    if fullscreen {
        args.push("--fullscreen".to_string());
    }
    args.push(rom.to_string());
    args
}

/// Longest wait for one of gopher64's short commands (it answers in under 2 s).
const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);

/// Runs one of gopher64's command-line tools, hidden, and returns what it printed.
async fn run(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    crate::system::own_env(cmd.as_std_mut());
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(COMMAND_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "EMU_ENGINE_FAILED|timeout".to_string())?
        .map_err(|e| format!("EMU_ENGINE_FAILED|{e}"))?;
    if !out.status.success() {
        #[cfg(not(windows))]
        if let Some(why) = crate::launcher::output::not_loaded(&String::from_utf8_lossy(&out.stderr)) {
            return Err(why);
        }
        return Err(format!(
            "EMU_ENGINE_FAILED|{} {}",
            args.first().copied().unwrap_or_default(),
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub async fn list_controllers(exe: &Path) -> Result<Vec<Controller>, String> {
    Ok(parse_controllers(&run(exe, &["--list-controllers"]).await?))
}

pub async fn assign_controller(exe: &Path, number: u32, port: u8) -> Result<(), String> {
    let (number, port) = (number.to_string(), port.to_string());
    run(exe, &["--assign-controller", &number, "--port", &port])
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = include_str!("fixtures/gopher64-1.2.4-config.json");

    fn config() -> Value {
        serde_json::from_str(CONFIG).unwrap()
    }

    fn settings(players: usize) -> Settings {
        Settings {
            upscale: 8,
            widescreen: false,
            vsync: true,
            fullscreen: true,
            ssaa: false,
            integer_scaling: false,
            crt: false,
            overclock: false,
            disable_expansion_pak: false,
            rewind: false,
            deadzone: 5,
            players: Some(players),
        }
    }

    #[test]
    fn controllers_are_read_from_gopher64_s_list() {
        let out = "Controller 0: None\r\nController 1: Nintendo Switch Pro Controller\r\n\
                   [INFO]: something else\r\nController x: Broken\r\n";
        assert_eq!(
            parse_controllers(out),
            vec![Controller { number: 1, name: "Nintendo Switch Pro Controller".into() }]
        );
        assert!(parse_controllers("Controller 0: None\n").is_empty());
    }

    #[test]
    fn four_controllers_at_most_get_a_player() {
        let pads: Vec<Controller> = (1..=5)
            .map(|n| Controller { number: n, name: format!("Pad {n}") })
            .collect();
        assert_eq!(port_plan(&pads), vec![(1, 1), (2, 2), (3, 3), (4, 4)]);
        assert!(port_plan(&[]).is_empty());
    }

    #[test]
    fn the_internal_resolution_follows_the_screen() {
        assert_eq!(upscale_for(720), 2);
        assert_eq!(upscale_for(1080), 4);
        assert_eq!(upscale_for(1440), 4);
        assert_eq!(upscale_for(2160), 8);
    }

    #[test]
    fn only_mango_s_keys_change() {
        let mut config = config();
        config["future_section"] = json!({"kept": true});
        let mut s = settings(1);
        s.crt = true;
        s.ssaa = true;
        s.integer_scaling = true;
        s.overclock = true;
        s.disable_expansion_pak = true;
        s.rewind = true;
        s.deadzone = 12;
        patch_config(&mut config, &s).unwrap();

        assert_eq!(config["future_section"], json!({"kept": true}));
        assert_eq!(config["video"]["crt"], json!(true));
        assert_eq!(config["video"]["ssaa"], json!(true));
        assert_eq!(config["video"]["integer_scaling"], json!(true));
        assert_eq!(config["video"]["upscale"], json!(8));
        assert_eq!(config["video"]["vsync"], json!(true));
        assert_eq!(config["video"]["fullscreen"], json!(true));
        assert_eq!(config["emulation"]["overclock"], json!(true));
        assert_eq!(config["emulation"]["disable_expansion_pak"], json!(true));
        assert_eq!(config["emulation"]["rewind"], json!(true));
        assert_eq!(config["input"]["input_profiles"]["default"]["deadzone"], json!(12));
        assert_eq!(config["ui"], serde_json::from_str::<Value>(CONFIG).unwrap()["ui"]);
    }

    #[test]
    fn a_and_b_sit_where_they_do_on_the_n64_controller() {
        // Tried with a Switch controller: by their letters, B came below A, and not above it, on its
        // left. An engine set that way by Mango 0.6.0 goes back to its own buttons
        let mut config = config();
        config["input"]["input_profile_binding"] = json!(vec!["mango-nintendo"; 4]);
        patch_config(&mut config, &settings(1)).unwrap();
        assert_eq!(config["input"]["input_profile_binding"], json!(vec!["default"; 4]));

        // Inputs follow the bits of the N64 controller, buttons are SDL's, named by position
        let inputs = &config["input"]["input_profiles"]["default"]["inputs"];
        let button = |input: usize| {
            let bindings = inputs[input].as_array().unwrap();
            bindings.iter().find_map(|b| b["ControllerButton"]["id"].as_u64())
        };
        let (b, a, south, west) = (6, 7, Some(0), Some(2));
        assert_eq!((button(a), button(b)), (south, west));
    }

    #[test]
    fn players_get_ports_and_stale_controllers_are_dropped() {
        let mut config = config();
        assert!(config["input"]["controller_assignment"][0].is_string());

        patch_config(&mut config, &settings(2)).unwrap();
        assert_eq!(config["input"]["controller_enabled"], json!([true, true, false, false]));
        assert!(config["input"]["controller_assignment"][0].is_string());

        // No controller: the keyboard plays on port 1, without the old assignment
        patch_config(&mut config, &settings(0)).unwrap();
        assert_eq!(config["input"]["controller_enabled"], json!([true, false, false, false]));
        assert!(config["input"]["controller_assignment"][0].is_null());
    }

    #[test]
    fn outside_a_game_the_controllers_stay() {
        // EMU-10: saving a setting took the controllers of players 2 to 4 away
        let mut config = config();
        config["input"]["controller_enabled"] = json!([true, true, true, false]);
        config["input"]["controller_assignment"] = json!(["a", "b", "c", null]);
        let input = config["input"].clone();
        patch_config(&mut config, &Settings { players: None, deadzone: 12, ..settings(1) }).unwrap();
        for kept in ["controller_enabled", "controller_assignment", "input_profile_binding"] {
            assert_eq!(config["input"][kept], input[kept], "{kept}");
        }
        assert_eq!(config["input"]["input_profiles"]["default"]["deadzone"], json!(12));
        assert_eq!(config["video"]["upscale"], json!(8));
    }

    #[test]
    fn a_config_without_its_sections_is_refused() {
        let mut empty = json!({});
        assert_eq!(patch_config(&mut empty, &settings(1)), Err(PatchError::Missing("video")));
    }

    #[test]
    fn the_rom_comes_last_on_the_command_line() {
        assert_eq!(
            launch_args(r"F:\ROMS N64\Super Mario 64 (Europe).n64", true),
            vec!["--fullscreen", r"F:\ROMS N64\Super Mario 64 (Europe).n64"]
        );
        assert_eq!(launch_args(r"C:\a.z64", false), vec![r"C:\a.z64"]);
    }
}
