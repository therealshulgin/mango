use super::*;
use crate::models::RomRef;

const SHA: &str = "C792E5EBCBA34C8D98C0C44CF29747C8EE67E7B907FCC77887F9FF2523F80572";

fn emulated(saves_dir: &Path, sha256: Option<&str>) -> GameEntry {
    let mut game = crate::emulation::library::entry_for(
        Path::new(r"C:\ROMS\Super Mario 64 (Europe).n64"),
        &crate::emulation::rom::RomHeader {
            internal_name: "SUPER MARIO 64".into(),
            crc1: 1,
            crc2: 2,
            game_code: "NSMP".into(),
        },
        "",
    );
    game.saves_dir = Some(saves_dir.to_string_lossy().into_owned());
    game.rom = Some(RomRef {
        path: r"C:\ROMS\Super Mario 64 (Europe).n64".into(),
        game_code: "NSMP".into(),
        sha256: sha256.map(String::from),
        ..Default::default()
    });
    game
}

#[test]
fn an_emulated_game_s_backup_holds_only_its_rom_s_saves() {
    let dir = std::env::temp_dir().join(format!("mango-rom-saves-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mine = dir.join(format!("SUPER MARIO 64-{SHA}.eep"));
    fs::write(&mine, b"mario").unwrap();
    fs::write(dir.join("THE LEGEND OF ZELDA-74F9266F.sra"), b"zelda").unwrap();
    fs::create_dir_all(dir.join("sub")).unwrap();

    let game = emulated(&dir, Some(SHA));
    assert_eq!(rom_hash(&game).unwrap().as_deref(), Some(SHA));
    assert_eq!(rom_save_files(&dir, SHA), vec![mine]);
    // Another ROM's saves never count as this game's
    assert!(rom_save_files(&dir, "00").is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_backup_made_with_another_dump_of_the_rom_restores_nothing() {
    // gopher64 names the saves after the whole ROM, Mango's game after its header: patched or
    // dumped again, a ROM is the same game with other saves. They were deleted, and the
    // restore announced as done
    let dir = std::env::temp_dir().join(format!("mango-other-dump-{}", uuid::Uuid::new_v4()));
    let saves = dir.join("saves");
    fs::create_dir_all(&saves).unwrap();
    let other = "A".repeat(64);
    let archive = dir.join("backup.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    let name = format!("SUPER MARIO 64-{other}.eep");
    zip.start_file(name, SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut zip, b"30 hours").unwrap();
    zip.finish().unwrap();
    let mine = saves.join(format!("SUPER MARIO 64-{SHA}.eep"));
    fs::write(&mine, b"now").unwrap();

    let game = emulated(&saves, Some(SHA));
    let refused = restore_rom_saves(&game, &archive, &saves, SHA).unwrap_err();
    assert_eq!(refused, "BACKUP_OTHER_ROM");
    assert_eq!(fs::read(&mine).unwrap(), b"now");
    assert_eq!(fs::read_dir(&saves).unwrap().count(), 1, "nothing left behind");
    let _ = fs::remove_dir_all(&dir);
}

/// A backup of Super Mario 64 made earlier: its cartridge save and its memory card.
fn earlier_backup(dir: &Path) -> PathBuf {
    let archive = dir.join("backup.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    for ext in ["eep", "mpk"] {
        let name = format!("SUPER MARIO 64-{SHA}.{ext}");
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, b"earlier").unwrap();
    }
    zip.finish().unwrap();
    archive
}

#[test]
fn a_restore_that_fails_leaves_the_current_saves() {
    // The disk full, a file held by another program: the saves had been deleted before the
    // others were copied, and the player was left with a part of each
    let dir = std::env::temp_dir().join(format!("mango-restore-{}", uuid::Uuid::new_v4()));
    let saves = dir.join("saves");
    fs::create_dir_all(&saves).unwrap();
    let archive = earlier_backup(&dir);
    let save = |ext: &str| saves.join(format!("SUPER MARIO 64-{SHA}.{ext}"));
    let game = emulated(&saves, Some(SHA));
    let restore = || restore_rom_saves(&game, &archive, &saves, SHA);

    // The second file cannot take its place: a folder is there
    fs::write(save("eep"), b"now").unwrap();
    fs::create_dir(save("mpk")).unwrap();
    assert!(restore().is_err());
    assert_eq!(fs::read(save("eep")).unwrap(), b"now");
    assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");

    // The second file is held, by the emulator for instance
    fs::remove_dir(save("mpk")).unwrap();
    fs::write(save("mpk"), b"now").unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(save("mpk")).unwrap();
        assert!(restore().unwrap_err().starts_with("SAVES_IN_USE|"));
        drop(held);
        for ext in ["eep", "mpk"] {
            assert_eq!(fs::read(save(ext)).unwrap(), b"now", "{ext}");
        }
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");
    }

    // Nothing in the way any more
    restore().unwrap();
    for ext in ["eep", "mpk"] {
        assert_eq!(fs::read(save(ext)).unwrap(), b"earlier", "{ext}");
    }
    assert_eq!(fs::read_dir(&saves).unwrap().count(), 2, "nothing left behind");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_recomp_s_saves_are_restored_whole_or_not_at_all() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join(format!("mango-restore-{}", uuid::Uuid::new_v4()));
    let saves = dir.join("save");
    fs::create_dir_all(saves.join("slots")).unwrap();
    let (one, two) = (saves.join("slots").join("1.sav"), saves.join("2.sav"));
    fs::write(&one, b"earlier").unwrap();
    let mut game = emulated(&saves, None);
    game.adapter = AdapterKind::RecompManifest;
    game.rom = None;
    game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
    let backup = PathBuf::from(create_save_backup(&game, None, false).unwrap().path);
    fs::write(&one, b"now").unwrap();
    fs::write(&two, b"now").unwrap();

    // Held by the game
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(&two).unwrap();
    let refused = restore_save_backup(&game, &backup).unwrap_err();
    assert!(refused.starts_with("SAVES_IN_USE|"), "{refused}");
    drop(held);
    assert_eq!((fs::read(&one).unwrap(), fs::read(&two).unwrap()), (b"now".into(), b"now".into()));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing left behind");

    restore_save_backup(&game, &backup).unwrap();
    assert_eq!(fs::read(&one).unwrap(), b"earlier");
    assert!(!two.exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing left behind");
    let _ = fs::remove_dir_all(game_backups_dir(&game.id));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn a_backup_that_cannot_read_a_folder_fails() {
    use std::os::windows::fs::OpenOptionsExt;
    // The folder was left out, and the backup said it was made
    let dir = std::env::temp_dir().join(format!("mango-unread-{}", uuid::Uuid::new_v4()));
    let saves = dir.join("saves");
    fs::create_dir_all(saves.join("slots")).unwrap();
    fs::write(saves.join("1.sav"), b"one").unwrap();
    fs::write(saves.join("slots").join("2.sav"), b"two").unwrap();
    let mut game = emulated(&saves, None);
    game.adapter = AdapterKind::RecompManifest;
    game.rom = None;
    game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
    // Held by a program that shares it with nobody: it cannot be listed
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS, to open a folder
        .open(saves.join("slots"))
        .unwrap();
    let refused = create_save_backup(&game, None, false);
    drop(held);
    let refused = refused.map(|b| b.filename).unwrap_err();
    assert!(refused.starts_with("FOLDER_UNREADABLE|"), "{refused}");
    assert!(list_save_backups(&game).is_empty(), "no backup said to be made");
    let _ = fs::remove_dir_all(game_backups_dir(&game.id));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_backup_is_made_only_if_it_can_be_restored() {
    // 25,001 files were backed up, then refused by the restore: what one takes, the other does
    let dir = std::env::temp_dir().join(format!("mango-limits-{}", uuid::Uuid::new_v4()));
    let saves = dir.join("saves");
    fs::create_dir_all(saves.join("slots")).unwrap();
    fs::create_dir_all(saves.join("empty")).unwrap();
    for (rel, text) in [("a.sav", "aaa"), ("b.sav", "bbb"), ("slots/c.sav", "ccc")] {
        fs::write(saves.join(rel), text).unwrap();
    }
    let mut game = emulated(&saves, None);
    game.adapter = AdapterKind::RecompManifest;
    game.rom = None;
    game.id = format!("game-{}", uuid::Uuid::new_v4().simple());
    // Three files and an empty folder, nine bytes
    let just = Limits { files: 4, bytes: 9 };
    let made = create_backup_within(&game, None, false, just).unwrap();
    extract_backup_to_staging(Path::new(&made.path), &dir.join("staging"), just).unwrap();
    let few = Limits { files: 3, ..just };
    assert_eq!(create_backup_within(&game, None, false, few).map(|b| b.filename).unwrap_err(), "BACKUP_TOO_MANY_FILES|3");
    let small = Limits { bytes: 8, ..just };
    assert_eq!(create_backup_within(&game, None, false, small).map(|b| b.filename).unwrap_err(), "BACKUP_TOO_LARGE");
    assert_eq!(list_save_backups(&game).len(), 1, "only the first one");
    let _ = fs::remove_dir_all(game_backups_dir(&game.id));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_backup_s_note_keeps_its_accents() {
    assert_eq!(sanitize_label("Après le château"), "Après-le-château");
    assert_eq!(sanitize_label(r" a\b/c:d*e? "), "a_b_c_d_e");
    assert_eq!(sanitize_label("../.."), "snapshot");
    let dir = std::env::temp_dir().join(format!("mango-note-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let path = unique_backup_path(&dir, "20261211-160000-000", "manual", &sanitize_label("Après le château"));
    fs::write(&path, b"zip").unwrap();
    assert_eq!(parse_backup_info(&path).unwrap().label, "Après le château");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_recomp_keeps_its_whole_saves_folder() {
    let mut game = emulated(Path::new(r"C:\saves"), None);
    game.adapter = AdapterKind::RecompManifest;
    assert_eq!(rom_hash(&game).unwrap(), None);
}

#[test]
fn a_backup_s_entry_count_is_read_before_its_directory() {
    // As for releases (NET-11): the zip crate built a record for each entry declared
    let dir = std::env::temp_dir().join(format!("mango-backup-zip-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    // An end record declaring 40,001 entries, more than any archive Mango opens, with no directory behind it
    let mut zip = vec![7u8; 100];
    zip.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    zip.extend_from_slice(&40_001u16.to_le_bytes());
    zip.extend_from_slice(&40_001u16.to_le_bytes());
    zip.extend_from_slice(&[0; 10]);
    let archive = dir.join("backup.zip");
    fs::write(&archive, &zip).unwrap();
    let refused = extract_backup_to_staging(&archive, &dir.join("staging"), RESTORABLE).unwrap_err();
    assert_eq!(refused, "ZIP_TOO_MANY_FILES|25000");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn backups_follow_a_game_to_its_new_id() {
    let root = std::env::temp_dir().join(format!("mango-adopt-{}", uuid::Uuid::new_v4()));
    for (id, name) in [("game-old", "1.zip"), ("game-old", "2.zip"), ("game-new", "2.zip")] {
        fs::create_dir_all(root.join(id)).unwrap();
        fs::write(root.join(id).join(name), id).unwrap();
    }
    adopt_in(&root, "game-old", "game-new");
    let read = |name: &str| fs::read_to_string(root.join(name)).ok();
    assert_eq!(read("game-new/1.zip").as_deref(), Some("game-old"));
    // Never over another one, which keeps its name
    assert_eq!(read("game-new/2.zip").as_deref(), Some("game-new"));
    assert_eq!(read("game-old/2.zip").as_deref(), Some("game-old"));
    adopt_in(&root, "game-none", "game-empty");
    assert!(!root.join("game-empty").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_emulated_game_without_its_rom_says_so() {
    let game = emulated(Path::new(r"C:\saves"), None);
    let err = rom_hash(&game).unwrap_err();
    assert!(err.starts_with("EMU_ROM_MISSING|"), "{err}");
}

#[test]
fn multi_folder_saves_like_savage_wind_are_backed_up_and_restored_atomically() {
    // R2-DATA-03: Savage Wind declares save, save-profiles and save_profile.txt beside each other
    let root = std::env::temp_dir().join(format!("mango-multi-saves-{}", uuid::Uuid::new_v4()));
    let game_dir = root.join("Savage Wind");
    let put = |rel: &str, text: &str| {
        let p = game_dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    let exe_name = crate::system::test_kit::exe("savagewind");
    put(&exe_name, std::str::from_utf8(crate::system::test_kit::PROGRAM).unwrap_or("MZ"));
    put("save/slot0.sav", "default-v1");
    put("save-profiles/Lea/slot0.sav", "lea-120h");
    put("save_profile.txt", "Lea");
    put(
        "recomplauncher.json",
        &serde_json::json!({
            "format": 1,
            "repo": "Revivedx/SavageWindRecomp",
            "start": { "program": [exe_name] },
            "saves": ["{install}/save", "{install}/save-profiles", "{install}/save_profile.txt"]
        })
        .to_string(),
    );

    let entry = crate::scanner::scan_single_folder(&game_dir).unwrap();
    assert_eq!(entry.saves_dir.as_deref(), Some(game_dir.join("save").to_string_lossy().as_ref()));
    assert_eq!(entry.extra_saves_paths.len(), 2);

    let made = create_save_backup(&entry, Some("before-ganon"), false).unwrap();
    let archive = zip::ZipArchive::new(fs::File::open(&made.path).unwrap()).unwrap();
    let mut names: Vec<String> = archive.file_names().map(String::from).collect();
    names.sort();
    assert_eq!(
        names,
        ["save-profiles/Lea/slot0.sav", "save/slot0.sav", "save_profile.txt"]
    );
    drop(archive);

    // Mutate all three locations, then restore atomically
    put("save/slot0.sav", "default-v2");
    put("save-profiles/Lea/slot0.sav", "lea-corrupted");
    put("save_profile.txt", "Default");

    // Rollback check on Windows: if one extra save file is held open, nothing changes
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(game_dir.join("save-profiles/Lea/slot0.sav"))
            .unwrap();
        let err = restore_save_backup(&entry, Path::new(&made.path)).unwrap_err();
        assert!(err.starts_with("SAVES_IN_USE|"), "{err}");
        drop(held);
        assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "default-v2");
        assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-corrupted");
        assert_eq!(fs::read_to_string(game_dir.join("save_profile.txt")).unwrap(), "Default");
    }

    restore_save_backup(&entry, Path::new(&made.path)).unwrap();
    assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "default-v1");
    assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-120h");
    assert_eq!(fs::read_to_string(game_dir.join("save_profile.txt")).unwrap(), "Lea");

    // Older flat backup (pre-0.7.7) still restores cleanly into `save/` without touching siblings
    let legacy_zip = game_backups_dir(&entry.id).join("20261201-000000-000_manual_legacy.zip");
    {
        let mut zw = zip::ZipWriter::new(fs::File::create(&legacy_zip).unwrap());
        zw.start_file("slot0.sav", SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zw, b"legacy-flat").unwrap();
        zw.finish().unwrap();
    }
    restore_save_backup(&entry, &legacy_zip).unwrap();
    assert_eq!(fs::read_to_string(game_dir.join("save/slot0.sav")).unwrap(), "legacy-flat");
    assert_eq!(fs::read_to_string(game_dir.join("save-profiles/Lea/slot0.sav")).unwrap(), "lea-120h");

    let _ = fs::remove_dir_all(game_backups_dir(&entry.id));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn switch_nand_backups_and_restores_are_isolated_by_title_id() {
    // BLUE-BE-01: Two Switch 2 games share the same portable NAND save root; backing up or
    // restoring Title A must never capture, alter, or delete Title B's saves.
    let root = std::env::temp_dir().join(format!("mango-sw2-saves-{}", uuid::Uuid::new_v4()));
    let nand_root = root.join("user/nand/user/save/0000000000000000");
    let profile = "11223344556677889900AABBCCDDEEFF";
    let device = "00000000000000000000000000000000";
    let tid_a = "040074A01BF12000";
    let tid_b = "0400C3F00006E000";

    let put = |rel: &str, bytes: &[u8]| {
        let p = nand_root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    put(&format!("{profile}/{tid_a}/save.dat"), b"dkb-v1");
    put(&format!("{device}/{tid_a}/device.bin"), b"dkb-dev-v1");
    put(&format!("{profile}/{tid_b}/kart.dat"), b"mkw-v1");
    put(&format!("{device}/{tid_b}/kart_dev.bin"), b"mkw-dev-v1");

    let mk_sw2 = |id: &str, tid: &str| -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "platform": "Switch 2",
            "adapter": "emulated",
            "install_dir": root,
            "data_dir": root.join("user"),
            "exe_path": root.join("lichii.exe"),
            "launch_args": [],
            "launch_env": {},
            "saves_dir": nand_root,
            "accent_color": "#E60012",
            "playtime_seconds": 0,
            "settings_schema": [],
            "prepare_args": [],
            "manual": false,
            "hidden": false,
            "rom": {
                "path": root.join(format!("{tid}.nsp")),
                "game_code": tid,
                "crc32": "",
                "sha1": "",
                "sha256": ""
            }
        }))
        .unwrap()
    };

    let game_a = mk_sw2("sw2-test-dkb", tid_a);
    let game_b = mk_sw2("sw2-test-mkw", tid_b);

    let backup_a = create_save_backup(&game_a, Some("before-boss"), false).unwrap();
    let archive = zip::ZipArchive::new(fs::File::open(&backup_a.path).unwrap()).unwrap();
    let mut entries: Vec<String> = archive.file_names().map(String::from).collect();
    entries.sort();
    assert_eq!(
        entries,
        vec![
            format!("{device}/{tid_a}/device.bin"),
            format!("{profile}/{tid_a}/save.dat"),
        ]
    );
    drop(archive);

    // Mutate both titles after backup
    put(&format!("{profile}/{tid_a}/save.dat"), b"dkb-v2");
    put(&format!("{device}/{tid_a}/device.bin"), b"dkb-dev-v2");
    put(&format!("{profile}/{tid_b}/kart.dat"), b"mkw-v2-progress");
    put(&format!("{device}/{tid_b}/kart_dev.bin"), b"mkw-dev-v2");

    // Restoring Game A reverts only Game A; Game B stays bit-for-bit untouched
    restore_save_backup(&game_a, Path::new(&backup_a.path)).unwrap();
    assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_a}/save.dat"))).unwrap(), b"dkb-v1");
    assert_eq!(fs::read(nand_root.join(format!("{device}/{tid_a}/device.bin"))).unwrap(), b"dkb-dev-v1");
    assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_b}/kart.dat"))).unwrap(), b"mkw-v2-progress");
    assert_eq!(fs::read(nand_root.join(format!("{device}/{tid_b}/kart_dev.bin"))).unwrap(), b"mkw-dev-v2");

    // Cross-game backup path is refused by folder confinement AND cross-title archive is
    // rejected with BACKUP_OTHER_ROM without touching Game B.
    let err_path = restore_save_backup(&game_b, Path::new(&backup_a.path)).unwrap_err();
    assert_eq!(err_path, "BACKUP_PATH_REFUSED");
    let err_tid = restore_from_verified_zip(&game_b, Path::new(&backup_a.path)).unwrap_err();
    assert_eq!(err_tid, "BACKUP_OTHER_ROM");
    assert_eq!(fs::read(nand_root.join(format!("{profile}/{tid_b}/kart.dat"))).unwrap(), b"mkw-v2-progress");

    let _ = fs::remove_dir_all(game_backups_dir(&game_a.id));
    let _ = fs::remove_dir_all(game_backups_dir(&game_b.id));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_switch_save_from_another_device_goes_under_this_device_s_user() {
    // Eden and Lichii give their first user a random id: the PC's is not the Steam Deck's
    let root = std::env::temp_dir().join(format!("mango-switch-users-{}", uuid::Uuid::new_v4()));
    let nand = |device: &str| root.join(device).join("user/nand/user/save/0000000000000000");
    let (pc, deck) = (nand("pc"), nand("deck"));
    let (pc_user, deck_user) = ("4C1AD2F1E35D46A3B0F0E1B2C3D4E5F6", "9E0B57A4D2C14F28A1B2C3D4E5F60718");
    let device = "00000000000000000000000000000000";
    let (tid, other_tid) = ("0100F2C0115B6000", "01006A800016E000");
    let put = |nand: &Path, rel: String, bytes: &[u8]| {
        let p = nand.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    };
    let read = |nand: &Path, rel: String| fs::read(nand.join(rel)).ok();
    put(&pc, format!("{pc_user}/{tid}/game.sav"), b"pc-40h");
    put(&pc, format!("{device}/{tid}/device.bin"), b"pc-device");
    put(&deck, format!("{deck_user}/{tid}/game.sav"), b"deck-12h");
    put(&deck, format!("{deck_user}/{other_tid}/other.sav"), b"other game");
    let id = format!("sw1-{}", uuid::Uuid::new_v4().simple());
    let switch_game = |nand: &Path| -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "Game", "platform": "Switch", "adapter": "emulated",
            "install_dir": root, "data_dir": root, "exe_path": "", "launch_args": [], "launch_env": {},
            "saves_dir": nand, "accent_color": "#E60012", "playtime_seconds": 0, "settings_schema": [],
            "prepare_args": [], "manual": false, "hidden": false,
            "rom": { "path": root.join("game.nsp"), "game_code": tid },
        }))
        .unwrap()
    };
    let from_pc = create_save_backup(&switch_game(&pc), None, false).unwrap();

    // Taken on the Deck: the game there reads its own user's folder
    restore_from_verified_zip(&switch_game(&deck), Path::new(&from_pc.path)).unwrap();
    assert_eq!(read(&deck, format!("{deck_user}/{tid}/game.sav")).as_deref(), Some(&b"pc-40h"[..]));
    assert_eq!(read(&deck, format!("{device}/{tid}/device.bin")).as_deref(), Some(&b"pc-device"[..]));
    assert!(!deck.join(pc_user).exists(), "nothing under the PC's user, which the Deck does not have");
    assert_eq!(read(&deck, format!("{deck_user}/{other_tid}/other.sav")).as_deref(), Some(&b"other game"[..]));

    // Two users on the Deck: no telling whose save it is, and nothing changes
    let second_user = "0A1B2C3D4E5F60718293A4B5C6D7E8F9";
    put(&deck, format!("{second_user}/{other_tid}/other.sav"), b"second user");
    put(&deck, format!("{deck_user}/{tid}/game.sav"), b"deck-13h");
    let refused = restore_from_verified_zip(&switch_game(&deck), Path::new(&from_pc.path));
    assert_eq!(refused.unwrap_err(), "SWITCH_SAVE_OTHER_USER");
    assert_eq!(read(&deck, format!("{deck_user}/{tid}/game.sav")).as_deref(), Some(&b"deck-13h"[..]));

    // Back on the PC, a second user played the game since: that user's save stays
    put(&pc, format!("{second_user}/{tid}/game.sav"), b"second user's");
    put(&pc, format!("{pc_user}/{tid}/game.sav"), b"pc-41h");
    restore_from_verified_zip(&switch_game(&pc), Path::new(&from_pc.path)).unwrap();
    assert_eq!(read(&pc, format!("{pc_user}/{tid}/game.sav")).as_deref(), Some(&b"pc-40h"[..]));
    assert_eq!(read(&pc, format!("{second_user}/{tid}/game.sav")).as_deref(), Some(&b"second user's"[..]));

    let _ = fs::remove_dir_all(game_backups_dir(&id));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_copies_mango_makes_by_itself_do_not_pile_up() {
    // FIC-13: one at each update, each restore, each save taken from the shared folder, for years
    let root = std::env::temp_dir().join(format!("mango-copies-{}", uuid::Uuid::new_v4()));
    let saves = root.join("saves");
    fs::create_dir_all(&saves).unwrap();
    fs::write(saves.join("slot1.sav"), b"data").unwrap();
    let mut game = emulated(&saves, None);
    (game.adapter, game.rom) = (AdapterKind::RecompManifest, None);
    game.id = format!("copies-{}", uuid::Uuid::new_v4().simple());

    let own = create_save_backup(&game, Some("before the castle"), false).unwrap();
    for n in 0..14 {
        create_save_backup(&game, Some(&format!("auto-{n}")), true).unwrap();
    }
    let left = list_save_backups(&game);
    assert!(left.iter().any(|copy| copy.filename == own.filename), "the player's own copies are theirs");
    let automatic: Vec<&str> = left.iter().filter(|copy| copy.auto_created).map(|copy| copy.label.as_str()).collect();
    assert_eq!(automatic.len(), 10);
    assert!(automatic.contains(&"auto 13") && !automatic.contains(&"auto 3"), "{automatic:?}");
    let _ = fs::remove_dir_all(game_backups_dir(&game.id));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn what_a_mango_cut_short_left_is_taken_away() {
    let root = std::env::temp_dir().join(format!("mango-leftovers-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(root.join(".mango-profile-stage-1").join("artwork")).unwrap();
    fs::write(root.join(".sync-pull-1.zip"), b"half").unwrap();
    fs::write(root.join("game.zip"), b"kept").unwrap();
    let names = || {
        let mut names: Vec<String> = fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    };
    // On its way since this Mango started
    let long_ago = std::time::SystemTime::UNIX_EPOCH;
    sweep_in(&root, ".sync-pull-", long_ago);
    assert_eq!(names().len(), 3);
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    sweep_in(&root, ".sync-pull-", later);
    sweep_in(&root, ".mango-profile-stage-", later);
    assert_eq!(names(), ["game.zip"]);
    let _ = fs::remove_dir_all(&root);
}
