use super::*;

#[test]
fn creates_preserves_and_updates_shortcuts_vdf_idempotently() {
    let root = std::env::temp_dir().join(format!("mango-steam-{}", uuid::Uuid::new_v4()));
    let profile = root.join("userdata/12345678/config");
    fs::create_dir_all(&profile).unwrap();

    // Seed an existing non-Steam game shortcut
    let existing_entry = VdfVal::Map(vec![
        (b("appid"), VdfVal::U32(0x8000_1234)),
        (b("AppName"), VdfVal::Str(b("Other Game"))),
        (b("Exe"), VdfVal::Str(b("\"/opt/other\""))),
    ]);
    let mut seed = Vec::new();
    write_map(
        &mut seed,
        &[(b("shortcuts"), VdfVal::Map(vec![(b("0"), existing_entry)]))],
    );
    fs::write(profile.join("shortcuts.vdf"), &seed).unwrap();

    let exe1 = root.join("Mango-v1.AppImage");
    let res1 = install_in_steam_root(&root, &exe1).unwrap();
    assert_eq!(res1.updated_profiles, 1);
    assert_ne!(res1.app_id & 0x8000_0000, 0);
    assert!(profile.join("shortcuts.vdf.bak").is_file());
    assert!(profile.join(format!("grid/{}p.png", res1.app_id)).is_file());

    // Re-running with a new Mango path updates Mango in-place without duplicating or losing Other Game
    let exe2 = root.join("Mango-v2.AppImage");
    let res2 = install_in_steam_root(&root, &exe2).unwrap();
    assert_eq!(res2.updated_profiles, 1);

    let final_bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
    let mut pos = 0;
    let parsed = parse_map(&final_bytes, &mut pos).unwrap();
    let VdfVal::Map(shortcuts) = &parsed[0].1 else {
        panic!("expected shortcuts map");
    };
    assert_eq!(shortcuts.len(), 2, "must preserve Other Game and keep exactly one Mango");
    let mango_vdf = &shortcuts[1].1;
    let VdfVal::Map(fields) = mango_vdf else {
        panic!("expected mango map");
    };
    let exe_field = fields
        .iter()
        .find_map(|(k, v)| key_eq_ci(k, "Exe").then_some(v))
        .unwrap();
    assert_eq!(exe_field, &VdfVal::Str(b(&format!("\"{}\"", exe2.display()))));

    // Empty root without userdata fails cleanly with coded error
    let missing = root.join("no-steam");
    assert_eq!(install_in_steam_root(&missing, &exe2).unwrap_err(), "STEAM_NOT_FOUND");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn preserves_sparse_indices_cp1252_bytes_and_custom_mango_fields() {
    // BLUE-BE-04: Sparse keys ["0", "2"] with raw CP1252 bytes and typed fields must never
    // collide on index "2" or corrupt non-UTF-8 bytes; updating Mango preserves LaunchOptions & tags.
    let root = std::env::temp_dir().join(format!("mango-steam-sparse-{}", uuid::Uuid::new_v4()));
    let profile = root.join("userdata/999999/config");
    fs::create_dir_all(&profile).unwrap();

    let cp1252_name = b"Pok\xe9mon Colosseum".to_vec(); // raw 0xE9 byte (invalid UTF-8)
    let entry0 = VdfVal::Map(vec![
        (b("appid"), VdfVal::U32(0x8000_0001)),
        (b("AppName"), VdfVal::Str(b("Zero"))),
        (b("Exe"), VdfVal::Str(b("\"/opt/zero\""))),
    ]);
    let entry2 = VdfVal::Map(vec![
        (b("appid"), VdfVal::U32(0x8000_0002)),
        (b("AppName"), VdfVal::Str(cp1252_name.clone())),
        (b("Exe"), VdfVal::Str(b("\"/opt/poke\""))),
        (b("CustomFloat"), VdfVal::Fixed4(0x03, [0x00, 0x00, 0x80, 0x3F])),
    ]);
    let mut seed = Vec::new();
    write_map(
        &mut seed,
        &[(
            b("shortcuts"),
            VdfVal::Map(vec![(b("0"), entry0), (b("2"), entry2)]),
        )],
    );
    fs::write(profile.join("shortcuts.vdf"), &seed).unwrap();

    let exe1 = root.join("Mango-1.exe");
    install_in_steam_root(&root, &exe1).unwrap();

    // Read back, verify Mango got key "3", entry "2" still holds raw CP1252 bytes untouched,
    // and inject user LaunchOptions + tags into Mango's entry before re-running.
    let bytes1 = fs::read(profile.join("shortcuts.vdf")).unwrap();
    let mut pos = 0;
    let mut parsed1 = parse_map(&bytes1, &mut pos).unwrap();
    {
        let VdfVal::Map(shortcuts) = &mut parsed1[0].1 else {
            panic!("expected shortcuts map");
        };
        assert_eq!(shortcuts.len(), 3);
        assert_eq!(shortcuts[1].0, b("2"));
        assert_eq!(shortcuts[2].0, b("3"), "sparse indices [0, 2] must place Mango at 3");
        let VdfVal::Map(fields2) = &shortcuts[1].1 else {
            panic!("expected map for entry 2");
        };
        let raw_name = fields2
            .iter()
            .find_map(|(k, v)| key_eq_ci(k, "AppName").then_some(v))
            .unwrap();
        assert_eq!(raw_name, &VdfVal::Str(cp1252_name.clone()));

        // Customize Mango's entry with user-set LaunchOptions and tags
        let VdfVal::Map(mango_fields) = &mut shortcuts[2].1 else {
            panic!("expected mango map");
        };
        set_or_push_field(mango_fields, "LaunchOptions", VdfVal::Str(b("PROTON_LOG=1 %command%")));
        set_or_push_field(
            mango_fields,
            "tags",
            VdfVal::Map(vec![(b("0"), VdfVal::Str(b("Nintendo")))]),
        );
    }
    let mut customized = Vec::new();
    write_map(&mut customized, &parsed1);
    fs::write(profile.join("shortcuts.vdf"), &customized).unwrap();

    // Updating Mango's path must preserve LaunchOptions, tags, and entry "2"'s CP1252 bytes
    let exe2 = root.join("Mango-2.exe");
    install_in_steam_root(&root, &exe2).unwrap();

    let bytes2 = fs::read(profile.join("shortcuts.vdf")).unwrap();
    let mut pos2 = 0;
    let parsed2 = parse_map(&bytes2, &mut pos2).unwrap();
    let VdfVal::Map(shortcuts2) = &parsed2[0].1 else {
        panic!("expected shortcuts map");
    };
    assert_eq!(shortcuts2.len(), 3);
    let VdfVal::Map(mango_after) = &shortcuts2[2].1 else {
        panic!("expected mango map");
    };
    assert_eq!(
        mango_after.iter().find_map(|(k, v)| key_eq_ci(k, "LaunchOptions").then_some(v)),
        Some(&VdfVal::Str(b("PROTON_LOG=1 %command%")))
    );
    assert_eq!(
        mango_after.iter().find_map(|(k, v)| key_eq_ci(k, "tags").then_some(v)),
        Some(&VdfVal::Map(vec![(b("0"), VdfVal::Str(b("Nintendo")))]))
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn adds_and_updates_individual_game_shortcut_in_steam() {
    let root = std::env::temp_dir().join(format!("mango-steam-game-{}", uuid::Uuid::new_v4()));
    let profile = root.join("userdata/424242/config");
    let game_dir = root.join("game");
    fs::create_dir_all(&profile).unwrap();
    fs::create_dir_all(&game_dir).unwrap();

    let cover = game_dir.join("cover.png");
    fs::write(&cover, MANGO_ICON_PNG).unwrap();

    let mut game: crate::models::GameEntry = serde_json::from_value(serde_json::json!({
        "id": "sw2-040074a01bf12000",
        "name": "Donkey Kong Bananza",
        "platform": "Switch 2",
        "adapter": "emulated",
        "install_dir": game_dir.to_string_lossy(),
        "data_dir": game_dir.to_string_lossy(),
        "exe_path": "",
        "launch_args": [],
        "launch_env": {},
        "cover_path": cover.to_string_lossy(),
        "accent_color": "#FF6B4A",
        "playtime_seconds": 0,
        "settings_schema": [],
        "prepare_args": [],
        "manual": false,
        "hidden": false
    }))
    .unwrap();

    let exe = root.join("Mango.exe");
    let res1 = install_game_in_steam_root(&root, &exe, &game).unwrap();
    assert_eq!(res1.updated_profiles, 1);
    assert!(profile.join(format!("grid/{}p.png", res1.app_id)).is_file());
    assert!(profile.join(format!("grid/{}.png", res1.app_id)).is_file());

    // Renaming the game updates the same --play <id> entry in-place without duplicating it
    game.name = "DK Bananza".into();
    let res2 = install_game_in_steam_root(&root, &exe, &game).unwrap();
    assert_eq!(res2.updated_profiles, 1);

    let bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
    let mut pos = 0;
    let parsed = parse_map(&bytes, &mut pos).unwrap();
    let VdfVal::Map(shortcuts) = &parsed[0].1 else {
        panic!("expected shortcuts map");
    };
    assert_eq!(shortcuts.len(), 1);
    let VdfVal::Map(fields) = &shortcuts[0].1 else {
        panic!("expected game map");
    };
    assert_eq!(
        fields.iter().find_map(|(k, v)| key_eq_ci(k, "AppName").then_some(v)),
        Some(&VdfVal::Str(b("DK Bananza")))
    );
    assert_eq!(
        fields.iter().find_map(|(k, v)| key_eq_ci(k, "LaunchOptions").then_some(v)),
        Some(&VdfVal::Str(b("--play sw2-040074a01bf12000")))
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn refuses_overwrite_when_shortcuts_vdf_unreadable_and_propagates_real_errors() {
    let root = std::env::temp_dir().join(format!("mango-steam-unreadable-{}", uuid::Uuid::new_v4()));
    let profile = root.join("userdata/111111/config");
    fs::create_dir_all(&profile).unwrap();

    // Replacing shortcuts.vdf with a directory simulates an unreadable path (IsADirectory / AccessDenied)
    let vdf_dir = profile.join("shortcuts.vdf");
    fs::create_dir_all(&vdf_dir).unwrap();
    let exe = root.join("Mango.exe");
    let err = install_in_steam_root(&root, &exe).unwrap_err();
    assert!(err.starts_with("FILE_READ_FAILED|"), "unexpected err: {err}");
    assert!(vdf_dir.is_dir(), "unreadable shortcuts.vdf must not be replaced");

    // Second profile corrupt VDF stops first profile from being mutated (two-phase write)
    let root2 = std::env::temp_dir().join(format!("mango-steam-2phase-{}", uuid::Uuid::new_v4()));
    let p1 = root2.join("userdata/100001/config");
    let p2 = root2.join("userdata/100002/config");
    fs::create_dir_all(&p1).unwrap();
    fs::create_dir_all(&p2).unwrap();
    fs::write(p2.join("shortcuts.vdf"), b"\x00shortcuts\x00\xFFinvalid").unwrap();
    let err2 = install_in_steam_root(&root2, &exe).unwrap_err();
    assert_eq!(err2, "SHORTCUTS_VDF_INVALID");
    assert!(
        !p1.join("shortcuts.vdf").exists(),
        "first profile must remain untouched when second profile fails parse"
    );

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&root2);
}

#[test]
fn sanitizes_nul_in_tags_bounds_vdf_depth_and_rejects_truncated_nested_map() {
    // Depth > 16 is rejected cleanly without stack overflow
    let mut deep = Vec::new();
    for _ in 0..20 {
        deep.push(VDF_MAP);
        deep.extend_from_slice(b"a\0");
    }
    let mut pos = 0;
    assert_eq!(parse_map(&deep, &mut pos).unwrap_err(), "SHORTCUTS_VDF_INVALID");

    // Truncated nested map missing VDF_END before EOF is rejected
    let truncated = b"\x00shortcuts\x00\x000\x00\x01AppName\x00Game\x00";
    let mut pos2 = 0;
    assert_eq!(parse_map(truncated, &mut pos2).unwrap_err(), "SHORTCUTS_VDF_INVALID");

    // Embedded NULs in write_cstr_bytes and control chars in platform are stripped
    let mut out = Vec::new();
    write_cstr_bytes(&mut out, b"bad\0tag");
    assert_eq!(out, b"badtag\0");

    let (vdf_bytes, _) = upsert_game_shortcut_bytes(
        None,
        Path::new("/opt/Mango"),
        Path::new("/opt/icon.png"),
        "Game\0Name",
        "game-1",
        "--play game-1",
        "Switch\0\n2",
    )
    .unwrap();
    let mut pos3 = 0;
    assert!(parse_map(&vdf_bytes, &mut pos3).is_ok());
}

#[test]
fn a_picture_chosen_in_steam_stays_when_the_game_is_added_again() {
    let root = std::env::temp_dir().join(format!("mango-steam-picture-{}", uuid::Uuid::new_v4()));
    let grid = root.join("userdata/424242/config/grid");
    let game_dir = root.join("game");
    fs::create_dir_all(&grid).unwrap();
    fs::create_dir_all(&game_dir).unwrap();
    let png = |rgba: [u8; 4]| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(4, 6, image::Rgba(rgba)))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    };
    let cover = game_dir.join("cover.png");
    fs::write(&cover, png([230, 0, 18, 255])).unwrap();
    let mut game: crate::models::GameEntry = serde_json::from_value(serde_json::json!({
        "id": "sw2-040074a01bf12000", "name": "Donkey Kong Bananza", "platform": "Switch 2",
        "adapter": "emulated", "install_dir": game_dir, "data_dir": game_dir, "exe_path": "",
        "launch_args": [], "launch_env": {}, "cover_path": cover, "accent_color": "#FF6B4A",
        "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false
    }))
    .unwrap();
    let exe = root.join("Mango.exe");
    let first = install_game_in_steam_root(&root, &exe, &game).unwrap();
    let (portrait, wide) = (grid.join(format!("{}p.png", first.app_id)), grid.join(format!("{}.png", first.app_id)));

    // Another cover in Mango, added again: Mango's own pictures follow it
    let second_cover = png([0, 120, 215, 255]);
    fs::write(&cover, &second_cover).unwrap();
    install_game_in_steam_root(&root, &exe, &game).unwrap();
    assert_eq!(fs::read(&portrait).unwrap(), second_cover);

    // A picture chosen in Steam (or by a SteamGridDB plugin), then the game renamed and added again
    fs::write(&portrait, b"chosen in Steam").unwrap();
    game.name = "DK Bananza".into();
    fs::write(&cover, png([0, 160, 60, 255])).unwrap();
    install_game_in_steam_root(&root, &exe, &game).unwrap();
    let kept = fs::read(&portrait).unwrap();
    let followed = fs::read(&wide).unwrap();
    let _ = fs::remove_dir_all(&root);
    assert_eq!(kept, b"chosen in Steam");
    assert_eq!(followed, png([0, 160, 60, 255]), "the picture Mango gave still follows the cover");
}

#[test]
fn preserves_existing_appid_avoids_mango_game_collision_and_caps_cover_image() {
    let root = std::env::temp_dir().join(format!("mango-steam-collide-{}", uuid::Uuid::new_v4()));
    let profile = root.join("userdata/55555/config");
    fs::create_dir_all(&profile).unwrap();

    let game: crate::models::GameEntry = serde_json::from_value(serde_json::json!({
        "id": "game-mango-title",
        "name": "Mango",
        "platform": "N64",
        "adapter": "recomp_manifest",
        "install_dir": root.to_string_lossy(),
        "data_dir": root.to_string_lossy(),
        "exe_path": "",
        "launch_args": [],
        "launch_env": {},
        "accent_color": "#FF6B4A",
        "playtime_seconds": 0,
        "settings_schema": [],
        "prepare_args": [],
        "manual": false,
        "hidden": false
    }))
    .unwrap();

    let exe1 = root.join("Mango-v1.exe");
    let exe2 = root.join("Mango-v2.exe");

    // Add a game literally named "Mango", then add Mango itself -> MUST stay 2 separate entries!
    let g1 = install_game_in_steam_root(&root, &exe1, &game).unwrap();
    let m1 = install_in_steam_root(&root, &exe1).unwrap();
    // Updating Mango to a new path preserves its original appid
    let m2 = install_in_steam_root(&root, &exe2).unwrap();
    assert_eq!(m2.app_id, m1.app_id, "existing non-zero appid must be preserved on move");

    // Updating the game with a new name preserves its original appid too
    let mut renamed = game.clone();
    renamed.name = "Mango DX".into();
    let g2 = install_game_in_steam_root(&root, &exe2, &renamed).unwrap();
    assert_eq!(g2.app_id, g1.app_id, "existing game appid must be preserved on rename");

    let bytes = fs::read(profile.join("shortcuts.vdf")).unwrap();
    let mut pos = 0;
    let parsed = parse_map(&bytes, &mut pos).unwrap();
    let VdfVal::Map(shortcuts) = &parsed[0].1 else {
        panic!("expected shortcuts map");
    };
    assert_eq!(shortcuts.len(), 2, "game named Mango and Mango launcher must never collide");

    // Oversized cover (> 20 MiB) or invalid cover returns None instead of panicking/OOM
    let mut bad_cover_game = game.clone();
    let bad_png = root.join("corrupt.png");
    fs::write(&bad_png, b"not-a-valid-image").unwrap();
    bad_cover_game.cover_path = Some(bad_png.to_string_lossy().into_owned());
    assert!(read_game_cover_png(&bad_cover_game).is_none());

    let _ = fs::remove_dir_all(&root);
}
