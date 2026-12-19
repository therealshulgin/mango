//! What Mango sets in Deep Fried Chicken's settings, beside what the player sets in game: its frame generation off, how
//! strongly DLSS 5 changes the picture, and its own safety lifted once. Every other line stays as it is.

use super::*;

/// Deep Fried Chicken's frame generation: kept off, one frame generation at a time, the emulator's own.
const FRAME_GENERATION: &str = "experimental_fg2x_enabled";

/// The emulators DLSS 5 runs in, each with settings of its own, and their names.
pub(super) const ENGINES: &[(&str, &str)] =
    &[("eden", "Eden"), ("lichii", "Lichii"), ("dolphin", "Dolphin"), ("cemu", "Cemu"), ("gopher64", "gopher64")];

/// How strongly DLSS 5 changes the picture. Neural rendering's own intensity goes from 0 to 1 and no further: beyond, a
/// second pass over the first one gives half as much again (1.53 times on two games' pictures), for a much heavier load.
const LEVELS: &[(&str, &[(&str, &str)])] = &[
    ("light", &[("passes", "1.0"), ("layer_1_intensity", "0.500")]),
    ("normal", &[("passes", "1.0"), ("layer_1_intensity", "1.000")]),
    ("strong", &[("passes", "2.0"), ("layer_1_intensity", "1.000"), ("layer_2_intensity", "1.000")]),
];

/// A strength the player set in game, or one that is not the same in every emulator.
pub(super) const CUSTOM: &str = "custom";

/// Deep Fried Chicken's own safety: after a start that was cut short, it sets one of these to 0 and neural rendering
/// stays off, start after start, until the player finds its menu's "Clear latch".
const HELD_OFF: &[&str] = &["vulkan_native_nr", "vulkan_adjust_devices_for_ngx"];

/// Beside an emulator's settings: its safety was lifted once already, and no start has gone well since.
const RETRIED: &str = "native-retried";

/// What Deep Fried Chicken's log says once neural rendering has run for a few seconds.
const RAN_WELL: &str = "native NR at Present ran";

fn key_of(line: &str) -> Option<&str> {
    line.split_once('=').map(|(key, _)| key.trim())
}

/// What a setting holds, its first line alone.
pub(super) fn value(text: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(text);
    let line = text.lines().find(|line| key_of(line) == Some(key))?;
    line.split_once('=').map(|(_, value)| value.trim().to_string())
}

/// The settings with these values, every other line as it was, line endings included. One that has no line gets it at
/// the end.
pub(super) fn with_values(text: &[u8], values: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 64);
    let mut left: Vec<&(&str, &str)> = values.iter().collect();
    for line in text.split_inclusive(|&b| b == b'\n') {
        let said = String::from_utf8_lossy(line);
        let Some((key, value)) = values.iter().find(|(key, _)| key_of(&said) == Some(key)) else {
            out.extend_from_slice(line);
            continue;
        };
        left.retain(|(k, _)| k != key);
        out.extend_from_slice(format!("{key}={value}").as_bytes());
        let ending_at = line.iter().rposition(|&b| b != b'\r' && b != b'\n').map_or(0, |at| at + 1);
        out.extend_from_slice(&line[ending_at..]);
    }
    let crlf = text.windows(2).any(|w| w == b"\r\n");
    let ending: &[u8] = if crlf { b"\r\n" } else { b"\n" };
    for (key, value) in left {
        if !out.is_empty() && !out.ends_with(b"\n") {
            out.extend_from_slice(ending);
        }
        out.extend_from_slice(format!("{key}={value}").as_bytes());
        out.extend_from_slice(ending);
    }
    out
}

/// Deep Fried Chicken's settings with its frame generation off.
pub(super) fn frame_generation_off(text: &[u8]) -> Vec<u8> {
    with_values(text, &[(FRAME_GENERATION, "0")])
}

/// The level these settings make, `CUSTOM` when none. A setting without its line holds 1, as Deep Fried Chicken takes it.
pub(super) fn level_of(text: &[u8]) -> &'static str {
    let holds = |key: &str, wanted: &str| {
        let number = |v: &str| v.parse::<f64>().ok();
        let now = value(text, key).map_or(Some(1.0), |v| number(&v));
        now.zip(number(wanted)).is_some_and(|(now, wanted)| (now - wanted).abs() < 0.005)
    };
    LEVELS
        .iter()
        .find(|(_, values)| values.iter().all(|(key, wanted)| holds(key, wanted)))
        .map_or(CUSTOM, |(name, _)| name)
}

fn profile(vault: &Path, engine: &str) -> PathBuf {
    vault.join("profiles").join(engine)
}

/// The settings an emulator starts with: its own, or those Deep Fried Chicken came with.
fn settings_of(vault: &Path, engine: &str) -> Option<Vec<u8>> {
    fs::read(profile(vault, engine).join(DFC_CFG)).or_else(|_| fs::read(vault.join("dfc").join(DFC_CFG))).ok()
}

/// The level every emulator is set to, `CUSTOM` when they differ. None without Deep Fried Chicken.
pub(super) fn level_in(vault: &Path) -> Option<String> {
    if !vault.join("dfc").join(DFC_CFG).is_file() {
        return None;
    }
    let mut levels = ENGINES.iter().filter_map(|(engine, _)| settings_of(vault, engine)).map(|text| level_of(&text));
    let first = levels.next()?;
    Some(if levels.all(|level| level == first) { first } else { CUSTOM }.to_string())
}

/// Sets every emulator's DLSS 5 to a level, for the games started after. What the player set in game stays, but for the
/// strength itself.
pub(super) fn set_level_in(vault: &Path, rt_dir: &Path, level: &str, gpus: Cards) -> Result<Dlss5Status, String> {
    let (_, values) = LEVELS.iter().find(|(name, _)| *name == level).ok_or("INVALID_REQUEST")?;
    let _vault = lock_recover(&VAULT_LOCK);
    for (engine, _) in ENGINES {
        let text = settings_of(vault, engine).ok_or("DLSS5_INCOMPLETE")?;
        let dir = profile(vault, engine);
        fs::create_dir_all(&dir).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dir.display()))?;
        write_atomic(&dir.join(DFC_CFG), &with_values(&text, values))?;
    }
    Ok(inspect_status_held(vault, rt_dir, gpus))
}

pub fn set_level(level: &str) -> Result<Dlss5Status, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    let gpus = crate::diagnostics::gpu_names();
    set_level_in(&dlss5_dir(), &runtimes_dir(), level, gpus.as_deref())
}

/// Deep Fried Chicken's safety as a game starts.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Safety {
    NotSet,
    /// Set by an earlier start, lifted for this one
    Lifted,
    /// Set again since it was lifted: neural rendering stays off
    Kept,
}

/// The settings a game starts with, and what became of Deep Fried Chicken's safety there. It is lifted once: a game closed
/// by force in its first seconds would leave the player without DLSS 5 for good. Set again with no good start in
/// between, it stays.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn ready_to_start(text: &[u8], profile_dir: &Path) -> (Vec<u8>, Safety) {
    let text = frame_generation_off(text);
    let held: Vec<(&str, &str)> =
        HELD_OFF.iter().filter(|key| value(&text, key).is_some_and(|v| v == "0")).map(|key| (*key, "1")).collect();
    let retried = profile_dir.join(RETRIED);
    if held.is_empty() {
        return (text, Safety::NotSet);
    }
    if retried.exists() || fs::create_dir_all(profile_dir).and_then(|()| fs::write(&retried, b"")).is_err() {
        return (text, Safety::Kept);
    }
    (with_values(&text, &held), Safety::Lifted)
}

/// After a game: neural rendering ran there, its safety may be lifted again one day.
pub(super) fn note_a_good_run(vault: &Path, engine: &str) {
    let log = vault.join("logs").join(engine).join("deep-fried-chicken.log");
    let retried = profile(vault, engine).join(RETRIED);
    if retried.exists() && fs::read(log).is_ok_and(|text| String::from_utf8_lossy(&text).contains(RAN_WELL)) {
        let _ = fs::remove_file(retried);
    }
}

/// Said when Deep Fried Chicken holds neural rendering off in an emulator, its safety lifted once already.
pub(super) fn held_off(engine_id: &str) -> String {
    let name = ENGINES.iter().find(|(id, _)| *id == engine_id).map_or(engine_id, |(_, name)| name);
    format!("DLSS5_HELD_OFF|{name}")
}

/// Switched off then on again, with new files, or never started: the safety may be lifted once more.
pub(super) fn try_again_in(vault: &Path, engine_id: &str) {
    let _ = fs::remove_file(profile(vault, engine_id).join(RETRIED));
}

/// The player switched DLSS 5 on again for an emulator, or for a game it plays.
pub fn try_again(engine_id: &str) {
    try_again_in(&dlss5_dir(), engine_id);
    say_again(engine_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_with(cfg: &[u8]) -> PathBuf {
        let vault = std::env::temp_dir().join(format!("mango-dlss5-level-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(vault.join("dfc")).unwrap();
        fs::write(vault.join("dfc").join(DFC_CFG), cfg).unwrap();
        vault
    }

    fn cfg_of(vault: &Path, engine: &str) -> String {
        fs::read_to_string(profile(vault, engine).join(DFC_CFG)).unwrap()
    }

    /// A level is three settings among nine hundred: the others, what the player set in game, stay as they were.
    #[test]
    fn a_level_is_set_in_every_emulator_and_read_back() {
        let vault = vault_with(b"config_schema=13\r\npasses=1.0\r\nlayer_1_intensity=1.000\r\nlayer_2_intensity=1.000\r\nhook_mode=3\r\n");
        let rt = vault.join("rt");
        assert_eq!(level_in(&vault).as_deref(), Some("normal"), "as Deep Fried Chicken comes");

        // One emulator played already, its settings changed in game
        let eden = profile(&vault, "eden");
        fs::create_dir_all(&eden).unwrap();
        fs::write(eden.join(DFC_CFG), b"config_schema=13\npasses=3.0\nlayer_1_intensity=1.000\nlut_layer_1_strength=0.400\n").unwrap();
        assert_eq!(level_in(&vault).as_deref(), Some(CUSTOM));

        for (level, passes, intensity) in [("strong", "2.0", "1.000"), ("light", "1.0", "0.500"), ("normal", "1.0", "1.000")] {
            let status = set_level_in(&vault, &rt, level, Some(&[])).unwrap();
            assert_eq!(status.level.as_deref(), Some(level));
            for (engine, _) in ENGINES {
                let text = cfg_of(&vault, engine);
                assert!(text.contains(&format!("passes={passes}")) && text.contains(&format!("layer_1_intensity={intensity}")), "{engine}: {text}");
            }
        }
        let eden = cfg_of(&vault, "eden");
        assert!(eden.contains("lut_layer_1_strength=0.400\n") && !eden.contains('\r'), "{eden}");
        assert!(cfg_of(&vault, "cemu").contains("hook_mode=3\r\n"));

        assert_eq!(set_level_in(&vault, &rt, "custom", Some(&[])).unwrap_err(), "INVALID_REQUEST");
        fs::remove_dir_all(vault.join("dfc")).unwrap();
        assert_eq!(level_in(&vault), None, "nothing to set without Deep Fried Chicken");
        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn a_level_is_told_by_its_numbers() {
        for (text, level) in [
            ("", "normal"),
            ("passes=1\nlayer_1_intensity=1", "normal"),
            ("passes = 1.0\nlayer_1_intensity = 0.5", "light"),
            ("passes=2.0", "strong"),
            ("passes=2.0\nlayer_2_intensity=0.300", CUSTOM),
            ("passes=1.0\nlayer_1_intensity=0.700", CUSTOM),
            ("passes=all", CUSTOM),
        ] {
            assert_eq!(level_of(text.as_bytes()), level, "{text}");
        }
    }
}
