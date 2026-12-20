//! Per-game disk usage summary and safe per-game shader cache purging for both emulated titles
//! (Lichii, Eden, Dolphin, Cemu) and static recompilations.

use crate::models::{AdapterKind, GameEntry, GameStorageInfo};
use crate::scanner::path_within;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const MAX_WALK_ENTRIES: usize = 50_000;

fn path_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .take(MAX_WALK_ENTRIES)
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn is_hex_title_id(code: &str) -> bool {
    code.len() == 16 && code.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Resolves all real Cemu data/cache root directories where Wii U `shaderCache` may live
/// (game `data_dir`, portable `data_dir/portable`, resolved `cemu_dirs().1`, and Linux XDG/Flatpak
/// Cemu cache directories). Skips missing and symlinked roots.
pub(crate) fn wiiu_shader_cache_roots(game: &GameEntry) -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if !game.data_dir.trim().is_empty() {
        let base = PathBuf::from(&game.data_dir);
        candidates.push(base.join("portable"));
        candidates.push(base);
    }
    let (_, cemu_data) = crate::emulation::cemu_dirs();
    if !cemu_data.as_os_str().is_empty() {
        candidates.push(cemu_data);
    }
    #[cfg(not(windows))]
    {
        if let Some(cache) = dirs::cache_dir() {
            candidates.push(cache.join("Cemu"));
        }
        if let Some(home) = dirs::home_dir() {
            candidates.push(
                home.join(".var")
                    .join("app")
                    .join("info.cemu.Cemu")
                    .join("cache")
                    .join("Cemu"),
            );
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut roots = Vec::new();
    for dir in candidates {
        if dir.as_os_str().is_empty() || !dir.is_dir() {
            continue;
        }
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
            continue;
        }
        if seen.insert(crate::scanner::path_key(&dir)) {
            roots.push(dir);
        }
    }
    roots
}

/// Discovers per-game shader cache files or folders strictly belonging to `game` and confined
/// on disk (non-symlink) inside `game`'s own data/install/Cemu roots.
pub fn shader_cache_targets(game: &GameEntry) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    let mut push_confined = |p: PathBuf, root: &Path| {
        if p.as_os_str().is_empty() || root.as_os_str().is_empty() {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&p) else {
            return;
        };
        if meta.file_type().is_symlink() {
            return;
        }
        if !path_within(&p, root) || !crate::guards::stays_in_root_on_disk(&p, root) {
            return;
        }
        if seen_keys.insert(crate::scanner::path_key(&p)) {
            targets.push(p);
        }
    };

    if game.adapter == AdapterKind::Emulated {
        let code = game
            .rom
            .as_ref()
            .map(|r| r.game_code.trim())
            .unwrap_or_default();

        match game.platform.as_str() {
            "Switch 2" | "Switch" if is_hex_title_id(code) => {
                if game.data_dir.trim().is_empty() {
                    return targets;
                }
                let data = Path::new(&game.data_dir);
                if !data.is_dir() {
                    return targets;
                }
                // Lichii & Eden store per-title Vulkan/OpenGL shader caches under `<user>/shader/<tid_lower>`
                let lower = code.to_ascii_lowercase();
                let upper = code.to_ascii_uppercase();
                push_confined(data.join("shader").join(&lower), data);
                if upper != lower {
                    push_confined(data.join("shader").join(&upper), data);
                }
                push_confined(
                    data.join("shader")
                        .join("opengl")
                        .join("transferable")
                        .join(format!("{lower}.bin")),
                    data,
                );
            }
            "GameCube" | "Wii" if !code.is_empty() => {
                if game.data_dir.trim().is_empty() {
                    return targets;
                }
                let data = Path::new(&game.data_dir);
                if !data.is_dir() {
                    return targets;
                }
                // Dolphin names a game's caches after its 6-char disc ID: `Cache/<ID>.uidcache`, and
                // `Cache/Shaders/<API>-<type>-<ID>-<host config>.cache` (ShaderGenCommon.cpp)
                let prefix = code.to_ascii_uppercase();
                let inside = format!("-{prefix}-");
                let user_cache = data.join("user").join("Cache");
                for dir in [user_cache.clone(), user_cache.join("Shaders")] {
                    let Ok(entries) = fs::read_dir(&dir) else {
                        continue;
                    };
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
                        if name.starts_with(&prefix) || name.contains(&inside) {
                            push_confined(entry.path(), data);
                        }
                    }
                }
            }
            "Wii U" if is_hex_title_id(code) => {
                // Cemu stores transferable and Vulkan driver shader caches named by 16-hex title ID
                let lower = code.to_ascii_lowercase();
                for root in wiiu_shader_cache_roots(game) {
                    for sub in [
                        Path::new("shaderCache").join("transferable"),
                        Path::new("shaderCache").join("driver").join("vk"),
                    ] {
                        let dir = root.join(&sub);
                        let Ok(entries) = fs::read_dir(&dir) else {
                            continue;
                        };
                        for entry in entries.flatten() {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            if name.to_ascii_lowercase().starts_with(&lower) {
                                push_confined(entry.path(), &root);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    } else {
        // Static recompilations: common pipeline/shader cache files and folders inside data/install dir
        let roots: Vec<&Path> = [Path::new(&game.data_dir), Path::new(&game.install_dir)]
            .into_iter()
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
            .collect();
        for root in roots {
            for rel in [
                "shader_cache",
                "shadercache",
                "shaders_cache",
                "pipeline_cache.bin",
                "vk_pipeline_cache.bin",
            ] {
                push_confined(root.join(rel), root);
            }
        }
    }

    targets
}

/// Computes disk usage breakdown for `game` (game files/ROMs, saves, mods, and shader cache).
pub fn inspect_game_storage(game: &GameEntry) -> GameStorageInfo {
    let game_bytes = if game.adapter == AdapterKind::Emulated {
        if let Some(rom) = &game.rom {
            let mut total = path_size(Path::new(&rom.path));
            for extra in rom.discs.iter().chain(&rom.updates).chain(&rom.dlcs) {
                total = total.saturating_add(path_size(Path::new(extra)));
            }
            total
        } else {
            0
        }
    } else {
        path_size(Path::new(&game.install_dir))
    };

    let mut saves_bytes = if game.adapter == AdapterKind::Emulated
        && (game.platform == "Switch" || game.platform == "Switch 2")
    {
        match (
            game.saves_dir.as_deref(),
            crate::backups::switch_save_title_id(game).ok().flatten(),
        ) {
            (Some(s), Some(tid)) => crate::backups::switch_title_save_dirs(Path::new(s), &tid)
                .into_iter()
                .map(|(_, _, p)| path_size(&p))
                .fold(0u64, u64::saturating_add),
            _ => 0,
        }
    } else {
        game.saves_dir
            .as_deref()
            .map(|s| path_size(Path::new(s)))
            .unwrap_or(0)
    };
    for extra in &game.extra_saves_paths {
        saves_bytes = saves_bytes.saturating_add(path_size(Path::new(extra)));
    }

    let mods_bytes = game
        .mods_dir
        .as_deref()
        .map(|m| path_size(Path::new(m)))
        .unwrap_or(0);

    let targets = shader_cache_targets(game);
    let shader_cache_bytes: u64 = targets
        .iter()
        .map(|p| path_size(p))
        .fold(0u64, u64::saturating_add);

    GameStorageInfo {
        game_bytes,
        saves_bytes,
        mods_bytes,
        shader_cache_bytes,
        shader_cache_paths: targets
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    }
}

/// Safely deletes only the shader cache targets strictly located on disk inside `game`'s own data/install root.
pub fn clear_shader_cache(game: &GameEntry) -> Result<u64, String> {
    let mut roots: Vec<PathBuf> = [Path::new(&game.data_dir), Path::new(&game.install_dir)]
        .into_iter()
        .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
        .map(Path::to_path_buf)
        .collect();
    if game.adapter == AdapterKind::Emulated && game.platform == "Wii U" {
        roots.extend(wiiu_shader_cache_roots(game));
    }

    let targets = shader_cache_targets(game);
    let mut freed = 0u64;
    for target in targets {
        let Ok(meta) = fs::symlink_metadata(&target) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if !roots
            .iter()
            .any(|root| path_within(&target, root) && crate::guards::stays_in_root_on_disk(&target, root))
        {
            continue;
        }
        let bytes = path_size(&target);
        if meta.is_dir() {
            fs::remove_dir_all(&target)
                .map_err(|e| format!("DELETE_FAILED|{}|{}", target.display(), e))?;
        } else if meta.is_file() {
            fs::remove_file(&target)
                .map_err(|e| format!("DELETE_FAILED|{}|{}", target.display(), e))?;
        }
        freed = freed.saturating_add(bytes);
    }
    Ok(freed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RomRef;
    use std::collections::HashMap;

    fn sample_emulated(platform: &str, data_dir: &Path, rom_path: &Path, code: &str) -> GameEntry {
        GameEntry {
            id: format!("test-{code}"),
            name: "Test Game".into(),
            platform: platform.into(),
            adapter: AdapterKind::Emulated,
            install_dir: rom_path.parent().unwrap().to_string_lossy().into_owned(),
            data_dir: data_dir.to_string_lossy().into_owned(),
            exe_path: String::new(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: None,
            installed_version: None,
            installed_release_tag: None,
            installed_release_at: None,
            game_version: None,
            ini_path: None,
            saves_dir: None,
            extra_saves_paths: Vec::new(),
            mods_dir: None,
            logs_dir: None,
            cover_path: None,
            icon_path: None,
            accent_color: "#FF6B4A".into(),
            playtime_seconds: 0,
            last_played: None,
            settings_schema: Vec::new(),
            prepare_program: None,
            prepare_args: Vec::new(),
            prepare_label: None,
            prepare_done: Vec::new(),

            looks_built: false,
            prepare_inputs: Vec::new(),
            prepare_options: Vec::new(),
            prepare_env: HashMap::new(),
            needs_prepare: false,
            prepared_version: None,
            prepare_choice: None,
            last_disc: None,
            manual: false,
            hidden: false,
            favorite: false,
            completion_status: None,
            use_global_graphics: true,
            offline: false,
            missing_files: false,
            rom: Some(RomRef {
                path: rom_path.to_string_lossy().into_owned(),
                game_code: code.into(),
                sha256: None,
                size: 0,
                modified: 0,
                discs: Vec::new(),
                updates: Vec::new(),
                dlcs: Vec::new(),
                patch_version: None,
            }),
            emulator_overrides: None,
            former_ids: Vec::new(),
        }
    }

    #[test]
    fn inspects_and_purges_switch_and_dolphin_caches_without_touching_siblings() {
        let root = std::env::temp_dir().join(format!("mango-cache-{}", uuid::Uuid::new_v4()));

        // Switch 2 (Lichii) shader cache isolation
        let lichii_user = root.join("lichii/user");
        let own_shader = lichii_user.join("shader/040074a01bf12000");
        let other_shader = lichii_user.join("shader/010015100b514000");
        fs::create_dir_all(&own_shader).unwrap();
        fs::create_dir_all(&other_shader).unwrap();
        fs::write(own_shader.join("vulkan.bin"), vec![1u8; 4096]).unwrap();
        fs::write(other_shader.join("vulkan.bin"), vec![2u8; 2048]).unwrap();
        let rom = root.join("dumps/dkb.nsp");
        fs::create_dir_all(rom.parent().unwrap()).unwrap();
        fs::write(&rom, vec![9u8; 1024]).unwrap();

        let sw2 = sample_emulated("Switch 2", &lichii_user, &rom, "040074A01BF12000");
        let info = inspect_game_storage(&sw2);
        assert_eq!(info.game_bytes, 1024);
        assert_eq!(info.shader_cache_bytes, 4096);
        let freed = clear_shader_cache(&sw2).unwrap();
        assert_eq!(freed, 4096);
        assert!(!own_shader.exists());
        assert!(other_shader.join("vulkan.bin").is_file(), "sibling shader cache must stay untouched");

        // Dolphin Wii shader cache isolation
        let dolphin = root.join("dolphin");
        let d_shaders = dolphin.join("user/Cache/Shaders");
        fs::create_dir_all(&d_shaders).unwrap();
        fs::write(d_shaders.join("RMGE01-vulkan.cache"), vec![3u8; 3000]).unwrap();
        fs::write(d_shaders.join("GZ2P01-vulkan.cache"), vec![4u8; 5000]).unwrap();
        let wii_rom = root.join("dumps/galaxy.wbfs");
        fs::write(&wii_rom, vec![7u8; 512]).unwrap();
        let wii = sample_emulated("Wii", &dolphin, &wii_rom, "RMGE01");
        assert_eq!(inspect_game_storage(&wii).shader_cache_bytes, 3000);
        assert_eq!(clear_shader_cache(&wii).unwrap(), 3000);
        assert!(d_shaders.join("GZ2P01-vulkan.cache").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    /// Dolphin's own names (ShaderGenCommon.cpp, GetDiskShaderCacheFileName; ShaderCache.cpp,
    /// LoadPipelineUIDCache): the game ID sits between the shader type and the host config.
    #[test]
    fn dolphin_shader_caches_are_found_by_the_id_inside_their_names() {
        let root = std::env::temp_dir().join(format!("mango-cache-dolphin-{}", uuid::Uuid::new_v4()));
        let dolphin = root.join("dolphin");
        let cache = dolphin.join("user/Cache");
        let shaders = cache.join("Shaders");
        fs::create_dir_all(&shaders).unwrap();
        let own = [
            "Vulkan-specialized-pipeline-GZ2P01-04B2C1.cache",
            "Vulkan-uber-pipeline-GZ2P01-04B2C1.cache",
            "D3D-VS-GZ2P01-04B2C1.cache",
        ];
        for name in own {
            fs::write(shaders.join(name), vec![1u8; 1000]).unwrap();
        }
        fs::write(cache.join("GZ2P01.uidcache"), vec![2u8; 100]).unwrap();
        // Another game's, and the one every game shares
        let others = ["Vulkan-specialized-pipeline-GALE01-04B2C1.cache", "Vulkan-Pipeline-04B2C1.cache"];
        for name in others {
            fs::write(shaders.join(name), vec![3u8; 500]).unwrap();
        }
        let rom = root.join("dumps/Twilight Princess.rvz");
        fs::create_dir_all(rom.parent().unwrap()).unwrap();
        fs::write(&rom, vec![9u8; 64]).unwrap();
        let game = sample_emulated("GameCube", &dolphin, &rom, "GZ2P01");
        assert_eq!(inspect_game_storage(&game).shader_cache_bytes, 3100);
        assert_eq!(clear_shader_cache(&game).unwrap(), 3100);
        assert!(own.iter().all(|name| !shaders.join(name).exists()));
        assert!(!cache.join("GZ2P01.uidcache").exists());
        assert!(others.iter().all(|name| shaders.join(name).is_file()), "nothing else goes");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn wiiu_shader_cache_and_packs_dir_resolve_portable_and_linux_xdg_dirs() {
        let root = std::env::temp_dir().join(format!("mango-cache-wiiu-{}", uuid::Uuid::new_v4()));
        let cemu_root = root.join("cemu");
        let portable_vk = cemu_root.join("portable/shaderCache/driver/vk");
        let portable_tr = cemu_root.join("portable/shaderCache/transferable");
        fs::create_dir_all(&portable_vk).unwrap();
        fs::create_dir_all(&portable_tr).unwrap();

        let own_vk = portable_vk.join("00050000101c9500.bin");
        let own_tr = portable_tr.join("00050000101c9500_shaders.bin");
        let other_tr = portable_tr.join("000500001010ec00_shaders.bin");
        fs::write(&own_vk, vec![1u8; 2048]).unwrap();
        fs::write(&own_tr, vec![2u8; 4096]).unwrap();
        fs::write(&other_tr, vec![3u8; 1024]).unwrap();

        let rom = root.join("dumps/botw.wua");
        fs::create_dir_all(rom.parent().unwrap()).unwrap();
        fs::write(&rom, vec![9u8; 512]).unwrap();

        // Game's data_dir points to engine root (like wiiu_files writes); cache lives under portable/
        let wiiu = sample_emulated("Wii U", &cemu_root, &rom, "00050000101C9500");
        let info = inspect_game_storage(&wiiu);
        assert_eq!(info.shader_cache_bytes, 6144);
        assert_eq!(clear_shader_cache(&wiiu).unwrap(), 6144);
        assert!(!own_vk.exists() && !own_tr.exists());
        assert!(other_tr.is_file(), "other Wii U title shader cache must stay untouched");

        let _ = fs::remove_dir_all(&root);
    }
}
