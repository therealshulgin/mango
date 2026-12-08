use crate::ini_editor;
use crate::models::{AdapterKind, GameEntry, ModItem, ModListResponse};
use crate::scanner::path_within;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

const MAX_MOD_ZIP_FILES: usize = 25_000;
const MAX_MOD_ZIP_BYTES: u64 = 8 * 1024 * 1024 * 1024; // 8 GiB

pub fn resolve_mods_dir(game: &GameEntry) -> Option<PathBuf> {
    if let Some(m) = &game.mods_dir {
        if !m.trim().is_empty() {
            return Some(PathBuf::from(m));
        }
    }
    if matches!(
        game.adapter,
        AdapterKind::TotkRecomp | AdapterKind::DkbRecomp | AdapterKind::MkwRecomp
    ) {
        return Some(Path::new(&game.data_dir).join("mods"));
    }
    let fallback = Path::new(&game.data_dir).join("mods");
    if fallback.is_dir() {
        return Some(fallback);
    }
    None
}

/// Returns `(order_key, disabled_key, separator)` for recomps that natively track mod order & disable list in INI.
fn ini_mod_spec(game: &GameEntry) -> Option<(&'static str, &'static str, &'static str)> {
    game.ini_path.as_ref()?;
    match game.adapter {
        AdapterKind::TotkRecomp => Some(("mods/mods_order", "mods/mods_disabled", "|")),
        AdapterKind::DkbRecomp => Some(("files/mods_order", "files/mods_disabled", ",")),
        _ => None,
    }
}

fn is_windows_reserved_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim().to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn validate_mod_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 180
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || name != trimmed
        || trimmed.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
        })
        || is_windows_reserved_device(trimmed)
    {
        return Err("Nom de mod invalide.".into());
    }
    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err("Nom de mod invalide.".into()),
    }
}

/// Normalizes a candidate mod folder name during installation (e.g. replacing `,` for `DkbRecomp`
/// where `dkb.ini` splits mod lists on commas) and validates the resulting name.
fn normalize_install_mod_name(raw: &str, adapter: &AdapterKind) -> Result<String, String> {
    let mut cleaned = raw.trim().trim_end_matches(['.', ' ']).to_string();
    if *adapter == AdapterKind::DkbRecomp && cleaned.contains(',') {
        cleaned = cleaned
            .replace(',', " - ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    }
    validate_mod_name(&cleaned)?;
    Ok(cleaned)
}

/// Clears read-only file flags on Windows before deleting a directory tree.
fn remove_dir_clean(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if let Ok(meta) = fs::symlink_metadata(entry.path()) {
            let mut perms = meta.permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                let _ = fs::set_permissions(entry.path(), perms);
            }
        }
    }
    fs::remove_dir_all(dir).map_err(|e| format!("Impossible de nettoyer {} : {}", dir.display(), e))
}

fn dir_stats(dir: &Path) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if entry.path_is_symlink() {
            continue;
        }
        if entry.file_type().is_file() {
            files += 1;
            if let Ok(m) = entry.metadata() {
                size += m.len();
            }
        }
    }
    (size, files)
}

fn split_ini_list(raw: &str, sep: &str) -> Vec<String> {
    raw.split(sep)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn list_subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        out.push((name.to_string(), p));
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

/// Ensures pre-existing comma-named mod folders in `DkbRecomp` are renamed safely before writing `dkb.ini`.
fn ensure_ini_safe_mod_folder(
    mods_dir: &Path,
    adapter: &AdapterKind,
    mod_name: &str,
) -> Result<String, String> {
    if *adapter != AdapterKind::DkbRecomp || !mod_name.contains(',') {
        return Ok(mod_name.to_string());
    }
    let safe = normalize_install_mod_name(mod_name, adapter)?;
    let old_path = mods_dir.join(mod_name);
    let new_path = mods_dir.join(&safe);
    if old_path.is_dir() {
        if new_path.exists() {
            return Err(format!(
                "Renomme le dossier de mod « {} » (les virgules ne sont pas supportées dans dkb.ini et « {} » existe déjà).",
                mod_name, safe
            ));
        }
        fs::rename(&old_path, &new_path)
            .map_err(|e| format!("Impossible de renommer le mod sans virgule : {}", e))?;
    }
    Ok(safe)
}

pub fn list_game_mods(game: &GameEntry) -> Result<ModListResponse, String> {
    let Some(mods_dir) = resolve_mods_dir(game) else {
        return Ok(ModListResponse {
            mods_dir: None,
            uses_ini_order: false,
            mods: Vec::new(),
        });
    };

    let ini_spec = ini_mod_spec(game);
    let uses_ini_order = ini_spec.is_some();

    if !mods_dir.is_dir() {
        return Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order,
            mods: Vec::new(),
        });
    }

    if let Some((order_key, disabled_key, sep)) = ini_spec {
        let ini_path = Path::new(game.ini_path.as_deref().unwrap_or(""));
        let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
        let order_list = ini_map
            .get(&order_key.to_lowercase())
            .map(|s| split_ini_list(s, sep))
            .unwrap_or_default();
        let disabled_set: HashSet<String> = ini_map
            .get(&disabled_key.to_lowercase())
            .map(|s| {
                split_ini_list(s, sep)
                    .into_iter()
                    .map(|x| x.to_lowercase())
                    .collect()
            })
            .unwrap_or_default();

        let mut found_map: HashMap<String, (String, PathBuf)> = HashMap::new();
        for (name, path) in list_subdirs(&mods_dir) {
            found_map.insert(name.to_lowercase(), (name, path));
        }

        let mut ordered: Vec<(String, PathBuf)> = Vec::new();
        for name in order_list {
            if let Some(item) = found_map.remove(&name.to_lowercase()) {
                ordered.push(item);
            }
        }
        let mut remaining: Vec<(String, PathBuf)> = found_map.into_values().collect();
        remaining.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        ordered.extend(remaining);

        let mods = ordered
            .into_iter()
            .enumerate()
            .map(|(idx, (name, path))| {
                let (size_bytes, file_count) = dir_stats(&path);
                let enabled = !disabled_set.contains(&name.to_lowercase());
                ModItem {
                    id: name.clone(),
                    name,
                    path: path.to_string_lossy().to_string(),
                    enabled,
                    priority: idx + 1,
                    size_bytes,
                    file_count,
                }
            })
            .collect();

        Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order: true,
            mods,
        })
    } else {
        // Folder-based toggle via `.disabled/` subfolder
        let mut mods = Vec::new();
        let mut active_names_lc = HashSet::new();
        let mut prio = 1usize;

        for (name, path) in list_subdirs(&mods_dir) {
            let (size_bytes, file_count) = dir_stats(&path);
            active_names_lc.insert(name.to_lowercase());
            mods.push(ModItem {
                id: name.clone(),
                name,
                path: path.to_string_lossy().to_string(),
                enabled: true,
                priority: prio,
                size_bytes,
                file_count,
            });
            prio += 1;
        }

        let disabled_dir = mods_dir.join(".disabled");
        if disabled_dir.is_dir() {
            for (name, path) in list_subdirs(&disabled_dir) {
                if active_names_lc.contains(&name.to_lowercase()) {
                    continue;
                }
                let (size_bytes, file_count) = dir_stats(&path);
                mods.push(ModItem {
                    id: name.clone(),
                    name,
                    path: path.to_string_lossy().to_string(),
                    enabled: false,
                    priority: prio,
                    size_bytes,
                    file_count,
                });
                prio += 1;
            }
        }

        Ok(ModListResponse {
            mods_dir: Some(mods_dir.to_string_lossy().to_string()),
            uses_ini_order: false,
            mods,
        })
    }
}

pub fn set_mod_enabled(
    game: &GameEntry,
    mod_name: &str,
    enabled: bool,
) -> Result<ModListResponse, String> {
    validate_mod_name(mod_name)?;
    let mods_dir = resolve_mods_dir(game).ok_or("Aucun dossier de mods configuré pour ce jeu.")?;

    if let Some((_, disabled_key, sep)) = ini_mod_spec(game) {
        let effective_name = ensure_ini_safe_mod_folder(&mods_dir, &game.adapter, mod_name)?;
        let ini_path = Path::new(game.ini_path.as_deref().ok_or("Fichier .ini introuvable.")?);
        let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
        let mut disabled = ini_map
            .get(&disabled_key.to_lowercase())
            .map(|s| split_ini_list(s, sep))
            .unwrap_or_default();

        disabled.retain(|x| {
            !x.eq_ignore_ascii_case(mod_name) && !x.eq_ignore_ascii_case(&effective_name)
        });
        if !enabled {
            disabled.push(effective_name);
        }

        let mut updates = HashMap::new();
        updates.insert(disabled_key.to_string(), disabled.join(sep));
        ini_editor::write_ini_updates(ini_path, &updates)?;
    } else {
        let active_path = mods_dir.join(mod_name);
        let disabled_dir = mods_dir.join(".disabled");
        let disabled_path = disabled_dir.join(mod_name);
        if enabled {
            if disabled_path.is_dir() {
                if active_path.exists() {
                    return Err("Un mod actif porte déjà ce nom.".into());
                }
                fs::rename(&disabled_path, &active_path)
                    .map_err(|e| format!("Impossible d'activer le mod : {}", e))?;
            }
        } else if active_path.is_dir() {
            fs::create_dir_all(&disabled_dir).map_err(|e| e.to_string())?;
            if disabled_path.exists() {
                remove_dir_clean(&disabled_path)?;
            }
            fs::rename(&active_path, &disabled_path)
                .map_err(|e| format!("Impossible de désactiver le mod : {}", e))?;
        }
    }

    list_game_mods(game)
}

pub fn reorder_game_mods(
    game: &GameEntry,
    ordered_names: Vec<String>,
) -> Result<ModListResponse, String> {
    let mods_dir = resolve_mods_dir(game).ok_or("Aucun dossier de mods configuré pour ce jeu.")?;
    let mut sanitized_names = Vec::with_capacity(ordered_names.len());
    for n in &ordered_names {
        validate_mod_name(n)?;
        sanitized_names.push(ensure_ini_safe_mod_folder(&mods_dir, &game.adapter, n)?);
    }
    let Some((order_key, _, sep)) = ini_mod_spec(game) else {
        return list_game_mods(game);
    };
    let ini_path = Path::new(game.ini_path.as_deref().ok_or("Fichier .ini introuvable.")?);
    let mut updates = HashMap::new();
    updates.insert(order_key.to_string(), sanitized_names.join(sep));
    ini_editor::write_ini_updates(ini_path, &updates)?;
    list_game_mods(game)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in WalkDir::new(src).follow_links(false).into_iter().flatten() {
        if entry.path_is_symlink() {
            continue;
        }
        let rel = match entry.path().strip_prefix(src) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        let target = dst.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::copy(entry.path(), &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn purge_disabled_duplicate(mods_dir: &Path, mod_name: &str) -> Result<(), String> {
    let disabled_dup = mods_dir.join(".disabled").join(mod_name);
    if disabled_dup.exists() {
        remove_dir_clean(&disabled_dup)?;
    }
    Ok(())
}

pub fn install_mod_from_path(game: &GameEntry, source: &Path) -> Result<ModListResponse, String> {
    let mods_dir = resolve_mods_dir(game).ok_or("Aucun dossier de mods configuré pour ce jeu.")?;
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    if source.is_dir() {
        let raw_folder_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nom de dossier invalide.")?;
        let folder_name = normalize_install_mod_name(raw_folder_name, &game.adapter)?;
        let target = mods_dir.join(&folder_name);

        let src_canon = source.canonicalize().map_err(|e| e.to_string())?;
        if target.exists() {
            if let Ok(dst_canon) = target.canonicalize() {
                if src_canon == dst_canon {
                    return Err("Ce dossier de mod est déjà installé à cet emplacement.".into());
                }
            }
        }
        if path_within(&target, source) || path_within(source, &target) {
            return Err("Impossible de copier un dossier de mod dans lui-même.".into());
        }

        if target.exists() {
            remove_dir_clean(&target)?;
        }
        purge_disabled_duplicate(&mods_dir, &folder_name)?;
        copy_dir_recursive(source, &target)?;
        return list_game_mods(game);
    }

    if source.is_file() {
        let is_zip = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        if !is_zip {
            return Err("Format non supporté : sélectionne un fichier .zip ou un dossier de mod.".into());
        }

        let raw_stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mod")
            .trim();
        let stem = normalize_install_mod_name(raw_stem, &game.adapter)?;
        let tmp_dir = mods_dir.join(format!(".mango-tmp-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

        let extract_result = (|| -> Result<PathBuf, String> {
            let file = fs::File::open(source).map_err(|e| e.to_string())?;
            let mut archive =
                zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide : {}", e))?;
            if archive.len() > MAX_MOD_ZIP_FILES {
                return Err(format!(
                    "Archive ZIP refusée : trop d'entrées ({} > {}).",
                    archive.len(),
                    MAX_MOD_ZIP_FILES
                ));
            }

            let mut total_written: u64 = 0;
            let mut extracted_files: usize = 0;

            for i in 0..archive.len() {
                let entry = archive.by_index(i).map_err(|e| e.to_string())?;
                if entry.is_symlink() {
                    continue;
                }
                let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                if rel.components().next()
                    == Some(Component::Normal(std::ffi::OsStr::new("__MACOSX")))
                {
                    continue;
                }
                let out_path = tmp_dir.join(rel);
                if entry.is_dir() {
                    fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                } else {
                    if let Some(p) = out_path.parent() {
                        fs::create_dir_all(p).map_err(|e| e.to_string())?;
                    }
                    let remaining = MAX_MOD_ZIP_BYTES.saturating_sub(total_written);
                    let mut limited = entry.take(remaining.saturating_add(1));
                    let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
                    let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
                    total_written = total_written.saturating_add(n);
                    if total_written > MAX_MOD_ZIP_BYTES {
                        return Err("Archive ZIP refusée : taille décompressée maximale dépassée.".into());
                    }
                    extracted_files += 1;
                }
            }

            if extracted_files == 0 {
                return Err("L'archive ZIP ne contient aucun fichier de mod valide.".into());
            }

            let top_entries: Vec<PathBuf> = fs::read_dir(&tmp_dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .collect();

            let raw_content_names = ["romfs", "exefs", "cheats", "contents", "atmosphere"];
            if top_entries.len() == 1 && top_entries[0].is_dir() {
                let raw_inner = top_entries[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&stem);
                if !raw_content_names.contains(&raw_inner.to_lowercase().as_str()) {
                    let inner_name = normalize_install_mod_name(raw_inner, &game.adapter)
                        .unwrap_or_else(|_| stem.clone());
                    let target = mods_dir.join(&inner_name);
                    if target.exists() {
                        remove_dir_clean(&target)?;
                    }
                    purge_disabled_duplicate(&mods_dir, &inner_name)?;
                    if fs::rename(&top_entries[0], &target).is_err() {
                        copy_dir_recursive(&top_entries[0], &target)?;
                    }
                    return Ok(target);
                }
            }

            let target = mods_dir.join(&stem);
            if target.exists() {
                remove_dir_clean(&target)?;
            }
            purge_disabled_duplicate(&mods_dir, &stem)?;
            if fs::rename(&tmp_dir, &target).is_err() {
                copy_dir_recursive(&tmp_dir, &target)?;
            }
            Ok(target)
        })();

        if tmp_dir.exists() {
            let _ = remove_dir_clean(&tmp_dir);
        }
        extract_result?;
        return list_game_mods(game);
    }

    Err("Chemin de mod introuvable.".into())
}

pub fn delete_game_mod(game: &GameEntry, mod_name: &str) -> Result<ModListResponse, String> {
    validate_mod_name(mod_name)?;
    let mods_dir = resolve_mods_dir(game).ok_or("Aucun dossier de mods configuré pour ce jeu.")?;

    let active_path = mods_dir.join(mod_name);
    let disabled_path = mods_dir.join(".disabled").join(mod_name);
    if active_path.is_dir() {
        remove_dir_clean(&active_path)
            .map_err(|e| format!("Impossible de supprimer le mod : {}", e))?;
    }
    if disabled_path.is_dir() {
        remove_dir_clean(&disabled_path)
            .map_err(|e| format!("Impossible de supprimer le mod : {}", e))?;
    }

    // Prune deleted mod from INI lists if applicable
    if let Some((order_key, disabled_key, sep)) = ini_mod_spec(game) {
        if let Some(ini_str) = &game.ini_path {
            let ini_path = Path::new(ini_str);
            if ini_path.is_file() {
                let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
                let mut updates = HashMap::new();
                if let Some(raw_order) = ini_map.get(&order_key.to_lowercase()) {
                    let mut list = split_ini_list(raw_order, sep);
                    list.retain(|x| !x.eq_ignore_ascii_case(mod_name));
                    updates.insert(order_key.to_string(), list.join(sep));
                }
                if let Some(raw_dis) = ini_map.get(&disabled_key.to_lowercase()) {
                    let mut list = split_ini_list(raw_dis, sep);
                    list.retain(|x| !x.eq_ignore_ascii_case(mod_name));
                    updates.insert(disabled_key.to_string(), list.join(sep));
                }
                if !updates.is_empty() {
                    ini_editor::write_ini_updates(ini_path, &updates)?;
                }
            }
        }
    }

    list_game_mods(game)
}
