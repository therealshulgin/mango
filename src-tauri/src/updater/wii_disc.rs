//! An encrypted Wii image (`.wbfs`, `.iso`, `.ciso`) given without the console's common key, which Mango
//! never gives: Mango's own Dolphin, when it is installed, reads the image with the key it has and lays out
//! its game's files, which the builder takes in place of the image (FaceShip). They are Mango's for the
//! time of the preparation only: the builder keeps its own copy.

use super::*;
use crate::models::PrepareInputSpec;

/// Dolphin's tool beside it, once Mango installed Dolphin: the version Mango has now, or one before it that
/// an update of Mango has not replaced yet, which lays out a disc as well. On Windows only: the Wii's
/// recomp is.
fn dolphin_tool() -> Option<PathBuf> {
    use crate::emulation::engine::{engine_dir, has_earlier, is_installed, DOLPHIN};
    if cfg!(not(windows)) {
        return None;
    }
    let tool = engine_dir(&DOLPHIN).join("DolphinTool.exe");
    ((is_installed(&DOLPHIN) || has_earlier(&DOLPHIN)) && tool.is_file()).then_some(tool)
}

/// Whether Mango has `engine` now, which lays out what an input is needed for without it.
pub(crate) fn spares(engine: &str) -> bool {
    engine == "dolphin" && dolphin_tool().is_some()
}

/// The inputs among `specs` that Mango's engines spare the player now.
pub fn spared_inputs(specs: &[PrepareInputSpec]) -> Vec<String> {
    let spared = |spec: &&PrepareInputSpec| spec.spared_by.as_deref().is_some_and(spares);
    specs.iter().filter(spared).map(|spec| spec.id.clone()).collect()
}

/// The input that Dolphin lays out for this preparation, and the image given for it: one that the key, left
/// empty, is needed for.
pub(super) fn to_lay_out(specs: &[PrepareInputSpec], inputs: &HashMap<String, String>) -> Option<(String, PathBuf)> {
    let given = |id: &str| inputs.get(id).map(|value| value.trim()).filter(|value| !value.is_empty());
    let key = specs.iter().find(|spec| spec.spared_by.as_deref().is_some_and(spares) && given(&spec.id).is_none())?;
    key.needed_for.iter().find_map(|(id, kinds)| {
        let image = PathBuf::from(given(id)?);
        let kind = image.extension()?.to_string_lossy().to_lowercase();
        (kinds.contains(&kind) && image.is_file()).then(|| (id.clone(), image))
    })
}

/// How long Dolphin has to lay out a disc's files: a few seconds a gigabyte on a fast disk.
const LAYING_OUT: Duration = Duration::from_secs(20 * 60);
/// How often its tool is looked at while it works.
const LOOKED_AT: Duration = Duration::from_millis(500);

/// How Dolphin's tool ended.
enum Ended {
    Status(std::io::Result<std::process::ExitStatus>),
    /// Past `LAYING_OUT`
    Late,
    /// A window of its own asked something: a damaged image, it waits for an answer nobody gives
    Asked,
}

/// Removes what Dolphin laid out, once its tool is gone: a file it still held would stay. Away from the
/// tasks that answer the window.
pub(super) async fn remove_laid_out(into: &Path) {
    let into = into.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || match into.exists() {
        true => crate::guards::retrying(|| fs::remove_dir_all(&into)),
        false => Ok(()),
    })
    .await;
}

/// Dolphin's tool given `args`, run as a preparation runs a program: in Mango's Dolphin's folder, without a
/// window, its number known to the preparation, stopped at once when it was as it started.
async fn tool_run(preparing: &Preparing, tool: &Path, args: &[&std::ffi::OsStr], stdout: std::process::Stdio, stderr: std::process::Stdio) -> Result<tokio::process::Child, String> {
    let mut command = Command::new(tool);
    command
        .args(args)
        .current_dir(tool.parent().unwrap_or(Path::new(".")))
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let child = command.spawn().map_err(|e| format!("PROGRAM_START_FAILED|{}|{}", tool.display(), e))?;
    preparing.runs(child.id());
    if let Some(pid) = child.id().filter(|_| preparing.stopped()) {
        let _ = crate::launcher::force_to_close(pid).await;
    }
    Ok(child)
}

/// Waits for Dolphin's tool, looked at as it works: never past `LAYING_OUT`, nor past a window of its own,
/// which asks what nobody answers (RW-02). It has ended when this returns.
async fn watched(child: &mut tokio::process::Child) -> Ended {
    let (pid, started) = (child.id(), std::time::Instant::now());
    let ended = loop {
        tokio::select! {
            status = child.wait() => break Ended::Status(status),
            _ = tokio::time::sleep(LOOKED_AT) => {
                if started.elapsed() >= LAYING_OUT {
                    break Ended::Late;
                }
                if pid.is_some_and(asks_something) {
                    break Ended::Asked;
                }
            }
        }
    };
    if !matches!(ended, Ended::Status(_)) {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(10), child.wait()).await;
    }
    ended
}

/// What Dolphin's check of a disc found that may keep its game from working: the problems of medium or high
/// severity, as Dolphin itself ranks them. Low ones are not: no update partition, the unused blocks a format
/// leaves out (a `.wbfs` does), the size an image does not keep.
fn serious_problems(report: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut severity = "";
    for line in report.lines().map(str::trim) {
        if let Some(said) = line.strip_prefix("Severity:") {
            severity = said.trim();
        } else if let Some(summary) = line.strip_prefix("Summary:").filter(|_| matches!(severity, "Medium" | "High")) {
            found.push(summary.trim().to_string());
        }
    }
    found
}

/// `image` read whole by Dolphin's tool before it is laid out: laid out, a damaged image gives its files as
/// they are, without a word, and the builder would build a game from them. What is wrong goes to the banner's
/// lines and to the report.
async fn checked(app: &AppHandle, preparing: &Preparing, game: &GameEntry, tool: &Path, image: &Path) -> Result<(), String> {
    use tokio::io::AsyncReadExt;
    emit_progress(app, &game.id, &game.name, "build", 0.04, ProgressText::key("progress.wiiVerify"), None, false);
    let word = std::ffi::OsStr::new;
    let args = [word("verify"), word("-i"), image.as_os_str()];
    let mut child = tool_run(preparing, tool, &args, std::process::Stdio::piped(), std::process::Stdio::null()).await?;
    let stdout = child.stdout.take();
    let reading = tokio::spawn(async move {
        let mut report = String::new();
        if let Some(out) = stdout {
            let _ = out.take(64 * 1024).read_to_string(&mut report).await;
        }
        report
    });
    let ended = watched(&mut child).await;
    preparing.runs(None);
    let report = drained(reading, Duration::from_secs(3)).await;
    let damaged = || format!("WII_EXTRACT_DAMAGED|{}", image.file_name().unwrap_or_default().to_string_lossy());
    let failed = match ended {
        _ if preparing.stopped() => Some(STOPPED.to_string()),
        Ended::Late => Some("WII_EXTRACT_TIMEOUT".to_string()),
        Ended::Status(Err(e)) => Some(format!("WII_EXTRACT_FAILED|{e}")),
        // A window of its own, or an image it cannot read through: one cut short, for the most part
        Ended::Asked => Some(damaged()),
        // Its own word for an image it cannot take is 1: ended any other way, it crashed or was killed, and the
        // player's disc is no worse for it (P-12)
        Ended::Status(Ok(status)) if status.code() == Some(1) => Some(damaged()),
        Ended::Status(Ok(status)) if !status.success() => Some(format!("WII_EXTRACT_FAILED|exit {:#x}", status.code().unwrap_or(-1))),
        Ended::Status(Ok(_)) => None,
    };
    if let Some(e) = failed {
        return Err(e);
    }
    let problems = serious_problems(&report);
    for problem in &problems {
        emit_progress(app, &game.id, &game.name, "build", 0.04, ProgressText::key("progress.wiiVerify"), Some(problem.clone()), false);
    }
    match problems.is_empty() {
        true => Ok(()),
        false => Err(damaged()),
    }
}

/// The game's files of `image`, checked whole, then laid out by Dolphin in `into` (the disc's game partition:
/// `sys`, `files`): in the banner as the builder is, and stopped as it is.
pub(super) async fn laid_out(app: &AppHandle, preparing: &Preparing, game: &GameEntry, image: &Path, into: &Path) -> Result<PathBuf, String> {
    let tool = dolphin_tool().ok_or("WII_EXTRACT_NO_DOLPHIN")?;
    // Without Microsoft's runtime it crashes as it starts: said, rather than a disc taken for damaged (P-12)
    crate::emulation::check_runtime(&crate::emulation::engine::DOLPHIN)?;
    if preparing.stopped() {
        return Err(STOPPED.into());
    }
    let refused = |path: &Path, e: std::io::Error| {
        let code = if matches!(e.raw_os_error(), Some(32 | 33)) && cfg!(windows) { "FILE_IN_USE" } else { "FILE_WRITE_FAILED" };
        format!("{code}|{}|{e}", path.display())
    };
    // Its settings beside it, in Mango's folder: never in the player's own Dolphin's
    let portable = tool.with_file_name("portable.txt");
    if !portable.is_file() {
        fs::write(&portable, "").map_err(|e| refused(&portable, e))?;
    }
    if into.exists() {
        let (folder, gone) = (into.to_path_buf(), into.to_path_buf());
        let removed = tokio::task::spawn_blocking(move || crate::guards::retrying(|| fs::remove_dir_all(&folder))).await;
        removed.map_err(|e| e.to_string())?.map_err(|e| refused(&gone, e))?;
    }
    checked(app, preparing, game, &tool, image).await?;
    emit_progress(app, &game.id, &game.name, "build", 0.04, ProgressText::key("progress.wiiExtract"), None, false);

    let word = std::ffi::OsStr::new;
    let args = [word("extract"), word("-q"), word("-g"), word("-i"), image.as_os_str(), word("-o"), into.as_os_str()];
    let mut child = tool_run(preparing, &tool, &args, std::process::Stdio::null(), std::process::Stdio::piped()).await?;
    // What it says is an error: kept for the failure, shown in the banner's lines
    let stderr = child.stderr.take();
    let (app_err, gid, title) = (app.clone(), game.id.clone(), game.name.clone());
    let said = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut raw = Vec::new();
            while let Ok(Some(over)) = read_console_line(&mut reader, &mut raw).await {
                let line = decode_console_line(&raw);
                raw.clear();
                if !line.is_empty() && !over {
                    emit_progress(&app_err, &gid, &title, "build", 0.04, ProgressText::key("progress.wiiExtract"), Some(line.clone()), false);
                    lines.push(line);
                }
            }
        }
        lines
    });
    // Gone before what it laid out goes: a file it still writes would stay
    let ended = watched(&mut child).await;
    preparing.runs(None);
    let lines: Vec<String> = drained(said, Duration::from_secs(3)).await;
    let failed = match ended {
        _ if preparing.stopped() => Some(STOPPED.to_string()),
        Ended::Late => Some("WII_EXTRACT_TIMEOUT".to_string()),
        Ended::Asked => Some(format!("WII_EXTRACT_DAMAGED|{}", image.file_name().unwrap_or_default().to_string_lossy())),
        Ended::Status(Err(e)) => Some(format!("WII_EXTRACT_FAILED|{e}")),
        Ended::Status(Ok(status)) if !status.success() => {
            let why = lines.last().cloned().unwrap_or_else(|| format!("exit {}", status.code().unwrap_or(-1)));
            Some(format!("WII_EXTRACT_FAILED|{why}"))
        }
        Ended::Status(Ok(_)) => None,
    };
    // The game partition, as Dolphin names it
    let files = into.join("DATA");
    let (laid, whole) = (files.clone(), failed.is_none());
    let lacks = tokio::task::spawn_blocking(move || whole.then(|| lacking(&laid)).flatten()).await.ok().flatten();
    let failed = failed.or_else(|| lacks.map(|what| format!("WII_EXTRACT_FAILED|{what}")));
    match failed {
        Some(e) => {
            remove_laid_out(into).await;
            Err(e)
        }
        None => Ok(files),
    }
}

/// What is wrong with the files Dolphin laid out in `files`, by the disc's own list of them: it ends well with some
/// left out, on a disk that fills up or a NAS that looks away (P-13). Nothing when all is there.
fn lacking(files: &Path) -> Option<String> {
    let size = |path: PathBuf| fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    if size(files.join("sys").join("main.dol")) == 0 {
        return Some("sys/main.dol".into());
    }
    let Some((count, bytes)) = fs::read(files.join("sys").join("fst.bin")).ok().and_then(|list| listed_in(&list)) else {
        return Some("sys/fst.bin".into());
    };
    let there = walkdir::WalkDir::new(files.join("files")).into_iter().flatten().filter(|entry| entry.file_type().is_file());
    let (found, held) = there.fold((0usize, 0u64), |(n, sum), entry| (n + 1, sum + entry.metadata().map(|meta| meta.len()).unwrap_or(0)));
    (found < count || held < bytes).then(|| format!("files: {found}/{count}, {held}/{bytes}"))
}

/// How many files a disc's list (`fst.bin`) has, and their bytes in all: entries of 12 bytes, the first one giving
/// how many there are, a file's beginning with a zero and ending with its size.
fn listed_in(list: &[u8]) -> Option<(usize, u64)> {
    let number = |at: usize| list.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let entries = usize::try_from(number(8)?).ok().filter(|n| n.checked_mul(12).is_some_and(|end| end <= list.len()))?;
    let files = (1..entries).filter(|n| list[n * 12] == 0);
    Some(files.fold((0, 0), |(n, sum), entry| (n + 1, sum + u64::from(number(entry * 12 + 8).unwrap_or(0)))))
}

/// Whether the program `pid` shows a window: Dolphin's tool shows none but to ask what to do.
#[cfg(windows)]
fn asks_something(pid: u32) -> bool {
    crate::front::windows_shown(pid) > 0
}

#[cfg(not(windows))]
fn asks_something(_pid: u32) -> bool {
    false
}

/// Where Dolphin lays out a game's files for its builder, in the game's folder.
pub(super) fn laid_out_in(install_dir: &Path) -> PathBuf {
    install_dir.join(".mango-disc")
}

/// What Dolphin laid out for preparations cut short as Mango closed, which nothing would remove: one
/// folder a game whose image Dolphin may lay out (W-3, RW-01).
pub fn sweep_laid_out(library: &[GameEntry]) {
    let spared = |game: &&GameEntry| game.prepare_inputs.iter().any(|spec| spec.spared_by.is_some());
    for folder in library.iter().filter(spared).map(|game| laid_out_in(Path::new(&game.install_dir))) {
        if folder.is_dir() && !super::is_preparing() {
            let _ = crate::guards::retrying(|| fs::remove_dir_all(&folder));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P-13: a disc laid out short of a file, or of the end of one, is not whole, by the disc's own list.
    #[test]
    fn a_disc_laid_out_short_is_told_by_its_own_list() {
        let dir = std::env::temp_dir().join(format!("mango-fst-{}", uuid::Uuid::new_v4()));
        let put = |rel: &str, bytes: &[u8]| {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        };
        // The root and its four entries, a folder and three files of 10, 0 and 7 bytes; then their names
        let entry = |folder: u8, size: u32| [&[folder, 0, 0, 0, 0, 0, 0, 0][..], &size.to_be_bytes()].concat();
        let list = [entry(1, 5), entry(0, 10), entry(1, 4), entry(0, 0), entry(0, 7), b"names".to_vec()].concat();
        assert_eq!(listed_in(&list), Some((3, 17)));
        assert_eq!(listed_in(&list[..30]), None);
        put("sys/main.dol", b"dol");
        assert_eq!(lacking(&dir).as_deref(), Some("sys/fst.bin"));
        put("sys/fst.bin", &list);
        put("files/a.bin", &[1; 10]);
        put("files/Data/empty", b"");
        assert_eq!(lacking(&dir).as_deref(), Some("files: 2/3, 10/17"));
        put("files/Data/b.bin", &[1; 3]);
        assert_eq!(lacking(&dir).as_deref(), Some("files: 3/3, 13/17"));
        put("files/Data/b.bin", &[1; 7]);
        assert_eq!(lacking(&dir), None);
        put("sys/main.dol", b"");
        assert_eq!(lacking(&dir).as_deref(), Some("sys/main.dol"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// P-13, on a real disc and a Dolphin of its own (with a `portable.txt`): whole, it lacks nothing by its own list,
    /// and one file less is seen. `MANGO_DOLPHIN_TOOL=<DolphinTool.exe> MANGO_WII_IMAGE=<.wbfs, .iso, .rvz>`, with
    /// `--ignored --nocapture`. The image is only read, what it laid out is deleted.
    #[test]
    #[ignore]
    fn live_a_real_disc_is_whole_by_its_own_list() {
        let (Some(tool), Some(image)) = (std::env::var_os("MANGO_DOLPHIN_TOOL"), std::env::var_os("MANGO_WII_IMAGE")) else {
            return;
        };
        let out = std::env::temp_dir().join(format!("mango-wii-disc-{}", uuid::Uuid::new_v4()));
        let mut command = std::process::Command::new(&tool);
        command.args(["extract", "-q", "-g", "-i"]).arg(&image).arg("-o").arg(&out);
        let status = command.current_dir(Path::new(&tool).parent().unwrap()).status().unwrap();
        let files = out.join("DATA");
        let listed = fs::read(files.join("sys").join("fst.bin")).ok().and_then(|list| listed_in(&list));
        let lacks = lacking(&files);
        println!("{status}, listed {listed:?}, lacks {lacks:?}");
        let one = walkdir::WalkDir::new(files.join("files")).into_iter().flatten().find(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0));
        fs::remove_file(one.unwrap().path()).unwrap();
        let short = lacking(&files);
        println!("one file less: {short:?}");
        let _ = fs::remove_dir_all(&out);
        assert!(status.success() && listed.is_some_and(|(count, _)| count > 0) && lacks.is_none() && short.is_some());
    }

    #[test]
    fn an_image_without_its_key_is_laid_out_only_by_an_engine_mango_has() {
        let dir = std::env::temp_dir().join(format!("mango-wii-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let image = dir.join("Super Mario Galaxy 2.wbfs");
        fs::write(&image, "WBFS").unwrap();
        let key = PrepareInputSpec {
            id: "key".into(),
            label: "Wii common key".into(),
            role: "key".into(),
            optional: true,
            accepts_file: true,
            accepts_folder: false,
            extensions: vec!["bin".into()],
            needed_for: [("game".to_string(), vec!["wbfs".to_string(), "iso".to_string()])].into(),
            copy_kept: false,
            spared_by: Some("dolphin".into()),
            disc_ids: Vec::new(),
        };
        let mut specs = vec![key];
        let inputs = |game_file: &Path, key: &str| {
            HashMap::from([("game".to_string(), game_file.to_string_lossy().to_string()), ("key".to_string(), key.to_string())])
        };
        let here = spares("dolphin");
        assert_eq!(spared_inputs(&specs), if here { vec!["key".to_string()] } else { Vec::new() });
        // With Mango's Dolphin, an encrypted image whose key is left empty
        let laid = to_lay_out(&specs, &inputs(&image, ""));
        assert_eq!(laid.is_some(), here, "{laid:?}");
        // Never with the key given, an image that needs none, or an engine Mango does not know
        assert_eq!(to_lay_out(&specs, &inputs(&image, "C:/keys/common-key.bin")), None);
        let rvz = dir.join("game.rvz");
        fs::write(&rvz, "RVZ").unwrap();
        assert_eq!(to_lay_out(&specs, &inputs(&rvz, "")), None);
        specs[0].spared_by = Some("cemu".into());
        assert_eq!(to_lay_out(&specs, &inputs(&image, "")), None);
        assert!(spared_inputs(&specs).is_empty() && !spares("cemu"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// What Dolphin's check said of the player's own Super Mario Galaxy 2, sound, then damaged inside
    /// (2026-12-18): only the problems that may keep the game from working count.
    #[test]
    fn a_damaged_image_is_known_by_what_dolphin_s_check_ranks_high() {
        let low = |more: &str| {
            format!(
                "CRC32: 69c5b505\nMD5 not computed\nSHA1: 2879e4d7\nProblems Found: Yes\n\n{more}Severity: Low\nSummary: The update partition is missing.\n\n\n\
                 Severity: Low\nSummary: The format that the disc image is saved in does not store the size of the disc image.\n\n\n\
                 Severity: Low\nSummary: Errors were found in 92848 unused blocks in the DATA partition.\n"
            )
        };
        assert!(serious_problems(&low("")).is_empty(), "a .wbfs leaves out what nothing reads");
        let damaged = low("Severity: Medium\nSummary: Errors were found in 160 blocks in the DATA partition.\n\n\n");
        assert_eq!(serious_problems(&damaged), ["Errors were found in 160 blocks in the DATA partition."]);
        assert_eq!(serious_problems("Problems Found: Yes\n\nSeverity: High\nSummary: The disc image is too small.\n").len(), 1);
        assert!(serious_problems("Problems Found: No\n").is_empty());
    }

    /// RW-02, on a real damaged image and Mango's own Dolphin, its tool run as a preparation runs it:
    /// `MANGO_DOLPHIN_TOOL=<DolphinTool.exe> MANGO_DAMAGED_IMAGE=<.wbfs>`, with `--ignored --nocapture`. It never
    /// waits on a window of its own: one it opens is what Mango looks for. On 2026-12-18 it opened none: an image
    /// cut short ended it at once (exit 1), one damaged inside was laid out as it was.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore]
    async fn live_a_damaged_image_never_waits_on_a_window() {
        let (Some(tool), Some(image)) = (std::env::var_os("MANGO_DOLPHIN_TOOL"), std::env::var_os("MANGO_DAMAGED_IMAGE")) else {
            return;
        };
        let out = std::env::temp_dir().join(format!("mango-damaged-{}", uuid::Uuid::new_v4()));
        let mut command = Command::new(&tool);
        command
            .args(["extract", "-q", "-g", "-i"])
            .arg(&image)
            .arg("-o")
            .arg(&out)
            .current_dir(Path::new(&tool).parent().unwrap())
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command.creation_flags(0x08000000);
        let mut child = command.spawn().unwrap();
        let pid = child.id().unwrap();
        let started = std::time::Instant::now();
        let (mut asked, mut ended) = (false, None);
        while started.elapsed() < Duration::from_secs(60) {
            if let Ok(Some(status)) = child.try_wait() {
                ended = Some(status);
                break;
            }
            if asks_something(pid) {
                asked = true;
                break;
            }
            tokio::time::sleep(LOOKED_AT).await;
        }
        let _ = child.start_kill();
        let _ = child.wait().await;
        let _ = fs::remove_dir_all(&out);
        println!("a window: {asked}, ended by itself: {ended:?}, after {:?}", started.elapsed());
        assert!(asked || ended.is_some(), "still at work after a minute, without a window");
    }
}
