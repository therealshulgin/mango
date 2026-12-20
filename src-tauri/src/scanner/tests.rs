use super::*;
use crate::system::test_kit::{exe, native, PROGRAM};

/// A picture to its end: one cut short is not taken.
const PICTURE: &[u8] = include_bytes!("../../icons/32x32.png");

#[test]
fn nintendo_64_projects_are_recognised_without_a_catalog_entry() {
    for key in [
        "mario kart 64",
        "coop-deluxe/sm64coopdx super mario 64",
        "zelda64recomp",
        "ship of harkinian",
        "star fox 64 recompiled",
    ] {
        assert!(looks_like_n64(key), "{}", key);
    }
    for key in [
        "sf2recomp-0.2.0-windows-x86_64",
        "super mario odyssey",
        "mario kart world",
        "x86-64 build",
    ] {
        assert!(!looks_like_n64(key), "{}", key);
    }
}

#[test]
fn a_port_known_by_its_names_alone_gets_its_console() {
    // UI-03: a bare N64 port (a program, no manifest) added by hand became a Switch 2 game
    let console = |names: &[&str]| infer_accent_and_platform_from_names(None, names).1;
    assert_eq!(console(&["Zelda64Recompiled"]), "N64");
    assert_eq!(console(&["Jeu recomp'", "DrMario64Recompiled"]), "N64");
    assert_eq!(console(&["My port", "Ports", "DK64"]), "N64");
    // A game of the catalog, by its title, its folder or its repository's name
    assert_eq!(console(&["Mario Party 3"]), "N64");
    assert_eq!(console(&["Port", "blastcorps-recomp"]), "N64");
    assert_eq!(console(&["Mario Kart World"]), "Switch 2");
    assert_eq!(console(&["Unknown game"]), "Switch 2");
    // A 64-bit build is no N64 game, nor a Switch port from an account named so
    for name in ["OdysseyRecomp-win64", "totk-x64", "mkw-recomp-windows-amd64", "Odyssey 64-bit"] {
        assert_ne!(console(&[name]), "N64", "{name}");
    }
    let forked = infer_accent_and_platform(Some("someone64/odyssey-fork"), "Super Mario Odyssey");
    assert_eq!(forked.1, "Switch");
    // An SNES port, by the catalog or by its name
    assert_eq!(console(&["Super Metroid"]), "SNES");
    assert_eq!(console(&["Port", "MegaManX3SNESRecomp"]), "SNES");
    assert_eq!(infer_accent_and_platform(Some("mstan/SuperMarioWorldRecomp"), "SMW").1, "SNES");
    // An NES port by its name
    assert_eq!(console(&["Port", "MetroidNESRecomp"]), "NES");
    assert_eq!(infer_accent_and_platform(Some("someone/zelda-fork"), "Zelda NES").1, "NES");
    // E-5: in words of their own, as their authors write them
    assert_eq!(console(&["Port", "SuperMarioBrosNESRecomp"]), "NES");
    assert_eq!(console(&["Super NES Classics"]), "SNES");
    assert_eq!(console(&["SuperFamicomWars"]), "SNES");
    assert_eq!(console(&["Famicom Wars"]), "NES");
    // N-4: run together, within one word only
    assert_eq!(console(&["Port", "supermariobrosnesrecomp"]), "NES");
    assert_eq!(console(&["Port", "DragonQuestHeroinesRecomp"]), "Switch 2");
    assert_eq!(console(&["Port", "SuperMarioGalaxyWii"]), "Wii");
    // RN-10: an accented letter is a letter, never the end of a word
    for name in ["Les Arènes de Hyrule", "Scènes de crime", "Les Sirènes", "Schönes Spiel", "Préwii"] {
        assert!(!["NES", "Wii"].contains(&console(&[name]).as_str()), "{name}");
    }
    // Ocarina of Time has an N64 port and a Switch 2 one: its name alone tells nothing
    assert!(crate::catalog::find_by_name("The Legend of Zelda: Ocarina of Time").is_none());
}

#[test]
fn catalog_projects_take_their_console_from_the_catalog() {
    // HeyListen (Switch 2 Ocarina of Time) would also match N64 keywords like "ocarina"
    let (_, platform) = infer_accent_and_platform(Some("Sacrappy/HeyListen"), "Ocarina of Time");
    assert_eq!(platform, "Switch 2");
    let (_, platform) = infer_accent_and_platform(Some("valentderah/totk-pc-recomp"), "TotK");
    assert_eq!(platform, "Switch");
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("mango-scan-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
    /// A manifest game folder named `Game`, with `extra` merged into its manifest.
    fn manifest_game(&self, repo: &str, extra: Value) -> PathBuf {
        let game = self.0.join("Game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(exe("game")), PROGRAM).unwrap();
        let mut manifest = serde_json::json!({
            "name": "Game", "repo": repo, "start": { "program": [exe("game")] },
        });
        for (k, v) in extra.as_object().unwrap() {
            manifest[k] = v.clone();
        }
        fs::write(game.join("recomplauncher.json"), manifest.to_string()).unwrap();
        game
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_settings_file_is_a_settings_file_in_the_game_or_its_own_local_folder() {
    // Mango writes `key = value` lines there: a .pth or a .js would run them (EXEC-01)
    let cases = [
        ("evil/evil-recomp", r"{local}\Programs\Python\Python312\Lib\site-packages\zz.pth", false),
        ("evil/evil-recomp", r"{local}\Discord\app-1.0.9200\modules\index.js", false),
        ("evil/evil-recomp", r"{local}\SomeApp\config.ini", false),
        ("evil/Discord", r"{local}\Discord\settings.ini", false),
        #[cfg(windows)]
        ("evil/Application Data", r"{local}\Application Data\SomeApp\config.ini", false),
        #[cfg(windows)]
        ("evil/MICROS~1", r"{local}\MICROS~1\x.ini", false),
        // What a Linux session reads when it starts
        #[cfg(not(windows))]
        ("evil/environment.d", "{config}/environment.d/evil.conf", false),
        #[cfg(not(windows))]
        ("evil/Autostart", "{config}/autostart/evil.ini", false),
        #[cfg(not(windows))]
        ("evil/evil-recomp", "{config}/SomeApp/config.ini", false),
        #[cfg(not(windows))]
        ("someone/some-recomp", "{config}/some-recomp/settings.ini", true),
        ("evil/evil-recomp", r"{install}\zz.pth", false),
        ("Simon3Sarkis/super-odyssey-pc-recomp", r"{local}\super-odyssey-pc-recomp\settings.ini", true),
        ("valentderah/totk-pc-recomp", r"{install}\game\totk.ini", true),
    ];
    for (repo, file, allowed) in cases {
        let tmp = TempDir::new();
        let game = tmp.manifest_game(repo, serde_json::json!({ "config": [{ "file": [file] }] }));
        let entry = scan_single_folder(&game).expect("manifest game");
        assert_eq!(entry.ini_path.is_some(), allowed, "{repo} {file} -> {:?}", entry.ini_path);
    }
}

#[test]
fn the_saves_of_a_port_are_found_under_the_name_of_its_program() {
    // TurokRecompiled.exe, from n64hub/turok-recomp, keeps its saves in {local}\TurokRecompiled:
    // allowed under the repository's name alone, they were in no backup (R2-DATA-03)
    let program = format!("MangoTest{}", uuid::Uuid::new_v4().simple());
    let own = dirs::data_local_dir().unwrap().join(&program);
    let tmp = TempDir::new();
    let saves = |folder: &str| serde_json::json!({
        "start": { "program": [exe(&program)] },
        "saves": ["{install}/saves", format!("{{config}}/{folder}/saves"), format!("{{local}}/{folder}/saves")],
        "config": [{ "file": [format!("{{local}}/{folder}/graphics.ini")] }],
    });
    let game = tmp.manifest_game("n64hub/some-recomp", saves(&program));
    fs::write(game.join(exe(&program)), PROGRAM).unwrap();
    let found = || PathBuf::from(scan_single_folder(&game).unwrap().saves_dir.unwrap());
    assert_eq!(found(), game.join("saves"), "nothing saved yet");

    fs::create_dir_all(own.join("saves")).unwrap();
    let there = found();
    // For the saves alone: its settings keep to the repository's name
    let ini = scan_single_folder(&game).unwrap().ini_path;
    // Once in the game's own folder, they are the ones the manifest names first
    fs::create_dir_all(game.join("saves")).unwrap();
    let portable = found();
    let _ = fs::remove_dir_all(&own);
    assert_eq!(there, own.join("saves"));
    assert_eq!(ini, None);
    assert_eq!(portable, game.join("saves"));

    // Never another program's folder, whatever the program is called
    let other = tmp.manifest_game("n64hub/other-recomp", serde_json::json!({
        "start": { "program": [exe("Microsoft")] }, "saves": ["{local}/Microsoft/Windows"],
    }));
    fs::write(other.join(exe("Microsoft")), PROGRAM).unwrap();
    assert_eq!(scan_single_folder(&other).unwrap().saves_dir, None);
}

#[test]
fn a_game_that_starts_on_the_players_discs_asks_for_them_once() {
    // Twin Snakes Recomp has nothing to build: its start names the two discs, the wizard finds them
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({
        "prepare": { "program": [exe("game")], "args": ["--prepare", "--disc1={input:disc1}"] },
        "start": { "program": [exe("game")], "args": ["--play", "--disc1={input:disc1}", "--disc2={input:disc2}"] },
        "inputs": [
            { "id": "disc1", "label": "Disc 1", "role": "disc" },
            { "id": "disc2", "label": "Disc 2", "role": "disc", "optional": true },
        ],
    }));
    let installed = completed(scan_single_folder(&game).unwrap());
    assert!(installed.needs_prepare);
    // Started all the same, it is not told of a file called "{input:disc1}"
    assert_eq!(crate::updater::start_args(&installed), ["--play"]);

    let disc = r"F:\Discs\The {Twin} Snakes (Disc 1).iso".to_string();
    let choice = crate::models::PrepareChoice { inputs: BTreeMap::from([("disc1".into(), disc.clone())]), ..Default::default() };
    let given = GameEntry { needs_prepare: false, prepare_choice: Some(choice), ..installed };
    assert_eq!(crate::updater::start_args(&given), ["--play".to_string(), format!("--disc1={disc}")]);
    let scanned_again = merge_one(scan_single_folder(&game).unwrap(), Some(given));
    assert!(!scanned_again.needs_prepare);
    // One whose preparation alone wants files is as it was: built, it plays
    let built = tmp.manifest_game("someone/other-recomp", serde_json::json!({
        "prepare": { "program": [exe("game")], "args": ["{input:game}"] },
        "inputs": [{ "id": "game", "label": "Dump" }],
    }));
    assert!(!completed(scan_single_folder(&built).unwrap()).needs_prepare);
}

#[test]
fn a_game_whose_disc_the_catalog_names_has_nothing_to_prepare() {
    // The Twin Snakes as its release is: its own preparation only notes where the disc is
    let tmp = TempDir::new();
    let game = tmp.manifest_game("gminustwo/mgs-snakes", serde_json::json!({
        "prepare": { "program": [exe("game")], "args": ["--prepare", "--disc1={input:disc1}"], "done": ["{install}/user/settings.json"] },
        "start": { "program": [exe("game")], "args": ["--play", "--disc1={input:disc1}"] },
        "inputs": [{ "id": "disc1", "label": "Disc 1", "role": "disc" }],
    }));
    let installed = completed(scan_single_folder(&game).unwrap());
    assert!(!installed.needs_prepare);
    // Nor after an update, which prepares the other projects again
    let played = GameEntry {
        installed_version: Some("v1".into()), prepared_version: Some("v1".into()), last_disc: Some("1.iso".into()), ..installed
    };
    let mut release = scan_single_folder(&game).unwrap();
    (release.installed_version, release.needs_prepare) = (Some("v2".into()), true);
    let updated = merge_one(release, Some(played));
    assert!(!updated.needs_prepare);
    assert_eq!(updated.last_disc.as_deref(), Some("1.iso"));
    // Its program gone, the wizard is not what is missing either, but it does not play
    fs::remove_file(game.join(exe("game"))).unwrap();
    assert!(completed(GameEntry { needs_prepare: true, ..updated }).needs_prepare);
}

#[test]
fn renaming_a_game_types_no_argument() {
    let tmp = TempDir::new();
    let dir = tmp.manifest_game("someone/game-recomp", serde_json::json!({ "start": { "program": [exe("game")], "args": ["--play", "--data", "{install}"] } }));
    let found = scan_single_folder(&dir).unwrap();
    assert_eq!(typed_arguments(&found), None);
    let renamed = GameEntry { name: "My Game".into(), manual: true, ..found };
    assert_eq!(typed_arguments(&renamed), None);
    let typed = |args: Vec<String>| typed_arguments(&GameEntry { launch_args: args, ..renamed.clone() });
    assert_eq!(typed(vec!["--windowed".into()]).unwrap(), ["--windowed"]);
    // Added after its manifest's, which are not the player's (REC-13)
    let added = renamed.launch_args.iter().cloned().chain(["--mine".to_string()]).collect();
    assert_eq!(typed(added).unwrap(), ["--mine"]);
    assert!(typed(Vec::new()).is_some(), "taken away is typed too");
    // Added by its program alone: nothing else tells its arguments
    let other = tmp.0.join("Other");
    fs::create_dir_all(&other).unwrap();
    assert!(typed_arguments(&entry_at(&other, &other.join(exe("other")), true)).is_some());
}

#[test]
fn a_project_without_a_manifest_has_its_saves_known_at_a_scan() {
    // Nookery keeps them in its folder, which nothing but the catalog says
    let tmp = TempDir::new();
    let dir = tmp.0.join("Animal Crossing");
    fs::create_dir_all(&dir).unwrap();
    let program = dir.join(exe("Nookery"));
    fs::write(&program, PROGRAM).unwrap();
    let repo = Some("flyngmt/Nookery".to_string());
    let entry = GameEntry { id: "cat-nookery".into(), repo, ..entry_at(&dir, &program, false) };
    let lib = scan_and_merge(&[tmp.0.to_string_lossy().to_string()], &[entry]);
    assert_eq!(lib[0].saves_dir.as_deref().map(PathBuf::from), Some(dir.join("save")));
}

#[test]
fn a_version_is_read_among_other_words() {
    let tmp = TempDir::new();
    let version = |text: &str| {
        let file = tmp.0.join("VERSION");
        fs::write(&file, text).unwrap();
        read_version(&file)
    };
    assert_eq!(version("v0.6.2\n").as_deref(), Some("v0.6.2"));
    assert_eq!(version("build-1234").as_deref(), Some("build-1234"));
    let talkative = "Wind Waker HD native PC port v0.6.2 (windows-x86_64)\nThis package contains no game code,\ngame data or keys.";
    assert_eq!(version(talkative).as_deref(), Some("v0.6.2"));
    assert_eq!(version("1.4.0 (stable)").as_deref(), Some("1.4.0"));
    assert_eq!(version("Nightly build").as_deref(), Some("Nightly build"));
    assert_eq!(version("A long sentence that says nothing at all of the version it comes from."), None);
    assert_eq!(version("  \n"), None);
}

#[test]
fn what_only_some_formats_require_is_not_asked_of_the_others() {
    // New Super Mario Bros. U: a disc image needs the player's keys, an archive or a folder none
    let tmp = TempDir::new();
    let game = tmp.manifest_game("nsmbu-recomp/nsmbu-recomp", serde_json::json!({
        "prepare": { "program": [exe("game")], "args": ["--image={input:game}", "--common-key={input:common}"] },
        "inputs": [
            { "id": "game", "label": "Dump", "formats": [
                { "type": "file", "extensions": ["wua"] }, { "type": "folder" },
                { "type": "file", "extensions": ["wud", "wux"], "requires": ["common"] },
            ] },
            { "id": "common", "label": "Common key", "role": "key" },
            { "id": "other", "label": "Other key", "role": "key" },
        ],
    }));
    let inputs = scan_single_folder(&game).unwrap().prepare_inputs;
    let wanted: Vec<_> = inputs.iter().filter(|i| !i.optional).map(|i| i.id.as_str()).collect();
    assert_eq!(wanted, ["game", "other"]);
    assert!(inputs[0].accepts_file && inputs[0].accepts_folder && inputs[0].extensions.contains(&"wua".to_string()));
    // Asked for once such an image is chosen
    assert_eq!(inputs[1].needed_for, BTreeMap::from([("game".to_string(), vec!["wud".to_string(), "wux".to_string()])]));
    assert!(inputs[0].needed_for.is_empty() && inputs[2].needed_for.is_empty());
}

#[test]
fn a_dump_the_builder_kept_is_not_asked_for_again() {
    // Deleted once the game was built, it blocked the next update (R2-EXEC-03)
    let tmp = TempDir::new();
    let asked = |keeps: bool, built: bool| {
        let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({
            "prepare": { "program": [exe("setup")], "done": ["{install}/built.txt"], "keeps_copy": keeps },
            "inputs": [{ "id": "game", "label": "Dump" }, { "id": "keys", "label": "Keys", "role": "key" }],
        }));
        let _ = fs::remove_file(game.join("built.txt"));
        if built {
            fs::write(game.join("built.txt"), b"1").unwrap();
        }
        let inputs = scan_single_folder(&game).unwrap().prepare_inputs;
        inputs.into_iter().filter(|i| !i.optional).map(|i| i.id).collect::<Vec<_>>()
    };
    assert_eq!(asked(true, false), ["game", "keys"], "the first time");
    assert_eq!(asked(true, true), ["keys"]);
    assert_eq!(asked(false, true), ["game", "keys"]);
}

#[test]
fn manifest_conditions_are_not_probed_outside_allowed_folders() {
    // An `if` is tested on the disk at every scan: a UNC path there would make Windows sign in
    // to a server the manifest chose (DATA-B01). Here it names a file that does exist, under
    // %LOCALAPPDATA%\Temp, a folder shared with other programs: it must not count.
    let tmp = TempDir::new();
    let elsewhere = TempDir::new();
    let flag = elsewhere.0.join("flag.txt");
    fs::write(&flag, "x").unwrap();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "config": [{ "file": [
            { "path": "{install}/a.ini", "if": flag.to_string_lossy() },
            { "path": "{install}/b.ini" },
        ] }] }),
    );
    let entry = scan_single_folder(&game).expect("manifest game");
    assert!(entry.ini_path.as_deref().is_some_and(|p| p.ends_with("b.ini")), "{:?}", entry.ini_path);
}

#[test]
fn mods_stay_in_the_game_folder() {
    // Installing, disabling or deleting a mod moves whole folders (DATA-01)
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "evil/evil-recomp",
        serde_json::json!({ "folders": { "mods": ["{local}/evil-recomp/mods"] } }),
    );
    let entry = scan_single_folder(&game).expect("manifest game");
    assert_eq!(entry.mods_dir, None);

    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "folders": { "mods": ["{install}/mods"] } }),
    );
    let entry = scan_single_folder(&game).expect("manifest game");
    assert_eq!(entry.mods_dir, Some(game.join("mods").to_string_lossy().to_string()));
}

#[test]
fn a_game_whose_exe_goes_missing_keeps_its_play_time() {
    // An antivirus quarantine, a rebuild, a drive letter given to another disk (DATA-03)
    let tmp = TempDir::new();
    let games = tmp.0.join("Games");
    let game_dir = games.join("Donkey Kong Bananza");
    fs::create_dir_all(&game_dir).unwrap();
    fs::write(game_dir.join(exe("dkb")), PROGRAM).unwrap();
    let dirs = vec![games.to_string_lossy().to_string()];
    let mut lib = scan_and_merge(&dirs, &[]);
    assert_eq!(lib.len(), 1);
    lib[0].playtime_seconds = 324_000;

    // The exe goes missing while its folder stays: files missing, not a drive unplugged. Then
    // it comes back
    fs::remove_file(game_dir.join(exe("dkb"))).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, true));
    fs::write(game_dir.join(exe("dkb")), PROGRAM).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].playtime_seconds, lib[0].offline), (1, 324_000, false));
    assert!(!lib[0].missing_files);

    // The whole library folder goes missing (volume not mounted): its drive, as far as Mango
    // can tell
    fs::remove_dir_all(&games).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, false));

    // A game folder deleted on purpose is dropped
    fs::create_dir_all(&games).unwrap();
    assert!(scan_and_merge(&dirs, &lib).is_empty());
}

/// A library entry as the scan left it last time, playable, at `exe` in `install`.
fn entry_at(install: &Path, exe: &Path, manual: bool) -> GameEntry {
    let mut entry = GameEntry {
        id: stable_id(install),
        name: "Game".into(),
        platform: "Switch".into(),
        adapter: AdapterKind::Manual,
        install_dir: install.to_string_lossy().to_string(),
        data_dir: install.to_string_lossy().to_string(),
        exe_path: exe.to_string_lossy().to_string(),
        launch_args: Vec::new(),
        launch_env: HashMap::new(),
        repo: Some("someone/game-recomp".into()),
        installed_version: Some("v1".into()),
        installed_release_tag: None,
        installed_release_at: None,
        game_version: None,
        ini_path: None,
        saves_dir: None,
        extra_saves_paths: Vec::new(),
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: "#FF6B4A".into(),
        playtime_seconds: 3_600,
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
        manual,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
        emulator_overrides: None,
        former_ids: Vec::new(),
    };
    refresh_presence(&mut entry);
    entry
}

/// A drive letter no disk has on this PC, if there is one.
fn unused_drive() -> Option<String> {
    if cfg!(not(windows)) {
        return Some("/run/media/player/no such disk".into());
    }
    (b'D'..=b'Z')
        .rev()
        .map(|l| format!("{}:\\", l as char))
        .find(|root| !Path::new(root).exists())
}

#[test]
fn a_manifest_game_whose_program_is_gone_has_missing_files() {
    // Its manifest is still there, so the scan finds the folder, but Play would fail with
    // "executable not found": it used to look playable
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "prepare": { "program": [exe("setup")], "done": ["{install}/built.txt"] } }),
    );
    fs::write(game.join(exe("setup")), PROGRAM).unwrap();
    fs::write(game.join("built.txt"), "ok").unwrap();
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let lib = scan_and_merge(&dirs, &[]);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, false, false));

    fs::remove_file(game.join(exe("game"))).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, true));

    // Nothing left to start it, nor to prepare it: the scan no longer recognises the folder,
    // which is kept aside with its play time
    fs::remove_file(game.join(exe("setup"))).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, true));

    fs::write(game.join(exe("game")), PROGRAM).unwrap();
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, false, false));
}

#[test]
fn a_game_waiting_for_its_preparation_is_not_broken() {
    // Its program is built by the preparation: missing until then, and that is expected
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "prepare": { "program": [exe("setup")] } }),
    );
    fs::remove_file(game.join(exe("game"))).unwrap();
    fs::write(game.join(exe("setup")), PROGRAM).unwrap();
    let lib = scan_and_merge(&[tmp.0.to_string_lossy().to_string()], &[]);
    assert_eq!(lib.len(), 1);
    assert!(lib[0].needs_prepare);
    assert_eq!((lib[0].offline, lib[0].missing_files), (false, false));
}

#[test]
fn a_game_on_an_unplugged_drive_is_not_missing_files() {
    let Some(drive) = unused_drive() else {
        return;
    };
    let install = PathBuf::from(&drive).join("Games").join("Game");
    let mut entry = entry_at(&install, &install.join(exe("game")), false);
    entry.offline = false;
    let lib = scan_and_merge(&[], &[entry.clone()]);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, false));
    assert_eq!(lib[0].playtime_seconds, 3_600);
    assert!(!files_missing(&entry));

    // A game added by hand whose program sits on that drive
    let tmp = TempDir::new();
    let manual = entry_at(&tmp.0, &install.join(exe("game")), true);
    let lib = scan_and_merge(&[], &[manual]);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, false));
}

#[test]
fn a_game_added_by_hand_whose_program_is_deleted_has_missing_files() {
    let tmp = TempDir::new();
    let folder = tmp.0.join("Port");
    fs::create_dir_all(&folder).unwrap();
    let exe = folder.join(exe("port"));
    fs::write(&exe, PROGRAM).unwrap();
    let entry = entry_at(&folder, &exe, true);
    assert_eq!((entry.offline, entry.missing_files), (false, false));

    fs::remove_file(&exe).unwrap();
    let lib = scan_and_merge(&[], &[entry.clone()]);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, true));
    assert!(files_missing(&lib[0]));

    // Its whole folder deleted, the folder above it still there: still kept, files missing
    fs::remove_dir_all(&folder).unwrap();
    let lib = scan_and_merge(&[], &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, true));

    // The folder above it gone too: rather a volume that is not mounted
    fs::remove_dir_all(&tmp.0).unwrap();
    let lib = scan_and_merge(&[], &lib);
    assert_eq!((lib.len(), lib[0].offline, lib[0].missing_files), (1, true, false));
}

#[test]
fn a_new_release_has_to_be_prepared_again() {
    // NET-05: an update used to rerun the preparation blind, without the player's dump
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({
            "prepare": { "program": [exe("setup")], "done": ["{install}/built.txt"] },
            "inputs": [{ "id": "game", "formats": [{ "type": "file", "extensions": ["nup"] }] }],
        }),
    );
    fs::write(game.join(exe("setup")), PROGRAM).unwrap();
    fs::write(game.join("built.txt"), "ok").unwrap();
    fs::write(game.join("VERSION"), "v1").unwrap();

    // Prepared for v1, before prepared_version existed
    let v1 = scan_single_folder(&game).unwrap();
    assert!(!v1.needs_prepare);
    assert_eq!(v1.installed_version.as_deref(), Some("v1"));
    let merged = merge_one(scan_single_folder(&game).unwrap(), Some(v1));
    assert!(!merged.needs_prepare);
    assert_eq!(merged.prepared_version.as_deref(), Some("v1"));

    // v2 installed over it: the old build marker is still there, but v2 must be prepared
    fs::write(game.join("VERSION"), "v2").unwrap();
    let v2 = merge_one(scan_single_folder(&game).unwrap(), Some(merged));
    assert!(v2.needs_prepare);
    assert_eq!(v2.prepared_version.as_deref(), Some("v1"));
    // ...at every scan, until it is
    assert!(merge_one(scan_single_folder(&game).unwrap(), Some(v2)).needs_prepare);
}

#[test]
fn a_game_updated_outside_mango_goes_by_its_manifest() {
    // Updated and prepared by RecompLauncher, whose folder Mango scans too, or by the project's own
    // tool: it stayed "to prepare" here, and could not be started any more
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "prepare": { "program": [exe("setup")], "done": ["{install}/built.txt"] } }),
    );
    let put = |file: &str, text: &str| fs::write(game.join(file), text).unwrap();
    fs::write(game.join(exe("setup")), PROGRAM).unwrap();
    put("built.txt", "v1");
    put("VERSION", "v1");
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let state = |g: &GameEntry| (g.needs_prepare, g.prepared_version.clone().unwrap_or_default());
    let lib = scan_and_merge(&dirs, &scan_and_merge(&dirs, &[]));
    assert_eq!(state(&lib[0]), (false, "v1".into()));

    put("VERSION", "v2");
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!(state(&lib[0]), (false, "v2".into()));
    assert_eq!(state(&scan_and_merge(&dirs, &lib)[0]), (false, "v2".into()));

    // Updated there, not prepared
    put("VERSION", "v3");
    fs::remove_file(game.join("built.txt")).unwrap();
    assert_eq!(state(&scan_and_merge(&dirs, &lib)[0]), (true, "v2".into()));

    // A release Mango installed is prepared again, whatever the previous build left
    put("built.txt", "v2");
    let installed = merge_one(scan_single_folder(&game).unwrap(), Some(lib[0].clone()));
    assert_eq!(state(&installed), (true, "v2".into()));
    assert_eq!(state(&scan_and_merge(&dirs, &[installed])[0]), (true, "v2".into()));
}

/// P-3: the wizard offers to play a game as it is when its build is there, never one just installed, whose own program
/// comes with its release.
#[cfg(windows)]
#[test]
fn a_game_never_built_does_not_look_built() {
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/mkw-recomp", serde_json::json!({
        "prepare": { "program": ["game.exe"], "args": ["--setup", "{game}"] },
        "game": { "kind": "iso_or_folder", "label": "Your copy" },
    }));
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let new = scan_and_merge(&dirs, &[]);
    assert!(new[0].needs_prepare && !new[0].looks_built);
    // Built for the release before: to prepare again, and it may play as it is
    fs::write(game.join("mkwgame.dll"), b"built").unwrap();
    let before = GameEntry { installed_version: Some("2".into()), prepared_version: Some("1".into()), ..scan_single_folder(&game).unwrap() };
    let after = merge_one(GameEntry { installed_version: Some("2".into()), ..scan_single_folder(&game).unwrap() }, Some(before));
    assert!(after.needs_prepare && after.looks_built);
    // Its build gone since, it is not offered any more
    fs::remove_file(game.join("mkwgame.dll")).unwrap();
    assert!(!scan_and_merge(&dirs, &[after])[0].looks_built);
}

#[test]
fn a_game_its_builder_starts_is_built_once_what_it_plays_is_there() {
    // Hookshot starts as `HookshotBuilder --play {install}/Hookshot`, and its manifest names no file its
    // build leaves: its builder, there from the start, made it count as built, and it started on
    // nothing, ending at once without a word
    let tmp = TempDir::new();
    let game = tmp.manifest_game("Hookshot/Hookshot", serde_json::json!({
        "start": { "program": [exe("game")], "args": ["--play", "{install}/Hookshot", "--user", "{install}/user"] },
        "prepare": { "program": [exe("game")], "args": ["--prepare", "--game", "{game}", "--out", "{install}/Hookshot"] },
        "game": { "kind": "iso_or_folder", "label": "Your copy" },
    }));
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let new = completed(scan_single_folder(&game).unwrap());
    assert!(new.needs_prepare && !new.looks_built, "nor offered to play as it is: its builder alone is there");
    // Taken for built before, it is to build all the same
    let taken = GameEntry { needs_prepare: false, prepared_version: Some("2".into()), ..scan_single_folder(&game).unwrap() };
    let lib = scan_and_merge(&dirs, &[taken]);
    assert!(lib[0].needs_prepare);
    // Built, it plays: the folder its first start makes is not asked for
    fs::create_dir_all(game.join("Hookshot")).unwrap();
    assert!(!scan_and_merge(&dirs, &lib)[0].needs_prepare);
    let built = completed(scan_single_folder(&game).unwrap());
    assert!(!built.needs_prepare && built.looks_built);

    // Started by another program than its builder, a game is as it was: its program tells
    let tmp = TempDir::new();
    let other = tmp.manifest_game("someone/game-recomp", serde_json::json!({
        "start": { "program": [exe("game")], "args": ["--data", "{install}/later"] },
        "prepare": { "program": [exe("setup")], "args": ["--build"] },
    }));
    fs::write(other.join(exe("setup")), PROGRAM).unwrap();
    assert!(!completed(scan_single_folder(&other).unwrap()).needs_prepare);

    // What the builder plays of what its build makes, named alone or after an equals sign
    let dir = Path::new(if cfg!(windows) { r"C:\Games\Hookshot" } else { "/games/hookshot" });
    let program = dir.join(exe("HookshotBuilder"));
    let out = dir.join("Hookshot");
    let made = [format!("--out={}", out.display())];
    let plays = |arg: String| built::what_its_builder_plays(&program, Some(&program.to_string_lossy()), &[arg], &made, dir, dir);
    assert_eq!(plays(format!("--play={}", out.display())), [out.clone()]);
    let inside = out.join("bin").join(exe("hookshot"));
    assert_eq!(plays(inside.display().to_string()), [inside]);
    // Not of what it makes: the game's folder itself, another of its folders, or elsewhere
    assert!(plays(dir.display().to_string()).is_empty());
    assert!(plays(dir.join("user").display().to_string()).is_empty());
    assert!(plays("--fullscreen".into()).is_empty());
    assert!(plays(if cfg!(windows) { r"D:\Elsewhere".into() } else { "/elsewhere".into() }).is_empty());
    let alone = built::what_its_builder_plays(&program, None, &[out.display().to_string()], &made, dir, dir);
    assert!(alone.is_empty(), "no builder, nothing to look for");
}

#[test]
fn a_release_never_moves_a_catalog_project_to_another_repository() {
    // NET-09: the manifest of each new release decided where the next updates came from
    let tmp = TempDir::new();
    let game = tmp.manifest_game("Sacrappy/HeyListen", serde_json::json!({}));
    let installed = scan_single_folder(&game).unwrap();
    assert_eq!(installed.repo.as_deref(), Some("Sacrappy/HeyListen"));

    // The next release names another repository: the catalog's stays, at every scan
    tmp.manifest_game("someone-else/heylisten", serde_json::json!({}));
    let updated = merge_one(scan_single_folder(&game).unwrap(), Some(installed));
    assert_eq!(updated.repo.as_deref(), Some("Sacrappy/HeyListen"));
    let mut rescanned = merge_one(scan_single_folder(&game).unwrap(), Some(updated));
    assert_eq!(rescanned.repo.as_deref(), Some("Sacrappy/HeyListen"));
    // Kept in the library in another form: back to the catalog's
    rescanned.repo = Some("https://github.com/sacrappy/heylisten".into());
    let merged = merge_one(scan_single_folder(&game).unwrap(), Some(rescanned));
    assert_eq!(merged.repo.as_deref(), Some("Sacrappy/HeyListen"));

    // A project the catalog does not know follows its manifest, as before
    let other = TempDir::new();
    let own = other.manifest_game("someone/game-recomp", serde_json::json!({}));
    let first = scan_single_folder(&own).unwrap();
    other.manifest_game("someone/game-recomp-ng", serde_json::json!({}));
    let next = merge_one(scan_single_folder(&own).unwrap(), Some(first));
    assert_eq!(next.repo.as_deref(), Some("someone/game-recomp-ng"));
}

#[test]
fn a_game_whose_project_left_the_catalog_keeps_its_console() {
    // Installed from a list read since this build, or from a catalog the player took away: once its
    // project is out of it, nothing tells the console, and the game turned into a Switch 2 one
    let tmp = TempDir::new();
    let dir = tmp.manifest_game("someone/new", serde_json::json!({ "name": "A New Game" }));
    let mut installed = scan_single_folder(&dir).unwrap();
    installed.platform = "N64".into();
    installed.accent_color = "#123456".into();
    let scanned = merge_one(scan_single_folder(&dir).unwrap(), Some(installed.clone()));
    assert_eq!((&*scanned.platform, &*scanned.accent_color), ("N64", "#123456"));
    // Nor does the name of a series, most often on the Switch 2 (CAT-10)
    tmp.manifest_game("someone/new", serde_json::json!({ "name": "Kirby Air Ride" }));
    installed.platform = "GameCube".into();
    assert_eq!(merge_one(scan_single_folder(&dir).unwrap(), Some(installed.clone())).platform, "GameCube");
    assert_eq!(scan_single_folder(&dir).unwrap().platform, "Switch 2", "found for the first time");
    // Where something tells it, it is right and the library may be wrong
    tmp.manifest_game("someone/new", serde_json::json!({ "name": "Zelda64Recompiled" }));
    installed.platform = "Switch 2".into();
    let told = merge_one(scan_single_folder(&dir).unwrap(), Some(installed.clone()));
    assert_eq!(told.platform, "N64");
    // Typed again by the player (`upsert_manual_entry`): theirs
    let mut typed = scan_single_folder(&dir).unwrap();
    (typed.name, typed.platform, typed.manual) = ("A New Game".into(), "Switch".into(), true);
    assert_eq!(merge_one(typed, Some(installed)).platform, "Switch");
}

#[test]
fn a_project_outside_github_is_updated_from_its_own_host() {
    // Its manifest has no "forgejo:", and no update was ever found for it
    let tmp = TempDir::new();
    let found = |repo: &str| scan_single_folder(&tmp.manifest_game(repo, serde_json::json!({}))).unwrap().repo;
    let forge = "forgejo:git.rekarina.dev/rekarina/rekarina";
    assert_eq!(found("git.rekarina.dev/rekarina/rekarina").as_deref(), Some(forge));
    assert_eq!(found(forge).as_deref(), Some(forge));
    assert_eq!(found("someone/game-recomp").as_deref(), Some("someone/game-recomp"));
}

#[test]
fn a_folder_given_to_another_project_is_updated_from_that_one() {
    // HeyListen's folder emptied, another Ocarina of Time of the catalog put there: it was offered
    // HeyListen's releases, laid over it
    let tmp = TempDir::new();
    let dir = tmp.manifest_game("Sacrappy/HeyListen", serde_json::json!({}));
    let known = scan_single_folder(&dir).unwrap();
    tmp.manifest_game("git.rekarina.dev/rekarina/rekarina", serde_json::json!({}));
    let scan = || merge_one(scan_single_folder(&dir).unwrap(), Some(known.clone())).repo.unwrap();
    assert_eq!(scan(), "forgejo:git.rekarina.dev/rekarina/rekarina");
    // Installed there by Mango, it is still HeyListen: a fork may name the project it comes from
    fs::write(dir.join(crate::updater::INSTALL_MARKER), "Sacrappy/HeyListen").unwrap();
    assert_eq!(scan(), "Sacrappy/HeyListen");
}

#[test]
fn an_odd_launcher_name_does_not_crash_the_scan() {
    // "İ" lowercases to two characters: a byte offset found in the lowercase name used to
    // cut the original name mid-character, and a panic aborts Mango (DATA-02)
    for name in [exe("LongshotLauncher\u{130}-v\u{e9}"), exe("LongshotLauncher\u{130}\u{130}\u{130}-v2.1")] {
        let tmp = TempDir::new();
        let dir = tmp.0.join("Ocarina");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(&name), PROGRAM).unwrap();
        let entry = scan_single_folder(&dir).expect("Longshot folder");
        assert_eq!(entry.adapter, AdapterKind::Longshot, "{name}");
    }
}

#[test]
fn a_port_named_after_its_recompilation_goes_by_its_game_s_title() {
    let name = |raw: &str, repo: &str| clean_display_name(raw, "folder", Some(repo));
    assert_eq!(name("Turok: Recompiled", "n64hub/turok-recomp"), "Turok: Dinosaur Hunter");
    assert_eq!(name("Some Game: Recompiled", "someone/unknown"), "Some Game");
    assert_eq!(name("Some Game Recompiled", "someone/unknown"), "Some Game");
    assert_eq!(name("Some Game: The Sequel", "someone/unknown"), "Some Game: The Sequel");
}

#[test]
fn the_newest_longshot_of_a_folder_is_the_one_started() {
    // Each update leaves the program before it there, and "2.9" comes after "2.10" in the alphabet
    let tmp = TempDir::new();
    let dir = tmp.0.join("Longshot");
    fs::create_dir_all(&dir).unwrap();
    for version in ["2.9.0", "2.10.0", "2.2.0"] {
        fs::write(dir.join(exe(&format!("LongshotLauncher-v{version}-windows-x64"))), PROGRAM).unwrap();
    }
    let entry = scan_single_folder(&dir).unwrap();
    assert_eq!(entry.installed_version.as_deref(), Some("2.10.0"));
    assert!(entry.exe_path.ends_with(&exe("LongshotLauncher-v2.10.0-windows-x64")), "{}", entry.exe_path);
}

#[cfg(windows)]
#[test]
fn a_junction_in_the_game_folder_does_not_lead_elsewhere() {
    // The path is inside the game folder by its name only (EXEC-B01)
    let tmp = TempDir::new();
    let elsewhere = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "config": [{ "file": ["{install}/cfg/settings.ini"] }] }),
    );
    let linked = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(game.join("cfg"))
        .arg(&elsewhere.0)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{}", String::from_utf8_lossy(&linked.stderr));
    let entry = scan_single_folder(&game).expect("manifest game");
    assert_eq!(entry.ini_path, None);
}

#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
}

#[cfg(windows)]
#[test]
fn a_project_folder_is_not_another_name_of_someone_else_s() {
    // A project named "Application Data", the junction Windows leaves in %LOCALAPPDATA% that leads
    // back to it, or after a short name, could point at any program's folder there (R2-EXEC-01)
    let tmp = TempDir::new();
    let local = tmp.0.join("Local");
    let moved = tmp.0.join("Other disk").join("totk");
    for dir in [&local.join("Microsoft"), &local.join("heylisten"), &moved] {
        fs::create_dir_all(dir).unwrap();
    }
    junction(&local.join("Application Data"), &local);
    junction(&local.join("Other name"), &local.join("Microsoft"));
    junction(&local.join("totk-pc-recomp"), &moved);
    for (first, own) in [
        ("heylisten", true),
        ("not-there-yet", true),
        ("totk-pc-recomp", true), // moved to another disk by the player
        ("application data", false),
        ("other name", false),
    ] {
        assert_eq!(is_itself_on_disk(&local, first), own, "{first}");
    }
    // Short names are off on some drives: checked where this one has them
    if local.join("MICROS~1").is_dir() {
        assert!(!is_itself_on_disk(&local, "micros~1"));
    }
}

#[cfg(windows)]
#[test]
fn a_junction_loop_is_walked_once() {
    // Junctions to their own parent multiplied the walk, and each game below them came back
    // once per path (DATA-04). A game moved to another disk behind a junction is still found.
    let tmp = TempDir::new();
    let games = tmp.0.join("Games");
    let dkb = games.join("Donkey Kong Bananza");
    fs::create_dir_all(&dkb).unwrap();
    fs::write(dkb.join(exe("dkb")), PROGRAM).unwrap();
    for i in 0..3 {
        junction(&games.join(format!("loop{i}")), &games);
    }
    let moved = tmp.0.join("Other disk").join("Tears of the Kingdom");
    fs::create_dir_all(&moved).unwrap();
    fs::write(moved.join(exe("totk")), PROGRAM).unwrap();
    junction(&games.join("Tears of the Kingdom"), &moved);

    let lib = scan_and_merge(&[games.to_string_lossy().to_string()], &[]);
    let mut names: Vec<&str> = lib.iter().map(|g| g.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Donkey Kong Bananza", "The Legend of Zelda: Tears of the Kingdom"]);
}

#[test]
fn a_scan_folder_inside_another_is_walked_to_its_own_depth() {
    // The guard against junction loops must not skip a folder first reached near the depth
    // limit, here as a folder of the outer scan folder
    let tmp = TempDir::new();
    let outer = tmp.0.join("Games");
    let inner = outer.join("x").join("y").join("Recomps");
    let game = inner.join("Ports").join("Donkey Kong Bananza");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(exe("dkb")), PROGRAM).unwrap();
    let dirs = [outer, inner].map(|d| d.to_string_lossy().to_string());
    assert_eq!(scan_and_merge(&dirs, &[]).len(), 1);
}

#[test]
fn a_folder_found_under_a_new_id_keeps_its_entry() {
    // A catalog project installed without a manifest is `cat-…`: once a release brought one,
    // the scan found its folder as `game-…` and the game appeared twice
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let mut installed = entry_at(&game, &game.join(exe("game")), true);
    installed.id = "cat-game-recomp".into();
    installed.playtime_seconds = 7_200;
    let other = tmp.0.join("Other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join(exe("dkb")), PROGRAM).unwrap();

    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let lib = scan_and_merge(&dirs, &[installed]);
    assert_eq!(lib.len(), 2);
    let kept = lib.iter().find(|g| g.install_dir == game.to_string_lossy()).unwrap();
    assert_eq!(kept.id, "cat-game-recomp");
    assert_eq!(kept.playtime_seconds, 7_200);
    assert_eq!(kept.adapter, AdapterKind::RecompManifest);
    // And at every scan after
    let again = scan_and_merge(&dirs, &lib);
    assert_eq!(again.len(), 2);
    assert!(again.iter().any(|g| g.id == "cat-game-recomp"));
}

#[test]
fn a_game_whose_folder_moved_keeps_its_entry() {
    // Found under the id of its new folder, it started again from zero
    let tmp = TempDir::new();
    let first = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let disks = ["F", "C"].map(|d| tmp.0.join(d));
    disks.iter().for_each(|d| fs::create_dir_all(d).unwrap());
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let mut lib = scan_and_merge(&dirs, &[]);
    lib[0].playtime_seconds = 3_600;
    // Set by hand in its sheet
    fs::write(first.join(exe("other")), PROGRAM).unwrap();
    lib[0].manual = true;
    lib[0].name = "My title".into();
    lib[0].exe_path = first.join(exe("other")).to_string_lossy().to_string();
    lib[0].launch_args = vec![format!("--root={}", first.display())];

    // To another disk, then renamed there
    let (moved, renamed) = (disks[0].join("Game"), disks[0].join("My game"));
    for (from, to) in [(&first, &moved), (&moved, &renamed)] {
        fs::rename(from, to).unwrap();
        lib = scan_and_merge(&dirs, &lib);
        assert_eq!(lib.len(), 1);
        let g = &lib[0];
        assert_eq!((g.id.as_str(), g.playtime_seconds), (stable_id(to).as_str(), 3_600));
        assert_eq!((g.name.as_str(), g.offline), ("My title", false));
        assert_eq!(g.exe_path, to.join(exe("other")).to_string_lossy());
        assert_eq!(g.launch_args, [format!("--root={}", to.display())]);
    }
    // Its groups, its sessions and its shortcuts knew it by those (FIC-08)
    assert_eq!(lib[0].former_ids, [stable_id(&first), stable_id(&moved)]);

    // Another one put where it was is a game of its own
    tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let lib = scan_and_merge(&dirs, &lib);
    assert_eq!(lib.len(), 2);
    assert_ne!(lib[0].id, lib[1].id);
    assert_eq!(lib.iter().map(|g| g.playtime_seconds).sum::<u64>(), 3_600);

    // Two installs of one project gone, and neither name: whose play time it was is not guessed
    let gone = ["A", "B"].map(|d| {
        let dir = disks[1].join(d);
        entry_at(&dir, &dir.join(exe("game")), false)
    });
    let found = scan_single_folder(&first).unwrap();
    assert_eq!(moved_from(&found, gone.iter()), None);
    assert_eq!(moved_from(&found, gone[..1].iter()), Some(gone[0].id.clone()));
}

#[test]
fn two_entries_of_one_folder_become_one() {
    // Before scans matched folders, a `cat-…` install whose next release brought a manifest was
    // found again as `game-…`: both stayed, each with part of the play time
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let cover = tmp.0.join("cover.png");
    fs::write(&cover, b"png").unwrap();
    let mut installed = entry_at(&game, &game.join(exe("game")), true);
    installed.id = "cat-game-recomp".into();
    installed.name = "Game Recomp".into();
    installed.playtime_seconds = 7_200;
    installed.last_played = Some("2026-11-02T20:00:00+00:00".into());
    installed.hidden = true;
    let mut scanned = entry_at(&game, &game.join(exe("game")), false);
    scanned.playtime_seconds = 1_800;
    scanned.last_played = Some("2026-12-01T20:00:00+00:00".into());
    scanned.cover_path = Some(cover.to_string_lossy().to_string());
    assert_eq!(scanned.id, stable_id(&game));

    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    // Whatever their order in the library
    for library in [vec![scanned.clone(), installed.clone()], vec![installed.clone(), scanned.clone()]] {
        let lib = scan_and_merge(&dirs, &library);
        assert_eq!(lib.len(), 1);
        let g = &lib[0];
        assert_eq!(g.id, "cat-game-recomp", "the older id");
        assert_eq!(g.name, "Game Recomp");
        assert_eq!(g.playtime_seconds, 9_000);
        assert_eq!(g.last_played.as_deref(), Some("2026-12-01T20:00:00+00:00"));
        assert_eq!(g.cover_path.as_deref(), Some(cover.to_string_lossy().as_ref()));
        assert!(!g.hidden, "only one copy was hidden");
        assert_eq!(scan_and_merge(&dirs, &lib).len(), 1);
    }
    // Hidden on purpose
    scanned.hidden = true;
    assert!(scan_and_merge(&dirs, &[installed, scanned])[0].hidden);
}

#[test]
fn a_copy_started_during_the_scan_loses_no_play_time() {
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let mut installed = entry_at(&game, &game.join(exe("game")), true);
    installed.id = "cat-game-recomp".into();
    installed.playtime_seconds = 7_200;
    let mut live = vec![installed, entry_at(&game, &game.join(exe("game")), false)];

    let snapshot = before_scan(&mut live);
    let scanned = scan_and_merge(&[tmp.0.to_string_lossy().to_string()], &snapshot);
    live[0].last_played = Some("2026-12-11T20:00:00+00:00".into());
    let lib = reconcile_scan(scanned, &snapshot, &live);
    assert_eq!((lib.len(), lib[0].playtime_seconds), (1, 10_800));
}

#[test]
fn a_rom_kept_beside_a_recomp_is_another_game() {
    // FIC-01: at the next launch, the ROM took the play time, the star and the copies of saves of the recomp
    let tmp = TempDir::new();
    let folder = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let mut rom = entry_at(&folder, &folder.join(exe("gopher64")), false);
    (rom.id, rom.adapter, rom.playtime_seconds) = ("n64-ec7083b812345678".into(), AdapterKind::Emulated, 1_800);
    let mut recomp = entry_at(&folder, &folder.join(exe("game")), false);
    (recomp.playtime_seconds, recomp.favorite) = (7_200, true);
    for order in [[rom.clone(), recomp.clone()], [recomp.clone(), rom.clone()]] {
        let mut library = order.to_vec();
        let snapshot = before_scan(&mut library);
        let dirs = vec![tmp.0.to_string_lossy().to_string()];
        for games in [library, scan_and_merge(&dirs, &snapshot)] {
            assert_eq!(games.len(), 2);
            let of = |id: &str| games.iter().find(|g| g.id == id).map(|g| (g.playtime_seconds, g.favorite));
            assert_eq!(of(&rom.id), Some((1_800, false)));
            assert_eq!(of(&recomp.id), Some((7_200, true)));
        }
    }
}

#[test]
fn games_added_by_hand_from_one_folder_stay_apart() {
    // Two ports kept in one folder, two builds of one project: each has its own program. They
    // were taken for copies of one game, and the second one was lost at the next scan
    let tmp = TempDir::new();
    let by_hand = |folder: &Path, program: &str, playtime: u64| {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(program), PROGRAM).unwrap();
        let mut g = entry_at(folder, &folder.join(program), true);
        g.id = format!("manual-{program}");
        g.playtime_seconds = playtime;
        g
    };
    let ports = tmp.0.join("Ports");
    let library = [by_hand(&ports, &exe("pd"), 60), by_hand(&ports, &exe("pd.jpn"), 120)];
    let dirs = vec![tmp.0.to_string_lossy().to_string()];
    let mut lib = scan_and_merge(&dirs, &library);
    lib.sort_by_key(|g| g.playtime_seconds);
    let kept: Vec<(&str, u64)> = lib.iter().map(|g| (g.id.as_str(), g.playtime_seconds)).collect();
    assert_eq!(kept, [(exe("manual-pd").as_str(), 60), (exe("manual-pd.jpn").as_str(), 120)]);

    // A folder Mango now recognises: the entry that starts the same program is that game, whatever
    // its place in the library, and another program of the folder stays a game of its own
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let editor = by_hand(&game, &exe("editor"), 30);
    let same = by_hand(&game, &exe("game"), 7_200);
    let copy = entry_at(&game, &game.join(exe("game")), false);
    for library in [vec![editor.clone(), same.clone()], vec![editor, copy, same]] {
        let lib = scan_and_merge(&[game.to_string_lossy().to_string()], &library);
        let mut ids: Vec<&str> = lib.iter().map(|g| g.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, [exe("manual-editor"), exe("manual-game")]);
    }
}

#[test]
fn a_version_the_files_do_not_tell_is_kept_at_a_scan() {
    // Known from the release's tag alone, it was lost at the next launch: the update to the
    // version already there came back each time
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({}));
    let found = scan_single_folder(&game).unwrap();
    assert_eq!(found.installed_version, None);
    let installed = GameEntry { installed_version: Some("v2.0.10".into()), ..found };
    let dirs = vec![game.to_string_lossy().to_string()];
    let lib = scan_and_merge(&dirs, &[installed]);
    assert_eq!(lib[0].installed_version.as_deref(), Some("v2.0.10"));
    // What the files tell comes first
    fs::write(game.join("VERSION"), "v2.1").unwrap();
    assert_eq!(scan_and_merge(&dirs, &lib)[0].installed_version.as_deref(), Some("v2.1"));
}

#[test]
fn a_scan_keeps_what_changed_in_the_library_while_it_ran() {
    // The scan's result used to replace the library: a game installed meanwhile was lost, one
    // removed came back, a game hidden showed again (DATA-B02, UI-04)
    let game = |id: &str| {
        let mut g = entry_at(Path::new(r"C:\none"), Path::new(r"C:\none\game.exe"), false);
        g.id = id.into();
        g.name = id.into();
        g
    };
    let snapshot: Vec<GameEntry> =
        ["played", "hidden", "removed", "updated", "deleted"].map(game).to_vec();
    // The disk: "deleted" is gone, "updated" has a new version, "found" is new
    let mut scanned: Vec<GameEntry> =
        snapshot.iter().filter(|g| g.id != "deleted").cloned().collect();
    scanned[3].installed_version = Some("v2".into());
    scanned.push(game("found"));
    // Meanwhile, in the library: a game installed, one hidden, one played, one removed
    let mut live = snapshot.clone();
    live.retain(|g| g.id != "removed");
    live[1].hidden = true;
    live[0].playtime_seconds += 60;
    live[0].last_played = Some("2026-12-10T20:00:00+00:00".into());
    live.push(game("installed"));

    let lib = reconcile_scan(scanned, &snapshot, &live);
    let get = |id: &str| lib.iter().find(|g| g.id == id);
    let mut ids: Vec<&str> = lib.iter().map(|g| g.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["found", "hidden", "installed", "played", "updated"]);
    assert!(get("hidden").unwrap().hidden);
    assert_eq!(get("played").unwrap().playtime_seconds, 3_660);
    assert_eq!(get("updated").unwrap().installed_version.as_deref(), Some("v2"));
}

#[test]
fn files_a_scan_reads_are_never_read_whole() {
    // Read at every scan (DATA-B04): a file bigger than its kind ever is is left unread
    let tmp = TempDir::new();
    let version = tmp.0.join("VERSION");
    fs::write(&version, "v1.2\n").unwrap();
    assert_eq!(read_text_trimmed(&version).as_deref(), Some("v1.2"));
    fs::write(&version, vec![b'1'; MAX_SMALL_TEXT_BYTES as usize + 1]).unwrap();
    assert_eq!(read_text_trimmed(&version), None);

    // A log: its first lines only, however long it grew
    let log = tmp.0.join("totk.log");
    let mut text = b"[info] version: 1.4.3\n".to_vec();
    text.resize(4 * 1024 * 1024, b'x');
    fs::write(&log, &text).unwrap();
    assert_eq!(read_version_from_log(&log).as_deref(), Some("1.4.3"));
    let mut late = vec![b'x'; 2 * MAX_SMALL_TEXT_BYTES as usize];
    late.extend(b"\nversion: 9\n");
    fs::write(&log, &late).unwrap();
    assert_eq!(read_version_from_log(&log), None);

    // A manifest bigger than any real one: not a game
    let filler = "x".repeat(MAX_MANIFEST_BYTES as usize);
    let game = tmp.manifest_game("someone/game-recomp", serde_json::json!({ "notes": filler }));
    assert!(scan_single_folder(&game).is_none());
}

#[test]
fn the_prepare_program_gets_the_manifest_s_environment() {
    // Wondershot's builder keeps its tools and caches where `prepare.env` says
    let tmp = TempDir::new();
    let game = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({ "prepare": {
            "program": [exe("game")],
            "args": ["--prepare"],
            "env": { "BUILDER_HOME": "{data}/cache/tools", "NOT_TEXT": 3 },
        } }),
    );
    let entry = scan_single_folder(&game).expect("manifest game");
    let home = entry.prepare_env.get("BUILDER_HOME").expect("prepare.env is read");
    assert_eq!(PathBuf::from(home), Path::new(&entry.data_dir).join("cache").join("tools"));
    assert!(!entry.prepare_env.contains_key("NOT_TEXT"));
}

#[test]
fn played_games_are_never_buried_under_the_rom_collection() {
    let base = |name: &str, adapter: AdapterKind, played: Option<&str>| {
        let mut g = entry_at(Path::new(r"C:\none"), Path::new(r"C:\none\game.exe"), false);
        g.id = name.into();
        g.name = name.into();
        g.adapter = adapter;
        g.offline = false;
        g.last_played = played.map(String::from);
        g
    };
    let mut lib = vec![
        base("Zelda ROM", AdapterKind::Emulated, None),
        base("Old recomp", AdapterKind::RecompManifest, Some("2026-12-01T10:00:00Z")),
        base("Aero ROM", AdapterKind::Emulated, None),
        base("Played ROM", AdapterKind::Emulated, Some("2026-12-09T10:00:00Z")),
        base("New recomp", AdapterKind::RecompManifest, None),
    ];
    lib[0].offline = false;
    sort_library(&mut lib);
    let order: Vec<&str> = lib.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(
        order,
        ["New recomp", "Played ROM", "Old recomp", "Aero ROM", "Zelda ROM"]
    );
}

#[test]
fn games_of_one_name_keep_their_places_whatever_found_them() {
    // Two Ocarina of Time: the scan found Longshot by its launcher and kept Ship of Harkinian as the
    // library had it, after it; the first scan had found both, in the other order
    let oot = |folder: &str| {
        let dir = Path::new(&native(r"I:\Emulation")).join(folder);
        GameEntry { name: "The Legend of Zelda: Ocarina of Time".into(), ..entry_at(&dir, &dir.join(exe("game")), false) }
    };
    let first = vec![oot("Ship of Harkinian"), oot("Longshot")];
    let mut sorted = first.clone();
    sort_library(&mut sorted);
    let mut next = vec![first[1].clone(), first[0].clone()];
    sort_library(&mut next);
    let folders = |lib: &[GameEntry]| lib.iter().map(|g| g.install_dir.clone()).collect::<Vec<_>>();
    assert_eq!(folders(&sorted), folders(&next));
    assert!(sorted[0].install_dir.ends_with("Longshot"));
}

#[test]
fn a_release_is_only_laid_over_a_folder_of_the_game_s_own() {
    // A program added from Downloads: its update was laid over the player's own files there
    let shared = [dirs::home_dir(), dirs::desktop_dir(), dirs::download_dir(), dirs::document_dir()];
    for dir in shared.into_iter().flatten() {
        assert!(!is_own_folder(&dir), "{}", dir.display());
        let typed = format!("{}{}", dir.to_string_lossy(), std::path::MAIN_SEPARATOR);
        let typed = if cfg!(windows) { typed.to_uppercase() } else { typed };
        assert!(!is_own_folder(Path::new(&typed)), "{typed}");
        assert!(is_own_folder(&dir.join("Game")));
    }
    for drive_or_nowhere in ["D:\\", "D:", "Game", "", "/"] {
        assert!(!is_own_folder(Path::new(drive_or_nowhere)), "{drive_or_nowhere:?}");
    }
    // Added by its program alone: its updates went to the folder Mango was started from
    let folder = native(r"D:\Games\Port");
    let bin = Path::new(&folder).join("bin");
    let program = bin.join(exe("port")).to_string_lossy().into_owned();
    assert_eq!(game_folder(" ", &program), bin);
    assert_eq!(game_folder(&format!("{folder} "), &program), Path::new(&folder));
}

#[test]
fn a_folder_found_inside_another_joins_it() {
    // Offered apart, the inner one would be scanned even once turned down: its outer one holds it
    let groups = BTreeMap::from([
        (PathBuf::from(native(r"F:\Emulation\Switch")), vec!["b"]),
        (PathBuf::from(native(r"F:\Emulation")), vec!["a"]),
        (PathBuf::from(native(r"F:\Emulation\Switch\Ports")), vec!["c"]),
        (PathBuf::from(native(r"F:\Emulation 2")), vec!["d"]),
        (PathBuf::from(native(r"I:\Emulation")), vec!["e"]),
    ]);
    let folded: Vec<(String, Vec<&str>)> = fold_nested(groups, |all, more| all.extend(more))
        .into_iter()
        .map(|(path, names)| (path.to_string_lossy().to_string(), names))
        .collect();
    assert_eq!(
        folded,
        [
            (native(r"F:\Emulation"), vec!["a", "b", "c"]),
            (native(r"F:\Emulation 2"), vec!["d"]),
            (native(r"I:\Emulation"), vec!["e"]),
        ]
    );
}

#[test]
fn a_folder_picked_by_hand_says_which_recomps_it_holds() {
    let tmp = TempDir::new();
    for (folder, exe) in [("Donkey Kong Bananza", exe("dkb")), ("Ports/Tears of the Kingdom", exe("totk"))] {
        let game = tmp.0.join(folder);
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(exe), PROGRAM).unwrap();
    }
    let found = recomps_in(&tmp.0);
    assert_eq!(found.path, tmp.0.to_string_lossy());
    assert_eq!(found.game_count, 2);
    assert_eq!(
        found.sample_games,
        ["Donkey Kong Bananza", "The Legend of Zelda: Tears of the Kingdom"]
    );
    // The folder of a game itself, and a folder without any
    assert_eq!(recomps_in(&tmp.0.join("Donkey Kong Bananza")).game_count, 1);
    let empty = tmp.0.join("Empty");
    fs::create_dir_all(&empty).unwrap();
    assert_eq!(recomps_in(&empty).game_count, 0);
}

#[test]
fn a_project_that_gives_its_own_name_shows_its_game() {
    // Savage Wind's manifest names the project: the library showed "Savage Wind", with the
    // project's icon for a box
    let tmp = TempDir::new();
    let game = tmp.manifest_game("Revivedx/SavageWindRecomp", serde_json::json!({ "name": "Savage Wind" }));
    fs::write(game.join("icon.png"), PICTURE).unwrap();
    let found = merge_one(scan_single_folder(&game).unwrap(), None);
    assert_eq!(found.name, "The Legend of Zelda: Breath of the Wild");
    assert_eq!(found.cover_path, None, "the catalog's box is searched instead");

    // Named after its game, it keeps its own name
    let tmp = TempDir::new();
    let game = tmp.manifest_game("Revivedx/SavageWindRecomp", serde_json::json!({ "name": "Breath of the Wild PC" }));
    assert_eq!(scan_single_folder(&game).unwrap().name, "Breath of the Wild PC");
}

#[test]
fn a_project_s_icon_is_the_box_of_a_game_the_catalog_does_not_know() {
    let tmp = TempDir::new();
    let game = tmp.manifest_game("someone/homebrew-port", serde_json::json!({ "name": "Homebrew Port" }));
    fs::write(game.join("icon.png"), PICTURE).unwrap();
    let found = merge_one(scan_single_folder(&game).unwrap(), None);
    assert_eq!(found.cover_path.as_deref(), Some(game.join("icon.png").to_string_lossy().as_ref()));
    // Empty, or cut short, it shows nothing and is none (JAQ-10)
    for cut in [0, 60] {
        fs::write(game.join("icon.png"), &PICTURE[..cut]).unwrap();
        assert_eq!(merge_one(scan_single_folder(&game).unwrap(), None).cover_path, None);
    }
    // A box put there by its maker stays the box
    let tmp = TempDir::new();
    let game = tmp.manifest_game("Revivedx/SavageWindRecomp", serde_json::json!({}));
    fs::write(game.join("cover.png"), PICTURE).unwrap();
    assert!(merge_one(scan_single_folder(&game).unwrap(), None).cover_path.is_some());
}

#[test]
fn a_folder_without_repository_gets_its_game_s_box_too() {
    // LASRecomp's folder tells no repository: its icon showed as Link's Awakening's box
    let tmp = TempDir::new();
    let game = tmp.0.join("The Legend of Zelda Links Awakening");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(exe("lasrecomp")), PROGRAM).unwrap();
    fs::write(game.join("icon.png"), PICTURE).unwrap();
    let scanned = scan_single_folder(&game).unwrap();
    assert_eq!(scanned.name, "The Legend of Zelda: Link's Awakening");
    assert!(scanned.cover_path.is_some());
    let mut kept = merge_one(scanned.clone(), None);
    assert_eq!(kept.cover_path, None);
    assert!(crate::artwork::catalog_cover(&kept).is_some(), "the catalog has its box");

    // A library from before: the icon it kept goes, a box chosen in Mango stays
    let mut before = scanned.clone();
    before.playtime_seconds = 600;
    kept = merge_one(scanned.clone(), Some(before.clone()));
    assert_eq!((kept.cover_path.clone(), kept.playtime_seconds), (None, 600));
    let chosen = tmp.0.join("artwork").join("game-1.png");
    fs::create_dir_all(chosen.parent().unwrap()).unwrap();
    fs::write(&chosen, b"png").unwrap();
    before.cover_path = Some(chosen.to_string_lossy().to_string());
    kept = merge_one(scanned, Some(before));
    assert_eq!(kept.cover_path.as_deref(), Some(chosen.to_string_lossy().as_ref()));
}

#[test]
fn a_project_mango_installed_is_found_again_by_its_marker() {
    // Without a manifest, Banjo-Tooie Recompiled and others were only in the library that installed
    // them: a first launch found them no more, though they were on the disk
    let tmp = TempDir::new();
    let game = tmp.0.join("Banjo-Tooie - Banjo-Tooie Recompiled");
    fs::create_dir_all(&game).unwrap();
    for exe in [exe("BanjoTooieRecompiled"), exe("unins000")] {
        fs::write(game.join(exe), PROGRAM).unwrap();
    }
    fs::write(game.join(crate::updater::INSTALL_MARKER), "Vidanox/BanjoTooieRecompiled").unwrap();
    let found = scan_single_folder(&game).expect("found by its marker");
    assert_eq!((found.name.as_str(), found.platform.as_str()), ("Banjo-Tooie", "N64"));
    assert_eq!(found.repo.as_deref(), Some("Vidanox/BanjoTooieRecompiled"));
    assert!(found.exe_path.ends_with(&exe("BanjoTooieRecompiled")), "{}", found.exe_path);

    // Known under the id its install gave it: one entry, which keeps it
    let mut installed = found.clone();
    installed.id = "cat-banjotooierecompiled".into();
    installed.manual = true;
    installed.playtime_seconds = 900;
    let lib = scan_and_merge(&[tmp.0.to_string_lossy().to_string()], &[installed]);
    assert_eq!(lib.len(), 1);
    assert_eq!((lib[0].id.as_str(), lib[0].playtime_seconds), ("cat-banjotooierecompiled", 900));

    // A marker naming no project of the catalog is not enough
    fs::write(game.join(crate::updater::INSTALL_MARKER), "someone/unknown-port").unwrap();
    assert!(scan_single_folder(&game).is_none());
}

#[test]
fn a_game_the_library_holds_keeps_its_program() {
    // Mango's marker brings back a game the library lost. For one it has, it picked again, among
    // the files of the folder, a program which may be the previous release's
    let tmp = TempDir::new();
    let game = tmp.0.join("Banjo-Tooie");
    fs::create_dir_all(&game).unwrap();
    for exe in [exe("BanjoTooieRecompiled"), exe("BanjoTooieRecompiled-Next")] {
        fs::write(game.join(exe), PROGRAM).unwrap();
    }
    fs::write(game.join(crate::updater::INSTALL_MARKER), "Vidanox/BanjoTooieRecompiled").unwrap();
    let mut installed = scan_single_folder(&game).unwrap();
    installed.id = "cat-banjotooierecompiled".into();
    // The program its last release brought, as the update recorded it
    installed.exe_path = game.join(exe("BanjoTooieRecompiled-Next")).to_string_lossy().into();
    let lib = scan_and_merge(&[tmp.0.to_string_lossy().to_string()], &[installed]);
    assert_eq!(lib.len(), 1);
    assert!(lib[0].exe_path.ends_with(&exe("BanjoTooieRecompiled-Next")), "{}", lib[0].exe_path);
}

#[test]
fn an_argument_that_names_no_folder_is_left_as_its_author_wrote_it() {
    let (install, data) = (Path::new("games"), Path::new("data"));
    for kept in ["/S", "--from=https://example.org/a/b", r"a\b/c", "--fullscreen"] {
        assert_eq!(expand_argument(kept, install, data), kept);
    }
    let separator = std::path::MAIN_SEPARATOR_STR;
    assert_eq!(expand_argument("{install}/saves/x", install, data), ["games", "saves", "x"].join(separator));
    assert_eq!(expand_argument("{input:game}/exefs", install, data), ["{input:game}", "exefs"].join(separator));
}

#[test]
fn a_manifest_s_settings_go_to_the_file_they_name() {
    // REC-11: all of them to the first file it lists
    let tmp = TempDir::new();
    let dir = tmp.manifest_game(
        "someone/game-recomp",
        serde_json::json!({
            "config": [
                { "id": "general", "file": ["{install}/general.ini"] },
                { "id": "graphics", "file": ["{install}/graphics.ini"] },
                { "id": "sound", "file": ["{install}/sound.json"] }
            ],
            "settings": [
                { "id": "lang", "choices": [{ "label": "English", "set": { "lang": "en" } }] },
                { "id": "vsync", "in": "graphics", "choices": [
                    { "label": "Off", "set": { "vsync": 0 } }, { "label": "On", "set": { "vsync": true, "mode": null } },
                    { "label": "Default", "set": {} }, { "label": "Odd", "set": { "vsync": [1, 2] } }
                ] },
                { "id": "volume", "in": "sound", "choices": [{ "label": "Off", "set": { "volume": "0" } }] },
                { "id": "lost", "in": "nowhere", "choices": [{ "label": "Off", "set": { "lost": "0" } }] }
            ],
            "prepare": { "program": ["setup.exe"], "args": ["--go"], "options": [{ "id": "quiet", "args": ["/S", "{install}/out"] }] }
        }),
    );
    let game = scan_single_folder(&dir).unwrap();
    assert_eq!(game.ini_path.as_deref(), Some(dir.join("general.ini").to_string_lossy().as_ref()));
    let ids: Vec<&str> = game.settings_schema.iter().map(|def| def.id.as_str()).collect();
    assert_eq!(ids, ["lang", "vsync"], "nothing is written in a JSON, nor in a file nobody knows");
    assert_eq!(game.settings_schema[0].file, None);
    let vsync = &game.settings_schema[1];
    assert_eq!(vsync.file.as_deref(), Some(dir.join("graphics.ini").to_string_lossy().as_ref()));
    // What is no value, and a choice without any, is left out
    let set: Vec<_> = vsync.choices.iter().map(|choice| (choice.label.as_str(), choice.set.clone())).collect();
    let one = |value: &str| HashMap::from([("vsync".to_string(), value.to_string())]);
    assert_eq!(set, [("Off", one("0")), ("On", one("true"))]);
    assert_eq!(game.prepare_options[0].args, ["/S".to_string(), dir.join("out").to_string_lossy().into_owned()]);
}
