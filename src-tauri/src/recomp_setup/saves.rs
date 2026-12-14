//! Where a project of the catalog keeps the player's saves, when its own folder says nothing of it:
//! Mango then copies them before an update, and puts them back when asked.

use super::*;
use crate::scanner::{fill_templates, path_within, SHARED_LOCAL_DIRS};

/// A folder a catalog may name: below the game's own, or below one that a program of its own has
/// among the player's, never one shared with others, nor by the short name Windows gives it (`MICROS~1`).
pub fn is_place(raw: &str) -> bool {
    let Some((root, rest)) = raw.split_once('/') else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let first = parts[0].to_lowercase();
    parts.len() <= 5
        && parts.iter().all(|part| crate::catalog::is_safe_folder_name(part) && !part.contains('~'))
        && match root {
            "{install}" => true,
            "{config}" | "{local}" => !SHARED_LOCAL_DIRS.contains(&first.as_str()),
            _ => false,
        }
}

/// The saves folder of `game`, a project of `item`, which may name one for each region: the first that
/// holds something, else the first that is there, else the first named.
pub fn known(game: &GameEntry, item: &CatalogItem) -> Option<String> {
    let (install, data) = (Path::new(&game.install_dir), Path::new(&game.data_dir));
    let places: Vec<PathBuf> = item
        .saves
        .iter()
        .filter(|raw| is_place(raw))
        .map(|raw| PathBuf::from(fill_templates(raw, install, data).replace('/', std::path::MAIN_SEPARATOR_STR)))
        .filter(|place| place.is_absolute() && !path_within(install, place))
        .collect();
    // Opened from the game's sheet, the folder of another region is made, and stays empty
    let used = places.iter().find(|place| std::fs::read_dir(place).is_ok_and(|mut files| files.next().is_some()));
    let there = || places.iter().find(|place| place.is_dir());
    used.or_else(there).or(places.first()).map(|place| place.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalog_names_folders_of_the_projects_own_only() {
        for good in ["{install}/save", "{config}/TwilitRealm/Dusklight/EUR", "{local}/some-port/saves"] {
            assert!(is_place(good), "{good}");
        }
        for bad in [
            "{install}", "{config}/MICROS~1/Windows", "{config}/..", "{install}/../other", "{config}/Mozilla/Profiles", "{local}/Discord", "C:/Users",
            "/etc", "{home}/x", "{config}//x", "{install}/a/b/c/d/e/f", "saves", "",
        ] {
            assert!(!is_place(bad), "{bad}");
        }
    }

    #[test]
    fn the_saves_there_are_taken_first() {
        let install = std::env::temp_dir().join(format!("mango-recomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(install.join("JAP")).unwrap();
        let game: GameEntry = serde_json::from_value(json!({
            "id": "cat-test", "name": "Test", "platform": "GameCube", "adapter": "recomp_manifest",
            "install_dir": install, "data_dir": install, "exe_path": "", "launch_args": [], "launch_env": {},
            "accent_color": "#5650A8", "playtime_seconds": 0, "settings_schema": [], "prepare_args": [],
            "manual": false, "hidden": false,
        }))
        .unwrap();
        let mut item = crate::catalog::builtin_catalog().remove(0);
        item.saves = Vec::new();
        assert_eq!(known(&game, &item), None);
        item.saves = vec!["{install}/EUR".into(), "{install}/JAP".into()];
        assert_eq!(known(&game, &item).map(PathBuf::from), Some(install.join("JAP")));
        item.saves = vec!["{install}/EUR".into(), "{install}/USA".into()];
        assert_eq!(known(&game, &item).map(PathBuf::from), Some(install.join("EUR")), "nothing saved yet");
        // Both are there, the first one empty: the player plays the other region
        std::fs::create_dir_all(install.join("EUR")).unwrap();
        std::fs::write(install.join("JAP").join("card"), "1").unwrap();
        item.saves = vec!["{install}/EUR".into(), "{install}/JAP".into()];
        assert_eq!(known(&game, &item).map(PathBuf::from), Some(install.join("JAP")));
        let _ = std::fs::remove_dir_all(&install);
    }
}
