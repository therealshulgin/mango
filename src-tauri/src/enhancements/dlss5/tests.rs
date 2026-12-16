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
    assert_eq!(
        classify_rel_path(p),
        Some(TargetSlot::Shader(PathBuf::from("shaders/Textures/lut.png")))
    );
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
