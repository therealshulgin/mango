//! A game with DLSS 5, from its start to its end, cut short or not: the findings of the fifth review.

use super::*;

/// A vault that has everything, an emulator's folder, and the journal of what is to be put away.
struct Session {
    root: PathBuf,
    vault: PathBuf,
    rt: PathBuf,
    game: PathBuf,
    journal: PathBuf,
}

impl Session {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mango-dlss5-{name}-{}", uuid::Uuid::new_v4()));
        let [vault, rt, game, journal] = ["vault", "rt", "eden", "journal.json"].map(|rel| root.join(rel));
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&game).unwrap();
        Self { root, vault, rt, game, journal }
    }

    fn with_dfc_7(name: &str) -> Self {
        let session = Self::new(name);
        let src = session.root.join("brought");
        dfc_release(&src, "7.0.1", "x", "x");
        for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
            fs::write(src.join(dll), fake_pe64()).unwrap();
        }
        import_with(&src, &session.vault, &session.rt, None, &[]).unwrap();
        session
    }

    fn start(&self) -> Result<Staged, String> {
        stage_for_launch_in(&self.vault, &self.rt, "eden", &self.game, &self.journal, None)
    }

    fn end(&self) -> bool {
        cleanup_exe_dir_in(&self.vault, "eden", &self.game)
    }

    fn profile(&self, name: &str) -> PathBuf {
        self.vault.join("profiles/eden").join(name)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// G-1: the settings an add-on makes itself in game come back with the next one, as the player left them.
#[test]
fn the_settings_an_addon_makes_come_back() {
    let session = Session::new("own-cfg");
    seed_complete_vault(&session.vault);
    let cfg = session.game.join(FEEDER_CFG);
    session.start().unwrap();
    assert!(!cfg.exists(), "its archive has none");
    fs::write(&cfg, b"preset=3\n").unwrap();
    assert!(session.end() && !cfg.exists());
    for _ in 0..2 {
        session.start().unwrap();
        assert_eq!(fs::read(&cfg).unwrap(), b"preset=3\n");
        assert!(session.end() && !cfg.exists());
    }
    assert_eq!(fs::read(session.profile(FEEDER_CFG)).unwrap(), b"preset=3\n");
}

/// G-2: a start cut short, by a power cut or Mango's end, is put away by the next, half-written files with it, and
/// DLSS 5 is laid out again.
#[test]
fn a_start_cut_short_is_put_away() {
    let session = Session::with_dfc_7("cut-start");
    fs::write(session.game.join("eden.exe"), b"the emulator").unwrap();
    let before = listing(&session.game);
    let staged = session.start().unwrap();
    // As if it had stopped after a few files: the rest never came, and one was being copied
    let laid: Vec<String> = serde_json::from_slice::<StagedManifest>(&fs::read(session.game.join(MANIFEST_FILE)).unwrap()).unwrap().staged_files;
    for rel in laid.iter().skip(3) {
        fs::remove_file(session.game.join(rel)).unwrap();
    }
    let id = uuid::Uuid::new_v4();
    fs::write(session.game.join(format!("nvngx_dlssnr.mango-tmp-{}", id.simple())), b"half").unwrap();
    fs::write(session.game.join(format!(".ReShade.ini.tmp-{id}")), b"half").unwrap();
    fs::write(session.game.join("my notes.tmp-1"), b"the player's").unwrap();
    assert!(load_journal_map(&session.journal).contains_key(&staged.restore.engine_id));

    replay_pending_dlss5_cleanup_at(&session.journal);
    fs::remove_file(session.game.join("my notes.tmp-1")).expect("the player's own stays");
    assert_eq!(listing(&session.game), before);
    assert!(load_journal_map(&session.journal).is_empty());
    session.start().expect("not taken for another Deep Fried Chicken");
    assert!(session.end());
}

/// G-2: what is laid out is written down before the first file is: a layout that fails leaves neither files nor list.
#[test]
fn a_layout_that_fails_leaves_the_folder_as_it_was() {
    let session = Session::with_dfc_7("fails");
    fs::write(session.game.join("eden.exe"), b"the emulator").unwrap();
    // A file of the vault gone since it was read: copying it fails half-way
    let gone = session.vault.join("dfc/reshade-shaders/Shaders/DFC_NR.fx");
    let before = listing(&session.game);
    fs::remove_file(&gone).unwrap();
    fs::create_dir_all(session.vault.join("profiles")).unwrap();
    // The journal cannot be written: a folder has its name
    fs::create_dir_all(session.journal.join("x")).unwrap();
    session.start().unwrap_err();
    assert_eq!(listing(&session.game), before);
}

/// G-3: Mango, back after it ended before the emulator, leaves the files of the game being played alone.
#[cfg(windows)]
#[test]
fn a_game_still_played_keeps_its_files() {
    let session = Session::with_dfc_7("played");
    let here = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
    let of = |exe_dir: &Path| Dlss5SessionRestore { engine_id: "eden".into(), exe_dir: exe_dir.to_path_buf(), vault_dir: session.vault.clone() };
    note_in_journal(&session.journal, &of(&here)).unwrap();
    replay_pending_dlss5_cleanup_at(&session.journal);
    assert!(load_journal_map(&session.journal).contains_key("eden"), "this test runs from there");
    note_in_journal(&session.journal, &of(&session.game)).unwrap();
    replay_pending_dlss5_cleanup_at(&session.journal);
    assert!(load_journal_map(&session.journal).is_empty());
}

/// G-4: settings that could not be kept stay beside the emulator and on the list; those a power cut left garbled never
/// take the place of the last sound ones, nor are laid out.
#[test]
fn settings_are_never_lost_on_the_way() {
    let session = Session::with_dfc_7("kept");
    let cfg = session.game.join(DFC_CFG);
    session.start().unwrap();
    fs::write(&cfg, b"passes=2.0\n").unwrap();
    // A file where the profile's folder goes: as a full disk, it takes nothing
    fs::write(session.vault.join("profiles"), b"").unwrap();
    assert!(!session.end());
    assert_eq!(fs::read(&cfg).unwrap(), b"passes=2.0\n", "still there");
    fs::remove_file(session.vault.join("profiles")).unwrap();
    assert!(session.end() && !cfg.exists());
    assert_eq!(fs::read(session.profile(DFC_CFG)).unwrap(), b"passes=2.0\n");

    for garbled in [vec![0u8; 400], Vec::new()] {
        session.start().unwrap();
        fs::write(&cfg, garbled).unwrap();
        assert!(session.end());
        assert_eq!(fs::read(session.profile(DFC_CFG)).unwrap(), b"passes=2.0\n");
    }
    fs::write(session.profile(DFC_CFG), [0u8; 400]).unwrap();
    session.start().unwrap();
    assert!(fs::read_to_string(&cfg).unwrap().contains("config_schema=13"), "the one Deep Fried Chicken came with");
    assert!(session.end());
}

/// G-8: whether neural rendering is about to run is said, for the emulator's own frame generation to come back otherwise.
#[test]
fn a_start_says_when_neural_rendering_is_held_off() {
    let session = Session::with_dfc_7("held");
    let hold = || {
        fs::create_dir_all(session.vault.join("profiles/eden")).unwrap();
        fs::write(session.profile(DFC_CFG), b"vulkan_native_nr=0\n").unwrap();
    };
    hold();
    assert!(!session.start().unwrap().held_off, "lifted once");
    assert!(session.end());
    hold();
    assert!(session.start().unwrap().held_off);
    assert!(session.end());
}

/// G-12: files another emulator has loaded are not waited for one by one.
#[cfg(windows)]
#[test]
fn files_held_by_another_emulator_are_waited_for_once() {
    use std::os::windows::fs::OpenOptionsExt;
    let session = Session::with_dfc_7("waited");
    session.start().unwrap();
    let names = [DFC_ADDON, DFC_NVNGX, DFC_PRESENT, "DeepFriedChicken/nvngx_dlssnr.dll"];
    let held: Vec<fs::File> = names.iter().map(|rel| fs::OpenOptions::new().read(true).share_mode(1).open(session.game.join(rel)).unwrap()).collect();
    let started = std::time::Instant::now();
    assert!(!session.end());
    assert!(started.elapsed().as_secs_f64() < 5.0, "{:?}", started.elapsed());
    drop(held);
    assert!(session.end());
    assert!(listing(&session.game).is_empty(), "{:?}", listing(&session.game));
}
