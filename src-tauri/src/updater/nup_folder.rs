//! A whole game folder for a builder that cannot read a `.nup` whose newest title is not the whole
//! game (`crate::nup::SplitPackage`): made next to the `.nup` with the extraction tool the recomp
//! ships (`tools\nx2\nup.py`, run by its own Python, as its builder runs it), then reused.

use super::*;
use crate::nup::{self, NupTitle, SplitPackage};

/// Left in a folder Mango extracted: what it was made from, or `partial` while it is being made.
const STAMP: &str = ".mango-nup";

/// The recomp's own extraction tool, when it ships one: its Python and `nup.py`.
fn extraction_tool(install_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let tools = install_dir.join("tools");
    let python = tools.join("python").join("python.exe");
    let script = tools.join("nx2").join("nup.py");
    (python.is_file() && script.is_file()).then_some((python, script))
}

/// What a finished folder was made from: the package's size and date, and the titles taken.
fn stamp_of(package: &Path, plan: &SplitPackage) -> Option<String> {
    let meta = fs::metadata(package).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(format!("{} {} {:?}", meta.len(), modified, plan))
}

fn stamp_in(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(STAMP))
        .ok()
        .map(|s| s.trim().to_string())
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

/// The steps that make the folder: `(title argument, into dlc, romfs only, message)`.
pub(super) fn extraction_steps(
    titles: &[NupTitle],
    plan: &SplitPackage,
) -> Option<Vec<(String, bool, bool, &'static str)>> {
    let mut steps = vec![(title_arg(titles, plan.base)?, false, false, "Extraction du jeu")];
    for &u in &plan.updates {
        steps.push((title_arg(titles, u)?, false, false, "Extraction de la mise à jour"));
    }
    for &a in &plan.addons {
        steps.push((title_arg(titles, a)?, true, true, "Extraction du contenu additionnel"));
    }
    Some(steps)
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
        emit_progress(app, &game.id, &game.name, "build", 0.05, "Dossier du jeu déjà extrait", None, false, None);
        return Ok(Some(folder));
    }

    // Mango's own leftovers (an older package, an extraction cut short) make way
    let partial = partial_of(&folder);
    for old in [&folder, &partial] {
        if old.exists() {
            fs::remove_dir_all(old).map_err(|e| format!("{} : {}", old.display(), e))?;
        }
    }
    fs::create_dir_all(&partial).map_err(|e| e.to_string())?;
    fs::write(partial.join(STAMP), "partial").map_err(|e| e.to_string())?;

    let package_arg = package.to_string_lossy().to_string();
    let step_count = steps.len() as f64;
    for (i, (title, into_dlc, romfs_only, message)) in steps.into_iter().enumerate() {
        let target = if into_dlc { partial.join("dlc") } else { partial.clone() };
        let mut args: Vec<String> = ["-I", "-u", "-X", "utf8"].iter().map(|s| s.to_string()).collect();
        args.push(script.to_string_lossy().to_string());
        args.push(package_arg.clone());
        args.push("--extract".into());
        args.push(target.to_string_lossy().to_string());
        args.push("--title".into());
        args.push(title);
        if romfs_only {
            args.push("--only".into());
            args.push("romfs".into());
        }
        let start = 0.05 + 0.10 * i as f64 / step_count;
        emit_progress(app, &game.id, &game.name, "build", start, message, None, false, None);
        let ran = run_prepare_stream(
            app,
            &game.id,
            &game.name,
            &python,
            &args,
            &HashMap::new(),
            &install_dir,
            start,
            start + 0.10 / step_count,
        )
        .await;
        // The game itself first: exactly its romfs, or the tool took another title
        let checked = match ran {
            Ok(()) if i == 0 => {
                let want = titles[plan.base].romfs_files;
                let romfs = partial.join("romfs");
                let found = tokio::task::spawn_blocking(move || count_files(&romfs))
                    .await
                    .unwrap_or(0);
                if found == want && partial.join("exefs").is_dir() {
                    Ok(())
                } else {
                    Err(format!(
                        "Extraction du jeu incomplète : {} fichiers de romfs sur {}.",
                        found, want
                    ))
                }
            }
            other => other,
        };
        if let Err(e) = checked {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }
    }

    fs::write(partial.join(STAMP), &stamp).map_err(|e| e.to_string())?;
    fs::rename(&partial, &folder).map_err(|e| format!("{} : {}", folder.display(), e))?;
    emit_progress(app, &game.id, &game.name, "build", 0.15, "Dossier du jeu extrait", None, false, None);
    Ok(Some(folder))
}
