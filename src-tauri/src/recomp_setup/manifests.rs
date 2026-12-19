//! The manifests Mango gives the projects whose releases have none: Wind Waker HD's, and FaceShip's,
//! whose release is its setup program alone.

use super::*;
use crate::scanner::{read_text_capped, MAX_MANIFEST_BYTES};

fn setup_of(repo: &str) -> Option<Setup> {
    crate::catalog::find_by_repo(repo).and_then(|item| item.setup).and_then(|name| Setup::named(&name))
}

/// The programs of the project of `repo` that the release just laid in `dir`, the program `laid` alone,
/// replaces: FaceShip's setup programs before it, which an update would leave there one after another.
pub fn replaced_by(repo: &str, dir: &Path, laid: &str) -> Vec<PathBuf> {
    match setup_of(repo) {
        Some(Setup::FaceShip) => faceship::older_setups(dir, laid),
        _ => Vec::new(),
    }
}

/// Writes the manifest Mango has for the project of `repo`, whose release was just laid in `dir`, when
/// the release brings none: `laid`, its program when the release is that one alone. One that Mango wrote
/// is written again: it may know better. An error when it cannot be written: without it, the game cannot be
/// prepared.
pub fn lay_manifest(repo: &str, dir: &Path, laid: Option<&str>) -> Result<(), String> {
    let text = match setup_of(repo) {
        Some(Setup::WindWakerHd) => wiiu::wind_waker_hd(),
        Some(Setup::FaceShip) => match faceship::manifest(dir, laid) {
            Some(text) => text,
            None => return Ok(()),
        },
        _ => return Ok(()),
    };
    let path = dir.join("recomplauncher.json");
    let its_own = read_text_capped(&path, MAX_MANIFEST_BYTES).is_some_and(|text| !text.contains("\"written_by\": \"Mango\""));
    if its_own {
        return Ok(());
    }
    crate::guards::retrying(|| crate::config::write_atomic(&path, text.as_bytes()).map_err(std::io::Error::other)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faceship_gets_mangos_manifest_naming_its_setup() {
        let dir = std::env::temp_dir().join(format!("mango-manifest-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("recomplauncher.json");
        // Its release not laid yet: no setup program to name
        lay_manifest("tangerineturtle1/FaceShip", &dir, None).unwrap();
        assert!(!path.exists());
        std::fs::write(dir.join("FaceShip-Setup-v1.0.1-windows-x64.exe"), "MZ").unwrap();
        lay_manifest("tangerineturtle1/FaceShip", &dir, None).unwrap();
        let laid: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(laid["prepare"]["program"], serde_json::json!(["FaceShip-Setup-v1.0.1-windows-x64.exe"]));
        // Its next release, laid beside: the manifest names it
        std::fs::write(dir.join("FaceShip-Setup-v1.0.2-windows-x64.exe"), "MZ").unwrap();
        lay_manifest("tangerineturtle1/FaceShip", &dir, None).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("v1.0.2"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
