use super::prepare::is_needed;
use super::*;
use crate::models::PrepareInputSpec;
use crate::scanner::scan_single_folder;
use crate::system::test_kit::{exe, PROGRAM};
use crate::system::Os;
use serde_json::json;

/// Release assets as GitHub lists them: `(file name, size in MB)`.
fn assets(list: &[(&str, u64)]) -> Vec<Value> {
    list.iter()
        .map(|(name, mb)| {
            json!({
                "name": name,
                "size": mb * 1_048_576,
                "browser_download_url": format!("https://example.com/{}", name),
            })
        })
        .collect()
}

fn pick(list: &[(&str, u64)], avx2: bool) -> Option<String> {
    pick_asset_for(Os::Windows, &assets(list), avx2, false).map(|a| a.name)
}

fn pick_linux(list: &[(&str, u64)], avx2: bool, steam_os: bool) -> Option<String> {
    pick_asset_for(Os::Linux, &assets(list), avx2, steam_os).map(|a| a.name)
}

// The cases below are real releases of catalog projects (December 2026).

#[test]
fn the_linux_build_is_told_from_all_the_others() {
    let cases: [(&[(&str, u64)], &str); 8] = [
        // An AppImage brings its libraries: before the archives, and never the one for another processor
        (
            &[
                ("RecompModTool-linux-x64-v1.0.3.tar.xz", 0),
                ("RogueSquadron64Recomp-linux-x64-v1.0.3.tar.xz", 8),
                ("RogueSquadron64Recomp-v1.0.3-aarch64.AppImage", 11),
                ("RogueSquadron64Recomp-v1.0.3-armhf.AppImage", 11),
                ("RogueSquadron64Recomp-v1.0.3-i686.AppImage", 12),
                ("RogueSquadron64Recomp-v1.0.3-x86_64.AppImage", 11),
                ("RogueSquadron64Recomp-v1.0.3-x86_64.flatpak", 7),
                ("RogueSquadron64Recomp-windows-x64-v1.0.3.zip", 24),
            ],
            "RogueSquadron64Recomp-v1.0.3-x86_64.AppImage",
        ),
        // The plainest name is the default one, not the biggest file
        (
            &[("BattleShip-JP-x86_64.AppImage", 16), ("BattleShip-x86_64.AppImage", 14), ("BattleShip-windows.zip", 8)],
            "BattleShip-x86_64.AppImage",
        ),
        (
            &[
                ("BM64Recompiled-AppImage-ARM64-Release.zip", 41),
                ("BM64Recompiled-AppImage-X64-Release.zip", 42),
                ("BM64Recompiled-Flatpak-X64-Release.zip", 10),
                ("BM64Recompiled-Linux-X64-Release.zip", 15),
                ("BM64Recompiled-Windows-RelWithDebInfo.zip", 24),
            ],
            "BM64Recompiled-AppImage-X64-Release.zip",
        ),
        (
            &[
                ("Zelda64Recompiled-v1.2.2-Linux-ARM64.zip", 18),
                ("Zelda64Recompiled-v1.2.2-Linux-Flatpak-X64.zip", 12),
                ("Zelda64Recompiled-v1.2.2-Linux-X64.zip", 18),
                ("Zelda64Recompiled-v1.2.2-Windows.zip", 28),
            ],
            "Zelda64Recompiled-v1.2.2-Linux-X64.zip",
        ),
        (
            &[
                ("pd-i686-linux.tar.gz", 20),
                ("pd-x86_64-linux.tar.gz", 21),
                ("pd-x86_64-osx.tar.xz", 2),
                ("pd-x86_64-windows.zip", 24),
            ],
            "pd-x86_64-linux.tar.gz",
        ),
        (
            &[
                ("Pilotwings64Recomp-0.1.1-linux-x86_64-debug-symbols.tar.gz", 28),
                ("Pilotwings64Recomp-0.1.1-linux-x86_64.tar.gz", 6),
            ],
            "Pilotwings64Recomp-0.1.1-linux-x86_64.tar.gz",
        ),
        (
            &[
                ("EmblemWeave-v0.1.46-linux-x64-launcher.tar.gz", 58),
                ("EmblemWeave-v0.1.46-shader-translator-linux-x64.tar.gz", 33),
            ],
            "EmblemWeave-v0.1.46-linux-x64-launcher.tar.gz",
        ),
        (&[("SoH-Dewey-Charlie.appimage", 27), ("SoH-Dewey-Charlie-Win64.zip", 40)], "SoH-Dewey-Charlie.appimage"),
    ];
    for (release, expected) in cases {
        assert_eq!(pick_linux(release, true, false).as_deref(), Some(expected));
    }
    // A Flatpak, a package of one distribution or nothing at all: no build Mango can keep
    for release in [
        &[("BlastCorpsRecompiled-1.1.1-Flatpak-X64-Release.zip", 13), ("BlastCorpsRecompiled-1.1.1-macOS-Release.zip", 24)][..],
        &[("OpenCatbox-amd64.deb", 18), ("OpenCatbox-x86_64.rpm", 18), ("power-dozer-v0.85-linux-x86_64.run", 20)],
        &[("SHA256SUMS-linux.txt", 0), ("Game-linux-x64.tar.gz.sha256", 0), ("XC2-package-dist-0.3.6.zip", 233)],
    ] {
        assert_eq!(pick_linux(release, true, false), None, "{release:?}");
    }
}

#[test]
fn a_steam_deck_gets_the_build_made_for_it() {
    let release = [("TroubleMakers-SteamDeck-x86_64.AppImage", 9), ("TroubleMakers-x86_64.AppImage", 9)];
    assert_eq!(pick_linux(&release, true, false).as_deref(), Some("TroubleMakers-x86_64.AppImage"));
    assert_eq!(pick_linux(&release, true, true).as_deref(), Some("TroubleMakers-SteamDeck-x86_64.AppImage"));
    // The only Linux one: it plays on the others too
    let release = [("GoldenEye64Recomp-v1.6.0-Linux-x86_64-SteamDeck.tar.gz", 13)];
    assert!(pick_linux(&release, true, false).is_some());
    // For a processor without AVX2
    let release = [("mkw-recomp-0.1.25-x86_64-noavx2.AppImage", 232), ("mkw-recomp-0.1.25-x86_64.AppImage", 232)];
    assert_eq!(pick_linux(&release, true, false).as_deref(), Some("mkw-recomp-0.1.25-x86_64.AppImage"));
    assert_eq!(pick_linux(&release, false, false).as_deref(), Some("mkw-recomp-0.1.25-x86_64-noavx2.AppImage"));
}

#[test]
fn source_archive_is_never_installed() {
    // xc2-ns2-recomp v0.3.6: the launcher sources used to be installed instead of the game.
    let release = [
        ("SHA256SUMS.txt", 0),
        ("xc2-launcher-0.3.6-src.zip", 1),
        ("XC2-package-dist-0.3.6.zip", 233),
    ];
    assert_eq!(pick(&release, true).as_deref(), Some("XC2-package-dist-0.3.6.zip"));
}

#[test]
fn debug_symbols_and_deck_plugin_are_skipped() {
    // fefw-recomp v0.6.1
    let release = [
        ("fefw-recomp-0.6.1-decky.zip", 0),
        ("fefw-recomp-0.6.1-linux-x64.tar.gz", 286),
        ("fefw-recomp-0.6.1-win64-symbols.zip", 23),
        ("fefw-recomp-0.6.1-win64.zip", 159),
        ("fefw-recomp-install.py", 0),
    ];
    assert_eq!(pick(&release, true).as_deref(), Some("fefw-recomp-0.6.1-win64.zip"));
}

#[test]
fn partial_update_packages_lose_to_the_full_build() {
    // mtf-recompiled v1.0.2
    let mtf = [
        ("internal-updater-v1.0.2-win64.zip", 12),
        ("mtf-recomp-1.0.2-src.zip", 4),
        ("MTF-Recomp-v1.0.2-Linux-x64-Experimental.tar.gz", 192),
        ("MTF-Recomp-v1.0.2-Windows-x64.zip", 199),
    ];
    assert_eq!(pick(&mtf, true).as_deref(), Some("MTF-Recomp-v1.0.2-Windows-x64.zip"));
    // SpaceAnimalsRecomp 1.2.0
    let star_fox = [
        ("SpaceAnimalsRecomp-1.2.0-update.zip", 59),
        ("SpaceAnimalsRecomp-1.2.0-windows.zip", 275),
        ("spaceanimalsrecomp_1.2.0_amd64.deb", 115),
    ];
    assert_eq!(pick(&star_fox, true).as_deref(), Some("SpaceAnimalsRecomp-1.2.0-windows.zip"));
    // LZA-Recomp v1.3.1
    let lza = [
        ("LZA-Recomp-ZA-hotfix-v1.3.1.zip", 4),
        ("LZA-Recomp-ZA-windows-x64-v1.3.1.zip", 99),
    ];
    assert_eq!(pick(&lza, true).as_deref(), Some("LZA-Recomp-ZA-windows-x64-v1.3.1.zip"));
}

#[test]
fn no_avx2_build_only_on_cpus_without_avx2() {
    // mkw-recomp v0.1.24
    let release = [
        ("mkw-recomp-0.1.24-windows-x64-noavx2.zip", 218),
        ("mkw-recomp-0.1.24-windows-x64.zip", 219),
        ("mkw-recomp-0.1.24-x86_64.AppImage", 232),
    ];
    assert_eq!(pick(&release, true).as_deref(), Some("mkw-recomp-0.1.24-windows-x64.zip"));
    assert_eq!(
        pick(&release, false).as_deref(),
        Some("mkw-recomp-0.1.24-windows-x64-noavx2.zip")
    );
    // Red Two v1.5.4: called otherwise, and a little bigger
    let release = [("RedTwo-v1.5.4-windows-x64.zip", 102), ("RedTwo-v1.5.4-windows-x64-compat.zip", 103)];
    assert_eq!(pick(&release, true).as_deref(), Some("RedTwo-v1.5.4-windows-x64.zip"));
    assert_eq!(pick(&release, false).as_deref(), Some("RedTwo-v1.5.4-windows-x64-compat.zip"));
}

#[test]
fn existing_good_choices_are_kept() {
    let cases: [(&[(&str, u64)], &str); 5] = [
        (
            &[
                ("DKB-Launcher.exe", 0),
                ("DKB-Setup-0.6.0+3dacca73-macos-arm64.zip", 5),
                ("DKB-Setup-0.6.0+3dacca73-windows.zip", 126),
            ],
            "DKB-Setup-0.6.0+3dacca73-windows.zip",
        ),
        (
            &[
                ("LongshotLauncher-v2.1.0-windows-x64-setup.exe", 58),
                ("LongshotLauncher-v2.1.0-windows-x64.exe", 58),
                ("LongshotLauncher-v2.1.0-windows-x64.zip", 22),
            ],
            "LongshotLauncher-v2.1.0-windows-x64.zip",
        ),
        (
            &[
                ("HeyListen-v0.4.4-Windows-x64.zip", 466),
                ("HeyListenBuilder.exe", 0),
            ],
            "HeyListen-v0.4.4-Windows-x64.zip",
        ),
        (
            &[
                ("Recompia-0.24.1-android-arm64.apk", 71),
                ("Recompia-0.24.1-macos-aarch64.zip", 68),
                ("Recompia-0.24.1-windows-x64.zip", 191),
            ],
            "Recompia-0.24.1-windows-x64.zip",
        ),
        (
            &[
                ("HWAoI-Compiler-Windows-x64.zip", 201),
                ("HWAoI-Compiler-Windows-x64.zip.sha256", 0),
            ],
            "HWAoI-Compiler-Windows-x64.zip",
        ),
    ];
    for (release, expected) in cases {
        assert_eq!(pick(release, true).as_deref(), Some(expected));
    }
}

#[test]
fn release_without_windows_build_gives_nothing() {
    let release = [
        ("Game-1.0-linux-x86_64.AppImage", 100),
        ("Game-1.0-macOS.dmg", 90),
        ("Game-1.0-mac-x64.zip", 90),
        ("Game-1.0-osx.zip", 90),
        ("Game-1.0-src.zip", 3),
    ];
    assert_eq!(pick(&release, true), None);
    // A zip is preferred to a program alone, but not the Mac's
    let program = [("Game-1.0-mac-x64.zip", 90), ("Game-1.0-win64.exe", 80)];
    assert_eq!(pick(&program, true).as_deref(), Some("Game-1.0-win64.exe"));
}

/// Creates `files` in a fresh temp folder and returns the program Mango would start. The programs
/// (`.exe`) go by their name on this system.
fn fallback_in(files: &[&str], hints: &[&str]) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("mango-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    for name in files {
        match name.strip_suffix(".exe") {
            Some(program) => fs::write(dir.join(exe(program)), PROGRAM).unwrap(),
            None => fs::write(dir.join(name), b"").unwrap(),
        }
    }
    let picked = find_fallback_exe(&dir, hints).map(|p| p.file_name().unwrap().to_string_lossy().to_string());
    let _ = fs::remove_dir_all(&dir);
    picked.map(|name| if name.ends_with(".exe") { name } else { format!("{name}.exe") })
}

#[test]
fn fallback_exe_prefers_the_launcher_and_skips_helpers() {
    assert_eq!(fallback_in(&[], &[]), None);
    assert_eq!(fallback_in(&["createdump.exe", "unins000.exe", "README.txt"], &[]), None);
    // xc2-ns2-recomp package
    assert_eq!(
        fallback_in(
            &["createdump.exe", "unins000.exe", "README.txt", "aaa-tool.exe", "xc2-launcher.exe"],
            &["xc2-ns2-recomp", "Xenoblade Chronicles 2 (Switch 2 Edition)"],
        )
        .as_deref(),
        Some("xc2-launcher.exe")
    );
}

#[test]
fn fallback_exe_prefers_the_project_name_over_updaters_and_helpers() {
    // MHGU Recomp: the updater comes first alphabetically
    assert_eq!(
        fallback_in(&["mhgurecomp-updater.exe", "mhgurecomp.exe"], &["MHGU Recomp", "Monster Hunter Generations Ultimate"]).as_deref(),
        Some("mhgurecomp.exe")
    );
    // Strikers Recomp
    assert_eq!(
        fallback_in(&["StrikersRecomp.exe", "StrikersSetup.exe", "strikers_native.exe"], &["Strikers Recomp", "Mario Strikers: Battle League"]).as_deref(),
        Some("StrikersRecomp.exe")
    );
    // uDPRE (Unity build)
    assert_eq!(
        fallback_in(&["Dpr.exe", "UnityCrashHandler64.exe", "uDPRE World Host.exe", "uDPRE.exe"], &["uDPRE", "Pokémon Brilliant Diamond"]).as_deref(),
        Some("uDPRE.exe")
    );
    // Zelda: Inside The Dream ships ffmpeg next to the game
    assert_eq!(
        fallback_in(&["ffmpeg.exe", "lasrecomp.exe"], &["Zelda: Inside The Dream", "The Legend of Zelda: Link's Awakening"]).as_deref(),
        Some("lasrecomp.exe")
    );
}

#[test]
fn fallback_exe_prefers_the_default_region_build() {
    // Perfect Dark and GoldenEye PC ports ship one executable per region
    assert_eq!(
        fallback_in(&["pd.jpn.x86_64.exe", "pd.pal.x86_64.exe", "pd.x86_64.exe"], &["Perfect Dark Port", "Perfect Dark"]).as_deref(),
        Some("pd.x86_64.exe")
    );
    assert_eq!(
        fallback_in(&["ge007.jpn.x86_64.exe", "ge007.pal.x86_64.exe", "ge007.x86_64.exe"], &["GoldenEye 007 PC Port", "GoldenEye 007"]).as_deref(),
        Some("ge007.x86_64.exe")
    );
}

#[test]
fn catalog_installs_never_go_over_another_program() {
    // NET-01: a folder of the same name may hold an emulator, another port or a dump
    let root = std::env::temp_dir().join(format!("mango-install-{}", uuid::Uuid::new_v4()));
    let dir = root.join("Ryujinx");
    assert!(may_install_into(&dir, "someone/proj", &[]), "missing folder");
    fs::create_dir_all(&dir).unwrap();
    assert!(may_install_into(&dir, "someone/proj", &[]), "empty folder");
    fs::write(dir.join("Ryujinx.exe"), b"MZ").unwrap();
    assert!(!may_install_into(&dir, "someone/proj", &[]), "another program");
    fs::write(dir.join(INSTALL_MARKER), "Someone/Proj").unwrap();
    assert!(may_install_into(&dir, "someone/proj", &[]), "this project, put there by Mango");
    assert!(!may_install_into(&dir, "other/proj", &[]), "another project put there by Mango");

    // Known to the library under the same repo: a reinstall
    let game = root.join("Game");
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join(exe("game")), PROGRAM).unwrap();
    let manifest = json!({ "name": "Game", "repo": "someone/proj", "start": { "program": [exe("game")] } });
    fs::write(game.join("recomplauncher.json"), manifest.to_string()).unwrap();
    let entry = scan_single_folder(&game).unwrap();
    assert!(may_install_into(&game, "Someone/Proj", std::slice::from_ref(&entry)));
    assert!(!may_install_into(&game, "other/proj", std::slice::from_ref(&entry)));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_catalog_install_updates_the_entry_already_in_its_folder() {
    // A folder a scan had found (`game-…`), installed again from the catalog with a release
    // without a manifest (`cat-…`): the game used to show twice
    let root = std::env::temp_dir().join(format!("mango-upsert-{}", uuid::Uuid::new_v4()));
    let dir = root.join("Game");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(exe("game")), PROGRAM).unwrap();
    let manifest = json!({ "name": "Game", "repo": "someone/proj", "start": { "program": [exe("game")] } });
    fs::write(dir.join("recomplauncher.json"), manifest.to_string()).unwrap();
    let mut found = scan_single_folder(&dir).unwrap();
    found.playtime_seconds = 5_400;
    found.hidden = true;
    let mut elsewhere = found.clone();
    elsewhere.id = "game-elsewhere".into();
    elsewhere.install_dir = root.join("Other").to_string_lossy().to_string();
    let mut library = vec![elsewhere.clone(), found.clone()];

    let mut installed = found.clone();
    installed.id = "cat-proj".into();
    installed.install_dir.push(std::path::MAIN_SEPARATOR);
    installed.playtime_seconds = 0;
    installed.installed_version = Some("v2".into());
    let kept = upsert_installed(&mut library, installed.clone());
    assert_eq!(library.len(), 2);
    assert_eq!((kept.id.as_str(), kept.playtime_seconds), (found.id.as_str(), 5_400));
    assert_eq!(kept.installed_version.as_deref(), Some("v2"));
    assert!(!kept.hidden, "installed again: shown");
    assert_eq!(library[1], kept);
    assert_eq!(library[0], elsewhere);

    // A folder no entry lives in: a new entry
    installed.install_dir = root.join("New").to_string_lossy().to_string();
    let added = upsert_installed(&mut library, installed);
    assert_eq!((library.len(), added.id.as_str()), (3, "cat-proj"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_reinstall_goes_over_the_game_not_inside_it() {
    let root = std::env::temp_dir().join(format!("mango-target-{}", uuid::Uuid::new_v4()));
    let (games, game, marked) = (root.join("Games"), root.join("Games/Port"), root.join("Games/Old"));
    let library = vec![bare_entry(&game, "port.exe", "v1")];
    fs::create_dir_all(&marked).unwrap();
    fs::write(marked.join(INSTALL_MARKER), "someone/port").unwrap();
    let target = |parent: &Path, repo: &str| install_target(parent, "Port", repo, &library);
    assert_eq!(target(&games, "someone/port"), game, "the folder the games are in");
    assert_eq!(target(&game, "Someone/Port"), game, "the game's own folder");
    assert_eq!(target(&marked, "someone/port"), marked, "where Mango installed it once");
    assert_eq!(target(&game, "someone/else"), game.join("Port"), "another project's folder");
    // Added from Downloads: never laid over the player's files there
    let shared = dirs::download_dir().unwrap_or_else(|| PathBuf::from("D:\\"));
    let mut lib = library.clone();
    lib[0].install_dir = shared.to_string_lossy().into();
    assert_eq!(install_target(&shared, "Port", "someone/port", &lib), shared.join("Port"));
    let _ = fs::remove_dir_all(&root);
}

/// An entry as a catalog install writes it for a release without a manifest.
fn bare_entry(dir: &Path, program: &str, version: &str) -> GameEntry {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(program), version).unwrap();
    serde_json::from_value(json!({
        "id": "cat-port", "name": "Port", "platform": "Switch", "adapter": "recomp_manifest",
        "install_dir": dir, "data_dir": dir, "exe_path": dir.join(program), "launch_args": [],
        "launch_env": {}, "repo": "someone/port", "installed_version": version,
        "accent_color": "#123456", "playtime_seconds": 60, "settings_schema": [],
        "prepare_args": [], "manual": true, "hidden": false
    }))
    .unwrap()
}

#[test]
fn a_game_starts_the_release_just_installed_or_updated() {
    let root = std::env::temp_dir().join(format!("mango-program-{}", uuid::Uuid::new_v4()));
    let started = |game: &GameEntry| fs::read_to_string(&game.exe_path).unwrap();

    // Installed again in another folder, the first copy still there: the entry took the new folder
    // and version, and kept starting the old program
    let mut library = vec![bare_entry(&root.join("C"), "port.exe", "v1")];
    let moved = upsert_installed(&mut library, bare_entry(&root.join("D"), "port.exe", "v2"));
    assert_eq!((library.len(), moved.playtime_seconds, &*started(&moved)), (1, 60, "v2"));

    // Kalamar_0.4.0_x64-setup.exe, then Kalamar_0.5.0_x64-setup.exe next to it
    let dir = root.join("Kalamar");
    let old = bare_entry(&dir, "Kalamar_0.4.0_x64-setup.exe", "v0.4.0");
    let new = bare_entry(&dir, "Kalamar_0.5.0_x64-setup.exe", "v0.5.0");
    let unversioned = root.join("v1.2").join("sm64.exe");
    assert!(named_after_version(&old.exe_path) && !named_after_version(&unversioned.to_string_lossy()));
    let fresh = entry_after_update(&old, None, "v0.5.0", Some(PathBuf::from(&new.exe_path)));
    assert_eq!(started(&merge_release(fresh, old.clone(), true)), "v0.5.0", "updated");
    let mut library = vec![old.clone()];
    assert_eq!(started(&upsert_installed(&mut library, new.clone())), "v0.5.0", "installed over it");

    // A program of the player's own, which no release brings, stays
    fs::write(dir.join("modded.exe"), "mine").unwrap();
    let picked = GameEntry { exe_path: dir.join("modded.exe").to_string_lossy().into(), ..old };
    let mut library = vec![picked.clone()];
    assert_eq!(started(&upsert_installed(&mut library, new.clone())), "mine");
    assert_eq!(started(&merge_release(new, picked, false)), "mine");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_update_of_a_release_mango_installed_starts_its_new_program() {
    // Found by Mango's marker, a release without a manifest passed for one that tells its program:
    // the update recorded the new version and went on starting the old program, picked among the
    // files of both releases
    let root = std::env::temp_dir().join(format!("mango-marked-{}", uuid::Uuid::new_v4()));
    let dir = root.join("Splatoon 3");
    let old = GameEntry { manual: false, ..bare_entry(&dir, "Kalamar_0.4.0_x64-setup.exe", "v0.4.0") };
    let new = bare_entry(&dir, "Kalamar_0.5.0_x64-setup.exe", "v0.5.0");
    fs::write(dir.join(INSTALL_MARKER), "CyriacFR/Kalamar").unwrap();
    let fresh = entry_after_update(&old, release_scan(&dir), "v0.5.0", Some(PathBuf::from(&new.exe_path)));
    let updated = merge_release(fresh, old.clone(), named_after_version(&old.exe_path));
    assert_eq!(fs::read_to_string(&updated.exe_path).unwrap(), "v0.5.0");
    assert_eq!(updated.installed_version.as_deref(), Some("v0.5.0"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn of_programs_named_after_their_version_the_newest_starts() {
    // Each update leaves its program beside the previous one's: the shortest name, then the first
    // in alphabetical order, was an old one, and 0.10 comes after 0.9
    let root = std::env::temp_dir().join(format!("mango-versions-{}", uuid::Uuid::new_v4()));
    for (case, names, newest) in [
        ("a", &["Kalamar_0.4.0_x64-setup.exe", "Kalamar_0.5.0_x64-setup.exe"][..], "Kalamar_0.5.0_x64-setup.exe"),
        (
            "b",
            &["Kalamar_0.9.0_x64-setup.exe", "Kalamar_0.10.0_x64-setup.exe", "Kalamar_0.10.1_x64-setup.exe"][..],
            "Kalamar_0.10.1_x64-setup.exe",
        ),
        // Another program keeps its rank: only the same name with another version counts
        ("c", &["Kalamar.exe", "Kalamar_0.5.0_x64-setup.exe"][..], "Kalamar.exe"),
    ] {
        let dir = root.join(case);
        fs::create_dir_all(&dir).unwrap();
        for name in names {
            fs::write(dir.join(name), PROGRAM).unwrap();
        }
        let picked = find_fallback_exe(&dir, &["Kalamar", "Splatoon 3"]).unwrap();
        assert_eq!(picked.file_name().unwrap().to_string_lossy(), newest, "{case}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_installed_latest_release_needs_no_api_request() {
    // NET-B02: installed versions as this PC's library has them, against release page tags
    assert!(!is_newer(Some("0.1.23"), "v0.1.23"));
    assert!(!is_newer(Some("0.5.2+a08476d1"), "v0.5.2"));
    assert!(!is_newer(Some("v1.2.0"), "v1.2.0"));
    assert!(is_newer(Some("v1.2.0"), "v1.3.0"));
    assert!(is_newer(Some("0.8.0"), "v0.9.0"));
    let info = up_to_date_info("Sacrappy/HeyListen", "v0.4.4", "v0.4.4", None);
    assert!(!info.has_update && info.download_url.is_none());
    assert_eq!(info.release_url, "https://github.com/Sacrappy/HeyListen/releases/tag/v0.4.4");
}

#[test]
fn the_tenth_beta_comes_after_the_ninth() {
    // NET-B01: "build10" was sorted before "build9", and the update never offered
    for (cur, next) in [
        ("v1.0.0-beta9", "v1.0.0-beta10"),             // YokaiWatch1Recomp: v1.0.0-beta5
        ("v2026.11.26-build9.2", "v2026.11.26-build10"), // SSSV port: v2026.11.26-build7.2
        ("0.2.9e", "0.2.10a"),                         // MKW THWOMP: 0.2.3e
        ("v0.1.1-alpha.69", "v0.1.1-alpha.70"),
        ("v1.0-rc1", "v1.0"),
        ("v1.0-beta", "v1.0-beta2"),
        ("v0.2.5", "v0.2.5b"),                         // Racing 8 DX: hotfix letter
        ("1.0.2", "1.0.2b"),                           // Project Midas: hotfix letter
        ("v0.2.5a", "v0.2.5b"),
        ("v0.2.5b", "v0.2.6"),
    ] {
        assert!(is_newer(Some(cur), next), "{cur} -> {next}");
        assert!(!is_newer(Some(next), cur), "{next} -> {cur}");
        assert!(!is_newer(Some(next), next), "{next}");
    }
    // Once v0.2.5b is installed, a VERSION file that left out the letter is not offered again
    let installed_hotfix = InstalledRelease {
        version: Some("0.2.5"),
        tag: Some("v0.2.5b"),
        released_at: None,
    };
    assert!(!is_newer_release(&installed_hotfix, "v0.2.5b", None));
    assert!(is_newer_release(&installed_hotfix, "v0.2.5c", None));
    assert!(is_newer_release(&installed_hotfix, "v0.2.6", None));
    // External update to 0.2.6 supersedes an older recorded tag
    let external = InstalledRelease {
        version: Some("0.2.6"),
        tag: Some("v0.2.5b"),
        released_at: None,
    };
    assert!(!is_newer_release(&external, "v0.2.6", None));
    assert!(is_newer_release(&external, "v0.2.6b", None));
}

#[test]
fn commit_hash_and_rolling_tags_detect_updates() {
    // R2-NET-07: SSBU Recomp commit-hash tags must never compare hex substrings as decimal numbers
    let ssbu = [
        "350fcf9", "400f369", "532188d", "571986c", "753633f", "b6f59c8", "b473552", "cd4a024",
        "d3aa4c9", "daa0938", "1234567",
    ]
    .map(|h| format!("runtime-{h}"));
    for (i, cur) in ssbu.iter().enumerate() {
        assert!(!has_version_number(cur), "{cur} is a commit hash, not a version");
        assert!(!is_newer(Some(cur), cur), "{cur} == {cur}");
        for next in &ssbu[i + 1..] {
            assert!(is_newer(Some(cur), next), "{cur} -> {next}");
        }
    }

    // Fixed rolling tags (`rolling`, `ci-dev-build`): detected by release / asset timestamp
    for tag in ["rolling", "ci-dev-build"] {
        assert!(!has_version_number(tag), "{tag}");
        let installed = InstalledRelease {
            version: Some(tag),
            tag: Some(tag),
            released_at: Some("2026-12-01T10:00:00Z"),
        };
        assert!(!is_newer_release(&installed, tag, Some("2026-12-01T10:00:00Z")));
        assert!(!is_newer_release(&installed, tag, Some("2026-11-30T23:59:59Z")));
        assert!(is_newer_release(&installed, tag, Some("2026-12-02T00:00:00Z")));
    }
}

#[test]
fn a_broken_game_is_reinstalled_only_into_a_folder_still_its_own() {
    assert_eq!(repo_key("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher"), "magicbeandev/longshotlauncher");
    assert_eq!(repo_key("https://github.com/Sacrappy/HeyListen.git"), "sacrappy/heylisten");
    assert_eq!(repo_key(" Sacrappy/HeyListen/ "), "sacrappy/heylisten");

    let root = std::env::temp_dir().join(format!("mango-reinstall-{}", uuid::Uuid::new_v4()));
    let dir = root.join("Game");
    // Gone, or emptied: put back
    assert!(may_reinstall_into(&dir, "someone/proj"));
    fs::create_dir_all(&dir).unwrap();
    assert!(may_reinstall_into(&dir, "someone/proj"));
    // What is left of the game, with neither marker nor manifest: the library's word stands
    fs::write(dir.join("readme.txt"), "x").unwrap();
    assert!(may_reinstall_into(&dir, "someone/proj"));
    // Mango's marker and the manifest must name the same project
    fs::write(dir.join(INSTALL_MARKER), "Someone/Proj").unwrap();
    assert!(may_reinstall_into(&dir, "someone/proj"));
    assert!(!may_reinstall_into(&dir, "other/proj"));
    fs::remove_file(dir.join(INSTALL_MARKER)).unwrap();
    fs::write(dir.join("recomplauncher.json"), "\u{feff}{\"repo\":\"other/proj\"}").unwrap();
    assert!(!may_reinstall_into(&dir, "someone/proj"), "another project lives there now");
    fs::write(dir.join("recomplauncher.json"), r#"{"repo":"someone/proj"}"#).unwrap();
    assert!(may_reinstall_into(&dir, "SOMEONE/proj"));
    let _ = fs::remove_dir_all(&root);
}

/// One file row of an `expanded_assets` page, as github.com serves it (December 2026).
fn asset_row(href: &str, size: &str) -> String {
    format!(
        r#"<li data-view-component="true" class="Box-row d-flex flex-column flex-md-row">      <div data-view-component="true" class="d-flex flex-justify-start flex-items-center col-12 col-md-6">
        <span class="d-flex flex-items-start">
          <svg aria-hidden="true" height="16" viewBox="0 0 16 16" version="1.1" width="16" class="octicon octicon-package color-fg-muted mr-2 flex-shrink-0"><path d="m8.878.392 5.25 3.045Z"></path></svg>
          <a href="{href}" rel="nofollow" data-turbo="false" class="wb-break-all">
            <span class="text-bold">{name}</span>
          </a>
        </span>
</div>      <div data-view-component="true" class="d-flex flex-auto flex-wrap flex-justify-end flex-items-center col-md-6">
          <span class="Truncate text-mono text-small color-fg-muted"><span class="Truncate-text">sha256:997e2b5e5ff4988e30e0d3294c0e68a45dfea791ef58c129b783eb45bd200291</span></span>
          <span style="white-space: nowrap;" class="color-fg-muted text-right flex-shrink-0">{size}</span>
          <span style="white-space: nowrap;" class="color-fg-muted text-right flex-shrink-0"><relative-time datetime="2026-11-29T20:23:17Z" class="no-wrap" prefix="">2026-11-29T20:23:17Z</relative-time></span>
</div></li>
"#,
        href = href,
        name = href.rsplit('/').next().unwrap_or(""),
        size = size,
    )
}

#[test]
fn the_files_of_a_release_are_read_on_its_public_page() {
    // HeyListen v0.4.4, as github.com/Sacrappy/HeyListen/releases/expanded_assets/v0.4.4 lists it
    let dir = "/Sacrappy/HeyListen/releases/download/v0.4.4";
    let mut html = String::from(r#"<div class="Box Box--condensed mt-3"><ul data-view-component="true">"#);
    for (file, size) in [
        ("heylisten-linux.txt", "1.36 KB"),
        ("HeyListen-v0.4.4-Linux-x64.AppImage", "228 MB"),
        ("HeyListen-v0.4.4-Windows-x64.zip", "466 MB"),
        ("HeyListenBuilder.exe", "160 KB"),
        ("SHA256SUMS.txt", "1.64 KB"),
    ] {
        html.push_str(&asset_row(&format!("{}/{}", dir, file), size));
    }
    // The source code GitHub adds, and links that are not files of the release on github.com
    html.push_str(&asset_row("/Sacrappy/HeyListen/archive/refs/tags/v0.4.4.zip", ""));
    html.push_str(&asset_row("https://evil.example/o/r/releases/download/v1/Game-Windows-x64.zip", "999 MB"));
    html.push_str(&asset_row("//evil.example/o/r/releases/download/v1/Game-Windows-x64.zip", "999 MB"));
    html.push_str("</ul></div>");

    let assets = parse_expanded_assets(&html);
    assert_eq!(assets.len(), 5);
    assert_eq!(assets[2]["name"], "HeyListen-v0.4.4-Windows-x64.zip");
    assert_eq!(assets[2]["size"], 466 * 1_048_576);
    assert_eq!(assets[2]["updated_at"], "2026-11-29T20:23:17Z");
    assert_eq!(assets[3]["size"], 160 * 1024);
    let picked = pick_asset_for(Os::Windows, &assets, true, false).expect("the Windows build");
    assert_eq!(picked.name, "HeyListen-v0.4.4-Windows-x64.zip");
    assert_eq!(picked.updated_at.as_deref(), Some("2026-11-29T20:23:17Z"));
    assert_eq!(
        picked.url,
        "https://github.com/Sacrappy/HeyListen/releases/download/v0.4.4/HeyListen-v0.4.4-Windows-x64.zip"
    );

    // Encoded names and escaped addresses
    let odd = parse_expanded_assets(&format!(
        "{}{}",
        asset_row("/o/r/releases/download/v1.0%2Bb7/Game%2BDLC-win64.zip", "1 GB"),
        asset_row("/o/r/releases/download/v1/Tom&amp;Jerry-win64.zip", "12.5 MB"),
    ));
    assert_eq!(odd[0]["name"], "Game+DLC-win64.zip");
    assert_eq!(odd[0]["browser_download_url"], "https://github.com/o/r/releases/download/v1.0%2Bb7/Game%2BDLC-win64.zip");
    assert_eq!(odd[0]["size"], 1_073_741_824);
    assert_eq!(odd[1]["name"], "Tom&Jerry-win64.zip");
    assert_eq!(odd[1]["browser_download_url"], "https://github.com/o/r/releases/download/v1/Tom&Jerry-win64.zip");

    // A page GitHub changed or cut short gives nothing to install: the API decides then
    assert!(parse_expanded_assets("<html><body>Not Found</body></html>").is_empty());
    assert!(pick_asset_for(Os::Windows, &parse_expanded_assets(&html[..200]), true, false).is_none());
}

/// The end record of a zip that declares `entries` entries, its directory at `directory`.
fn zip_end(entries: u16, directory: u32, comment: &[u8]) -> Vec<u8> {
    let mut end = b"PK\x05\x06\0\0\0\0".to_vec();
    end.extend_from_slice(&entries.to_le_bytes()); // on this disk
    end.extend_from_slice(&entries.to_le_bytes()); // in total
    end.extend_from_slice(&0u32.to_le_bytes()); // directory size
    end.extend_from_slice(&directory.to_le_bytes());
    end.extend_from_slice(&(comment.len() as u16).to_le_bytes());
    end.extend_from_slice(comment);
    end
}

/// A ZIP64 end record declaring `entries`, then its locator (`record_at`: the record's offset).
fn zip64_end(entries: u64, record_at: u64) -> Vec<u8> {
    let mut record = b"PK\x06\x06".to_vec();
    record.extend_from_slice(&44u64.to_le_bytes());
    record.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // versions, disks
    record.extend_from_slice(&entries.to_le_bytes()); // on this disk
    record.extend_from_slice(&entries.to_le_bytes()); // in total
    record.extend_from_slice(&[0; 16]); // directory size and offset
    record.extend_from_slice(b"PK\x06\x07\0\0\0\0");
    record.extend_from_slice(&record_at.to_le_bytes());
    record.extend_from_slice(&1u32.to_le_bytes());
    record
}

#[test]
fn a_zip_s_entry_count_is_read_before_its_directory() {
    // NET-11: ZipArchive::new built about 300 bytes per declared entry, for millions of them,
    // before the 40,000-entry limit was checked
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("mango-zip-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, parts: &[&[u8]]| {
        let path = dir.join(name);
        fs::write(&path, parts.concat()).unwrap();
        path
    };
    let declared = |path: &Path| declared_zip_entries(&mut fs::File::open(path).unwrap());

    // A real archive, still unpacked
    let real = dir.join("real.zip");
    let mut writer = zip::ZipWriter::new(fs::File::create(&real).unwrap());
    for name in ["game.exe", "data/a.pak", "data/b.pak"] {
        writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"x").unwrap();
    }
    writer.finish().unwrap();
    assert_eq!(declared(&real), Ok(3));
    let root = extract_zip_clean(&real, &dir.join("unpacked")).unwrap();
    assert!(root.join("data").join("b.pak").is_file());

    // Counts read from the end alone: there is no directory behind them. One that could be opened is
    // tried as the zip crate would (NET-04): it cannot
    let junk = [7u8; 100];
    let at_limit = file("limit.zip", &[&junk, &zip_end(40_000, 0, b"")]);
    assert!(declared(&at_limit).is_err_and(|e| e.starts_with("ZIP_UNREADABLE|")));
    let over = file("over.zip", &[&junk, &zip_end(40_001, 0, b"")]);
    let refused = extract_zip_clean(&over, &dir.join("over")).unwrap_err();
    assert_eq!(refused, "ZIP_TOO_MANY_FILES|40000");
    // ZIP64: the count of its own record, whatever the 16-bit fields say
    let big64 = file("big64.zip", &[&junk, &zip64_end(5_000_000, 100), &zip_end(0xFFFF, u32::MAX, b"")]);
    assert_eq!(declared(&big64), Ok(5_000_000));
    let small64 = file("small64.zip", &[&junk, &zip64_end(12, 100), &zip_end(12, u32::MAX, b"")]);
    assert!(declared(&small64).is_err_and(|e| e.starts_with("ZIP_UNREADABLE|")));
    // A ZIP64 locator without its record, an end record hidden in a comment, no end at all
    let lost = file("lost64.zip", &[&junk, &zip64_end(3, 100)[56..], &zip_end(0xFFFF, u32::MAX, b"")]);
    assert!(declared(&lost).is_err());
    let hidden = file("hidden.zip", &[&junk, &zip_end(3, 0, &zip_end(60_000, 0, b""))]);
    assert_eq!(declared(&hidden), Ok(60_000));
    assert!(declared(&file("not.zip", &[b"MZ, not an archive"])).is_err());

    // BLUE-BE-06 (1): A real Stored PNG containing an embedded `PK\x05\x06\xFF\xFF` sequence
    // near the end of the archive must NOT fool declared_zip_entries.
    let stored_eocd = dir.join("stored-png-eocd.zip");
    {
        let mut w = zip::ZipWriter::new(fs::File::create(&stored_eocd).unwrap());
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file("art/cover.png", opts).unwrap();
        let mut png_payload = b"\x89PNG\r\n\x1a\nfake-image-body".to_vec();
        png_payload.extend_from_slice(b"PK\x05\x06\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        w.write_all(&png_payload).unwrap();
        w.finish().unwrap();
    }
    assert_eq!(declared(&stored_eocd), Ok(1));

    // BLUE-BE-06 (2): Spoofed ZIP64 where 32-bit EOCD claims total=1 (< 0xFFFF) while ZIP64_END
    // declares 50,000 entries must be caught before ZipArchive::new.
    let spoofed64 = file(
        "spoofed64.zip",
        &[&junk, &zip64_end(50_000, 100), &zip_end(1, 0, b"")],
    );
    assert_eq!(declared(&spoofed64), Ok(50_000));
    assert_eq!(
        extract_zip_clean(&spoofed64, &dir.join("spoofed64")).unwrap_err(),
        "ZIP_TOO_MANY_FILES|40000"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_end_record_put_after_the_last_one_hides_no_entry() {
    // NET-04: 22 bytes after a zip of 50,001 entries made it say 1; the zip crate, which goes back to an
    // earlier record when the last one cannot be used, then read the 50,001 before any limit was checked
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("mango-zip-end-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let zipped = |name: &str, entries: u32, after: &[&[u8]]| {
        let path = dir.join(name);
        let mut w = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for i in 0..entries {
            w.start_file(format!("{i:05}"), stored).unwrap();
        }
        w.set_comment("made by an archiver");
        let mut file = w.finish().unwrap();
        after.iter().for_each(|part| file.write_all(part).unwrap());
        path
    };
    let declared = |path: &Path| declared_zip_entries(&mut fs::File::open(path).unwrap());
    let big = zipped("big.zip", 50_001, &[&zip_end(1, 0xFFFF_FFF0, b"")]);
    assert!(zip::ZipArchive::new(fs::File::open(&big).unwrap()).is_ok_and(|zip| zip.len() == 50_001));
    assert!(declared(&big).is_err_and(|e| e.starts_with("ZIP_UNREADABLE|")), "{:?}", declared(&big));
    assert!(extract_zip_clean(&big, &dir.join("big")).is_err());
    // Farther than the end that is read, or saying its directory is anywhere before
    let far = zipped("far.zip", 3, &[&[0u8; 70_000], &zip_end(1, 0xFFFF_FFF0, b"")]);
    assert!(declared(&far).is_err_and(|e| e.starts_with("ZIP_UNREADABLE|")), "{:?}", declared(&far));
    let low = zipped("low.zip", 3, &[&zip_end(1, 0, b"")]);
    assert_eq!(declared(&low), Err("ZIP_INVALID".into()));
    // A zip as made, its comment included, opens as before
    let made = zipped("made.zip", 3, &[]);
    assert_eq!(declared(&made), Ok(3));
    assert!(extract_zip_clean(&made, &dir.join("made")).unwrap().join("00002").is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tags_are_encoded_like_github_addresses() {
    assert_eq!(encode_tag("v0.4.4"), "v0.4.4");
    assert_eq!(encode_tag("v1.0+build7"), "v1.0%2Bbuild7");
    assert_eq!(encode_tag("release/2.0 beta"), "release/2.0%20beta");
    assert_eq!(encode_tag("v1#2?x"), "v1%232%3Fx");
}

#[test]
fn a_prepare_program_s_machine_lines_are_read_not_shown() {
    assert_eq!(
        parse_prepare_line("progress 0.2500 Reading your game's files"),
        PrepareLine::Progress(0.25, Some("Reading your game's files".into()))
    );
    assert_eq!(parse_prepare_line("progress 1"), PrepareLine::Progress(1.0, None));
    assert_eq!(
        parse_prepare_line("@@stage keep Reading your game's files"),
        PrepareLine::Stage("Reading your game's files".into())
    );
    assert_eq!(parse_prepare_line("@@stage compile"), PrepareLine::Stage("compile".into()));
    assert_eq!(parse_prepare_line("@@progress 0.5"), PrepareLine::Progress(0.5, None));
    assert_eq!(parse_prepare_line("@@progress nan"), PrepareLine::Machine);
    assert_eq!(parse_prepare_line("@@eta 120"), PrepareLine::Eta(120));
    assert_eq!(parse_prepare_line("@@eta 95.4"), PrepareLine::Eta(95));
    assert_eq!(parse_prepare_line("@@eta soon"), PrepareLine::Machine);
    assert_eq!(parse_prepare_line("@@eta -3"), PrepareLine::Machine);
    assert_eq!(parse_prepare_line("@@stage"), PrepareLine::Machine);
    // Wind Waker HD's setup, written for a terminal
    assert_eq!(parse_prepare_line("[3/7] Getting the compiler"), PrepareLine::Step(3, 7, "Getting the compiler".into()));
    // FaceShip's setup
    assert_eq!(parse_prepare_line("==> [3/5] The programs' icons"), PrepareLine::Step(3, 5, "The programs' icons".into()));
    assert_eq!(parse_prepare_line("== Building"), PrepareLine::Text("== Building".into()));
    assert_eq!(parse_prepare_line("download 40% 76.3 MB of 190.7 MB"), PrepareLine::Percent(0.4));
    for text in ["[8/7] Too far", "[info] Compiling", "[120/3400] Building game.c", "[2/7]", "100%% sure", "done at 140%"] {
        assert_eq!(parse_prepare_line(text), PrepareLine::Text(text.into()), "{text}");
    }
    assert_eq!(
        parse_prepare_line("@@error The dump is incomplete."),
        PrepareLine::Error("The dump is incomplete.".into())
    );
    assert_eq!(
        parse_prepare_line("title 0: 040015100b514001 v0"),
        PrepareLine::Text("title 0: 040015100b514001 v0".into())
    );
}

#[test]
fn a_build_tells_the_time_it_has_left() {
    // The builder's own word first, while it holds
    assert_eq!(seconds_left(Some(300), Some(1800), 600, 0.5, false), Some(300));
    assert_eq!(seconds_left(Some(0), Some(1800), 600, 0.5, false), Some(1200));
    // Else what is left of the time it took last time
    assert_eq!(seconds_left(None, Some(1800), 600, 0.1, false), Some(1200));
    // Longer than last time, or never built: its pace, once there is enough of it to go by
    assert_eq!(seconds_left(None, Some(500), 600, 0.5, true), Some(600));
    assert_eq!(seconds_left(None, None, 120, 0.25, true), Some(360));
    assert_eq!(seconds_left(None, None, 30, 0.5, true), None);
    assert_eq!(seconds_left(None, None, 600, 0.01, true), None);
    assert_eq!(seconds_left(None, None, 600, 1.0, true), None);
    // A builder that only counts its steps, or has said nothing of its way for a while: no pace
    assert_eq!(seconds_left(None, None, 120, 0.25, false), None);
}

#[test]
fn a_failed_preparation_says_why() {
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Wondershot on a .nup whose newest title is a one-file update (2026-12-10): its @@error
    // came last, behind the progress lines Mango showed first
    let out = lines(&["Wonder.nup: 6.50 GB, 3 titles", "title 0: 040015100b514001 v0", "done: 6 files written"]);
    assert_eq!(
        prepare_failure(Some("This RomFS is missing the Switch 2 heap definition.".into()), &[], &out, Some(1)),
        "PREPARE_FAILED|This RomFS is missing the Switch 2 heap definition."
    );
    // Without @@error: the last lines, those of the error output first
    let err = lines(&["Traceback (most recent call last):", "  File \"make.py\", line 3", "    run()", "ValueError: no romfs"]);
    assert_eq!(
        prepare_failure(None, &err, &out, Some(1)),
        "PREPARE_FAILED|  File \"make.py\", line 3 |     run() | ValueError: no romfs"
    );
    assert_eq!(
        prepare_failure(None, &[], &out, Some(1)),
        "PREPARE_FAILED|Wonder.nup: 6.50 GB, 3 titles | title 0: 040015100b514001 v0 | done: 6 files written"
    );
    assert_eq!(prepare_failure(None, &[], &[], Some(3)), "PREPARE_EXIT_CODE|3");
    assert_eq!(prepare_failure(None, &[], &[], None), "PREPARE_STOPPED");
}

fn nup_title(index: usize, id: u64, version: u32, has_code: bool, romfs_files: usize) -> crate::nup::NupTitle {
    crate::nup::NupTitle { index, id, version, has_code, romfs_files }
}

#[test]
fn a_split_nup_is_extracted_title_by_title() {
    // Super Mario Bros. Wonder - Nintendo Switch 2 Edition (v1.2.1 & DLC): the game and its update
    // share their title ID, so the tool is told their index; the add-on alone has its own
    let titles = [
        nup_title(0, 0x0400_1510_0B51_4001, 0, true, 36_842),
        nup_title(1, 0x0400_1510_0B51_4001, 327_680, true, 1),
        nup_title(2, 0x0100_1510_0B51_5001, 0, false, 26_449),
    ];
    let plan = crate::nup::split_package(&titles).expect("split");
    let steps: Vec<_> = extraction_steps(&titles, &plan)
        .expect("steps")
        .into_iter()
        .map(|(index, title, step, _)| (index, title, step))
        .collect();
    assert_eq!(
        steps,
        vec![
            (0, "0".to_string(), Step::Game),
            (1, "1".to_string(), Step::Update),
            (2, "010015100b515001".to_string(), Step::Addon),
        ]
    );
    // An earlier title whose version reads as the index: the tool would take that one
    let clash = [nup_title(0, 7, 1, true, 10), nup_title(1, 7, 0, true, 10)];
    assert_eq!(title_arg(&clash, 1), None);
}

#[test]
fn a_whole_folder_goes_next_to_its_nup_and_is_reused() {
    let dir = std::env::temp_dir().join(format!("mango-nupdir-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let package = dir.join("Game (v1.2.1 & DLC).nup");
    fs::write(&package, b"NUP").unwrap();
    let first = dir.join("Game (v1.2.1 & DLC)");
    assert_eq!(folder_for(&package, "s1"), Some((first.clone(), false)));
    // A folder of the player's with that name stays: the next name is taken
    fs::create_dir_all(&first).unwrap();
    let second = dir.join("Game (v1.2.1 & DLC) (2)");
    assert_eq!(folder_for(&package, "s1"), Some((second.clone(), false)));
    // Made by Mango from this package: reused; from another state of it: made again
    fs::create_dir_all(&second).unwrap();
    fs::write(second.join(".mango-nup"), "s1").unwrap();
    assert_eq!(folder_for(&package, "s1"), Some((second.clone(), true)));
    assert_eq!(folder_for(&package, "s2"), Some((second, false)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_update_goes_over_the_game_even_where_sizes_match() {
    // The tool keeps a file already there with its size: Wonder v1.2.1 changes only
    // RegionLangMask.txt, as long as the game's one (2026-12-10)
    let dir = std::env::temp_dir().join(format!("mango-merge-{}", uuid::Uuid::new_v4()));
    let write = |rel: &str, text: &str| {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    write("game/exefs/main", "old code");
    write("game/romfs/System/RegionLangMask.txt", "110 f7250f3a");
    write("game/romfs/Stage/World1.byml", "world");
    write("game/.mango-step-1/exefs/main", "new code");
    write("game/.mango-step-1/romfs/System/RegionLangMask.txt", "121 ec47e6f8");
    write("game/.mango-step-2/romfs/Dlc/Rosalina.byml", "dlc");
    let game = dir.join("game");
    merge_step(&game.join(".mango-step-1"), &game, Step::Update).unwrap();
    merge_step(&game.join(".mango-step-2"), &game, Step::Addon).unwrap();
    let read = |rel: &str| fs::read_to_string(game.join(rel)).unwrap();
    assert_eq!(read("exefs/main"), "new code");
    assert_eq!(read("romfs/System/RegionLangMask.txt"), "121 ec47e6f8");
    assert_eq!(read("romfs/Stage/World1.byml"), "world");
    assert_eq!(read("dlc/romfs/Dlc/Rosalina.byml"), "dlc");
    assert!(!game.join(".mango-step-1").exists() && !game.join(".mango-step-2").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_update_leaves_a_recomp_the_player_prepares_to_prepare() {
    // NET-05, NET-14: an update ran the new release's preparation itself, blind, without the
    // player's dump, keys or options. It now opens the prepare wizard
    let root = std::env::temp_dir().join(format!("mango-update-{}", uuid::Uuid::new_v4()));
    let dir = root.join("Game");
    fs::create_dir_all(&dir).unwrap();
    for file in [exe("game"), exe("setup"), "built.txt".into()] {
        fs::write(dir.join(file), PROGRAM).unwrap();
    }
    // No version in the release's files: only its tag tells it
    let manifest = json!({
        "name": "Game", "repo": "someone/game-recomp", "start": { "program": [exe("game")] },
        "prepare": { "program": [exe("setup")], "done": ["{install}/built.txt"] },
    });
    fs::write(dir.join("recomplauncher.json"), manifest.to_string()).unwrap();
    let mut game = scan_single_folder(&dir).unwrap();
    assert!(game.installed_version.is_none() && !game.needs_prepare);
    // As installed and prepared from the catalog
    game.installed_version = Some("v1".into());
    game.prepared_version = Some("v1".into());

    // v2 over it: the old build's marker is still there, but v2 is built again by the player
    let fresh = entry_after_update(&game, scan_single_folder(&dir), "v2", None);
    assert_eq!(fresh.installed_version.as_deref(), Some("v2"));
    assert!(fresh.needs_prepare);
    let kept = merge_one(fresh, Some(game.clone()));
    assert!(kept.needs_prepare);
    assert_eq!(kept.prepared_version.as_deref(), Some("v1"));
    // Still at the next scan, which finds the old build's marker and no version
    let scanned = merge_one(scan_single_folder(&dir).unwrap(), Some(kept));
    assert_eq!(scanned.installed_version.as_deref(), Some("v2"));
    assert!(scanned.needs_prepare);

    // Prepared for a version nobody knows (lost by an older Mango): the new one is prepared too
    let unknown = GameEntry { installed_version: None, prepared_version: None, ..game.clone() };
    let fresh = entry_after_update(&unknown, scan_single_folder(&dir), "v2", None);
    let kept = merge_one(fresh, Some(unknown));
    assert!(merge_one(scan_single_folder(&dir).unwrap(), Some(kept)).needs_prepare);

    // TotK and DKB rebuild themselves on Windows, with the setup they keep
    let mut totk = game.clone();
    totk.adapter = AdapterKind::TotkRecomp;
    assert_eq!(entry_after_update(&totk, Some(totk.clone()), "v2", None).needs_prepare, cfg!(not(windows)));

    // A release without a manifest: its tag, and its program when it renamed it
    let mut bare = game.clone();
    bare.prepare_program = None;
    bare.exe_path = dir.join(exe("old")).to_string_lossy().to_string();
    let renamed = dir.join(exe("game"));
    let fresh = entry_after_update(&bare, None, "v3", Some(renamed.clone()));
    assert_eq!(fresh.installed_version.as_deref(), Some("v3"));
    assert_eq!(fresh.exe_path, renamed.to_string_lossy());
    assert!(!fresh.needs_prepare);
    let _ = fs::remove_dir_all(&root);
}

/// P-4: a line ends on `\r\n`, on `\r\r\n` too, as a script that passes on another program's lines writes them; on a
/// `\r` alone, the next one is written over it.
#[tokio::test]
async fn a_builder_s_lines_are_read_however_they_end() {
    let read = |text: &'static [u8]| async move {
        // Cut anywhere, as a pipe gives them
        let mut reader = tokio::io::BufReader::with_capacity(3, text);
        let (mut lines, mut raw) = (Vec::new(), Vec::new());
        while let Some(over) = read_console_line(&mut reader, &mut raw).await.unwrap() {
            lines.push((decode_console_line(&raw), over));
            raw.clear();
        }
        lines
    };
    let line = |text: &str, over: bool| (text.to_string(), over);
    assert_eq!(read(b"a\r\r\nb\r\r\n").await, [line("a", false), line("b", false)]);
    assert_eq!(read(b"a\r\nb\nc").await, [line("a", false), line("b", false), line("c", false)]);
    assert_eq!(read(b"10%\r20%\r30%\n").await, [line("10%", true), line("20%", true), line("30%", false)]);
    // P-9: in the Windows code page, its accents kept
    assert_eq!(read(b"J\xe9r\xf4me\n").await, [line("Jérôme", false)]);
}

/// P-5: a package half unpacked as Mango ended is no game, and goes at the next start; a whole one is found.
#[test]
fn a_package_half_unpacked_is_no_game_and_goes() {
    let dir = std::env::temp_dir().join(format!("mango-cut-nup-{}", uuid::Uuid::new_v4()));
    let (cut, whole) = (dir.join("Wonder.part"), dir.join("Zelda"));
    for (folder, stamp) in [(&cut, "partial"), (&whole, "2 10 20")] {
        for part in ["exefs", "romfs"] {
            fs::create_dir_all(folder.join(part)).unwrap();
            fs::write(folder.join(part).join("main"), b"x").unwrap();
        }
        fs::write(folder.join(".mango-nup"), stamp).unwrap();
    }
    let game = format!("game-{}", uuid::Uuid::new_v4().simple());
    super::history::unpacks_in(&game, Some(&cut));
    super::nup_folder::sweep_cut_unpackings();
    assert!(!cut.exists() && whole.join("exefs/main").is_file());
    assert!(!super::history::cut_unpackings().iter().any(|(id, _)| *id == game));
    // One finished since is the player's to keep
    super::history::unpacks_in(&game, Some(&whole));
    super::nup_folder::sweep_cut_unpackings();
    assert!(whole.join("romfs/main").is_file());
    let _ = fs::remove_dir_all(&dir);
}

/// P-18: what downloads cut short left goes as Mango starts; one begun since stays.
#[test]
fn downloads_cut_short_are_taken_away() {
    let staging = std::env::temp_dir().join(format!("mango-staging-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(staging.join("game-old").join("unpacked")).unwrap();
    fs::write(staging.join("game-old").join("release.zip"), b"gigabytes").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let started = std::time::SystemTime::now();
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::create_dir_all(staging.join("game-new")).unwrap();
    sweep_staging_in(&staging, started);
    assert!(!staging.join("game-old").exists() && staging.join("game-new").is_dir());
    let _ = fs::remove_dir_all(&staging);
}

/// A game folder and a release to lay over it, under a new temporary folder.
fn game_and_release(game_files: &[(&str, &str)], release_files: &[(&str, &str)]) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("mango-overlay-{}", uuid::Uuid::new_v4()));
    let (game, release) = (root.join("Game"), root.join("release"));
    for (dir, files) in [(&game, game_files), (&release, release_files)] {
        fs::create_dir_all(dir).unwrap();
        for (rel, text) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
    }
    (root, game, release)
}

#[tokio::test]
async fn a_program_the_builder_left_running_is_not_waited_for() {
    // It holds the builder's output open: the preparation stayed "in progress" until it ended
    let soon = std::time::Duration::from_millis(50);
    let left = tokio::spawn(std::future::pending::<Vec<String>>());
    let started = std::time::Instant::now();
    assert!(drained(left, soon).await.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert_eq!(drained(tokio::spawn(async { vec!["last line"] }), soon).await, ["last line"]);
}

#[cfg(windows)]
#[test]
fn an_update_cut_short_leaves_the_game_as_it_was() {
    use std::os::windows::fs::OpenOptionsExt;
    // NET-03: a file in use stopped the copy midway, half the old release and half the new
    let (root, game, release) = game_and_release(
        &[("a_engine.dll", "v1"), ("game.exe", "v1"), ("z_data.pak", "v1"), ("settings.ini", "mine")],
        &[
            ("a_engine.dll", "v2"),
            ("game.exe", "v2"),
            ("new.dll", "v2"),
            ("settings.ini", "default"),
            ("shaders/new.bin", "v2"),
            ("z_data.pak", "v2"),
        ],
    );
    // Held open by a program that lets it be read only, neither renamed nor written over
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1) // FILE_SHARE_READ
        .open(game.join("z_data.pak"))
        .unwrap();
    let mut journal = OverlayJournal::of(&game);
    let laid = overlay_release(&release, &game, &mut journal);
    assert!(laid.is_err());
    journal.rollback();
    drop(held);

    let read = |rel: &str| fs::read_to_string(game.join(rel)).unwrap();
    for rel in ["a_engine.dll", "game.exe", "z_data.pak"] {
        assert_eq!(read(rel), "v1", "{rel}");
    }
    assert_eq!(read("settings.ini"), "mine");
    let mut left: Vec<String> = fs::read_dir(&game)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["a_engine.dll", "game.exe", "settings.ini", "z_data.pak"]);

    // Once free, the same update goes through, and the copies left by one Mango was closed in the
    // middle of go, those of files no longer shipped too
    fs::write(game.join("game.exe.mango-old"), "v0").unwrap();
    fs::write(game.join("gone.dll.mango-old"), "v0").unwrap();
    let mut journal = OverlayJournal::of(&game);
    overlay_release(&release, &game, &mut journal).unwrap();
    journal.commit();
    for rel in ["a_engine.dll", "game.exe", "new.dll", "shaders/new.bin", "z_data.pak"] {
        assert_eq!(read(rel), "v2", "{rel}");
    }
    assert_eq!(read("settings.ini"), "mine");
    for rel in ["game.exe.mango-old", "a_engine.dll.mango-old", "gone.dll.mango-old"] {
        assert!(!game.join(rel).exists(), "{rel}");
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_release_s_own_folders_come_whole_into_the_game_folder() {
    // A folder of the player's (game, mods, saves...) already there is kept as it is; one the
    // release brings into a folder without it was created, and its files left out of it
    let (root, game, release) = game_and_release(
        &[("saves/slot1.sav", "mine")],
        &[
            ("Program.exe", "v1"),
            ("assets/file.bin", "v1"),
            ("game/file.bin", "v1"),
            ("mods/example.txt", "v1"),
            ("saves/slot1.sav", "default"),
            ("version.txt", "v1"),
        ],
    );
    let mut journal = OverlayJournal::of(&game);
    overlay_release(&release, &game, &mut journal).unwrap();
    journal.commit();
    let read = |rel: &str| fs::read_to_string(game.join(rel)).unwrap_or_default();
    for rel in ["Program.exe", "assets/file.bin", "game/file.bin", "mods/example.txt", "version.txt"] {
        assert_eq!(read(rel), "v1", "{rel}");
    }
    assert_eq!(read("saves/slot1.sav"), "mine");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_game_whose_update_was_cut_short_is_offered_it_again() {
    // Mango closed while the files were laid: the one that tells the version could be there
    // already, and half of each release passed for an up to date game
    for tells in ["recomplauncher.json", "VERSION", "version.txt", "tools/version.txt"] {
        let root = std::env::temp_dir().join(format!("mango-cut-{}", uuid::Uuid::new_v4()));
        let (dir, release) = (root.join("Game"), root.join("release"));
        for (base, v) in [(&dir, "1.0"), (&release, "1.1")] {
            fs::create_dir_all(base.join("tools")).unwrap();
            fs::write(base.join(tells), v).unwrap();
            let prepare = if tells == "recomplauncher.json" { json!({ "version": v }) } else { json!({}) };
            let manifest = json!({ "repo": "someone/game", "start": { "program": [exe("game")] }, "prepare": prepare });
            fs::write(base.join("recomplauncher.json"), manifest.to_string()).unwrap();
            for file in [exe("game"), "zlib.dll".into()] {
                fs::write(base.join(file), v).unwrap();
            }
        }
        // Stopped before its last file, with nothing kept nor undone
        fs::remove_file(dir.join("zlib.dll")).unwrap();
        fs::create_dir(dir.join("zlib.dll")).unwrap();
        assert!(overlay_release(&release, &dir, &mut OverlayJournal::of(&dir)).is_err());
        assert_eq!(fs::read_to_string(dir.join(exe("game"))).unwrap(), "1.1");
        let cut = scan_single_folder(&dir).unwrap().installed_version;
        assert!(is_newer(cut.as_deref(), "v1.1"), "{tells} says {cut:?}");

        // Laid again, it is whole
        fs::remove_dir(dir.join("zlib.dll")).unwrap();
        overlay_release(&release, &dir, &mut OverlayJournal::of(&dir)).unwrap();
        assert_eq!(scan_single_folder(&dir).unwrap().installed_version.as_deref(), Some("1.1"));
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(windows)]
#[test]
fn an_update_replaces_a_program_still_running() {
    use std::os::windows::process::CommandExt;
    // A game started outside Mango (its desktop shortcut) used to stop the update midway
    let (root, game, release) = game_and_release(&[], &[("game.exe", "v2"), ("data.pak", "v2")]);
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    fs::copy(PathBuf::from(system).join("System32").join("cmd.exe"), game.join("game.exe")).unwrap();
    // A copy of cmd.exe that waits for its input
    let mut running = std::process::Command::new(game.join("game.exe"))
        .arg("/q")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn()
        .unwrap();
    let mut journal = OverlayJournal::of(&game);
    let laid = overlay_release(&release, &game, &mut journal);
    journal.commit();
    let replaced = fs::read_to_string(game.join("game.exe")).ok();
    let _ = running.kill();
    let _ = running.wait();
    laid.unwrap();
    assert_eq!(replaced.as_deref(), Some("v2"));
    assert_eq!(fs::read_to_string(game.join("data.pak")).unwrap(), "v2");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn what_an_update_replaces_waits_out_of_the_folders_the_game_is_built_with() {
    // A setup that takes the print of its tools refused to build with the files of the release before beside them
    let files = [("tools/vendor/a.cs", "v1"), ("tools/build.py", "v1"), ("Setup.exe", "v1")];
    let names = |dir: PathBuf| {
        let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    };
    for keep in [true, false] {
        let (root, game, release) = game_and_release(&files, &files.map(|(file, _)| (file, "v2")));
        let mut journal = OverlayJournal::of(&game);
        overlay_release(&release, &game, &mut journal).unwrap();
        assert_eq!(names(game.join("tools")), ["build.py", "vendor"]);
        assert_eq!(names(game.join("tools").join("vendor")), ["a.cs"]);
        assert_eq!(names(game.join(".mango-old")).len(), files.len());
        if keep { journal.commit() } else { journal.rollback() }
        assert_eq!(names(game.clone()), ["Setup.exe", "tools"], "nothing else is left");
        for (file, _) in files {
            assert_eq!(fs::read_to_string(game.join(file)).unwrap(), if keep { "v2" } else { "v1" }, "{file}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn an_update_undone_gives_every_file_back() {
    let (root, game, release) = game_and_release(&[("data", "the player's"), ("a.dat", "old")], &[("new.txt", "v2")]);
    let new = release.join("new.txt");
    let mut journal = OverlayJournal::of(&game);
    // A folder comes where a file was
    journal.set_aside(&game.join("data")).unwrap();
    journal.create_dir(&game.join("data")).unwrap();
    journal.copy_file(&new, &game.join("data").join("new.txt")).unwrap();
    // Two names of a release that are one file on a disk that does not look at their case
    journal.copy_file(&new, &game.join("a.dat")).unwrap();
    journal.copy_file(&new, &game.join("A.DAT")).unwrap();
    journal.rollback();
    assert_eq!(fs::read_to_string(game.join("data")).unwrap(), "the player's");
    assert_eq!(fs::read_to_string(game.join("a.dat")).unwrap(), "old");
    assert_eq!(fs::read_dir(&game).unwrap().count(), 2, "nothing else is left");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_key_is_needed_with_the_files_that_want_it() {
    let keys: PrepareInputSpec = serde_json::from_value(serde_json::json!({
        "id": "common", "label": "Common key", "role": "key", "optional": true, "accepts_file": true,
        "accepts_folder": false, "extensions": ["keys"], "needed_for": { "game": ["wud", "wux"] },
    }))
    .unwrap();
    let needed = |game: &str| is_needed(&keys, &HashMap::from([("game".to_string(), game.to_string())]));
    assert!(needed("/dumps/Mario.WUX") && needed(" /dumps/Mario.wud "));
    assert!(!needed("/dumps/Mario.wua") && !needed("/dumps/Mario") && !needed(""));
    assert!(!is_needed(&keys, &HashMap::new()));
    assert!(is_needed(&PrepareInputSpec { optional: false, ..keys }, &HashMap::new()));
}

#[test]
fn a_path_is_put_in_an_argument_as_it_is() {
    let (install, data) = (Path::new("/games/Game"), Path::new("/games/Game/data"));
    let told = |args: &[&str], inputs: &[(&str, &str)]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let inputs = inputs.iter().map(|(id, path)| (id.to_string(), path.to_string())).collect();
        substitute_prepare_args(&args, &inputs, install, data)
    };
    let given = [("game", "/dumps/Game.nsp"), ("update", " ")];
    assert_eq!(
        told(&["--prepare", "--game={input:game}", "{input:game}/exefs", "--update", "{input:update}", "{install}/out", "{data}", "{other} {"], &given),
        ["--prepare", "--game=/dumps/Game.nsp", "/dumps/Game.nsp/exefs", "/games/Game/out", "/games/Game/data", "{other} {"]
    );
    assert_eq!(told(&["{game}", "--update={input:update}"], &given), ["/dumps/Game.nsp"]);
    // One argument for a file, another for a folder: what is not there is taken for a file
    let here = std::env::temp_dir();
    let folder = here.to_string_lossy().into_owned();
    let either = ["--archive={input-file:game}", "--game-dir={input-folder:game}"];
    assert_eq!(told(&either, &given), ["--archive=/dumps/Game.nsp"]);
    assert_eq!(told(&either, &[("game", &folder)]), [format!("--game-dir={folder}")]);
    // A folder of the player's named as what Mango looks for: it was looked for again, for ever
    let odd = [("game", "/dumps/{input:game}/{install}.nsp"), ("update", "/dumps/{input:game}.nsp")];
    assert_eq!(told(&["{input:game}", "{input:update}"], &odd), ["/dumps/{input:game}/{install}.nsp", "/dumps/{input:game}.nsp"]);
}

/// RP-06: a builder's step drawn in colors is a step all the same, its colors left out of what is
/// shown.
#[test]
fn a_colored_step_is_a_step() {
    assert_eq!(parse_prepare_line("\u{1b}[1;32m[2/3]\u{1b}[0m Compiling game"), PrepareLine::Step(2, 3, "Compiling game".into()));
    assert_eq!(decode_console_line(b"\x1b[1;32m[2/3]\x1b[0m Compiling \x1b]0;title\x07game\r"), "[2/3] Compiling game");
}

/// RP-07: a progress bar a terminal writes over its own line is read a line at a time, never kept
/// whole for thirty minutes; `\r\n` ends a line as `\n` does; a line past any length comes in parts.
#[tokio::test]
async fn a_line_written_over_is_read_as_it_comes() {
    use super::prepare::read_console_line;
    let printed: &[u8] = b"a\r\nb 10%\rb 20%\rc\n";
    let mut reader = tokio::io::BufReader::new(printed);
    let mut lines = Vec::new();
    let mut raw = Vec::new();
    while let Some(over) = read_console_line(&mut reader, &mut raw).await.unwrap() {
        lines.push((String::from_utf8_lossy(&raw).into_owned(), over));
        raw.clear();
    }
    let expected = [("a", false), ("b 10%", true), ("b 20%", true), ("c", false)];
    assert_eq!(lines, expected.map(|(line, over)| (line.to_string(), over)));
    let long = vec![b'x'; 40_000];
    let mut reader = tokio::io::BufReader::new(&long[..]);
    let mut raw = Vec::new();
    assert_eq!(read_console_line(&mut reader, &mut raw).await.unwrap(), Some(false));
    assert!(raw.len() < 40_000, "cut at {}", raw.len());
}

#[test]
fn an_update_leaves_the_player_s_settings_files() {
    // REC-16: those kept elsewhere than in an .ini came back as the release had them
    let dir = std::env::temp_dir().join(format!("mango-settings-{}", uuid::Uuid::new_v4()));
    let (release, game) = (dir.join("release"), dir.join("game"));
    for folder in [&release, &game] {
        fs::create_dir_all(folder.join("llvm")).unwrap();
    }
    for name in ["launcher.cfg", "config.json", "settings.toml", "Portable.txt", "llvm/config.json", "game.dat"] {
        fs::write(game.join(name), "player").unwrap();
        fs::write(release.join(name), "release").unwrap();
    }
    fs::write(release.join("rom.cfg"), "release").unwrap();
    let mut journal = OverlayJournal::of(&game);
    overlay_release(&release, &game, &mut journal).unwrap();
    journal.commit();
    let is = |name: &str| fs::read_to_string(game.join(name)).unwrap();
    for name in ["launcher.cfg", "config.json", "settings.toml", "Portable.txt"] {
        assert_eq!(is(name), "player", "{name}");
    }
    // Its own files, those of the tools it brings, and one the player does not have yet
    for name in ["game.dat", "llvm/config.json", "rom.cfg"] {
        assert_eq!(is(name), "release", "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}
