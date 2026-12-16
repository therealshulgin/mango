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
