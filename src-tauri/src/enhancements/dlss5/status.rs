//! What the vault holds, and whether it is enough for a game.

use super::*;

/// Counts shader files and checks for a real motion-vector shader pack (LumeniteFX or any
/// non-feeder `.fx` shader) so `DLSS5_Feed.fx` alone does not trigger a false positive.
pub(super) fn inspect_shader_pack(shaders_root: &Path) -> (usize, bool) {
    let shaders_dir = shaders_root.join("Shaders");
    if !shaders_dir.is_dir() {
        return (0, false);
    }
    let mut total_count = 0usize;
    let mut has_pack_fx = false;
    for entry in WalkDir::new(&shaders_dir)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        total_count += 1;
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("fx"))
        {
            let stem_lc = path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !stem_lc.contains("dlss5_feed") && !stem_lc.contains("dlss5-feed") {
                has_pack_fx = true;
            }
        }
    }
    (total_count, has_pack_fx)
}

pub(super) fn vault_has_own_files(vault: &Path) -> bool {
    for sub in ["reshade", "dfc", "feeder", "shaders", "ngx", "addons"] {
        let dir = vault.join(sub);
        if !dir.is_dir() {
            continue;
        }
        let has_any = WalkDir::new(&dir)
            .max_depth(MAX_WALK_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
            .any(|e| e.file_type().is_file());
        if has_any {
            return true;
        }
    }
    false
}

/// Fast launch-time readiness check: validates required files & PE64 headers WITHOUT spawning
/// `powershell.exe` Authenticode checks under `ENGINE_LOCK`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn missing_components_in(vault: &Path, rt_dir: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    let reshade_path = vault.join("reshade").join(RESHADE_DLL);
    if !(reshade_path.is_file() && is_valid_pe64_file(&reshade_path)) {
        missing.push("reshade".to_string());
    }
    let dfc_addon = vault.join("dfc").join(DFC_ADDON);
    let dfc_cfg = vault.join("dfc").join(DFC_CFG);
    let dfc_nvngx = vault.join("dfc").join(DFC_NVNGX);
    if !(dfc_addon.is_file()
        && is_valid_pe64_file(&dfc_addon)
        && dfc_cfg.is_file()
        && is_valid_text_config(&dfc_cfg)
        && dfc_nvngx.is_file()
        && is_valid_pe64_file(&dfc_nvngx))
    {
        missing.push("dfc".to_string());
    }
    let feeder_path = feeder_dir(vault).join(FEEDER_ADDON);
    if !(feeder_path.is_file() && is_valid_pe64_file(&feeder_path)) {
        missing.push("feeder".to_string());
    }
    let (_, has_pack_fx) = inspect_shader_pack(&vault.join("shaders"));
    if !has_pack_fx {
        missing.push("shaders".to_string());
    }
    if resolve_ngx_path(vault, rt_dir, NGX_DLSS).is_none() {
        missing.push("ngx_dlss".to_string());
    }
    if resolve_ngx_path(vault, rt_dir, NGX_DLSSNR).is_none() {
        missing.push("ngx_dlssnr".to_string());
    }
    missing
}

/// Inspects the DLSS 5 vault at `vault` (with optional `rt_dir` fallback for `nvngx_dlss*.dll`).
pub fn inspect_status_in(vault: &Path, rt_dir: &Path) -> Dlss5Status {
    // A vault an earlier Mango made is set out again once
    let _ = super::index::settled_index(vault);
    let reshade_path = vault.join("reshade").join(RESHADE_DLL);
    let reshade_ok = reshade_path.is_file() && is_valid_pe64_file(&reshade_path);
    let reshade = Dlss5ComponentStatus {
        present: reshade_ok,
        version: reshade_ok.then(|| read_pe_file_version(&reshade_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(reshade_ok),
    };

    let dfc_addon = vault.join("dfc").join(DFC_ADDON);
    let dfc_cfg = vault.join("dfc").join(DFC_CFG);
    let dfc_nvngx = vault.join("dfc").join(DFC_NVNGX);
    let dfc_count = usize::from(dfc_addon.is_file() && is_valid_pe64_file(&dfc_addon))
        + usize::from(dfc_cfg.is_file() && is_valid_text_config(&dfc_cfg))
        + usize::from(dfc_nvngx.is_file() && is_valid_pe64_file(&dfc_nvngx));
    let dfc = Dlss5ComponentStatus {
        present: dfc_count == 3,
        version: (dfc_count == 3)
            .then(|| read_pe_file_version(&dfc_addon))
            .flatten(),
        nvidia_signed: None,
        file_count: dfc_count,
    };

    let feeder_path = feeder_dir(vault).join(FEEDER_ADDON);
    let feeder_ok = feeder_path.is_file() && is_valid_pe64_file(&feeder_path);
    let feeder = Dlss5ComponentStatus {
        present: feeder_ok,
        version: feeder_ok.then(|| read_pe_file_version(&feeder_path)).flatten(),
        nvidia_signed: None,
        file_count: usize::from(feeder_ok),
    };

    let (shader_files, has_pack_fx) = inspect_shader_pack(&vault.join("shaders"));
    let shaders = Dlss5ComponentStatus {
        present: has_pack_fx,
        version: None,
        nvidia_signed: None,
        file_count: shader_files,
    };

    let inspect_ngx = |name: &str| -> Dlss5ComponentStatus {
        match resolve_ngx_path(vault, rt_dir, name) {
            Some(path) => Dlss5ComponentStatus {
                present: true,
                version: read_pe_file_version(&path),
                nvidia_signed: Some(is_nvidia_signed(&path)),
                file_count: 1,
            },
            None => Dlss5ComponentStatus::default(),
        }
    };

    let ngx_dlss = inspect_ngx(NGX_DLSS);
    let ngx_dlssnr = inspect_ngx(NGX_DLSSNR);
    let ngx_dlssd = inspect_ngx(NGX_DLSSD);
    let ngx_dlssg = inspect_ngx(NGX_DLSSG);

    let mut missing = Vec::new();
    if !reshade.present {
        missing.push("reshade".to_string());
    }
    if !dfc.present {
        missing.push("dfc".to_string());
    }
    if !feeder.present {
        missing.push("feeder".to_string());
    }
    if !shaders.present {
        missing.push("shaders".to_string());
    }
    if !ngx_dlss.present {
        missing.push("ngx_dlss".to_string());
    }
    if !ngx_dlssnr.present {
        missing.push("ngx_dlssnr".to_string());
    }

    Dlss5Status {
        supported: cfg!(windows),
        ready: cfg!(windows) && missing.is_empty(),
        has_vault_files: vault_has_own_files(vault),
        vault_dir: vault.to_string_lossy().into_owned(),
        reshade,
        dfc,
        feeder,
        shaders,
        ngx_dlss,
        ngx_dlssnr,
        ngx_dlssd,
        ngx_dlssg,
        missing_components: missing,
    }
}

pub fn inspect_status() -> Dlss5Status {
    inspect_status_in(&dlss5_dir(), &runtimes_dir())
}

