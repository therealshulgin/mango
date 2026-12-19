//! The player's files taken into the vault, whatever brings them: a folder, a .zip, a .7z, a .rar, ReShade's
//! installer or one file. What each file is comes from what it holds, and nothing the player brings is refused:
//! Deep Fried Chicken by its own list of files, ReShade, NVIDIA's DLLs, any other add-on with what comes with it,
//! shaders. Each part takes the place of the one before it whole, then the index says what the vault holds. Or all
//! of it taken out again.

use super::index::*;
use super::*;

/// One file an import looks at, and the folder it came in: a folder given, or what an archive held.
#[derive(Debug, Clone)]
struct Brought {
    path: PathBuf,
    root: PathBuf,
}

#[derive(Default)]
pub(super) struct Budget {
    entries: usize,
    bytes: u64,
}

/// What an import met and could not open: said to the player when nothing else covers it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Unopened {
    /// Archives under a password: the player takes them out
    pub sealed: Vec<String>,
    /// `.rar` archives, and no 7-Zip on this PC to open them
    pub rar_without_7zip: Vec<String>,
    /// ReShade's installer without its add-on support
    pub plain_reshade: bool,
}

/// What a `.7z` or a `.rar` gave.
enum Taken {
    Done,
    Sealed,
    NoTool,
}

const COMPANION_FOLDERS: &[&str] = &["host64", "layer-x64", "layer-x86", "reshade-shaders"];

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default()
}

pub(super) fn is_non_addon_reshade_setup(fname_lc: &str) -> bool {
    fname_lc.contains("reshade") && fname_lc.contains("setup") && !fname_lc.contains("addon")
}

fn is_archive(path: &Path) -> bool {
    let ext = ext_of(path);
    let name = name_of(path).to_ascii_lowercase();
    matches!(ext.as_str(), "zip" | "7z" | "rar") || (ext == "exe" && name.contains("reshade") && name.contains("setup"))
}

pub(super) fn sanitize_relative_segments(parts: &[String]) -> Option<PathBuf> {
    if parts.is_empty() || parts.len() > 12 {
        return None;
    }
    let mut out = PathBuf::new();
    for seg in parts {
        let trimmed = seg.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains(['/', '\\', ':', '\0'])
            || is_device_name(trimmed)
        {
            return None;
        }
        out.push(trimmed);
    }
    Some(out)
}

/// `name`, a path an archive or a manifest gives, under `into`: never out of it.
fn safe_join(into: &Path, name: &str) -> Option<PathBuf> {
    let parts: Vec<String> = name.split(['/', '\\']).filter(|s| !s.is_empty()).map(str::to_string).collect();
    sanitize_relative_segments(&parts).map(|rel| into.join(rel))
}

/// Where a shader or a texture goes under `shaders/`, or `None` for any other file.
pub(super) fn shader_rel(rel_path: &Path) -> Option<PathBuf> {
    let fname = rel_path.file_name()?.to_str()?;
    let ext = rel_path.extension()?.to_str()?.to_ascii_lowercase();
    if !SHADER_ALLOWED_EXTS.contains(&ext.as_str()) {
        return None;
    }
    let components: Vec<String> = rel_path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str().map(str::to_string),
            _ => None,
        })
        .collect();
    // `rposition`: a parent folder named `Shaders` never swallows a nested `Textures/*.png`
    if let Some(pos) = components.iter().rposition(|s| s.eq_ignore_ascii_case("shaders") || s.eq_ignore_ascii_case("textures")) {
        let mut tail = components[pos..].to_vec();
        tail[0] = if tail[0].eq_ignore_ascii_case("shaders") { "Shaders".to_string() } else { "Textures".to_string() };
        if tail.len() >= 2 {
            return sanitize_relative_segments(&tail);
        }
    }
    match ext.as_str() {
        "fx" | "fxh" | "addonfx" => sanitize_relative_segments(&["Shaders".to_string(), fname.to_string()]),
        "cube" => sanitize_relative_segments(&["Textures".to_string(), fname.to_string()]),
        _ => None,
    }
}

/// What a reader gives, written to `to`, within the budget: past one file's or the whole import's bound, the
/// import ends (an archive made to fill the disk).
fn write_bounded(content: &mut dyn Read, to: &Path, budget: &mut Budget) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", parent.display()))?;
    }
    let mut out = fs::File::create(to).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", to.display()))?;
    let mut buf = [0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        let n = content.read(&mut buf).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
        if n == 0 {
            return Ok(());
        }
        written = written.saturating_add(n as u64);
        budget.bytes = budget.bytes.saturating_add(n as u64);
        if written > MAX_SINGLE_FILE_BYTES || budget.bytes > MAX_TOTAL_EXTRACT_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        out.write_all(&buf[..n]).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", to.display()))?;
    }
}

fn counted(budget: &mut Budget) -> Result<(), String> {
    budget.entries += 1;
    if budget.entries > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }
    Ok(())
}

/// The entries a zip says it holds, when the strict count refuses it for bytes after its end: ReShade's
/// installer is signed, and its signature comes after the zip. The last end record is read alone, its 16-bit
/// count bounded by its format; a ZIP64 one is still refused.
pub(super) fn count_before_signature(file: &mut fs::File) -> Result<u64, String> {
    let invalid = |e: std::io::Error| format!("DLSS5_INVALID_ARCHIVE|{e}");
    let len = file.seek(SeekFrom::End(0)).map_err(invalid)?;
    let start = len.saturating_sub(1 << 20);
    let mut tail = vec![0u8; (len - start) as usize];
    file.seek(SeekFrom::Start(start)).and_then(|_| file.read_exact(&mut tail)).map_err(invalid)?;
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06").filter(|&at| at + 22 <= tail.len());
    let at = at.ok_or_else(|| "DLSS5_INVALID_ARCHIVE|ZIP_INVALID".to_string())?;
    if at >= 20 && &tail[at - 20..at - 16] == b"PK\x06\x07" {
        return Err("DLSS5_INVALID_ARCHIVE|ZIP_INVALID".into());
    }
    let on_disk = u16::from_le_bytes([tail[at + 8], tail[at + 9]]);
    let total = u16::from_le_bytes([tail[at + 10], tail[at + 11]]);
    file.seek(SeekFrom::Start(0)).map_err(invalid)?;
    Ok(u64::from(on_disk.max(total)))
}

/// A `.zip`, or ReShade's installer (a `.zip` after its program, then its signature), taken out under `into`.
pub(super) fn take_out_zip(archive: &Path, into: &Path, budget: &mut Budget) -> Result<(), String> {
    let mut file = fs::File::open(archive).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    // Its count read before the central directory is (NET-11)
    let declared = match crate::updater::declared_zip_entries(&mut file) {
        Ok(count) => count,
        Err(_) => count_before_signature(&mut file)?,
    };
    if declared > MAX_ZIP_ENTRIES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
        if entry.is_dir() || entry.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) {
            continue;
        }
        let Some(to) = entry.enclosed_name().and_then(|name| safe_join(into, &name.to_string_lossy())) else {
            continue;
        };
        if entry.size() > MAX_SINGLE_FILE_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        counted(budget)?;
        write_bounded(&mut entry, &to, budget)?;
    }
    Ok(())
}

/// Whether the 7z reader stopped on a password: the archive is sealed, and Mango has no AES to open it.
pub(super) fn is_sealed(error: &sevenz_rust2::Error) -> bool {
    match error {
        sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => true,
        sevenz_rust2::Error::UnsupportedCompressionMethod(method) => method.to_ascii_uppercase().contains("AES"),
        other => other.to_string().to_ascii_lowercase().contains("password"),
    }
}

fn take_out_7z(archive: &Path, into: &Path, budget: &mut Budget) -> Result<Taken, String> {
    use sevenz_rust2::{ArchiveReader, Password};
    let file = fs::File::open(archive).map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))?;
    let mut reader = match ArchiveReader::new(std::io::BufReader::new(file), Password::empty()) {
        Ok(reader) => reader,
        Err(e) if is_sealed(&e) => return Ok(Taken::Sealed),
        Err(e) => return Err(format!("DLSS5_INVALID_ARCHIVE|{e}")),
    };
    let mut failed: Option<String> = None;
    let done = reader.for_each_entries(|entry, content| {
        if entry.is_directory() {
            return Ok(true);
        }
        let Some(to) = safe_join(into, entry.name()) else {
            return Ok(true);
        };
        if let Err(e) = counted(budget).and_then(|()| write_bounded(content, &to, budget)) {
            failed = Some(e.clone());
            return Err(sevenz_rust2::Error::Other(e.into()));
        }
        Ok(true)
    });
    match (done, failed) {
        (_, Some(e)) => Err(e),
        (Err(e), None) if is_sealed(&e) => Ok(Taken::Sealed),
        (Err(e), None) => Err(format!("DLSS5_INVALID_ARCHIVE|{e}")),
        (Ok(()), None) => Ok(Taken::Done),
    }
}

/// The 7-Zip of this PC, which opens a `.rar`: Mango reads none itself.
#[cfg(windows)]
pub(super) fn seven_zip() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|dir| PathBuf::from(dir).join("7-Zip").join("7z.exe"))
        .find(|tool| tool.is_file())
}

#[cfg(not(windows))]
pub(super) fn seven_zip() -> Option<PathBuf> {
    None
}

fn run_7zip(tool: &Path, args: &[&std::ffi::OsStr]) -> Result<std::process::Output, String> {
    let mut command = std::process::Command::new(tool);
    command.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command.output().map_err(|e| format!("DLSS5_INVALID_ARCHIVE|{e}"))
}

/// A `.rar`, through 7-Zip: listed first (its sizes within the bounds, or its password), then taken out.
fn take_out_rar(archive: &Path, into: &Path, budget: &mut Budget, tool: Option<&Path>) -> Result<Taken, String> {
    let Some(tool) = tool else {
        return Ok(Taken::NoTool);
    };
    // A password never asked for: a wrong one given, 7-Zip says so instead of waiting
    let os = |s: &str| std::ffi::OsString::from(s);
    let listed = run_7zip(tool, &[os("l").as_os_str(), os("-slt").as_os_str(), os("-ba").as_os_str(), os("-pnone").as_os_str(), os("--").as_os_str(), archive.as_os_str()])?;
    let said = format!("{}{}", String::from_utf8_lossy(&listed.stdout), String::from_utf8_lossy(&listed.stderr)).to_ascii_lowercase();
    // Each file of the list says `Encrypted = -` or `+`: one `+`, or a header that needs the password, seals it
    if said.contains("wrong password") || said.contains("encrypted = +") || said.contains("can not open encrypted") {
        return Ok(Taken::Sealed);
    }
    if !listed.status.success() {
        return Err(format!("DLSS5_INVALID_ARCHIVE|{}", name_of(archive)));
    }
    let mut sizes = Vec::new();
    let mut folder = false;
    for line in said.lines() {
        if let Some(value) = line.strip_prefix("folder = ") {
            folder = value.trim() == "+";
        } else if let Some(value) = line.strip_prefix("size = ") {
            if !folder {
                sizes.push(value.trim().parse::<u64>().unwrap_or(u64::MAX));
            }
        }
    }
    for size in &sizes {
        counted(budget)?;
        if *size > MAX_SINGLE_FILE_BYTES {
            return Err("ZIP_TOO_LARGE".into());
        }
        budget.bytes = budget.bytes.saturating_add(*size);
    }
    if budget.bytes > MAX_TOTAL_EXTRACT_BYTES {
        return Err("ZIP_TOO_LARGE".into());
    }
    fs::create_dir_all(into).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", into.display()))?;
    let mut out = std::ffi::OsString::from("-o");
    out.push(into.as_os_str());
    let taken = run_7zip(tool, &[os("x").as_os_str(), os("-y").as_os_str(), os("-bso0").as_os_str(), os("-bsp0").as_os_str(), os("-pnone").as_os_str(), &out, os("--").as_os_str(), archive.as_os_str()])?;
    if !taken.status.success() {
        return Err(format!("DLSS5_INVALID_ARCHIVE|{}", name_of(archive)));
    }
    // What came out stays under `into`, links left out
    for entry in WalkDir::new(into).follow_links(false).into_iter().filter_map(Result::ok) {
        if entry.path_is_symlink() {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(Taken::Done)
}

fn files_under(root: &Path) -> Vec<PathBuf> {
    WalkDir::new(root)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

/// Every file the import looks at: those of a folder as they are, those of its archives taken out under `work`.
fn gather(source: &Path, work: &Path, budget: &mut Budget, unopened: &mut Unopened, tool: Option<&Path>) -> Result<Vec<Brought>, String> {
    let mut brought = Vec::new();
    let mut opened = 0usize;
    let mut open = |archive: &Path, brought: &mut Vec<Brought>, budget: &mut Budget, unopened: &mut Unopened| -> Result<(), String> {
        let into = work.join("in").join(opened.to_string());
        opened += 1;
        let name = name_of(archive);
        let taken = match ext_of(archive).as_str() {
            "zip" => take_out_zip(archive, &into, budget).map(|()| Taken::Done)?,
            "exe" if is_non_addon_reshade_setup(&name.to_ascii_lowercase()) => {
                unopened.plain_reshade = true;
                return Ok(());
            }
            "exe" => take_out_zip(archive, &into, budget).map(|()| Taken::Done)?,
            "7z" => take_out_7z(archive, &into, budget)?,
            "rar" => take_out_rar(archive, &into, budget, tool)?,
            _ => return Ok(()),
        };
        match taken {
            Taken::Sealed => unopened.sealed.push(name),
            Taken::NoTool => unopened.rar_without_7zip.push(name),
            Taken::Done => brought.extend(files_under(&into).into_iter().map(|path| Brought { path, root: into.clone() })),
        }
        Ok(())
    };

    if source.is_dir() {
        for entry in WalkDir::new(source).max_depth(MAX_WALK_DEPTH).follow_links(false).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            counted(budget)?;
            let path = entry.path();
            if !is_archive(path) {
                brought.push(Brought { path: path.to_path_buf(), root: source.to_path_buf() });
                continue;
            }
            // In a folder, an archive that does not open is left: the rest is taken. One made to fill the disk
            // ends the import
            match open(path, &mut brought, budget, unopened) {
                Err(e) if e.starts_with("ZIP_TOO_") => return Err(e),
                _ => {}
            }
        }
    } else if is_archive(source) {
        open(source, &mut brought, budget, unopened)?;
    } else if source.is_file() {
        let root = source.parent().map(Path::to_path_buf).unwrap_or_default();
        brought.push(Brought { path: source.to_path_buf(), root });
    }
    Ok(brought)
}

/// Files brought, each with its place in what is laid out.
type Placed = Vec<(PathBuf, PathBuf)>;

/// Deep Fried Chicken as an import found it: what it keeps of it, its files, and its manifest.
struct DfcFound {
    kept: DfcKept,
    files: Placed,
    manifest: Option<PathBuf>,
}

/// What an import is about to put in the vault.
#[derive(Default)]
struct Plan {
    dfc: Option<DfcFound>,
    reshade: Option<PathBuf>,
    ngx: Vec<PathBuf>,
    addons: Vec<(AddonKept, Placed)>,
    shaders: Placed,
    left: usize,
}

fn rel_under(path: &Path, base: &Path) -> Option<PathBuf> {
    path.strip_prefix(base).ok().map(Path::to_path_buf)
}

/// Each file brought, recognized by what it holds. Deep Fried Chicken first, by its own list of files: what is
/// beside that list (its 32-bit half, its installer) is its own, never taken for another add-on.
fn plan_of(brought: &[Brought]) -> Plan {
    let mut plan = Plan::default();
    let mut taken: BTreeSet<PathBuf> = BTreeSet::new();
    let named = |b: &Brought| name_of(&b.path).to_ascii_lowercase();

    // Deep Fried Chicken, by its manifest: its 64-bit files, each checked against its print; the latest one brought
    let mut best: Option<(Vec<u32>, usize, DfcFound, PathBuf)> = None;
    for b in brought.iter().filter(|b| named(b) == DFC_MANIFEST) {
        let Some(manifest) = read_dfc_manifest(&b.path) else {
            continue;
        };
        let Some(base) = b.path.parent() else {
            continue;
        };
        let (mut files, mut missing, mut altered) = (Vec::new(), Vec::new(), Vec::new());
        for (rel, print) in &manifest.files {
            let Some(rest) = rel.strip_prefix("64-bit/") else {
                continue;
            };
            let (Some(from), Some(to)) = (safe_join(base, rel), safe_join(Path::new(""), rest)) else {
                continue;
            };
            if !from.is_file() {
                missing.push(rest.to_string());
                continue;
            }
            let print_here = crate::emulation::engine::sha256_file(&from).unwrap_or_default();
            if !print_here.eq_ignore_ascii_case(print) {
                altered.push(rest.to_string());
            }
            files.push((from, to));
        }
        if files.is_empty() {
            continue;
        }
        let key = version_key(&manifest.version);
        if best.as_ref().is_some_and(|(k, n, ..)| (k, n) >= (&key, &files.len())) {
            continue;
        }
        let kept = DfcKept { version: Some(manifest.version.clone()), manifest: true, files: files.len(), missing, altered };
        let count = files.len();
        best = Some((key, count, DfcFound { kept, files, manifest: Some(b.path.clone()) }, base.to_path_buf()));
    }
    if let Some((_, _, found, base)) = best {
        taken.extend(brought.iter().filter(|b| b.path.starts_with(&base)).map(|b| b.path.clone()));
        plan.dfc = Some(found);
    } else if let Some(addon) = brought
        .iter()
        .filter(|b| named(b) == DFC_ADDON && is_valid_pe64_file(&b.path))
        .min_by_key(|b| b.path.parent().is_some_and(|dir| dir.join("deep-fried-chicken.addon32").exists()))
    {
        // Without its manifest (before 7.0): the folder of its 64-bit add-on, as it is
        let base = addon.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let files: Placed = brought
            .iter()
            .filter(|b| b.path.starts_with(&base) && !is_archive(&b.path) && ext_of(&b.path) != "addon32")
            .filter_map(|b| rel_under(&b.path, &base).map(|rel| (b.path.clone(), rel)))
            .collect();
        taken.extend(files.iter().map(|(from, _)| from.clone()));
        let kept = DfcKept { version: read_pe_file_version(&addon.path), manifest: false, files: files.len(), missing: Vec::new(), altered: Vec::new() };
        plan.dfc = Some(DfcFound { kept, files, manifest: None });
    }

    // ReShade with add-on support: its 64-bit DLL, the latest one brought
    plan.reshade = brought
        .iter()
        .filter(|b| !taken.contains(&b.path) && named(b) == RESHADE_DLL.to_ascii_lowercase() && is_valid_pe64_file(&b.path))
        .max_by_key(|b| read_pe_file_version(&b.path).map(|v| version_key(&v)).unwrap_or_default())
        .map(|b| b.path.clone());
    if let Some(path) = &plan.reshade {
        taken.insert(path.clone());
    }

    // NVIDIA's DLLs: every one brought is kept
    for b in brought.iter().filter(|b| !taken.contains(&b.path)) {
        let name = named(b);
        if name.starts_with("nvngx_") && name.ends_with(".dll") && is_valid_pe64_file(&b.path) {
            plan.ngx.push(b.path.clone());
        }
    }
    taken.extend(plan.ngx.iter().cloned());

    // Any other add-on, with what comes with it in its folder: its settings, its host, its Vulkan layer, its shaders
    let mut by_folder: BTreeMap<PathBuf, Vec<&Brought>> = BTreeMap::new();
    for b in brought.iter().filter(|b| !taken.contains(&b.path)) {
        let ext = ext_of(&b.path);
        if (ext == "addon64" && is_valid_pe64_file(&b.path)) || ext == "addon32" {
            by_folder.entry(b.path.parent().map(Path::to_path_buf).unwrap_or_default()).or_default().push(b);
        }
    }
    for (folder, addons) in by_folder {
        let mut stems: Vec<(bool, String)> = addons
            .iter()
            .map(|b| (ext_of(&b.path) != "addon64", b.path.file_stem().unwrap_or_default().to_string_lossy().to_string()))
            .collect();
        stems.sort_by_key(|(not_64, stem)| (*not_64, stem.len(), stem.clone()));
        let id = stems[0].1.clone();
        let id_lc = id.to_ascii_lowercase();
        let mut files: Placed = Vec::new();
        for b in brought.iter().filter(|b| !taken.contains(&b.path) && b.path.starts_with(&folder)) {
            let Some(rel) = rel_under(&b.path, &folder) else {
                continue;
            };
            let top = rel.components().next().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let beside = rel.components().count() == 1 && top.starts_with(&id_lc);
            let ext = ext_of(&b.path);
            if beside || ext == "addon64" || ext == "addon32" || (rel.components().count() > 1 && COMPANION_FOLDERS.contains(&top.as_str())) {
                files.push((b.path.clone(), rel));
            }
        }
        taken.extend(files.iter().map(|(from, _)| from.clone()));
        let addon_files: Vec<String> = files
            .iter()
            .filter(|(_, rel)| matches!(ext_of(rel).as_str(), "addon64" | "addon32"))
            .map(|(_, rel)| rel.to_string_lossy().replace('\\', "/"))
            .collect();
        let bits = if addon_files.iter().any(|f| f.to_ascii_lowercase().ends_with(".addon64")) { 64 } else { 32 };
        let kept = AddonKept { id: id.clone(), files: addon_files, kind: addon_kind(&id).to_string(), bits, enabled: true };
        plan.addons.push((kept, files));
    }

    // Shaders and textures, LUTs among them
    for b in brought.iter().filter(|b| !taken.contains(&b.path)) {
        match rel_under(&b.path, &b.root).and_then(|rel| shader_rel(&rel)) {
            Some(rel) if fs::metadata(&b.path).is_ok_and(|m| m.len() <= 32 * 1024 * 1024) => plan.shaders.push((b.path.clone(), rel)),
            _ => plan.left += 1,
        }
    }
    plan
}

/// `new` in the place of `target`, whole: the old one set aside first, put back if the new one cannot take it.
fn swap_in(new: &Path, target: &Path, vault: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", parent.display()))?;
    }
    let aside = vault.join(format!(".old-{}", uuid::Uuid::new_v4().simple()));
    let had = target.exists();
    if had {
        retrying(|| fs::rename(target, &aside)).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", target.display()))?;
    }
    if let Err(e) = retrying(|| fs::rename(new, target)) {
        if had {
            let _ = retrying(|| fs::rename(&aside, target));
        }
        return Err(format!("FILE_WRITE_FAILED|{}|{e}", target.display()));
    }
    if had {
        let _ = retrying(|| fs::remove_dir_all(&aside));
    }
    Ok(())
}

/// `files` copied under `out`, each at its place.
fn lay_out(files: &[(PathBuf, PathBuf)], out: &Path) -> Result<(), String> {
    for (from, rel) in files {
        copy_file_atomic(from, &out.join(rel))?;
    }
    Ok(())
}

/// What the player is told after an import: the archives it could not open, unless what they hold came another
/// way (a sealed Deep Fried Chicken beside its own copy, taken out by the player).
pub(super) fn notes_of(unopened: &Unopened, dfc_came: bool) -> Vec<String> {
    let mut notes = Vec::new();
    for name in &unopened.sealed {
        let lc = name.to_ascii_lowercase();
        if !(dfc_came && (lc.contains("chicken") || lc.contains("dfc"))) {
            notes.push(format!("DLSS5_ARCHIVE_PASSWORD|{name}"));
        }
    }
    notes.extend(unopened.rar_without_7zip.iter().map(|name| format!("DLSS5_RAR_NEEDS_7ZIP|{name}")));
    notes
}

/// Why nothing was taken in, from what the import met.
pub(super) fn nothing_taken(unopened: &Unopened) -> String {
    if let Some(name) = unopened.sealed.first() {
        format!("DLSS5_ARCHIVE_PASSWORD|{name}")
    } else if let Some(name) = unopened.rar_without_7zip.first() {
        format!("DLSS5_RAR_NEEDS_7ZIP|{name}")
    } else if unopened.plain_reshade {
        "DLSS5_RESHADE_NOT_ADDON".into()
    } else {
        "DLSS5_NO_FILES_FOUND".into()
    }
}

/// Imports DLSS 5 files from a folder, a `.zip`, `.7z` or `.rar`, ReShade's add-on installer, or one file.
pub(crate) fn import_from_path_into(source: &Path, vault: &Path, rt_dir: &Path) -> Result<Dlss5ImportResult, String> {
    import_with(source, vault, rt_dir, seven_zip().as_deref(), &crate::diagnostics::gpu_names())
}

/// The import with the 7-Zip and the graphics cards it is given: the neural rendering DLL games get is chosen for
/// those cards once the files are in.
pub(super) fn import_with(
    source: &Path,
    vault: &Path,
    rt_dir: &Path,
    tool: Option<&Path>,
    gpus: &[String],
) -> Result<Dlss5ImportResult, String> {
    if !source.exists() {
        return Err("DLSS5_NO_FILES_FOUND".into());
    }
    let _vault = lock_recover(&VAULT_LOCK);
    fs::create_dir_all(vault).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", vault.display()))?;
    // An import cut short before left its folders: they go
    for entry in fs::read_dir(vault).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(".tmp-import") || name.starts_with(".old-") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    // New files may start where the last ones did not
    for (engine, _) in ENGINES {
        try_again_in(vault, engine);
    }
    let mut index = settled_index(vault);
    let work = vault.join(format!(".tmp-import-{}", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(&work).map_err(|e| format!("FILE_WRITE_FAILED|{}|{e}", work.display()))?;
    let _work_guard = TempDirGuard(work.clone());

    let mut budget = Budget::default();
    let mut unopened = Unopened::default();
    let brought = gather(source, &work, &mut budget, &mut unopened, tool)?;
    let plan = plan_of(&brought);
    let mut imported: BTreeSet<String> = BTreeSet::new();

    let dfc_came = plan.dfc.is_some();
    if let Some(found) = &plan.dfc {
        let out = work.join("out").join("dfc");
        lay_out(&found.files, &out)?;
        if let Some(manifest) = &found.manifest {
            copy_file_atomic(manifest, &out.join(DFC_MANIFEST))?;
        }
        swap_in(&out, &vault.join("dfc"), vault)?;
        index.dfc = Some(found.kept.clone());
        imported.insert(DFC_ADDON.to_string());
    }
    // From 7.0, DFC works alone and asks for the feeders and neural tools beside it to go: they stay, switched off
    if dfc_came && dfc_works_alone(index.dfc.as_ref()) {
        for addon in index.addons.iter_mut().filter(|a| a.kind != "other") {
            addon.enabled = false;
        }
    }

    if let Some(from) = &plan.reshade {
        let out = work.join("out").join("reshade");
        copy_file_atomic(from, &out.join(RESHADE_DLL))?;
        swap_in(&out, &vault.join("reshade"), vault)?;
        index.reshade = Some(KeptFile { version: read_pe_file_version(from), sha256: crate::emulation::engine::sha256_file(from).unwrap_or_default() });
        imported.insert(RESHADE_DLL.to_string());
    }

    for from in &plan.ngx {
        let name = name_of(from).to_ascii_lowercase();
        let sha256 = crate::emulation::engine::sha256_file(from).map_err(|e| format!("FILE_READ_FAILED|{}|{e}", from.display()))?;
        let file = format!("ngx/kept/{}", kept_name(&sha256, &name));
        if !vault.join(&file).is_file() {
            copy_file_atomic(from, &vault.join(&file))?;
        }
        copy_file_atomic(from, &vault.join("ngx").join(&name))?;
        for other in index.ngx.iter_mut().filter(|n| n.name == name) {
            other.active = false;
        }
        index.ngx.retain(|n| !(n.name == name && n.sha256.eq_ignore_ascii_case(&sha256)));
        index.ngx.push(NgxKept { name: name.clone(), file, version: read_pe_file_version(from), sha256, nvidia_signed: Some(is_nvidia_signed(from)), active: true });
        imported.insert(name);
    }

    for (kept, files) in &plan.addons {
        let out = work.join("out").join("addons").join(&kept.id);
        lay_out(files, &out)?;
        swap_in(&out, &vault.join("addons").join(&kept.id), vault)?;
        // One brought again keeps its switch; a feeder or a neural tool beside DFC 7 starts switched off
        let enabled = match index.addons.iter().find(|a| a.id == kept.id) {
            Some(before) => before.enabled,
            None => kept.kind == "other" || !dfc_works_alone(index.dfc.as_ref()),
        };
        index.addons.retain(|a| a.id != kept.id);
        index.addons.push(AddonKept { enabled, ..kept.clone() });
        imported.extend(kept.files.iter().cloned());
    }

    for (from, rel) in &plan.shaders {
        copy_file_atomic(from, &vault.join("shaders").join(rel))?;
        imported.insert(Path::new("shaders").join(rel).to_string_lossy().replace('\\', "/"));
    }

    if imported.is_empty() {
        return Err(nothing_taken(&unopened));
    }
    write_index(vault, &index)?;
    Ok(Dlss5ImportResult {
        imported_files: imported.into_iter().collect(),
        notes: notes_of(&unopened, dfc_came),
        status: inspect_status_held(vault, rt_dir, gpus),
    })
}

pub fn import_from_path(source: &Path) -> Result<Dlss5ImportResult, String> {
    if cfg!(not(windows)) {
        return Err("DLSS5_UNSUPPORTED_OS".into());
    }
    if crate::emulation::switch_ini::is_unc_path(source) {
        return Err("PATH_NOT_ALLOWED".into());
    }
    import_from_path_into(source, &dlss5_dir(), &runtimes_dir())
}

/// Switches an add-on the player brought on or off: the games started after get it, or not.
pub(crate) fn set_addon_enabled_in(
    vault: &Path,
    rt_dir: &Path,
    id: &str,
    enabled: bool,
    gpus: &[String],
) -> Result<Dlss5Status, String> {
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
    set_addon_enabled_in(&dlss5_dir(), &runtimes_dir(), id, enabled, &gpus)
}

/// Removes all imported DLSS 5 binaries and shaders from the vault while keeping saved user profiles.
pub fn clear_vault_in(vault: &Path, rt_dir: &Path) -> Result<Dlss5Status, String> {
    let gpus = crate::diagnostics::gpu_names();
    let _vault = lock_recover(&VAULT_LOCK);
    for sub in ["reshade", "layer", "dfc", "feeder", "shaders", "ngx", "addons"] {
        let p = vault.join(sub);
        if p.exists() {
            retrying(|| fs::remove_dir_all(&p)).map_err(|e| format!("DELETE_FAILED|{}|{}", p.display(), e))?;
        }
    }
    let _ = fs::remove_file(vault.join(INDEX_FILE));
    if let Ok(entries) = fs::read_dir(vault) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".tmp-import") || name.starts_with(".old-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    Ok(inspect_status_held(vault, rt_dir, &gpus))
}

pub fn clear_vault() -> Result<Dlss5Status, String> {
    clear_vault_in(&dlss5_dir(), &runtimes_dir())
}
