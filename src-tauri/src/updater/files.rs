//! Downloading a release, unpacking it safely and laying it over a game folder, and finding the
//! program to start in a release without a manifest.

use super::*;

pub(super) const MAX_DOWNLOAD_BYTES: u64 = 6 * 1024 * 1024 * 1024; // 6 GiB
pub(super) const MAX_RELEASE_ZIP_FILES: usize = 40_000;
pub(super) const MAX_RELEASE_ZIP_BYTES: u64 = 10 * 1024 * 1024 * 1024; // 10 GiB

pub(crate) async fn download_file(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    url: &str,
    dest: &Path,
    start_p: f64,
    end_p: f64,
) -> Result<(), String> {
    let validated_url = crate::net::validate_public_https_url(url).await?;
    // No overall deadline: a big release keeps coming on a slow line. A minute without any data
    // ends it (the client's read timeout, and the guard on each chunk below).
    let client = crate::net::http_client_download()?;

    let resp = client
        .get(validated_url)
        .send()
        .await
        .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?
        .error_for_status()
        .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?;

    let total = resp.content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD_BYTES {
        return Err("DOWNLOAD_TOO_LARGE".into());
    }
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }
    let mut file = tokio::fs::File::create(dest)
        .await
        .map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();

    const STALLED: &str = "DOWNLOAD_STALLED";
    loop {
        let next_chunk = tokio::time::timeout(Duration::from_secs(60), stream.next())
            .await
            .map_err(|_| STALLED.to_string())?;
        let Some(chunk) = next_chunk else {
            break;
        };
        let bytes = chunk.map_err(|e| {
            if e.is_timeout() {
                STALLED.to_string()
            } else {
                format!("DOWNLOAD_INTERRUPTED|{}", e)
            }
        })?;
        downloaded = downloaded.saturating_add(bytes.len() as u64);
        if downloaded > MAX_DOWNLOAD_BYTES {
            return Err("DOWNLOAD_TOO_LARGE".into());
        }
        file.write_all(&bytes).await.map_err(|e| e.to_string())?;

        if last_emit.elapsed().as_millis() >= 180 {
            last_emit = std::time::Instant::now();
            let ratio = if total > 0 {
                (downloaded as f64 / total as f64).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let p = start_p + (end_p - start_p) * ratio;
            // In megabytes, one decimal: the interface writes them the player's way (45,2 / 45.2)
            let mb = |bytes: u64| (bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
            let text = if total > 0 {
                ProgressText::with("progress.downloadOf", json!({ "done": mb(downloaded), "total": mb(total) }))
            } else {
                ProgressText::with("progress.download", json!({ "done": mb(downloaded) }))
            };
            emit_progress(app, game_id, title, "download", p, text, None, false);
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    Ok(())
}

/// The number of entries a zip declares, read from its end records before `ZipArchive::new`,
/// which builds a record in memory (about 300 bytes) for each entry its directory declares: a
/// hostile release used to cost gigabytes before the entry limit was checked (NET-11).
///
/// Looks where the zip crate looks first: the end records near the end of the file (22 bytes,
/// then a comment of at most 65,535), and for ZIP64 the record that ends where its locator
/// starts. The largest count wins when there are several. When none of those can be used, the
/// zip crate goes on to earlier end records, as far as the start of the file: a zip whose records
/// counted here it cannot open, or with another record where they read, is refused (NET-04).
pub(crate) fn declared_zip_entries(file: &mut fs::File) -> Result<u64, String> {
    use std::io::{Seek, SeekFrom};
    const END: &[u8] = b"PK\x05\x06";
    const ZIP64_LOCATOR: &[u8] = b"PK\x06\x07";
    const ZIP64_END: &[u8] = b"PK\x06\x06";
    let le = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |n, &b| (n << 8) | u64::from(b));
    let read_at = |file: &mut fs::File, at: u64, buf: &mut [u8]| {
        file.seek(SeekFrom::Start(at)).is_ok() && file.read_exact(buf).is_ok()
    };
    let unreadable = |e: std::io::Error| format!("ZIP_UNREADABLE|{}", e);

    let len = file.seek(SeekFrom::End(0)).map_err(unreadable)?;
    let start = len.saturating_sub(22 + 65_535);
    let mut tail = vec![0u8; (len - start) as usize];
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.read_exact(&mut tail))
        .map_err(unreadable)?;

    let mut most: Option<u64> = None;
    // Where the records counted are, and the lowest place the zip crate reads from for them
    let mut counted: Vec<u64> = Vec::new();
    let mut floor = len;
    for i in (0..tail.len().saturating_sub(21)).filter(|&i| &tail[i..i + 4] == END) {
        let comment_len = le(&tail[i + 20..i + 22]) as usize;
        // Require the EOCD's declared comment length to land exactly at EOF so embedded `PK\x05\x06`
        // bytes inside `Stored` assets (e.g. PNG/ICO files) cannot forge false entry counts and
        // trailing bytes after an EOCD are rejected.
        if i + 22 + comment_len != tail.len() {
            continue;
        }
        let at = start + i as u64;
        let (on_disk, total) = (le(&tail[i + 8..i + 10]), le(&tail[i + 10..i + 12]));
        let mut count = on_disk.max(total);
        counted.push(at);
        floor = floor.min(at).min(le(&tail[i + 16..i + 20]));
        // Always inspect a ZIP64 locator immediately preceding the EOCD, even when the 16/32-bit
        // fields are below 0xFFFF / 0xFFFF_FFFF, matching `zip` crate 2.6.x behavior.
        let mut locator = [0u8; 20];
        let zip64 = at >= 20
            && read_at(file, at - 20, &mut locator)
            && &locator[..4] == ZIP64_LOCATOR;
        if zip64 {
            // Every archiver writes it right before the locator, 56 bytes long: any other is
            // refused rather than guessed at
            let mut record = [0u8; 56];
            let standard = at >= 76
                && read_at(file, at - 76, &mut record)
                && &record[..4] == ZIP64_END
                && le(&record[4..12]) == 44;
            if !standard {
                return Err("ZIP_INVALID".into());
            }
            count = count.max(le(&record[24..32])).max(le(&record[32..40]));
            counted.push(at - 76);
            floor = floor.min(le(&locator[8..16])).min(le(&record[48..56]));
        }
        most = Some(most.map_or(count, |m| m.max(count)));
    }
    let most = most.ok_or_else(|| "ZIP_INVALID".to_string())?;
    // More than any archive Mango opens: refused as it is
    if most > MAX_RELEASE_ZIP_FILES as u64 {
        file.seek(SeekFrom::Start(0)).map_err(unreadable)?;
        return Ok(most);
    }
    // Shown nothing before the floor, and no record from there on but those counted, the zip crate has
    // no earlier one to go back to: what it opens then, it opens in the file too
    if !only_records_at(file, floor, &counted).map_err(unreadable)? {
        return Err("ZIP_INVALID".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(unreadable)?;
    let opened = zip::ZipArchive::new(FromFloor { file: &mut *file, floor, at: 0 })
        .map(|archive| archive.len() as u64)
        .map_err(|e| format!("ZIP_UNREADABLE|{}", e));
    file.seek(SeekFrom::Start(0)).map_err(unreadable)?;
    Ok(most.max(opened?))
}

/// Whether the end records (and ZIP64 ones) of `file` from `from` on are all at one of `places`.
fn only_records_at(file: &mut fs::File, from: u64, places: &[u64]) -> std::io::Result<bool> {
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(from))?;
    // A megabyte at most, never more than what is left to read: an NES zip is forty kilobytes
    let left = file.metadata()?.len().saturating_sub(from);
    let mut chunk = vec![0u8; left.clamp(1, 1 << 20) as usize];
    // The last 3 bytes of the chunk before, where a record may start
    let mut window: Vec<u8> = Vec::new();
    let mut window_at = from;
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            return Ok(true);
        }
        window.extend_from_slice(&chunk[..n]);
        let records = window.windows(4).enumerate().filter(|(_, b)| *b == b"PK\x05\x06" || *b == b"PK\x06\x06");
        if records.map(|(i, _)| window_at + i as u64).any(|at| !places.contains(&at)) {
            return Ok(false);
        }
        let kept = window.len().saturating_sub(3);
        window_at += kept as u64;
        window.drain(..kept);
    }
}

/// The file as the zip crate is shown it before it opens it for real: zeros before `floor`, where none of
/// the records counted reads, so that it cannot go back to one there.
struct FromFloor<'a> {
    file: &'a mut fs::File,
    floor: u64,
    at: u64,
}

impl Read for FromFloor<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::io::{Seek, SeekFrom};
        if self.at >= self.floor {
            let n = self.file.read(buf)?;
            self.at += n as u64;
            return Ok(n);
        }
        let n = buf.len().min(usize::try_from(self.floor - self.at).unwrap_or(usize::MAX));
        buf[..n].fill(0);
        self.at += n as u64;
        self.file.seek(SeekFrom::Start(self.at))?;
        Ok(n)
    }
}

impl std::io::Seek for FromFloor<'_> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.at = self.file.seek(pos)?;
        Ok(self.at)
    }
}

/// A release that is its program alone, laid as it is: a Windows `.exe`.
pub(super) fn is_lone_program(name: &str) -> bool {
    name.to_lowercase().ends_with(".exe")
}

/// Unpacks a release into `into` and returns the folder of its files.
pub(super) fn unpack_files(release: &Path, into: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    return extract_zip_clean(release, into);
    #[cfg(not(windows))]
    super::linux_release::unpack(release, into)
}

/// Unpacks a `.zip` archive into `extract_dir` and returns the effective release root
/// (auto-unwrapping a single top-level directory such as `TotK-Setup-0.5.2-windows/`).
pub(super) fn extract_zip_clean(zip_path: &Path, extract_dir: &Path) -> Result<PathBuf, String> {
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(extract_dir);
    }
    fs::create_dir_all(extract_dir).map_err(|e| e.to_string())?;

    let mut file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let declared = declared_zip_entries(&mut file)?;
    if declared > MAX_RELEASE_ZIP_FILES as u64 {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_RELEASE_ZIP_FILES));
    }
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("ZIP_UNREADABLE|{}", e))?;
    // The zip crate goes on to an earlier end record when the last ones cannot be read
    if archive.len() > MAX_RELEASE_ZIP_FILES {
        return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_RELEASE_ZIP_FILES));
    }

    #[cfg(not(windows))]
    let mut links = super::linux_release::Links::default();
    let mut total_written: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if entry.is_symlink() {
            #[cfg(not(windows))]
            links.read(rel, &mut { entry });
            continue;
        }
        #[cfg(not(windows))]
        let mode = entry.unix_mode();
        let out_path = extract_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else {
            if let Some(p) = out_path.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            let remaining = MAX_RELEASE_ZIP_BYTES.saturating_sub(total_written);
            let mut limited = entry.take(remaining.saturating_add(1));
            let mut out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
            let n = std::io::copy(&mut limited, &mut out).map_err(|e| e.to_string())?;
            total_written = total_written.saturating_add(n);
            if total_written > MAX_RELEASE_ZIP_BYTES {
                return Err("ZIP_TOO_LARGE".into());
            }
            #[cfg(not(windows))]
            super::linux_release::set_mode(&out_path, mode);
        }
    }
    #[cfg(not(windows))]
    {
        links.make(extract_dir, total_written)?;
        super::linux_release::give_rights(extract_dir);
    }
    release_root(extract_dir)
}

/// The folder of a release's files in its unpacked archive: the only one there, or the archive's.
pub(super) fn release_root(extract_dir: &Path) -> Result<PathBuf, String> {
    let top_entries: Vec<PathBuf> = fs::read_dir(extract_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .collect();
    if top_entries.len() == 1 && top_entries[0].is_dir() {
        Ok(top_entries[0].clone())
    } else {
        Ok(extract_dir.to_path_buf())
    }
}

/// What recomps keep the player's settings in besides `.ini` files, at the top of their folder: deeper, files of
/// these names belong to the tools a release brings (REC-16).
const SETTINGS_FILES: [&str; 13] = [
    "launcher.cfg", "rom.cfg", "config.json", "settings.toml", "general.json", "graphics.json", "sound.json", "controls.json",
    "shipofharkinian.json", "2ship2harkinian.json", "data-folder.txt", "data_root.txt", "portable.txt",
];

/// A file of the player's that a release does not write over. `rel`: its place in the game's folder.
pub(super) fn should_preserve_existing_user_file(target: &Path, rel: &Path) -> bool {
    if !target.is_file() {
        return false;
    }
    let at_the_top = rel.components().count() == 1;
    let name = rel.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if at_the_top && SETTINGS_FILES.contains(&name.as_str()) {
        return true;
    }
    let ext_is_ini = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("ini"))
        .unwrap_or(false);
    if ext_is_ini {
        return true;
    }
    target
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.to_lowercase().ends_with("-install.json"))
        .unwrap_or(false)
}

/// What an overlay changed in a game's folder, so that an update that fails midway leaves the
/// folder as it was (NET-03). A file in use (a game started outside Mango, an antivirus), a full
/// disk or a failed rebuild used to leave half the old release and half the new one. A file
/// replaced is first moved aside: Windows lets a running program be renamed, never written over.
#[derive(Default)]
pub(super) struct OverlayJournal {
    /// The game's folder, when known: what is replaced waits at its top, out of the folders the new
    /// release builds the game with. A setup may take the print of all these hold, and refuses to
    /// build with one file more (DKB 0.7.1).
    game: Option<PathBuf>,
    /// Files written, each with its previous version moved aside (`None`: it was not there)
    files: Vec<(PathBuf, Option<PathBuf>)>,
    /// The same, as the disk knows them: two names of a release may be one file there, by their
    /// case alone
    written: HashSet<FileId>,
    /// Folders created
    dirs: Vec<PathBuf>,
}

/// The folder of the files replaced, at the top of the game's, and what ends the name of one that had
/// to wait next to its place.
const ASIDE: &str = ".mango-old";

/// What tells a file from another on its disk, whatever the case of its name.
#[cfg(windows)]
type FileId = String;
#[cfg(not(windows))]
type FileId = (u64, u64);

#[cfg(windows)]
fn id_of(file: &Path) -> Option<FileId> {
    file.is_file().then(|| file.to_string_lossy().to_lowercase())
}

#[cfg(not(windows))]
fn id_of(file: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    file.symlink_metadata().ok().filter(|meta| !meta.is_dir()).map(|meta| (meta.dev(), meta.ino()))
}

/// Next to the file `target`: where it waits when it cannot at the top of the game's folder.
fn beside(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(ASIDE);
    target.with_file_name(name)
}

/// Removes the files still waiting in a game's folder: Mango was closed in the middle of an
/// update, or a program was running during the last one. The player's own folders never hold any.
fn remove_leftovers(dir: &Path) {
    let _ = fs::remove_dir_all(dir.join(ASIDE));
    let left = walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            e.depth() != 1 || !is_player_folder(&e.file_name().to_string_lossy().to_lowercase())
        })
        .flatten()
        .filter(|e| e.file_type().is_file() && e.file_name().to_string_lossy().ends_with(ASIDE));
    for entry in left {
        let _ = fs::remove_file(entry.path());
    }
}

/// A folder of the game's own (its dump, its build, its saves...) that a release never writes over.
fn is_player_folder(lowercase_name: &str) -> bool {
    const FOLDERS: &[&str] = &[
        "game",
        "exefs",
        "romfs",
        "extracted",
        "profile",
        "save",
        "saves",
        "mods",
        "logs",
        "shader-cache",
    ];
    FOLDERS.contains(&lowercase_name)
}

impl OverlayJournal {
    /// What changes in the folder `game`.
    pub(super) fn of(game: &Path) -> Self {
        OverlayJournal { game: Some(game.to_path_buf()), ..Default::default() }
    }

    /// Creates `dir` and the folders missing above it.
    pub(super) fn create_dir(&mut self, dir: &Path) -> Result<(), String> {
        let missing: Vec<PathBuf> = dir
            .ancestors()
            .take_while(|d| !d.as_os_str().is_empty() && !d.exists())
            .map(Path::to_path_buf)
            .collect();
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        self.dirs.extend(missing.into_iter().rev());
        Ok(())
    }

    /// Copies `src` to `target`, the file there moved aside first.
    pub(super) fn copy_file(&mut self, src: &Path, target: &Path) -> Result<(), String> {
        self.set_aside(target)?;
        let failed = |e: std::io::Error| format!("COPY_FAILED|{}|{}", target.display(), e);
        fs::copy(src, target).map_err(failed)?;
        self.written.extend(id_of(target));
        Ok(())
    }

    /// Lays the link `rel` of the release `root` in the game's folder `game`, what is there moved aside
    /// first. One that leads out of the release, or nowhere, is left out: an archive's were already,
    /// not those an AppImage unpacks by itself. The others are written anew: by the name of the
    /// release's own folder (`../Game-1.0/lib`), one led to the game next to this one. On a disk
    /// without links, exFAT for one, what it leads to is copied in its place.
    #[cfg(not(windows))]
    fn copy_link(&mut self, rel: &Path, game: &Path, root: &Path) -> Result<(), String> {
        let (src, target) = (root.join(rel), game.join(rel));
        let Some(leads_to) = within(&src, root) else {
            return Ok(());
        };
        if let Some(parent) = target.parent() {
            self.create_dir(parent)?;
        }
        let to = way_between(rel, leads_to.strip_prefix(root).unwrap_or(&leads_to));
        self.set_aside(&target)?;
        if std::os::unix::fs::symlink(to, &target).is_ok() {
            self.written.extend(id_of(&target));
            return Ok(());
        }
        if leads_to.is_file() {
            return self.copy_file(&leads_to, &target);
        }
        for (file, inside) in files_for_link(&src, &leads_to, root) {
            let copy = target.join(&inside);
            if should_preserve_existing_user_file(&copy, &rel.join(&inside)) {
                continue;
            }
            if let Some(parent) = copy.parent() {
                self.create_dir(parent)?;
            }
            self.copy_file(&file, &copy)?;
        }
        Ok(())
    }

    /// Moves the file at `target` aside, if there is one: it goes once the release is kept, and
    /// comes back if it is undone.
    pub(super) fn set_aside(&mut self, target: &Path) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("COPY_FAILED|{}|{}", target.display(), e);
        // The release's own, just written: what it took the place of is aside already
        if id_of(target).is_some_and(|id| self.written.remove(&id)) {
            return fs::remove_file(target).map_err(failed);
        }
        // Move symlinks aside on every OS (Windows included, even dangling file symlinks) so
        // `fs::copy` never follows an existing link to write outside the game folder.
        let is_symlink = fs::symlink_metadata(target).is_ok_and(|m| m.file_type().is_symlink());
        let previous = if target.is_file() || is_symlink {
            if let Ok(meta) = fs::metadata(target) {
                let mut perms = meta.permissions();
                if cfg!(windows) && perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(target, perms);
                }
            }
            Some(self.move_aside(target).map_err(failed)?)
        } else {
            None
        };
        self.files.push((target.to_path_buf(), previous));
        Ok(())
    }

    /// Moves `target` to the top of the game's folder, by its number, or next to its place when that is on
    /// another disk, where a link of the player's leads. Says where.
    fn move_aside(&self, target: &Path) -> std::io::Result<PathBuf> {
        let to = |aside: PathBuf| {
            // Left by an update cut short, or by a program still running at the last one
            let _ = fs::remove_file(&aside);
            fs::rename(target, &aside).map(|()| aside)
        };
        let top = self.game.as_ref().map(|game| game.join(ASIDE));
        let moved = top.filter(|top| fs::create_dir_all(top).is_ok()).map(|top| to(top.join(self.files.len().to_string())));
        moved.and_then(Result::ok).map_or_else(|| to(beside(target)), Ok)
    }

    /// Puts the folder back as it was: the files written removed, then the folders created, when
    /// empty, then the previous files moved back. One of them may have given its place to a folder.
    pub(super) fn rollback(self) {
        for (target, _) in self.files.iter().rev() {
            let _ = fs::remove_file(target);
        }
        for dir in self.dirs.iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        for (target, previous) in self.files.into_iter().rev() {
            if let Some(aside) = previous {
                let _ = fs::rename(&aside, &target);
            }
        }
        leave_empty(self.game);
    }

    /// Keeps the new files: the previous ones go. A program still running cannot be deleted: its
    /// copy goes with the next update of the same file.
    pub(super) fn commit(self) {
        for (_, previous) in self.files {
            if let Some(aside) = previous {
                let _ = fs::remove_file(aside);
            }
        }
        leave_empty(self.game);
    }
}

/// Removes the folder of the files replaced, unless one could not leave it.
fn leave_empty(game: Option<PathBuf>) {
    if let Some(game) = game {
        let _ = fs::remove_dir(game.join(ASIDE));
    }
}

/// What `path` leads to, when that is in `root`, a real path.
#[cfg(not(windows))]
pub(super) fn within(path: &Path, root: &Path) -> Option<PathBuf> {
    fs::canonicalize(path).ok().filter(|real| real.starts_with(root))
}

/// The text of a link at `at` that leads to `to`, both from the top of the game's folder.
#[cfg(not(windows))]
fn way_between(at: &Path, to: &Path) -> PathBuf {
    let from: Vec<_> = at.parent().map(|dir| dir.components().collect()).unwrap_or_default();
    let shared = from.iter().zip(to.components()).take_while(|(a, b)| **a == *b).count();
    let up = from[shared..].iter().map(|_| Component::ParentDir);
    let way: PathBuf = up.chain(to.components().skip(shared)).collect();
    if way.as_os_str().is_empty() { PathBuf::from(".") } else { way }
}

/// The files to copy where `link` would lead to `folder`, each with its place in it: all it holds,
/// and what its own links to a file of `root` lead to. None for a link to a folder it lies in.
#[cfg(not(windows))]
pub(super) fn files_for_link(link: &Path, folder: &Path, root: &Path) -> Vec<(PathBuf, PathBuf)> {
    if link.parent().and_then(|at| fs::canonicalize(at).ok()).is_none_or(|at| at.starts_with(folder)) {
        return Vec::new();
    }
    walkdir::WalkDir::new(folder)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let file = within(entry.path(), root).filter(|file| file.is_file())?;
            Some((file, entry.path().strip_prefix(folder).ok()?.to_path_buf()))
        })
        .collect()
}

/// The files a scan reads a game's version in. They are laid last: a game whose update was cut
/// short (Mango closed, a power cut) still shows the version it had, and is offered it again.
fn tells_version(rel: &Path) -> bool {
    const FILES: &[&str] = &["recomplauncher.json", "version", "version.txt", "tools/version.txt"];
    let name = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    FILES.contains(&name.as_str())
}

/// Copies all files from `src_root` into `dst_root`, preserving user game/save/config directories
/// and `.ini` files. `journal` notes what changed, for the caller to keep or undo.
pub(super) fn overlay_release(
    src_root: &Path,
    dst_root: &Path,
    journal: &mut OverlayJournal,
) -> Result<(), String> {
    journal.create_dir(dst_root)?;
    remove_leftovers(dst_root);
    // The player's folders, as they are before the release: one it brings comes whole, though
    // the copy creates it before its files
    let players: Vec<String> = fs::read_dir(dst_root)
        .map(|entries| {
            entries
                .flatten()
                // A folder: a Linux program may be called `game` too
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .filter(|name| is_player_folder(name))
                .collect()
        })
        .unwrap_or_default();

    #[cfg(not(windows))]
    let real = |dir: &Path| fs::canonicalize(dir).map_err(|e| e.to_string());
    #[cfg(not(windows))]
    let (real_root, real_game) = (real(src_root)?, real(dst_root)?);
    let mut last = Vec::new();
    for entry in walkdir::WalkDir::new(src_root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .flatten()
    {
        if cfg!(windows) && entry.path_is_symlink() {
            continue;
        }
        let rel = match entry.path().strip_prefix(src_root) {
            Ok(r) if !r.as_os_str().is_empty() => r,
            _ => continue,
        };
        if let Some(first) = rel.components().next() {
            let first_lc = first.as_os_str().to_string_lossy().to_lowercase();
            if players.contains(&first_lc) {
                continue;
            }
        }
        let target = dst_root.join(rel);
        if entry.file_type().is_dir() {
            // Where an earlier release laid a link: the files would go where it leads, the saves for
            // one. A link of the player's, to another disk, stays
            #[cfg(not(windows))]
            if target.is_symlink() && within(&target, &real_game).is_some() {
                journal.set_aside(&target)?;
            }
            journal.create_dir(&target)?;
        } else if should_preserve_existing_user_file(&target, rel) {
            continue;
        } else if entry.path_is_symlink() {
            #[cfg(not(windows))]
            journal.copy_link(rel, dst_root, &real_root)?;
        } else if entry.file_type().is_file() {
            if tells_version(rel) {
                last.push((entry.path().to_path_buf(), target));
                continue;
            }
            if let Some(p) = target.parent() {
                journal.create_dir(p)?;
            }
            journal.copy_file(entry.path(), &target)?;
        }
    }
    for (src, target) in last {
        journal.copy_file(&src, &target)?;
    }
    Ok(())
}

/// `Kalamar_0.4.0_x64-setup.exe`: a program named after its version, which the next release brings
/// under another name. One without may be the player's own pick, which no release brings.
pub(super) fn named_after_version(exe_path: &str) -> bool {
    let name = Path::new(exe_path).file_name().unwrap_or_default().to_string_lossy();
    name.as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

/// `kalamar_0.5.0_x64-setup.exe`: `kalamar_#_x64-setup.exe` and `[0, 5, 0]`, the first numbers
/// joined by dots in a program's name, and the name around them.
fn version_in_name(name: &str) -> Option<(String, Vec<u64>)> {
    let bytes = name.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut parts = Vec::new();
        loop {
            let from = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            parts.push(name[from..i].parse::<u64>().ok()?);
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
            } else {
                break;
            }
        }
        if parts.len() >= 2 {
            return Some((format!("{}#{}", &name[..start], &name[i..]), parts));
        }
    }
    None
}

/// A script a Linux project starts its program with, for its own libraries or its folder:
/// `Run.sh`, `Play ClayFighter 64.sh`, `launch.sh`.
#[cfg(not(windows))]
fn is_start_script(name: &str) -> bool {
    name.ends_with(".sh") && ["run", "play", "launch", "start"].iter().any(|word| name.starts_with(word))
}

/// The programs of a folder a player could start, with their names in lowercase: on Linux, those
/// with the right to be, when any has it.
fn programs_in(dir: &Path) -> Vec<(String, PathBuf)> {
    let files = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let programs: Vec<(String, PathBuf)> = files
        .filter(|p| crate::system::is_program(p))
        .map(|p| (p.file_name().unwrap_or_default().to_string_lossy().to_lowercase(), p))
        .collect();
    #[cfg(not(windows))]
    if programs.iter().any(|(_, p)| crate::system::may_run(p)) {
        return programs.into_iter().filter(|(_, p)| crate::system::may_run(p)).collect();
    }
    programs
}

/// Picks the program to start for a release with no `recomplauncher.json` and no known layout:
/// a top-level program, preferably named after the project or the game (`hints`), else a
/// launcher; an updater only as a last resort, never an uninstaller or a runtime helper.
/// `None` when there is no such program.
pub(crate) fn find_fallback_exe(dir: &Path, hints: &[&str]) -> Option<PathBuf> {
    const HELPERS: &[&str] = &[
        "unins",
        "vc_redist",
        "vcredist",
        "dxsetup",
        "createdump",
        "crashpad",
        "crash_handler",
        "unitycrashhandler",
        "python",
        "ffmpeg",
        // What Linux projects ship beside their program
        #[cfg(not(windows))]
        "install",
        #[cfg(not(windows))]
        "add-to-steam",
        #[cfg(not(windows))]
        "build-",
    ];
    let simplify = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let keys: Vec<String> = hints
        .iter()
        .map(|h| simplify(h))
        .filter(|k| k.len() >= 3)
        .collect();
    let mut exes = programs_in(dir);
    #[cfg(not(windows))]
    let names: Vec<String> = exes.iter().map(|(name, _)| name.clone()).collect();
    // A Linux program says what it is made for: `pd.x86_64`, `Rocket-R-linux-x86_64.AppImage`
    let bare = |name: &str| {
        let name = name.trim_end_matches(".exe").trim_end_matches(".appimage").trim_end_matches(".sh");
        match cfg!(windows) {
            true => name.to_string(),
            false => ["x86_64", "x64", "linux"].iter().fold(name.to_string(), |n, word| n.replace(word, "")),
        }
    };
    let rank = |name: &str| {
        let stem = simplify(&bare(name));
        let mut score = 0;
        if keys.iter().any(|k| stem == *k) {
            score += 4;
        } else if keys.iter().any(|k| {
            (k.len() >= 4 && stem.contains(k.as_str())) || (stem.len() >= 4 && k.contains(stem.as_str()))
        }) {
            score += 3;
        }
        if name.contains("launcher") || name.contains("lanceur") {
            score += 2;
        }
        if name.contains("update") || name.contains("uninstall") {
            score -= 3;
        }
        // The script that starts the program, rather than the program itself
        #[cfg(not(windows))]
        if is_start_script(name) {
            score += 6;
        } else if name.ends_with(".sh") && names.iter().any(|other| other != name && bare(other) == bare(name)) {
            score += 1;
        }
        score
    };
    exes.retain(|(name, _)| !HELPERS.iter().any(|h| name.starts_with(h)));
    // Each update of a program named after its version leaves the previous one beside it: of one
    // name, only the newest counts
    let mut newest: HashMap<String, Vec<u64>> = HashMap::new();
    for (name, _) in &exes {
        if let Some((family, version)) = version_in_name(name) {
            let best = newest.entry(family).or_default();
            if version > *best {
                *best = version;
            }
        }
    }
    exes.retain(|(name, _)| version_in_name(name).is_none_or(|(family, version)| newest[&family] == version));
    exes.sort();
    // Best rank wins; on a tie the shortest name (the default build, not `pd.jpn.x86_64.exe`
    // next to `pd.x86_64.exe`), then the first in alphabetical order.
    let best = exes
        .iter()
        .enumerate()
        .max_by_key(|(i, (name, _))| {
            (rank(name), std::cmp::Reverse(name.len()), std::cmp::Reverse(*i))
        })
        .map(|(i, _)| i)?;
    Some(exes.swap_remove(best).1)
}
