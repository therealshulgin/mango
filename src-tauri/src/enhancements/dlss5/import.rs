//! The player's files taken into the vault, whatever brings them: folders, archives, ReShade's installer or files
//! alone (`brought`), each recognized by what it holds (`plan`). Nothing the player brings is refused, and nothing
//! the vault has is lost for a file brought alone. Each part takes the place of the one before it whole and is
//! written down at once, so that an import cut short leaves the vault telling the truth. Or all of it taken out
//! again.

use super::brought::*;
use super::index::*;
use super::plan::*;
use super::*;

/// `new` in the place of `target`, whole: the old one set aside first, put back if the new one cannot take it, or by
/// the next look at the vault if Mango ended in between (`sweep_leftovers`).
fn swap_in(new: &Path, target: &Path, vault: &Path) -> Result<(), String> {
    let failed = |path: &Path, e: std::io::Error| format!("FILE_WRITE_FAILED|{}|{e}", path.display());
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| failed(parent, e))?;
    }
    let had = target.exists();
    let away = vault.join(format!(".old-{}", uuid::Uuid::new_v4().simple()));
    let aside = away.join(target.strip_prefix(vault).unwrap_or(Path::new("part")));
    if had {
        let made = aside.parent().map_or(Ok(()), fs::create_dir_all);
        if let Err(e) = made.and_then(|()| retrying(|| fs::rename(target, &aside))) {
            let _ = fs::remove_dir_all(&away);
            return Err(failed(target, e));
        }
    }
    if let Err(e) = retrying(|| fs::rename(new, target)) {
        if had && retrying(|| fs::rename(&aside, target)).is_ok() {
            let _ = fs::remove_dir_all(&away);
        }
        return Err(failed(target, e));
    }
    if had {
        let _ = retrying(|| fs::remove_dir_all(&away));
    }
    Ok(())
}

/// What an import cut short left behind: its folder of work, gigabytes sometimes, and the part it was replacing, put
/// back when nothing took its place. By whoever holds `VAULT_LOCK`: no import is going on (D-17).
pub(super) fn sweep_leftovers(vault: &Path) {
    for entry in fs::read_dir(vault).into_iter().flatten().flatten() {
        let (name, path) = (entry.file_name().to_string_lossy().to_string(), entry.path());
        if name.starts_with(".old-") {
            let addons = fs::read_dir(path.join("addons")).into_iter().flatten().flatten().map(|addon| PathBuf::from("addons").join(addon.file_name()));
            for part in [PathBuf::from("dfc"), PathBuf::from("reshade")].into_iter().chain(addons) {
                let (old, place) = (path.join(&part), vault.join(&part));
                if old.is_dir() && !place.exists() {
                    let _ = place.parent().map(fs::create_dir_all);
                    let _ = fs::rename(&old, &place);
                }
            }
        }
        if name.starts_with(".old-") || name.starts_with(".tmp-import") {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

/// `files` copied under `out`, each at its place; over those of `current`, a folder of the vault, when there is one.
fn lay_out(files: &Placed, current: Option<&Path>, out: &Path) -> Result<(), String> {
    for path in current.map(files_under).unwrap_or_default() {
        if let Some(rel) = current.and_then(|current| path.strip_prefix(current).ok()) {
            link_or_copy(&path, &out.join(rel))?;
        }
    }
    for (from, rel) in files {
        copy_file_atomic(from, &out.join(rel))?;
    }
    Ok(())
}

/// Which of Deep Fried Chicken's files are not as its list prints them: those just brought looked at, the others as
/// they were known.
fn altered_now(vault: &Path, brought: &Placed, before: &[String]) -> Vec<String> {
    let dir = vault.join("dfc");
    let Some(manifest) = read_dfc_manifest(&dir.join(DFC_MANIFEST)) else {
        return Vec::new();
    };
    let new = |rel: &str| brought.iter().any(|(_, at)| at.to_string_lossy().replace('\\', "/").eq_ignore_ascii_case(rel));
    let is_altered = |rel: &str, print: &str| match new(rel) {
        true => safe_join(&dir, rel).is_some_and(|path| {
            crate::emulation::engine::sha256_file(&path).is_ok_and(|here| !here.eq_ignore_ascii_case(print))
        }),
        false => before.iter().any(|known| known == rel),
    };
    manifest.own_files().filter(|(rel, print)| is_altered(rel, print)).map(|(rel, _)| rel.to_string()).collect()
}

/// Deep Fried Chicken put in the vault. What its list names and was not brought stays when the vault has it as
/// printed; a file of it alone is laid over the rest (D-1).
fn keep_dfc(found: &DfcFound, work: &Path, vault: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let (dir, out) = (vault.join("dfc"), work.join("out").join("dfc"));
    let before = index.dfc.clone().unwrap_or_default();
    let mut files = found.files.clone();
    for (rel, print) in &found.not_brought {
        let had = safe_join(&dir, rel).filter(|path| path.is_file());
        let same = had.filter(|path| crate::emulation::engine::sha256_file(path).is_ok_and(|here| here.eq_ignore_ascii_case(print)));
        if let (Some(from), Some(to)) = (same, safe_join(Path::new(""), rel)) {
            files.push((from, to));
        }
    }
    lay_out(&files, (!found.whole).then_some(dir.as_path()), &out)?;
    if let Some(manifest) = &found.manifest {
        copy_file_atomic(manifest, &out.join(DFC_MANIFEST))?;
    }
    swap_in(&out, &dir, vault)?;
    let known: &[String] = if found.whole { &[] } else { &before.altered };
    index.dfc = Some(DfcKept { altered: altered_now(vault, &files, known), ..found.kept.clone() });
    index.dfc = dfc_there(vault, index);
    // From 7.0, DFC works alone and asks for the feeders and neural tools beside it to go: they stay, switched off.
    // Before, it does nothing without its feeder: back to one, it is on again (D-6)
    if found.whole {
        let alone = dfc_works_alone(index.dfc.as_ref());
        for addon in index.addons.iter_mut() {
            match addon.kind.as_str() {
                "other" => {}
                _ if alone => addon.enabled = false,
                "feeder" => addon.enabled = true,
                _ => {}
            }
        }
    }
    Ok(())
}

/// One of NVIDIA's DLLs kept beside the others, the last one brought of its name.
fn keep_ngx(from: &Path, vault: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let name = name_of(from).to_ascii_lowercase();
    let sha256 = crate::emulation::engine::sha256_file(from).map_err(|e| format!("FILE_READ_FAILED|{}|{e}", from.display()))?;
    let file = format!("ngx/kept/{}", kept_name(&sha256, &name));
    if !vault.join(&file).is_file() {
        copy_file_atomic(from, &vault.join(&file))?;
    }
    let there = vault.join("ngx").join(&name);
    copy_file_atomic(from, &there)?;
    for other in index.ngx.iter_mut().filter(|n| n.name == name) {
        (other.active, other.placed) = (false, None);
    }
    index.ngx.retain(|n| !(n.name == name && n.sha256.eq_ignore_ascii_case(&sha256)));
    index.ngx.push(NgxKept {
        file,
        version: read_pe_file_version(from),
        sha256,
        nvidia_signed: Some(is_nvidia_signed(from)),
        active: true,
        brought: index.imports,
        placed: stamp_of(&there),
        name,
    });
    Ok(())
}

/// An add-on put in the vault, on its own switch: one brought again keeps it, a feeder or a neural tool beside Deep
/// Fried Chicken 7 starts switched off.
fn keep_addon(found: &AddonFound, work: &Path, vault: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let dir = vault.join("addons").join(&found.kept.id);
    let out = work.join("out").join("addons").join(&found.kept.id);
    lay_out(&found.files, (found.alone && dir.is_dir()).then_some(dir.as_path()), &out)?;
    swap_in(&out, &dir, vault)?;
    let enabled = match index.addons.iter().find(|a| a.id == found.kept.id) {
        Some(before) => before.enabled,
        None => found.kept.kind == "other" || !dfc_works_alone(index.dfc.as_ref()),
    };
    index.addons.retain(|a| a.id != found.kept.id);
    index.addons.push(addon_there(&dir, enabled).unwrap_or(AddonKept { enabled, ..found.kept.clone() }));
    Ok(())
}

/// What an import came to, part by part.
#[derive(Default)]
struct Outcome {
    imported: BTreeSet<String>,
    failed: Vec<String>,
}

impl Outcome {
    /// What the vault holds is written down as soon as it does (D-4). A part that could not be kept is told, and the
    /// others are taken all the same (I-2).
    fn settle(&mut self, kept: Result<(), String>, names: Vec<String>, vault: &Path, index: &VaultIndex) {
        match kept.and_then(|()| write_index(vault, index)) {
            Ok(()) => self.imported.extend(names),
            Err(e) => self.failed.push(e),
        }
    }
}

/// Everything `sources` hold that is of DLSS 5, taken into the vault, with the 7-Zip and the graphics cards given: the
/// neural rendering DLL games get is chosen for those cards once the files are in.
pub(super) fn import_all(sources: &[PathBuf], vault: &Path, rt_dir: &Path, tool: Option<&Path>, gpus: Cards) -> Result<Dlss5ImportResult, String> {
    if !sources.iter().any(|source| source.exists()) {
        return Err("DLSS5_NO_FILES_FOUND".into());
    }
    let _vault = lock_recover(&VAULT_LOCK);
    fs::create_dir_all(vault).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", vault.display()))?;
    sweep_leftovers(vault);
    // New files may start where the last ones did not
    for (engine, _) in ENGINES {
        try_again_in(vault, engine);
    }
    let mut index = settled_index(vault);
    index.imports += 1;
    let work = vault.join(format!(".tmp-import-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&work).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", work.display()))?;
    let _work_guard = TempDirGuard(work.clone());

    let mut unopened = Unopened::default();
    let brought = gather(sources, &work, &mut unopened, tool)?;
    let plan = plan_of(&brought);
    let mut outcome = Outcome::default();

    let mut dfc_came = false;
    if let Some(found) = &plan.dfc {
        let kept = keep_dfc(found, &work, vault, &mut index);
        dfc_came = kept.is_ok() && found.whole;
        let names: Vec<String> = found.files.iter().map(|(_, rel)| name_of(rel)).collect();
        let name = names.iter().find(|name| name.eq_ignore_ascii_case(DFC_ADDON)).or(names.first());
        outcome.settle(kept, name.cloned().into_iter().collect(), vault, &index);
    }
    if let Some(from) = &plan.reshade {
        let out = work.join("out").join("reshade");
        let kept = copy_file_atomic(from, &out.join(RESHADE_DLL)).and_then(|()| swap_in(&out, &vault.join("reshade"), vault));
        if kept.is_ok() {
            index.reshade = Some(KeptFile { version: read_pe_file_version(from), sha256: crate::emulation::engine::sha256_file(from).unwrap_or_default() });
        }
        outcome.settle(kept, vec![RESHADE_DLL.to_string()], vault, &index);
    }
    for from in &plan.ngx {
        let kept = keep_ngx(from, vault, &mut index);
        outcome.settle(kept, vec![name_of(from).to_ascii_lowercase()], vault, &index);
    }
    for found in &plan.addons {
        let kept = keep_addon(found, &work, vault, &mut index);
        outcome.settle(kept, found.kept.files.clone(), vault, &index);
    }
    for (from, rel) in &plan.shaders {
        match copy_file_atomic(from, &vault.join("shaders").join(rel)) {
            Ok(()) => drop(outcome.imported.insert(format!("shaders/{}", rel.to_string_lossy().replace('\\', "/")))),
            Err(e) => outcome.failed.push(e),
        }
    }

    let Outcome { imported, mut failed } = outcome;
    if imported.is_empty() {
        return Err(failed.into_iter().next().unwrap_or_else(|| nothing_taken(&unopened)));
    }
    // One full disk fails every file after it: said once or twice, not for each
    failed.truncate(2);
    let mut notes = notes_of(&unopened, dfc_came);
    notes.extend(failed);
    Ok(Dlss5ImportResult {
        imported_files: imported.into_iter().collect(),
        notes,
        status: inspect_status_held(vault, rt_dir, gpus),
    })
}

/// The import of one path, for a PC with these cards.
#[cfg(test)]
pub(super) fn import_with(source: &Path, vault: &Path, rt_dir: &Path, tool: Option<&Path>, gpus: &[String]) -> Result<Dlss5ImportResult, String> {
    import_all(&[source.to_path_buf()], vault, rt_dir, tool, Some(gpus))
}

/// As the player does it, with this PC's 7-Zip and cards.
#[cfg(test)]
pub(super) fn import_from_path_into(source: &Path, vault: &Path, rt_dir: &Path) -> Result<Dlss5ImportResult, String> {
    import_all(&[source.to_path_buf()], vault, rt_dir, seven_zip().as_deref(), crate::diagnostics::gpu_names().as_deref())
}

/// Imports DLSS 5 files from folders, `.zip`, `.7z` or `.rar` archives, ReShade's add-on installer, or files alone,
/// all together: what one brings may complete another.
pub fn import_from_paths(sources: &[PathBuf]) -> Result<Dlss5ImportResult, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    import_all(sources, &dlss5_dir(), &runtimes_dir(), seven_zip().as_deref(), crate::diagnostics::gpu_names().as_deref())
}

/// Switches an add-on the player brought on or off: the games started after get it, or not.
pub(crate) fn set_addon_enabled_in(vault: &Path, rt_dir: &Path, id: &str, enabled: bool, gpus: Cards) -> Result<Dlss5Status, String> {
    let _vault = lock_recover(&VAULT_LOCK);
    let mut index = settled_index(vault);
    let addon = index.addons.iter_mut().find(|a| a.id == id).ok_or_else(|| "INVALID_REQUEST".to_string())?;
    addon.enabled = enabled;
    write_index(vault, &index)?;
    Ok(inspect_status_held(vault, rt_dir, gpus))
}

pub fn set_addon_enabled(id: &str, enabled: bool) -> Result<Dlss5Status, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    let gpus = crate::diagnostics::gpu_names();
    set_addon_enabled_in(&dlss5_dir(), &runtimes_dir(), id, enabled, gpus.as_deref())
}

/// Removes all imported DLSS 5 binaries and shaders from the vault while keeping saved user profiles.
pub fn clear_vault_in(vault: &Path, rt_dir: &Path, gpus: Cards) -> Result<Dlss5Status, String> {
    let _vault = lock_recover(&VAULT_LOCK);
    for sub in ["reshade", "layer", "dfc", "feeder", "shaders", "ngx", "addons"] {
        let p = vault.join(sub);
        if p.exists() {
            retrying(|| fs::remove_dir_all(&p)).map_err(|e| format!("DELETE_FAILED|{}|{}", p.display(), e))?;
        }
    }
    let _ = fs::remove_file(vault.join(INDEX_FILE));
    let _ = fs::remove_file(vault.join(DAMAGED_INDEX));
    // After the parts are gone: what an import was replacing goes with them
    for entry in fs::read_dir(vault).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".tmp-import") || name.starts_with(".old-") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(inspect_status_held(vault, rt_dir, gpus))
}

pub fn clear_vault() -> Result<Dlss5Status, String> {
    let gpus = crate::diagnostics::gpu_names();
    clear_vault_in(&dlss5_dir(), &runtimes_dir(), gpus.as_deref())
}
