use super::index::*;
use super::*;
use zip::write::SimpleFileOptions;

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

    let res = import_from_path_into(&src, &vault, &rt).unwrap();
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

    let (env_eden, restore_eden) =
        stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal).unwrap();
    let (_env_dolphin, restore_dolphin) =
        stage_for_launch_in(&vault, &rt, "dolphin", &dolphin_dir, &journal).unwrap();

    // Layer JSON uses Mango's isolated layer name & spec 1.1.0
    assert!(env_eden
        .get("VK_INSTANCE_LAYERS")
        .is_some_and(|v| v.contains(MANGO_LAYER_NAME)));
    assert_eq!(
        env_eden.get("DISABLE_VK_LAYER_reshade_1").map(String::as_str),
        Some("1")
    );
    let layer_json = fs::read_to_string(vault.join("layer/ReShade64.json")).unwrap();
    assert!(layer_json.contains("\"1.1.0\""));
    assert!(layer_json.contains(MANGO_LAYER_NAME));
    assert!(fs::read_to_string(eden_dir.join("ReShade.ini"))
        .unwrap()
        .contains("PresetPath=.\\ReShadePreset.ini"));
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

    // Next Eden launch restores BOTH DFC config and ReShadePreset.ini
    let _ = stage_for_launch_in(&vault, &rt, "eden", &eden_dir, &journal).unwrap();
    assert_eq!(
        fs::read_to_string(eden_dir.join("deep-fried-chicken.cfg")).unwrap(),
        "user_tuned=42\n"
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
        stage_for_launch_in(&vault, &rt, "cemu", &exe_dir, &journal).unwrap_err(),
        "DLSS5_INCOMPLETE"
    );

    // When VK_LAYER_PATH is already set (e.g. Vulkan SDK), merge into VK_LAYER_PATH (not VK_ADD_LAYER_PATH)
    let with_vk_path = build_vulkan_layer_env(
        r"C:\Mango\dlss5\layer",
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
    let default_env = build_vulkan_layer_env(r"C:\Mango\dlss5\layer", None, None, None);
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
    assert_eq!(shader_rel(p), Some(PathBuf::from("Textures/lut.png")));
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

    let res = import_with(&src, &vault, &rt, None).unwrap();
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
    import_with(&src2, &vault, &rt, None).unwrap();
    assert_eq!(read_index(&vault).dfc.unwrap().version.as_deref(), Some("7.1.0"));
    assert!(!dfc.join("deep-fried-chicken-neural/dfc-neural-motion.onnx").exists(), "nothing left from the one before");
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
    import_with(&src, &vault, &rt, None).unwrap();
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
    import_with(&src2, &vault, &rt, None).unwrap();
    assert!(!by_id("dlss5-feed").enabled && !by_id("renodx-dlss5").enabled && by_id("my-own").enabled);
    // Brought again, it keeps the switch it has
    import_with(&src.join("Dlss5 For Rtx 40.zip"), &vault, &rt, None).unwrap();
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

    import_with(&root.join("a").join("nvngx_dlssnr.dll"), &vault, &rt, None).unwrap();
    import_with(&root.join("b"), &vault, &rt, None).unwrap();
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
    let res = import_with(&root.join("pack.7z"), &vault, &rt, None).unwrap();
    assert!(vault.join("shaders/Shaders/kernel.fx").is_file());
    assert!(res.status.ngx_dlss.present);

    // A .rar without 7-Zip
    fs::write(root.join("mod.rar"), b"Rar!\x1a\x07\x01\x00").unwrap();
    assert_eq!(import_with(&root.join("mod.rar"), &vault, &rt, None).unwrap_err(), "DLSS5_RAR_NEEDS_7ZIP|mod.rar");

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

/// A vault an earlier Mango made is set out again once: the Feeder among the add-ons, with its settings, each NVIDIA
/// DLL with its kept copy, and the index written. Emptying the vault keeps the player's settings.
#[test]
fn an_old_vault_is_set_out_again_once_and_emptying_it_keeps_the_settings() {
    let root = std::env::temp_dir().join(format!("mango-dlss5-old-{}", uuid::Uuid::new_v4()));
    let (vault, rt) = (root.join("vault"), root.join("rt"));
    fs::create_dir_all(&rt).unwrap();
    seed_complete_vault(&vault);
    fs::write(vault.join("feeder").join(FEEDER_CFG), b"preset=0\n").unwrap();
    fs::create_dir_all(vault.join("profiles/eden")).unwrap();
    fs::write(vault.join("profiles/eden/ReShade.ini"), b"[GENERAL]\n").unwrap();

    let status = inspect_status_in(&vault, &rt);
    assert!(status.feeder.present, "found where it moved");
    assert!(!vault.join("feeder").exists());
    assert!(vault.join("addons/dlss5-feed/dlss5-feed.cfg").is_file(), "with its settings");
    let index = read_index(&vault);
    assert_eq!(index.format, 2);
    assert_eq!(index.addons.len(), 1);
    assert!(index.addons[0].enabled, "beside a DFC from before 7");
    assert_eq!(index.ngx.len(), 2);
    assert!(index.ngx.iter().all(|n| n.active && n.nvidia_signed.is_none() && vault.join(&n.file).is_file()));
    assert!(!index.dfc.as_ref().unwrap().manifest);
    // Once: read again, nothing moves
    assert_eq!(settled_index(&vault), index);

    clear_vault_in(&vault, &rt).unwrap();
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
    assert!(dfc.manifest && dfc.altered.is_empty() && dfc.missing.is_empty(), "{dfc:?}");
    assert!(index.reshade.is_some());
    assert!(res.notes.is_empty(), "the sealed DFC beside its own copy says nothing: {:?}", res.notes);
    let _ = fs::remove_dir_all(&root);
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
    let res = import_with(&setup, &vault, &rt, None).unwrap();
    assert_eq!(res.imported_files, vec!["ReShade64.dll".to_string()]);
    assert!(res.status.reshade.present);
    let mut file = fs::File::open(&setup).unwrap();
    assert_eq!(count_before_signature(&mut file).unwrap(), 3);
    let _ = fs::remove_dir_all(&root);
}
