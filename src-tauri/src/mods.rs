use crate::ini_editor;
use crate::models::{AdapterKind, GameEntry, ModItem, ModListResponse};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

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

fn validate_mod_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err("Nom de mod invalide.".into());
    }
    Ok(())
}

fn dir_stats(dir: &Path) -> (u64, usize) {
    let mut size = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(dir).into_iter().flatten() {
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
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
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
        let mut prio = 1usize;

        for (name, path) in list_subdirs(&mods_dir) {
            let (size_bytes, file_count) = dir_stats(&path);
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
        let ini_path = Path::new(game.ini_path.as_deref().ok_or("Fichier .ini introuvable.")?);
        let ini_map = ini_editor::read_ini_map(ini_path).unwrap_or_default();
        let mut disabled = ini_map
            .get(&disabled_key.to_lowercase())
            .map(|s| split_ini_list(s, sep))
            .unwrap_or_default();

        disabled.retain(|x| !x.eq_ignore_ascii_case(mod_name));
        if !enabled {
            disabled.push(mod_name.to_string());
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
                let _ = fs::remove_dir_all(&disabled_path);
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
    for n in &ordered_names {
        validate_mod_name(n)?;
    }
    let Some((order_key, _, sep)) = ini_mod_spec(game) else {
        return list_game_mods(game);
    };
    let ini_path = Path::new(game.ini_path.as_deref().ok_or("Fichier .ini introuvable.")?);
    let mut updates = HashMap::new();
    updates.insert(order_key.to_string(), ordered_names.join(sep));
    ini_editor::write_ini_updates(ini_path, &updates)?;
    list_game_mods(game)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in WalkDir::new(src).into_iter().flatten() {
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

pub fn install_mod_from_path(game: &GameEntry, source: &Path) -> Result<ModListResponse, String> {
    let mods_dir = resolve_mods_dir(game).ok_or("Aucun dossier de mods configuré pour ce jeu.")?;
    fs::create_dir_all(&mods_dir).map_err(|e| e.to_string())?;

    if source.is_dir() {
        let folder_name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nom de dossier invalide.")?;
        validate_mod_name(folder_name)?;
        let target = mods_dir.join(folder_name);
        if target.exists() {
            let _ = fs::remove_dir_all(&target);
        }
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

        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mod")
            .trim()
            .to_string();
        let tmp_dir = mods_dir.join(format!(".mango-tmp-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

        let extract_result = (|| -> Result<PathBuf, String> {
            let file = fs::File::open(source).map_err(|e| e.to_string())?;
            let mut archive =
                zip::ZipArchive::new(file).map_err(|e| format!("Archive ZIP invalide : {}", e))?;
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
                let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                let out_path = tmp_dir.join(rel);
                if entry.is_dir() {
                    fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
                } else {
                    if let Some(p) = out_path.parent() {
                        fs::create_dir_all(p).map_err(|e| e.to_string())?;
                    }
                    let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                }
            }

            let top_entries: Vec<PathBuf> = fs::read_dir(&tmp_dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n != "__MACOSX")
                        .unwrap_or(true)
                })
                .collect();

            let raw_content_names = ["romfs", "exefs", "cheats", "contents", "atmosphere"];
            if top_entries.len() == 1 && top_entries[0].is_dir() {
                let inner_name = top_entries[0]
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&stem);
                if !raw_content_names.contains(&inner_name.to_lowercase().as_str()) {
                    let target = mods_dir.join(inner_name);
                    if target.exists() {
                        let _ = fs::remove_dir_all(&target);
                    }
                    if fs::rename(&top_entries[0], &target).is_err() {
                        copy_dir_recursive(&top_entries[0], &target)?;
                    }
                    return Ok(target);
                }
            }

            let target = mods_dir.join(&stem);
            if target.exists() {
                let _ = fs::remove_dir_all(&target);
            }
            if fs::rename(&tmp_dir, &target).is_err() {
                copy_dir_recursive(&tmp_dir, &target)?;
            }
            Ok(target)
        })();

        if tmp_dir.exists() {
            let _ = fs::remove_dir_all(&tmp_dir);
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
        fs::remove_dir_all(&active_path)
            .map_err(|e| format!("Impossible de supprimer le mod : {}", e))?;
    }
    if disabled_path.is_dir() {
        fs::remove_dir_all(&disabled_path)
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
                    let _ = ini_editor::write_ini_updates(ini_path, &updates);
                }
            }
        }
    }

    list_game_mods(game)
}
