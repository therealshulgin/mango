//! Before a game: the vault's files put beside the emulator, and the Vulkan layer that loads them.

use super::*;

/// Generates `<vault>/layer/ReShade64.json` pointing to `<vault>/reshade/ReShade64.dll`
/// under Mango's own layer name (`VK_LAYER_MANGO_reshade`, spec 1.1.0) so it never collides
/// with a globally-installed Registry `VK_LAYER_reshade`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn write_layer_manifest(vault: &Path) -> Result<PathBuf, String> {
    let dll_path = vault.join("reshade").join(RESHADE_DLL);
    let canon_dll = fs::canonicalize(&dll_path).unwrap_or(dll_path);
    let library_path = strip_windows_verbatim(&canon_dll);

    let layer_dir = vault.join("layer");
    fs::create_dir_all(&layer_dir)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", layer_dir.display(), e))?;
    let json_path = layer_dir.join("ReShade64.json");

    let manifest = serde_json::json!({
        "file_format_version": "1.1.0",
        "layer": {
            "name": MANGO_LAYER_NAME,
            "type": "GLOBAL",
            "library_path": library_path,
            "api_version": "1.4.303",
            "implementation_version": "1",
            "description": "Mango isolated ReShade 64-bit Add-on layer",
            "functions": {
                "vkNegotiateLoaderLayerInterfaceVersion": "vkNegotiateLoaderLayerInterfaceVersion"
            }
        }
    });
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    write_atomic(&json_path, &bytes)?;

    let canon_layer_dir = fs::canonicalize(&layer_dir).unwrap_or(layer_dir);
    Ok(canon_layer_dir)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn merge_env_list(existing: Option<String>, addition: &str, sep: char) -> String {
    let mut parts: Vec<String> = existing
        .unwrap_or_default()
        .split(sep)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if !parts.iter().any(|p| p.eq_ignore_ascii_case(addition)) {
        parts.push(addition.to_string());
    }
    parts.join(&sep.to_string())
}

pub(super) fn verify_safe_target_ancestors(target: &Path, root: &Path) -> Result<(), String> {
    let mut cur = target.parent();
    while let Some(dir) = cur {
        if dir == root {
            return Ok(());
        }
        if dir.exists() {
            if !stays_in_root_on_disk(dir, root) {
                return Err("PATH_NOT_ALLOWED".into());
            }
            return Ok(());
        }
        cur = dir.parent();
    }
    Ok(())
}

pub(super) fn rollback_staged_files(exe_dir: &Path, staged: &[String]) {
    for rel in staged {
        if !is_safe_manifest_rel(rel) {
            continue;
        }
        let target = exe_dir.join(rel);
        if stays_in_root_on_disk(&target, exe_dir) && target.is_file() {
            let _ = retrying(|| fs::remove_file(&target));
        }
    }
    prune_empty_dirs(&exe_dir.join("reshade-shaders"), exe_dir);
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn build_vulkan_layer_env(
    layer_dir_str: &str,
    existing_layer_path: Option<String>,
    existing_add_layer_path: Option<String>,
    existing_instance_layers: Option<String>,
) -> HashMap<String, String> {
    let mut env = HashMap::new();
    // Khronos Vulkan Loader ignores VK_ADD_LAYER_PATH whenever VK_LAYER_PATH is set.
    if existing_layer_path
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
    {
        env.insert(
            "VK_LAYER_PATH".to_string(),
            merge_env_list(existing_layer_path, layer_dir_str, ';'),
        );
    } else {
        env.insert(
            "VK_ADD_LAYER_PATH".to_string(),
            merge_env_list(existing_add_layer_path, layer_dir_str, ';'),
        );
    }
    env.insert(
        "VK_INSTANCE_LAYERS".to_string(),
        merge_env_list(existing_instance_layers, MANGO_LAYER_NAME, ';'),
    );
    // Suppress any globally-registered Registry ReShade implicit layer (`VK_LAYER_reshade`)
    env.insert("DISABLE_VK_LAYER_reshade_1".to_string(), "1".to_string());
    env
}

/// Stages DLSS 5 files into `exe_dir` (never overwriting pre-existing user files) and returns the
/// trusted Vulkan layer environment variables for the emulator child process.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn stage_for_launch_in(
    vault: &Path,
    rt_dir: &Path,
    engine_id: &str,
    exe_dir: &Path,
    journal_path: &Path,
) -> Result<(HashMap<String, String>, Dlss5SessionRestore), String> {
    if !is_valid_engine_id(engine_id) {
        return Err("INVALID_REQUEST".into());
    }
    if !missing_components_in(vault, rt_dir).is_empty() {
        return Err("DLSS5_INCOMPLETE".into());
    }
    if !exe_dir.is_dir() {
        return Err(format!("FILE_WRITE_FAILED|{}|missing dir", exe_dir.display()));
    }

    // Refuse symlink/junction on reshade-shaders before writing anything
    let shaders_dst_root = exe_dir.join("reshade-shaders");
    if shaders_dst_root.exists() && !stays_in_root_on_disk(&shaders_dst_root, exe_dir) {
        return Err("PATH_NOT_ALLOWED".into());
    }

    // Reclaim any prior Mango manifest first so user tweaks are preserved before re-staging
    cleanup_exe_dir_in(vault, engine_id, exe_dir);

    let layer_dir = write_layer_manifest(vault)?;
    let profile_dir = vault.join("profiles").join(engine_id);

    let mut manifest = StagedManifest {
        engine_id: engine_id.to_string(),
        staged_files: Vec::new(),
        profile_files: Vec::new(),
        session_created_profiles: Vec::new(),
    };

    // The feeder goes only switched on: Deep Fried Chicken 7 switches it off, and works without it
    let feeder = feeder_dir(vault).join(FEEDER_ADDON);
    let with_feeder = super::index::feeder_wanted(&super::index::read_index(vault)) && feeder.is_file();

    let stage_result: Result<(), String> = (|| {
        // 1. Read-only binaries (hardlink with atomic copy fallback)
        let mut binaries: Vec<(PathBuf, String)> = vec![
            (vault.join("dfc").join(DFC_ADDON), DFC_ADDON.to_string()),
            (vault.join("dfc").join(DFC_NVNGX), DFC_NVNGX.to_string()),
        ];
        if with_feeder {
            binaries.push((feeder.clone(), FEEDER_ADDON.to_string()));
        }
        for ngx_name in [NGX_DLSS, NGX_DLSSNR, NGX_DLSSD, NGX_DLSSG] {
            if let Some(p) = resolve_ngx_path(vault, rt_dir, ngx_name) {
                binaries.push((p, ngx_name.to_string()));
            }
        }

        for (src, rel) in binaries {
            let dst = exe_dir.join(&rel);
            if dst.exists() {
                continue;
            }
            verify_safe_target_ancestors(&dst, exe_dir)?;
            link_or_copy(&src, &dst)?;
            manifest.staged_files.push(rel);
        }

        // 2. Mutable user-editable configs (always copied, NEVER hardlinked)
        let cfg_dst = exe_dir.join(DFC_CFG);
        if !cfg_dst.exists() {
            let saved_cfg = profile_dir.join(DFC_CFG);
            let src_cfg = if saved_cfg.is_file() {
                saved_cfg
            } else {
                vault.join("dfc").join(DFC_CFG)
            };
            copy_file_atomic(&src_cfg, &cfg_dst)?;
            manifest.staged_files.push(DFC_CFG.to_string());
            manifest.profile_files.push(DFC_CFG.to_string());
        }

        let ini_dst = exe_dir.join(RESHADE_INI);
        if !ini_dst.exists() {
            let saved_ini = profile_dir.join(RESHADE_INI);
            if saved_ini.is_file() {
                copy_file_atomic(&saved_ini, &ini_dst)?;
            } else {
                write_atomic(&ini_dst, DEFAULT_RESHADE_INI.as_bytes())?;
            }
            manifest.staged_files.push(RESHADE_INI.to_string());
            manifest.profile_files.push(RESHADE_INI.to_string());
        }

        // ReShadePreset.ini: restore saved preset if present, else track if ReShade creates one
        let preset_dst = exe_dir.join(RESHADE_PRESET_INI);
        if !preset_dst.exists() {
            let saved_preset = profile_dir.join(RESHADE_PRESET_INI);
            if saved_preset.is_file() {
                copy_file_atomic(&saved_preset, &preset_dst)?;
                manifest.staged_files.push(RESHADE_PRESET_INI.to_string());
                manifest.profile_files.push(RESHADE_PRESET_INI.to_string());
            } else {
                manifest
                    .session_created_profiles
                    .push(RESHADE_PRESET_INI.to_string());
            }
        }

        // dlss5-feed.cfg: restore saved or vault config if present, else track if Feeder creates one
        let feeder_cfg_dst = exe_dir.join(FEEDER_CFG);
        if with_feeder && !feeder_cfg_dst.exists() {
            let saved_fcfg = profile_dir.join(FEEDER_CFG);
            let vault_fcfg = feeder_dir(vault).join(FEEDER_CFG);
            if saved_fcfg.is_file() {
                copy_file_atomic(&saved_fcfg, &feeder_cfg_dst)?;
                manifest.staged_files.push(FEEDER_CFG.to_string());
                manifest.profile_files.push(FEEDER_CFG.to_string());
            } else if vault_fcfg.is_file() {
                copy_file_atomic(&vault_fcfg, &feeder_cfg_dst)?;
                manifest.staged_files.push(FEEDER_CFG.to_string());
                manifest.profile_files.push(FEEDER_CFG.to_string());
            } else {
                manifest
                    .session_created_profiles
                    .push(FEEDER_CFG.to_string());
            }
        }

        // 3. Shaders & textures under reshade-shaders/
        let shaders_src = vault.join("shaders");
        if shaders_src.is_dir() {
            for entry in WalkDir::new(&shaders_src)
                .max_depth(MAX_WALK_DEPTH)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel_sub) = entry.path().strip_prefix(&shaders_src) else {
                    continue;
                };
                let rel_str = Path::new("reshade-shaders")
                    .join(rel_sub)
                    .to_string_lossy()
                    .replace('\\', "/");
                if !is_safe_manifest_rel(&rel_str) {
                    continue;
                }
                let dst = exe_dir.join(&rel_str);
                if dst.exists() {
                    continue;
                }
                verify_safe_target_ancestors(&dst, exe_dir)?;
                link_or_copy(entry.path(), &dst)?;
                manifest.staged_files.push(rel_str);
            }
        }

        let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        write_atomic(&exe_dir.join(MANIFEST_FILE), &manifest_bytes)?;
        Ok(())
    })();

    if let Err(err) = stage_result {
        rollback_staged_files(exe_dir, &manifest.staged_files);
        let _ = fs::remove_file(exe_dir.join(MANIFEST_FILE));
        return Err(err);
    }

    let restore = Dlss5SessionRestore {
        engine_id: engine_id.to_string(),
        exe_dir: exe_dir.to_path_buf(),
        vault_dir: vault.to_path_buf(),
    };
    let mut journal_map = load_journal_map(journal_path);
    journal_map.insert(engine_id.to_string(), restore.clone());
    if let Err(err) = save_journal_map(journal_path, &journal_map) {
        rollback_staged_files(exe_dir, &manifest.staged_files);
        let _ = fs::remove_file(exe_dir.join(MANIFEST_FILE));
        return Err(err);
    }

    let layer_dir_str = strip_windows_verbatim(&layer_dir);
    let env = build_vulkan_layer_env(
        &layer_dir_str,
        std::env::var("VK_LAYER_PATH").ok(),
        std::env::var("VK_ADD_LAYER_PATH").ok(),
        std::env::var("VK_INSTANCE_LAYERS").ok(),
    );

    Ok((env, restore))
}

/// Prepares (or cleans up) DLSS 5 for an emulated game launch.
/// Returns `(trusted_env, optional_cleanup_handle)`.
pub fn prepare_for_launch(
    engine_id: &str,
    exe_path: &Path,
    enabled: bool,
    is_vulkan: bool,
) -> Result<(HashMap<String, String>, Option<Dlss5SessionRestore>), String> {
    #[cfg(not(windows))]
    {
        let _ = (engine_id, exe_path, enabled, is_vulkan);
        return Ok((HashMap::new(), None));
    }
    #[cfg(windows)]
    {
        let vault = dlss5_dir();
        let rt_dir = runtimes_dir();
        let Some(exe_dir) = exe_path.parent().filter(|p| !p.as_os_str().is_empty()) else {
            return Ok((HashMap::new(), None));
        };
        if !enabled || !is_vulkan {
            cleanup_exe_dir_in(&vault, engine_id, exe_dir);
            return Ok((HashMap::new(), None));
        }
        let (env, restore) = stage_for_launch_in(
            &vault,
            &rt_dir,
            engine_id,
            exe_dir,
            &pending_cleanup_journal_path(),
        )?;
        Ok((env, Some(restore)))
    }
}

