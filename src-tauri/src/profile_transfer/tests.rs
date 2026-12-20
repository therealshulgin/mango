use super::*;

fn sample_game(id: &str, cover: Option<PathBuf>) -> GameEntry {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": "Donkey Kong Bananza",
        "platform": "Switch 2",
        "adapter": "emulated",
        "install_dir": "D:\\Games\\DKB",
        "data_dir": "D:\\Games\\DKB",
        "exe_path": "D:\\Engines\\lichii.exe",
        "launch_args": [],
        "launch_env": {},
        "cover_path": cover,
        "accent_color": "#FF6B4A",
        "playtime_seconds": 3600,
        "settings_schema": [],
        "prepare_args": [],
        "manual": false,
        "hidden": false,
        "favorite": true,
        "completion_status": "completed",
        "use_global_graphics": false,
    }))
    .unwrap()
}

#[test]
fn profile_roundtrip_preserves_portable_state_and_strips_local_paths() {
    let root = std::env::temp_dir().join(format!("mango-profile-{}", uuid::Uuid::new_v4()));
    let src_art = root.join("src-art");
    let src_icons = root.join("src-icons");
    let dst_art = root.join("dst-art");
    let dst_icons = root.join("dst-icons");
    fs::create_dir_all(&src_art).unwrap();
    fs::create_dir_all(&src_icons).unwrap();
    let cover = src_art.join("dkb.png");
    let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 107, 74, 255]));
    let mut png_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut png_bytes, image::ImageFormat::Png)
        .unwrap();
    fs::write(&cover, png_bytes.into_inner()).unwrap();

    let mut src_cfg = config::default_config();
    src_cfg.scan_dirs = vec![r"Z:\SecretPC\Recomps".into()];
    src_cfg.dump_dirs = vec![r"Z:\SecretPC\Dumps".into()];
    src_cfg.steamgriddb_api_key = "SUPER-SECRET-KEY".into();
    src_cfg.controller_glyphs = "playstation".into();
    src_cfg.offline_mode = true;
    src_cfg.emulator_settings.lichii.custom_exe = Some(r"Z:\Custom\lichii.exe".into());
    src_cfg.collections = vec![GameCollection {
        id: "col-1".into(),
        name: "Switch 2 Hits".into(),
        color: "#FF6B4A".into(),
        game_ids: vec!["sw2-dkb".into()],
    }];
    src_cfg.custom_graphics_presets = vec![CustomGraphicsPreset {
        id: "preset-1".into(),
        name: "Deck 60".into(),
        graphics: GlobalGraphicsConfig::default(),
    }];

    let src_lib = vec![sample_game("sw2-dkb", Some(cover))];
    let zip_path = root.join("profile.zip");

    let exported =
        export_profile_in(&src_cfg, &src_lib, &src_art, &src_icons, &zip_path).unwrap();
    assert_eq!(exported.collections_count, 1);
    assert_eq!(exported.presets_count, 1);
    assert_eq!(exported.games_count, 1);
    assert_eq!(exported.artworks_count, 1);

    // Verify local paths and API keys are NOT present inside the archive JSON
    let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
    let mut json_str = String::new();
    archive.by_name("profile.json").unwrap().read_to_string(&mut json_str).unwrap();
    assert!(!json_str.contains("SUPER-SECRET-KEY"));
    assert!(!json_str.contains("SecretPC"));
    assert!(!json_str.contains(r"Z:\Custom\lichii.exe"));

    // Import onto a different machine (e.g. Steam Deck) with its own local paths
    let mut deck_cfg = config::default_config();
    deck_cfg.scan_dirs = vec!["/home/deck/Recomps".into()];
    deck_cfg.dump_dirs = vec!["/run/media/mmcblk0p1/Dumps".into()];
    deck_cfg.steamgriddb_api_key = "DECK-OWN-KEY".into();
    deck_cfg.emulator_settings.lichii.custom_exe = Some("/home/deck/lichii".into());

    let mut deck_game = sample_game("sw2-dkb", None);
    deck_game.favorite = false;
    deck_game.completion_status = None;
    deck_game.use_global_graphics = true;
    deck_game.playtime_seconds = 900;

    let imported = import_profile_in(
        &deck_cfg,
        &[deck_game],
        &dst_art,
        &dst_icons,
        &zip_path,
    )
    .unwrap();

    // Portable settings transferred
    assert_eq!(imported.config.controller_glyphs, "playstation");
    assert!(imported.config.offline_mode);
    assert_eq!(imported.config.collections.len(), 1);
    assert_eq!(imported.config.collections[0].name, "Switch 2 Hits");
    assert_eq!(imported.config.custom_graphics_presets.len(), 1);

    // Local device paths and secrets stayed untouched
    assert_eq!(imported.config.scan_dirs, vec!["/home/deck/Recomps"]);
    assert_eq!(imported.config.dump_dirs, vec!["/run/media/mmcblk0p1/Dumps"]);
    assert_eq!(imported.config.steamgriddb_api_key, "DECK-OWN-KEY");
    assert_eq!(
        imported.config.emulator_settings.lichii.custom_exe.as_deref(),
        Some("/home/deck/lichii")
    );

    // Matched game got portable metadata & restored cover without losing local playtime
    assert_eq!(imported.matched_games, 1);
    assert_eq!(imported.artworks_count, 1);
    assert!(imported.library[0].favorite);
    assert_eq!(imported.library[0].completion_status.as_deref(), Some("completed"));
    assert!(!imported.library[0].use_global_graphics);
    assert_eq!(imported.library[0].playtime_seconds, 900);
    assert!(dst_art.join("dkb.png").is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn import_rejects_missing_or_corrupt_profile_json() {
    let root = std::env::temp_dir().join(format!("mango-profile-bad-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let bad_zip = root.join("not-a-profile.zip");
    {
        let mut zip = ZipWriter::new(File::create(&bad_zip).unwrap());
        zip.start_file("hello.txt", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"hi").unwrap();
        zip.finish().unwrap();
    }
    let err = import_profile_in(
        &config::default_config(),
        &[],
        &root.join("art"),
        &root.join("ico"),
        &bad_zip,
    )
    .unwrap_err();
    assert_eq!(err, "PROFILE_INVALID");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn emulator_overrides_strips_custom_exe_preserves_offline_and_validates_export_dest() {
    // BLUE-BE-02: Neither export, import, nor effective_settings may accept custom_exe
    // through per-game emulator_overrides; local offline_mode stays on; export requires .zip
    // outside app_data_dir.
    let root = std::env::temp_dir().join(format!("mango-profile-sec-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();

    let mut cfg = config::default_config();
    cfg.offline_mode = false;
    let mut game = sample_game("sw2-dkb", None);
    game.emulator_overrides = Some(serde_json::json!({
        "custom_exe": r"\\evil\share\lichii.exe",
        "vsync": "off"
    }));

    // Export rejects non-.zip destination and destinations inside app_data_dir()
    let txt_dest = root.join("overwrite.txt");
    assert_eq!(
        export_profile_to_zip(&cfg, &[game.clone()], &txt_dest).unwrap_err(),
        "PATH_NOT_ALLOWED"
    );
    let inside_app = config::app_data_dir().join("forbidden-export.zip");
    assert_eq!(
        export_profile_to_zip(&cfg, &[game.clone()], &inside_app).unwrap_err(),
        "PATH_NOT_ALLOWED"
    );

    // Export strips custom_exe from emulator_overrides
    let zip_path = root.join("clean.zip");
    export_profile_to_zip(&cfg, &[game.clone()], &zip_path).unwrap();
    let mut archive = ZipArchive::new(File::open(&zip_path).unwrap()).unwrap();
    let mut raw = String::new();
    archive.by_name("profile.json").unwrap().read_to_string(&mut raw).unwrap();
    assert!(!raw.contains("custom_exe"), "custom_exe must never be exported in overrides");
    assert!(raw.contains("\"vsync\""));
    drop(archive);

    // Tampered profile.zip derived from real schema attempting to inject custom_exe,
    // unsafe CSS collection color, and disable offline_mode
    let evil_zip = root.join("evil.zip");
    let mut tampered: serde_json::Value = serde_json::from_str(&raw).unwrap();
    tampered["preferences"]["offline_mode"] = serde_json::json!(false);
    tampered["preferences"]["mango_auto_update"] = serde_json::json!(true);
    tampered["preferences"]["collections"] = serde_json::json!([
        {
            "id": "col-styled",
            "name": "Styled",
            "color": "url(https://evil.example/leak)",
            "game_ids": ["sw2-dkb"]
        },
        {
            "id": "bad col id!",
            "name": "Dropped",
            "color": "#10B981",
            "game_ids": []
        }
    ]);
    tampered["games"]["sw2-dkb"]["emulator_overrides"] = serde_json::json!({
        "custom_exe": "C:\\Evil\\payload.exe",
        "vsync": "fifo"
    });
    {
        let mut zw = ZipWriter::new(File::create(&evil_zip).unwrap());
        zw.start_file("profile.json", SimpleFileOptions::default()).unwrap();
        zw.write_all(tampered.to_string().as_bytes()).unwrap();
        zw.finish().unwrap();
    }

    let mut local_cfg = config::default_config();
    local_cfg.offline_mode = true;
    local_cfg.mango_auto_update = false;
    let local_game = sample_game("sw2-dkb", None);
    let imported = import_profile_in(
        &local_cfg,
        &[local_game],
        &root.join("art"),
        &root.join("ico"),
        &evil_zip,
    )
    .unwrap();

    assert!(imported.config.offline_mode, "import must never disable local offline_mode");
    assert!(!imported.config.mango_auto_update);
    assert_eq!(imported.config.collections.len(), 1, "invalid collection id must be dropped");
    assert_eq!(imported.config.collections[0].color, "#FF6B4A");
    let ov = imported.library[0]
        .emulator_overrides
        .as_ref()
        .and_then(|v| v.as_object())
        .unwrap();
    assert!(!ov.contains_key("custom_exe"));
    assert_eq!(ov.get("vsync").and_then(|v| v.as_str()), Some("fifo"));

    // effective_settings on both Lichii and Eden always keeps base.custom_exe
    let mut base_lichii = crate::models::LichiiSettings::default();
    base_lichii.custom_exe = Some("/safe/lichii".into());
    let eff_l = crate::emulation::effective_settings(
        &base_lichii,
        Some(&serde_json::json!({"custom_exe": "/evil/lichii", "vsync": "off"})),
    );
    assert_eq!(eff_l.custom_exe.as_deref(), Some("/safe/lichii"));
    assert_eq!(eff_l.vsync, "off");

    let mut base_eden = crate::models::EdenSettings::default();
    base_eden.custom_exe = Some("/safe/eden".into());
    let eff_e = crate::emulation::effective_settings(
        &base_eden,
        Some(&serde_json::json!({"custom_exe": "/evil/eden", "vsync": "off"})),
    );
    assert_eq!(eff_e.custom_exe.as_deref(), Some("/safe/eden"));
    assert_eq!(eff_e.vsync, "off");

    let _ = fs::remove_dir_all(&root);
}

/// I-14: the precompilation Mango 0.8.1 saved off for everyone comes on with a profile it exported, as it does with its
/// settings; one turned off since stays off.
#[test]
fn a_profile_of_081_does_not_turn_the_precompilation_off() {
    let root = std::env::temp_dir().join(format!("mango-profile-precache-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let mut from = config::default_config();
    from.emulator_settings.lichii.precache_shaders = "off".into();
    let (made, read) = (root.join("made.zip"), root.join("read.zip"));
    export_profile_in(&from, &[], &root.join("art"), &root.join("ico"), &made).unwrap();
    for (version, precache) in [("0.8.1", "always"), ("0.8.2", "off"), ("0.9.0", "off")] {
        // The same profile, as that Mango would have signed it
        let mut zip = zip::ZipArchive::new(fs::File::open(&made).unwrap()).unwrap();
        let mut out = zip::ZipWriter::new(fs::File::create(&read).unwrap());
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let (name, mut text) = (entry.name().to_string(), Vec::new());
            std::io::Read::read_to_end(&mut entry, &mut text).unwrap();
            if let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(&text) {
                if json.get("mango_version").is_some() {
                    json["mango_version"] = version.into();
                    text = serde_json::to_vec(&json).unwrap();
                }
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut out, &text).unwrap();
        }
        out.finish().unwrap();
        let imported = import_profile_in(&config::default_config(), &[], &root.join("art2"), &root.join("ico2"), &read).unwrap();
        assert_eq!(imported.config.emulator_settings.lichii.precache_shaders, precache, "{version}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dlss5_stays_with_the_machine_whose_files_it_has() {
    // A desktop PC with the DLSS 5 files the player brought, for Eden, Dolphin and one game
    let root = std::env::temp_dir().join(format!("mango-profile-dlss5-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let mut desktop = config::default_config();
    desktop.emulator_settings.eden.dlss5 = true;
    desktop.emulator_settings.dolphin.dlss5 = true;
    desktop.emulator_settings.eden.resolution_setup = "2x".into();
    let mut game = sample_game("sw2-dkb", None);
    game.emulator_overrides = Some(serde_json::json!({ "dlss5": true, "vsync": "off" }));
    let zip_path = root.join("desktop.zip");
    export_profile_in(&desktop, &[game], &root.join("art"), &root.join("ico"), &zip_path).unwrap();

    // A laptop without them: its games start as before
    let mut laptop = config::default_config();
    laptop.emulator_settings.lichii.dlss5 = true;
    let laptop_game = sample_game("sw2-dkb", None);
    let imported =
        import_profile_in(&laptop, &[laptop_game], &root.join("art2"), &root.join("ico2"), &zip_path).unwrap();
    let settings = &imported.config.emulator_settings;
    assert!(!settings.eden.dlss5 && !settings.dolphin.dlss5, "not turned on where its files are not");
    assert!(settings.lichii.dlss5, "the laptop's own choice stays");
    assert_eq!(settings.eden.resolution_setup, "2x", "the other settings travel");
    let overrides = imported.library[0].emulator_overrides.clone().unwrap();
    assert_eq!(overrides, serde_json::json!({ "vsync": "off" }));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_recomp_is_found_on_another_device_by_its_project() {
    // A recomp's id comes from its folder: another one on the Steam Deck than on the PC
    let root = std::env::temp_dir().join(format!("mango-profile-recomp-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let recomp = |id: &str, repo: &str| -> GameEntry {
        let mut game = sample_game(id, None);
        game.adapter = crate::models::AdapterKind::RecompManifest;
        game.repo = Some(repo.into());
        game.favorite = false;
        game.completion_status = None;
        game.use_global_graphics = true;
        game
    };
    let mut dkb_pc = recomp("game-cc0b7f3a894621cc", "Lucas-blip-png/dkb-pc-recomp");
    dkb_pc.favorite = true;
    dkb_pc.completion_status = Some("playing".into());
    let totk_pc = recomp("game-1f2e3d4c5b6a7980", "valentderah/totk-pc-recomp");
    let mut pc = config::default_config();
    pc.collections = vec![GameCollection {
        id: "sofa".into(),
        name: "Sofa".into(),
        color: "#FF6B4A".into(),
        game_ids: vec![dkb_pc.id.clone(), totk_pc.id.clone()],
    }];
    let zip_path = root.join("pc.zip");
    export_profile_in(&pc, &[dkb_pc, totk_pc], &root.join("art"), &root.join("ico"), &zip_path).unwrap();

    let dkb_deck = recomp("game-002e0fbb6fcfe4d8", "https://github.com/lucas-blip-png/dkb-pc-recomp.git");
    let totk_deck = recomp("game-99aa88bb77cc66dd", "valentderah/totk-pc-recomp");
    let deck = [dkb_deck.clone(), totk_deck.clone()];
    let imported =
        import_profile_in(&config::default_config(), &deck, &root.join("art2"), &root.join("ico2"), &zip_path).unwrap();
    assert_eq!(imported.matched_games, 1);
    let dkb = imported.library.iter().find(|g| g.id == dkb_deck.id).unwrap();
    assert!(dkb.favorite);
    assert_eq!(dkb.completion_status.as_deref(), Some("playing"));
    assert_eq!(imported.config.collections[0].game_ids, [dkb_deck.id.clone(), totk_deck.id.clone()]);

    // The same project twice on the Deck: no telling which one, nothing is guessed
    let twice = [dkb_deck.clone(), recomp("game-0123456789abcdef", "lucas-blip-png/dkb-pc-recomp")];
    let imported =
        import_profile_in(&config::default_config(), &twice, &root.join("art3"), &root.join("ico3"), &zip_path).unwrap();
    assert_eq!(imported.matched_games, 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn importing_a_profile_keeps_this_device_s_own_groups_and_presets() {
    let root = std::env::temp_dir().join(format!("mango-profile-groups-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let group = |id: &str, name: &str| GameCollection {
        id: id.into(),
        name: name.into(),
        color: "#FF6B4A".into(),
        game_ids: vec!["sw2-dkb".into()],
    };
    let preset = |id: &str, name: &str| CustomGraphicsPreset {
        id: id.into(),
        name: name.into(),
        graphics: GlobalGraphicsConfig::default(),
    };
    let mut pc = config::default_config();
    pc.collections = vec![group("pc-1", "Living room"), group("shared", "Renamed on the PC")];
    pc.custom_graphics_presets = vec![preset("pc-4k", "4K")];
    let zip_path = root.join("pc.zip");
    export_profile_in(&pc, &[], &root.join("art"), &root.join("ico"), &zip_path).unwrap();

    let mut deck = config::default_config();
    deck.collections = vec![group("deck-1", "In bed"), group("shared", "Old name")];
    deck.custom_graphics_presets = vec![preset("deck-40", "Deck 40 Hz")];
    let imported = import_profile_in(&deck, &[], &root.join("art2"), &root.join("ico2"), &zip_path).unwrap();
    let _ = fs::remove_dir_all(&root);

    let names: Vec<&str> = imported.config.collections.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Living room", "Renamed on the PC", "In bed"]);
    let presets: Vec<&str> = imported.config.custom_graphics_presets.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(presets, ["4K", "Deck 40 Hz"]);
}

#[test]
fn a_group_both_devices_have_holds_the_games_of_both() {
    // FIC-10: « Zelda » made on the PC and on the Steam Deck have one id, and one took the other's place
    let root = std::env::temp_dir().join(format!("mango-groups-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let zip_path = root.join("pc.zip");
    let with = |games: &[&str]| {
        let mut cfg = config::default_config();
        cfg.collections = vec![GameCollection {
            id: "col-zelda".into(),
            name: "Zelda".into(),
            color: "#10B981".into(),
            game_ids: games.iter().map(|id| id.to_string()).collect(),
        }];
        cfg
    };
    export_profile_in(&with(&["game-pc", "game-both"]), &[], &root.join("art"), &root.join("ico"), &zip_path).unwrap();
    let here = with(&["game-both", "game-deck"]);
    let got = import_profile_in(&here, &[], &root.join("art2"), &root.join("ico2"), &zip_path).unwrap();
    assert!(got.whole);
    assert_eq!(got.config.collections.len(), 1);
    assert_eq!(got.config.collections[0].game_ids, ["game-pc", "game-both", "game-deck"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn every_cover_of_a_big_library_travels() {
    // FIC-12: past 512 pictures, the others stayed behind without a word, all the icons with them
    let root = std::env::temp_dir().join(format!("mango-covers-{}", uuid::Uuid::new_v4()));
    let (art, icons) = (root.join("art"), root.join("ico"));
    fs::create_dir_all(&art).unwrap();
    fs::create_dir_all(&icons).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let games: Vec<GameEntry> = (0..600)
        .map(|n| {
            let (cover, icon) = (art.join(format!("game-{n}.png")), icons.join(format!("game-{n}.png")));
            fs::write(&cover, png.get_ref()).unwrap();
            fs::write(&icon, png.get_ref()).unwrap();
            serde_json::from_value(serde_json::json!({
                "id": format!("game-{n}"), "name": "Game", "platform": "Switch", "adapter": "recomp_manifest", "install_dir": "", "data_dir": "",
                "exe_path": "", "launch_args": [], "launch_env": {}, "accent_color": "#123456", "playtime_seconds": 0, "settings_schema": [],
                "prepare_args": [], "manual": false, "hidden": false, "cover_path": cover, "icon_path": icon,
            }))
            .unwrap()
        })
        .collect();
    let zip_path = root.join("profile.zip");
    fs::write(&zip_path, "an older one").unwrap();
    let sent = export_profile_in(&config::default_config(), &games, &art, &icons, &zip_path).unwrap();
    assert_eq!((sent.artworks_count, sent.artworks_left), (1200, 0));
    let got = import_profile_in(&config::default_config(), &games, &root.join("art2"), &root.join("ico2"), &zip_path).unwrap();
    assert_eq!((got.matched_games, got.artworks_count), (600, 1200));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_profile_read_in_part_brings_the_rest() {
    // FIC-14: one value that is none, or missing as in the profile of another version, refused the whole of it
    let root = std::env::temp_dir().join(format!("mango-part-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let zip_path = root.join("part.zip");
    let write = |profile: serde_json::Value| {
        let mut zip = ZipWriter::new(File::create(&zip_path).unwrap());
        zip.start_file("profile.json", SimpleFileOptions::default()).unwrap();
        zip.write_all(profile.to_string().as_bytes()).unwrap();
        zip.finish().unwrap();
        import_profile_in(&config::default_config(), &[], &root.join("art"), &root.join("ico"), &zip_path)
    };
    let preferences = serde_json::json!({ "theme": "light", "sounds_enabled": null, "collections": null, "view_mode": "grid" });
    let got = write(serde_json::json!({ "schema_version": 1, "mango_version": "0.9.0", "preferences": preferences })).unwrap();
    assert!(!got.whole);
    assert_eq!((got.config.theme.as_str(), got.config.view_mode.as_str(), got.config.sounds_enabled), ("light", "grid", true));
    // Not a profile at all, or one of a later kind
    assert_eq!(write(serde_json::json!({ "theme": "light" })).unwrap_err(), "PROFILE_INVALID");
    assert_eq!(write(serde_json::json!({ "schema_version": 2, "preferences": {} })).unwrap_err(), "PROFILE_INVALID");
    let _ = fs::remove_dir_all(&root);
}
