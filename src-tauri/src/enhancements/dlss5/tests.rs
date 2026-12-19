use super::brought::*;
use super::index::*;
use super::*;
use zip::write::SimpleFileOptions;

mod session;
mod vault;

fn fake_pe64() -> Vec<u8> {
    let mut buf = vec![0u8; 160];
    buf[0..2].copy_from_slice(b"MZ");
    buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");
    buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes()); // AMD64
    buf
}

fn fake_pe32() -> Vec<u8> {
    let mut buf = fake_pe64();
    buf[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes()); // x86
    buf
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let f = fs::File::create(path).unwrap();
    let mut zw = zip::ZipWriter::new(f);
    let opts = SimpleFileOptions::default();
    for (name, data) in entries {
        zw.start_file(*name, opts).unwrap();
        zw.write_all(data).unwrap();
    }
    zw.finish().unwrap();
}

fn write_sfx_exe(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip_bytes = Vec::new();
    {
        let cursor = std::io::Cursor::new(&mut zip_bytes);
        let mut zw = zip::ZipWriter::new(cursor);
        let opts = SimpleFileOptions::default();
        for (name, data) in entries {
            zw.start_file(*name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    let mut combined = fake_pe64();
    combined.extend_from_slice(&zip_bytes);
    fs::write(path, combined).unwrap();
}

fn seed_complete_vault(vault: &Path) {
    let pe = fake_pe64();
    fs::create_dir_all(vault.join("reshade")).unwrap();
    fs::create_dir_all(vault.join("dfc")).unwrap();
    fs::create_dir_all(vault.join("feeder")).unwrap();
    fs::create_dir_all(vault.join("shaders/Shaders")).unwrap();
    fs::create_dir_all(vault.join("ngx")).unwrap();
    fs::write(vault.join("reshade/ReShade64.dll"), &pe).unwrap();
    fs::write(vault.join("dfc/deep-fried-chicken.addon64"), &pe).unwrap();
    fs::write(vault.join("dfc/deep-fried-chicken.cfg"), b"default_cfg=1\n").unwrap();
    fs::write(vault.join("dfc/deep-fried-chicken-nvngx.dll"), &pe).unwrap();
    fs::write(vault.join("feeder/dlss5-feed.addon64"), &pe).unwrap();
    fs::write(vault.join("shaders/Shaders/lumenite_Kernel.fx"), b"// kernel").unwrap();
    fs::write(vault.join("ngx/nvngx_dlss.dll"), &pe).unwrap();
    fs::write(vault.join("ngx/nvngx_dlssnr.dll"), &pe).unwrap();
}

#[test]
fn validates_pe64_and_rejects_32bit_and_junk() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-pe-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let p64 = root.join("ok64.dll");
    let p32 = root.join("bad32.dll");
    let junk = root.join("junk.dll");
    fs::write(&p64, fake_pe64()).unwrap();
    fs::write(&p32, fake_pe32()).unwrap();
    fs::write(&junk, b"not a pe binary at all").unwrap();

    assert!(is_valid_pe64_file(&p64));
    assert!(!is_valid_pe64_file(&p32));
    assert!(!is_valid_pe64_file(&junk));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn imports_reshade_sfx_addon_and_rejects_normal_reshade_setup() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-sfx-{}", uuid::Uuid::new_v4()));
    let vault = root.join("vault");
    let rt = root.join("rt");
    fs::create_dir_all(&root).unwrap();

    let normal_exe = root.join("ReShade_Setup_6.8.0.exe");
    write_sfx_exe(&normal_exe, &[("ReShade64.dll", &fake_pe64())]);
    assert_eq!(
        import_from_path_into(&normal_exe, &vault, &rt).unwrap_err(),
        "DLSS5_RESHADE_NOT_ADDON"
    );

    let addon_exe = root.join("ReShade_Setup_6.8.0_Addon.exe");
    write_sfx_exe(
        &addon_exe,
        &[("ReShade32.dll", &fake_pe32()), ("ReShade64.dll", &fake_pe64())],
    );
    let res = import_from_path_into(&addon_exe, &vault, &rt).unwrap();
    assert_eq!(res.imported_files, vec!["ReShade64.dll".to_string()]);
    assert!(res.status.reshade.present);
    assert!(res.status.has_vault_files);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn feeder_shader_alone_does_not_mark_lumenite_present_and_has_vault_files_ignores_runtimes() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-fp-{}", uuid::Uuid::new_v4()));
    let vault = root.join("vault");
    let rt = root.join("rt");
    fs::create_dir_all(vault.join("shaders/Shaders")).unwrap();
    fs::create_dir_all(&rt).unwrap();

    fs::write(rt.join("nvngx_dlss.dll"), fake_pe64()).unwrap();
    let st_empty = inspect_status_in(&vault, &rt);
    assert!(st_empty.ngx_dlss.present, "fallback from runtimes/ works");
    assert!(!st_empty.has_vault_files, "has_vault_files must ignore runtimes/ fallback");

    fs::write(vault.join("shaders/Shaders/DLSS5_Feed.fx"), b"// feeder only").unwrap();
    let st_feed_only = inspect_status_in(&vault, &rt);
    assert!(!st_feed_only.shaders.present, "DLSS5_Feed.fx alone must not satisfy LumeniteFX");
    assert!(st_feed_only.has_vault_files);

    fs::write(vault.join("shaders/Shaders/lumenite_Kernel.fx"), b"// kernel").unwrap();
    assert!(inspect_status_in(&vault, &rt).shaders.present);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn imports_full_pack_folder_with_runtimes_fallback_and_blocks_zip_slip() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-pack-{}", uuid::Uuid::new_v4()));
    let vault = root.join("vault");
    let rt = root.join("rt");
    let src = root.join("incoming");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&src).unwrap();

    fs::write(rt.join("nvngx_dlss.dll"), fake_pe64()).unwrap();

    let pe = fake_pe64();
    write_sfx_exe(&src.join("ReShade_Setup_6.8.0_Addon.exe"), &[("ReShade64.dll", &pe)]);
    write_zip(
        &src.join("dfc.zip"),
        &[
            ("deep-fried-chicken.addon64", &pe),
            ("deep-fried-chicken.cfg", b"[DFC]\nEnabled=1\n"),
            ("deep-fried-chicken-nvngx.dll", &pe),
            ("../evil.dll", &pe),
        ],
    );
    write_zip(&src.join("feeder.zip"), &[("dlss5-feed.addon64", &pe)]);
    write_zip(
        &src.join("LumeniteFX-main.zip"),
        &[
            ("LumeniteFX-main/Shaders/lumenite_Kernel.fx", b"// shader"),
            ("LumeniteFX-main/Textures/noise.png", b"pngbytes"),
            ("LumeniteFX-main/Shaders/bad.exe", &pe),
        ],
    );
    fs::write(src.join("nvngx_dlssnr.dll"), &pe).unwrap();

    let res = import_with(&src, &vault, &rt, None, &["NVIDIA GeForce RTX 4090".to_string()]).unwrap();
    assert!(res.status.reshade.present);
    assert!(res.status.dfc.present);
    assert_eq!(res.status.dfc.file_count, 3);
    assert!(res.status.feeder.present);
    assert!(res.status.shaders.present);
    assert!(res.status.ngx_dlss.present);
    assert!(res.status.ngx_dlssnr.present);
    assert!(res.status.missing_components.is_empty());
    assert!(!vault.join("shaders/Shaders/bad.exe").exists());
    assert!(!root.join("evil.dll").exists());
    assert!(vault.join("shaders/Shaders/lumenite_Kernel.fx").is_file());
    assert!(vault.join("shaders/Textures/noise.png").is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn stages_preserves_presets_handles_concurrent_engines_and_blocks_manifest_traversal() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-stage-{}", uuid::Uuid::new_v4()));
    let vault = root.join("vault");
    let rt = root.join("rt");
    let eden_dir = root.join("eden");
    let dolphin_dir = root.join("dolphin");
    let journal = root.join("pending-dlss5-cleanup.json");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&eden_dir).unwrap();
    fs::create_dir_all(&dolphin_dir).unwrap();
    seed_complete_vault(&vault);

    // Pre-existing file inside Eden dir must never be overwritten or deleted
    fs::write(eden_dir.join("nvngx_dlss.dll"), b"own-emulator-dll").unwrap();

    let Staged { env: env_eden, restore: restore_eden, .. } =
        stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal, None).unwrap();
    let restore_dolphin = stage_for_launch_in(&vault, &rt, "dolphin", &dolphin_dir, &journal, None).unwrap().restore;
    assert!(eden_dir.join("dlss5-feed.addon64").is_file(), "a Deep Fried Chicken from before 7.0 gets its feeder");
    assert!(eden_dir.join("nvngx_dlssnr.dll").is_file() && !eden_dir.join("DeepFriedChicken").exists(), "and its DLL beside the exe");

    // Layer JSON uses Mango's isolated layer name & spec 1.1.0
    assert!(env_eden
        .get("VK_INSTANCE_LAYERS")
        .is_some_and(|v| v.contains(MANGO_LAYER_NAME)));
    assert_eq!(
        env_eden.get("DISABLE_VK_LAYER_reshade_1").map(String::as_str),
        Some("1")
    );
    let kept = env_eden.get("VK_LOADER_DISABLE_DYNAMIC_LIBRARY_UNLOADING").map(String::as_str);
    assert_eq!(kept, Some("1"), "ReShade is not unloaded under the emulator");
    let layer_json = fs::read_to_string(vault.join("layer/ReShade64.json")).unwrap();
    assert!(layer_json.contains("\"1.1.0\""));
    assert!(layer_json.contains(MANGO_LAYER_NAME));
    let reshade_ini = fs::read_to_string(eden_dir.join("ReShade.ini")).unwrap();
    assert!(reshade_ini.contains("PresetPath=.\\ReShadePreset.ini"));
    assert!(reshade_ini.contains("[OVERLAY]\r\nTutorialProgress=4"), "no tutorial banner over the game");
    assert_eq!(fs::read(eden_dir.join("nvngx_dlss.dll")).unwrap(), b"own-emulator-dll");

    // Both concurrent engines are tracked in the journal map
    let jmap = load_journal_map(&journal);
    assert!(jmap.contains_key("eden") && jmap.contains_key("dolphin"));

    // Simulate ReShade creating ReShadePreset.ini + user editing DFC config during session
    fs::write(eden_dir.join("deep-fried-chicken.cfg"), b"user_tuned=42\n").unwrap();
    fs::write(eden_dir.join("ReShadePreset.ini"), b"Techniques=lumenite_Kernel\n").unwrap();

    // Poison manifest engine_id & profile_files to confirm traversal is ignored on cleanup
    let mpath = eden_dir.join(MANIFEST_FILE);
    let mut poisoned: StagedManifest =
        serde_json::from_slice(&fs::read(&mpath).unwrap()).unwrap();
    poisoned.engine_id = "../../escaped".into();
    poisoned.profile_files.push("../outside.txt".into());
    fs::write(&mpath, serde_json::to_vec(&poisoned).unwrap()).unwrap();

    // Clean up ONLY Eden; Dolphin's journal entry & staged files must stay intact
    assert!(cleanup_exe_dir_in(&vault, &restore_eden.engine_id, &restore_eden.exe_dir));
    let mut after_eden = load_journal_map(&journal);
    after_eden.remove("eden");
    save_journal_map(&journal, &after_eden).unwrap();
    assert!(journal.exists());
    assert!(load_journal_map(&journal).contains_key("dolphin"));
    assert!(dolphin_dir.join("deep-fried-chicken.addon64").is_file());
    assert!(!vault.join("escaped").exists());

    // Pre-existing file survived, ReShadePreset.ini & DFC config were preserved & cleaned
    assert_eq!(fs::read(eden_dir.join("nvngx_dlss.dll")).unwrap(), b"own-emulator-dll");
    assert!(!eden_dir.join("ReShadePreset.ini").exists());
    assert!(vault.join("profiles/eden/ReShadePreset.ini").is_file());

    // Next Eden launch restores BOTH DFC config and ReShadePreset.ini, DFC's frame generation kept off
    let _ = stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal, None).unwrap();
    assert_eq!(
        fs::read_to_string(eden_dir.join("deep-fried-chicken.cfg")).unwrap(),
        "user_tuned=42\nexperimental_fg2x_enabled=0\n"
    );
    assert_eq!(
        fs::read_to_string(eden_dir.join("ReShadePreset.ini")).unwrap(),
        "Techniques=lumenite_Kernel\n"
    );

    // Full crash-recovery replay cleans BOTH Eden and Dolphin and removes the journal
    replay_pending_dlss5_cleanup_at(&journal);
    assert!(!journal.exists());
    assert!(!eden_dir.join(MANIFEST_FILE).exists());
    assert!(!dolphin_dir.join(MANIFEST_FILE).exists());
    let _ = restore_dolphin;
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_incomplete_vault_and_honors_existing_vk_layer_path() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-inc-{}", uuid::Uuid::new_v4()));
    let vault = root.join("vault");
    let rt = root.join("rt");
    let exe_dir = root.join("cemu");
    let journal = root.join("journal.json");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&exe_dir).unwrap();

    assert_eq!(
        stage_for_launch_in(&vault, &rt, "cemu", &exe_dir, &journal, None).unwrap_err(),
        "DLSS5_INCOMPLETE"
    );

    // When VK_LAYER_PATH is already set (e.g. Vulkan SDK), merge into VK_LAYER_PATH (not VK_ADD_LAYER_PATH)
    let mango_layer = [(r"C:\Mango\dlss5\layer".to_string(), MANGO_LAYER_NAME.to_string())];
    let with_vk_path = build_vulkan_layer_env(
        &mango_layer,
        Some(r"C:\VulkanSDK\Bin".into()),
        None,
        Some("VK_LAYER_OBS_HOOK".into()),
    );
    assert_eq!(
        with_vk_path.get("VK_LAYER_PATH").map(String::as_str),
        Some(r"C:\VulkanSDK\Bin;C:\Mango\dlss5\layer")
    );
    assert!(!with_vk_path.contains_key("VK_ADD_LAYER_PATH"));
    assert_eq!(
        with_vk_path.get("VK_INSTANCE_LAYERS").map(String::as_str),
        Some("VK_LAYER_OBS_HOOK;VK_LAYER_MANGO_reshade")
    );

    // Otherwise use VK_ADD_LAYER_PATH
    let default_env = build_vulkan_layer_env(&mango_layer, None, None, None);
    assert_eq!(
        default_env.get("VK_ADD_LAYER_PATH").map(String::as_str),
        Some(r"C:\Mango\dlss5\layer")
    );
    assert!(!default_env.contains_key("VK_LAYER_PATH"));
    let _ = fs::remove_dir_all(&root);
}

// A Windows path: DLSS 5 is for Windows alone
#[cfg(windows)]
#[test]
fn rposition_maps_nested_textures_under_parent_shaders_folder_cleanly() {
    let p = Path::new(r"C:\Games\Shaders\LumeniteFX\Textures\lut.png");
    assert_eq!(super::plan::shader_rel(p), Some(PathBuf::from("Textures/lut.png")));
}

#[test]
fn strips_windows_verbatim_prefixes_cleanly() {
    assert_eq!(
        strip_windows_verbatim(Path::new(r"\\?\C:\Users\Mango\dlss5\layer")),
        r"C:\Users\Mango\dlss5\layer"
    );
    assert_eq!(
        strip_windows_verbatim(Path::new(r"\\?\UNC\server\share\dlss5")),
        r"\\server\share\dlss5"
    );
}

/// A Deep Fried Chicken package as its release lays it out: the manifest with each file's print, its 64-bit and
/// 32-bit halves, and its installer beside them.
fn dfc_release(root: &Path, version: &str, altered: &str, left_out: &str) -> PathBuf {
    let payload = root.join("DFC").join("payload");
    let pe = fake_pe64();
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("deep-fried-chicken.addon64", pe.clone()),
        ("deep-fried-chicken.cfg", b"config_schema=13\nexperimental_fg2x_enabled=0\n".to_vec()),
        ("deep-fried-chicken-nvngx.dll", pe.clone()),
        ("deep-fried-chicken-present-support.dll", pe.clone()),
        ("deep-fried-chicken-neural/dfc-neural-motion.onnx", b"onnx model".to_vec()),
        ("deep-fried-chicken-neural/dfc-neural-helper64.exe", pe.clone()),
        ("DeepFriedChicken/LUTs/identity_33.cube", b"LUT_3D_SIZE 33".to_vec()),
        ("reshade-shaders/Shaders/DFC_NR.fx", b"// NR".to_vec()),
        ("reshade-shaders/Shaders/DFC_OutputState.addonfx", b"// state".to_vec()),
    ];
    let mut listed = serde_json::Map::new();
    for half in ["64-bit", "32-bit"] {
        for (rel, data) in &files {
            let path = payload.join(half).join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, data).unwrap();
            let print = crate::emulation::engine::sha256_file(&path).unwrap().to_ascii_uppercase();
            listed.insert(format!("{half}/{rel}"), serde_json::Value::String(print));
        }
    }
    fs::write(payload.join("32-bit").join("deep-fried-chicken.addon32"), fake_pe32()).unwrap();
    fs::write(payload.join("64-bit").join(altered), b"not what was released").unwrap();
    let _ = fs::remove_file(payload.join("64-bit").join(left_out));
    fs::write(root.join("DFC").join("DFC-Installer.exe"), fake_pe64()).unwrap();
    let manifest = serde_json::json!({ "format": 1, "product": "Deep Fried Chicken", "version": version, "files": listed });
    fs::write(payload.join("dfc-payload.json"), serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    payload
}

/// Deep Fried Chicken 7 is taken by its own list of files: every 64-bit one, folders and all, each checked against
/// its print. A file that is not as released, or not there, is said, never refused; its 32-bit half and its
/// installer are its own, never taken for other add-ons.
#[test]
fn imports_dfc_by_its_own_list_of_files() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-dfc7-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src) = (root.join("vault"), root.join("rt"), root.join("brought"));
    fs::create_dir_all(&rt).unwrap();
    dfc_release(&src, "7.0.1", "deep-fried-chicken-present-support.dll", "DeepFriedChicken/LUTs/identity_33.cube");

    let res = import_with(&src, &vault, &rt, None, &[]).unwrap();
    let dfc = vault.join("dfc");
    for rel in [
        "deep-fried-chicken.addon64",
        "deep-fried-chicken-nvngx.dll",
        "deep-fried-chicken-neural/dfc-neural-motion.onnx",
        "deep-fried-chicken-neural/dfc-neural-helper64.exe",
        "reshade-shaders/Shaders/DFC_NR.fx",
        "reshade-shaders/Shaders/DFC_OutputState.addonfx",
        "dfc-payload.json",
    ] {
        assert!(dfc.join(rel).is_file(), "{rel}");
    }
    assert!(!dfc.join("deep-fried-chicken.addon32").exists(), "its 32-bit half stays out");
    let index = read_index(&vault);
    let kept = index.dfc.unwrap();
    assert_eq!(kept.version.as_deref(), Some("7.0.1"));
    assert!(kept.manifest);
    assert_eq!(kept.altered, vec!["deep-fried-chicken-present-support.dll".to_string()]);
    assert_eq!(kept.missing, vec!["DeepFriedChicken/LUTs/identity_33.cube".to_string()]);
    assert!(index.addons.is_empty(), "no add-on taken from DFC's own folder: {:?}", index.addons);
    assert!(res.status.dfc.present);
    assert!(res.notes.is_empty());

    // A later release brought again takes the place of the one before, whole
    let src2 = root.join("brought2");
    dfc_release(&src2, "7.1.0", "deep-fried-chicken.cfg", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    fs::write(dfc.join("of-the-one-before.bin"), b"old").unwrap();
    import_with(&src2, &vault, &rt, None, &[]).unwrap();
    assert_eq!(read_index(&vault).dfc.unwrap().version.as_deref(), Some("7.1.0"));
    assert!(!dfc.join("of-the-one-before.bin").exists(), "nothing left from the one before");
    assert!(dfc.join("deep-fried-chicken-neural/dfc-neural-motion.onnx").is_file(), "not brought, but there as the new list prints it");
    let _ = fs::remove_dir_all(&root);
}

/// Any add-on is kept with what comes with it in its folder (its settings, its host, its Vulkan layer, its
/// shaders), never refused. With DFC 7, which works alone, a feeder or a neural tool starts switched off; one
/// brought again keeps its switch.
#[test]
fn addons_come_with_what_is_beside_them_and_dfc_7_switches_feeders_off() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-addons-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src) = (root.join("vault"), root.join("rt"), root.join("brought"));
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&src).unwrap();
    let pe = fake_pe64();
    write_zip(
        &src.join("DLSS5-Feeder-2.0.0.zip"),
        &[
            ("READ-ME-FIRST.txt", b"read me"),
            ("dlss5-feed.addon64", &pe),
            ("dlss5-feed-helper.addon64", &pe),
            ("dlss5-feed.addon32", &fake_pe32()),
            ("host64/dlss5-feed-host64.exe", &pe),
            ("layer-x64/VkLayer_feed_vk.dll", &pe),
            ("layer-x64/VkLayer_feed_vk.json", b"{}"),
            ("reshade-shaders/Shaders/DLSS5_Feed.fx", b"// feed"),
        ],
    );
    write_zip(&src.join("Dlss5 For Rtx 40.zip"), &[("renodx-dlss5.addon64", &pe)]);
    write_zip(&src.join("my-own.zip"), &[("my-own.addon64", &pe), ("my-own.cfg", b"x=1\n")]);

    // Before DFC 7: as they come, switched on
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    let feeder = vault.join("addons").join("dlss5-feed");
    for rel in ["dlss5-feed.addon64", "dlss5-feed-helper.addon64", "dlss5-feed.addon32", "host64/dlss5-feed-host64.exe", "layer-x64/VkLayer_feed_vk.dll", "reshade-shaders/Shaders/DLSS5_Feed.fx"] {
        assert!(feeder.join(rel).is_file(), "{rel}");
    }
    assert!(!feeder.join("READ-ME-FIRST.txt").exists(), "what is not the add-on's stays out");
    assert!(vault.join("addons/renodx-dlss5/renodx-dlss5.addon64").is_file());
    assert!(vault.join("addons/my-own/my-own.cfg").is_file());
    let by_id = |id: &str| read_index(&vault).addons.into_iter().find(|a| a.id == id).unwrap();
    assert_eq!((by_id("dlss5-feed").kind.as_str(), by_id("dlss5-feed").bits, by_id("dlss5-feed").enabled), ("feeder", 64, true));
    assert_eq!((by_id("renodx-dlss5").kind.as_str(), by_id("renodx-dlss5").enabled), ("neural", true));
    // The Feeder is where the vault looks for it
    assert!(feeder_dir(&vault).join(FEEDER_ADDON).is_file());

    // DFC 7 comes: the feeder and the neural tool are switched off, the other add-on stays on
    let src2 = root.join("dfc");
    dfc_release(&src2, "7.0.1", "deep-fried-chicken.cfg", "x");
    import_with(&src2, &vault, &rt, None, &[]).unwrap();
    assert!(!by_id("dlss5-feed").enabled && !by_id("renodx-dlss5").enabled && by_id("my-own").enabled);
    // Brought again, it keeps the switch it has
    import_with(&src.join("Dlss5 For Rtx 40.zip"), &vault, &rt, None, &[]).unwrap();
    assert!(!by_id("renodx-dlss5").enabled);
    let _ = fs::remove_dir_all(&root);
}

/// Every NVIDIA DLL brought is kept: the last one is the one a game gets, the one before stays beside it.
#[test]
fn every_nvidia_dll_brought_is_kept_and_the_last_one_is_given() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-ngx-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(root.join("a")).unwrap();
    fs::create_dir_all(root.join("b")).unwrap();
    fs::create_dir_all(&rt).unwrap();
    let (mut first, mut second) = (fake_pe64(), fake_pe64());
    first.extend_from_slice(b"NVIDIA's own");
    second.extend_from_slice(b"for RTX 20, 30 and 40");
    fs::write(root.join("a").join("nvngx_dlssnr.dll"), &first).unwrap();
    fs::write(root.join("b").join("NVNGX_DLSSNR.DLL"), &second).unwrap();

    import_with(&root.join("a").join("nvngx_dlssnr.dll"), &vault, &rt, None, &[]).unwrap();
    import_with(&root.join("b"), &vault, &rt, None, &[]).unwrap();
    assert_eq!(fs::read(vault.join("ngx").join("nvngx_dlssnr.dll")).unwrap(), second);
    let kept: Vec<NgxKept> = read_index(&vault).ngx.into_iter().filter(|n| n.name == "nvngx_dlssnr.dll").collect();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept.iter().filter(|n| n.active).count(), 1);
    for n in &kept {
        assert!(vault.join(&n.file).is_file(), "{}", n.file);
        assert_eq!(n.nvidia_signed, Some(false));
    }
    let _ = fs::remove_dir_all(&root);
}

fn write_7z(path: &Path, files: &[(&str, &[u8])]) {
    let mut archive = sevenz_rust2::ArchiveWriter::create(path).unwrap();
    for (name, data) in files {
        archive.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(*data)).unwrap();
    }
    archive.finish().unwrap();
}

/// A `.7z` is taken in like a `.zip`; what cannot be opened is said: an archive under a password (unless what it
/// holds came another way), a `.rar` without 7-Zip on the PC, ReShade without its add-on support.
#[test]
fn a_7z_is_taken_in_and_what_cannot_be_opened_is_said() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-7z-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&root).unwrap();
    write_7z(&root.join("pack.7z"), &[("Pack/Shaders/kernel.fx", b"// kernel"), ("Pack/nvngx_dlss.dll", &fake_pe64())]);
    let res = import_with(&root.join("pack.7z"), &vault, &rt, None, &[]).unwrap();
    assert!(vault.join("shaders/Shaders/kernel.fx").is_file());
    assert!(res.status.ngx_dlss.present);

    // A .rar without 7-Zip
    fs::write(root.join("mod.rar"), b"Rar!\x1a\x07\x01\x00").unwrap();
    assert_eq!(import_with(&root.join("mod.rar"), &vault, &rt, None, &[]).unwrap_err(), "DLSS5_RAR_NEEDS_7ZIP|mod.rar");

    // What the player is told
    let sealed = Unopened { sealed: vec!["Deep-Fried-Chicken-v7.0.1.7z".into(), "other.7z".into()], ..Default::default() };
    assert_eq!(notes_of(&sealed, true), vec!["DLSS5_ARCHIVE_PASSWORD|other.7z".to_string()], "DFC came out of its own copy");
    assert_eq!(notes_of(&sealed, false).len(), 2);
    assert_eq!(nothing_taken(&sealed), "DLSS5_ARCHIVE_PASSWORD|Deep-Fried-Chicken-v7.0.1.7z");
    assert_eq!(nothing_taken(&Unopened { plain_reshade: true, ..Default::default() }), "DLSS5_RESHADE_NOT_ADDON");
    assert_eq!(nothing_taken(&Unopened::default()), "DLSS5_NO_FILES_FOUND");
    assert!(is_sealed(&sevenz_rust2::Error::PasswordRequired));
    assert!(is_sealed(&sevenz_rust2::Error::UnsupportedCompressionMethod("AES256SHA256".into())));
    assert!(!is_sealed(&sevenz_rust2::Error::UnsupportedCompressionMethod("PPMD".into())));
    let _ = fs::remove_dir_all(&root);
}

/// A vault an earlier Mango made is set out again once: the Feeder among the add-ons, with its settings, and where that
/// Mango looks for it still (D-8), each NVIDIA DLL with its kept copy, and the index written. Emptying the vault keeps the player's settings.
#[test]
fn an_old_vault_is_set_out_again_once_and_emptying_it_keeps_the_settings() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-old-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(&rt).unwrap();
    seed_complete_vault(&vault);
    fs::write(vault.join("feeder").join(FEEDER_CFG), b"preset=0\n").unwrap();
    fs::create_dir_all(vault.join("profiles/eden")).unwrap();
    fs::write(vault.join("profiles/eden/ReShade.ini"), b"[GENERAL]\n").unwrap();

    let set_out = settled_index(&vault);
    assert!(set_out.ngx.iter().all(|n| n.nvidia_signed.is_none()), "no signature asked of Windows to set it out");
    let status = inspect_status_with(&vault, &rt, &[]);
    assert!(status.feeder.present, "found among the add-ons");
    assert!(status.feeder_needed, "beside a DFC from before 7");
    assert!(vault.join("feeder/dlss5-feed.addon64").is_file(), "gone back to, the earlier Mango starts no game without it");
    assert!(vault.join("addons/dlss5-feed/dlss5-feed.cfg").is_file(), "with its settings");
    let index = read_index(&vault);
    assert_eq!(index.format, 2);
    assert_eq!(index.addons.len(), 1);
    assert!(index.addons[0].enabled, "beside a DFC from before 7");
    assert_eq!(index.ngx.len(), 2);
    assert!(index.ngx.iter().all(|n| n.active && n.nvidia_signed == cfg!(windows).then_some(false) && vault.join(&n.file).is_file()), "asked of Windows once, by the status");
    assert!(!index.dfc.as_ref().unwrap().manifest);
    // Once: read again, nothing moves
    assert_eq!(settled_index(&vault), index);

    clear_vault_in(&vault, &rt, Some(&[])).unwrap();
    for gone in ["addons", "dfc", "ngx", "reshade", "shaders"] {
        assert!(!vault.join(gone).exists(), "{gone}");
    }
    assert!(vault.join("profiles/eden/ReShade.ini").is_file());
    let _ = fs::remove_dir_all(&root);
}

/// The player's own DLSS 5 files, as they keep them (`MANGO_DLSS5_FILES`, a folder): taken into a vault of its own,
/// never run. Their 7-Zip opens the `.rar` archives.
///   MANGO_DLSS5_FILES=<folder> cargo test --lib -- --ignored --nocapture live_dlss5
#[test]
#[ignore]
fn live_dlss5_the_players_own_files() {
    let Some(folder) = std::env::var_os("MANGO_DLSS5_FILES").map(PathBuf::from) else {
        return;
    };
    let root = std::env::temp_dir().join(format!("mango-dlss5-live-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(&rt).unwrap();
    let started = std::time::Instant::now();
    let res = import_from_path_into(&folder, &vault, &rt).unwrap();
    println!("import: {:.1} s, {} files named, notes {:?}", started.elapsed().as_secs_f64(), res.imported_files.len(), res.notes);
    let index = read_index(&vault);
    let dfc = index.dfc.clone().unwrap();
    println!("DFC {:?}: {} files, manifest {}, altered {:?}, missing {:?}", dfc.version, dfc.files, dfc.manifest, dfc.altered, dfc.missing);
    println!("ReShade {:?}", index.reshade.as_ref().and_then(|r| r.version.clone()));
    for n in &index.ngx {
        println!("NGX {} {:?} signed {:?} active {} ({})", n.name, n.version, n.nvidia_signed, n.active, &n.sha256[..12]);
    }
    for a in &index.addons {
        println!("add-on {} ({}, {} bits) on {}: {:?}", a.id, a.kind, a.bits, a.enabled, a.files);
    }
    let status = &res.status;
    println!(
        "card {:?} (RTX 50: {}): nvngx_dlssnr {:?} signed {:?}, fits {}, known to DFC {}; missing {:?}, ready {}",
        status.gpu,
        status.gpu_rtx50,
        status.ngx_dlssnr.version,
        status.ngx_dlssnr.nvidia_signed,
        status.dlssnr_fits,
        status.dlssnr_known,
        status.missing_components,
        status.ready
    );
    if status.gpu.is_some() {
        assert!(status.dlssnr_fits, "the DLL given fits this card");
    }
    assert!(dfc.manifest && dfc.altered.is_empty() && dfc.missing.is_empty(), "{dfc:?}");
    assert!(index.reshade.is_some());
    assert!(res.notes.is_empty(), "the sealed DFC beside its own copy says nothing: {:?}", res.notes);

    // Each archive of the folder alone, in a vault of its own: what it gives, or why nothing
    let archives: Vec<PathBuf> = WalkDir::new(&folder)
        .max_depth(2)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .filter(|p| {
            let name = p.to_string_lossy().to_ascii_lowercase();
            [".zip", ".7z", ".rar", ".exe"].iter().any(|ext| name.ends_with(ext)) && !name.contains("installer")
        })
        .collect();
    for (i, archive) in archives.iter().enumerate() {
        let alone = root.join(format!("alone-{i}"));
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        match import_from_path_into(archive, &alone, &rt) {
            Ok(res) => {
                let index = read_index(&alone);
                println!(
                    "{name}: {} files named, DFC {:?}, ReShade {:?}, NGX {:?}, add-ons {:?}, notes {:?}",
                    res.imported_files.len(),
                    index.dfc.as_ref().and_then(|d| d.version.clone()),
                    index.reshade.as_ref().and_then(|r| r.version.clone()),
                    index.ngx.iter().map(|n| format!("{} {}", n.name, if n.nvidia_signed == Some(false) { "modified" } else { "NVIDIA" })).collect::<Vec<_>>(),
                    index.addons.iter().map(|a| a.id.clone()).collect::<Vec<_>>(),
                    res.notes
                );
                assert!(!res.imported_files.is_empty(), "{name}");
            }
            Err(code) => {
                println!("{name}: {code}");
                assert!(code.starts_with("DLSS5_ARCHIVE_PASSWORD|"), "{name}: only DFC's sealed archive gives nothing");
            }
        }
    }

    // Laid out beside a copy of each emulator named (MANGO_DLSS5_EMULATORS, folders apart by ';'), each file
    // checked against DFC's own list, then taken away: the folder as it was. Nothing is run.
    let emulators = std::env::var("MANGO_DLSS5_EMULATORS").unwrap_or_default();
    let cards = crate::diagnostics::gpu_names();
    for source in emulators.split(';').map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from) {
        let engine = source.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        let copy = root.join("emulators").join(&engine);
        for file in WalkDir::new(&source).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()) {
            let to = copy.join(file.path().strip_prefix(&source).unwrap());
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(file.path(), &to).unwrap();
        }
        let before = prints(&copy);
        let started = std::time::Instant::now();
        let staged = stage_for_launch_in(&vault, &rt, &engine, &copy, &root.join("journal.json"), cards.as_deref()).unwrap();
        println!("{engine}: laid out in {:.1} s, note {:?}, layers {}", started.elapsed().as_secs_f64(), staged.note, staged.env["VK_INSTANCE_LAYERS"]);
        let list = read_dfc_manifest(&vault.join("dfc").join(DFC_MANIFEST)).unwrap();
        let mut checked = 0;
        for (rel, print) in &list.files {
            if let Some(rel) = rel.strip_prefix("64-bit/") {
                let got = crate::emulation::engine::sha256_file(&copy.join(rel)).unwrap();
                assert!(got.eq_ignore_ascii_case(print), "{engine}: {rel}");
                checked += 1;
            }
        }
        assert_eq!(fs::read(copy.join("DeepFriedChicken/nvngx_dlssnr.dll")).unwrap(), fs::read(vault.join("ngx/nvngx_dlssnr.dll")).unwrap());
        let own_dlss = source.join("nvngx_dlss.dll").exists();
        assert_eq!(copy.join("nvngx_dlss.dll").exists(), own_dlss || engine != "lichii", "{engine}: NVIDIA's upscaler");
        for frame_gen in ["nvngx_dlssg.dll", "nvngx_dlssd.dll"] {
            assert_eq!(copy.join(frame_gen).exists(), source.join(frame_gen).exists(), "{engine}: {frame_gen}");
        }
        assert!(cleanup_exe_dir_in(&vault, &engine, &copy));
        let after = prints(&copy);
        assert!(after == before, "{engine}: not as it was, {} entries before, {} after", before.len(), after.len());
        println!("{engine}: {checked} files of DFC's list checked, the folder as it was ({} entries)", after.len());
    }
    let _ = fs::remove_dir_all(&root);
}

/// Every file and folder under `dir`, each file by its size and print.
fn prints(dir: &Path) -> Vec<(String, Option<String>)> {
    let mut all: Vec<_> = WalkDir::new(dir)
        .min_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .map(|e| {
            let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            (rel, e.file_type().is_file().then(|| crate::emulation::engine::sha256_file(e.path()).unwrap()))
        })
        .collect();
    all.sort();
    all
}

/// ReShade's installer is signed: its signature comes after its zip, which the strict count refuses. Its DLL is
/// taken all the same; the count stays bounded.
#[test]
fn a_signed_reshade_installer_gives_its_dll() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-signed-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(&rt).unwrap();
    let setup = root.join("ReShade_Setup_6.8.0_Addon (2).exe");
    write_sfx_exe(&setup, &[("ReShade32.dll", &fake_pe32()), ("ReShade64.dll", &fake_pe64()), ("ReShade64.json", b"{}")]);
    let mut signed = fs::read(&setup).unwrap();
    signed.extend_from_slice(&[0x30u8; 7965]);
    fs::write(&setup, &signed).unwrap();
    let res = import_with(&setup, &vault, &rt, None, &[]).unwrap();
    assert_eq!(res.imported_files, vec!["ReShade64.dll".to_string()]);
    assert!(res.status.reshade.present);
    let mut file = fs::File::open(&setup).unwrap();
    assert_eq!(count_before_signature(&mut file).unwrap(), 3);
    let _ = fs::remove_dir_all(&root);
}

/// A 64-bit DLL whose resources give `version`, as Windows reads a file's version.
fn pe64_versioned(version: [u16; 4]) -> Vec<u8> {
    let mut buf = vec![0u8; 0x100 + 96];
    buf[0..2].copy_from_slice(b"MZ");
    buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    buf[0x80..0x84].copy_from_slice(b"PE\0\0");
    buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    buf[0x86..0x88].copy_from_slice(&1u16.to_le_bytes()); // one section, no optional header
    let section = 0x98;
    buf[section..section + 5].copy_from_slice(b".rsrc");
    buf[section + 16..section + 20].copy_from_slice(&96u32.to_le_bytes());
    buf[section + 20..section + 24].copy_from_slice(&0x100u32.to_le_bytes());
    let key: Vec<u8> = "VS_VERSION_INFO\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    buf[0x100..0x120].copy_from_slice(&key);
    buf[0x120..0x124].copy_from_slice(&[0xBD, 0x04, 0xEF, 0xFE]);
    buf[0x124..0x128].copy_from_slice(&[0x00, 0x00, 0x01, 0x00]);
    let [major, minor, build, rev] = version.map(u32::from);
    buf[0x128..0x12C].copy_from_slice(&((major << 16) | minor).to_le_bytes());
    buf[0x12C..0x130].copy_from_slice(&((build << 16) | rev).to_le_bytes());
    buf
}

/// The cards as Windows names them: an RTX 50 by its number or by Blackwell, a workstation RTX numbered like one
/// never taken for it, a Radeon beside an RTX never chosen.
#[test]
fn graphics_cards_are_told_apart_by_their_names() {
    for (name, class) in [
        ("NVIDIA GeForce RTX 5090", Rtx::Fifty),
        ("NVIDIA GeForce RTX 5070 Ti Laptop GPU", Rtx::Fifty),
        ("NVIDIA GeForce RTX 5060", Rtx::Fifty),
        ("NVIDIA RTX PRO 6000 Blackwell Workstation Edition", Rtx::Fifty),
        ("NVIDIA GeForce RTX 4090", Rtx::Older),
        ("NVIDIA GeForce RTX 3080 Laptop GPU", Rtx::Older),
        ("NVIDIA GeForce RTX 2060 SUPER", Rtx::Older),
        ("NVIDIA RTX 5000 Ada Generation", Rtx::Older),
        ("Quadro RTX 5000", Rtx::Older),
        ("NVIDIA RTX A6000", Rtx::Older),
        ("NVIDIA TITAN RTX", Rtx::Older),
        ("NVIDIA GeForce GTX 1080 Ti", Rtx::None),
        ("AMD Radeon RX 7900 XTX", Rtx::None),
        ("AMD Radeon(TM) Graphics", Rtx::None),
        ("Microsoft Basic Render Driver", Rtx::None),
    ] {
        assert_eq!(rtx_class(name), class, "{name}");
    }
    let cards = ["AMD Radeon(TM) Graphics".to_string(), "NVIDIA GeForce RTX 4090".to_string()];
    assert_eq!(best_rtx(&cards), (Rtx::Older, Some("NVIDIA GeForce RTX 4090".to_string())));
    assert_eq!(best_rtx(&cards[..1]), (Rtx::None, None));
}

/// NVIDIA's own neural rendering DLL runs on an RTX 50 alone: there it comes first, on an older RTX only a modified
/// one is given. Then a version Deep Fried Chicken works with, then the latest, then the last one brought.
#[test]
fn the_neural_rendering_dll_is_chosen_for_the_card() {
    let kept = |file: &str, version: &str, signed: Option<bool>| NgxKept {
        name: "nvngx_dlssnr.dll".into(),
        file: file.into(),
        version: Some(version.into()),
        sha256: file.into(),
        nvidia_signed: signed,
        ..NgxKept::default()
    };
    let chosen = |all: &[NgxKept], rtx| chosen_dlssnr(all, rtx).map(|n| n.file.clone());
    let nvidia = kept("nvidia", "310.8.0.0", Some(true));
    let modified = kept("modified", "310.8.0.0", Some(false));
    let not_asked = kept("not-asked", "310.9.16.0", None);
    let upscaler = NgxKept { name: "nvngx_dlss.dll".into(), ..kept("upscaler", "310.9.16.0", Some(false)) };

    assert_eq!(chosen(&[nvidia.clone(), modified.clone()], Rtx::Older).as_deref(), Some("modified"));
    assert_eq!(chosen(&[nvidia.clone(), not_asked.clone(), upscaler.clone()], Rtx::Older), None);
    assert_eq!(chosen(&[modified.clone(), nvidia.clone()], Rtx::Fifty).as_deref(), Some("nvidia"));
    assert_eq!(chosen(&[modified.clone(), not_asked.clone()], Rtx::Fifty).as_deref(), Some("not-asked"));
    let newer = kept("newer", "310.11.0.0", Some(false));
    let known = kept("known", "310.9.16.0", Some(false));
    assert_eq!(chosen(&[known.clone(), newer.clone(), modified.clone()], Rtx::Older).as_deref(), Some("known"));
    assert_eq!(chosen(&[newer.clone(), upscaler], Rtx::Older).as_deref(), Some("newer"));
    let again = kept("again", "310.8.0.0", Some(false));
    assert_eq!(chosen(&[modified, again], Rtx::Older).as_deref(), Some("again"));
}

/// The whole pack without a feeder or shaders: Deep Fried Chicken 7, ReShade, NVIDIA's upscaler, and the neural
/// rendering DLL that fits the card, put in place as the card asks. NVIDIA's own alone on an RTX 40 is said.
#[test]
fn ready_without_feeder_or_shaders_with_the_dll_the_card_asks_for() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-ready-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src) = (root.join("vault"), root.join("rt"), root.join("brought"));
    fs::create_dir_all(&rt).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    fs::write(src.join("ReShade64.dll"), pe64_versioned([6, 8, 0, 2155])).unwrap();
    fs::write(src.join("nvngx_dlss.dll"), fake_pe64()).unwrap();
    let (mut modified, mut nvidia) = (fake_pe64(), fake_pe64());
    modified.extend_from_slice(b"for RTX 20, 30 and 40");
    nvidia.extend_from_slice(b"NVIDIA's own, for RTX 50 only");
    for (folder, bytes) in [("modified", &modified), ("streamline", &nvidia)] {
        fs::create_dir_all(src.join(folder)).unwrap();
        fs::write(src.join(folder).join("nvngx_dlssnr.dll"), bytes).unwrap();
    }
    import_with(&src, &vault, &rt, None, &[]).unwrap();

    // NVIDIA's signed one given, as an import on another card would have left it
    let mut index = read_index(&vault);
    let print_of = |bytes: &[u8]| {
        let path = root.join("print");
        fs::write(&path, bytes).unwrap();
        crate::emulation::engine::sha256_file(&path).unwrap()
    };
    let (modified_print, nvidia_print) = (print_of(&modified), print_of(&nvidia));
    for n in index.ngx.iter_mut().filter(|n| n.name == "nvngx_dlssnr.dll") {
        let is_nvidia = n.sha256.eq_ignore_ascii_case(&nvidia_print);
        n.nvidia_signed = Some(is_nvidia);
        n.active = is_nvidia;
    }
    write_index(&vault, &index).unwrap();
    fs::write(vault.join("ngx").join("nvngx_dlssnr.dll"), &nvidia).unwrap();
    let given = || fs::read(vault.join("ngx").join("nvngx_dlssnr.dll")).unwrap();
    let active = || read_index(&vault).ngx.into_iter().find(|n| n.name == "nvngx_dlssnr.dll" && n.active).unwrap().sha256;

    let cards = ["AMD Radeon(TM) Graphics".to_string(), "NVIDIA GeForce RTX 4090".to_string()];
    let status = inspect_status_with(&vault, &rt, &cards);
    assert_eq!(given(), modified, "the modified one on an RTX 40");
    assert!(active().eq_ignore_ascii_case(&modified_print));
    assert_eq!(status.gpu.as_deref(), Some("NVIDIA GeForce RTX 4090"));
    assert!(!status.gpu_rtx50 && status.dlssnr_fits && !status.feeder_needed);
    assert!(!status.feeder.present && !status.shaders.present);
    assert!(status.missing_components.is_empty(), "{:?}", status.missing_components);
    assert_eq!(status.ready, cfg!(windows));
    assert_eq!(status.reshade.version.as_deref(), Some("6.8.0.2155"));
    assert_eq!(status.dfc.version.as_deref(), Some("7.0.1"));
    assert_eq!(status.dfc_missing, vec!["deep-fried-chicken-neural/dfc-neural-motion.onnx".to_string()]);
    assert_eq!(status.dfc_altered, vec!["DeepFriedChicken/LUTs/identity_33.cube".to_string()]);

    let status = inspect_status_with(&vault, &rt, &["NVIDIA GeForce RTX 5090".to_string()]);
    assert_eq!(given(), nvidia, "NVIDIA's own on an RTX 50");
    assert!(active().eq_ignore_ascii_case(&nvidia_print));
    assert!(status.gpu_rtx50 && status.dlssnr_fits && status.missing_components.is_empty());

    // Half of one there (a copy cut short, an antivirus): put back
    fs::write(vault.join("ngx").join("nvngx_dlssnr.dll"), b"MZ changed by hand").unwrap();
    inspect_status_with(&vault, &rt, &["NVIDIA GeForce RTX 5090".to_string()]);
    assert_eq!(given(), nvidia);

    // NVIDIA's alone on an RTX 40: kept, given, and said
    let mut index = read_index(&vault);
    index.ngx.retain(|n| !n.sha256.eq_ignore_ascii_case(&modified_print));
    write_index(&vault, &index).unwrap();
    let status = inspect_status_with(&vault, &rt, &cards);
    assert_eq!(given(), nvidia);
    assert!(!status.dlssnr_fits && !status.ready);
    assert_eq!(status.missing_components, vec!["ngx_dlssnr_modified".to_string()]);

    // No NVIDIA RTX: not offered
    let status = inspect_status_with(&vault, &rt, &["AMD Radeon RX 7900 XTX".to_string()]);
    assert_eq!(status.gpu, None);
    assert!(!status.ready && !status.dlssnr_fits);
    assert_eq!(status.missing_components.contains(&"gpu".to_string()), cfg!(windows));
    let _ = fs::remove_dir_all(&root);
}

/// A Deep Fried Chicken from before 7.0 needs its feeder, and the game's launch asks for it too; a ReShade older
/// than 6.8 is said.
#[test]
fn an_old_dfc_needs_its_feeder_and_an_old_reshade_is_said() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-old-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src) = (root.join("vault"), root.join("rt"), root.join("brought"));
    fs::create_dir_all(src.join("dfc")).unwrap();
    fs::create_dir_all(&rt).unwrap();
    let pe = fake_pe64();
    fs::write(src.join("dfc").join("deep-fried-chicken.addon64"), &pe).unwrap();
    fs::write(src.join("dfc").join("deep-fried-chicken.cfg"), b"[DFC]\nEnabled=1\n").unwrap();
    fs::write(src.join("dfc").join("deep-fried-chicken-nvngx.dll"), &pe).unwrap();
    fs::write(src.join("ReShade64.dll"), pe64_versioned([6, 7, 3, 0])).unwrap();
    fs::write(src.join("nvngx_dlss.dll"), &pe).unwrap();
    fs::write(src.join("nvngx_dlssnr.dll"), &pe).unwrap();
    let cards = ["NVIDIA GeForce RTX 3080 Laptop GPU".to_string()];
    let status = import_with(&src, &vault, &rt, None, &cards).unwrap().status;
    assert!(status.feeder_needed);
    assert_eq!(status.missing_components, vec!["reshade_old".to_string(), "feeder".to_string()]);
    assert_eq!(missing_components_in(&vault, &rt, None), vec!["reshade_old".to_string(), "feeder".to_string()]);

    fs::create_dir_all(src.join("feeder")).unwrap();
    fs::write(src.join("feeder").join("dlss5-feed.addon64"), &pe).unwrap();
    fs::write(src.join("ReShade64.dll"), pe64_versioned([6, 8, 0, 0])).unwrap();
    let status = import_with(&src, &vault, &rt, None, &cards).unwrap().status;
    assert!(status.feeder.present && status.missing_components.is_empty(), "{:?}", status.missing_components);
    assert!(missing_components_in(&vault, &rt, None).is_empty());
    let _ = fs::remove_dir_all(&root);
}

/// Deep Fried Chicken 7 needs no feeder: without one a game gets it all the same, and one brought beside it stays
/// switched off, out of the game's folder.
#[test]
fn the_feeder_goes_to_a_game_only_switched_on() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-nofeed-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src, game) = (root.join("vault"), root.join("rt"), root.join("brought"), root.join("eden"));
    let journal = root.join("pending-dlss5-cleanup.json");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&game).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    assert!(missing_components_in(&vault, &rt, None).is_empty());
    let restore = stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap().restore;
    assert!(game.join("deep-fried-chicken.addon64").is_file());
    assert!(!game.join("dlss5-feed.addon64").exists());
    assert!(cleanup_exe_dir_in(&vault, &restore.engine_id, &restore.exe_dir));

    let feeder = root.join("feeder");
    fs::create_dir_all(&feeder).unwrap();
    fs::write(feeder.join("dlss5-feed.addon64"), fake_pe64()).unwrap();
    fs::write(feeder.join("dlss5-feed.cfg"), b"enabled=1\n").unwrap();
    import_with(&feeder, &vault, &rt, None, &[]).unwrap();
    assert!(read_index(&vault).addons.iter().any(|a| a.id == "dlss5-feed" && !a.enabled));
    let restore = stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap().restore;
    assert!(!game.join("dlss5-feed.addon64").exists() && !game.join("dlss5-feed.cfg").exists());
    assert!(cleanup_exe_dir_in(&vault, &restore.engine_id, &restore.exe_dir));
    let _ = fs::remove_dir_all(&root);
}

/// Every file and folder under `dir`, with what each file holds.
fn listing(dir: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut all: Vec<_> = WalkDir::new(dir)
        .min_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .map(|e| {
            let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            (rel, e.file_type().is_file().then(|| fs::read(e.path()).unwrap()))
        })
        .collect();
    all.sort();
    all
}

fn written_long_ago(path: &Path) {
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
}

/// Deep Fried Chicken 7 as its own list says: its whole 64-bit payload with its folders, the neural rendering DLL
/// in `DeepFriedChicken\`, NVIDIA's upscaler only for an emulator without its own, nothing for frame generation,
/// its frame generation off. After the game: its logs in the vault, its settings in the profile, and the folder as
/// it was, the player's files and old log untouched.
#[test]
fn dfc_is_laid_out_as_its_own_list_says_and_the_folder_is_left_as_it_was() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-layout-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src) = (root.join("vault"), root.join("rt"), root.join("brought"));
    let (eden, lichii, journal) = (root.join("eden"), root.join("lichii"), root.join("journal.json"));
    for dir in [&rt, &eden, &lichii] {
        fs::create_dir_all(dir).unwrap();
    }
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll", "nvngx_dlssg.dll", "nvngx_dlssd.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    fs::create_dir_all(src.join("LumeniteFX-main/Shaders")).unwrap();
    fs::write(src.join("LumeniteFX-main/Shaders/lumenite.fx"), b"// lumenite").unwrap();
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    fs::create_dir_all(vault.join("profiles/eden")).unwrap();
    fs::write(vault.join("profiles/eden/deep-fried-chicken.cfg"), b"config_schema=13\r\nexperimental_fg2x_enabled=1\r\nhook_mode=3\r\n").unwrap();

    fs::write(eden.join("player.txt"), b"mine").unwrap();
    fs::write(eden.join("deep-fried-chicken-hooks.log"), b"an old log of the player's").unwrap();
    written_long_ago(&eden.join("deep-fried-chicken-hooks.log"));
    let before = listing(&eden);

    let staged = stage_for_launch_in(&vault, &rt, "eden", &eden, &journal, None).unwrap();
    for rel in [
        "deep-fried-chicken.addon64",
        "deep-fried-chicken-nvngx.dll",
        "deep-fried-chicken-present-support.dll",
        "deep-fried-chicken-neural/dfc-neural-helper64.exe",
        "DeepFriedChicken/LUTs/identity_33.cube",
        "reshade-shaders/Shaders/DFC_NR.fx",
        "reshade-shaders/Shaders/DFC_OutputState.addonfx",
        "reshade-shaders/Shaders/lumenite.fx",
        "DeepFriedChicken/nvngx_dlssnr.dll",
        "nvngx_dlss.dll",
    ] {
        assert!(eden.join(rel).is_file(), "{rel}");
    }
    for rel in ["dfc-payload.json", "deep-fried-chicken-neural/dfc-neural-motion.onnx", "nvngx_dlssnr.dll", "nvngx_dlssg.dll", "nvngx_dlssd.dll"] {
        assert!(!eden.join(rel).exists(), "{rel}");
    }
    assert_eq!(
        fs::read(eden.join("deep-fried-chicken.cfg")).unwrap(),
        b"config_schema=13\r\nexperimental_fg2x_enabled=0\r\nhook_mode=3\r\n"
    );
    assert!(staged.env["VK_INSTANCE_LAYERS"].ends_with(MANGO_LAYER_NAME));
    assert_eq!(staged.note, None);

    // The game writes its logs, and its settings change
    fs::write(eden.join("deep-fried-chicken.log"), b"NR running").unwrap();
    fs::write(eden.join("ReShade.log"), b"ReShade").unwrap();
    fs::write(eden.join("deep-fried-chicken-present-support.log"), b"[feed] ready").unwrap();
    fs::write(eden.join("deep-fried-chicken-crash.dmp"), b"MDMP").unwrap();
    fs::write(eden.join("deep-fried-chicken.cfg"), b"config_schema=13\r\nexperimental_fg2x_enabled=1\r\nlatch=1\r\n").unwrap();
    assert!(cleanup_exe_dir_in(&vault, "eden", &eden));
    assert_eq!(listing(&eden), before, "the folder as it was");
    assert_eq!(fs::read(vault.join("logs/eden/deep-fried-chicken.log")).unwrap(), b"NR running");
    assert!(vault.join("logs/eden/ReShade.log").is_file());
    assert!(vault.join("logs/eden/deep-fried-chicken-present-support.log").is_file(), "a log by a name Mango does not know");
    assert!(vault.join("logs/eden/deep-fried-chicken-crash.dmp").is_file(), "what was kept of a crash");
    assert!(!vault.join("logs/eden/deep-fried-chicken-hooks.log").exists(), "the player's old log is not the session's");
    assert!(fs::read_to_string(vault.join("profiles/eden/deep-fried-chicken.cfg")).unwrap().contains("latch=1"));

    // Lichii keeps its own DLSS
    stage_for_launch_in(&vault, &rt, "lichii", &lichii, &journal, None).unwrap();
    assert!(!lichii.join("nvngx_dlss.dll").exists());
    assert!(lichii.join("DeepFriedChicken/nvngx_dlssnr.dll").is_file());
    assert!(cleanup_exe_dir_in(&vault, "lichii", &lichii));
    assert!(listing(&lichii).is_empty(), "{:?}", listing(&lichii));
    let _ = fs::remove_dir_all(&root);
}

/// Deep Fried Chicken's frame generation is set off, whatever its settings say, and nothing else moves: other
/// lines, comments, line endings.
#[test]
fn dfc_frame_generation_stays_off_and_nothing_else_moves() {
    let off = |text: &[u8]| String::from_utf8(frame_generation_off(text)).unwrap();
    assert_eq!(off(b"a=1\r\nexperimental_fg2x_enabled=1\r\nb=2\r\n"), "a=1\r\nexperimental_fg2x_enabled=0\r\nb=2\r\n");
    assert_eq!(
        off(b"  experimental_fg2x_enabled = 1\n# experimental_fg2x_enabled=1\nexperimental_fg2x_enabled_more=1"),
        "experimental_fg2x_enabled=0\n# experimental_fg2x_enabled=1\nexperimental_fg2x_enabled_more=1"
    );
    assert_eq!(off(b"hook_mode=3"), "hook_mode=3\nexperimental_fg2x_enabled=0\n");
    assert_eq!(off(b"a=1\r\n"), "a=1\r\nexperimental_fg2x_enabled=0\r\n");
    assert_eq!(off(b""), "experimental_fg2x_enabled=0\n");
}

/// A start cut short makes Deep Fried Chicken hold neural rendering off for every start after it. Mango lifts that
/// once; held again with no good start in between, it is left so, and said. A good start, new files or the switch set
/// off and on give it another chance.
#[test]
fn neural_rendering_held_off_is_given_another_chance_once() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-heldoff-{}", uuid::Uuid::new_v4()));
    let (vault, rt, eden, journal) = (root.join("vault"), root.join("rt"), root.join("eden"), root.join("journal.json"));
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&eden).unwrap();
    seed_complete_vault(&vault);
    let profile = vault.join("profiles/eden/deep-fried-chicken.cfg");
    let hold = || {
        fs::create_dir_all(profile.parent().unwrap()).unwrap();
        fs::write(&profile, b"passes=2.0\nvulkan_native_nr=0\nvulkan_adjust_devices_for_ngx=0\n").unwrap();
    };
    // A game: what it starts with, and the note for the player
    let play = |log: &[u8]| {
        let staged = stage_for_launch_in(&vault, &rt, "eden", &eden, &journal, None).unwrap();
        let cfg = fs::read_to_string(eden.join("deep-fried-chicken.cfg")).unwrap();
        fs::write(eden.join("deep-fried-chicken.log"), log).unwrap();
        assert!(cleanup_exe_dir_in(&vault, "eden", &eden));
        (cfg.contains("vulkan_native_nr=1") && cfg.contains("vulkan_adjust_devices_for_ngx=1") && cfg.contains("passes=2.0"), staged.note)
    };
    let crashed: &[u8] = b"Vulkan: NR at Present ran natively on the game's device #3";
    let ran: &[u8] = b"Vulkan: native NR at Present ran 180 frames; its start marker is cleared";

    hold();
    assert_eq!(play(crashed), (true, None), "lifted once");
    hold();
    assert_eq!(play(crashed), (false, Some("DLSS5_HELD_OFF|Eden".into())), "held again: left so, and said");

    try_again_in(&vault, "eden");
    hold();
    assert_eq!(play(ran), (true, None), "switched on again: another chance, and it ran");
    hold();
    assert_eq!(play(crashed), (true, None), "a good start in between gives the next chance");
    hold();
    import_with(&root.join("none"), &vault, &rt, None, &[]).unwrap_err();
    let brought = root.join("brought");
    fs::create_dir_all(&brought).unwrap();
    fs::write(brought.join("nvngx_dlss.dll"), fake_pe64()).unwrap();
    import_with(&brought, &vault, &rt, None, &[]).unwrap();
    assert_eq!(play(crashed), (true, None), "new files: another chance");
    let _ = fs::remove_dir_all(&root);
}

/// The Feeder switched on (beside a Deep Fried Chicken from before 7.0) brings its Vulkan layer from the vault,
/// behind Mango's ReShade, as its own launcher does. Its layers and 32-bit parts stay in the vault.
#[test]
fn a_feeder_switched_on_brings_its_vulkan_layer() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-feedlayer-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src, game) = (root.join("vault"), root.join("rt"), root.join("brought"), root.join("eden"));
    let journal = root.join("journal.json");
    for dir in [&rt, &game, &src.join("dfc"), &src.join("DLSS5-Feeder/layer-x64"), &src.join("DLSS5-Feeder/layer-x86")] {
        fs::create_dir_all(dir).unwrap();
    }
    let pe = fake_pe64();
    fs::write(src.join("dfc/deep-fried-chicken.addon64"), &pe).unwrap();
    fs::write(src.join("dfc/deep-fried-chicken.cfg"), b"[DFC]\n").unwrap();
    fs::write(src.join("dfc/deep-fried-chicken-nvngx.dll"), &pe).unwrap();
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), &pe).unwrap();
    }
    let feeder = src.join("DLSS5-Feeder");
    fs::write(feeder.join("dlss5-feed.addon64"), &pe).unwrap();
    fs::write(feeder.join("dlss5-feed.addon32"), fake_pe32()).unwrap();
    fs::write(feeder.join("layer-x64/VkLayer_feed_vk.dll"), &pe).unwrap();
    // As the Feeder writes it, a backslash JSON does not allow included
    let layer = "{\n  \"file_format_version\": \"1.2.0\",\n  \"layer\": {\n    \"name\": \"VK_LAYER_feed_vk\",\n    \"type\": \"GLOBAL\",\n    \"library_path\": \".\\VkLayer_feed_vk.dll\"\n  }\n}\n";
    fs::write(feeder.join("layer-x64/VkLayer_feed_vk.json"), layer).unwrap();
    fs::write(feeder.join("layer-x86/VkLayer_feed_vk32.dll"), fake_pe32()).unwrap();
    fs::create_dir_all(feeder.join("reshade-shaders/Shaders")).unwrap();
    fs::write(feeder.join("reshade-shaders/Shaders/DLSS5_Feed.fx"), b"// feed").unwrap();
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    assert!(read_index(&vault).addons.iter().any(|a| a.id == "dlss5-feed" && a.enabled));

    let staged = stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap();
    let layers = &staged.env["VK_INSTANCE_LAYERS"];
    assert!(layers.ends_with("VK_LAYER_MANGO_reshade;VK_LAYER_feed_vk"), "{layers}");
    let paths = staged.env.get("VK_ADD_LAYER_PATH").or(staged.env.get("VK_LAYER_PATH")).unwrap();
    assert!(paths.to_ascii_lowercase().contains("layer-x64"), "{paths}");
    assert!(game.join("dlss5-feed.addon64").is_file());
    assert!(game.join("reshade-shaders/Shaders/DLSS5_Feed.fx").is_file());
    for rel in ["layer-x64", "layer-x86", "dlss5-feed.addon32"] {
        assert!(!game.join(rel).exists(), "{rel}");
    }
    assert!(cleanup_exe_dir_in(&vault, "eden", &game));
    assert!(listing(&game).is_empty(), "{:?}", listing(&game));
    let _ = fs::remove_dir_all(&root);
}

/// What a player put beside the emulator by hand is said and never touched: a neural tool beside Deep Fried
/// Chicken 7 in a note, and with another Deep Fried Chicken there Mango lays nothing out. A note is said once.
#[test]
fn what_a_player_put_by_hand_is_said_and_never_touched() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-byhand-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src, game) = (root.join("vault"), root.join("rt"), root.join("brought"), root.join("cemu"));
    let journal = root.join("journal.json");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&game).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    import_with(&src, &vault, &rt, None, &[]).unwrap();

    fs::write(game.join("renodx-dlss5.addon64"), b"the player's").unwrap();
    let staged = stage_for_launch_in(&vault, &rt, "cemu", &game, &journal, None).unwrap();
    assert_eq!(staged.note.as_deref(), Some("DLSS5_OTHER_ADDONS|renodx-dlss5.addon64"));
    assert!(cleanup_exe_dir_in(&vault, "cemu", &game));
    assert_eq!(fs::read(game.join("renodx-dlss5.addon64")).unwrap(), b"the player's");

    fs::write(game.join("deep-fried-chicken.addon64"), b"the player's own").unwrap();
    let before = listing(&game);
    assert_eq!(stage_for_launch_in(&vault, &rt, "cemu", &game, &journal, None).unwrap_err(), "DLSS5_OTHER_DFC");
    assert_eq!(listing(&game), before, "nothing laid out");

    let said = |engine: &str| said_once(engine, "a note said once".to_string()).is_some();
    assert!(said("cemu-of-a-test") && !said("cemu-of-a-test"));
    assert!(said("eden-of-a-test"), "of another emulator, it says something else");
    say_again("cemu-of-a-test");
    assert!(said("cemu-of-a-test") && !said("eden-of-a-test"), "tried again there");
    let _ = fs::remove_dir_all(&root);
}

/// At launch the card is checked as the system already gave it, never asked: NVIDIA's own neural rendering DLL
/// alone on an RTX 40 leaves the game without DLSS 5, as no NVIDIA RTX does.
#[test]
fn the_card_is_checked_at_launch_without_asking_the_system() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-launchcard-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src, game) = (root.join("vault"), root.join("rt"), root.join("brought"), root.join("eden"));
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&game).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    let mut index = read_index(&vault);
    for n in index.ngx.iter_mut().filter(|n| n.name == "nvngx_dlssnr.dll") {
        n.nvidia_signed = Some(true);
    }
    write_index(&vault, &index).unwrap();

    let card = |name: &str| vec![name.to_string()];
    assert!(missing_components_in(&vault, &rt, None).is_empty());
    assert_eq!(missing_components_in(&vault, &rt, Some(&card("NVIDIA GeForce RTX 4090"))), vec!["ngx_dlssnr_modified"]);
    assert!(missing_components_in(&vault, &rt, Some(&card("NVIDIA GeForce RTX 5090"))).is_empty());
    assert_eq!(missing_components_in(&vault, &rt, Some(&card("AMD Radeon RX 7900 XTX"))).contains(&"gpu".to_string()), cfg!(windows));
    let journal = root.join("journal.json");
    let refused = stage_for_launch_in(&vault, &rt, "eden", &game, &journal, Some(&card("NVIDIA GeForce RTX 4090")));
    assert_eq!(refused.unwrap_err(), "DLSS5_INCOMPLETE");
    assert!(listing(&game).is_empty());
    let _ = fs::remove_dir_all(&root);
}

/// A file held open when the game ended stays on Mango's list through the next start, and goes once it can.
#[cfg(windows)]
#[test]
fn what_could_not_be_taken_away_stays_mangos_until_it_goes() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("mango-dlss5-held-{}", uuid::Uuid::new_v4()));
    let (vault, rt, game, journal) = (root.join("vault"), root.join("rt"), root.join("eden"), root.join("journal.json"));
    let src = root.join("brought");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&game).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap();
    let held_path = game.join("DeepFriedChicken").join("nvngx_dlssnr.dll");
    // Read shared, never deleted while it is open
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(&held_path).unwrap();
    assert!(!cleanup_exe_dir_in(&vault, "eden", &game));
    stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap();
    let listed: StagedManifest = serde_json::from_slice(&fs::read(game.join(MANIFEST_FILE)).unwrap()).unwrap();
    assert!(listed.staged_files.iter().any(|f| f == "DeepFriedChicken/nvngx_dlssnr.dll"), "{:?}", listed.staged_files);
    drop(held);
    assert!(cleanup_exe_dir_in(&vault, "eden", &game));
    assert!(listing(&game).is_empty(), "{:?}", listing(&game));
    let _ = fs::remove_dir_all(&root);
}

/// An add-on the player brought is switched on or off from the card: the next game gets it, or not; an add-on the
/// vault does not hold is refused.
#[test]
fn an_addon_is_switched_on_and_off_for_the_next_games() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-switch-{}", uuid::Uuid::new_v4()));
    let (vault, rt, src, game) = (root.join("vault"), root.join("rt"), root.join("brought"), root.join("eden"));
    let journal = root.join("journal.json");
    fs::create_dir_all(&rt).unwrap();
    fs::create_dir_all(&game).unwrap();
    dfc_release(&src, "7.0.1", "DeepFriedChicken/LUTs/identity_33.cube", "deep-fried-chicken-neural/dfc-neural-motion.onnx");
    for dll in ["ReShade64.dll", "nvngx_dlss.dll", "nvngx_dlssnr.dll"] {
        fs::write(src.join(dll), fake_pe64()).unwrap();
    }
    fs::create_dir_all(src.join("RenoDX")).unwrap();
    fs::write(src.join("RenoDX").join("renodx-dlss5.addon64"), fake_pe64()).unwrap();
    import_with(&src, &vault, &rt, None, &[]).unwrap();
    let enabled = |status: &Dlss5Status| status.addons.iter().find(|a| a.id == "renodx-dlss5").map(|a| a.enabled);

    let status = set_addon_enabled_in(&vault, &rt, "renodx-dlss5", true, Some(&[])).unwrap();
    assert_eq!(enabled(&status), Some(true));
    stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap();
    assert!(game.join("renodx-dlss5.addon64").is_file());
    assert!(cleanup_exe_dir_in(&vault, "eden", &game));

    let status = set_addon_enabled_in(&vault, &rt, "renodx-dlss5", false, Some(&[])).unwrap();
    assert_eq!(enabled(&status), Some(false));
    stage_for_launch_in(&vault, &rt, "eden", &game, &journal, None).unwrap();
    assert!(!game.join("renodx-dlss5.addon64").exists());
    assert!(cleanup_exe_dir_in(&vault, "eden", &game));

    assert_eq!(set_addon_enabled_in(&vault, &rt, "nothing-here", true, Some(&[])).unwrap_err(), "INVALID_REQUEST");
    let _ = fs::remove_dir_all(&root);
}
