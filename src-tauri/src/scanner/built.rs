//! Whether a game a manifest describes is built: what its preparation leaves, by the manifest's word
//! or by the files the projects Mango knows leave.

use super::*;

/// True when the game needs no preparation any more (zero false positives on repacks and builds
/// made by hand). `plays`: what its builder plays, when the builder starts it.
pub(super) fn already_built(
    adapter: &AdapterKind,
    dir: &Path,
    data_dir: &Path,
    exe_path: &Path,
    prepare_done: &[String],
    plays: &[PathBuf],
) -> bool {
    let built_as_told = || match prepare_done.is_empty() {
        true => exe_path.is_file() && plays.iter().all(|p| p.exists()),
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

/// What a game started by its own builder plays of what its build makes: the builder is there before
/// anything is built, so its program alone tells nothing. Hookshot is built by `HookshotBuilder
/// --prepare … --out {install}/Hookshot` and starts as `HookshotBuilder --play {install}/Hookshot`:
/// without that folder, the builder ends at once, and says why to no one. What the start names
/// beside it (a folder made at the first start) is not asked for.
pub(super) fn what_its_builder_plays(
    exe_path: &Path,
    prepare_program: Option<&str>,
    launch_args: &[String],
    prepare_args: &[String],
    dir: &Path,
    data_dir: &Path,
) -> Vec<PathBuf> {
    if !prepare_program.is_some_and(|program| path_key(Path::new(program)) == path_key(exe_path)) {
        return Vec::new();
    }
    // The paths of the game's folder that arguments name, `--play <path>` or `--play=<path>`
    let named = |args: &[String]| -> Vec<PathBuf> {
        args.iter()
            .flat_map(|arg| [Some(arg.as_str()), arg.split_once('=').map(|(_, value)| value)])
            .flatten()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && (path.starts_with(dir) || path.starts_with(data_dir)))
            .filter(|path| path != dir && path != data_dir)
            .collect()
    };
    let made = named(prepare_args);
    named(launch_args)
        .into_iter()
        .filter(|path| made.iter().any(|built| path.starts_with(built)))
        .collect()
}
