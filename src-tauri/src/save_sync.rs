//! Bring-Your-Own (BYO) folder save synchronization for multi-device setups (Windows PC,
//! Steam Deck, Linux desktop) using Syncthing, OneDrive, Google Drive, Nextcloud, or a NAS.
//!
//! Mango stays 100% local and credential-free: each game gets `<sync_dir>/<safe_game_id>/latest.zip`
//! + `meta.json` (SHA-256 + RFC 3339 timestamp). Pulling verifies the archive's checksum and creates
//! an automatic `pre-restore` local safety backup before touching any save files.

use crate::backups::{export_backup_zip, restore_from_verified_zip, sanitize_game_id};
use crate::config::write_atomic;
use crate::models::{GameEntry, SaveSyncStatus};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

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

fn latest_local_save_mtime(game: &GameEntry) -> Option<DateTime<Utc>> {
    let saves = game.saves_dir.as_deref().filter(|s| !s.trim().is_empty())?;
    let mut newest: Option<std::time::SystemTime> = None;
    for root in std::iter::once(saves).chain(game.extra_saves_paths.iter().map(String::as_str)) {
        let p = Path::new(root);
        if !p.exists() {
            continue;
        }
        for entry in WalkDir::new(p).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            if let Some(mtime) = entry.metadata().ok().and_then(|m| m.modified().ok()) {
                if newest.is_none_or(|n| mtime > n) {
                    newest = Some(mtime);
                }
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
    let slot = slot_dir(root, &game.id);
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

/// Exports `game`'s local saves into `<sync_root>/<safe_game_id>/latest.zip` + `meta.json`.
pub fn push_game_saves(game: &GameEntry, sync_root: &Path) -> Result<SaveSyncStatus, String> {
    if sync_root.as_os_str().is_empty() {
        return Err("SYNC_DIR_NOT_SET".into());
    }
    let slot = slot_dir(sync_root, &game.id);
    fs::create_dir_all(&slot)
        .map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", slot.display()))?;
    let zip_path = slot.join("latest.zip");
    let size_bytes = export_backup_zip(game, &zip_path)?;
    let sha256 = file_sha256(&zip_path)?;
    let now = Utc::now().to_rfc3339();
    let meta = SyncMeta {
        game_id: game.id.clone(),
        game_name: game.name.clone(),
        updated_at: now,
        sha256,
        size_bytes,
    };
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    write_atomic(&slot.join("meta.json"), &json)?;
    Ok(inspect_sync_status(game, Some(sync_root)))
}

/// Verifies `<sync_root>/<safe_game_id>/latest.zip` against `meta.json` and restores it safely
/// (Mango creates an automatic `pre-restore` local backup first before replacing local saves).
pub fn pull_game_saves(game: &GameEntry, sync_root: &Path) -> Result<SaveSyncStatus, String> {
    if sync_root.as_os_str().is_empty() {
        return Err("SYNC_DIR_NOT_SET".into());
    }
    let slot = slot_dir(sync_root, &game.id);
    let zip_path = slot.join("latest.zip");
    if !zip_path.is_file() {
        return Err("SYNC_NO_REMOTE".into());
    }
    let meta_path = slot.join("meta.json");
    if let Ok(text) = fs::read_to_string(&meta_path) {
        if let Ok(meta) = serde_json::from_str::<SyncMeta>(&text) {
            let actual = file_sha256(&zip_path)?;
            if !actual.eq_ignore_ascii_case(&meta.sha256) {
                return Err("SYNC_CHECKSUM_MISMATCH".into());
            }
        }
    }
    restore_from_verified_zip(game, &zip_path)?;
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
}
