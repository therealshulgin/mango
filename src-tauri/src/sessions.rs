//! 100% local play session history stored in `sessions.json` (no paths or personal data).

use crate::config;
use crate::models::PlaySession;
use std::path::Path;
use std::sync::Mutex;

const MAX_SESSIONS: usize = 5_000;
const MIN_SESSION_SECONDS: u64 = 10;

static SESSIONS_LOCK: Mutex<()> = Mutex::new(());

pub fn load_sessions_from(path: &Path) -> Vec<PlaySession> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn load_sessions() -> Vec<PlaySession> {
    let _guard = SESSIONS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_sessions_from(&config::sessions_path())
}

pub fn append_session_in(path: &Path, session: PlaySession) -> Result<(), String> {
    if session.duration_seconds < MIN_SESSION_SECONDS {
        return Ok(());
    }
    let mut sessions = load_sessions_from(path);
    sessions.push(session);
    if sessions.len() > MAX_SESSIONS {
        let drop_n = sessions.len() - MAX_SESSIONS;
        sessions.drain(0..drop_n);
    }
    let bytes = serde_json::to_vec(&sessions).map_err(|e| e.to_string())?;
    config::write_atomic(path, &bytes)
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
}
