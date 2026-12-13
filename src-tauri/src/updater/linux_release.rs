//! Unpacking a Linux release: a tarball, a zip or an AppImage, with the rights and the links its
//! files need.

use super::*;
use crate::system::{let_run, may_run, own_env, program_kind, starts};
use std::fs::File;
use std::io::BufReader;
use std::process::Stdio;

const MANIFEST: &str = "recomplauncher.json";
/// Where an AppImage's runtime puts what it is asked for.
const TAKEN_OUT: &str = "squashfs-root";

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
        .then(|| fs::read_to_string(into.join(TAKEN_OUT).join(MANIFEST)).ok())
        .flatten();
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
    let mut command = std::process::Command::new(appimage);
    command.arg("--appimage-extract").args(only).current_dir(into);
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
                let _ = runtime.kill();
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
        Box::new(lzma_rust2::XzReader::new(file, true))
    } else {
        Box::new(flate2::read::MultiGzDecoder::new(file))
    };
    let mut archive = tar::Archive::new(data);
    let mut links = Links::default();
    let (mut count, mut written) = (0usize, 0u64);
    for entry in archive.entries().map_err(unreadable)? {
        let mut entry = entry.map_err(unreadable)?;
        count += 1;
        if count > MAX_RELEASE_ZIP_FILES {
            return Err(format!("ZIP_TOO_MANY_FILES|{}", MAX_RELEASE_ZIP_FILES));
        }
        let Some(rel) = entry.path().ok().and_then(|p| plain(&p)) else {
            continue;
        };
        let out_path = extract_dir.join(&rel);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            if let Ok(Some(target)) = entry.link_name() {
                links.0.push(Link { at: rel, target: target.into_owned(), hard: kind.is_hard_link() });
            }
        } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
            let mode = entry.header().mode().ok();
            let remaining = MAX_RELEASE_ZIP_BYTES.saturating_sub(written);
            written += write_file(&mut (&mut entry).take(remaining.saturating_add(1)), &out_path)?;
            if written > MAX_RELEASE_ZIP_BYTES {
                return Err("ZIP_TOO_LARGE".into());
            }
            set_mode(&out_path, mode);
        }
    }
    links.make(extract_dir);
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
/// is ever written through a link.
#[derive(Default)]
pub(super) struct Links(Vec<Link>);

impl Links {
    /// A zip writes a symbolic link as a file that holds its target.
    pub(super) fn read(&mut self, at: PathBuf, target: &mut impl Read) {
        let mut text = String::new();
        if target.take(4096).read_to_string(&mut text).is_ok() {
            self.0.push(Link { at, target: PathBuf::from(text), hard: false });
        }
    }

    /// Makes those that lead to a file or a folder of `root`. The others are left out.
    pub(super) fn make(self, root: &Path) {
        let (mut made, mut to_copy) = (Vec::new(), Vec::new());
        for link in self.0 {
            let at = root.join(&link.at);
            if let Some(parent) = at.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if link.hard {
                if let Some(source) = plain(&link.target) {
                    let _ = fs::copy(root.join(source), &at);
                }
            } else if link.target.is_relative() && at.symlink_metadata().is_err() {
                match std::os::unix::fs::symlink(&link.target, &at) {
                    Ok(()) => made.push(at),
                    Err(_) => to_copy.push((at, link.target)),
                }
            }
        }
        // One may go through another: where each leads is known once they are all there
        let Ok(real_root) = fs::canonicalize(root) else {
            return;
        };
        for at in made {
            if within(&at, &real_root).is_none() {
                let _ = fs::remove_file(&at);
            }
        }
        // A disk without links, exFAT for one, gets copies. One may lead to another: as long as one
        // more can be made, the folders once the files in them are
        for folders in [false, true] {
            let copy = |(at, target): &(PathBuf, PathBuf)| copy_for_link(at, target, &real_root, folders);
            while let Some(i) = to_copy.iter().position(copy) {
                to_copy.remove(i);
            }
        }
    }
}

/// Puts at `at` a copy of what a link there would lead to in `root`: a file or, with `folders`, a
/// folder. False when there is none.
fn copy_for_link(at: &Path, target: &Path, root: &Path, folders: bool) -> bool {
    let Some(leads_to) = at.parent().and_then(|dir| within(&dir.join(target), root)) else {
        return false;
    };
    if leads_to.is_file() {
        return fs::copy(leads_to, at).is_ok();
    }
    folders
        && files_for_link(at, &leads_to, root).into_iter().fold(false, |copied, (file, rel)| {
            let to = at.join(rel);
            let made = to.parent().is_some_and(|dir| fs::create_dir_all(dir).is_ok());
            made && fs::copy(file, to).is_ok() || copied
        })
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
        let gz = flate2::write::GzEncoder::new(File::create(path).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        for (name, data, mode) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(*mode);
            header.set_cksum();
            tar.append_data(&mut header, name, *data).unwrap();
        }
        for (name, target) in links {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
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
        let copied = |at: &str, target: &str| copy_for_link(&root.join(at), Path::new(target), &root, true);
        // Not before what it leads to
        assert!(!copied("lib/libSDL3.so", "libSDL3.so.0"));
        assert!(copied("lib/libSDL3.so.0", "libSDL3.so.0.4.0") && copied("lib/libSDL3.so", "libSDL3.so.0"));
        assert_eq!(fs::read(root.join("lib/libSDL3.so")).unwrap(), b"the library");
        assert!(!copied("out", "../secret") && !root.join("out").exists());
        // A folder comes whole, but for one the link lies in
        assert!(copied("lib64", "lib"));
        assert_eq!(fs::read(root.join("lib64/libSDL3.so.0")).unwrap(), b"the library");
        assert!(!copied("here", ".") && !copied("lib/up", "..") && !root.join("here").exists());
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
