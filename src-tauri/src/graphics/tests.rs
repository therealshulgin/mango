use super::non_ini::NonIniTarget;
use super::*;
use crate::ini_editor;
use std::collections::HashMap;
use crate::models::{SettingChoice, SettingDef};

fn base_game(adapter: AdapterKind, platform: &str, ini_path: Option<String>) -> GameEntry {
    GameEntry {
        id: "test".into(),
        name: "Test Game".into(),
        platform: platform.into(),
        adapter,
        install_dir: String::new(),
        data_dir: String::new(),
        exe_path: String::new(),
        launch_args: Vec::new(),
        launch_env: HashMap::new(),
        repo: None,
        installed_version: None,
        installed_release_tag: None,
        installed_release_at: None,
        game_version: None,
        ini_path,
        saves_dir: None,
        extra_saves_paths: Vec::new(),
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

        looks_built: false,
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        prepare_choice: None,
        last_disc: None,
        manual: false,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
        emulator_overrides: None,
        former_ids: Vec::new(),
    }
}

fn full_global() -> GlobalGraphicsConfig {
    GlobalGraphicsConfig {
        display_mode: "borderless".into(),
        resolution: "1440p".into(),
        aspect_ratio: "21:9".into(),
        fps_limit: "120".into(),
        vsync: "fast".into(),
        upscaler: "dlss".into(),
        upscaler_quality: "quality".into(),
        dlss_preset: "k".into(),
        frame_gen: "2x".into(),
        hdr: "on".into(),
        low_latency: "boost".into(),
        perf_overlay: "fps".into(),
        aniso: "16".into(),
        game_language: "fr".into(),
        button_prompts: "nintendo".into(),
        audio_channels: "5.1".into(),
    }
}

#[test]
fn switch_recomp_adapters_compute_and_write_ini_overrides() {
    let dir = std::env::temp_dir().join(format!("mango-gfx-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = full_global();

    for (adapter, fname, expected_key, expected_val) in [
        (AdapterKind::TotkRecomp, "totk.ini", "display/scene_upscaler", "dlss"),
        (AdapterKind::DkbRecomp, "dkb.ini", "display/frame_gen", "2x"),
        (AdapterKind::MkwRecomp, "mkw.ini", "graphics/aniso", "16"),
        (AdapterKind::OdysseyRecomp, "odyssey.ini", "vsync_mode", "fast"),
    ] {
        let ini = dir.join(fname);
        let game = base_game(adapter, "Switch 2", Some(ini.to_string_lossy().into_owned()));
        assert!(apply_to_game(&game, &cfg).unwrap());
        let map = ini_editor::read_ini_map(&ini).unwrap();
        assert_eq!(map.get(expected_key).map(String::as_str), Some(expected_val), "{fname}");
    }

    // Hookshot / HeyListen adapter
    let hook_ini = dir.join("hookshot.ini");
    let mut hook = base_game(
        AdapterKind::Longshot,
        "Switch 2",
        Some(hook_ini.to_string_lossy().into_owned()),
    );
    hook.repo = Some("example/heylisten".into());
    assert!(apply_to_game(&hook, &cfg).unwrap());
    let map = ini_editor::read_ini_map(&hook_ini).unwrap();
    assert_eq!(map.get("dlss").map(String::as_str), Some("1"));
    assert_eq!(map.get("frame_generation").map(String::as_str), Some("2"));
    assert_eq!(map.get("hdr").map(String::as_str), Some("2"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dynamic_schema_fallback_handles_all_sixteen_fields() {
    let mut game = base_game(AdapterKind::RecompManifest, "Switch 2", Some("game.ini".into()));
    let def = |id: &str, choice_label: &str, key: &str, val: &str| SettingDef {
        file: None,
        id: id.into(),
        label: id.into(),
        group: None,
        help: None,
        choices: vec![SettingChoice {
            label: choice_label.into(),
            set: HashMap::from([(key.into(), val.into())]),
        }],
        defaults: HashMap::new(),
    };
    game.settings_schema = vec![
        def("aspect", "21:9 Ultrawide", "display/aspect", "21:9"),
        def("dlss_quality", "Quality", "display/dlss_mode", "quality"),
        def("dlss_preset", "K", "display/dlss_preset", "k"),
        def("frame_gen", "2x", "display/frame_gen", "2x"),
        def("nvidia_reflex", "Boost", "display/reflex", "boost"),
        def("perf_overlay", "FPS", "display/perf_overlay", "fps"),
        def("aniso", "16x", "display/aniso", "16"),
    ];
    let ov = compute_overrides_for_game(&game, &full_global());
    assert_eq!(ov.get("display/aspect").map(String::as_str), Some("21:9"));
    assert_eq!(ov.get("display/dlss_mode").map(String::as_str), Some("quality"));
    assert_eq!(ov.get("display/dlss_preset").map(String::as_str), Some("k"));
    assert_eq!(ov.get("display/frame_gen").map(String::as_str), Some("2x"));
    assert_eq!(ov.get("display/reflex").map(String::as_str), Some("boost"));
    assert_eq!(ov.get("display/perf_overlay").map(String::as_str), Some("fps"));
    assert_eq!(ov.get("display/aniso").map(String::as_str), Some("16"));
}

#[test]
fn non_ini_recomps_rt64_snes_wiiu_gc_apply_and_preserve_other_keys() {
    let dir = std::env::temp_dir().join(format!("mango-nonini-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = full_global();

    // 1. N64Recomp / RT64 graphics.json
    let rt64 = dir.join("graphics.json");
    std::fs::write(&rt64, "{\"developer_mode\": false, \"wm_option\": \"Windowed\", \"rr_manual_value\": 60}\n").unwrap();
    let mut n64 = base_game(AdapterKind::RecompManifest, "N64", None);
    n64.exe_path = dir.join("BanjoRecompiled.exe").to_string_lossy().into_owned();
    assert!(apply_to_game(&n64, &cfg).unwrap());
    let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&rt64).unwrap()).unwrap();
    assert_eq!(parsed["wm_option"], "Fullscreen");
    assert_eq!(parsed["ar_option"], "Expand");
    assert_eq!(parsed["res_option"], "Auto");
    assert_eq!(parsed["rr_option"], "Manual");
    assert_eq!(parsed["rr_manual_value"], 120);
    assert_eq!(parsed["developer_mode"], false);

    // 2. SNES config.ini
    let snes_dir = dir.join("snes");
    std::fs::create_dir_all(&snes_dir).unwrap();
    let snes_ini = snes_dir.join("config.ini");
    std::fs::write(&snes_ini, "[Graphics]\nFullscreen = 0\nVSync = 0\nWidescreen = 0\nWindowScale = 3\n").unwrap();
    let mut snes = base_game(AdapterKind::RecompManifest, "SNES", None);
    snes.exe_path = snes_dir.join("ZeldaALttPSNESRecomp.exe").to_string_lossy().into_owned();
    assert!(apply_to_game(&snes, &cfg).unwrap());
    let snes_map = ini_editor::read_ini_map(&snes_ini).unwrap();
    assert_eq!(snes_map.get("graphics/fullscreen").map(String::as_str), Some("1"));
    assert_eq!(snes_map.get("graphics/vsync").map(String::as_str), Some("1"));
    assert_eq!(snes_map.get("graphics/widescreen").map(String::as_str), Some("1"));
    assert_eq!(snes_map.get("graphics/windowscale").map(String::as_str), Some("3"));

    // 3. Emulated game preview exposes global overrides
    let sw2 = base_game(AdapterKind::Emulated, "Switch 2", None);
    let previews = preview_for_library(&[sw2], &cfg);
    assert_eq!(previews.len(), 1);
    assert!(previews[0].has_ini && previews[0].ini_exists);
    assert!(previews[0].overrides.iter().any(|(k, v)| k == "upscaler" && v == "dlss"));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The ports and recomps that keep their window in a file of their own get Mango's display mode there,
/// written as they write it, every other key kept.
#[test]
fn own_settings_files_get_the_display_mode_and_keep_the_rest() {
    let dir = std::env::temp_dir().join(format!("mango-own-settings-{}", uuid::Uuid::new_v4()));
    let mode = |m: &str| GlobalGraphicsConfig { display_mode: m.into(), ..GlobalGraphicsConfig::default() };
    let folder = |name: &str| {
        let d = dir.join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    let program = |adapter: AdapterKind, platform: &str, path: &std::path::Path| {
        let mut game = base_game(adapter, platform, None);
        game.exe_path = path.to_string_lossy().into_owned();
        game
    };

    // Ship of Harkinian: Window.Fullscreen.Enabled in its JSON, CVars and size kept
    let soh = folder("soh");
    let json = soh.join("shipofharkinian.json");
    std::fs::write(&json, "{\"CVars\": {\"gLanguage\": 1}, \"ConfigVersion\": 3, \"Window\": {\"Fullscreen\": {\"Enabled\": false}, \"Width\": 640}}\n").unwrap();
    let ship = program(AdapterKind::RecompManifest, "N64", &soh.join("soh.exe"));
    assert!(apply_to_game(&ship, &mode("fullscreen")).unwrap());
    let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(parsed["Window"]["Fullscreen"]["Enabled"], true);
    assert_eq!(parsed["Window"]["Width"], 640);
    assert_eq!(parsed["CVars"]["gLanguage"], 1);
    assert_eq!(parsed["ConfigVersion"], 3);
    // Left to the game again: as it was (REC-05), then nothing more to do
    assert!(apply_to_game(&ship, &mode("game")).unwrap());
    let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(parsed["Window"]["Fullscreen"]["Enabled"], false);
    assert!(!apply_to_game(&ship, &mode("game")).unwrap());
    // 2 Ship before its first start: no JSON written in its place
    let two = folder("2ship");
    assert!(!apply_to_game(&program(AdapterKind::RecompManifest, "N64", &two.join("2ship.exe")), &mode("fullscreen")).unwrap());
    assert!(!two.join("2ship2harkinian.json").exists());

    // Xenoblade 2: [display] window_mode of its controls.ini, beside nxrt.ini
    let xc2 = folder("xc2");
    std::fs::write(xc2.join("nxrt.ini"), "[gfx]\n").unwrap();
    std::fs::write(xc2.join("controls.ini"), "[display]\nwindow_mode = windowed\nvsync = 0\n").unwrap();
    let launcher = program(AdapterKind::RecompManifest, "Switch 2", &xc2.join("xc2-launcher.exe"));
    assert!(apply_to_game(&launcher, &mode("fullscreen")).unwrap());
    let controls = ini_editor::read_ini_map(&xc2.join("controls.ini")).unwrap();
    assert_eq!(controls.get("display/window_mode").map(String::as_str), Some("exclusive"));
    assert_eq!(controls.get("display/vsync").map(String::as_str), Some("0"));
    assert!(apply_to_game(&launcher, &mode("borderless")).unwrap());
    let controls = ini_editor::read_ini_map(&xc2.join("controls.ini")).unwrap();
    assert_eq!(controls.get("display/window_mode").map(String::as_str), Some("borderless"));

    // Perfect Dark: DefaultFullscreen and ExclusiveFullscreen as it writes them, nothing added
    let pd = folder("pd");
    std::fs::write(pd.join("pd.ini"), "[Video]\nDefaultFullscreen=0\nExclusiveFullscreen=1\nCenterWindow=0\n[Game]\nCrouchMode=1\n").unwrap();
    let port = program(AdapterKind::RecompManifest, "N64", &pd.join("pd.pal.x86_64.exe"));
    assert!(apply_to_game(&port, &mode("borderless")).unwrap());
    let text = std::fs::read_to_string(pd.join("pd.ini")).unwrap();
    assert_eq!(text, "[Video]\nDefaultFullscreen=1\nExclusiveFullscreen=0\nCenterWindow=0\n[Game]\nCrouchMode=1\n");
    assert!(apply_to_game(&port, &mode("windowed")).unwrap());
    assert!(std::fs::read_to_string(pd.join("pd.ini")).unwrap().starts_with("[Video]\nDefaultFullscreen=0\nExclusiveFullscreen=1\n"), "the last as the player had it");
    // Missing there, they go back to their section, not below the last one (REC-08); and a path with an accent stays
    std::fs::write(pd.join("pd.ini"), b"[Video]\nDefaultWidth=1920\n\n[Input.Player4.Binds]\nFire=Mouse1 ; R\xe9mi\n").unwrap();
    assert!(apply_to_game(&port, &mode("borderless")).unwrap());
    let text = std::fs::read(pd.join("pd.ini")).unwrap();
    assert_eq!(text, b"[Video]\nExclusiveFullscreen=0\nDefaultFullscreen=1\nDefaultWidth=1920\n\n[Input.Player4.Binds]\nFire=Mouse1 ; R\xe9mi\n");
    let first_start = folder("pd-new");
    assert!(!apply_to_game(&program(AdapterKind::RecompManifest, "N64", &first_start.join("pd.x86_64.exe")), &mode("fullscreen")).unwrap());

    // Savage Wind: fullscreen = 1 at the top of savagewind.ini, which has no sections
    let sw = folder("savagewind");
    let ini = sw.join("savagewind.ini");
    std::fs::write(&ini, "# Savage Wind settings\nsettings_version = 7\nfullscreen = 0\nfullscreen_mode = auto\n").unwrap();
    let mut wind = base_game(AdapterKind::RecompManifest, "Switch", Some(ini.to_string_lossy().into_owned()));
    wind.exe_path = sw.join("savagewind.exe").to_string_lossy().into_owned();
    assert!(apply_to_game(&wind, &mode("fullscreen")).unwrap());
    let text = std::fs::read_to_string(&ini).unwrap();
    assert!(text.contains("fullscreen = 1"), "{text}");
    assert!(text.contains("settings_version = 7") && text.contains("fullscreen_mode = auto"), "{text}");
    assert!(!text.contains('['), "no section added: {text}");

    // LAS Recomp (beside its program on Windows): larecomp.ini made with fullscreen = 1, then set again
    if cfg!(windows) {
        let las = folder("las");
        let recomp = program(AdapterKind::LasRecomp, "Switch", &las.join("lasrecomp.exe"));
        assert!(apply_to_game(&recomp, &mode("fullscreen")).unwrap());
        assert_eq!(std::fs::read_to_string(las.join("larecomp.ini")).unwrap().trim(), "fullscreen = 1");
        assert!(apply_to_game(&recomp, &mode("windowed")).unwrap());
        assert_eq!(std::fs::read_to_string(las.join("larecomp.ini")).unwrap().trim(), "fullscreen = 0");
    }

    let set = |target: &NonIniTarget, values: BTreeMap<String, String>| {
        let (path, form) = target.file();
        files::change(path, form, &values.into_iter().map(|(name, value)| (name, Some(value))).collect()).unwrap();
    };
    // DKR-R: window_mode=1 in its settings, as it writes them (its real folder is never written here)
    let dkr = folder("dkr");
    let settings = dkr.join("dkr-port-settings.ini");
    std::fs::write(&settings, "language=fr\nwindow_mode=0\ndisplay_aspect=1\n").unwrap();
    let ov = compute_non_ini_overrides(&NonIniTarget::DkrSettings(settings.clone()), &mode("borderless"));
    set(&NonIniTarget::DkrSettings(settings.clone()), ov);
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "language=fr\nwindow_mode=1\ndisplay_aspect=1\n");

    // E-7, RN-12: an NES recomp's config.ini, as it writes it, [Display] Fullscreen
    let nes = folder("nes");
    let config = nes.join("config.ini");
    std::fs::write(&config, "[Display]\nWindowScale = 3\nFullscreen = 0\n[Audio]\nVolume = 80\n").unwrap();
    let ov = compute_non_ini_overrides(&NonIniTarget::NesIni(config.clone()), &mode("fullscreen"));
    crate::ini_editor::write_ini_updates(&config, &ov.into_iter().collect()).unwrap();
    let written = std::fs::read_to_string(&config).unwrap();
    assert!(written.contains("Fullscreen = 1") && written.contains("Volume = 80") && written.contains("WindowScale = 3"), "{written}");
    assert!(compute_non_ini_overrides(&NonIniTarget::NesIni(config), &mode("windowed")).get("Display/Fullscreen").is_some_and(|v| v == "0"));

    // sm64coopdx: fullscreen true, one space between, other lines kept (its real folder is never written here)
    let sm64 = folder("sm64");
    let config = sm64.join("sm64config.txt");
    std::fs::write(&config, "fullscreen false\nwindow_w 1024\n").unwrap();
    let ov = compute_non_ini_overrides(&NonIniTarget::Sm64Config(config.clone()), &mode("borderless"));
    set(&NonIniTarget::Sm64Config(config.clone()), ov);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "fullscreen true\nwindow_w 1024\n");

    let _ = std::fs::remove_dir_all(&dir);
}

/// E-7, RN-13: ares takes neither a resolution nor an aspect for the NES, as for the
/// SNES: the preview says nothing of them.
#[test]
fn the_preview_of_an_nes_game_says_what_ares_applies() {
    let cfg = full_global();
    for platform in ["SNES", "NES"] {
        let preview = compute_emulated_preview(platform, &cfg);
        assert!(!preview.contains_key("resolution") && !preview.contains_key("aspect_ratio"), "{platform}: {preview:?}");
    }
    assert!(compute_emulated_preview("N64", &cfg).contains_key("resolution"));
}

/// Settings as a manifest offers them: an id, then each choice with what it sets.
fn offered(settings: &[(&str, &[(&str, &[(&str, &str)])])]) -> Vec<SettingDef> {
    let choice = |(label, set): &(&str, &[(&str, &str)])| SettingChoice {
        label: label.to_string(),
        set: set.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
    };
    let def = |(id, choices): &(&str, &[(&str, &[(&str, &str)])])| SettingDef {
        id: id.to_string(),
        label: id.to_string(),
        group: None,
        help: None,
        choices: choices.iter().map(choice).collect(),
        defaults: HashMap::new(),
        file: None,
    };
    settings.iter().map(def).collect()
}

/// What `game` is told when the player wants `wanted` of every game.
fn told(game: &GameEntry, wanted: impl Fn(&mut GlobalGraphicsConfig)) -> BTreeMap<String, String> {
    let mut cfg = GlobalGraphicsConfig::default();
    wanted(&mut cfg);
    compute_overrides_for_game(game, &cfg)
}

#[test]
fn a_frame_limit_never_takes_a_game_off_its_clock() {
    // REC-03: 30, 40 and 60 turned off the real time of Tears of the Kingdom and HeyListen, which then slowed down with
    // their picture, and Bananza holds no limit below 60 without it
    let mut hookshot = base_game(AdapterKind::RecompManifest, "Switch 2", Some("HeyListen/hookshot_options.ini".into()));
    hookshot.repo = Some("Sacrappy/HeyListen".into());
    let totk = base_game(AdapterKind::TotkRecomp, "Switch 2", Some("totk.ini".into()));
    let dkb = base_game(AdapterKind::DkbRecomp, "Switch 2", Some("dkb.ini".into()));
    for (limit, bananza) in [("30", "1"), ("40", "1"), ("60", "0"), ("120", "1"), ("display", "1"), ("unlimited", "1")] {
        let at = |game: &GameEntry, name: &str| told(game, |cfg| cfg.fps_limit = limit.into())[name].clone();
        assert_eq!(at(&totk, "frame rate/realtime"), "1", "{limit}");
        assert_eq!(at(&hookshot, "game_speed"), "1", "{limit}");
        assert_eq!(at(&dkb, "frame rate/realtime"), bananza, "{limit}");
    }
}

#[test]
fn a_game_is_told_only_what_it_takes() {
    // REC-09: as Savage Wind's manifest offers them
    let mut wind = base_game(AdapterKind::RecompManifest, "Switch", Some("savagewind.ini".into()));
    wind.exe_path = "savagewind.exe".into();
    wind.settings_schema = offered(&[
        ("window", &[
            ("Windowed", &[("fullscreen", "0")]),
            ("Fullscreen", &[("fullscreen", "1"), ("fullscreen_mode", "auto")]),
            ("Borderless", &[("fullscreen", "1"), ("fullscreen_mode", "borderless")]),
            ("Exclusive", &[("fullscreen", "1"), ("fullscreen_mode", "exclusive")]),
        ]),
        ("upscaler", &[("Off", &[("upscaler", "off")]), ("AMD FSR 1", &[("upscaler", "fsr1")])]),
    ]);
    for (mode, window) in [("fullscreen", "exclusive"), ("borderless", "borderless")] {
        assert_eq!(told(&wind, |cfg| cfg.display_mode = mode.into())["fullscreen_mode"], window);
    }
    assert!(told(&wind, |cfg| cfg.upscaler = "fsr3".into()).is_empty(), "FSR 1 is not what was asked for");

    // REC-10: New Super Mario Bros. U's
    let mut nsmbu = base_game(AdapterKind::RecompManifest, "Wii U", Some("settings.ini".into()));
    nsmbu.settings_schema = offered(&[
        ("vsync", &[("On", &[("vkPresentMode", "0")]), ("Low latency", &[("vkPresentMode", "1")]), ("Off", &[("vkPresentMode", "2")])]),
        ("aniso", &[("Off", &[("aniso", "0")]), ("On", &[("aniso", "1")])]),
    ]);
    assert_eq!(told(&nsmbu, |cfg| (cfg.vsync, cfg.aniso) = ("fast".into(), "16".into())).into_values().collect::<Vec<_>>(), ["1", "1"]);

    let mkw = base_game(AdapterKind::MkwRecomp, "Switch 2", Some("mkw.ini".into()));
    assert!(told(&mkw, |cfg| cfg.dlss_preset = "e".into()).is_empty(), "mkw.exe has no such model");
    let odyssey = base_game(AdapterKind::OdysseyRecomp, "Switch", Some("settings.ini".into()));
    assert_eq!(told(&odyssey, |cfg| cfg.resolution = "2160p".into())["resolution"], "100%", "of the screen, not twice that");

    // The shape alone gives the picture its size, and a size its shape
    for adapter in [AdapterKind::TotkRecomp, AdapterKind::DkbRecomp] {
        let game = base_game(adapter, "Switch 2", Some("game.ini".into()));
        let size = |resolution: &str, shape: &str| {
            let told = told(&game, |cfg| (cfg.resolution, cfg.aspect_ratio) = (resolution.into(), shape.into()));
            told.get("display/output_res").cloned()
        };
        assert_eq!(size("game", "21:9").as_deref(), Some("2560x1080"));
        assert_eq!(size("720p", "16:10").as_deref(), Some("1280x800"));
        assert_eq!(size("2160p", "32:9").as_deref(), Some("7680x2160"));
        assert_eq!(size("1440p", "game").as_deref(), Some("2560x1440"));
        assert_eq!((size("game", "game"), size("game", "auto")), (None, None));
    }
}

#[test]
fn a_game_on_its_disc_shows_what_it_is_told() {
    // REC-04: filled the screen whatever the player said, with nothing to tell it, nor to turn it off
    let mut game = base_game(AdapterKind::RecompManifest, "GameCube", None);
    game.repo = Some("TwilitRealm/dusklight".into());
    let cfg = GlobalGraphicsConfig { display_mode: "borderless".into(), ..GlobalGraphicsConfig::default() };
    let shown = preview_for_library(std::slice::from_ref(&game), &cfg).remove(0);
    assert!(shown.has_ini && shown.overrides == [("fullscreen".to_string(), "1".to_string())]);
    assert_eq!(full_screen_for(&game, &cfg), Some(true));
    assert_eq!(full_screen_for(&game, &GlobalGraphicsConfig::default()), None);
    game.use_global_graphics = false;
    assert_eq!(full_screen_for(&game, &cfg), None);
    assert!(preview_for_library(&[game], &cfg)[0].overrides.is_empty());
}

#[test]
fn a_setting_is_written_in_the_file_its_manifest_names() {
    // REC-11: in the first one, whichever it was
    let dir = std::env::temp_dir().join(format!("mango-files-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (general, graphics) = (dir.join("general.ini"), dir.join("graphics.ini"));
    std::fs::write(&general, "lang = fr\n").unwrap();
    std::fs::write(&graphics, "vsync = 0\n").unwrap();
    let mut game = base_game(AdapterKind::RecompManifest, "N64", Some(general.to_string_lossy().into_owned()));
    game.settings_schema = offered(&[("vsync", &[("Off", &[("vsync", "0")]), ("On", &[("vsync", "1")])])]);
    game.settings_schema[0].file = Some(graphics.to_string_lossy().into_owned());
    let cfg = GlobalGraphicsConfig { vsync: "on".into(), ..GlobalGraphicsConfig::default() };
    assert_eq!(preview_for_library(std::slice::from_ref(&game), &cfg)[0].overrides, [("graphics.ini: vsync".to_string(), "1".to_string())]);
    assert!(apply_to_game(&game, &cfg).unwrap());
    let text = |file: &Path| std::fs::read_to_string(file).unwrap();
    assert_eq!((text(&general), text(&graphics)), ("lang = fr\n".into(), "vsync = 1\n".into()));
    // The game set to keep its own settings: back to what it had (REC-05)
    game.use_global_graphics = false;
    assert!(apply_to_game(&game, &cfg).unwrap());
    assert_eq!((text(&general), text(&graphics)), ("lang = fr\n".into(), "vsync = 0\n".into()));
    assert!(!apply_to_game(&game, &cfg).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}
