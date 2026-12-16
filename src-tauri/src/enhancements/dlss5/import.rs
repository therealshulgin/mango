//! The player's files taken into the vault, from a folder, a .zip, ReShade's installer or one file; or all of them taken out.

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TargetSlot {
    Pe64(&'static str),
    Cfg(&'static str),
    Shader(PathBuf),
}

pub(super) fn sanitize_relative_segments(parts: &[String]) -> Option<PathBuf> {
    if parts.is_empty() || parts.len() > 12 {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in parts {
        let trimmed = seg.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains(['/', '\\', ':', '\0'])
            || is_device_name(trimmed)
        {
            return None;
        }
        out.push(trimmed);
    }
    Some(out)
}

pub(super) fn classify_rel_path(rel_path: &Path) -> Option<TargetSlot> {
    let fname = rel_path.file_name()?.to_str()?;
    let low = fname.to_ascii_lowercase();
    let direct = match low.as_str() {
        "reshade64.dll" => Some(TargetSlot::Pe64("reshade/ReShade64.dll")),
        "deep-fried-chicken.addon64" => Some(TargetSlot::Pe64("dfc/deep-fried-chicken.addon64")),
        "deep-fried-chicken.cfg" => Some(TargetSlot::Cfg("dfc/deep-fried-chicken.cfg")),
        "deep-fried-chicken-nvngx.dll" => {
            Some(TargetSlot::Pe64("dfc/deep-fried-chicken-nvngx.dll"))
        }
        "dlss5-feed.addon64" => Some(TargetSlot::Pe64("feeder/dlss5-feed.addon64")),
        "dlss5-feed.cfg" => Some(TargetSlot::Cfg("feeder/dlss5-feed.cfg")),
        "nvngx_dlss.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlss.dll")),
        "nvngx_dlssnr.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssnr.dll")),
        "nvngx_dlssd.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssd.dll")),
        "nvngx_dlssg.dll" => Some(TargetSlot::Pe64("ngx/nvngx_dlssg.dll")),
        _ => None,
    };
    if direct.is_some() {
        return direct;
    }

    let ext = rel_path.extension()?.to_str()?.to_ascii_lowercase();
    if !SHADER_ALLOWED_EXTS.contains(&ext.as_str()) {
        return None;
    }

    let components: Vec<String> = rel_path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect();
    if components.is_empty() {
        return None;
    }

    // Use `rposition` so a parent folder named `Shaders` never swallows a nested `Textures/*.png`.
    if let Some(pos) = components
        .iter()
        .rposition(|s| s.eq_ignore_ascii_case("shaders") || s.eq_ignore_ascii_case("textures"))
    {
        let mut tail = components[pos..].to_vec();
        tail[0] = if tail[0].eq_ignore_ascii_case("shaders") {
            "Shaders".to_string()
        } else {
            "Textures".to_string()
        };
        if tail.len() >= 2 {
            let safe = sanitize_relative_segments(&tail)?;
            let slot = TargetSlot::Shader(Path::new("shaders").join(safe));
            return Some(slot);
        }
    }

    if matches!(ext.as_str(), "fx" | "fxh") {
        let safe = sanitize_relative_segments(&["Shaders".to_string(), fname.to_string()])?;
        let slot = TargetSlot::Shader(Path::new("shaders").join(safe));
        return Some(slot);
    }

    None
}

pub(super) fn install_candidate_file(
    src_file: &Path,
    slot: TargetSlot,
    vault: &Path,
    imported: &mut BTreeSet<String>,
) -> Result<(), String> {
    let meta = fs::metadata(src_file).map_err(|e| e.to_string())?;
    match slot {
        TargetSlot::Pe64(rel) => {
            if meta.len() > MAX_SINGLE_FILE_BYTES || !is_valid_pe64_file(src_file) {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(rel))?;
            imported.insert(
                Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel)
                    .to_string(),
            );
        }
        TargetSlot::Cfg(rel) => {
            if !is_valid_text_config(src_file) {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(rel))?;
            imported.insert(
                Path::new(rel)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(rel)
                    .to_string(),
            );
        }
        TargetSlot::Shader(rel) => {
            if meta.len() > 32 * 1024 * 1024 {
                return Ok(());
            }
            copy_file_atomic(src_file, &vault.join(&rel))?;
            imported.insert(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

pub(super) fn import_zip_file_into(
    zip_path: &Path,
    vault: &Path,
    total_budget: &mut u64,
    imported: &mut BTreeSet<String>,
) -> Result<(), String> {
    let mut file = fs::File::open(zip_path)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    // Pre-check EOCD entry count before ZipArchive::new allocates the central directory (NET-11)
    let declared = crate::updater::declared_zip_entries(&mut file)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    if declared > MAX_ZIP_ENTRIES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;

    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }

    let tmp_dir = vault.join(format!(".tmp-import-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_dir.display(), e))?;
    let _tmp_dir_guard = TempDirGuard(tmp_dir.clone());

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
        if entry.is_dir() {
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            if (mode & 0o170000) == 0o120000 {
                continue;
            }
        }
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let Some(slot) = classify_rel_path(&enclosed) else {
            continue;
        };
        if entry.size() > MAX_SINGLE_FILE_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }

        let tmp_file = tmp_dir.join(format!("part-{}.tmp", uuid::Uuid::new_v4().simple()));
        let _guard = TempPathGuard(tmp_file.clone());
        {
            let mut out = fs::File::create(&tmp_file)
                .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_file.display(), e))?;
            let mut limited = entry.by_ref().take(MAX_SINGLE_FILE_BYTES + 1);
            let mut buf = [0u8; 64 * 1024];
            let mut written = 0u64;
            loop {
                let n = limited
                    .read(&mut buf)
                    .map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
                if n == 0 {
                    break;
                }
                written = written.saturating_add(n as u64);
                if written > MAX_SINGLE_FILE_BYTES {
                    return Err("ZIP_TOO_LARGE".into());
                }
                *total_budget = total_budget.saturating_add(n as u64);
                if *total_budget > MAX_TOTAL_EXTRACT_BYTES {
                    return Err("ZIP_TOO_LARGE".into());
                }
                out.write_all(&buf[..n])
                    .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", tmp_file.display(), e))?;
            }
        }

        install_candidate_file(&tmp_file, slot, vault, imported)?;
    }
    Ok(())
}

pub(super) fn is_non_addon_reshade_setup(fname_lc: &str) -> bool {
    fname_lc.contains("reshade") && fname_lc.contains("setup") && !fname_lc.contains("addon")
}

/// Imports DLSS 5 components from a folder, `.zip`, `ReShade_Setup_*_Addon.exe`, or single file.
pub(crate) fn import_from_path_into(
    source: &Path,
    vault: &Path,
    rt_dir: &Path,
) -> Result<Dlss5ImportResult, String> {
    if !source.exists() {
        return Err("DLSS5_NO_FILES_FOUND".into());
    }
    fs::create_dir_all(vault)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{}", vault.display(), e))?;

    let mut imported = BTreeSet::new();
    let mut total_budget = 0u64;
    let mut saw_non_addon_reshade = false;

    if source.is_dir() {
        for entry in WalkDir::new(source)
            .max_depth(MAX_WALK_DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let p = entry.path();
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if ext == "zip" {
                let _ = import_zip_file_into(p, vault, &mut total_budget, &mut imported);
                continue;
            }
            if ext == "exe" {
                let fname_lc = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if is_non_addon_reshade_setup(&fname_lc) {
                    saw_non_addon_reshade = true;
                    continue;
                }
                if fname_lc.contains("reshade") && fname_lc.contains("addon") {
                    let _ = import_zip_file_into(p, vault, &mut total_budget, &mut imported);
                }
                continue;
            }
            if let Ok(rel) = p.strip_prefix(source) {
                if let Some(slot) = classify_rel_path(rel) {
                    install_candidate_file(p, slot, vault, &mut imported)?;
                }
            }
        }
    } else if source.is_file() {
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let fname_lc = source
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();

        if ext == "exe" {
            if is_non_addon_reshade_setup(&fname_lc) {
                return Err("DLSS5_RESHADE_NOT_ADDON".into());
            }
            import_zip_file_into(source, vault, &mut total_budget, &mut imported)?;
        } else if ext == "zip" {
            import_zip_file_into(source, vault, &mut total_budget, &mut imported)?;
        } else if let Some(slot) = classify_rel_path(source) {
            install_candidate_file(source, slot, vault, &mut imported)?;
        }
    }

    if imported.is_empty() {
        if saw_non_addon_reshade {
            return Err("DLSS5_RESHADE_NOT_ADDON".into());
        }
        return Err("DLSS5_NO_FILES_FOUND".into());
    }

    Ok(Dlss5ImportResult {
        imported_files: imported.into_iter().collect(),
        status: inspect_status_in(vault, rt_dir),
    })
}

pub fn import_from_path(source: &Path) -> Result<Dlss5ImportResult, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    if crate::emulation::switch_ini::is_unc_path(source) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    import_from_path_into(source, &dlss5_dir(), &runtimes_dir())
}

/// Removes all imported DLSS 5 binaries and shaders from the vault while keeping saved user profiles.
pub fn clear_vault_in(vault: &Path, rt_dir: &Path) -> Result<Dlss5Status, String> {
    for sub in ["reshade", "layer", "dfc", "feeder", "shaders", "ngx"] {
        let p = vault.join(sub);
        if p.exists() {
            retrying(|| fs::remove_dir_all(&p))
                .map_err(|e| format!("DELETE_FAILED|{}|{}", p.display(), e))?;
        }
    }
    if let Ok(entries) = fs::read_dir(vault) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(".tmp-import"))
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(inspect_status_in(vault, rt_dir))
}

pub fn clear_vault() -> Result<Dlss5Status, String> {
    clear_vault_in(&dlss5_dir(), &runtimes_dir())
}

