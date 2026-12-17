//! Whether a game a manifest describes is built: what its preparation leaves, by the manifest's word
//! or by the files the projects Mango knows leave.

use super::*;

/// True when the game needs no preparation any more (zero false positives on repacks and builds
/// made by hand).
pub(super) fn already_built(
    adapter: &AdapterKind,
    dir: &Path,
    data_dir: &Path,
    exe_path: &Path,
    prepare_done: &[String],
) -> bool {
    let built_as_told = || match prepare_done.is_empty() {
        true => exe_path.is_file(),
        false => prepare_done.iter().all(|p| Path::new(p).exists()),
    };
    match adapter {
        // What the builders below leave has another name on Linux: their manifest tells
        _ if cfg!(not(windows)) => built_as_told(),
        AdapterKind::TotkRecomp => data_dir.join("totk.exe").is_file(),
        AdapterKind::DkbRecomp => data_dir.join("dkb.exe").is_file(),
        AdapterKind::MkwRecomp => {
            data_dir.join("mkwgame.dll").is_file()
                || data_dir.join("exefs").join("main").is_file()
        }
        AdapterKind::OdysseyRecomp => {
            dir.join("extracted").join("exefs").join("main").is_file()
                || data_dir.join("extracted").join("exefs").join("main").is_file()
                || dir.join("extracted").join("odyssey_game.dll").is_file()
                || data_dir.join("extracted").join("odyssey_game.dll").is_file()
                || data_dir.join("setup-done.txt").is_file()
        }
        _ => built_as_told(),
    }
}
