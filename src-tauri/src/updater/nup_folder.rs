//! A whole game folder for a builder that cannot read a `.nup` whose newest title is not the whole
//! game (`crate::nup::SplitPackage`): made next to the `.nup` with the extraction tool the recomp
//! ships (`tools\nx2\nup.py`, run by its own Python, as its builder runs it), then reused.

use super::*;
use crate::guards::retrying;
use crate::nup::{self, NupTitle, SplitPackage};

/// Left in a folder Mango extracted: what it was made from, or `partial` while it is being made.
const STAMP: &str = crate::dumps::UNPACKED_STAMP;

/// The recomp's own extraction tool, when it ships one: its Python and `nup.py`.
fn extraction_tool(install_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let tools = install_dir.join("tools");
    let python = tools.join("python").join("python.exe");
    let script = tools.join("nx2").join("nup.py");
    (python.is_file() && script.is_file()).then_some((python, script))
}

/// How Mango makes these folders: a folder made another way is made again (2: each title after
/// the game is extracted on its own, then put over it).
const STAMP_FORMAT: u32 = 2;

/// What a finished folder was made from: the way it is made, the package's size and date, and
/// the titles taken.
fn stamp_of(package: &Path, plan: &SplitPackage) -> Option<String> {
    let meta = fs::metadata(package).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(format!("{} {} {} {:?}", STAMP_FORMAT, meta.len(), modified, plan))
}

fn stamp_in(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(STAMP))
        .ok()
        .map(|s| s.trim().to_string())
}

/// Whether preparing with `package` unpacks a whole folder of it beside it first, none being there yet:
/// what that writes is on the package's disk. Decided as `whole_game_folder` decides it.
pub(super) fn will_unpack(install_dir: &Path, package: &Path) -> bool {
    if extraction_tool(install_dir).is_none() {
        return false;
    }
    let Some(titles) = nup::titles(package) else {
        return false;
    };
    let Some(plan) = nup::split_package(&titles) else {
        return false;
    };
    let (Some(stamp), Some(_)) = (stamp_of(package, &plan), extraction_steps(&titles, &plan)) else {
        return false;
    };
    folder_for(package, &stamp).is_some_and(|(_, done)| !done)
}

/// Takes a folder of Mango's away, its stamp last: cut short half-way, it still says whose it is (P-5).
fn take_away(folder: &Path) -> std::io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries.flatten().filter(|entry| entry.file_name() != STAMP) {
        let path = entry.path();
        match entry.file_type()?.is_dir() {
            true => retrying(|| fs::remove_dir_all(&path))?,
            false => retrying(|| fs::remove_file(&path))?,
        }
    }
    retrying(|| fs::remove_dir_all(folder))
}

/// The folders a `.nup` was being unpacked in as Mango ended: gigabytes nothing would take away, beside the player's
/// games (P-5).
pub fn sweep_cut_unpackings() {
    for (game, folder) in super::history::cut_unpackings() {
        let partial = stamp_in(&folder).as_deref() == Some("partial");
        if !partial || take_away(&folder).is_ok() {
            super::history::unpacks_in(&game, None);
        }
    }
}

fn partial_of(folder: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", folder.display()))
}

/// Where the whole folder of this package goes: next to it, named after it, and whether it is
/// already there. A folder Mango did not make keeps its name: another one is taken.
pub(super) fn folder_for(package: &Path, stamp: &str) -> Option<(PathBuf, bool)> {
    let parent = package.parent()?;
    let stem = package.file_stem()?.to_string_lossy().to_string();
    (1..100).find_map(|n| {
        let name = if n == 1 { stem.clone() } else { format!("{} ({})", stem, n) };
        let folder = parent.join(name);
        let partial = partial_of(&folder);
        let ours_or_free = |p: &Path| !p.exists() || stamp_in(p).is_some();
        if !ours_or_free(&folder) || !ours_or_free(&partial) {
            return None;
        }
        Some((folder.clone(), stamp_in(&folder).as_deref() == Some(stamp)))
    })
}

/// How the tool is told which title to extract: its ID when no other title has it, else its
/// index, unless an earlier title's version reads as that same number (the tool would take it).
pub(super) fn title_arg(titles: &[NupTitle], index: usize) -> Option<String> {
    let title = titles.get(index)?;
    if titles.iter().filter(|t| t.id == title.id).count() == 1 {
        return Some(format!("{:016x}", title.id));
    }
    let clash = titles[..index].iter().any(|t| t.version as usize == index);
    (!clash).then(|| index.to_string())
}

/// What one extraction step makes of its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// The whole game: its exefs and romfs, straight into the folder.
    Game,
    /// An update: its exefs replaces the game's, its romfs files replace the game's.
    Update,
    /// An add-on: its romfs files go into `dlc/romfs`.
    Addon,
}

/// The steps that make the folder, in order: `(title index, title argument, step, message key)`.
pub(super) fn extraction_steps(
    titles: &[NupTitle],
    plan: &SplitPackage,
) -> Option<Vec<(usize, String, Step, &'static str)>> {
    let mut steps = vec![(plan.base, title_arg(titles, plan.base)?, Step::Game, "progress.nupGame")];
    for &u in &plan.updates {
        steps.push((u, title_arg(titles, u)?, Step::Update, "progress.nupUpdate"));
    }
    for &a in &plan.addons {
        steps.push((a, title_arg(titles, a)?, Step::Addon, "progress.nupAddon"));
    }
    Some(steps)
}

/// Puts what a step extracted on its own (`from`) over the folder. The tool keeps a file that is
/// already there with its size (to resume a cut extraction), so a title is never extracted
/// straight over another one: an update's v1.2.1 `RegionLangMask.txt` has the size of the
/// game's.
pub(super) fn merge_step(from: &Path, folder: &Path, step: Step) -> std::io::Result<()> {
    if step == Step::Update {
        let exefs = from.join("exefs");
        if exefs.is_dir() {
            let target = folder.join("exefs");
            if target.exists() {
                retrying(|| fs::remove_dir_all(&target))?;
            }
            retrying(|| fs::rename(&exefs, &target))?;
        }
    }
    let romfs = from.join("romfs");
    let into = match step {
        Step::Addon => folder.join("dlc").join("romfs"),
        _ => folder.join("romfs"),
    };
    for entry in walkdir::WalkDir::new(&romfs).follow_links(false) {
        let entry = entry.map_err(std::io::Error::other)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&romfs) else { continue };
        let target = into.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        if target.exists() {
            retrying(|| fs::remove_file(&target))?;
        }
        retrying(|| fs::rename(entry.path(), &target))?;
    }
    retrying(|| fs::remove_dir_all(from))
}

fn count_files(dir: &Path) -> usize {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .count()
}

/// The whole game folder to give the builder instead of `package`, when the package's newest
/// title is not the whole game and the recomp ships its extraction tool; `None` otherwise (the
/// `.nup` is then given as it is).
pub(super) async fn whole_game_folder(
    app: &AppHandle,
    preparing: &Preparing,
    game: &GameEntry,
    package: &Path,
) -> Result<Option<PathBuf>, String> {
    let install_dir = PathBuf::from(&game.install_dir);
    let Some((python, script)) = extraction_tool(&install_dir) else {
        return Ok(None);
    };
    let read = package.to_path_buf();
    let Some(titles) = tokio::task::spawn_blocking(move || nup::titles(&read))
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let Some(plan) = nup::split_package(&titles) else {
        return Ok(None);
    };
    let (Some(stamp), Some(steps)) = (stamp_of(package, &plan), extraction_steps(&titles, &plan))
    else {
        return Ok(None);
    };
    let Some((folder, done)) = folder_for(package, &stamp) else {
        return Ok(None);
    };
    if done {
        emit_progress(app, &game.id, &game.name, "build", 0.05, ProgressText::key("progress.nupAlreadyExtracted"), None, false);
        return Ok(Some(folder));
    }

    // Mango's own leftovers (an older package, an extraction cut short) make way
    let partial = partial_of(&folder);
    for old in [&folder, &partial] {
        if old.exists() {
            take_away(old).map_err(|e| format!("{} : {}", old.display(), e))?;
        }
    }
    fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    fs::write(partial.join(STAMP), "partial").map_err(|e| e.to_string())?;
    super::history::unpacks_in(&game.id, Some(&partial));

    let package_arg = package.to_string_lossy().to_string();
    let step_count = steps.len() as f64;
    for (i, (index, title, step, message)) in steps.into_iter().enumerate() {
        // The game straight into the folder; any other title on its own first, then over it
        let target = match step {
            Step::Game => partial.clone(),
            _ => partial.join(format!(".mango-step-{}", i)),
        };
        let mut args: Vec<String> = ["-I", "-u", "-X", "utf8"].iter().map(|s| s.to_string()).collect();
        args.push(script.to_string_lossy().to_string());
        args.push(package_arg.clone());
        args.push("--extract".into());
        args.push(target.to_string_lossy().to_string());
        args.push("--title".into());
        args.push(title);
        if step == Step::Addon {
            args.push("--only".into());
            args.push("romfs".into());
        }
        let start = 0.05 + 0.10 * i as f64 / step_count;
        emit_progress(app, &game.id, &game.name, "build", start, ProgressText::key(message), None, false);
        let ran = run_prepare_stream(
            app,
            preparing,
            &game.name,
            &python,
            &args,
            &HashMap::new(),
            &install_dir,
            start,
            start + 0.10 / step_count,
            ProgressText::key(message),
        )
        .await;
        // Exactly the title's romfs, or the tool took another title; then put over the game
        let checked = match ran {
            Ok(()) => {
                let want = titles[index].romfs_files;
                let (from, folder) = (target.clone(), partial.clone());
                tokio::task::spawn_blocking(move || {
                    let found = count_files(&from.join("romfs"));
                    if found != want || (step != Step::Addon && !from.join("exefs").is_dir()) {
                        return Err(format!("NUP_INCOMPLETE|{}|{}", found, want));
                    }
                    if step == Step::Game {
                        return Ok(());
                    }
                    merge_step(&from, &folder, step).map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r)
            }
            Err(e) => Err(e),
        };
        if let Err(e) = checked {
            // A disk it filled is measured before what filled it goes (P-6)
            let e = super::room::or_disk_full(e, &[partial.clone(), install_dir.clone(), std::env::temp_dir()]);
            let gone = partial.clone();
            if tokio::task::spawn_blocking(move || take_away(&gone)).await.is_ok_and(|done| done.is_ok()) {
                super::history::unpacks_in(&game.id, None);
            }
            return Err(e);
        }
    }

    fs::write(partial.join(STAMP), &stamp).map_err(|e| e.to_string())?;
    retrying(|| fs::rename(&partial, &folder)).map_err(|e| format!("{} : {}", folder.display(), e))?;
    super::history::unpacks_in(&game.id, None);
    emit_progress(app, &game.id, &game.name, "build", 0.15, ProgressText::key("progress.nupExtracted"), None, false);
    Ok(Some(folder))
}

#[cfg(all(test, windows))]
mod tests {
    use crate::guards::retrying;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;

    /// A background reader (an antivirus, the indexer) holds a just-extracted file open, then
    /// lets go: the promote rename fails at first and must go through on a retry (R2-EXEC-08).
    #[test]
    fn a_held_file_does_not_lose_the_extraction() {
        let root = std::env::temp_dir().join(format!("mango-nup-av-{}", uuid::Uuid::new_v4()));
        let part = root.join("Wonder.part");
        fs::create_dir_all(&part).unwrap();
        let child = part.join("romfs_file.bin");
        fs::write(&child, b"data").unwrap();
        let folder = root.join("Wonder");

        // Held with full share for ~250 ms, as a scanner would, then released
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2 | 0x4)
            .open(&child)
            .unwrap();
        // A bare rename right now fails with ACCESS_DENIED
        assert!(fs::rename(&part, &folder).is_err());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            drop(held);
        });
        // The retrying rename waits it out and succeeds
        retrying(|| fs::rename(&part, &folder)).unwrap();
        assert!(folder.join("romfs_file.bin").is_file());
        assert!(!part.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
