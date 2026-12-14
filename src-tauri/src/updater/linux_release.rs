//! Unpacking a Linux release: a tarball, a zip or an AppImage, with the rights and the links its
//! files need.

use super::*;
use crate::scanner::{read_text_capped, MAX_MANIFEST_BYTES};
use crate::system::{let_run, may_run, own_env, program_kind, starts};
use std::fs::File;
use std::io::BufReader;
use std::process::Stdio;

const MANIFEST: &str = "recomplauncher.json";
/// Where an AppImage's runtime puts what it is asked for.
const TAKEN_OUT: &str = "squashfs-root";
/// The memory a `.tar.xz` may ask for, in KiB: `xz -9` takes 65 MiB, and a file may ask for 4 GiB.
const MAX_XZ_MEMORY: u32 = 256 * 1024;

pub(super) fn is_appimage(file: &Path) -> bool {
    file.extension().is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
}

fn is_tarball(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    [".tar.gz", ".tgz", ".tar.xz"].iter().any(|ext| name.ends_with(ext))
}

/// Unpacks a release into `into` and returns the folder of its files. GitHub zips what a build
/// leaves, often one tarball (`Zelda64Recompiled.tar.gz`) or one AppImage: it is unpacked in turn.
pub(super) fn unpack(file: &Path, into: &Path) -> Result<PathBuf, String> {
    let root = unpack_one(file, into)?;
    if is_appimage(file) {
        return Ok(root);
    }
    let mut files = fs::read_dir(&root).map_err(|e| e.to_string())?.flatten().map(|e| e.path());
    match (files.next(), files.next()) {
        (Some(inner), None) if is_appimage(&inner) || is_tarball(&inner) => {
            unpack_one(&inner, &into.with_extension("inner"))
        }
        _ => Ok(root),
    }
}

fn unpack_one(file: &Path, into: &Path) -> Result<PathBuf, String> {
    if is_appimage(file) {
        unpack_appimage(file, into)
    } else if is_tarball(file) {
        extract_tar_clean(file, into)
    } else {
        extract_zip_clean(file, into)
    }
}

/// An AppImage is laid as it is, beside the manifest it holds, if any. When that manifest starts a
/// program of its inside (`AppRun`, `setup.sh`), all it holds is laid instead.
fn unpack_appimage(file: &Path, into: &Path) -> Result<PathBuf, String> {
    let unreadable = |e: std::io::Error| format!("ZIP_UNREADABLE|{}", e);
    let _ = fs::remove_dir_all(into);
    fs::create_dir_all(into).map_err(unreadable)?;
    let_run(file);
    let manifest = take_out(file, into, Some(MANIFEST), Duration::from_secs(60))
        .then(|| into.join(TAKEN_OUT).join(MANIFEST))
        .filter(|path| !path.is_symlink())
        .and_then(|path| read_text_capped(&path, MAX_MANIFEST_BYTES));
    let programs = manifest.as_deref().map(programs_of).unwrap_or_default();
    let named = programs.iter().find(|program| is_appimage(Path::new(program)));
    if !programs.is_empty() && named.is_none() {
        return match take_out(file, into, None, Duration::from_secs(900)) {
            true => Ok(into.join(TAKEN_OUT)),
            false => Err("ZIP_INVALID".into()),
        };
    }

    let own_name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = named.and_then(|name| validate_single_filename(name, "program").ok()).unwrap_or(own_name);
    let laid = into.join("release");
    fs::create_dir_all(&laid).map_err(unreadable)?;
    if fs::rename(file, laid.join(&name)).is_err() {
        fs::copy(file, laid.join(&name)).map_err(unreadable)?;
    }
    if let Some(manifest) = manifest.filter(|_| !programs.is_empty()) {
        fs::write(laid.join(MANIFEST), manifest).map_err(unreadable)?;
    }
    Ok(laid)
}

/// The programs a manifest starts or prepares the game with, on this system.
fn programs_of(manifest: &str) -> Vec<String> {
    let Ok(manifest) = serde_json::from_str::<Value>(manifest.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    ["start", "prepare"]
        .iter()
        .filter_map(|step| manifest.get(step)?.get("program")?.as_array())
        .flatten()
        .filter_map(Value::as_str)
        .filter(|program| starts(program))
        .map(String::from)
        .collect()
}

/// Has an AppImage's own runtime write what it holds (`only` one file of it, or all) into
/// `into/squashfs-root`. Its program is not started. False when it could not, or took too long.
fn take_out(appimage: &Path, into: &Path, only: Option<&str>, limit: Duration) -> bool {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(appimage);
    command.arg("--appimage-extract").args(only).current_dir(into).process_group(0);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    own_env(&mut command);
    let Ok(mut runtime) = command.spawn() else {
        return false;
    };
    let until = std::time::Instant::now() + limit;
    loop {
        match runtime.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if std::time::Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                // With whatever it started
                // SAFETY: a signal to the group made for it above, which it still leads
                unsafe { libc::kill(-(runtime.id() as i32), libc::SIGKILL) };
                let _ = runtime.wait();
                return false;
            }
        }
    }
}

/// `path` without its `.`; `None` when it leads out of the archive's folder.
fn plain(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Unpacks a tarball, within the limits of a zip.
fn extract_tar_clean(tarball: &Path, extract_dir: &Path) -> Result<PathBuf, String> {
    let unreadable = |e: std::io::Error| format!("ZIP_UNREADABLE|{}", e);
    let _ = fs::remove_dir_all(extract_dir);
    fs::create_dir_all(extract_dir).map_err(|e| e.to_string())?;

    let file = BufReader::with_capacity(1 << 20, File::open(tarball).map_err(unreadable)?);
    let data: Box<dyn Read> = if tarball.extension().is_some_and(|e| e.eq_ignore_ascii_case("xz")) {
        Box::new(lzma_rust2::XzReader::new_mem_limit(file, true, MAX_XZ_MEMORY))
    } else {
        Box::new(flate2::read::MultiGzDecoder::new(file))
    };
    let mut archive = tar::Archive::new(data);
    let mut links = Links::default();
    let (mut count, mut written) = (0usize, 0u64);
    // What is left out is read all the same, to reach what follows: it counts too
    let count_in = |written: &mut u64, size: u64| {
        *written = written.saturating_add(size);
        if *written > MAX_RELEASE_ZIP_BYTES { Err("ZIP_TOO_LARGE".to_string()) } else { Ok(()) }
    };
    for entry in archive.entries().map_err(unreadable)? {
        let mut entry = entry.map_err(unreadable)?;
        count += 1;
        if count > MAX_RELEASE_ZIP_FILES {
            return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_RELEASE_ZIP_FILES));
        }
        let Some(rel) = entry.path().ok().and_then(|p| plain(&p)) else {
            count_in(&mut written, entry.size())?;
            continue;
        };
        let out_path = extract_dir.join(&rel);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            count_in(&mut written, entry.size())?;
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            count_in(&mut written, entry.size())?;
            if let Ok(Some(target)) = entry.link_name() {
                links.0.push(Link { at: rel, target: target.into_owned(), hard: kind.is_hard_link() });
            }
        } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
            let mode = entry.header().mode().ok();
            let remaining = MAX_RELEASE_ZIP_BYTES.saturating_sub(written);
            let size = write_file(&mut (&mut entry).take(remaining.saturating_add(1)), &out_path)?;
            count_in(&mut written, size)?;
            set_mode(&out_path, mode);
        } else {
            count_in(&mut written, entry.size())?;
        }
    }
    links.make(extract_dir, written)?;
    give_rights(extract_dir);
    release_root(extract_dir)
}

fn write_file(data: &mut impl Read, path: &Path) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = File::create(path).map_err(|e| e.to_string())?;
    std::io::copy(data, &mut out).map_err(|e| format!("ZIP_UNREADABLE|{}", e))
}

/// The rights an archive gives a file, the player keeping theirs on it.
pub(super) fn set_mode(path: &Path, mode: Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(mode) = mode.filter(|mode| mode & 0o777 != 0) {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o755 | 0o600));
    }
}

/// An archive that went through GitHub's artifacts or another system lost every right to start its
/// programs: they get it back.
pub(super) fn give_rights(dir: &Path) {
    let files = || {
        walkdir::WalkDir::new(dir)
            .follow_links(false)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(walkdir::DirEntry::into_path)
    };
    if !files().any(|file| may_run(&file)) {
        files().filter(|file| program_kind(file).is_some()).for_each(|file| let_run(&file));
    }
}

struct Link {
    at: PathBuf,
    target: PathBuf,
    /// Another name for a file of the archive, not a path to it.
    hard: bool,
}

/// The links of an archive (`libSDL3.so` to `libSDL3.so.0`), made once all its files are there: none
/// is ever written through a link, nor read through one that leads out.
#[derive(Default)]
pub(super) struct Links(Vec<Link>);

impl Links {
    /// A zip writes a symbolic link as a file that holds its target.
    pub(super) fn read(&mut self, at: PathBuf, target: &mut impl Read) {
        let mut text = String::new();
        if let (Some(at), Ok(_)) = (plain(&at), target.take(4096).read_to_string(&mut text)) {
            self.0.push(Link { at, target: PathBuf::from(text), hard: false });
        }
    }

    /// Makes those that lead to a file or a folder of `root`. The others are left out. What is copied
    /// for them adds to `written`, the bytes the archive wrote already.
    pub(super) fn make(self, root: &Path, mut written: u64) -> Result<(), String> {
        let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
        let (hard, links): (Vec<Link>, Vec<Link>) = self.0.into_iter().partition(|link| link.hard);
        let (mut made, mut to_copy) = (Vec::new(), Vec::new());
        for link in links.into_iter().filter(|link| link.target.is_relative()) {
            let Some(at) = place_for(&link.at, &root) else {
                continue;
            };
            match std::os::unix::fs::symlink(&link.target, &at) {
                Ok(()) => made.push(at),
                Err(_) => to_copy.push((at, link.target)),
            }
        }
        // One may go through another: where each leads is known once they are all there
        for at in made {
            if within(&at, &root).is_none() {
                let _ = fs::remove_file(&at);
            }
        }
        // Another name for a file, now that no link leads out
        for link in hard {
            let file = plain(&link.target).and_then(|file| within(&root.join(file), &root)).filter(|f| f.is_file());
            if let (Some(file), Some(at)) = (file, place_for(&link.at, &root)) {
                copy_within(&file, &at, &mut written)?;
            }
        }
        // A disk without links, exFAT for one, gets copies. One may lead to another: as long as one
        // more can be made, the folders once the files in them are
        for folders in [false, true] {
            let mut left = to_copy.len() + 1;
            while to_copy.len() < left {
                left = to_copy.len();
                let mut waiting = Vec::new();
                for (at, target) in to_copy {
                    if !copy_for_link(&at, &target, &root, folders, &mut written)? {
                        waiting.push((at, target));
                    }
                }
                to_copy = waiting;
            }
        }
        Ok(())
    }
}

/// Where `rel` goes in `root`: its folders made, nothing there yet. `None` when one of them is a link,
/// which no honest archive writes through.
fn place_for(rel: &Path, root: &Path) -> Option<PathBuf> {
    let mut at = root.to_path_buf();
    for folder in rel.parent()?.components() {
        at.push(folder);
        match at.symlink_metadata() {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return None,
            Err(_) => fs::create_dir(&at).ok()?,
        }
    }
    at.push(rel.file_name()?);
    at.symlink_metadata().is_err().then_some(at)
}

/// Copies a file of the release under another name, within the room a release has. False when the
/// disk would not.
fn copy_within(from: &Path, to: &Path, written: &mut u64) -> Result<bool, String> {
    *written = written.saturating_add(fs::metadata(from).map_or(0, |meta| meta.len()));
    if *written > MAX_RELEASE_ZIP_BYTES {
        return Err("ZIP_TOO_LARGE".into());
    }
    Ok(fs::copy(from, to).is_ok())
}

/// Puts at `at` a copy of what a link there would lead to in `root`: a file or, with `folders`, a
/// folder. False when there is none.
fn copy_for_link(at: &Path, target: &Path, root: &Path, folders: bool, written: &mut u64) -> Result<bool, String> {
    let Some(leads_to) = at.parent().and_then(|dir| within(&dir.join(target), root)) else {
        return Ok(false);
    };
    if leads_to.is_file() {
        return copy_within(&leads_to, at, written);
    }
    let mut copied = false;
    if folders {
        for (file, rel) in files_for_link(at, &leads_to, root) {
            let to = at.join(rel);
            if to.parent().is_some_and(|dir| fs::create_dir_all(dir).is_ok()) {
                copied |= copy_within(&file, &to, written)?;
            }
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PROGRAM: &[u8] = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0";

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mango-release-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// A tarball of these files, each with its rights, and of these symbolic links.
    fn tarball(path: &Path, files: &[(&str, &[u8], u32)], links: &[(&str, &str)]) {
        let links: Vec<_> = links.iter().map(|(at, to)| (*at, *to, tar::EntryType::Symlink)).collect();
        tarball_of(path, files, &links);
    }

    fn tarball_of(path: &Path, files: &[(&str, &[u8], u32)], links: &[(&str, &str, tar::EntryType)]) {
        let gz = flate2::write::GzEncoder::new(File::create(path).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (name, data, mode) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(*mode);
            header.set_cksum();
            tar.append_data(&mut header, name, *data).unwrap();
        }
        for (name, target, kind) in links {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(*kind);
            header.set_size(0);
            tar.append_link(&mut header, name, target).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn a_disk_without_links_gets_copies_of_what_they_lead_to() {
        let dir = Dir::new();
        let root = fs::canonicalize(&dir.0).unwrap().join("game");
        fs::create_dir_all(root.join("lib")).unwrap();
        fs::write(root.join("lib/libSDL3.so.0.4.0"), b"the library").unwrap();
        fs::write(dir.0.join("secret"), b"the player's").unwrap();
        let copied = |at: &str, target: &str| {
            copy_for_link(&root.join(at), Path::new(target), &root, true, &mut 0).unwrap()
        };
        // Not before what it leads to
        assert!(!copied("lib/libSDL3.so", "libSDL3.so.0"));
        assert!(copied("lib/libSDL3.so.0", "libSDL3.so.0.4.0") && copied("lib/libSDL3.so", "libSDL3.so.0"));
        assert_eq!(fs::read(root.join("lib/libSDL3.so")).unwrap(), b"the library");
        assert!(!copied("out", "../secret") && !root.join("out").exists());
        // A folder comes whole, but for one the link lies in
        assert!(copied("lib64", "lib"));
        assert_eq!(fs::read(root.join("lib64/libSDL3.so.0")).unwrap(), b"the library");
        assert!(!copied("here", ".") && !copied("lib/up", "..") && !root.join("here").exists());
        // Copies count with the rest of the release: a few links could fill the disk
        let full = copy_for_link(&root.join("more"), Path::new("lib"), &root, true, &mut MAX_RELEASE_ZIP_BYTES.clone());
        assert_eq!(full, Err("ZIP_TOO_LARGE".to_string()));
    }

    #[test]
    fn a_tarball_never_writes_nor_reads_through_its_links() {
        use tar::EntryType::{Link as Hard, Symlink};
        let dir = Dir::new();
        fs::write(dir.0.join("secret"), b"the player's").unwrap();
        let home = dir.0.join("home");
        fs::create_dir_all(&home).unwrap();
        let file = dir.0.join("Game-linux-x64.tar.gz");
        tarball_of(
            &file,
            &[("Game-1.0/Game", PROGRAM, 0o755), ("Game-1.0/payload", b"payload", 0o644)],
            &[
                // A folder that is the player's, then files through it
                ("Game-1.0/out", "../../home", Symlink),
                ("Game-1.0/out/autostart.desktop", "Game-1.0/payload", Hard),
                ("Game-1.0/out/sub/link", "x", Symlink),
                // A file of the player's, then its content under another name
                ("Game-1.0/leak", "../../secret", Symlink),
                ("Game-1.0/stolen.txt", "Game-1.0/leak", Hard),
                ("Game-1.0/Also", "Game-1.0/Game", Hard),
            ],
        );
        let root = unpack(&file, &dir.0.join("unpacked")).unwrap();
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0, "nothing in the player's folder");
        assert!(!root.join("stolen.txt").exists() && fs::symlink_metadata(root.join("leak")).is_err());
        assert_eq!(fs::read(root.join("Also")).unwrap(), PROGRAM, "its own files have their other names");
    }

    #[test]
    fn a_tarball_keeps_its_rights_and_its_own_links() {
        let dir = Dir::new();
        fs::write(dir.0.join("secret"), b"the player's").unwrap();
        let file = dir.0.join("Game-linux-x64.tar.gz");
        tarball(
            &file,
            &[
                ("Game-1.0/Game", PROGRAM, 0o755),
                ("Game-1.0/README.txt", b"read me", 0o644),
                ("Game-1.0/lib/libSDL3.so.0", PROGRAM, 0o644),
            ],
            &[
                ("Game-1.0/lib/libSDL3.so", "libSDL3.so.0"),
                ("Game-1.0/lib/gone.so", "missing.so.1"),
                ("Game-1.0/out", "../../../secret"),
                ("Game-1.0/etc", "/etc"),
                // Through another link: a folder that looks one level deeper than it is
                ("Game-1.0/here", "."),
                ("Game-1.0/around", "here/../../../secret"),
            ],
        );
        let root = unpack(&file, &dir.0.join("unpacked")).unwrap();
        assert!(root.ends_with("Game-1.0"), "{}", root.display());
        assert!(may_run(&root.join("Game")) && !may_run(&root.join("README.txt")));
        assert_eq!(fs::read_link(root.join("lib/libSDL3.so")).unwrap(), Path::new("libSDL3.so.0"));
        for out in ["lib/gone.so", "out", "etc", "around"] {
            assert!(fs::symlink_metadata(root.join(out)).is_err(), "{out} leads out of the release");
        }
    }

    #[test]
    fn a_tarball_alone_in_a_zip_is_unpacked_too() {
        // As GitHub's artifacts make them: the zip holds no right, the tarball does
        let dir = Dir::new();
        let inner = dir.0.join("Zelda64Recompiled.tar.gz");
        tarball(&inner, &[("Zelda64Recompiled", PROGRAM, 0o755), ("assets/a.bin", b"a", 0o644)], &[]);
        let file = dir.0.join("Zelda64Recompiled-Linux-X64.zip");
        let mut zip = zip::ZipWriter::new(File::create(&file).unwrap());
        zip.start_file("Zelda64Recompiled.tar.gz", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&fs::read(&inner).unwrap()).unwrap();
        zip.finish().unwrap();
        let root = unpack(&file, &dir.0.join("unpacked")).unwrap();
        assert!(may_run(&root.join("Zelda64Recompiled")) && root.join("assets/a.bin").is_file());
    }

    #[test]
    fn a_zip_that_lost_every_right_gives_them_back_to_its_programs() {
        let dir = Dir::new();
        let zipped = |name: &str, files: &[(&str, &[u8], u32)]| {
            let file = dir.0.join(name);
            let mut zip = zip::ZipWriter::new(File::create(&file).unwrap());
            for (name, data, mode) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default().unix_permissions(*mode)).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
            unpack(&file, &dir.0.join(format!("{name}.d"))).unwrap()
        };
        let files: [(&str, &[u8], u32); 4] = [
            ("pd/pd.x86_64", PROGRAM, 0o644),
            ("pd/libSDL2-2.0.so.0", PROGRAM, 0o644),
            ("pd/run.sh", b"#!/bin/sh\n", 0o644),
            ("pd/README.txt", b"read me", 0o644),
        ];
        let root = zipped("lost-linux.zip", &files);
        assert!(may_run(&root.join("pd.x86_64")) && may_run(&root.join("run.sh")));
        assert!(!may_run(&root.join("README.txt")) && !may_run(&root.join("libSDL2-2.0.so.0")));
        // One that has them keeps them as they are
        let mut kept = files;
        kept[0].2 = 0o755;
        let root = zipped("kept-linux.zip", &kept);
        assert!(may_run(&root.join("pd.x86_64")) && !may_run(&root.join("run.sh")));
    }

    /// An AppImage as far as Mango sees one: a runtime that answers `--appimage-extract`.
    fn appimage(path: &Path, manifest: Option<&str>) {
        let manifest = manifest.map(|m| format!("printf '%s' '{m}' > squashfs-root/recomplauncher.json")).unwrap_or_default();
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --appimage-extract ] || exit 9\nmkdir -p squashfs-root\n{manifest}\n\
             [ -n \"$2\" ] || {{ printf x > squashfs-root/AppRun; chmod +x squashfs-root/AppRun; }}\n"
        );
        fs::write(path, script).unwrap();
    }

    #[test]
    fn an_appimage_is_laid_with_its_manifest() {
        let dir = Dir::new();
        let file = dir.0.join("HeyListen-v0.4.4-Linux-x64.AppImage");
        let names = |root: &Path| {
            let mut names: Vec<String> =
                fs::read_dir(root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        // Under the name its manifest starts it by, which stays the same from one release to the next
        appimage(&file, Some(r#"{"start":{"program":["HeyListen.exe","HeyListen.AppImage"]}}"#));
        let root = unpack(&file, &dir.0.join("a")).unwrap();
        assert_eq!(names(&root), ["HeyListen.AppImage", "recomplauncher.json"]);
        assert!(may_run(&root.join("HeyListen.AppImage")));
        // The name stands in the preparation alone
        appimage(&file, Some(r#"{"start":{"program":["game/xcx"]},"prepare":{"program":["XCX-Setup.AppImage"]}}"#));
        assert_eq!(names(&unpack(&file, &dir.0.join("b")).unwrap()), ["XCX-Setup.AppImage", "recomplauncher.json"]);
        // A program of its inside: all it holds
        appimage(&file, Some(r#"{"start":{"program":["mkw.exe","AppRun"]}}"#));
        assert_eq!(names(&unpack(&file, &dir.0.join("c")).unwrap()), ["AppRun", "recomplauncher.json"]);
        // Nothing for Linux, or no manifest: the AppImage alone, under its own name
        for manifest in [Some(r#"{"start":{"program":["game/totk.exe"]}}"#), None] {
            appimage(&file, manifest);
            let root = unpack(&file, &dir.0.join("d")).unwrap();
            assert_eq!(names(&root), ["HeyListen-v0.4.4-Linux-x64.AppImage"]);
        }
    }
}
