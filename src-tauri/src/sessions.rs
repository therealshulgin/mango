//! 100% local play session history stored in `sessions.json` (no paths or personal data).

use crate::config;
use crate::models::PlaySession;
use std::path::Path;
use std::sync::Mutex;

const MAX_SESSIONS: usize = 5_000;
const MAX_SESSIONS_BYTES: u64 = 16 * 1024 * 1024;
const MIN_SESSION_SECONDS: u64 = 10;

static SESSIONS_LOCK: Mutex<()> = Mutex::new(());

fn read_bounded_retrying(path: &Path) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let mut tries = 0u64;
    loop {
        match std::fs::File::open(path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_SESSIONS_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| format!("FILE_READ_FAILED|{}|{e}", path.display()))?;
                if bytes.len() as u64 > MAX_SESSIONS_BYTES {
                    return Err(format!("FILE_READ_FAILED|{}|file too large", path.display()));
                }
                return Ok(Some(bytes));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) if crate::guards::held_open(&e) && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150 * tries));
            }
            Err(e) => return Err(format!("FILE_READ_FAILED|{}|{e}", path.display())),
        }
    }
}

/// Parses `sessions.json` bytes with UTF-8 BOM tolerance and per-element recovery so one corrupted
/// record does not wipe the player's entire session history. Returns `(valid_sessions, had_corruption)`.
fn parse_sessions_resilient(bytes: &[u8]) -> (Vec<PlaySession>, bool) {
    let Ok(raw_text) = std::str::from_utf8(bytes) else {
        return (Vec::new(), !bytes.is_empty());
    };
    let text = raw_text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return (Vec::new(), false);
    }
    let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(text) else {
        return (Vec::new(), true);
    };
    let mut valid = Vec::with_capacity(items.len().min(MAX_SESSIONS));
    let mut had_corrupt = false;
    for item in items {
        match serde_json::from_value::<PlaySession>(item) {
            Ok(s) => valid.push(s),
            Err(_) => had_corrupt = true,
        }
    }
    if valid.len() > MAX_SESSIONS {
        let drop_n = valid.len() - MAX_SESSIONS;
        valid.drain(0..drop_n);
    }
    (valid, had_corrupt)
}

pub fn load_sessions_from(path: &Path) -> Vec<PlaySession> {
    let Ok(Some(bytes)) = read_bounded_retrying(path) else {
        return Vec::new();
    };
    parse_sessions_resilient(&bytes).0
}

pub fn load_sessions() -> Vec<PlaySession> {
    let _guard = SESSIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_sessions_from(&config::sessions_path())
}

pub fn append_session_in(path: &Path, session: PlaySession) -> Result<(), String> {
    if session.duration_seconds < MIN_SESSION_SECONDS {
        return Ok(());
    }
    let (mut sessions, had_corrupt) = match read_bounded_retrying(path)? {
        Some(bytes) => parse_sessions_resilient(&bytes),
        None => (Vec::new(), false),
    };
    if had_corrupt {
        crate::own_files::set_aside(path);
    }
    sessions.push(session);
    if sessions.len() > MAX_SESSIONS {
        let drop_n = sessions.len() - MAX_SESSIONS;
        sessions.drain(0..drop_n);
    }
    let bytes = serde_json::to_vec(&sessions).map_err(|e| e.to_string())?;
    config::write_atomic(path, &bytes)
}

/// The sessions played know the games by the ids they have now, `former` being the ones they had.
pub fn follow_games(former: &[(String, String)]) {
    let _guard = SESSIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    follow_in(&config::sessions_path(), former);
}

fn follow_in(path: &Path, former: &[(String, String)]) {
    let Ok(Some(bytes)) = read_bounded_retrying(path) else {
        return;
    };
    // One that cannot be read whole waits for the next session, which keeps it aside
    let (mut sessions, false) = parse_sessions_resilient(&bytes) else {
        return;
    };
    let mut changed = false;
    for session in &mut sessions {
        if let Some((_, to)) = former.iter().find(|(from, _)| *from == session.game_id) {
            session.game_id = to.clone();
            changed = true;
        }
    }
    if let (true, Ok(bytes)) = (changed, serde_json::to_vec(&sessions)) {
        let _ = config::write_atomic(path, &bytes);
    }
}

pub fn record_session(
    game_id: &str,
    game_name: &str,
    platform: &str,
    started_at: &str,
    ended_at: &str,
    duration_seconds: u64,
) {
    if duration_seconds < MIN_SESSION_SECONDS {
        return;
    }
    let _guard = SESSIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let session = PlaySession {
        game_id: game_id.to_string(),
        game_name: game_name.to_string(),
        platform: platform.to_string(),
        started_at: started_at.to_string(),
        ended_at: ended_at.to_string(),
        duration_seconds,
    };
    let _ = append_session_in(&config::sessions_path(), session);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_loads_and_ignores_short_sessions() {
        let root = std::env::temp_dir().join(format!("mango-sessions-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("sessions.json");

        // Sub-10s accidental start is ignored
        append_session_in(
            &file,
            PlaySession {
                game_id: "g1".into(),
                game_name: "Test".into(),
                platform: "Switch 2".into(),
                started_at: "2026-12-16T10:00:00Z".into(),
                ended_at: "2026-12-16T10:00:05Z".into(),
                duration_seconds: 5,
            },
        )
        .unwrap();
        assert!(load_sessions_from(&file).is_empty());

        // Real session is persisted atomically
        append_session_in(
            &file,
            PlaySession {
                game_id: "g1".into(),
                game_name: "Donkey Kong Bananza".into(),
                platform: "Switch 2".into(),
                started_at: "2026-12-16T10:00:00Z".into(),
                ended_at: "2026-12-16T10:30:00Z".into(),
                duration_seconds: 1800,
            },
        )
        .unwrap();
        let loaded = load_sessions_from(&file);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].duration_seconds, 1800);
        assert_eq!(loaded[0].game_id, "g1");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_sessions_follow_a_game_whose_folder_is_renamed() {
        let path = std::env::temp_dir().join(format!("mango-sessions-{}.json", uuid::Uuid::new_v4()));
        let session = |id: &str| PlaySession {
            game_id: id.into(),
            game_name: "Game".into(),
            platform: "Switch".into(),
            started_at: "2026-12-01T20:00:00Z".into(),
            ended_at: "2026-12-01T21:00:00Z".into(),
            duration_seconds: 3600,
        };
        for id in ["before", "other", "before"] {
            append_session_in(&path, session(id)).unwrap();
        }
        follow_in(&path, &[("before".into(), "now".into())]);
        let ids: Vec<String> = load_sessions_from(&path).into_iter().map(|s| s.game_id).collect();
        assert_eq!(ids, ["now", "other", "now"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn append_session_preserves_valid_entries_on_bom_or_partial_corruption_with_quarantine() {
        let root = std::env::temp_dir().join(format!("mango-sessions-bom-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("sessions.json");

        // UTF-8 BOM + one valid entry + one malformed entry
        let seeded = "\u{feff}[{\"game_id\":\"g1\",\"game_name\":\"Zelda\",\"platform\":\"Switch 2\",\"started_at\":\"2026-12-16T10:00:00Z\",\"ended_at\":\"2026-12-16T10:20:00Z\",\"duration_seconds\":1200},{\"broken\":true}]";
        std::fs::write(&file, seeded.as_bytes()).unwrap();

        append_session_in(
            &file,
            PlaySession {
                game_id: "g2".into(),
                game_name: "Mario".into(),
                platform: "Switch".into(),
                started_at: "2026-12-16T11:00:00Z".into(),
                ended_at: "2026-12-16T11:15:00Z".into(),
                duration_seconds: 900,
            },
        )
        .unwrap();

        let loaded = load_sessions_from(&file);
        assert_eq!(loaded.len(), 2, "valid session must survive partial corruption");
        assert_eq!(loaded[0].game_id, "g1");
        assert_eq!(loaded[1].game_id, "g2");

        // Quarantine backup created beside sessions.json
        let has_corrupt_bak = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("sessions.corrupt-"));
        assert!(has_corrupt_bak, "corrupt sessions.json should be quarantined");

        // Unreadable directory in place of sessions.json fails explicitly without clobbering
        let locked_dir = root.join("locked.json");
        std::fs::create_dir_all(&locked_dir).unwrap();
        let err = append_session_in(
            &locked_dir,
            PlaySession {
                game_id: "g3".into(),
                game_name: "Test".into(),
                platform: "N64".into(),
                started_at: "2026-12-16T12:00:00Z".into(),
                ended_at: "2026-12-16T12:10:00Z".into(),
                duration_seconds: 600,
            },
        )
        .unwrap_err();
        assert!(err.starts_with("FILE_READ_FAILED|"), "unexpected err: {err}");

        let _ = std::fs::remove_dir_all(&root);
    }
}
