//! What the vault makes of what the player brings, and of what happens to it: the findings of the fifth review.

use super::*;

/// A vault, a runtime folder and a folder to bring files in, all of a test's own.
struct Place {
    root: PathBuf,
    vault: PathBuf,
    rt: PathBuf,
    src: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mango-dlss5-{name}-{}", uuid::Uuid::new_v4()));
        let [vault, rt, src] = ["vault", "rt", "brought"].map(|dir| root.join(dir));
        fs::create_dir_all(&rt).unwrap();
        fs::create_dir_all(&src).unwrap();
        Self { root, vault, rt, src }
    }

    fn put(&self, rel: &str, data: &[u8]) -> PathBuf {
        let path = self.src.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }

    fn import(&self, source: &Path) -> Result<Dlss5ImportResult, String> {
        import_with(source, &self.vault, &self.rt, None, &[])
    }

    fn has(&self, rel: &str) -> bool {
        self.vault.join(rel).is_file()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A DFC from before 7.0, without its list, as a player has it in a folder.
fn put_old_dfc(place: &Place, dir: &str, version: [u16; 4]) {
    place.put(&format!("{dir}deep-fried-chicken.addon64"), &pe64_versioned(version));
    place.put(&format!("{dir}deep-fried-chicken.cfg"), b"passes=1.0\n");
    place.put(&format!("{dir}deep-fried-chicken-nvngx.dll"), &fake_pe64());
}

/// D-1: a file or two of Deep Fried Chicken, or an add-on alone, is laid over what the vault has of it. Nothing else of
/// it goes, and what the antivirus took out of what is brought stays as the vault has it.
#[test]
fn a_file_brought_alone_takes_nothing_away() {
    let place = Place::new("alone");
    dfc_release(&place.src, "7.0.1", "deep-fried-chicken-neural/dfc-neural-motion.onnx", "x");
    place.import(&place.src).unwrap();
    let newer = place.root.join("one").join("deep-fried-chicken.addon64");
    fs::create_dir_all(newer.parent().unwrap()).unwrap();
    fs::write(&newer, pe64_versioned([7, 0, 2, 0])).unwrap();
    let res = place.import(&newer).unwrap();
    assert_eq!(res.imported_files, ["deep-fried-chicken.addon64"]);
    for rel in ["dfc/deep-fried-chicken.cfg", "dfc/deep-fried-chicken-nvngx.dll", "dfc/DeepFriedChicken/LUTs/identity_33.cube", "dfc/dfc-payload.json"] {
        assert!(place.has(rel), "{rel}");
    }
    assert_eq!(fs::read(place.vault.join("dfc/deep-fried-chicken.addon64")).unwrap(), fs::read(&newer).unwrap());
    let altered = read_index(&place.vault).dfc.unwrap().altered;
    assert_eq!(altered, ["deep-fried-chicken-neural/dfc-neural-motion.onnx", "deep-fried-chicken.addon64"], "said, neither as released");
    // Its settings or its bridge alone are its own too
    for (name, data) in [("deep-fried-chicken.cfg", b"passes=2.0\n".to_vec()), ("deep-fried-chicken-nvngx.dll", fake_pe64())] {
        fs::write(place.root.join(name), data).unwrap();
        assert_eq!(place.import(&place.root.join(name)).unwrap().imported_files, [name]);
    }
    assert_eq!(fs::read(place.vault.join("dfc/deep-fried-chicken.cfg")).unwrap(), b"passes=2.0\n");
    assert!(place.has("dfc/deep-fried-chicken.addon64"));

    // The whole of it again, one file short: the vault has it as printed, it stays
    let again = place.root.join("again");
    dfc_release(&again, "7.0.1", "x", "deep-fried-chicken-neural/dfc-neural-helper64.exe");
    place.import(&again).unwrap();
    let dfc = read_index(&place.vault).dfc.unwrap();
    assert!(dfc.missing.is_empty() && dfc.altered.is_empty(), "{dfc:?}");

    // An add-on alone keeps what came with it
    place.put("feeder/dlss5-feed.addon64", &fake_pe64());
    place.put("feeder/host64/dlss5-feed-host64.exe", &fake_pe64());
    place.put("feeder/layer-x64/VkLayer_feed_vk.dll", &fake_pe64());
    place.import(&place.src.join("feeder")).unwrap();
    place.import(&place.src.join("feeder/dlss5-feed.addon64")).unwrap();
    assert!(place.has("addons/dlss5-feed/host64/dlss5-feed-host64.exe") && place.has("addons/dlss5-feed/layer-x64/VkLayer_feed_vk.dll"));
}

/// D-2: a Deep Fried Chicken without its list, laid in a folder with everything else, takes only what is its own: ReShade
/// and NVIDIA's DLLs beside it are seen, and the player's own things are left alone.
#[test]
fn a_folder_of_everything_gives_only_what_is_of_dlss_5() {
    let place = Place::new("flat");
    put_old_dfc(&place, "", [6, 5, 0, 0]);
    place.put("deep-fried-chicken-neural/model.onnx", b"model");
    for dll in ["nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        place.put(dll, &fake_pe64());
    }
    place.put("ReShade64.dll", &pe64_versioned([6, 8, 0, 0]));
    place.put("dlss5-feed.addon64", &fake_pe64());
    for own in ["photo.jpg", "user/keys/prod.keys", "user/nand/save.bin", "eden.exe", "notes.cfg"] {
        place.put(own, b"the player's own");
    }
    let status = import_with(&place.src, &place.vault, &place.rt, None, &["NVIDIA GeForce RTX 4090".into()]).unwrap().status;
    assert!(status.missing_components.is_empty(), "{:?}", status.missing_components);
    assert!(place.has("dfc/deep-fried-chicken-neural/model.onnx"));
    let held: Vec<String> = files_under(&place.vault).iter().map(|path| name_of(path)).collect();
    for own in ["photo.jpg", "prod.keys", "save.bin", "eden.exe", "notes.cfg"] {
        assert!(!held.iter().any(|name| name == own), "{own}");
    }
    // With its list, the DLL the player put in its own folder is seen too
    let place = Place::new("inside");
    let payload = dfc_release(&place.src, "7.0.1", "x", "x");
    fs::write(payload.join("64-bit/DeepFriedChicken/nvngx_dlssnr.dll"), fake_pe64()).unwrap();
    assert!(place.import(&place.src).unwrap().status.ngx_dlssnr.present);
}

/// D-4, I-2: a part that cannot be kept is told, the others are taken, and what the vault holds is written down all the
/// same: Deep Fried Chicken 7 does not ask for a feeder because a DLL could not be copied.
#[test]
fn a_part_that_cannot_be_kept_leaves_the_others() {
    let place = Place::new("part");
    dfc_release(&place.src, "7.0.1", "x", "x");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        place.put(dll, &fake_pe64());
    }
    // A folder under its name: the copy cannot take its place
    fs::create_dir_all(place.vault.join("ngx/nvngx_dlss.dll/x")).unwrap();
    let res = place.import(&place.src).unwrap();
    assert!(res.notes.iter().any(|note| note.starts_with("FILE_WRITE_FAILED|")), "{:?}", res.notes);
    let index = read_index(&place.vault);
    assert_eq!(index.dfc.unwrap().version.as_deref(), Some("7.0.1"));
    assert_eq!(missing_components_in(&place.vault, &place.rt, None), ["ngx_dlss"]);
    assert!(res.status.reshade.present && res.status.ngx_dlssnr.present);
}

/// D-5, D-16: each add-on is its own, by its name, however the player laid them out.
#[test]
fn every_addon_has_its_own_place_and_switch() {
    let place = Place::new("addons");
    let (pe64, pe32) = (fake_pe64(), fake_pe32());
    // One in another's folder, and one beside the Feeder
    place.put("DLSS5/renodx-dlss5.addon64", &pe64);
    place.put("DLSS5/dlss5-feed.addon64", &pe64);
    place.put("DLSS5/dlss5-feed-helper.addon64", &pe64);
    place.put("DLSS5/host64/dlss5-feed-host64.exe", &pe64);
    place.put("DLSS5/Other/my-own.addon64", &pe64);
    place.put("DLSS5/Other/my-own.ini", b"x=1\n");
    // Its two halves in folders of their own
    place.put("both/x64/two-halves.addon64", &pe64);
    place.put("both/x86/two-halves.addon32", &pe32);
    // As ReShade names one for any program
    place.put("plain.addon", &pe64);
    place.import(&place.src).unwrap();
    let mut addons = read_index(&place.vault).addons;
    addons.sort_by(|a, b| a.id.cmp(&b.id));
    let said: Vec<(&str, u8, usize)> = addons.iter().map(|a| (a.id.as_str(), a.bits, a.files.len())).collect();
    assert_eq!(said, [("dlss5-feed", 64, 2), ("my-own", 64, 1), ("plain", 64, 1), ("renodx-dlss5", 64, 1), ("two-halves", 64, 2)]);
    assert!(place.has("addons/dlss5-feed/host64/dlss5-feed-host64.exe") && !place.has("addons/renodx-dlss5/host64/dlss5-feed-host64.exe"));
    assert!(place.has("addons/my-own/my-own.ini") && !place.has("addons/renodx-dlss5/Other/my-own.addon64"));
    assert!(place.has("addons/two-halves/two-halves.addon64") && place.has("addons/two-halves/two-halves.addon32"));
}

/// D-6: the card and a start give the same answer. Back to a Deep Fried Chicken from before 7.0, its feeder is on again;
/// switched off by the player, both say so.
#[test]
fn the_card_says_what_a_start_will_find() {
    let place = Place::new("same");
    dfc_release(&place.src, "7.0.1", "x", "x");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll", "dlss5-feed.addon64"] {
        place.put(dll, &fake_pe64());
    }
    let both = || {
        let status = inspect_status_held(&place.vault, &place.rt, None);
        let at_start = missing_components_in(&place.vault, &place.rt, None);
        assert_eq!(status.missing_components, at_start);
        assert_eq!(status.ready, cfg!(windows) && at_start.is_empty());
        at_start
    };
    let feeder_on = || read_index(&place.vault).addons.iter().any(|a| a.id == FEEDER_ID && a.enabled);
    place.import(&place.src).unwrap();
    assert!(both().is_empty() && !feeder_on());

    let old = Place::new("before-7");
    put_old_dfc(&old, "", [6, 5, 0, 0]);
    place.import(&old.src).unwrap();
    assert!(both().is_empty() && feeder_on(), "it does nothing without it");
    set_addon_enabled_in(&place.vault, &place.rt, FEEDER_ID, false, None).unwrap();
    assert_eq!(both(), ["feeder_off"]);
}

/// D-7, I-4, G-7: what the vault says of Deep Fried Chicken is what is there now. One Mango 0.8.1 kept three files of
/// is said, to be brought again.
#[test]
fn deep_fried_chicken_is_told_by_its_files() {
    let place = Place::new("there");
    dfc_release(&place.src, "7.0.1", "x", "x");
    place.import(&place.src).unwrap();
    let status = || inspect_status_held(&place.vault, &place.rt, None);
    let whole = status();
    assert!(whole.dfc_missing.is_empty() && whole.dfc.file_count == 9, "{:?}", whole.dfc);
    fs::remove_file(place.vault.join("dfc/deep-fried-chicken-neural/dfc-neural-helper64.exe")).unwrap();
    assert_eq!(status().dfc_missing, ["deep-fried-chicken-neural/dfc-neural-helper64.exe"], "taken by an antivirus since");
    fs::remove_file(place.vault.join("dfc/deep-fried-chicken-nvngx.dll")).unwrap();
    let cut = status();
    assert!(!cut.dfc.present && cut.dfc_missing.contains(&"deep-fried-chicken-nvngx.dll".to_string()));
    place.import(&place.src).unwrap();
    fs::remove_file(place.vault.join("dfc").join(DFC_PRESENT)).unwrap();
    assert!(status().missing_components.contains(&"dfc_partial".to_string()), "it loads, and never runs");

    let old = Place::new("by-081");
    seed_complete_vault(&old.vault);
    fs::write(old.vault.join("dfc/deep-fried-chicken.addon64"), pe64_versioned([7, 0, 1, 0])).unwrap();
    let status = inspect_status_held(&old.vault, &old.rt, None);
    assert_eq!(status.dfc_missing, [DFC_PRESENT]);
    assert_eq!(status.missing_components, ["dfc_partial"]);
    assert_eq!(missing_components_in(&old.vault, &old.rt, None), ["dfc_partial"]);
}

/// D-8, I-13: a DLL the player puts in the vault by hand, or an earlier Mango did, is theirs: the one given from then on,
/// kept with the others.
#[cfg(windows)]
#[test]
fn a_dll_put_there_by_hand_is_the_players() {
    let place = Place::new("by-hand");
    let one = |text: &str| [fake_pe64(), text.as_bytes().to_vec()].concat();
    place.put("nvngx_dlssnr.dll", &one("the first"));
    let cards = ["NVIDIA GeForce RTX 4090".to_string()];
    import_with(&place.src, &place.vault, &place.rt, None, &cards).unwrap();
    let there = place.vault.join("ngx/nvngx_dlssnr.dll");
    for text in ["put there by hand, longer", "the first"] {
        fs::write(&there, one(text)).unwrap();
        for _ in 0..2 {
            inspect_status_with(&place.vault, &place.rt, &cards);
            assert_eq!(fs::read(&there).unwrap(), one(text), "{text}");
        }
        let kept = read_index(&place.vault).ngx;
        assert_eq!(kept.len(), 2, "each kept once");
        assert!(kept.iter().all(|n| place.has(&n.file)) && kept.iter().filter(|n| n.active).count() == 1);
    }
}

/// D-9: the last DLL brought is the one games get, a newer one or an older one to go back to. Of two brought together,
/// the latest.
#[test]
fn the_last_dll_brought_is_the_one_given() {
    let place = Place::new("last");
    let cards = ["NVIDIA GeForce RTX 4090".to_string()];
    let bring = |name: &str, version: [u16; 4]| {
        let dir = place.root.join(format!("{version:?}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), pe64_versioned(version)).unwrap();
        import_with(&dir, &place.vault, &place.rt, None, &cards).unwrap().status
    };
    let nr = |version| bring("nvngx_dlssnr.dll", version).ngx_dlssnr.version.unwrap();
    assert_eq!(nr([310, 9, 16, 0]), "310.9.16.0");
    assert_eq!(nr([310, 11, 0, 0]), "310.11.0.0", "one Deep Fried Chicken does not name");
    assert_eq!(nr([310, 8, 0, 0]), "310.8.0.0", "back to an older one");
    for (dir, version) in [("a", [310, 9, 0, 0]), ("b", [310, 4, 0, 0])] {
        place.put(&format!("{dir}/nvngx_dlss.dll"), &pe64_versioned(version));
    }
    assert_eq!(place.import(&place.src).unwrap().status.ngx_dlss.version.as_deref(), Some("310.9.0.0"));
}

/// D-10, D-13: in a folder, an archive that holds too much or nothing of DLSS 5 is left, one under a password or damaged
/// is told by its name, and the rest is taken.
#[test]
fn an_archive_that_does_not_open_does_not_stop_the_others() {
    let place = Place::new("archives");
    place.put("nvngx_dlss.dll", &fake_pe64());
    // A game: nothing of DLSS 5 by its names, never unpacked
    write_zip(&place.src.join("A game.zip"), &[("game/data.bin", &[0u8; 64])]);
    // More files than an import looks at
    let many: Vec<String> = (0..MAX_ZIP_ENTRIES + 1).map(|n| format!("{n}.fx")).collect();
    let entries: Vec<(&str, &[u8])> = many.iter().map(|name| (name.as_str(), b"x".as_slice())).collect();
    write_zip(&place.src.join("too many.zip"), &entries);
    // Under a password: the flag of its entry, in both its headers
    let sealed = place.src.join("Deep-Fried-Chicken.zip");
    write_zip(&sealed, &[("deep-fried-chicken.addon64", &fake_pe64())]);
    let mut bytes = fs::read(&sealed).unwrap();
    for (signature, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let at = bytes.windows(4).position(|w| w == signature).unwrap();
        bytes[at + flags] |= 1;
    }
    fs::write(&sealed, bytes).unwrap();
    place.put("dlss5 damaged.zip", b"PK\x03\x04 cut short");
    place.put("holidays.zip", b"PK\x03\x04 cut short too");
    let res = place.import(&place.src).unwrap();
    assert!(res.status.ngx_dlss.present);
    let mut notes = res.notes.clone();
    notes.sort();
    assert_eq!(notes, ["DLSS5_ARCHIVE_PASSWORD|Deep-Fried-Chicken.zip", "DLSS5_ARCHIVE_TOO_BIG|too many.zip", "DLSS5_ARCHIVE_UNREADABLE|dlss5 damaged.zip"]);
    assert!(!files_under(&place.vault).iter().any(|path| name_of(path) == "data.bin" || ext_of(path) == "fx"));
    // By itself, why
    assert_eq!(place.import(&sealed).unwrap_err(), "DLSS5_ARCHIVE_PASSWORD|Deep-Fried-Chicken.zip");
    assert_eq!(place.import(&place.src.join("holidays.zip")).unwrap_err(), "DLSS5_ARCHIVE_UNREADABLE|holidays.zip");
    assert_eq!(place.import(&place.src.join("A game.zip")).unwrap_err(), "DLSS5_NO_FILES_FOUND");
}

/// I-2: several files dropped together are one import: what one lacks another brings, and one refused does not keep the
/// others out.
#[test]
fn files_dropped_together_are_taken_together() {
    let place = Place::new("together");
    place.put("readme.txt", b"hello");
    place.put("nvngx_dlss.dll", &fake_pe64());
    place.put("ReShade64.dll", &fake_pe64());
    let paths = ["readme.txt", "nvngx_dlss.dll", "gone.dll", "ReShade64.dll"].map(|name| place.src.join(name));
    let res = import_all(&paths, &place.vault, &place.rt, None, None).unwrap();
    assert_eq!(res.imported_files, ["ReShade64.dll", "nvngx_dlss.dll"]);
}

/// D-12, I-7: an index that cannot be read costs nothing. Damaged, it is set aside and made again from the files, add-ons
/// and kept DLLs among them; held by another program, it is left as it is.
#[test]
fn a_lost_index_is_made_again_from_the_files() {
    let place = Place::new("lost");
    dfc_release(&place.src, "7.0.1", "x", "x");
    place.put("my-own.addon64", &fake_pe64());
    place.put("dlss5-feed.addon64", &fake_pe64());
    place.put("nvngx_dlssnr.dll", &fake_pe64());
    place.import(&place.src).unwrap();
    let other = [fake_pe64(), b"another".to_vec()].concat();
    fs::write(place.root.join("nvngx_dlssnr.dll"), &other).unwrap();
    place.import(&place.root.join("nvngx_dlssnr.dll")).unwrap();
    let path = place.vault.join(INDEX_FILE);
    fs::write(&path, b"{ \"format\": 2, \"addons\": [").unwrap();
    let again = settled_index(&place.vault);
    let mut addons: Vec<(String, bool)> = again.addons.iter().map(|a| (a.id.clone(), a.enabled)).collect();
    addons.sort();
    assert_eq!(addons, [("dlss5-feed".to_string(), false), ("my-own".to_string(), true)]);
    assert_eq!(again.ngx.len(), 2);
    assert_eq!(again.dfc.unwrap().version.as_deref(), Some("7.0.1"));
    assert!(place.has(DAMAGED_INDEX) && place.has(INDEX_FILE));
    assert_eq!(read_index(&place.vault).addons.len(), 2);

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let before = fs::read(&path).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert_eq!(settled_index(&place.vault).addons.len(), 2, "read from the files meanwhile");
        drop(held);
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

/// D-14, I-12: a Windows that does not say which cards there are is not a PC without an RTX.
#[test]
fn cards_nobody_named_are_not_no_card() {
    let place = Place::new("cards");
    dfc_release(&place.src, "7.0.1", "x", "x");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        place.put(dll, &fake_pe64());
    }
    let status = import_all(&[place.src.clone()], &place.vault, &place.rt, None, None).unwrap().status;
    assert!(!status.gpu_known && status.gpu.is_none() && status.missing_components.is_empty());
    assert!(status.dlssnr_fits);
    let status = inspect_status_with(&place.vault, &place.rt, &["AMD Radeon RX 7900 XTX".into()]);
    assert!(status.gpu_known && status.missing_components.contains(&"gpu".to_string()) == cfg!(windows));
}

/// D-15: of two Deep Fried Chickens, the latest, and the other is never taken for an add-on.
#[test]
fn the_latest_deep_fried_chicken_is_taken_and_the_other_left() {
    let place = Place::new("two");
    put_old_dfc(&place, "DFC 6.2/", [6, 2, 0, 0]);
    put_old_dfc(&place, "DFC 6.5/", [6, 5, 0, 0]);
    place.import(&place.src).unwrap();
    let index = read_index(&place.vault);
    assert_eq!(index.dfc.unwrap().version.as_deref(), Some("6.5.0.0"));
    assert!(index.addons.is_empty(), "{:?}", index.addons);
    // With its list, an older one brought beside it changes nothing
    dfc_release(&place.src.join("7"), "7.0.1", "x", "x");
    place.import(&place.src).unwrap();
    let index = read_index(&place.vault);
    assert_eq!(index.dfc.unwrap().version.as_deref(), Some("7.0.1"));
    assert!(index.addons.is_empty(), "{:?}", index.addons);
}

/// D-17: what an import cut short left goes at the next look, and the part it was replacing comes back.
#[test]
fn an_import_cut_short_is_tidied_up() {
    let place = Place::new("cut");
    dfc_release(&place.src, "7.0.1", "x", "x");
    place.put("my-own.addon64", &fake_pe64());
    place.import(&place.src).unwrap();
    // Cut between the old one set aside and the new one put in its place
    for part in ["dfc", "addons/my-own"] {
        let aside = place.vault.join(".old-0123").join(part);
        fs::create_dir_all(aside.parent().unwrap()).unwrap();
        fs::rename(place.vault.join(part), &aside).unwrap();
    }
    fs::create_dir_all(place.vault.join(".tmp-import-0123/in/0")).unwrap();
    fs::write(place.vault.join(".tmp-import-0123/in/0/big.bin"), b"gigabytes").unwrap();
    let status = inspect_status_held(&place.vault, &place.rt, None);
    assert!(status.dfc.present && place.has("addons/my-own/my-own.addon64"));
    let left: Vec<String> = fs::read_dir(&place.vault).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('.')).collect();
    assert!(left.is_empty(), "{left:?}");
}
