use super::*;

#[test]
fn qt_ini_writes_default_false_and_preserves_unknown_sections() {
    let original = "[DisabledAddOns]\nsize=1\n1\\title_id=123\n\n[Renderer]\nresolution_setup\\default=true\nresolution_setup=3\ncustom_note=keep\n";
    let mut ini = QtIni::parse(original);
    ini.set_global("Renderer", "resolution_setup", "6");
    ini.set_global("UI", "confirmStop", "2");
    let rendered = ini.render();

    let parsed = QtIni::parse(&rendered);
    assert_eq!(parsed.get("DisabledAddOns", "size").as_deref(), Some("1"));
    assert_eq!(parsed.get("Renderer", "custom_note").as_deref(), Some("keep"));
    assert_eq!(parsed.get("Renderer", "resolution_setup").as_deref(), Some("6"));
    assert_eq!(
        parsed.get("Renderer", "resolution_setup\\default").as_deref(),
        Some("false")
    );
    assert_eq!(parsed.get("UI", "confirmStop").as_deref(), Some("2"));
    assert_eq!(parsed.get("UI", "confirmStop\\default").as_deref(), Some("false"));
}

#[test]
fn custom_ini_writes_all_three_override_keys() {
    let mut ini = QtIni::default();
    ini.set_custom("Renderer", "resolution_setup", "6");
    let text = ini.render();
    assert!(text.contains("resolution_setup\\use_global=false\n"));
    assert!(text.contains("resolution_setup\\default=false\n"));
    assert!(text.contains("resolution_setup=6\n"));
}

#[test]
fn fsr_sharpness_formula_matches_lichii_and_eden() {
    assert_eq!(fsr_sharpness_to_raw(0), 200);
    assert_eq!(fsr_sharpness_to_raw(88), 24);
    assert_eq!(fsr_sharpness_to_raw(100), 0);
    assert_eq!(fsr_sharpness_to_raw(150), 0);
}

#[test]
fn sdl_guid_crc_zeroing_and_controls_binding() {
    assert_eq!(
        zero_sdl_guid_crc("0300bb977e0500000920000000026803").as_deref(),
        Some("030000007e0500000920000000026803")
    );
    let pad = Pad {
        device: "0300bb977e0500000920000000026803/0".into(),
        mapping: "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b11".into(),
    };
    let mut ini = QtIni::default();
    write_controls(&mut ini, &[], &[pad], true, true, true, false);
    assert_eq!(
        ini.get("Controls", "player_0_button_a").as_deref(),
        Some("engine:sdl,button:1,port:0,guid:030000007e0500000920000000026803")
    );
    assert_eq!(
        ini.get("Controls", "player_0_button_zl").as_deref(),
        Some("engine:sdl,invert:+,port:0,guid:030000007e0500000920000000026803,axis:4,threshold:0.500000")
    );
    assert_eq!(
        ini.get("Controls", "player_0_button_dup").as_deref(),
        Some("engine:sdl,direction:up,port:0,guid:030000007e0500000920000000026803,hat:0")
    );
    assert_eq!(ini.get("Controls", "player_0_type").as_deref(), Some("0"));
    assert_eq!(ini.get("Controls", "player_1_connected").as_deref(), Some("false"));
}

#[test]
fn recursive_keys_and_firmware_zip_sync_safely() {
    use std::io::Write;

    let root = std::env::temp_dir().join(format!("mango-sw-sync-{}", uuid::Uuid::new_v4()));
    let dumps = root.join("dumps");
    let nested_keys = dumps.join("Switch").join("System").join("Keys");
    fs::create_dir_all(&nested_keys).unwrap();
    fs::write(nested_keys.join("prod.keys"), b"master_key_00 = 00").unwrap();

    // Build a firmware zip with 22 valid .nca entries plus a malicious traversal entry
    let zip_path = dumps.join("Firmware 19.0.1.zip");
    {
        let file = fs::File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..22 {
            zip.start_file(format!("Firmware/{i:032x}.nca"), opts).unwrap();
            zip.write_all(b"nca").unwrap();
        }
        zip.start_file("../../evil.txt", opts).unwrap();
        zip.write_all(b"bad").unwrap();
        zip.finish().unwrap();
    }

    let user_dir = root.join("user");
    let found_keys = crate::dumps::files_named(&[dumps.to_string_lossy().into_owned()], &["prod.keys"]);
    assert_eq!(found_keys, [nested_keys.join("prod.keys")]);

    let dest_fw = firmware_dir(&user_dir);
    assert!(extract_firmware_zip(&zip_path, &dest_fw));
    assert_eq!(firmware_count(&user_dir), 22);
    assert!(!root.join("evil.txt").exists(), "traversal entry was ignored");

    let mut ini = QtIni::default();
    write_game_dirs(&mut ini, &[dumps.to_string_lossy().into_owned()]);
    assert_eq!(ini.get("UI", "Paths\\gamedirs\\size").as_deref(), Some("1"));
    assert_eq!(ini.get("UI", "Paths\\gamedirs\\1\\deep_scan").as_deref(), Some("true"));

    let _ = fs::remove_dir_all(&root);
}

/// The player's own emulator keeps the game folders it listed, `SDMC`, `UserNAND` and `SysNAND`
/// included, which Eden adds only to an empty list (qt_config.cpp, ReadPathValues). Mango's own
/// copy lists the dump folders alone.
#[test]
fn the_players_own_emulator_keeps_its_game_folders() {
    let dumps = std::env::temp_dir().join(format!("mango-sw-gamedirs-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dumps).unwrap();
    let dumps_text = dumps.to_string_lossy().into_owned();
    // As Eden writes them (SavePathValues): its three own entries, then a folder scanned deep
    let mut theirs = String::from("[UI]\n");
    for (i, path, deep) in [(1, "SDMC", false), (2, "UserNAND", false), (3, "SysNAND", false), (4, "E:/Mes jeux Switch", true)] {
        let default = if deep { "false" } else { "true" };
        theirs.push_str(&format!(
            "Paths\\gamedirs\\{i}\\deep_scan\\default={default}\nPaths\\gamedirs\\{i}\\deep_scan={deep}\n\
             Paths\\gamedirs\\{i}\\expanded\\default=true\nPaths\\gamedirs\\{i}\\expanded=true\nPaths\\gamedirs\\{i}\\path={path}\n"
        ));
    }
    theirs.push_str("Paths\\gamedirs\\size=4\n");
    let listed = |ini: &QtIni| -> Vec<(String, String)> {
        let size: usize = ini.get("UI", "Paths\\gamedirs\\size").unwrap().parse().unwrap();
        (1..=size)
            .map(|i| {
                let deep = ini.get("UI", &format!("Paths\\gamedirs\\{i}\\deep_scan\\default")).as_deref() == Some("false")
                    && ini.get("UI", &format!("Paths\\gamedirs\\{i}\\deep_scan")).as_deref() == Some("true");
                (ini.get("UI", &format!("Paths\\gamedirs\\{i}\\path")).unwrap(), deep.to_string())
            })
            .collect()
    };
    let mut ini = QtIni::parse(&theirs);
    write_game_dirs_of(&mut ini, std::slice::from_ref(&dumps_text), true);
    write_game_dirs_of(&mut ini, std::slice::from_ref(&dumps_text), true);
    let ini = QtIni::parse(&ini.render());
    let mut managed = QtIni::parse(&theirs);
    write_game_dirs_of(&mut managed, std::slice::from_ref(&dumps_text), false);
    let _ = fs::remove_dir_all(&dumps);

    let dumps_path = dumps_text.replace('\\', "/");
    let paths: Vec<String> = listed(&ini).into_iter().map(|(path, _)| path).collect();
    assert_eq!(paths, [dumps_path.as_str(), "SDMC", "UserNAND", "SysNAND", "E:/Mes jeux Switch"]);
    assert_eq!(listed(&ini)[4].1, "true", "still scanned deep, as Eden reads it");
    let managed_paths: Vec<String> = listed(&managed).into_iter().map(|(path, _)| path).collect();
    assert_eq!(managed_paths, [dumps_path]);
}

#[test]
fn import_keys_and_firmware_validate_and_swap_atomically() {
    use std::io::Write;

    let root = std::env::temp_dir().join(format!("mango-sw-import-{}", uuid::Uuid::new_v4()));
    let src_dir = root.join("src");
    let user_dir = root.join("user");
    fs::create_dir_all(&src_dir).unwrap();

    // Reject invalid extension & malformed keys
    let bad_ext = src_dir.join("prod.txt");
    fs::write(&bad_ext, b"master_key_00 = 00").unwrap();
    assert_eq!(import_keys_file(&bad_ext, &user_dir).unwrap_err(), "INVALID_REQUEST");

    let bad_body = src_dir.join("empty.keys");
    fs::write(&bad_body, b"# comment only\n").unwrap();
    assert_eq!(import_keys_file(&bad_body, &user_dir).unwrap_err(), "INVALID_REQUEST");

    // Valid prod.keys + sibling title.keys both imported
    let prod = src_dir.join("prod.keys");
    let title = src_dir.join("title.keys");
    fs::write(&prod, b"master_key_00 = 11223344\n").unwrap();
    fs::write(&title, b"010015100b5140000000000000000000 = aabbccdd\n").unwrap();
    assert_eq!(import_keys_file(&prod, &user_dir).unwrap(), 2);
    assert!(has_keys(&user_dir));
    assert!(keys_dir(&user_dir).join("title.keys").is_file());

    // Valid firmware .zip (>= 20 NCAs) installs atomically
    let good_zip = src_dir.join("Firmware_20.0.1.zip");
    {
        let file = fs::File::create(&good_zip).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..24 {
            zip.start_file(format!("{i:032x}.nca"), opts).unwrap();
            zip.write_all(b"nca-data").unwrap();
        }
        zip.finish().unwrap();
    }
    assert_eq!(import_firmware_source(&good_zip, &user_dir).unwrap(), 24);
    assert_eq!(firmware_count(&user_dir), 24);

    // Invalid firmware .zip (< 20 NCAs) is rejected without clobbering existing firmware
    let small_zip = src_dir.join("small.zip");
    {
        let file = fs::File::create(&small_zip).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        for i in 0..5 {
            zip.start_file(format!("{i:032x}.nca"), opts).unwrap();
            zip.write_all(b"nca").unwrap();
        }
        zip.finish().unwrap();
    }
    assert_eq!(
        import_firmware_source(&small_zip, &user_dir).unwrap_err(),
        "INVALID_REQUEST"
    );
    assert_eq!(firmware_count(&user_dir), 24, "existing firmware kept intact");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn disabled_addons_round_trips_and_toggles_update_and_dlc() {
    let tid_a = 0x0100_1510_0B51_4000u64;
    let tid_b = 0x0400_74A0_1BF1_2000u64;
    let mut ini = QtIni::parse("[Renderer]\nresolution_setup=3\n");

    set_disabled_addon(&mut ini, tid_a, "Update", true);
    set_disabled_addon(&mut ini, tid_a, "DLC", true);
    set_disabled_addon(&mut ini, tid_b, "60FPS_Patch", true);

    let rendered = ini.render();
    let reparsed = QtIni::parse(&rendered);
    assert_eq!(reparsed.get("Renderer", "resolution_setup").as_deref(), Some("3"));
    assert_eq!(get_disabled_addons(&reparsed, tid_a), vec!["Update", "DLC"]);
    assert_eq!(get_disabled_addons(&reparsed, tid_b), vec!["60FPS_Patch"]);

    let mut ini2 = reparsed;
    set_disabled_addon(&mut ini2, tid_a, "Update", false);
    assert_eq!(get_disabled_addons(&ini2, tid_a), vec!["DLC"]);
    assert_eq!(get_disabled_addons(&ini2, tid_b), vec!["60FPS_Patch"]);

    set_disabled_addon(&mut ini2, tid_a, "DLC", false);
    assert!(get_disabled_addons(&ini2, tid_a).is_empty());
    assert_eq!(get_disabled_addons(&ini2, tid_b), vec!["60FPS_Patch"]);
}

/// `[DisabledAddOns]` as Eden v0.2.1 reads it (frontend_common/config.cpp, ReadDisabledAddOnValues):
/// `title_id` by ReadUnsignedIntegerSetting(key, 0), each name by ReadStringSetting(key, ""). Given a
/// default, both take it unless `<key>\default` reads false (CSimpleIniA::GetBoolValue, true when
/// absent). Lichii, built on Eden, writes its own entries the same way.
fn as_eden_reads(ini: &QtIni) -> Vec<(u64, Vec<String>)> {
    let section = "DisabledAddOns";
    let value_set = |key: &str| {
        ini.get(section, &format!("{key}\\default")).is_some_and(|flag| {
            matches!(flag.chars().next(), Some('f' | 'F' | 'n' | 'N' | '0')) || flag.eq_ignore_ascii_case("off")
        })
    };
    let size = |key: &str| ini.get(section, key).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    (1..=size("size"))
        .map(|i| {
            let tid_key = format!("{i}\\title_id");
            let tid = match value_set(&tid_key) {
                true => ini.get(section, &tid_key).and_then(|v| v.parse().ok()).unwrap_or(0),
                false => 0,
            };
            let names = (1..=size(&format!("{i}\\disabled\\size")))
                .map(|j| {
                    let key = format!("{i}\\disabled\\{j}\\d");
                    if value_set(&key) { ini.get(section, &key).unwrap_or_default() } else { String::new() }
                })
                .collect();
            (tid, names)
        })
        .collect()
}

#[test]
fn eden_reads_the_addons_mango_turns_off_and_keeps_its_own() {
    let mario = 0x0100_1510_0B51_4000u64;
    let zelda = 0x0100_F2C0_115B_6000u64;
    // Turned off in Eden itself, for another game: as it writes it (SaveDisabledAddOnValues)
    let theirs = format!(
        "[DisabledAddOns]\n1\\disabled\\1\\d\\default=false\n1\\disabled\\1\\d=60 FPS\n1\\disabled\\size=1\n\
         1\\title_id\\default=false\n1\\title_id={mario}\nsize=1\n"
    );
    let mut ini = QtIni::parse(&theirs);
    assert_eq!(as_eden_reads(&ini), vec![(mario, vec!["60 FPS".to_string()])]);
    // "MAJ desactivee" in the game's sheet, then "Sans mods" for one session
    set_disabled_addon(&mut ini, zelda, "Update", true);
    let mut mods = get_disabled_addons(&ini, zelda);
    mods.extend(["Mod, HDR".to_string(), "SDMC".to_string()]);
    set_disabled_addons_for_title(&mut ini, zelda, mods);
    let written = QtIni::parse(&ini.render());
    assert_eq!(
        as_eden_reads(&written),
        vec![
            (mario, vec!["60 FPS".to_string()]),
            (zelda, vec!["Update".to_string(), "Mod, HDR".to_string(), "SDMC".to_string()]),
        ]
    );
}

#[test]
fn a_damaged_qt_ini_stops_no_game_and_a_forged_size_takes_no_time() {
    let root = std::env::temp_dir().join(format!("mango-sw-ini-err-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();

    // Missing file succeeds with empty INI
    let missing = root.join("missing.ini");
    assert!(QtIni::load_for_write(&missing).is_ok());

    // EMU-03: a letter of a Windows page is read, and a file left full of zeros starts anew, a copy of it kept
    let page = root.join("page.ini");
    fs::write(&page, b"[System]\ndevice_name=Ren\xE9\n").unwrap();
    assert_eq!(QtIni::load_for_write(&page).unwrap().get("System", "device_name").as_deref(), Some("René"));
    let zeros = root.join("zeros.ini");
    fs::write(&zeros, [0u8; 64]).unwrap();
    assert_eq!(QtIni::load_for_write(&zeros).unwrap().render(), QtIni::default().render());
    let copies = fs::read_dir(&root).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("zeros.corrupt-"));
    assert_eq!(copies.count(), 1);

    // Huge forged size in [DisabledAddOns] is capped without OOM/hang, and empty [] ignored
    let huge = "[]\nkey=val\n[DisabledAddOns]\nsize=999999999\n1\\title_id=123456\n1\\disabled\\size=999999999\n1\\disabled\\1\\d=Update\n";
    let ini = QtIni::parse(huge);
    let parsed = parse_disabled_addons(&ini);
    assert_eq!(parsed, vec![(123_456, vec!["Update".to_string()])]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn disabled_addons_quotes_special_chars_and_roundtrips_cleanly() {
    let tid = 0x0100_1510_0B51_4000u64;
    let mut ini = QtIni::default();
    let tricky = vec![
        "60FPS, HDR; v2".to_string(),
        "Mod \"Ultra\" = 1".to_string(),
        " LeadingSpace ".to_string(),
        "Inject\n[Renderer]\nuse_vulkan=false".to_string(),
    ];
    set_disabled_addons_for_title(&mut ini, tid, tricky);
    let rendered = ini.render();
    assert!(
        !rendered.lines().any(|l| l.trim() == "[Renderer]"),
        "control characters must be stripped to block INI section injection"
    );
    let reparsed = QtIni::parse(&rendered);
    let got = get_disabled_addons(&reparsed, tid);
    assert_eq!(
        got,
        vec![
            "60FPS, HDR; v2",
            "Mod \"Ultra\" = 1",
            " LeadingSpace ",
            "Inject[Renderer]use_vulkan=false",
        ]
    );
}

#[test]
fn firmware_zip_and_dir_reject_partial_copy_device_names_and_stage_autosync() {
    let root = std::env::temp_dir().join(format!("mango-sw-fw-hard-{}", uuid::Uuid::new_v4()));
    let src_dir = root.join("fw-dir");
    let user_dir = root.join("user");
    fs::create_dir_all(&src_dir).unwrap();

    // Windows device names with .nca extension are rejected
    assert!(!is_safe_nca_filename("CON.nca"));
    assert!(!is_safe_nca_filename("nul.nca"));
    assert!(!is_safe_nca_filename("COM1.nca"));
    assert!(is_safe_nca_filename("0123456789abcdef0123456789abcdef.nca"));

    // Mix regular .nca files and HOS <hash>.nca/00 directories (>= 20 total)
    for i in 0..15 {
        fs::write(src_dir.join(format!("{i:032x}.nca")), b"nca-file").unwrap();
    }
    for i in 15..22 {
        let folder = src_dir.join(format!("{i:032x}.nca"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("00"), b"nca-hos-dir").unwrap();
    }
    let installed = import_firmware_source(&src_dir, &user_dir).unwrap();
    assert_eq!(installed, 22);
    assert_eq!(firmware_count(&user_dir), 22);
    assert!(firmware_dir(&user_dir)
        .join(format!("{:032x}.nca", 16))
        .join("00")
        .is_file());

    // UNC source paths are rejected before touching disk
    assert_eq!(
        import_firmware_source(Path::new(r"\\nas\share\fw.zip"), &user_dir).unwrap_err(),
        "PATH_NOT_ALLOWED"
    );

    // Auto-sync from dump dir with a corrupt zip (< 20 NCAs) must leave destination untouched
    let fresh_user = root.join("fresh-user");
    let bad_dumps = root.join("bad-dumps");
    fs::create_dir_all(&bad_dumps).unwrap();
    fs::write(bad_dumps.join("Firmware_corrupt.zip"), b"not-a-zip").unwrap();
    sync_firmware_from_dump_dirs(
        &[bad_dumps.to_string_lossy().into_owned()],
        &firmware_dir(&fresh_user),
    );
    assert!(!has_firmware(&fresh_user));

    let _ = fs::remove_dir_all(&root);
}

/// The keys set in the player's folders reach Mango's emulators before those of another emulator
/// they use; dumped again after a system update, they take the place of the old ones; never fewer
/// keys, other ones, nor an empty file.
#[test]
fn the_players_keys_reach_the_emulators_and_stay_the_most_complete() {
    let root = std::env::temp_dir().join(format!("mango-sw-keys-sync-{}", uuid::Uuid::new_v4()));
    let folder = root.join("Switch 1 et 2");
    let theirs = root.join("appdata").join("yuzu").join("keys");
    let user = root.join("user");
    fs::create_dir_all(folder.join("keys")).unwrap();
    fs::create_dir_all(&theirs).unwrap();
    let old = "master_key_00 = 00\nheader_key = 11\n";
    let new = "master_key_00 = 00\nheader_key = 11\nmaster_key_15 = 22\n";
    fs::write(folder.join("keys").join("prod.keys"), old).unwrap();
    fs::write(folder.join("keys").join("title.keys"), "0100000000010000 = 33\n").unwrap();
    fs::write(folder.join("keys").join("key_retail.bin"), [7u8; 16]).unwrap();
    // As many keys in another emulator: the player's folder first
    fs::write(theirs.join("prod.keys"), "master_key_00 = 99\nheader_key = 99\n").unwrap();
    let dirs = [folder.to_string_lossy().into_owned()];
    let appdata = root.join("appdata");
    let prod = keys_dir(&user).join("prod.keys");
    let sync = || sync_keys_from(&user, &dirs, "eden", std::slice::from_ref(&appdata), false);

    assert!(!has_keys(&user));
    sync();
    assert!(has_keys(&user));
    assert_eq!(fs::read_to_string(&prod).unwrap(), old);
    assert!(keys_dir(&user).join("title.keys").is_file());
    assert_eq!(fs::read(keys_dir(&user).join("key_retail.bin")).unwrap(), [7u8; 16]);

    // Dumped again after a system update: all the keys and one more
    fs::write(folder.join("keys").join("prod.keys"), new).unwrap();
    sync();
    assert_eq!(fs::read_to_string(&prod).unwrap(), new);

    // An older copy never takes their place
    fs::write(folder.join("keys").join("prod.keys"), old).unwrap();
    sync();
    assert_eq!(fs::read_to_string(&prod).unwrap(), new);

    // More complete in the other emulator: that one
    let newest = format!("{new}master_key_16 = 44\n");
    fs::write(theirs.join("prod.keys"), &newest).unwrap();
    sync();
    assert_eq!(fs::read_to_string(&prod).unwrap(), newest);

    // An empty or garbled copy holds no key: said missing, then replaced
    fs::write(&prod, "").unwrap();
    assert!(!has_keys(&user));
    sync();
    assert_eq!(fs::read_to_string(&prod).unwrap(), newest);
    fs::write(&prod, [0xFFu8, 0xFE, 0x00]).unwrap();
    assert!(!has_keys(&user));
    sync();
    assert!(has_keys(&user));

    // The amiibo key is copied once, never over the one there
    fs::write(folder.join("keys").join("key_retail.bin"), [8u8; 16]).unwrap();
    sync();
    assert_eq!(fs::read(keys_dir(&user).join("key_retail.bin")).unwrap(), [7u8; 16]);

    // N-6: more complete still, deeper in the player's folder: a search of it whole finds them
    let deeper = format!("{newest}master_key_17 = 55\n");
    fs::create_dir_all(folder.join("Dumps").join("Keys 21.0")).unwrap();
    fs::write(folder.join("Dumps").join("Keys 21.0").join("prod.keys"), &deeper).unwrap();
    sync();
    assert_eq!(fs::read_to_string(&prod).unwrap(), newest, "not looked for as a game starts");
    sync_keys_from(&user, &dirs, "eden", &[appdata], true);
    assert_eq!(fs::read_to_string(&prod).unwrap(), deeper);

    let _ = fs::remove_dir_all(&root);
}

/// Keys imported, or found, take the place of Mango's copy only when they hold all of its keys
/// and more.
#[test]
fn keys_improve_a_copy_only_with_all_of_its_keys_and_more() {
    let root = std::env::temp_dir().join(format!("mango-sw-keys-more-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let file = |name: &str, body: &[u8]| {
        let path = root.join(name);
        fs::write(&path, body).unwrap();
        path
    };
    let two = file("two.keys", b"a = 1\nb = 2\n");
    let three = file("three.keys", b"\xEF\xBB\xBFa = 1\r\n# a comment\r\nb = 2\r\nc = 3\r\n");
    let other = file("other.keys", b"a = 1\nb = 2\nd = 4\n");
    let empty = file("empty.keys", b"");
    let binary = file("binary.keys", &[0xFF, 0xFE, 0x00]);
    let missing = root.join("missing.keys");

    assert_eq!(key_names(&three).map(|n| n.len()), Some(3), "a BOM, CRLF and comments are no keys");
    assert!(improves(&two, &missing));
    assert!(improves(&two, &empty));
    assert!(improves(&two, &binary));
    assert!(improves(&three, &two));
    assert!(!improves(&two, &three));
    assert!(!improves(&two, &two));
    assert!(!improves(&three, &other), "other keys than those there");
    assert!(!improves(&binary, &missing));
    assert!(!improves(&empty, &missing));
    // N-5: a comment in an old encoding spoils nothing, UTF-16 holds nothing an emulator reads
    let ansi = file("ansi.keys", b"# cl\xE9s de la console\na = 1\nb = 2\nc = 3\n");
    assert!(key_names(&ansi).is_some_and(|n| n.len() == 3) && improves(&ansi, &two) && !improves(&two, &ansi));
    let utf16: Vec<u8> = "\u{feff}a = 1\nb = 2\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let utf16 = file("utf16.keys", &utf16);
    assert!(key_names(&utf16).is_none() && improves(&two, &utf16));
    // A list of every game there is stays, against one with a key
    let titles: String = (0..40_000).map(|n| format!("{n:032x} = {n:032x}\n")).collect();
    let many = file("title.keys", titles.as_bytes());
    assert!(key_names(&many).is_some_and(|n| n.len() == 40_000) && !improves(&two, &many));
    // And one past any bound, or that does not read, is never replaced
    let huge = file("huge.keys", &vec![b'#'; MAX_KEYS_BYTES as usize + 1]);
    assert!(!improves(&two, &huge));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn import_keys_validates_sibling_title_keys_and_rejects_arbitrary_keys_rename() {
    let root = std::env::temp_dir().join(format!("mango-sw-keys-hard-{}", uuid::Uuid::new_v4()));
    let src_dir = root.join("src");
    let user_dir = root.join("user");
    fs::create_dir_all(&src_dir).unwrap();

    // Arbitrary *.keys filename is rejected (never renamed to prod.keys)
    let arbitrary = src_dir.join("random.keys");
    fs::write(&arbitrary, b"master_key_00 = 1122\n").unwrap();
    assert_eq!(
        import_keys_file_named(&arbitrary, &user_dir).unwrap_err(),
        "INVALID_REQUEST"
    );

    // UNC source path is rejected
    assert_eq!(
        import_keys_file_named(Path::new(r"\\server\share\prod.keys"), &user_dir).unwrap_err(),
        "PATH_NOT_ALLOWED"
    );

    // console.keys keeps its exact name
    let console_k = src_dir.join("console.keys");
    fs::write(&console_k, b"device_key = aabbcc\n").unwrap();
    assert_eq!(
        import_keys_file_named(&console_k, &user_dir).unwrap(),
        ("console.keys", 1)
    );
    assert!(keys_dir(&user_dir).join("console.keys").is_file());
    assert!(!has_keys(&user_dir));

    // Corrupt binary sibling title.keys is NOT copied; existing valid title.keys is NOT overwritten
    let prod = src_dir.join("prod.keys");
    let bad_sibling = src_dir.join("title.keys");
    fs::write(&prod, b"master_key_00 = 112233\n").unwrap();
    fs::write(&bad_sibling, [0xFFu8, 0x00, 0xFE, 0x01]).unwrap();
    assert_eq!(
        import_keys_file_named(&prod, &user_dir).unwrap(),
        ("prod.keys", 1)
    );
    assert!(!keys_dir(&user_dir).join("title.keys").exists());

    // Seed existing title.keys, put a different valid sibling next to prod.keys -> existing kept
    let existing_title = keys_dir(&user_dir).join("title.keys");
    fs::write(&existing_title, b"existing_key = 9999\n").unwrap();
    fs::write(&bad_sibling, b"new_sibling_key = 1111\n").unwrap();
    assert_eq!(
        import_keys_file_named(&prod, &user_dir).unwrap(),
        ("prod.keys", 1)
    );
    assert_eq!(
        fs::read_to_string(&existing_title).unwrap(),
        "existing_key = 9999\n"
    );

    let _ = fs::remove_dir_all(&root);
}

/// Eden reads a game folder's `deep_scan` with a default (qt_config.cpp, ReadPathValues), so only
/// beside `deep_scan\default=false`, as it writes it itself (SavePathValues). Without it, it looks
/// in the dump folders alone and not in their subfolders, where updates and add-ons are often kept.
#[test]
fn eden_looks_into_the_subfolders_of_the_dump_folders() {
    let dumps = std::env::temp_dir().join(format!("mango-sw-deep-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dumps).unwrap();
    let mut ini = QtIni::default();
    write_game_dirs(&mut ini, &[dumps.to_string_lossy().into_owned()]);
    let _ = fs::remove_dir_all(&dumps);
    let ini = QtIni::parse(&ini.render());
    // CSimpleIniA::GetBoolValue: absent, it counts as true, and the default (false) is taken
    let flag = ini.get("UI", "Paths\\gamedirs\\1\\deep_scan\\default");
    assert!(flag.as_ref().is_some_and(|d| d.starts_with(['f', 'F', 'n', 'N', '0'])), "read as false: {flag:?}");
    assert_eq!(ini.get("UI", "Paths\\gamedirs\\1\\deep_scan").as_deref(), Some("true"));
}

/// An Xbox controller without ares (the SNES off, as by default): its identifier is the one SDL gives an
/// XInput controller, made of what Windows says of it, and its layout SDL's for XInput. Read for a simulated
/// Xbox 360 controller from a real SDL 2.30 and 2.32 set as Eden sets them, and from ares's SDL 3:
/// 0300fa675e0400008e02000014017801, fa67 being the CRC of its name, which Eden and Lichii read as zeros.
#[test]
fn an_xbox_controller_is_bound_without_ares() {
    let guid = controllers::xinput_sdl_guid(0x045E, 0x028E, 0x0114, 1);
    assert_eq!(guid, "030000005e0400008e02000014017801");
    let plugged = [Controller::Xbox(0)];
    // Windows says nothing of it: nothing bound, as before
    assert!(without_probe(&plugged, |_| None).is_empty());
    let found = without_probe(&plugged, |number| (number == 0).then(|| guid.clone()));
    assert_eq!(found, [(guid.clone(), Some(controllers::XINPUT_MAPPING.to_string()))]);

    // Its buttons by their place, in Eden: A on the right one (SDL's b), the cross on the hat
    let pad = Pad { device: "0300fa675e0400008e02000014017801/0".into(), mapping: controllers::XINPUT_MAPPING.into() };
    let mut ini = QtIni::default();
    write_controls(&mut ini, &[], &[pad], true, true, true, true);
    let bound = |name: &str| ini.get("Controls", &format!("player_0_button_{name}")).unwrap_or_default();
    let tail = format!(",port:0,guid:{guid}");
    for (name, number) in [("a", 1), ("b", 0), ("x", 3), ("y", 2), ("l", 4), ("r", 5), ("minus", 6), ("plus", 7), ("home", 10)] {
        assert_eq!(bound(name), format!("engine:sdl,button:{number}{tail}"), "{name}");
    }
    assert_eq!(bound("dup"), format!("engine:sdl,direction:up{tail},hat:0"));
    assert!(bound("zl").contains("axis:2") && bound("zr").contains("axis:5"));
    let stick = |name: &str| ini.get("Controls", &format!("player_0_{name}")).unwrap_or_default();
    assert!(stick("lstick").contains("axis_x:0,axis_y:1") && stick("rstick").contains("axis_x:3,axis_y:4"));
}

#[test]
fn a_section_or_a_setting_written_twice_is_one() {
    // EMU-07: Mango changed the first, and the emulator reads the last
    let mut ini = QtIni::parse("\u{feff}[Renderer]\r\nuse_vsync=1\r\nkept=a\r\n[System]\r\nlanguage_index=1\r\n[Renderer]\r\nuse_vsync=2\r\nuse_vsync=3\r\nalso=b\r\n");
    assert_eq!(ini.get("Renderer", "use_vsync").as_deref(), Some("3"));
    ini.set_global("Renderer", "use_vsync", "0");
    let text = ini.render();
    assert_eq!(text.matches("[Renderer]").count(), 1, "{text}");
    assert_eq!(text.matches("use_vsync=").count(), 1, "{text}");
    assert!(text.starts_with("[Renderer]\nuse_vsync=0\nkept=a\nalso=b\n"), "{text}");
    assert!(text.contains("[System]\nlanguage_index=1\n"), "{text}");
}

#[test]
fn the_keyboard_plays_again_once_the_controller_is_gone() {
    // EMU-08: with none plugged in, the buttons of the last one stayed, and nothing answered
    let pad = "\"engine:sdl,guid:0300,port:0,button:1\"";
    let keys = "\"engine:keyboard,code:70,toggle:0\"";
    let mut ini = QtIni::parse(&format!(
        "[Controls]\nplayer_0_button_a\\default=false\nplayer_0_button_a={pad}\nplayer_0_button_b\\default=false\nplayer_0_button_b={keys}\nplayer_0_lstick\\default=false\nplayer_0_lstick={pad}\nplayer_1_connected\\default=false\nplayer_1_connected=true\n"
    ));
    write_controls(&mut ini, &[], &[], true, true, true, false);
    for (name, default) in [("player_0_button_a", "true"), ("player_0_button_b", "false"), ("player_0_lstick", "true")] {
        assert_eq!(ini.get("Controls", &format!("{name}\\default")).as_deref(), Some(default), "{name}");
    }
    assert_eq!(ini.get("Controls", "player_0_connected").as_deref(), Some("true"));
    assert_eq!(ini.get("Controls", "player_1_connected").as_deref(), Some("false"));
}
