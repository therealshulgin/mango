use crate::models::{
    AdapterKind, DiscoveredFolder, GameEntry, PrepareInputSpec, PrepareOptionSpec, SettingChoice,
    SettingDef,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
#[cfg(windows)]
use std::path::Prefix;
use std::path::{Component, Path, PathBuf};

mod paths;
mod naming;
mod built;
mod manifest;
mod known;
mod discovery;
mod presence;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
use self::paths::*;
#[allow(unused_imports)]
use self::naming::*;
#[allow(unused_imports)]
use self::manifest::*;
#[allow(unused_imports)]
use self::known::*;
#[allow(unused_imports)]
use self::discovery::*;
#[allow(unused_imports)]
use self::presence::*;
pub use self::discovery::{discover_recomp_folders, recomps_in};
pub(crate) use self::discovery::{fold_nested, likely_folders};
pub use self::discovery::{before_scan, reconcile_scan, scan_and_merge, sort_library};
pub(crate) use self::manifest::{read_text_capped, MAX_MANIFEST_BYTES};
pub use self::naming::infer_accent_and_platform_from_names;
pub use self::paths::is_allowed_game_path;
pub(crate) use self::paths::{fill_templates, game_folder, is_own_folder, path_key, SHARED_LOCAL_DIRS};
pub use self::paths::path_within;
pub use self::presence::{files_missing, refresh_presence};

/// A recomp whose preparation builds it from the player's files (dump, keys, options) for one
/// release: a new release is prepared again, by the player in the prepare wizard. On Windows, TotK
/// and DKB rebuild themselves after an update, with the setup they keep.
pub fn prepared_by_the_player(game: &GameEntry) -> bool {
    game.prepare_program.is_some()
        && match game.adapter {
            AdapterKind::MkwRecomp | AdapterKind::OdysseyRecomp | AdapterKind::RecompManifest => true,
            AdapterKind::TotkRecomp | AdapterKind::DkbRecomp => cfg!(not(windows)),
            _ => false,
        }
}

/// The `icon.png` a project leaves in its folder, which the scan takes for a cover: not the box of a
/// game the catalog knows. Savage Wind's sword stood for Breath of the Wild.
fn project_icon(game: &GameEntry, cover: &str) -> bool {
    let file = Path::new(cover);
    file.file_name().is_some_and(|name| name.eq_ignore_ascii_case("icon.png"))
        && [&game.install_dir, &game.data_dir]
            .iter()
            .any(|dir| !dir.is_empty() && file.starts_with(dir.as_str()))
        && crate::artwork::catalog_cover(game).is_some()
}

/// What a game's folder alone does not tell: where its project keeps its saves, when the catalog
/// knows (better than a manifest written for another launcher), and that it starts on files the player
/// has not given yet, or that its last build never went through. One that starts on a disc the catalog
/// names has nothing to prepare: its own
/// preparation would only note where the disc is, which Mango tells it at each start.
pub(crate) fn completed(mut game: GameEntry) -> GameEntry {
    let item = game.repo.as_deref().and_then(crate::catalog::find_by_repo);
    if let Some(saves) = item.as_ref().and_then(|item| crate::recomp_setup::known_saves(&game, item)) {
        if game.saves_dir.as_deref() != Some(saves.as_str()) {
            game.extra_saves_paths.clear();
        }
        game.saves_dir = Some(saves);
    }
    if item.is_some_and(|item| item.disc.is_some()) {
        game.needs_prepare &= !crate::system::is_program(Path::new(&game.exe_path));
    } else if game.prepare_program.is_some() {
        // A build begun and never gone through may have left the files that make it look built (`looks_built`, by the
        // same signs as a game ready to play): the player is told, and may play it all the same
        let told = if game.prepare_done.is_empty() {
            let (exe, dir, data_dir) = (PathBuf::from(&game.exe_path), Path::new(&game.install_dir), Path::new(&game.data_dir));
            let plays = built::what_its_builder_plays(&exe, game.prepare_program.as_deref(), &game.launch_args, &game.prepare_args, dir, data_dir);
            [vec![exe], plays].concat()
        } else {
            game.prepare_done.iter().map(PathBuf::from).collect()
        };
        game.needs_prepare |= crate::updater::waits_for_files(&game) || crate::updater::left_unfinished(&game.id, &told);
    }
    game
}

/// Carries user-owned fields (playtime, artwork, visibility, manual edits) from `prev` onto a fresh scan.
pub fn merge_one(mut fresh: GameEntry, prev: Option<GameEntry>) -> GameEntry {
    if fresh.cover_path.as_deref().is_some_and(|c| project_icon(&fresh, c)) {
        fresh.cover_path = None;
    }
    if let Some(old) = prev {
        // Known from its release's tag when its files do not tell it: without it, the update to
        // the version already there came back at every launch
        let version_unchanged =
            fresh.installed_version.is_none() || fresh.installed_version == old.installed_version;
        if fresh.installed_version.is_none() {
            fresh.installed_version = old.installed_version.clone();
        }
        if fresh.installed_release_tag.is_none() && version_unchanged {
            fresh.installed_release_tag = old.installed_release_tag.clone();
            fresh.installed_release_at = old.installed_release_at.clone();
        }
        // A preparation builds the game for one release: a new release has to be prepared again
        // before it plays. Entries from before this field count as prepared for their version.
        let prepared = old.prepared_version.clone().or_else(|| {
            (old.prepare_program.is_some() && !old.needs_prepare)
                .then(|| old.installed_version.clone())
                .flatten()
        });
        if prepared_by_the_player(&fresh)
            && prepared.is_some()
            && fresh.installed_version.is_some()
            && fresh.installed_version != prepared
        {
            fresh.needs_prepare = true;
        }
        // What an update knows when the library does not (entry_after_update)
        fresh.prepared_version = prepared.or(fresh.prepared_version);
        fresh.prepare_choice = old.prepare_choice;
        fresh.last_disc = old.last_disc;

        fresh.playtime_seconds = old.playtime_seconds;
        fresh.last_played = old.last_played;
        fresh.hidden = old.hidden;
        fresh.favorite = old.favorite;
        fresh.completion_status = old.completion_status;
        fresh.use_global_graphics = old.use_global_graphics;
        fresh.emulator_overrides = old.emulator_overrides;
        fresh.former_ids = old.former_ids;
        // A console nothing tells any more (its project left the catalog) stays the one known. The name of a series is a
        // guess: Kirby Air Ride left the GameCube for the Switch 2 (CAT-10)
        if !fresh.manual && told_accent_and_platform(fresh.repo.as_deref(), &fresh.name).is_none() {
            fresh.platform = old.platform.clone();
            fresh.accent_color = old.accent_color.clone();
        }
        if let Some(c) = old.cover_path {
            if Path::new(&c).is_file() && !project_icon(&fresh, &c) {
                fresh.cover_path = Some(c);
            }
        }
        if let Some(ic) = old.icon_path {
            if Path::new(&ic).is_file() {
                fresh.icon_path = Some(ic);
            }
        }
        // A project of the catalog keeps the catalog's repository: the manifest of a release it
        // installed must not choose where the next updates come from (NET-09). Another project of
        // the catalog is another game, which the player put in that folder instead, unless Mango's
        // marker says it is still the first one: a fork may name the project it comes from
        if let Some(item) = old.repo.as_deref().and_then(crate::catalog::find_by_repo) {
            let now = fresh.repo.as_deref().and_then(crate::catalog::find_by_repo);
            let marker = Path::new(&fresh.install_dir).join(crate::updater::INSTALL_MARKER);
            let marked = || fs::read_to_string(marker).is_ok_and(|m| m.trim().eq_ignore_ascii_case(&item.repo));
            if now.is_none_or(|now| now.id == item.id) || marked() {
                fresh.repo = Some(item.repo);
            }
        }
        if old.manual {
            fresh.manual = true;
            fresh.name = old.name;
            fresh.launch_args = old.launch_args;
            fresh.accent_color = old.accent_color;
            fresh.platform = old.platform;
            // Picked in its folder: installed in another one since, the game starts from there
            let moved = path_key(Path::new(&old.install_dir)) != path_key(Path::new(&fresh.install_dir));
            if !moved && !old.exe_path.trim().is_empty() && Path::new(&old.exe_path).is_file() {
                fresh.exe_path = old.exe_path;
            }
            if let Some(repo) = old.repo.filter(|r| !r.trim().is_empty()) {
                fresh.repo = Some(repo);
            }
            if let Some(ini) = old.ini_path.filter(|s| !moved && !s.trim().is_empty()) {
                fresh.ini_path = Some(ini);
            }
        }
    }
    completed(fresh)
}

/// What the player typed in the arguments of `game`, when they did: those its manifest gives are not
/// theirs, though saved with the rest of its sheet.
pub fn typed_arguments(game: &GameEntry) -> Option<Vec<String>> {
    if !game.manual {
        return None;
    }
    let told = scan_described_folder(Path::new(&game.install_dir)).map(|told| told.launch_args);
    if told.as_ref() == Some(&game.launch_args) {
        return None;
    }
    let added = game.launch_args.strip_prefix(told.unwrap_or_default().as_slice()).unwrap_or(&game.launch_args);
    Some(added.to_vec())
}

pub fn scan_single_folder(dir: &Path) -> Option<GameEntry> {
    detect_known_folder(dir)
}

/// The game `dir` tells of itself, by its manifest or a form Mango knows. Mango's install marker
/// is left out: it names the project, not which of the programs there is its own.
pub fn scan_described_folder(dir: &Path) -> Option<GameEntry> {
    detect_described_folder(dir)
}
