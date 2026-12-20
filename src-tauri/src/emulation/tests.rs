use super::restore::apply_switch_restore;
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

/// The player's own Lichii or Eden chosen as custom executable: Mango goes where it keeps its data
/// itself (path_util.cpp) and never makes it portable with a `user/` beside its exe, which would
/// hide its saves, NAND, mods and settings from it. Paths alone here: nothing is written.
#[test]
fn a_custom_exe_is_never_made_portable() {
    let root = std::env::temp_dir().join(format!("mango-sw-udir-{}", uuid::Uuid::new_v4()));
    let ext_dir = root.join("external-lichii");
    let managed_dir = root.join("managed-lichii");
    std::fs::create_dir_all(&ext_dir).unwrap();
    let custom_exe = ext_dir.join(if cfg!(windows) { "lichii.exe" } else { "lichii" });
    std::fs::write(&custom_exe, b"bin").unwrap();

    // Installed as usual: %APPDATA%\lichii, or ~/.local/share/lichii under Linux
    let own = dirs::data_dir().unwrap().join("lichii");
    let settings = match cfg!(windows) {
        true => own.join("config").join("qt-config.ini"),
        false => dirs::config_dir().unwrap().join("lichii").join("qt-config.ini"),
    };
    let user = switch_user_dir("Switch 2", Some(&custom_exe), &managed_dir);
    let cfg_ini = switch_config_path("Switch 2", Some(&custom_exe), &managed_dir);
    // Mango's own copy, as the library gives its exe, before its first game
    let managed = switch_user_dir("Switch 2", Some(&managed_dir.join("lichii.exe")), &managed_dir);
    assert_eq!(managed, managed_dir.join("user"));
    // Portable already: its own `user/`
    std::fs::create_dir_all(ext_dir.join("user")).unwrap();
    let portable = switch_user_dir("Switch 2", Some(&custom_exe), &managed_dir);
    let portable_ini = switch_config_path("Switch 2", Some(&custom_exe), &managed_dir);
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(user, own);
    assert_eq!(cfg_ini, settings);
    assert_eq!(portable, ext_dir.join("user"));
    assert_eq!(portable_ini, ext_dir.join("user").join("config").join("qt-config.ini"));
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
        exe: None,
        previous_frame_gen: None,
    };
    persist_switch_restore_journal(&journal, &snap).unwrap();
    assert!(journal.is_file());

    replay_pending_switch_restore_at(&journal);
    assert!(!journal.exists(), "journal should be removed after replay");
    let restored = switch_ini::QtIni::load_for_write(&ini_path).unwrap();
    assert_eq!(switch_ini::get_disabled_addons(&restored, tid), vec!["Update"]);
    // Docked, as Eden reads it: a number
    assert_eq!(restored.get("System", "use_docked_mode").as_deref(), Some("1"));

    let _ = std::fs::remove_dir_all(&root);
}

/// G-8: Lichii's frame generation, cut for a game DLSS 5 does not run in after all, is back before it starts; what else
/// the session changed is still put back after it.
#[test]
fn frame_generation_comes_back_when_dlss_5_does_not_run() {
    let root = std::env::temp_dir().join(format!("mango-sw-framegen-{}", uuid::Uuid::new_v4()));
    let ini_path = root.join("user").join("config").join("qt-config.ini");
    let mut ini = switch_ini::QtIni::default();
    ini.set_global("Renderer", "frame_gen", "false");
    ini.set_global("System", "use_docked_mode", "1");
    write_atomic(&ini_path, ini.render().as_bytes()).unwrap();
    let snap = SwitchSessionRestore {
        ini_path: ini_path.clone(),
        title_id: None,
        previous_disabled: None,
        previous_docked: None,
        exe: None,
        previous_frame_gen: Some("true".into()),
    };
    let now = || switch_ini::QtIni::load_for_write(&ini_path).unwrap();
    assert_eq!(super::restore::give_back_frame_gen(Some(snap.clone())), None, "nothing left for after the game");
    assert_eq!(now().get("Renderer", "frame_gen").as_deref(), Some("true"));
    assert_eq!(now().get("System", "use_docked_mode").as_deref(), Some("1"));
    let docked = SwitchSessionRestore { previous_docked: Some("0".into()), ..snap };
    let left = super::restore::give_back_frame_gen(Some(docked)).unwrap();
    assert_eq!((left.previous_frame_gen, left.previous_docked.as_deref()), (None, Some("0")));
    assert_eq!(super::restore::give_back_frame_gen(None), None);
    let _ = std::fs::remove_file(journal_for(&ini_path));
    let _ = std::fs::remove_dir_all(&root);
}

/// A player who plays handheld starts a game once docked: what is put back after it is handheld,
/// as Eden v0.2.1 reads it (`SwitchableSetting<ConsoleMode>`, `std::stoll`: "false" fails and
/// gives Docked, its default).
#[test]
fn handheld_is_put_back_after_a_docked_session_as_eden_reads_it() {
    let root = std::env::temp_dir().join(format!("mango-sw-docked-{}", uuid::Uuid::new_v4()));
    let ini_path = root.join("user").join("config").join("qt-config.ini");
    let handheld = crate::models::EdenSettings { docked_mode: false, ..Default::default() };
    let mut ini = switch_ini::QtIni::default();
    eden::apply_to_ini(&mut ini, &handheld, &GlobalGraphicsConfig::default(), "fr", &[], &[]);
    let before = ini.get("System", "use_docked_mode");
    assert_eq!(before.as_deref(), Some("0"));
    // The session docked, then the journal Mango keeps and replays after it: "false", as earlier
    // builds kept it for a handheld player, or "0"
    ini.set_global("System", "use_docked_mode", "1");
    write_atomic(&ini_path, ini.render().as_bytes()).unwrap();
    for previous in ["false", "0"] {
        let snap = SwitchSessionRestore {
            ini_path: ini_path.clone(),
            title_id: None,
            previous_disabled: None,
            previous_docked: Some(previous.to_string()),
            exe: None,
            previous_frame_gen: None,
        };
        apply_switch_restore(&snap).unwrap();
        let after = switch_ini::QtIni::load_for_write(&ini_path).unwrap().get("System", "use_docked_mode");
        assert_eq!(after, before, "put back from {previous:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A session journal waits while its emulator runs: put back then, the emulator would write its own settings
/// over it as it closes, and the mods would stay off. Each emulator has its own.
#[test]
fn a_session_journal_waits_for_its_emulator_to_close() {
    let root = std::env::temp_dir().join(format!("mango-sw-wait-{}", uuid::Uuid::new_v4()));
    let ini_path = root.join("eden").join("user").join("config").join("qt-config.ini");
    std::fs::create_dir_all(ini_path.parent().unwrap()).unwrap();
    let mut ini = switch_ini::QtIni::default();
    ini.set_global("System", "use_docked_mode", "1");
    write_atomic(&ini_path, ini.render().as_bytes()).unwrap();
    let docked = || switch_ini::QtIni::load_for_write(&ini_path).unwrap().get("System", "use_docked_mode");
    let snap = |exe: std::path::PathBuf| SwitchSessionRestore {
        ini_path: ini_path.clone(),
        title_id: None,
        previous_disabled: None,
        previous_docked: Some("0".into()),
        exe: Some(exe),
        previous_frame_gen: None,
    };
    let journal = root.join("pending-switch-restore-test.json");
    // Its emulator runs: here, the very program of this test
    persist_switch_restore_journal(&journal, &snap(std::env::current_exe().unwrap())).unwrap();
    replay_pending_switch_restore_at(&journal);
    let (kept, while_on) = (journal.exists(), docked());
    // Closed: put back, then gone
    persist_switch_restore_journal(&journal, &snap(root.join("eden").join("eden.exe"))).unwrap();
    replay_pending_switch_restore_at(&journal);
    let (gone, after) = (!journal.exists(), docked());
    let lichii = root.join("lichii").join("user").join("config").join("qt-config.ini");
    let _ = std::fs::remove_dir_all(&root);
    assert!(kept, "kept while its emulator runs");
    assert_eq!(while_on.as_deref(), Some("1"));
    assert!(gone);
    assert_eq!(after.as_deref(), Some("0"));
    assert_ne!(journal_for(&ini_path), journal_for(&lichii));
}

/// One frame generation at a time: a Switch 2 game DLSS 5 runs in has Lichii's own frame generation off, and the
/// player's value is put back after it. Off already, or without DLSS 5, nothing changes; the settings kept in Mango
/// never do.
#[test]
fn lichii_frame_generation_is_off_beside_dlss5_and_put_back_after() {
    let global = GlobalGraphicsConfig::default();
    let generating = GlobalGraphicsConfig { frame_gen: "2x".into(), ..GlobalGraphicsConfig::default() };
    let mut on = crate::models::LichiiSettings { frame_gen: "on".into(), ..Default::default() };
    assert_eq!(lichii::frame_gen_off_for_dlss5(&mut on.clone(), &global, false), None);
    let put_back = lichii::frame_gen_off_for_dlss5(&mut on, &global, true);
    assert_eq!(put_back.as_deref(), Some("true"));
    assert_eq!(on.frame_gen, "off");
    let mut from_global = crate::models::LichiiSettings::default();
    assert_eq!(lichii::frame_gen_off_for_dlss5(&mut from_global, &generating, true).as_deref(), Some("true"));
    let mut off = crate::models::LichiiSettings { frame_gen: "off".into(), ..Default::default() };
    assert_eq!(lichii::frame_gen_off_for_dlss5(&mut off, &generating, true), None);
    assert_eq!(off.frame_gen, "off");

    let root = std::env::temp_dir().join(format!("mango-lichii-fg-{}", uuid::Uuid::new_v4()));
    let ini_path = root.join("lichii").join("user").join("config").join("qt-config.ini");
    let mut ini = switch_ini::QtIni::default();
    lichii::apply_to_ini(&mut ini, &on, &global, "fr", &[], &[]);
    assert_eq!(ini.get("Renderer", "frame_gen").as_deref(), Some("false"), "off for the game");
    write_atomic(&ini_path, ini.render().as_bytes()).unwrap();
    let snap = SwitchSessionRestore {
        ini_path: ini_path.clone(),
        title_id: None,
        previous_disabled: None,
        previous_docked: None,
        exe: None,
        previous_frame_gen: put_back,
    };
    apply_switch_restore(&snap).unwrap();
    let after = switch_ini::QtIni::load_for_write(&ini_path).unwrap().get("Renderer", "frame_gen");
    assert_eq!(after.as_deref(), Some("true"), "put back after it");
    // A journal an earlier Mango wrote, without the field, puts nothing back
    let older: SwitchSessionRestore =
        serde_json::from_str(r#"{"ini_path":"x","title_id":null,"previous_disabled":null,"previous_docked":null}"#).unwrap();
    assert_eq!(older.previous_frame_gen, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn damaged_settings_of_gopher64_stop_nothing() {
    // EMU-03: an empty or cut config.json refused each save and each N64 game. gopher64 makes it anew as it starts
    let dir = std::env::temp_dir().join(format!("mango-g64-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    let settings = gopher64::resolve(&Default::default(), &display_for(&GlobalGraphicsConfig::default(), 1080), None);
    assert_eq!(write_engine_config(&path, &settings), Ok(false));
    for text in ["", "{\"video\":{\"upscale\":4,", "[1, 2]", "\0\0\0\0"] {
        std::fs::write(&path, text).unwrap();
        assert_eq!(write_engine_config(&path, &settings), Ok(false), "{text:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "left to gopher64");
    }
    std::fs::write(&path, include_str!("fixtures/gopher64-1.2.4-config.json")).unwrap();
    assert_eq!(write_engine_config(&path, &settings), Ok(true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_game_keeps_its_choices_under_the_names_ares_has() {
    // EMU-01: made with 0.8.2, for a game and for all of them
    let game = serde_json::json!({ "output": "Center", "aspect_correction": "Pixel", "run_ahead": true });
    let own = serde_json::json!({ "output": "Integer", "aspect_correction": "None", "run_ahead": true });
    assert_eq!(sanitize_emulator_overrides(Some(game.clone())), Some(own.clone()));
    let all: crate::models::EmulatorSettingsConfig =
        serde_json::from_value(serde_json::json!({ "ares": { "video_driver": "GDI", "audio_driver": "XAudio2" } })).unwrap();
    assert_eq!((all.ares.video_driver.as_str(), all.ares.audio_driver.as_str()), ("OpenGL 3.2", "XAudio 2.9"));
    let with_its_own = effective_settings(&all.ares, Some(&game));
    assert_eq!((with_its_own.output.as_str(), with_its_own.aspect_correction.as_str()), ("Integer", "None"));
}
