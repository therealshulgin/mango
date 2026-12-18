//! The manifests Mango gives the projects whose releases have none: Wind Waker HD's, and FaceShip's,
//! whose release is its setup program alone.

use super::*;
use crate::scanner::{read_text_capped, MAX_MANIFEST_BYTES};

/// Writes the manifest Mango has for the project of `repo`, whose release was just laid in `dir`, when
/// the release brings none. One that Mango wrote is written again: it may know better.
pub fn lay_manifest(repo: &str, dir: &Path) {
    let setup = crate::catalog::find_by_repo(repo).and_then(|item| item.setup).and_then(|name| Setup::named(&name));
    let text = match setup {
        Some(Setup::WindWakerHd) => wiiu::wind_waker_hd(),
        Some(Setup::FaceShip) => match faceship::manifest(dir) {
            Some(text) => text,
            None => return,
        },
        _ => return,
    };
    let path = dir.join("recomplauncher.json");
    let its_own = read_text_capped(&path, MAX_MANIFEST_BYTES).is_some_and(|text| !text.contains("\"written_by\": \"Mango\""));
    if !its_own {
        if let Err(e) = crate::config::write_atomic(&path, text.as_bytes()) {
            eprintln!("[mango] manifest not written: {e}");
        }
    }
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
        lay_manifest("tangerineturtle1/FaceShip", &dir);
        assert!(!path.exists());
        std::fs::write(dir.join("FaceShip-Setup-v1.0.1-windows-x64.exe"), "MZ").unwrap();
        lay_manifest("tangerineturtle1/FaceShip", &dir);
        let laid: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(laid["prepare"]["program"], serde_json::json!(["FaceShip-Setup-v1.0.1-windows-x64.exe"]));
        // Its next release, laid beside: the manifest names it
        std::fs::write(dir.join("FaceShip-Setup-v1.0.2-windows-x64.exe"), "MZ").unwrap();
        lay_manifest("tangerineturtle1/FaceShip", &dir);
        assert!(std::fs::read_to_string(&path).unwrap().contains("v1.0.2"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
