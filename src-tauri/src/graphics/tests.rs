use super::*;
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
    assert!(!apply_to_game(&ship, &mode("game")).unwrap(), "left to the game");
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
    assert!(std::fs::read_to_string(pd.join("pd.ini")).unwrap().starts_with("[Video]\nDefaultFullscreen=0\nExclusiveFullscreen=0\n"));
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

    // DKR-R: window_mode=1 in its settings, as it writes them (its real folder is never written here)
    let dkr = folder("dkr");
    let settings = dkr.join("dkr-port-settings.ini");
    std::fs::write(&settings, "language=fr\nwindow_mode=0\ndisplay_aspect=1\n").unwrap();
    let ov = compute_non_ini_overrides(&NonIniTarget::DkrSettings(settings.clone()), &mode("borderless"));
    patch_plain_kv_file(&settings, &ov, '=', "=").unwrap();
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
    patch_plain_kv_file(&config, &ov, ' ', " ").unwrap();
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
