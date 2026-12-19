//! What the player brings, opened: the files of a folder, of a .zip, a .7z, a .rar, of ReShade's installer, or files
//! alone. An archive is taken out only when the names it lists say it holds something of DLSS 5. One that is under a
//! password, that does not open or that holds too much is told, and the rest is taken.

use super::*;

/// One file an import looks at, and the folder it came in: a folder given, or what an archive held.
#[derive(Debug, Clone)]
pub(super) struct Brought {
    pub path: PathBuf,
    pub root: PathBuf,
}

/// What an import took out of its archives so far.
#[derive(Debug, Default, Clone, Copy)]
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
    /// Archives holding more than an import takes out
    pub too_big: Vec<String>,
    /// Damaged ones, or in a format nothing here reads
    pub broken: Vec<String>,
    /// ReShade's installer without its add-on support
    pub plain_reshade: bool,
}

/// What opening an archive came to.
enum Taken {
    Done,
    Sealed,
    NoTool,
    /// Nothing of DLSS 5 in it, by its names
    Nothing,
}

/// Past this many files and folders seen, the folder given is not the one of the DLSS 5 files.
const MAX_SEEN: usize = 200_000;
/// What unpacking a `.7z` may take of the memory, in kilobytes: a bigger dictionary is not one of these packs' (D-11).
const MAX_7Z_MEMORY_KB: usize = 1 << 20;

pub(super) fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

pub(super) fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default()
}

pub(super) fn is_non_addon_reshade_setup(fname_lc: &str) -> bool {
    fname_lc.contains("reshade") && fname_lc.contains("setup") && !fname_lc.contains("addon")
}

pub(super) fn is_archive(path: &Path) -> bool {
    let ext = ext_of(path);
    let name = name_of(path).to_ascii_lowercase();
    matches!(ext.as_str(), "zip" | "7z" | "rar") || (ext == "exe" && name.contains("reshade") && name.contains("setup"))
}

/// Whether a file by this name may be of DLSS 5: an add-on, ReShade, one of NVIDIA's DLLs, Deep Fried Chicken's, or
/// a shader. An archive without any is left packed: a folder of downloads holds games (D-10).
fn may_serve(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
    matches!(ext, "addon64" | "addon32" | "addon" | "fx" | "fxh" | "addonfx" | "cube")
        || name == RESHADE_DLL.to_ascii_lowercase()
        || name == super::index::DFC_MANIFEST
        || name.starts_with("deep-fried-chicken")
        || (name.starts_with("nvngx_") && ext == "dll")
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
pub(super) fn safe_join(into: &Path, name: &str) -> Option<PathBuf> {
    let parts: Vec<String> = name.split(['/', '\\']).filter(|s| !s.is_empty()).map(str::to_string).collect();
    sanitize_relative_segments(&parts).map(|rel| into.join(rel))
}

/// What a reader gives, written to `to`, within the budget: past one file's or the whole import's bound, its archive
/// is left (one made to fill the disk).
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

/// Whether a zip's entry asks for a password.
fn wants_password(error: &zip::result::ZipError) -> bool {
    matches!(error, zip::result::ZipError::InvalidPassword) || error.to_string().to_ascii_lowercase().contains("password")
}

/// A `.zip`, or ReShade's installer (a `.zip` after its program, then its signature), taken out under `into`.
fn take_out_zip(archive: &Path, into: &Path, budget: &mut Budget) -> Result<Taken, String> {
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
    if !(0..zip.len()).any(|i| zip.name_for_index(i).is_some_and(may_serve)) {
        return Ok(Taken::Nothing);
    }
    for i in 0..zip.len() {
        let mut entry = match zip.by_index(i) {
            Ok(entry) => entry,
            Err(e) if wants_password(&e) => return Ok(Taken::Sealed),
            Err(e) => return Err(format!("DLSS5_INVALID_ARCHIVE|{e}")),
        };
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
    Ok(Taken::Done)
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
    let opened = ArchiveReader::new_with_memory_limit(std::io::BufReader::new(file), Password::empty(), MAX_7Z_MEMORY_KB);
    let mut reader = match opened {
        Ok(reader) => reader,
        Err(e) if is_sealed(&e) => return Ok(Taken::Sealed),
        Err(e) => return Err(format!("DLSS5_INVALID_ARCHIVE|{e}")),
    };
    // On several threads, each block is unpacked whole in memory before a byte of it is seen (D-11)
    reader.set_thread_count(1);
    let files = &reader.archive().files;
    if files.len() > MAX_ZIP_ENTRIES {
        return Err(format!("ZIP_TOO_MANY_FILES|{MAX_ZIP_ENTRIES}"));
    }
    if !files.iter().any(|entry| !entry.is_directory() && may_serve(entry.name())) {
        return Ok(Taken::Nothing);
    }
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

/// A `.rar`, through 7-Zip: listed first (its names, its sizes within the bounds, or its password), then taken out.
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
    if !said.lines().filter_map(|line| line.strip_prefix("path = ")).any(may_serve) {
        return Ok(Taken::Nothing);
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

pub(super) fn files_under(root: &Path) -> Vec<PathBuf> {
    WalkDir::new(root)
        .max_depth(MAX_WALK_DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect()
}

/// Every file the import looks at: those of the folders given as they are, those of the archives taken out under
/// `work`, and the files given by themselves. Only a disk that refuses to be written to ends it.
pub(super) fn gather(sources: &[PathBuf], work: &Path, unopened: &mut Unopened, tool: Option<&Path>) -> Result<Vec<Brought>, String> {
    let mut brought = Vec::new();
    let mut budget = Budget::default();
    let mut opened = 0usize;
    let mut open = |archive: &Path, brought: &mut Vec<Brought>, unopened: &mut Unopened| -> Result<(), String> {
        let into = work.join("in").join(opened.to_string());
        opened += 1;
        let name = name_of(archive);
        let before = budget;
        let taken = match ext_of(archive).as_str() {
            "exe" if is_non_addon_reshade_setup(&name.to_ascii_lowercase()) => {
                unopened.plain_reshade = true;
                return Ok(());
            }
            "zip" | "exe" => take_out_zip(archive, &into, &mut budget),
            "7z" => take_out_7z(archive, &into, &mut budget),
            "rar" => take_out_rar(archive, &into, &mut budget, tool),
            _ => return Ok(()),
        };
        if matches!(taken, Ok(Taken::Done)) {
            brought.extend(files_under(&into).into_iter().map(|path| Brought { path, root: into.clone() }));
            return Ok(());
        }
        // What came out of one that could not be taken whole goes, and no longer counts
        let _ = fs::remove_dir_all(&into);
        budget = before;
        match taken {
            Ok(Taken::Sealed) => unopened.sealed.push(name),
            Ok(Taken::NoTool) => unopened.rar_without_7zip.push(name),
            Ok(_) => {}
            Err(e) if e.starts_with("ZIP_TOO_") => unopened.too_big.push(name),
            Err(e) if e.starts_with("FILE_WRITE_FAILED") => return Err(e),
            Err(_) => unopened.broken.push(name),
        }
        Ok(())
    };

    let mut seen = 0usize;
    for source in sources {
        if source.is_dir() {
            for entry in WalkDir::new(source).max_depth(MAX_WALK_DEPTH).follow_links(false).into_iter().filter_map(Result::ok) {
                seen += 1;
                if seen > MAX_SEEN {
                    return Err(format!("DLSS5_FOLDER_TOO_BIG|{}", source.display()));
                }
                let path = entry.path();
                if !entry.file_type().is_file() || path.starts_with(work) {
                    continue;
                }
                if is_archive(path) {
                    open(path, &mut brought, unopened)?;
                } else {
                    brought.push(Brought { path: path.to_path_buf(), root: source.clone() });
                }
            }
        } else if is_archive(source) {
            open(source, &mut brought, unopened)?;
        } else if source.is_file() {
            let root = source.parent().map(Path::to_path_buf).unwrap_or_default();
            brought.push(Brought { path: source.clone(), root });
        }
    }
    Ok(brought)
}

/// Whether an archive's name says it is of DLSS 5: one that does not open is told, where a folder's others are not.
fn sounds_like_dlss5(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["chicken", "dfc", "dlss", "reshade", "nvngx", "renodx", "addon"].iter().any(|word| name.contains(word))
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
    notes.extend(unopened.too_big.iter().map(|name| format!("DLSS5_ARCHIVE_TOO_BIG|{name}")));
    notes.extend(unopened.broken.iter().filter(|name| sounds_like_dlss5(name)).map(|name| format!("DLSS5_ARCHIVE_UNREADABLE|{name}")));
    notes
}

/// Why nothing was taken in, from what the import met.
pub(super) fn nothing_taken(unopened: &Unopened) -> String {
    let first = |names: &[String], code: &str| names.first().map(|name| format!("{code}|{name}"));
    first(&unopened.sealed, "DLSS5_ARCHIVE_PASSWORD")
        .or_else(|| first(&unopened.rar_without_7zip, "DLSS5_RAR_NEEDS_7ZIP"))
        .or_else(|| unopened.plain_reshade.then(|| "DLSS5_RESHADE_NOT_ADDON".to_string()))
        .or_else(|| first(&unopened.too_big, "DLSS5_ARCHIVE_TOO_BIG"))
        .or_else(|| first(&unopened.broken, "DLSS5_ARCHIVE_UNREADABLE"))
        .unwrap_or_else(|| "DLSS5_NO_FILES_FOUND".into())
}
