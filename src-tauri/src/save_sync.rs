//! Bring-Your-Own (BYO) folder save synchronization for multi-device setups (Windows PC,
//! Steam Deck, Linux desktop) using Syncthing, OneDrive, Google Drive, Nextcloud, or a NAS.
//!
//! Mango stays 100% local and credential-free: each game gets `<sync_dir>/<safe_game_id>/latest.zip`
//! + `meta.json` (SHA-256 + RFC 3339 timestamp). Pulling verifies the archive's checksum and creates
//! an automatic `pre-restore` local safety backup before touching any save files.

use crate::backups::{
    export_backup_zip, restore_from_verified_zip, rom_hash, rom_save_files, sanitize_game_id,
    switch_save_title_id, switch_title_save_dirs,
};
use crate::config::{backups_dir, write_atomic};
use crate::models::{AdapterKind, GameEntry, SaveSyncStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

const MAX_SYNC_ZIP_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB (matches backups::RESTORABLE)

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncMeta {
    game_id: String,
    game_name: String,
    updated_at: String,
    sha256: String,
    size_bytes: u64,
}

fn slot_dir(sync_root: &Path, game_id: &str) -> PathBuf {
    sync_root.join(sanitize_game_id(game_id))
}

/// A game's folder in the shared folder is a plain folder there: a link put in its place by whoever
/// shares it (a junction, a symbolic link a sync tool brought) made Mango write the saves elsewhere.
fn slot_in_place(slot: &Path, sync_root: &Path) -> Result<(), String> {
    if crate::guards::stays_in_root_on_disk(slot, sync_root) {
        Ok(())
    } else {
        Err("SYNC_PATH_REFUSED".into())
    }
}

/// A game's name in the shared folder, the same on every device. A recomp's id comes from the folder
/// it was found in, another one on a Steam Deck than on a PC: its project's repository is the same.
/// An emulated game's id comes from its ROM or its disc.
fn sync_name(game: &GameEntry) -> String {
    let repo = game.repo.as_deref().map(crate::updater::repo_key).filter(|key| !key.is_empty());
    match repo {
        Some(key) if game.adapter != AdapterKind::Emulated => {
            // FNV-1a, as the ids made from a folder (`scanner::stable_id`)
            let mut hash: u64 = 0xcbf29ce484222325;
            for b in key.bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x100000001b3);
            }
            format!("repo-{hash:016x}")
        }
        _ => sanitize_game_id(&game.id),
    }
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("FILE_READ_FAILED|{}|{e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02X}")).collect())
}

/// Copies `src` to `dst` in a single read pass while computing its exact byte size and SHA-256
/// digest, eliminating any TOCTOU window between checksum verification and archive extraction.
fn copy_and_hash_limited(src: &Path, dst: &Path, max_bytes: u64) -> Result<(u64, String), String> {
    let mut reader =
        File::open(src).map_err(|e| format!("FILE_READ_FAILED|{}|{e}", src.display()))?;
    let mut writer =
        File::create(dst).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dst.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", src.display()))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > max_bytes {
            return Err("BACKUP_TOO_LARGE".into());
        }
        hasher.update(&buf[..n]);
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", dst.display()))?;
    }
    let _ = writer.sync_all();
    let digest = hasher.finalize();
    Ok((total, digest.iter().map(|b| format!("{b:02X}")).collect()))
}

fn is_hex64(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

fn latest_local_save_mtime(game: &GameEntry) -> Option<DateTime<Utc>> {
    let saves = game.saves_dir.as_deref().filter(|s| !s.trim().is_empty())?;
    let saves_path = Path::new(saves);
    let mut newest: Option<std::time::SystemTime> = None;
    let mut observe = |p: &Path| {
        if let Some(mtime) = fs::metadata(p).ok().and_then(|m| m.modified().ok()) {
            if newest.is_none_or(|n| mtime > n) {
                newest = Some(mtime);
            }
        }
    };

    // Scope Switch 1 / Switch 2 emulated games to their own Title ID folders inside the shared NAND
    if game.adapter == AdapterKind::Emulated
        && (game.platform == "Switch" || game.platform == "Switch 2")
    {
        let tid = switch_save_title_id(game).ok().flatten()?;
        for (_, _, dir) in switch_title_save_dirs(saves_path, &tid) {
            for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
                if !entry.path_is_symlink() && entry.file_type().is_file() {
                    observe(entry.path());
                }
            }
        }
        return newest.map(DateTime::<Utc>::from);
    }

    // Scope N64 emulated games to their own ROM save files, named after the ROM's hash: taken from
    // the ROM when the library has none, as for a backup. The library's alone left the saves here
    // unseen, and the shared copy always newer
    if game.adapter == AdapterKind::Emulated && game.platform == crate::emulation::library::PLATFORM
    {
        let hash = rom_hash(game).ok().flatten()?;
        for file in rom_save_files(saves_path, &hash) {
            observe(&file);
        }
        return newest.map(DateTime::<Utc>::from);
    }

    for root in std::iter::once(saves).chain(game.extra_saves_paths.iter().map(String::as_str)) {
        let p = Path::new(root);
        if !p.exists() {
            continue;
        }
        for entry in WalkDir::new(p).follow_links(false).into_iter().flatten() {
            if !entry.path_is_symlink() && entry.file_type().is_file() {
                observe(entry.path());
            }
        }
    }
    newest.map(DateTime::<Utc>::from)
}

/// Inspects the synchronization state between `game`'s local saves and `sync_root`.
pub fn inspect_sync_status(game: &GameEntry, sync_root: Option<&Path>) -> SaveSyncStatus {
    let Some(root) = sync_root.filter(|p| !p.as_os_str().is_empty()) else {
        return SaveSyncStatus {
            configured: false,
            remote_exists: false,
            remote_updated_at: None,
            remote_size_bytes: 0,
            local_updated_at: None,
            remote_newer: false,
            local_newer: false,
        };
    };

    let local_dt = latest_local_save_mtime(game);
    let slot = slot_dir(root, &sync_name(game));
    let zip_path = slot.join("latest.zip");
    let meta_path = slot.join("meta.json");

    if !zip_path.is_file() {
        return SaveSyncStatus {
            configured: true,
            remote_exists: false,
            remote_updated_at: None,
            remote_size_bytes: 0,
            local_updated_at: local_dt.map(|d| d.to_rfc3339()),
            remote_newer: false,
            local_newer: local_dt.is_some(),
        };
    }

    let meta: Option<SyncMeta> = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let remote_size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
    let remote_dt = meta
        .as_ref()
        .and_then(|m| DateTime::parse_from_rfc3339(&m.updated_at).ok())
        .map(|d| d.with_timezone(&Utc))
        .or_else(|| {
            fs::metadata(&zip_path)
                .and_then(|m| m.modified())
                .ok()
                .map(DateTime::<Utc>::from)
        });

    // Give a 2-second grace window for FAT/network filesystem mtime granularity
    let (remote_newer, local_newer) = match (local_dt, remote_dt) {
        (Some(loc), Some(rem)) => {
            let diff = rem.signed_duration_since(loc).num_seconds();
            (diff > 2, diff < -2)
        }
        (None, Some(_)) => (true, false),
        (Some(_), None) => (false, true),
        (None, None) => (false, false),
    };

    SaveSyncStatus {
        configured: true,
        remote_exists: true,
        remote_updated_at: remote_dt.map(|d| d.to_rfc3339()),
        remote_size_bytes,
        local_updated_at: local_dt.map(|d| d.to_rfc3339()),
        remote_newer,
        local_newer,
    }
}

/// True when the shared folder holds a save of `game` newer than this device's: the page asks which
/// one to play before the game starts, wherever it is started from.
pub fn newer_save_waits(game: &GameEntry, sync_dir: Option<&str>) -> bool {
    let Some(root) = sync_dir.map(str::trim).filter(|dir| !dir.is_empty()) else {
        return false;
    };
    if game.saves_dir.as_deref().is_none_or(|saves| saves.trim().is_empty()) {
        return false;
    }
    let status = inspect_sync_status(game, Some(Path::new(root)));
    status.remote_exists && status.remote_newer
}

/// Exports `game`'s local saves into `<sync_root>/<safe_game_id>/latest.zip` + `meta.json`.
pub fn push_game_saves(game: &GameEntry, sync_root: &Path) -> Result<SaveSyncStatus, String> {
    if sync_root.as_os_str().is_empty() {
        return Err("SYNC_DIR_NOT_SET".into());
    }
    let slot = slot_dir(sync_root, &sync_name(game));
    fs::create_dir_all(&slot)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", slot.display()))?;
    slot_in_place(&slot, sync_root)?;
    let zip_path = slot.join("latest.zip");
    let size_bytes = export_backup_zip(game, &zip_path)?;
    let sha256 = file_sha256(&zip_path)?;
    // Dated by what it holds, as the saves here are: dated by the sending, minutes after the game
    // saved, the copy was found newer than the very saves it holds at the next launch
    let saved_at = latest_local_save_mtime(game).unwrap_or_else(Utc::now).to_rfc3339();
    let meta = SyncMeta {
        game_id: sync_name(game),
        game_name: game.name.clone(),
        updated_at: saved_at,
        sha256,
        size_bytes,
    };
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    write_atomic(&slot.join("meta.json"), &json)?;
    Ok(inspect_sync_status(game, Some(sync_root)))
}

/// Verifies `<sync_root>/<safe_game_id>/latest.zip` against `meta.json` in fail-closed mode via
/// a single-pass local staging copy (zero TOCTOU against Syncthing/OneDrive), then restores safely
/// after creating a mandatory `pre-restore` local safety backup.
pub fn pull_game_saves(game: &GameEntry, sync_root: &Path) -> Result<SaveSyncStatus, String> {
    if sync_root.as_os_str().is_empty() {
        return Err("SYNC_DIR_NOT_SET".into());
    }
    let slot = slot_dir(sync_root, &sync_name(game));
    let zip_path = slot.join("latest.zip");
    if !zip_path.is_file() {
        return Err("SYNC_NO_REMOTE".into());
    }
    slot_in_place(&slot, sync_root)?;
    let meta_path = slot.join("meta.json");
    let text = fs::read_to_string(&meta_path).map_err(|_| "SYNC_CHECKSUM_MISMATCH".to_string())?;
    let meta: SyncMeta =
        serde_json::from_str(&text).map_err(|_| "SYNC_CHECKSUM_MISMATCH".to_string())?;
    if !is_hex64(&meta.sha256)
        || sanitize_game_id(&meta.game_id) != sync_name(game)
        || meta.size_bytes == 0
    {
        return Err("SYNC_CHECKSUM_MISMATCH".into());
    }

    // Freeze `latest.zip` into a private local temp file outside `sync_root` in one pass while
    // checking both byte length and SHA-256, so the sync daemon cannot mutate it mid-restore.
    let stage_root = backups_dir();
    fs::create_dir_all(&stage_root)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", stage_root.display()))?;
    let staged_zip = stage_root.join(format!(
        ".sync-pull-{}.zip",
        uuid::Uuid::new_v4().simple()
    ));

    let res = (|| -> Result<(), String> {
        let (actual_size, actual_sha) =
            copy_and_hash_limited(&zip_path, &staged_zip, MAX_SYNC_ZIP_BYTES)?;
        if actual_size != meta.size_bytes || !actual_sha.eq_ignore_ascii_case(&meta.sha256) {
            return Err("SYNC_CHECKSUM_MISMATCH".into());
        }
        restore_from_verified_zip(game, &staged_zip)?;
        Ok(())
    })();
    let _ = fs::remove_file(&staged_zip);
    res?;

    Ok(inspect_sync_status(game, Some(sync_root)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AdapterKind;
    use std::collections::HashMap;

    fn sample_game(id: &str, saves_dir: &Path) -> GameEntry {
        GameEntry {
            id: id.into(),
            name: "Sync Test Game".into(),
            platform: "Switch 2".into(),
            adapter: AdapterKind::RecompManifest,
            install_dir: saves_dir.parent().unwrap().to_string_lossy().into_owned(),
            data_dir: saves_dir.parent().unwrap().to_string_lossy().into_owned(),
            exe_path: String::new(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: None,
            installed_version: None,
            installed_release_tag: None,
            installed_release_at: None,
            game_version: None,
            ini_path: None,
            saves_dir: Some(saves_dir.to_string_lossy().into_owned()),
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
            rom: None,
            emulator_overrides: None,
            former_ids: Vec::new(),
        }
    }

    #[test]
    fn pushes_verifies_checksum_and_pulls_between_two_devices() {
        let root = std::env::temp_dir().join(format!("mango-sync-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud-folder");
        let pc_saves = root.join("pc/saves");
        let deck_saves = root.join("deck/saves");
        fs::create_dir_all(&pc_saves).unwrap();
        fs::create_dir_all(&deck_saves).unwrap();
        fs::write(pc_saves.join("slot1.sav"), b"progress-from-pc").unwrap();

        let pc_game = sample_game("sync-test-game", &pc_saves);
        let deck_game = sample_game("sync-test-game", &deck_saves);

        // Before push
        let st0 = inspect_sync_status(&pc_game, Some(&sync_dir));
        assert!(st0.configured && !st0.remote_exists && st0.local_newer);

        // Push from PC
        let st1 = push_game_saves(&pc_game, &sync_dir).unwrap();
        assert!(st1.remote_exists && st1.remote_size_bytes > 0);

        // Pull on Deck
        let st2 = pull_game_saves(&deck_game, &sync_dir).unwrap();
        assert!(st2.remote_exists);
        assert_eq!(fs::read(deck_saves.join("slot1.sav")).unwrap(), b"progress-from-pc");

        // Tampered remote archive must be refused by checksum check
        let remote_zip = slot_dir(&sync_dir, "sync-test-game").join("latest.zip");
        fs::write(&remote_zip, b"corrupted").unwrap();
        assert_eq!(
            pull_game_saves(&deck_game, &sync_dir).unwrap_err(),
            "SYNC_CHECKSUM_MISMATCH"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_emulated_n64_game_s_own_saves_are_seen_before_its_rom_was_hashed() {
        // The library knows no hash of the ROM until its dump is verified
        let root = std::env::temp_dir().join(format!("mango-sync-n64-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud-folder");
        let saves = root.join("gopher64/portable_data/data/saves");
        let rom_path = root.join("roms/Mario Kart 64 (Europe).z64");
        let mut rom = vec![0u8; 0x2000];
        rom[..4].copy_from_slice(&[0x80, 0x37, 0x12, 0x40]);
        rom[0x20..0x2D].copy_from_slice(b"MARIOKART64  ");
        fs::create_dir_all(rom_path.parent().unwrap()).unwrap();
        fs::create_dir_all(&saves).unwrap();
        fs::write(&rom_path, &rom).unwrap();
        let hash = crate::emulation::rom::sha256_z64(&rom_path).unwrap();
        let eep = saves.join(format!("MARIOKART64-{hash}.eep"));
        fs::write(&eep, b"sent").unwrap();
        let mut game = sample_game("n64-0000000000000001", &saves);
        game.adapter = AdapterKind::Emulated;
        game.platform = crate::emulation::library::PLATFORM.into();
        game.rom = Some(crate::models::RomRef {
            path: rom_path.to_string_lossy().into_owned(),
            game_code: "NKTP".into(),
            ..Default::default()
        });
        push_game_saves(&game, &sync_dir).unwrap();
        // Played again here since
        fs::write(&eep, b"played since").unwrap();

        let st = inspect_sync_status(&game, Some(&sync_dir));
        assert!(st.local_updated_at.is_some(), "a save of this device, not \"No local save\"");
        assert!(!st.remote_newer, "the shared copy is not the newer one");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_device_that_sent_its_save_does_not_find_the_shared_copy_newer() {
        // Saved at a save point, ten more minutes played, then sent as the game closed
        let root = std::env::temp_dir().join(format!("mango-sync-sent-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud-folder");
        let saves = root.join("pc/saves");
        fs::create_dir_all(&saves).unwrap();
        let slot = saves.join("slot1.sav");
        fs::write(&slot, b"progress").unwrap();
        let ten_minutes_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
        File::options().write(true).open(&slot).unwrap().set_modified(ten_minutes_ago).unwrap();
        let game = sample_game("sent-game", &saves);
        push_game_saves(&game, &sync_dir).unwrap();

        let next_launch = inspect_sync_status(&game, Some(&sync_dir));
        assert!(
            !next_launch.remote_newer && !next_launch.local_newer,
            "the same save on both sides: {:?} / {:?}",
            next_launch.remote_updated_at,
            next_launch.local_updated_at
        );
        // Played again here: the save of this device is the newer one
        fs::write(&slot, b"more progress").unwrap();
        assert!(inspect_sync_status(&game, Some(&sync_dir)).local_newer);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_link_in_the_shared_folder_is_never_followed() {
        // Whoever shares the folder put a link in the place of a game's folder
        let root = std::env::temp_dir().join(format!("mango-sync-link-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud-folder");
        let elsewhere = root.join("elsewhere");
        let saves = root.join("pc/saves");
        for dir in [&sync_dir, &elsewhere, &saves] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(saves.join("slot1.sav"), b"progress").unwrap();
        let game = sample_game("linked-game", &saves);
        let slot = slot_dir(&sync_dir, &game.id);
        #[cfg(windows)]
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&slot)
            .arg(&elsewhere)
            .output()
            .is_ok_and(|out| out.status.success());
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&elsewhere, &slot).is_ok();
        assert!(linked);

        let sent = push_game_saves(&game, &sync_dir);
        let written_elsewhere = fs::read_dir(&elsewhere).unwrap().count();
        // A copy waiting there is not taken either
        let other_sync = root.join("other-folder");
        push_game_saves(&game, &other_sync).unwrap();
        for name in ["latest.zip", "meta.json"] {
            fs::copy(slot_dir(&other_sync, &game.id).join(name), elsewhere.join(name)).unwrap();
        }
        fs::write(saves.join("slot1.sav"), b"kept").unwrap();
        let taken = pull_game_saves(&game, &sync_dir);
        let local = fs::read(saves.join("slot1.sav")).unwrap();

        let _ = fs::remove_dir(&slot);
        let _ = fs::remove_dir_all(crate::backups::game_backups_dir(&game.id));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(sent.unwrap_err(), "SYNC_PATH_REFUSED");
        assert_eq!(written_elsewhere, 0, "nothing written where the link leads");
        assert_eq!(taken.unwrap_err(), "SYNC_PATH_REFUSED");
        assert_eq!(local, b"kept");
    }

    #[test]
    fn a_recomp_meets_itself_in_the_shared_folder_from_another_device() {
        // Its id comes from its folder: C:\Users\<name>\Games\Mango on the PC, /home/deck/... on the Deck
        let root = std::env::temp_dir().join(format!("mango-sync-recomp-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud-folder");
        let (pc_saves, deck_saves) = (root.join("pc/saves"), root.join("deck/saves"));
        fs::create_dir_all(&pc_saves).unwrap();
        fs::create_dir_all(&deck_saves).unwrap();
        fs::write(pc_saves.join("slot0.sav"), b"pc-30h").unwrap();
        let mut pc = sample_game("game-cc0b7f3a894621cc", &pc_saves);
        pc.repo = Some("Lucas-blip-png/dkb-pc-recomp".into());
        let mut deck = sample_game("game-002e0fbb6fcfe4d8", &deck_saves);
        deck.repo = Some("https://github.com/lucas-blip-png/dkb-pc-recomp.git".into());

        push_game_saves(&pc, &sync_dir).unwrap();
        assert!(inspect_sync_status(&deck, Some(&sync_dir)).remote_exists);
        pull_game_saves(&deck, &sync_dir).unwrap();
        assert_eq!(fs::read(deck_saves.join("slot0.sav")).unwrap(), b"pc-30h");
        // A game known by no project keeps its own id there
        let mut unknown = deck.clone();
        unknown.repo = None;
        assert!(!inspect_sync_status(&unknown, Some(&sync_dir)).remote_exists);

        let _ = fs::remove_dir_all(crate::backups::game_backups_dir(&deck.id));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn switch_nand_sync_push_and_pull_isolate_titles_bit_for_bit() {
        // BLUE-BE-01: Sync push/pull on Switch 2 Game A never touches Game B on shared NAND
        let root = std::env::temp_dir().join(format!("mango-sync-sw2-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud");
        let pc_nand = root.join("pc/user/nand/user/save/0000000000000000");
        let deck_nand = root.join("deck/user/nand/user/save/0000000000000000");
        let prof = "AABBCCDDEEFF00112233445566778899";
        let dev = "00000000000000000000000000000000";
        let tid_a = "040074A01BF12000";
        let tid_b = "0400C3F00006E000";

        let put = |base: &Path, rel: &str, data: &[u8]| {
            let p = base.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
        };
        put(&pc_nand, &format!("{prof}/{tid_a}/slot.sav"), b"pc-dkb");
        put(&pc_nand, &format!("{dev}/{tid_a}/dev.sav"), b"pc-dkb-dev");
        put(&pc_nand, &format!("{prof}/{tid_b}/mkw.sav"), b"pc-mkw");
        put(&deck_nand, &format!("{prof}/{tid_a}/slot.sav"), b"deck-dkb-old");
        put(&deck_nand, &format!("{prof}/{tid_b}/mkw.sav"), b"deck-mkw-keep");

        let mk_game = |id: &str, nand: &Path, tid: &str| -> GameEntry {
            let mut g = sample_game(id, nand);
            g.adapter = AdapterKind::Emulated;
            g.rom = Some(crate::models::RomRef {
                path: nand.join(format!("{tid}.nsp")).to_string_lossy().into_owned(),
                game_code: tid.into(),
                sha256: None,
                size: 0,
                modified: 0,
                discs: Vec::new(),
                updates: Vec::new(),
                dlcs: Vec::new(),
                patch_version: None,
            });
            g
        };

        let pc_a = mk_game("sw2-sync-dkb", &pc_nand, tid_a);
        let deck_a = mk_game("sw2-sync-dkb", &deck_nand, tid_a);

        push_game_saves(&pc_a, &sync_dir).unwrap();
        pull_game_saves(&deck_a, &sync_dir).unwrap();

        assert_eq!(fs::read(deck_nand.join(format!("{prof}/{tid_a}/slot.sav"))).unwrap(), b"pc-dkb");
        assert_eq!(fs::read(deck_nand.join(format!("{dev}/{tid_a}/dev.sav"))).unwrap(), b"pc-dkb-dev");
        assert_eq!(
            fs::read(deck_nand.join(format!("{prof}/{tid_b}/mkw.sav"))).unwrap(),
            b"deck-mkw-keep",
            "Title B on shared NAND must remain intact after pulling Title A"
        );

        let _ = fs::remove_dir_all(crate::backups::game_backups_dir(&deck_a.id));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pull_game_saves_is_fail_closed_on_missing_or_tampered_meta() {
        // BLUE-BE-03: Missing, corrupt, mismatched game_id, or mismatched size_bytes meta.json
        // must reject pull_game_saves before modifying any local save file.
        let root = std::env::temp_dir().join(format!("mango-sync-failclosed-{}", uuid::Uuid::new_v4()));
        let sync_dir = root.join("cloud");
        let pc_saves = root.join("pc/saves");
        let deck_saves = root.join("deck/saves");
        fs::create_dir_all(&pc_saves).unwrap();
        fs::create_dir_all(&deck_saves).unwrap();
        fs::write(pc_saves.join("slot1.sav"), b"remote-data").unwrap();
        fs::write(deck_saves.join("slot1.sav"), b"local-keep").unwrap();

        let pc_game = sample_game("failclosed-game", &pc_saves);
        let deck_game = sample_game("failclosed-game", &deck_saves);
        push_game_saves(&pc_game, &sync_dir).unwrap();

        let slot = slot_dir(&sync_dir, "failclosed-game");
        let meta_path = slot.join("meta.json");
        let orig_meta: SyncMeta = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();

        // 1. Missing meta.json
        fs::remove_file(&meta_path).unwrap();
        assert_eq!(pull_game_saves(&deck_game, &sync_dir).unwrap_err(), "SYNC_CHECKSUM_MISMATCH");
        assert_eq!(fs::read(deck_saves.join("slot1.sav")).unwrap(), b"local-keep");

        // 2. Corrupt JSON
        fs::write(&meta_path, b"{not valid json").unwrap();
        assert_eq!(pull_game_saves(&deck_game, &sync_dir).unwrap_err(), "SYNC_CHECKSUM_MISMATCH");
        assert_eq!(fs::read(deck_saves.join("slot1.sav")).unwrap(), b"local-keep");

        // 3. Wrong game_id
        let mut wrong_id = orig_meta.clone();
        wrong_id.game_id = "other-game".into();
        fs::write(&meta_path, serde_json::to_vec(&wrong_id).unwrap()).unwrap();
        assert_eq!(pull_game_saves(&deck_game, &sync_dir).unwrap_err(), "SYNC_CHECKSUM_MISMATCH");
        assert_eq!(fs::read(deck_saves.join("slot1.sav")).unwrap(), b"local-keep");

        // 4. Wrong size_bytes
        let mut wrong_size = orig_meta;
        wrong_size.size_bytes += 1;
        fs::write(&meta_path, serde_json::to_vec(&wrong_size).unwrap()).unwrap();
        assert_eq!(pull_game_saves(&deck_game, &sync_dir).unwrap_err(), "SYNC_CHECKSUM_MISMATCH");
        assert_eq!(fs::read(deck_saves.join("slot1.sav")).unwrap(), b"local-keep");

        let _ = fs::remove_dir_all(crate::backups::game_backups_dir(&deck_game.id));
        let _ = fs::remove_dir_all(&root);
    }
}
