//! Installing, updating and starting Linux releases, as the catalog's projects make them.

use super::*;
use crate::scanner::scan_single_folder;
use crate::system::test_kit::PROGRAM;
use crate::system::{let_run, may_run};
use serde_json::json;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("mango-linux-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    /// A folder of these files. One that ends with `*` may be started, as in its archive.
    fn with(&self, name: &str, files: &[&str]) -> PathBuf {
        let dir = self.0.join(name);
        for file in files {
            let path = dir.join(file.trim_end_matches('*'));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let script = path.extension().is_some_and(|e| e == "sh");
            let text = path.extension().is_some_and(|e| e == "txt" || e == "md" || e == "json") || file.contains("LICENSE");
            fs::write(&path, if script { b"#!/bin/sh\n" } else if text { &b"text"[..] } else { PROGRAM }).unwrap();
            if file.ends_with('*') {
                let_run(&path);
            }
        }
        dir
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_program_of_a_linux_release_is_found_among_its_files() {
    // Real archives of the catalog (December 2026): their files, the project and its game, the program
    let cases: [(&[&str], [&str; 2], &str); 14] = [
        // A script of the same name starts the program from its folder, or with its own libraries
        (&["SnPRecompiled*", "SnPRecompiled.sh*", "COPYING", "README.md"], ["SnPRecompiled", "Snowboard Kids"], "SnPRecompiled.sh"),
        (&["SuperMetroidSNESRecomp*", "Run.sh*", "LICENSE", "config.ini"], ["SuperMetroidRecomp", "Super Metroid"], "Run.sh"),
        (&["power-dozer*", "Run Power Dozer.sh*", "BUILD.json"], ["Power Dozer", "Blast Corps"], "Run Power Dozer.sh"),
        (&["Launch-Rocket-R.sh*", "Rocket-R.AppImage*", "README.txt"], ["Rocket-R", "Rocket: Robot on Wheels"], "Launch-Rocket-R.sh"),
        (&["GoldenRecomp*", "GoldenEye64Recomp.sh*", "icon.png.txt"], ["GoldenEye64Recomp", "GoldenEye 007"], "GoldenEye64Recomp.sh"),
        (
            &["Install Assets.sh*", "Play ClayFighter 64.sh*", "clayfighter64*"],
            ["ClayFighter 64 Recomp", "ClayFighter 63 1/3"],
            "Play ClayFighter 64.sh",
        ),
        // Never what installs, updates or builds
        (
            &["add-to-steam.sh*", "install.sh*", "ConkersBadFurDayRecompiled*"],
            ["Conker's Bad Fur Day: Recompiled", "Conker's Bad Fur Day"],
            "ConkersBadFurDayRecompiled",
        ),
        (&["mhgurecomp*", "mhgurecomp-updater*", "mhgugame.so*"], ["MHGU Recomp", "Monster Hunter Generations"], "mhgurecomp"),
        (&["G-Diffuser*", "gdx-extract*", "gdx-update*"], ["G-Diffuser", "F-Zero X"], "G-Diffuser"),
        // Not every file with the right to be started is a program
        (&["Robotron64Recompiled*", "LICENSE*", "CREDITS.md*"], ["Robotron 64: Recompiled", "Robotron 64"], "Robotron64Recompiled"),
        // Beside a script its archive does not let start
        (&["hwder-setup*", "play-local.sh", "version.txt"], ["HWDER", "Hyrule Warriors"], "hwder-setup"),
        // No right at all: a zip made on another system
        (&["pd.jpn.x86_64", "pd.pal.x86_64", "pd.x86_64"], ["Perfect Dark Port", "Perfect Dark"], "pd.x86_64"),
        (&["ProjectMidas", "libSDL2-2.0.so.0", "LICENSE.txt"], ["Project Midas", "GoldenEye 007"], "ProjectMidas"),
        (&["AppRun*", "mdkr64.desktop.txt"], ["Golden Balloon", "Diddy Kong Racing"], "AppRun"),
    ];
    let dir = Dir::new();
    for (i, (files, hints, program)) in cases.iter().enumerate() {
        let found = find_fallback_exe(&dir.with(&i.to_string(), files), hints);
        let found = found.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
        assert_eq!(found.as_deref(), Some(*program), "{files:?}");
    }
    assert_eq!(find_fallback_exe(&dir.with("none", &["install.sh*", "README.md", "libX.so"]), &["X"]), None);
}

#[test]
fn a_manifest_game_starts_its_linux_program() {
    let dir = Dir::new();
    let game = dir.with("HeyListen", &["HeyListen-v0.4.4-Linux-x64.AppImage*"]);
    let manifest = |program: &[&str], done: &str| {
        let manifest = json!({
            "name": "HeyListen", "repo": "Sacrappy/HeyListen",
            "start": { "program": program, "args": ["--play", "{install}/HeyListen"] },
            "prepare": {
                "program": program, "args": ["--prepare", "--game={input:game}"], "done": [done],
                "options": [
                    { "id": "dlss", "label": "DLSS", "os": ["windows"], "args": ["--dlss"] },
                    { "id": "shaders", "label": "Shaders", "os": ["linux", "macos"], "args": ["--shaders"] },
                ],
            },
            "saves": ["{install}/saves", "{config}/HeyListen/saves"],
        });
        fs::write(game.join("recomplauncher.json"), manifest.to_string()).unwrap();
        scan_single_folder(&game).expect("a game")
    };
    // Its manifest names the AppImage without its version: the one of the folder is meant
    let entry = manifest(&["HeyListenBuilder.exe", "HeyListen.AppImage"], "{install}/HeyListen/image.bin");
    assert!(entry.exe_path.ends_with("/HeyListen-v0.4.4-Linux-x64.AppImage"), "{}", entry.exe_path);
    assert_eq!(entry.prepare_program.as_deref(), Some(entry.exe_path.as_str()));
    assert_eq!(entry.launch_args, ["--play".to_string(), game.join("HeyListen").to_string_lossy().into_owned()]);
    assert_eq!(entry.prepare_options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["shaders"]);
    assert!(entry.needs_prepare);
    // Once built, it plays; a new release is prepared again by the player
    fs::create_dir_all(game.join("HeyListen")).unwrap();
    fs::write(game.join("HeyListen/image.bin"), b"built").unwrap();
    assert!(!manifest(&["HeyListen.AppImage"], "{install}/HeyListen/image.bin").needs_prepare);
    // Nothing for Linux: no game to start
    let windows = json!({ "repo": "a/b", "start": { "program": ["game/totk.exe", "Game.app"] } });
    fs::write(game.join("recomplauncher.json"), windows.to_string()).unwrap();
    assert!(scan_single_folder(&game).is_none());
}

#[test]
fn a_release_brings_its_rights_and_its_links_into_the_game_folder() {
    let dir = Dir::new();
    let release = dir.with("release", &["Game*", "game*", "lib/libSDL3.so.0", "README.md"]);
    std::os::unix::fs::symlink("libSDL3.so.0", release.join("lib/libSDL3.so")).unwrap();
    // The player's folder stays; a program called as one of them is laid
    let game = dir.with("Game", &["saves/slot1.txt", "lib/libSDL3.so"]);
    let mut journal = OverlayJournal::of(&game);
    overlay_release(&release, &game, &mut journal).unwrap();
    assert!(may_run(&game.join("Game")) && may_run(&game.join("game")) && !may_run(&game.join("README.md")));
    assert_eq!(fs::read_link(game.join("lib/libSDL3.so")).unwrap(), Path::new("libSDL3.so.0"));
    // Undone, the file the link replaced comes back
    journal.rollback();
    assert!(!game.join("Game").exists() && !game.join("lib/libSDL3.so").is_symlink());
    assert!(game.join("lib/libSDL3.so").is_file() && game.join("saves/slot1.txt").is_file());
}

#[test]
fn the_links_of_a_release_never_lead_out_of_the_game() {
    // As an AppImage unpacks itself: nothing looked at its links yet
    let dir = Dir::new();
    fs::write(dir.0.join("secret"), b"the player's").unwrap();
    let release = dir.with("squashfs-root", &["AppRun*", "usr/lib/libz.so.1", "usr/share/data.bin"]);
    for (at, to) in [
        ("usr/lib/libz.so", "libz.so.1"),
        ("usr/lib64", "lib"),
        ("data", "usr/share"),
        ("hosts", "/etc/hosts"),
        ("out", "../secret"),
        ("gone", "nowhere"),
    ] {
        std::os::unix::fs::symlink(to, release.join(at)).unwrap();
    }
    let game = dir.with("Game", &[]);
    let mut journal = OverlayJournal::of(&game);
    overlay_release(&release, &game, &mut journal).unwrap();
    journal.commit();
    assert_eq!(fs::read_link(game.join("usr/lib/libz.so")).unwrap(), Path::new("libz.so.1"));
    assert_eq!(fs::read_link(game.join("usr/lib64")).unwrap(), Path::new("lib"));
    assert!(game.join("data/data.bin").is_file());
    for out in ["hosts", "out", "gone"] {
        assert!(fs::symlink_metadata(game.join(out)).is_err(), "{out}");
    }
    // Where a link cannot be made, a folder in its place for one, what it leads to comes instead
    let other = dir.with("Other", &["data/mine.txt", "usr/lib64/old.so"]);
    let mut journal = OverlayJournal::of(&other);
    overlay_release(&release, &other, &mut journal).unwrap();
    assert!(other.join("data/data.bin").is_file() && other.join("data/mine.txt").is_file());
    assert!(other.join("usr/lib64/libz.so").is_file() && !other.join("usr/lib64/libz.so").is_symlink());
    journal.rollback();
    assert!(!other.join("data/data.bin").exists() && other.join("data/mine.txt").is_file());
}

#[test]
fn a_link_never_leads_to_the_game_next_to_this_one_nor_to_the_saves() {
    let dir = Dir::new();
    // By the name of the release's own folder, which another game has
    let other = dir.with("Games/TopDir", &["saves/slot1.sav"]);
    let game = dir.with("Games/Mine", &["saves/slot1.sav", "game.ini"]);
    for folder in [&other, &game] {
        fs::write(folder.join("saves/slot1.sav"), "the player's").unwrap();
    }
    let lay = |release: &Path| {
        let mut journal = OverlayJournal::of(&game);
        overlay_release(release, &game, &mut journal).unwrap();
        journal.commit();
    };
    let first = dir.with("first/TopDir", &["bin/Game*", "lib/a.so", "defaults/game.ini"]);
    for (at, to) in [
        ("x", "../TopDir/lib"),
        ("bin/lib", "../../TopDir/lib"),
        ("bin/here", "."),
        ("game.ini", "defaults/game.ini"),
        ("alias", "lib"),
    ] {
        std::os::unix::fs::symlink(to, first.join(at)).unwrap();
    }
    lay(&first);
    let leads = |at: &str| fs::read_link(game.join(at)).unwrap().to_string_lossy().into_owned();
    assert_eq!((leads("x"), leads("bin/lib"), leads("bin/here")), ("lib".into(), "../lib".into(), ".".into()));
    assert!(game.join("x/a.so").is_file() && game.join("bin/lib/a.so").is_file());
    assert!(!game.join("game.ini").is_symlink(), "the player's settings stay");

    // The next one brings a folder where a link was: a link to the saves is the same to it
    fs::remove_file(game.join("alias")).unwrap();
    std::os::unix::fs::symlink("saves", game.join("alias")).unwrap();
    lay(&dir.with("second/TopDir", &["bin/Game*", "alias/slot1.sav"]));
    assert!(!game.join("alias").is_symlink() && game.join("alias/slot1.sav").is_file());
    for saves in [&game, &other] {
        assert_eq!(fs::read_to_string(saves.join("saves/slot1.sav")).unwrap(), "the player's");
    }

    // A link of the player's, to another disk, is followed
    let disk = dir.with("disk", &["mine.txt"]);
    fs::remove_dir_all(game.join("lib")).unwrap();
    std::os::unix::fs::symlink(&disk, game.join("lib")).unwrap();
    lay(&dir.with("third/TopDir", &["bin/Game*", "lib/b.so"]));
    assert!(game.join("lib").is_symlink() && disk.join("b.so").is_file());
}

/// Installs and starts a project for real: `MANGO_LIVE_REPO=owner/name`, its release read on GitHub.
#[tokio::test]
#[ignore]
async fn live_a_linux_release_is_unpacked_and_its_program_found() {
    let Ok(repo) = std::env::var("MANGO_LIVE_REPO") else {
        eprintln!("MANGO_LIVE_REPO not set: skipped");
        return;
    };
    let info = fetch_latest_release(&repo, None).await.unwrap();
    println!("{} {:?}", info.latest_version, info.asset_name);
    let dir = Dir::new();
    let file = dir.0.join(info.asset_name.unwrap());
    let url = crate::net::validate_public_https_url(&info.download_url.unwrap()).await.unwrap();
    let data = crate::net::http_client(600).unwrap().get(url).send().await.unwrap().bytes().await.unwrap();
    fs::write(&file, &data).unwrap();
    let root = linux_release::unpack(&file, &dir.0.join("unpacked")).unwrap();
    let mut names: Vec<String> =
        fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    println!("files: {names:?}");
    let project = crate::catalog::find_by_repo(&repo);
    let hints: Vec<&str> = project.iter().flat_map(|p| [p.project_name.as_str(), p.name.as_str()]).collect();
    let described = scan_single_folder(&root);
    println!("manifest: {:?}", described.as_ref().map(|g| (&g.exe_path, &g.prepare_program, g.needs_prepare)));
    println!("program: {:?}", find_fallback_exe(&root, &hints));
    assert!(described.is_some() || find_fallback_exe(&root, &hints).is_some());
}
