//! Driving gopher64 without ever showing it: controllers, settings and the launch command.
//!
//! Checked on gopher64 1.2.4 (2026-12-10, HANDOVER-18):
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

/// Button layout, from Mango's "controller layout" setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// N64 A and B on the A and B labels of a Nintendo controller: east and south buttons.
    Nintendo,
    /// gopher64's default: N64 A on the bottom button, B on the left one.
    Positional,
}

/// What Mango decides for one launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Internal resolution factor: 1, 2, 4 or 8.
    pub upscale: u8,
    pub widescreen: bool,
    pub vsync: bool,
    pub layout: Layout,
    /// Controllers given to players for this launch; with none, the keyboard plays on port 1.
    pub players: usize,
}

/// Internal resolution factor for a screen: the N64's 240 lines brought close to the screen's.
pub fn upscale_for(screen_height: u32) -> u8 {
    match screen_height {
        0..=900 => 2,
        901..=1600 => 4,
        _ => 8,
    }
}

/// Profile Mango adds for the Nintendo layout, next to gopher64's own "default".
pub const NINTENDO_PROFILE: &str = "mango-nintendo";

// A profile's inputs follow the N64 button bits: 6 is B, 7 is A
const B_INPUT: usize = 6;
const A_INPUT: usize = 7;
// SDL gamepad buttons, named by position
const SOUTH: u64 = 0;
const EAST: u64 = 1;
const WEST: u64 = 2;

fn controller_button(input: &Value) -> Option<u64> {
    input
        .as_array()?
        .iter()
        .find_map(|binding| binding.get("ControllerButton")?.get("id")?.as_u64())
}

fn set_controller_button(input: &mut Value, id: u64) -> bool {
    let Some(bindings) = input.as_array_mut() else {
        return false;
    };
    match bindings
        .iter_mut()
        .find_map(|binding| binding.get_mut("ControllerButton"))
    {
        Some(button) => {
            button["id"] = json!(id);
            true
        }
        None => false,
    }
}

/// gopher64's default profile with N64 A on the east button and B on the south one.
/// `None` when the default profile is not laid out as gopher64 1.2.4 lays it out.
pub fn nintendo_profile(default: &Value) -> Option<Value> {
    let inputs = default.get("inputs")?.as_array()?;
    if controller_button(inputs.get(A_INPUT)?)? != SOUTH
        || controller_button(inputs.get(B_INPUT)?)? != WEST
    {
        return None;
    }
    let mut profile = default.clone();
    let inputs = profile.get_mut("inputs")?.as_array_mut()?;
    let moved = set_controller_button(&mut inputs[A_INPUT], EAST)
        && set_controller_button(&mut inputs[B_INPUT], SOUTH);
    moved.then_some(profile)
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

/// Writes Mango's choices into gopher64's `config.json` value; every other key is kept.
/// Returns the layout actually applied: Positional when the Nintendo one cannot be built.
pub fn patch_config(config: &mut Value, settings: &Settings) -> Result<Layout, PatchError> {
    let video = section(config, "video")?;
    video.insert("upscale".into(), json!(settings.upscale));
    video.insert("widescreen".into(), json!(settings.widescreen));
    video.insert("vsync".into(), json!(settings.vsync));

    let input = section(config, "input")?;
    let mut layout = Layout::Positional;
    if settings.layout == Layout::Nintendo {
        let profiles = input
            .get_mut("input_profiles")
            .and_then(Value::as_object_mut)
            .ok_or(PatchError::Missing("input_profiles"))?;
        if let Some(profile) = profiles.get("default").and_then(nintendo_profile) {
            profiles.insert(NINTENDO_PROFILE.into(), profile);
            layout = Layout::Nintendo;
        }
    }
    let profile = match layout {
        Layout::Nintendo => NINTENDO_PROFILE,
        Layout::Positional => "default",
    };
    let ports = settings.players.clamp(1, 4);
    input.insert("input_profile_binding".into(), json!(vec![profile; 4]));
    input.insert(
        "controller_enabled".into(),
        json!((0..4).map(|port| port < ports).collect::<Vec<_>>()),
    );
    if let Some(assigned) = input
        .get_mut("controller_assignment")
        .and_then(Value::as_array_mut)
    {
        for slot in assigned.iter_mut().skip(settings.players) {
            *slot = Value::Null;
        }
    }
    Ok(layout)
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

    fn settings(layout: Layout, players: usize) -> Settings {
        Settings { upscale: 8, widescreen: false, vsync: true, layout, players }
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
    fn the_nintendo_layout_puts_a_and_b_on_their_labels() {
        let mut config = config();
        let applied = patch_config(&mut config, &settings(Layout::Nintendo, 1)).unwrap();
        assert_eq!(applied, Layout::Nintendo);

        let profiles = &config["input"]["input_profiles"];
        let mango = &profiles[NINTENDO_PROFILE]["inputs"];
        assert_eq!(controller_button(&mango[A_INPUT]), Some(EAST));
        assert_eq!(controller_button(&mango[B_INPUT]), Some(SOUTH));
        // Keyboard keys and every other input stay as gopher64 set them
        assert_eq!(mango[A_INPUT][0], profiles["default"]["inputs"][A_INPUT][0]);
        assert_eq!(mango[0], profiles["default"]["inputs"][0]);
        // gopher64's own profile is untouched
        assert_eq!(controller_button(&profiles["default"]["inputs"][A_INPUT]), Some(SOUTH));
        assert_eq!(
            config["input"]["input_profile_binding"],
            json!(vec![NINTENDO_PROFILE; 4])
        );
    }

    #[test]
    fn only_mango_s_keys_change() {
        let mut config = config();
        config["future_section"] = json!({"kept": true});
        config["video"]["crt"] = json!(true);
        patch_config(&mut config, &settings(Layout::Positional, 1)).unwrap();

        assert_eq!(config["future_section"], json!({"kept": true}));
        assert_eq!(config["video"]["crt"], json!(true));
        assert_eq!(config["video"]["upscale"], json!(8));
        assert_eq!(config["video"]["vsync"], json!(true));
        assert_eq!(config["ui"], serde_json::from_str::<Value>(CONFIG).unwrap()["ui"]);
        assert_eq!(config["input"]["input_profile_binding"], json!(vec!["default"; 4]));
    }

    #[test]
    fn players_get_ports_and_stale_controllers_are_dropped() {
        let mut config = config();
        assert!(config["input"]["controller_assignment"][0].is_string());

        patch_config(&mut config, &settings(Layout::Positional, 2)).unwrap();
        assert_eq!(config["input"]["controller_enabled"], json!([true, true, false, false]));
        assert!(config["input"]["controller_assignment"][0].is_string());

        // No controller: the keyboard plays on port 1, without the old assignment
        patch_config(&mut config, &settings(Layout::Positional, 0)).unwrap();
        assert_eq!(config["input"]["controller_enabled"], json!([true, false, false, false]));
        assert!(config["input"]["controller_assignment"][0].is_null());
    }

    #[test]
    fn an_unexpected_default_profile_keeps_gopher64_s_layout() {
        let mut config = config();
        config["input"]["input_profiles"]["default"]["inputs"][A_INPUT][1] =
            json!({"ControllerButton": {"id": EAST}});
        let applied = patch_config(&mut config, &settings(Layout::Nintendo, 1)).unwrap();
        assert_eq!(applied, Layout::Positional);
        assert!(config["input"]["input_profiles"].get(NINTENDO_PROFILE).is_none());
        assert_eq!(config["input"]["input_profile_binding"], json!(vec!["default"; 4]));
    }

    #[test]
    fn a_config_without_its_sections_is_refused() {
        let mut empty = json!({});
        assert_eq!(
            patch_config(&mut empty, &settings(Layout::Positional, 1)),
            Err(PatchError::Missing("video"))
        );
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
