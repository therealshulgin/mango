use super::*;
use crate::system::test_kit::{exe, native, PROGRAM};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("mango-dumps-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    fn file(&self, rel: &str, data: &[u8]) -> PathBuf {
        let p = self.0.join(native(rel));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p
    }
    fn dir(&self, rel: &str) -> PathBuf {
        let p = self.0.join(native(rel));
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    fn path(&self) -> String {
        self.0.to_string_lossy().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn spec(id: &str, role: &str, file: bool, folder: bool, exts: &[&str]) -> PrepareInputSpec {
    PrepareInputSpec {
        id: id.into(),
        label: String::new(),
        role: role.into(),
        optional: false,
        accepts_file: file,
        accepts_folder: folder,
        extensions: exts.iter().map(|e| e.to_string()).collect(),
        needed_for: Default::default(),
        copy_kept: false,
        spared_by: None,
        disc_ids: Vec::new(),
    }
}

/// A `.nup` with these titles: `(title ID, holds code)`.
fn nup_with(titles: &[(u64, bool)]) -> Vec<u8> {
    let mut data = vec![0u8; 0xB0];
    data[0..4].copy_from_slice(b"NUP\x01");
    data[0x80..0x84].copy_from_slice(b"TOC\x01");
    data[0x84..0x88].copy_from_slice(&(titles.len() as u32).to_le_bytes());
    for (id, code) in titles {
        let mut row = vec![0u8; 0x40];
        row[0..8].copy_from_slice(&id.to_le_bytes());
        let exefs: u32 = if *code { 1 } else { u32::MAX };
        row[12..16].copy_from_slice(&exefs.to_le_bytes());
        data.extend(row);
    }
    data
}

/// A `.nup` with these titles, an add-on without code as in real packages.
fn nup(ids: &[u64]) -> Vec<u8> {
    let titles: Vec<(u64, bool)> = ids.iter().map(|id| (*id, kind(*id) != Kind::Dlc)).collect();
    nup_with(&titles)
}

fn nsp(ticket_title: u64) -> Vec<u8> {
    let names = format!("0123abcd.cnmt.nca\0{:016X}0000000000000005.tik\0", ticket_title);
    let mut data = b"PFS0".to_vec();
    data.extend(2u32.to_le_bytes());
    data.extend((names.len() as u32).to_le_bytes());
    data.extend(0u32.to_le_bytes());
    for name_offset in [0u32, 18] {
        data.extend([0u8; 16]);
        data.extend(name_offset.to_le_bytes());
        data.extend(0u32.to_le_bytes());
    }
    data.extend(names.as_bytes());
    data
}

fn n64_rom(code: &[u8; 4], order: N64Order) -> Vec<u8> {
    let mut rom = vec![0u8; 0x1000];
    rom[0..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
    rom[0x20..0x2A].copy_from_slice(b"TEST ROM  ");
    rom[0x3B..0x3F].copy_from_slice(code);
    for (i, b) in rom.iter_mut().enumerate().skip(0x40) {
        *b = (i * 7) as u8;
    }
    to_big_endian(&mut rom, order); // the same swap both ways
    rom
}

fn npdm(program_id: u64) -> Vec<u8> {
    let mut data = vec![0u8; 0x100];
    data[0..4].copy_from_slice(b"META");
    data[0x70..0x74].copy_from_slice(&0x80u32.to_le_bytes());
    data[0x80..0x84].copy_from_slice(b"ACI0");
    data[0x90..0x98].copy_from_slice(&program_id.to_le_bytes());
    data
}

fn best(found: &HashMap<String, Vec<DumpCandidate>>, id: &str) -> Option<(String, String, bool)> {
    found.get(id).and_then(|list| list.first()).map(|c| {
        let name = Path::new(&c.path).file_name().unwrap().to_string_lossy().to_string();
        (name, c.reason.clone(), c.confident)
    })
}

#[test]
fn crc32_matches_the_standard_check_value() {
    assert_eq!(!crc32_update(!0, b"123456789"), 0xCBF4_3926);
}

#[test]
fn reads_n64_game_codes_in_every_byte_order() {
    let tmp = TempDir::new();
    for (name, order) in [
        ("a.z64", N64Order::Big),
        ("b.v64", N64Order::Swapped),
        ("c.n64", N64Order::Little),
    ] {
        let path = tmp.file(name, &n64_rom(b"NSME", order));
        assert_eq!(n64_game_code(&path), Some(("NSME".to_string(), order)), "{name}");
    }
    let junk = tmp.file("d.z64", &[0u8; 0x40]);
    assert_eq!(n64_game_code(&junk), None);
}

#[test]
fn reads_title_ids_from_names_and_packages() {
    assert_eq!(
        ids_in_name("Donkey Kong Bananza [040074A01BF12000][v0]"),
        vec![0x0400_74A0_1BF1_2000]
    );
    assert!(ids_in_name("x0100F2C0115B6000 and 0000000000000000").is_empty());

    let tmp = TempDir::new();
    let package = tmp.file(
        "g.nup",
        &nup(&[0x0400_74A0_1BF1_2000, 0x0400_74A0_1BF1_2800, 0x0400_74A0_1BF1_3001]),
    );
    assert_eq!(
        nup_titles(&package),
        Some(vec![
            (0x0400_74A0_1BF1_2000, true),
            (0x0400_74A0_1BF1_2800, true),
            (0x0400_74A0_1BF1_3001, false),
        ])
    );
    let not_nup = tmp.file("h.nup", &[1u8; 0x200]);
    assert_eq!(nup_titles(&not_nup), None);
    let update = tmp.file("u.nsp", &nsp(0x0100_F2C0_115B_6800));
    assert_eq!(nsp_ticket_ids(&update), vec![0x0100_F2C0_115B_6800]);
    tmp.file("x/exefs/main.npdm", &npdm(0x0100_0000_000F_E000));
    assert_eq!(npdm_program_id(&tmp.0.join("x")), Some(0x0100_0000_000F_E000));
}

#[test]
fn game_names_match_subtitles_and_initials() {
    let names = GameNames::new("The Legend of Zelda: Tears of the Kingdom");
    let fits = |text: &str| names.matches(&found(PathBuf::from(text), false, "nsp".into(), 0));
    assert!(fits("D:\\Dumps\\Zelda TotK.nsp").1);
    assert_eq!(fits("D:\\Dumps\\Tears of the Kingdom.nsp").0, 1.0);
    assert_eq!(fits("D:\\Dumps\\TearsOfTheKingdom.nsp").0, 1.0);
    let botw = fits("D:\\Dumps\\The Legend of Zelda - Breath of the Wild.nsp");
    assert!(botw.0 < 0.75 && !botw.1);

    let odyssey = GameNames::new("Super Mario Odyssey");
    let party = odyssey.matches(&found(PathBuf::from("D:\\Super Mario Party.nsp"), false, "nsp".into(), 0));
    assert!(party.0 < 0.75 && !party.1);
}

#[test]
fn finds_nup_packages_by_their_titles_and_refuses_another_game() {
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "inputs": [
            {"id": "game", "formats": [{"type": "file", "extensions": ["nup"]}, {"type": "folder"}],
             "check": {"ids": ["040074A01BF12000", "040074A01BF12800"]}},
            {"id": "update", "role": "update", "formats": [{"type": "file", "extensions": ["nup"]}]},
            {"id": "dlc", "role": "dlc", "formats": [{"type": "file", "extensions": ["nup"]}]}]}"#,
    );
    let dumps = TempDir::new();
    dumps.file("Switch 2/base.nup", &nup(&[0x0400_74A0_1BF1_2000]));
    dumps.file("Switch 2/upd.nup", &nup(&[0x0400_74A0_1BF1_2800]));
    dumps.file("Switch 2/extra.nup", &nup(&[0x0400_74A0_1BF1_3001]));
    dumps.file("Switch 2/Donkey Kong Bananza other.nup", &nup(&[0x0400_1111_2222_3000]));

    let inputs = [
        spec("game", "game", true, true, &["nup"]),
        spec("update", "update", true, false, &["nup"]),
        spec("dlc", "dlc", true, false, &["nup"]),
    ];
    let found = find_candidates_in(
        "Donkey Kong Bananza",
        &install.0,
        &inputs,
        &[dumps.path()],
        &[],
    );
    assert_eq!(best(&found, "game"), Some(("base.nup".into(), "id".into(), true)));
    assert_eq!(best(&found, "update"), Some(("upd.nup".into(), "id".into(), true)));
    assert_eq!(best(&found, "dlc"), Some(("extra.nup".into(), "id".into(), true)));
    assert!(found
        .values()
        .flatten()
        .all(|c| !c.path.contains("other.nup")));
}

#[test]
fn a_switch_2_edition_s_nup_is_the_game() {
    // Super Mario Bros. Wonder - Nintendo Switch 2 Edition (2026-12-10): its program's ID ends in
    // 001, like an add-on's, and the .nup was left out. Its titles: the game, its update, the
    // Bellabel Park add-on, which alone has no code.
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "inputs": [
            {"id": "game", "role": "game",
             "formats": [{"type": "file", "extensions": ["nup"]}, {"type": "folder"}],
             "check": {"nup_build_id": "ec47e6f8"}}]}"#,
    );
    let dumps = TempDir::new();
    dumps.file(
        "NUPs/Super.Mario.Bros.Wonders.Switch.2.Edition_(v1.2.1_&_DLC)_(EU)-NX.nup",
        &nup_with(&[
            (0x0400_1510_0B51_4001, true),
            (0x0400_1510_0B51_4001, true),
            (0x0100_1510_0B51_5001, false),
        ]),
    );
    let found = find_candidates_in(
        "Super Mario Bros. Wonder",
        &install.0,
        &[spec("game", "game", true, true, &["nup"])],
        &[dumps.path()],
        &[],
    );
    let (name, reason, _) = best(&found, "game").expect("the .nup is offered");
    assert!(name.starts_with("Super.Mario.Bros.Wonders"), "{name}");
    assert_eq!(reason, "name");

    // An add-on alone is still not the game
    let addon = TempDir::new();
    addon.file("Super Mario Bros. Wonder DLC.nup", &nup_with(&[(0x0100_1510_0B51_5001, false)]));
    let found = find_candidates_in(
        "Super Mario Bros. Wonder",
        &install.0,
        &[spec("game", "game", true, true, &["nup"])],
        &[addon.path()],
        &[],
    );
    assert_eq!(best(&found, "game"), None);
}

#[test]
fn an_update_that_keeps_its_game_id_goes_to_the_update_row() {
    // In a .nup, an update can keep the game's title ID, with a newer version
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "inputs": [
            {"id": "game", "formats": [{"type": "file", "extensions": ["nup"]}],
             "check": {"ids": ["040074A01BF12000", "040074A01BF12800"]}},
            {"id": "update", "role": "update", "formats": [{"type": "file", "extensions": ["nup"]}]}]}"#,
    );
    let dumps = TempDir::new();
    dumps.file("DKB/Donkey Kong Bananza.nup", &nup(&[0x0400_74A0_1BF1_2000]));
    dumps.file("DKB/Donkey Kong Bananza Update 3.2.0.nup", &nup(&[0x0400_74A0_1BF1_2000]));

    let inputs = [
        spec("game", "game", true, false, &["nup"]),
        spec("update", "update", true, false, &["nup"]),
    ];
    let found = find_candidates_in(
        "Donkey Kong Bananza",
        &install.0,
        &inputs,
        &[dumps.path()],
        &[],
    );
    assert_eq!(
        best(&found, "game"),
        Some(("Donkey Kong Bananza.nup".into(), "id".into(), true))
    );
    assert_eq!(
        best(&found, "update"),
        Some(("Donkey Kong Bananza Update 3.2.0.nup".into(), "id".into(), true))
    );
}

#[test]
fn finds_an_extracted_game_by_its_folder_name() {
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "game": {"kind": "folder", "check": {"file": "exefs/main"}}}"#,
    );
    let dumps = TempDir::new();
    dumps.file("Super Mario Odyssey/exefs/main", b"nso");
    dumps.dir("Super Mario Odyssey/romfs");
    dumps.file("Mario Kart World/exefs/main", b"nso");
    dumps.dir("Mario Kart World/romfs");
    dumps.dir("Super Mario Odyssey copy/romfs"); // no exefs: not an extracted game

    let inputs = [spec("game", "game", false, true, &[])];
    let found = find_candidates_in(
        "Super Mario Odyssey",
        &install.0,
        &inputs,
        &[dumps.path()],
        &[],
    );
    let list = &found["game"];
    assert_eq!(list.len(), 1);
    assert!(list[0].folder && list[0].confident);
    assert!(list[0].path.ends_with("Super Mario Odyssey"));
}

#[test]
fn tells_the_game_from_its_update_by_their_tickets() {
    let install = TempDir::new();
    let dumps = TempDir::new();
    dumps.file("Switch/Zelda TotK.nsp", &nsp(0x0100_F2C0_115B_6000));
    dumps.file("Switch/Zelda TotK 1.2.1.nsp", &nsp(0x0100_F2C0_115B_6800));
    dumps.file("Switch/Zelda BotW.nsp", &nsp(0x0100_5090_0B85_8000));
    dumps.file("Keys/prod.keys", b"master_key_00 = 00112233445566778899aabbccddeeff\n");
    dumps.file("Keys/title.keys", b"01007ef00011e000 = 00112233445566778899aabbccddeeff\n");

    let mut keys = spec("keys", "key", true, false, &["keys"]);
    keys.label = "Your console's prod.keys".into();
    let inputs = [
        spec("game", "game", true, false, &["xci", "nsp", "xcz", "nsz"]),
        spec("update", "update", true, false, &["nsp", "nsz"]),
        keys,
        spec("firmware", "other", false, true, &[]),
    ];
    let found = find_candidates_in(
        "The Legend of Zelda: Tears of the Kingdom",
        &install.0,
        &inputs,
        &[dumps.path()],
        &[],
    );
    assert_eq!(best(&found, "game"), Some(("Zelda TotK.nsp".into(), "name".into(), true)));
    assert_eq!(
        best(&found, "update"),
        Some(("Zelda TotK 1.2.1.nsp".into(), "name".into(), true))
    );
    assert_eq!(found["update"].len(), 1);
    assert_eq!(best(&found, "keys"), Some(("prod.keys".into(), "keys".into(), true)));
    assert!(!found.contains_key("firmware"));
}

#[test]
fn offers_the_keys_an_emulator_already_has() {
    let install = TempDir::new();
    let emulator = TempDir::new();
    emulator.file("system/prod.keys", b"master_key_00 = 00112233445566778899aabbccddeeff\n");
    let inputs = [spec("prod", "key", true, false, &["keys"])];
    let found = find_candidates_in(
        "Any game",
        &install.0,
        &inputs,
        &[],
        &[("Ryujinx".to_string(), emulator.0.join("system"))],
    );
    let best = &found["prod"][0];
    assert_eq!(best.reason, "emulator");
    assert_eq!(best.source.as_deref(), Some("Ryujinx"));
    assert!(best.confident);
}

#[test]
fn offers_the_keys_lichii_already_has() {
    let install = TempDir::new();
    let appdata = TempDir::new();
    appdata.file("lichii/keys/prod.keys", b"master_key_00 = 00112233445566778899aabbccddeeff\n");
    let inputs = [spec("prod", "key", true, false, &["keys"])];
    let found = find_candidates_in(
        "Any game",
        &install.0,
        &inputs,
        &[],
        &emulator_key_folders_in(&appdata.0),
    );
    let best = &found["prod"][0];
    assert_eq!(best.reason, "emulator");
    assert_eq!(best.source.as_deref(), Some("Lichii"));
    assert!(best.path.ends_with("prod.keys"));
}

/// Dumped again after a system update, the console's keys hold more: that copy comes first,
/// wherever it is, and a file by that name holding no key is never offered.
#[test]
fn offers_the_most_complete_keys_first_and_never_a_file_without_keys() {
    let install = TempDir::new();
    let dumps = TempDir::new();
    dumps.file("A backup/prod.keys", b"master_key_00 = 00\n");
    dumps.file("Switch/keys/prod.keys", b"master_key_00 = 00\nmaster_key_15 = 15\n");
    dumps.file("Broken/prod.keys", b"not keys");
    let emulator = TempDir::new();
    emulator.file("keys/prod.keys", b"master_key_00 = 00\n");
    let inputs = [spec("keys", "key", true, false, &["keys"])];
    let found = find_candidates_in(
        "Any game",
        &install.0,
        &inputs,
        &[dumps.path()],
        &[("Eden".to_string(), emulator.0.join("keys"))],
    );
    let offered: Vec<String> = found["keys"].iter().map(|c| c.path.replace('\\', "/")).collect();
    assert_eq!(offered.len(), 3, "{offered:?}");
    assert!(offered[0].ends_with("Switch/keys/prod.keys"), "{offered:?}");
    assert!(found["keys"][0].confident);
    // Among equals, the player's folders before an emulator's
    assert!(offered[1].ends_with("A backup/prod.keys"), "{offered:?}");
    assert_eq!(found["keys"][2].reason, "emulator");
    assert!(!offered.iter().any(|p| p.contains("Broken")));
}

#[test]
fn verifies_a_known_n64_dump_in_any_byte_order() {
    let rom = n64_rom(b"NSME", N64Order::Big);
    let crc = !crc32_update(!0, &rom);
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        format!(
            r#"{{"format": 1, "inputs": [{{"id": "game", "formats": [{{"type": "file", "extensions": ["z64", "v64", "n64"]}}],
                "check": {{"n64_id": "SM"}}, "dumps": [{{"name": "Test (USA)", "size": {}, "crc32": "{:08x}"}}]}}]}}"#,
            rom.len(),
            crc
        )
        .as_bytes(),
    );
    let dumps = TempDir::new();
    dumps.file("N64/my rom.v64", &n64_rom(b"NSME", N64Order::Swapped));
    dumps.file("N64/other game.z64", &n64_rom(b"NZLE", N64Order::Big));

    let inputs = [spec("game", "game", true, false, &["z64", "v64", "n64"])];
    let found = find_candidates_in("Test", &install.0, &inputs, &[dumps.path()], &[]);
    assert_eq!(found["game"].len(), 1);
    assert_eq!(best(&found, "game"), Some(("my rom.v64".into(), "verified".into(), true)));
}

#[test]
fn a_dump_listed_without_its_size_is_checked_on_files_that_fit_only() {
    // DATA-07: every file of the format was read whole for its CRC, outside the time budget
    let rom: Vec<u8> = (0..(256u32 << 10)).map(|i| i.wrapping_mul(7) as u8).collect();
    let crc = !crc32_update(!0, &rom);
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        format!(
            r#"{{"format": 1, "inputs": [{{"id": "game",
                "formats": [{{"type": "file", "extensions": ["z64"]}}],
                "dumps": [{{"crc32": "{:08x}"}}]}}]}}"#,
            crc
        )
        .as_bytes(),
    );
    let dumps = TempDir::new();
    dumps.file("zz.z64", &rom); // the right content, under a name that says nothing
    let named = dumps.file("Test Game (USA).z64", &rom);

    let inputs = [spec("game", "game", true, false, &["z64"])];
    let offered = find_candidates_in("Test Game", &install.0, &inputs, &[dumps.path()], &[]);
    assert_eq!(offered["game"].len(), 1, "{offered:?}");
    assert_eq!(
        best(&offered, "game"),
        Some(("Test Game (USA).z64".into(), "verified".into(), true))
    );

    // Past the time budget, nothing more is read whole: the name alone speaks
    let needs = build_needs(&inputs, &manifest_inputs(&install.0));
    let file = found(named, false, "z64".into(), rom.len() as u64);
    let facts = facts_of(&file, true);
    let names = GameNames::new("Test Game");
    let families = Families::default();
    let in_time = score(&needs[0], &file, &facts, &names, &families, Instant::now() + WIZARD.time);
    assert_eq!(in_time.map(|s| s.reason), Some("verified"));
    let late = score(&needs[0], &file, &facts, &names, &families, Instant::now());
    assert_eq!(late.map(|s| s.reason), Some("name"));
}

#[test]
fn the_game_s_own_folder_is_never_its_dump() {
    // Wonder installed inside its extracted dump got that folder offered, and its
    // builder refused it ("Keep the dump, output and build cache in separate folders")
    let manifest: &[u8] =
        br#"{"format": 1, "game": {"kind": "folder", "check": {"file": "exefs/main"}}}"#;
    let dumps = TempDir::new();
    dumps.file("Super Mario Bros. Wonder/exefs/main", b"nso");
    dumps.dir("Super Mario Bros. Wonder/romfs");
    let inside = dumps.file("Super Mario Bros. Wonder/Wondershot/recomplauncher.json", manifest);
    let inputs = [spec("game", "game", false, true, &[])];
    let game = "Super Mario Bros. Wonder";
    let offered = find_candidates_in(game, inside.parent().unwrap(), &inputs, &[dumps.path()], &[]);
    assert!(!offered.contains_key("game"), "{offered:?}");
    // The game's own folder holding exefs and romfs is not its dump either
    let own = dumps.0.join("Super Mario Bros. Wonder");
    std::fs::copy(&inside, own.join("recomplauncher.json")).unwrap();
    assert!(!find_candidates_in(game, &own, &inputs, &[dumps.path()], &[]).contains_key("game"));

    // Installed elsewhere, the same dump is offered
    let elsewhere = TempDir::new();
    elsewhere.file("recomplauncher.json", manifest);
    let offered = find_candidates_in(game, &elsewhere.0, &inputs, &[dumps.path()], &[]);
    assert_eq!(best(&offered, "game"), Some((game.into(), "name".into(), true)));
}

#[test]
fn leaves_out_files_whose_name_does_not_fit() {
    let install = TempDir::new();
    let dumps = TempDir::new();
    dumps.file("Super Mario Party.nsp", b"x");
    dumps.file("Mario Kart 8 Deluxe.xci", b"x");
    let inputs = [spec("game", "game", true, false, &["nsp", "xci"])];
    let found =
        find_candidates_in("Super Mario Odyssey", &install.0, &inputs, &[dumps.path()], &[]);
    assert!(found.is_empty());
}

#[test]
fn a_dump_near_the_top_is_found_before_time_runs_out_below() {
    // A folder of programs listed first used to take all the time the wizard has, and the .nup
    // in the folder beside it was never reached
    let tmp = TempDir::new();
    for i in 0..5 {
        tmp.file(&format!(r"A program\part {i}\file.txt"), b"x");
    }
    let nup = tmp.file(r"Games\game.nup", b"x");
    // Room for the top (2 entries), the program's folder (5) and the games' (1)
    let reach = Reach { depth: 10, entries: 8, time: Duration::from_secs(5) };
    let extensions = HashSet::from(["nup".to_string()]);
    let found = walk(&[tmp.0.clone()], &extensions, &HashSet::new(), false, &reach, |_| false);
    assert_eq!(found.iter().map(|f| f.path.clone()).collect::<Vec<_>>(), [nup]);
}

/// A dump folder listed inside another is searched once: below the other when its search goes
/// there, by itself when it never does (under a hidden folder, or too deep).
#[test]
fn a_dump_folder_inside_another_is_searched_once() {
    let tmp = TempDir::new();
    let hidden = tmp.file(r".claude\trial\Old backup\game.nup", b"x");
    let near = tmp.file(r"Games\game.nup", b"x");
    let deep = tmp.file(r"a\b\c\d\e\Deep\game.nup", b"x");
    let listed = |rel: &str| tmp.dir(rel).to_string_lossy().into_owned();
    let dirs = [tmp.path(), listed(r".claude\trial\Old backup"), listed("Games"), listed(r"a\b\c\d\e\Deep")];
    let roots = distinct_roots(&dirs);
    assert_eq!(roots.len(), 3, "the games beside, searched with the top: {roots:?}");
    let extensions = HashSet::from(["nup".to_string()]);
    let mut found: Vec<PathBuf> =
        walk(&roots, &extensions, &HashSet::new(), false, &LIBRARY, |_| false).into_iter().map(|f| f.path).collect();
    found.sort();
    let mut wanted = vec![hidden, near, deep];
    wanted.sort();
    assert_eq!(found, wanted);
    // Listed twice, still once
    let twice = [tmp.path(), listed("Games"), listed("Games")];
    let found = walk(&distinct_roots(&twice), &extensions, &HashSet::new(), false, &LIBRARY, |_| false);
    assert_eq!(found.len(), 1);
}

#[test]
fn the_library_looks_for_roms_in_folders_of_roms() {
    let tmp = TempDir::new();
    let rom = n64_rom(b"NSMP", N64Order::Big);
    let shelf = tmp.file(r"ROMs\Nintendo\N64\Europe\Mario\mario.z64", &rom);
    // Five folders down at most, and never in an installed game: its ROM is its own
    tmp.file(r"a\b\c\d\e\f\deep.z64", &rom);
    tmp.file(&format!(r"Ports\Bananza\{}", exe("dkb")), PROGRAM);
    tmp.file(r"Ports\Bananza\data\game.z64", &rom);
    assert_eq!(n64_roms(&[tmp.path()]), [shelf]);
}

#[test]
fn each_disc_of_a_game_in_two_goes_to_its_row() {
    use super::discs::tests::header;
    // Twin Snakes Recomp's manifest: both rows take the same IDs
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "inputs": [
            {"id": "disc1", "role": "disc", "formats": [{"type": "file", "extensions": ["rvz", "iso", "gcm", "wia", "gcz"]}],
             "check": {"ids": ["GGSEA4", "GGSPA4", "GGSJA4"]}},
            {"id": "disc2", "role": "disc", "formats": [{"type": "file", "extensions": ["rvz", "iso", "gcm", "wia", "gcz"]}],
             "check": {"ids": ["GGSEA4", "GGSPA4", "GGSJA4"]}}]}"#,
    );
    let dumps = TempDir::new();
    dumps.file("GC/mgs b.iso", &header("GGSPA4", 1, 0, "METAL GEAR SOLID"));
    dumps.file("GC/mgs a.iso", &header("GGSPA4", 0, 0, "METAL GEAR SOLID"));
    // Another game whose name fits better, and a file that is no disc
    dumps.file("GC/Metal Gear Solid - The Twin Snakes.iso", &header("GMSP01", 0, 0, "SUPER MARIO SUNSHINE"));
    let discs = [spec("disc1", "disc", true, false, &["rvz", "iso"]), spec("disc2", "disc", true, false, &["rvz", "iso"])];
    let found = find_candidates_in("Metal Gear Solid: The Twin Snakes", &install.0, &discs, &[dumps.path()], &[]);
    assert_eq!(best(&found, "disc1"), Some(("mgs a.iso".into(), "id".into(), true)));
    assert_eq!(best(&found, "disc2"), Some(("mgs b.iso".into(), "id".into(), true)));
    assert_eq!((found["disc1"].len(), found["disc2"].len()), (1, 1));
}

#[test]
fn a_wii_u_game_goes_to_the_project_that_takes_it() {
    use super::wiiu::tests::{app_xml, archive};
    // New Super Mario Bros. U's manifest
    let install = TempDir::new();
    install.file(
        "recomplauncher.json",
        br#"{"format": 1, "inputs": [
            {"id": "game", "formats": [{"type": "file", "extensions": ["wua"]}, {"type": "folder"},
              {"type": "file", "extensions": ["wud", "wux", "iso"], "requires": ["common"]}],
             "check": {"file": "code/red-pro2.rpx", "ids": ["0005000010101d00", "0005000010101e00"]}},
            {"id": "update", "role": "update", "optional": true, "formats": [{"type": "folder"}]},
            {"id": "luigi", "role": "dlc", "optional": true, "formats": [{"type": "folder"}]}]}"#,
    );
    let inputs = [
        spec("game", "game", true, true, &["wua", "wud", "wux", "iso"]),
        spec("update", "update", false, true, &[]),
        spec("luigi", "dlc", false, true, &[]),
    ];
    let look = |dumps: &TempDir| find_candidates_in("New Super Mario Bros. U", &install.0, &inputs, &[dumps.path()], &[]);
    let dumps = TempDir::new();
    let extracted = |folder: &str, id: &str, program: &str| {
        for sub in ["content", "meta"] {
            dumps.dir(&format!("{folder}/{sub}"));
        }
        dumps.file(&format!("{folder}/code/app.xml"), app_xml(id, "0000").as_bytes());
        dumps.file(&format!("{folder}/code/{program}"), b"");
    };
    // Its archive, update inside, is the game all the same
    dumps.file("Wii U/mario (EU) (Update 1.3.0).wua", &archive(&["0005000010101e00_v0", "0005000e10101e00_v64"]));
    dumps.file("Wii U/New Super Mario Bros. U Deluxe.wua", &archive(&["0005000010143600_v0"]));
    extracted("Wii U/patch", "0005000E10101E00", "red-pro2.rpx");
    // A Switch game extracted under the same name
    dumps.dir("Switch/New Super Mario Bros. U/exefs");
    dumps.dir("Switch/New Super Mario Bros. U/romfs");
    let found = look(&dumps);
    assert_eq!(best(&found, "game"), Some(("mario (EU) (Update 1.3.0).wua".into(), "id".into(), true)));
    assert_eq!(found["game"].len(), 1, "{:?}", found["game"]);
    assert_eq!(best(&found, "update"), Some(("patch".into(), "id".into(), true)));
    assert!(!found.contains_key("luigi"), "the add-on is asked for by a folder inside it");

    // Extracted, it is the game too
    let dumps = TempDir::new();
    for sub in ["content", "meta"] {
        dumps.dir(&format!("nsmbu/{sub}"));
    }
    dumps.file("nsmbu/code/app.xml", app_xml("0005000010101D00", "0000").as_bytes());
    dumps.file("nsmbu/code/red-pro2.rpx", b"");
    assert_eq!(best(&look(&dumps), "game"), Some(("nsmbu".into(), "id".into(), true)));

    // And never goes to a Switch project
    let deluxe = [spec("game", "game", true, true, &["nsp"])];
    let install = TempDir::new();
    assert!(find_candidates_in("nsmbu", &install.0, &deluxe, &[dumps.path()], &[]).is_empty());
}

#[test]
fn the_library_s_discs_and_wii_u_games() {
    use super::discs::tests::header;
    use super::wiiu::tests::{app_xml, archive};
    let tmp = TempDir::new();
    let disc = tmp.file("Gamecube/Sunshine.rvz", &header("GMSP01", 0, 0, ""));
    let archived = tmp.file("Wii U/WWHD.wua", &archive(&["0005000010143600_v0"]));
    tmp.dir("Wii U/Zelda/content");
    tmp.dir("Wii U/Zelda/meta");
    tmp.file("Wii U/Zelda/content/inside.iso", b"x");
    let program = tmp.file("Wii U/Zelda/code/Zelda.rpx", b"");
    tmp.file("Wii U/Zelda/code/app.xml", app_xml("000500001019E600", "0051").as_bytes());
    // A program's folders by the same names are no game
    for sub in ["code", "content", "meta"] {
        tmp.dir(&format!("Website/{sub}"));
    }
    tmp.file("Website/content/disc.iso", b"x");
    let mut discs = disc_images(&[tmp.path()]);
    discs.sort();
    assert_eq!(discs, [disc, tmp.0.join("Website").join("content").join("disc.iso")]);
    let mut games = wiiu_games(&[tmp.path()]);
    games.sort();
    assert_eq!(games, [archived, program]);
}

/// With folders of GameCube and Wii U dumps in `MANGO_DUMPS`, separated by `;`: what Mango reads
/// of each file. Skipped without the variable.
#[test]
#[ignore]
fn live_the_player_s_discs_tell_their_games() {
    let Ok(dirs) = std::env::var("MANGO_DUMPS") else {
        eprintln!("MANGO_DUMPS not set: skipped");
        return;
    };
    let dirs: Vec<String> = dirs.split(';').map(str::to_string).collect();
    for path in disc_images(&dirs) {
        eprintln!("{}\n    {:?}", path.display(), discs::read_disc(&path));
    }
    for path in wiiu_games(&dirs) {
        let titles = if path.extension().is_some_and(|e| e == "wua") { wiiu::archive_titles(&path) } else { None };
        eprintln!("{}\n    {:x?}", path.display(), titles);
    }
    for dir in &dirs {
        eprintln!("{:?}", dumps_in(Path::new(dir), &HashMap::new()));
    }
}
