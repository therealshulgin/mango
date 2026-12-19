//! The prepare step a recomp's manifest declares: running it with live progress, and the
//! prepare wizard.

use super::*;
use crate::models::PrepareInputSpec;

/// Decodes a line from a Windows child process: in UTF-8, or in the Windows code page a Python whose output is read
/// writes in, as a log's is. Its accents kept, the player's folder is known in it, and left out of a report (P-9).
pub(super) fn decode_console_line(bytes: &[u8]) -> String {
    // Without a terminal's colors: `\x1b[1;32m[2/3]\x1b[0m Compiling` is a step all the same
    crate::diagnostics::without_colors(&crate::diagnostics::decode_log(bytes)).trim().to_string()
}

/// Longer than any line worth reading: what is past it comes as another line.
const MAX_LINE_BYTES: usize = 16 * 1024;

/// What a program printed up to its next line break, in `raw`: `None` at its end. A line that ends on a
/// `\r` alone is one a terminal writes over (a progress bar): `Some(true)`.
pub(super) async fn read_console_line<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R, raw: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    use tokio::io::AsyncBufReadExt;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok((!raw.is_empty()).then_some(false));
        }
        let room = MAX_LINE_BYTES.saturating_sub(raw.len());
        if let Some(at) = available.iter().take(room).position(|b| matches!(b, b'\n' | b'\r')) {
            let over = available[at] == b'\r';
            raw.extend_from_slice(&available[..at]);
            reader.consume(at + 1);
            if !over {
                return Ok(Some(false));
            }
            // `\r\n` ends a line as `\n` does, and so does `\r\r\n`: a script that passes on the lines of another
            // program, read whole, ends them so (P-4)
            loop {
                let next = reader.fill_buf().await?.first().copied();
                match next {
                    Some(b'\r') => reader.consume(1),
                    Some(b'\n') => {
                        reader.consume(1);
                        return Ok(Some(false));
                    }
                    _ => return Ok(Some(true)),
                }
            }
        }
        let taken = available.len().min(room);
        raw.extend_from_slice(&available[..taken]);
        reader.consume(taken);
        if raw.len() >= MAX_LINE_BYTES {
            return Ok(Some(false));
        }
    }
}

/// What one line printed by a prepare program says. Besides RecompLauncher's
/// `progress <0..1> <text>`, builders print machine lines starting with `@@` (`@@stage <id>
/// <text>`, `@@progress <0..1>`, `@@error <text>`, `@@eta <seconds>`...): they are read, never
/// shown as they are. Setups written for a terminal count their steps, `[3/7] Compiling`, then how far
/// each one is, `code 40% 120 of 300 files`.
#[derive(Debug, PartialEq)]
pub(super) enum PrepareLine {
    /// How far the preparation is (0..1), and what it does when the line says it
    Progress(f64, Option<String>),
    /// A step begins
    Stage(String),
    /// A step begins, the first number of that many
    Step(u32, u32, String),
    /// How far that step is (0..1)
    Percent(f64),
    /// The seconds it says it has left
    Eta(u64),
    /// The program stops on this error
    Error(String),
    /// Another machine line: nothing to show
    Machine,
    /// Anything else the program prints
    Text(String),
}

pub(super) fn parse_prepare_line(line: &str) -> PrepareLine {
    // Drawn in colors, a step is a step all the same (RP-06)
    if line.contains('\u{1b}') {
        return parse_prepare_line(crate::diagnostics::without_colors(line).trim());
    }
    let fraction = |s: &str| s.parse::<f64>().ok().filter(|f| f.is_finite());
    if let Some(rest) = line.strip_prefix("progress ") {
        let (num, text) = rest.split_once(' ').unwrap_or((rest, ""));
        let text = text.trim();
        return PrepareLine::Progress(
            fraction(num).unwrap_or(0.0),
            (!text.is_empty()).then(|| text.to_string()),
        );
    }
    let Some(rest) = line.strip_prefix("@@") else {
        return counted_line(line).unwrap_or_else(|| PrepareLine::Text(line.to_string()));
    };
    let (word, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let tail = tail.trim();
    match word {
        // `@@stage <id> <text>`: the text, or the id alone
        "stage" if !tail.is_empty() => {
            let (id, text) = tail.split_once(' ').unwrap_or((tail, ""));
            let text = text.trim();
            PrepareLine::Stage(if text.is_empty() { id } else { text }.to_string())
        }
        "progress" => fraction(tail).map_or(PrepareLine::Machine, |f| PrepareLine::Progress(f, None)),
        "eta" => fraction(tail)
            .filter(|seconds| *seconds >= 0.0 && *seconds < 1e9)
            .map_or(PrepareLine::Machine, |seconds| PrepareLine::Eta(seconds.round() as u64)),
        "error" if !tail.is_empty() => PrepareLine::Error(tail.to_string()),
        _ => PrepareLine::Machine,
    }
}

/// `[3/7] Compiling the game`, `==> [3/5] The programs' icons` (FaceShip's setup), or
/// `code 40% 120 of 300 files`.
fn counted_line(line: &str) -> Option<PrepareLine> {
    let step = line.strip_prefix("==>").map_or(line, str::trim_start);
    if let Some((count, title)) = step.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        let (n, total) = count.split_once('/')?;
        let (n, total): (u32, u32) = (n.trim().parse().ok()?, total.trim().parse().ok()?);
        let title = title.trim();
        return ((1..=total).contains(&n) && total <= 99 && !title.is_empty()).then(|| PrepareLine::Step(n, total, title.to_string()));
    }
    let percent = line.split_whitespace().find_map(|word| word.strip_suffix('%')?.parse::<u32>().ok())?;
    (percent <= 100).then(|| PrepareLine::Percent(f64::from(percent) / 100.0))
}

/// Why a prepare program failed: its own `@@error` when it gave one, else the last lines it
/// printed (errors first), else its exit code.
pub(super) fn prepare_failure(
    reported: Option<String>,
    err_lines: &[String],
    out_lines: &[String],
    exit_code: Option<i32>,
) -> String {
    let last = |lines: &[String]| {
        (!lines.is_empty()).then(|| lines[lines.len().saturating_sub(3)..].join(" | "))
    };
    match reported.or_else(|| last(err_lines)).or_else(|| last(out_lines)) {
        Some(detail) => format!("PREPARE_FAILED|{}", detail),
        None => match exit_code {
            Some(code) => format!("PREPARE_EXIT_CODE|{}", code),
            None => "PREPARE_STOPPED".to_string(),
        },
    }
}

/// What is kept of a builder's output as it goes: its last lines, and the error it gave itself. Read even when a
/// program it left running holds the pipe open (P-19).
#[derive(Default)]
pub(super) struct Tail {
    lines: Vec<String>,
    reported: Option<String>,
}

type Kept = std::sync::Arc<std::sync::Mutex<Tail>>;

fn tail(kept: &Kept) -> std::sync::MutexGuard<'_, Tail> {
    kept.lock().unwrap_or_else(|e| e.into_inner())
}

fn keep_last(lines: &mut Vec<String>, line: String) {
    lines.push(line);
    if lines.len() > 15 {
        lines.remove(0);
    }
}

/// Seconds a build has left after `elapsed` seconds, `done` (0..1) of the way: its builder's own word
/// while it holds, else what is left of the time it took last time, else its pace so far once there
/// is enough of it to go by. `steady`: the way it has gone moves by small amounts, and lately. A
/// builder that only counts its steps, of very different lengths (FaceShip's compiles for three minutes
/// in its second of five), has no pace to go by. Nothing when nothing tells.
pub(super) fn seconds_left(said: Option<u64>, took_before: Option<u64>, elapsed: u64, done: f64, steady: bool) -> Option<u64> {
    if let Some(said) = said.filter(|seconds| *seconds > 0) {
        return Some(said);
    }
    if let Some(before) = took_before.filter(|before| *before > elapsed) {
        return Some(before - elapsed);
    }
    (steady && elapsed >= 60 && (0.05..1.0).contains(&done)).then(|| (elapsed as f64 * (1.0 - done) / done).round() as u64)
}

/// How long ago the way a build has gone last moved by a small amount, a share of a step or of the
/// whole, for its pace to be worth going by.
const STEADY_FOR: Duration = Duration::from_secs(30);

/// What the banner shows of a build: how far, in what words, and the seconds it had left when last
/// told, with when.
type Shown = (f64, ProgressText, Option<(u64, std::time::Instant)>);

/// The seconds left now, of an estimate made a while ago.
fn left_now(told: Option<(u64, std::time::Instant)>) -> Option<u64> {
    told.map(|(seconds, at)| seconds.saturating_sub(at.elapsed().as_secs()))
}

/// Runs one program of a preparation, what it says shown in the banner.
pub(super) async fn run_prepare_stream(
    app: &AppHandle,
    preparing: &Preparing,
    title: &str,
    program: &Path,
    args: &[String],
    env: &HashMap<String, String>,
    cwd: &Path,
    start_p: f64,
    end_p: f64,
    initial: ProgressText,
) -> Result<(), String> {
    if !is_allowed_game_path(program, cwd) {
        return Err(format!("PREPARE_PROGRAM_REFUSED|{}", program.display()));
    }
    if preparing.stopped() {
        return Err(STOPPED.into());
    }
    let game_id = preparing.game_id();
    let (timed, took_before) = preparing.timing();
    let began = std::time::Instant::now();
    let first_left = took_before.filter(|_| timed).map(|seconds| (seconds, began));
    // Before its first line, which may be long to come: the player can stop it from now on
    emit_building(app, game_id, title, start_p, initial.clone(), None, left_now(first_left));

    // Invoke `Command::new(program)` directly even for `.cmd`/`.bat` so Rust's native Windows
    // batch-argument escaping (`cmd.exe /d /s /c` with outer quotes & metacharacter protection) applies.
    crate::system::let_run(program);
    let mut cmd = Command::new(program);
    crate::system::own_env(cmd.as_std_mut());
    #[cfg(not(windows))]
    if crate::system::must_unpack_itself(program) {
        cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    cmd.args(args)
        // The manifest's `prepare.env`, filtered against loader / runtime injection variables
        .envs(env.iter().filter(|(k, _)| crate::guards::is_safe_game_env_key(k)))
        .current_dir(cwd)
        .kill_on_drop(true)
        // Mango has no input of its own when a double-click starts it: passed on as it is, it made the
        // Python of Wind Waker HD's setup fail, "[WinError 6] The handle is invalid"
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    // A group of its own: what it starts is found again, even once its parent has ended
    #[cfg(not(windows))]
    cmd.process_group(0);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("PROGRAM_START_FAILED|{}|{}", program.display(), e))?;
    preparing.runs(child.id());
    // Ended with Mango, whatever ends it (P-20)
    #[cfg(windows)]
    let job = child.id().and_then(super::job::Job::of);
    // The game's own build has begun: it shows to prepare until it goes through. One that never started
    // left the game as it was
    if timed {
        to_prepare_meanwhile(app, game_id);
    }
    // Stopped as it started
    if let Some(pid) = child.id().filter(|_| preparing.stopped()) {
        let _ = crate::launcher::force_to_close(pid).await;
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // What the banner shows, for both streams: a line on stderr (Python's logging, a warning)
    // goes to the log without taking the bar back to its start
    let shown: std::sync::Arc<std::sync::Mutex<Shown>> =
        std::sync::Arc::new(std::sync::Mutex::new((start_p, initial, first_left)));

    let app_out = app.clone();
    let gid_out = game_id.to_string();
    let title_out = title.to_string();
    let shown_out = shown.clone();
    let (out_kept, err_kept) = (Kept::default(), Kept::default());
    let (out_tail, err_tail) = (out_kept.clone(), err_kept.clone());

    let stdout_task = tokio::spawn(async move {
        let mut step: Option<String> = None;
        // The step begun, of how many
        let mut counted: Option<(u32, u32)> = None;
        // The seconds it said it had left, and when
        let mut said: Option<(u64, std::time::Instant)> = None;
        // When the way it has gone last moved by a small amount
        let mut moved: Option<std::time::Instant> = None;
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match read_console_line(&mut reader, &mut raw).await {
                    Ok(None) | Err(_) => break,
                    // A line written over next, a progress bar's, is shown, never kept
                    Ok(Some(over)) => {
                        let line = decode_console_line(&raw);
                        if line.is_empty() {
                            continue;
                        }
                        // Every line goes to the log; the message shows what is being done
                        let (p, text, left) = {
                            let mut shown = shown_out.lock().unwrap_or_else(|e| e.into_inner());
                            match parse_prepare_line(&line) {
                                PrepareLine::Progress(frac, text) => {
                                    shown.0 = start_p + (end_p - start_p) * frac.clamp(0.0, 1.0);
                                    moved = Some(std::time::Instant::now());
                                    if let Some(text) = text.or_else(|| step.clone()) {
                                        shown.1 = ProgressText::Raw(text);
                                    }
                                }
                                PrepareLine::Stage(text) => {
                                    step = Some(text.clone());
                                    shown.1 = ProgressText::Raw(text);
                                }
                                PrepareLine::Step(n, total, text) => {
                                    counted = Some((n, total));
                                    shown.0 = start_p + (end_p - start_p) * f64::from(n - 1) / f64::from(total);
                                    shown.1 = ProgressText::with(
                                        "progress.step",
                                        json!({ "n": n, "total": total, "text": text }),
                                    );
                                }
                                PrepareLine::Percent(done) if counted.is_some() => {
                                    let (n, total) = counted.unwrap_or((1, 1));
                                    shown.0 = start_p + (end_p - start_p) * (f64::from(n - 1) + done) / f64::from(total);
                                    moved = Some(std::time::Instant::now());
                                }
                                // Of no step: a line like another
                                PrepareLine::Percent(_) => {
                                    if !over {
                                        keep_last(&mut tail(&out_tail).lines, line.clone());
                                    }
                                    shown.1 = ProgressText::Raw(line.clone());
                                }
                                PrepareLine::Eta(seconds) => said = Some((seconds, std::time::Instant::now())),
                                PrepareLine::Error(text) => tail(&out_tail).reported = Some(text),
                                PrepareLine::Machine => {}
                                PrepareLine::Text(text) => {
                                    if !over {
                                        keep_last(&mut tail(&out_tail).lines, text.clone());
                                    }
                                    shown.1 = ProgressText::Raw(text);
                                }
                            }
                            if timed {
                                let done = (shown.0 - start_p) / (end_p - start_p).max(f64::EPSILON);
                                let steady = moved.is_some_and(|at| at.elapsed() < STEADY_FOR);
                                let left = seconds_left(left_now(said), took_before, began.elapsed().as_secs(), done, steady);
                                // An estimate stays, counting down, until another is made: a line that comes late
                                // is no reason to say nothing (W-9)
                                if let Some(seconds) = left {
                                    shown.2 = Some((seconds, std::time::Instant::now()));
                                }
                            }
                            shown.clone()
                        };
                        emit_building(&app_out, &gid_out, &title_out, p, text, (!over).then_some(line), left_now(left));
                    }
                }
            }
        }
    });

    let app_err = app.clone();
    let gid_err = game_id.to_string();
    let title_err = title.to_string();
    let stderr_task = tokio::spawn(async move {
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match read_console_line(&mut reader, &mut raw).await {
                    Ok(None) | Err(_) => break,
                    Ok(Some(over)) => {
                        let line = decode_console_line(&raw);
                        if line.is_empty() {
                            continue;
                        }
                        match parse_prepare_line(&line) {
                            PrepareLine::Error(text) => tail(&err_tail).reported = Some(text),
                            PrepareLine::Text(text) if !over => keep_last(&mut tail(&err_tail).lines, text),
                            PrepareLine::Percent(_) if !over => keep_last(&mut tail(&err_tail).lines, line.clone()),
                            _ => {}
                        }
                        let (p, text, left) = shown.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        emit_building(&app_err, &gid_err, &title_err, p, text, (!over).then_some(line), left_now(left));
                    }
                }
            }
        }
    });

    let status = child.wait().await;
    preparing.runs(None);
    let status = status.map_err(|e| e.to_string())?;
    drained(stdout_task, DRAIN).await;
    drained(stderr_task, DRAIN).await;
    // Whatever it ended with: a script may say that all is well when its compiler was stopped (P-11)
    if preparing.stopped() {
        return Err(STOPPED.into());
    }
    if !status.success() {
        let (out, err) = (std::mem::take(&mut *tail(&out_kept)), std::mem::take(&mut *tail(&err_kept)));
        return Err(prepare_failure(out.reported.or(err.reported), &err.lines, &out.lines, status.code()));
    }
    #[cfg(windows)]
    if let Some(job) = job {
        job.let_go();
    }
    Ok(())
}

/// The player stopped the preparation: nothing to explain.
pub(super) const STOPPED: &str = "PREPARE_CANCELLED";

/// How long the last lines of a builder that ended have to be read.
const DRAIN: Duration = Duration::from_secs(3);

/// What was read of a pipe whose program ended. A program it left running (a shader daemon) holds
/// the pipe open: it is no longer listened to, and the preparation does not wait for it.
pub(super) async fn drained<T: Default>(mut reader: tokio::task::JoinHandle<T>, limit: Duration) -> T {
    match tokio::time::timeout(limit, &mut reader).await {
        Ok(read) => read.unwrap_or_default(),
        Err(_) => {
            reader.abort();
            T::default()
        }
    }
}

/// Substitutes `{game}` and `{input:<id>}` placeholders across an argument list, once: a folder of the
/// player's called so is a name like another. `{input-file:<id>}` is for a file alone, and
/// `{input-folder:<id>}` for a folder: some projects have an argument for each (Mango's own manifests).
/// When a referenced input is empty, omits that argument — and pops its preceding `--flag`
/// ONLY when the placeholder was passed as a separate value token (not `--flag={input:x}`).
pub(super) fn substitute_prepare_args(
    raw_args: &[String],
    inputs: &HashMap<String, String>,
    install: &Path,
    data: &Path,
) -> Vec<String> {
    let mut final_args: Vec<String> = Vec::new();

    for raw_arg in raw_args {
        let (mut current, mut omitted) = (String::new(), false);
        let mut rest = raw_arg.as_str();
        while let Some(start) = rest.find('{') {
            let (before, from) = rest.split_at(start);
            current.push_str(before);
            let Some(end) = from.find('}') else {
                rest = from;
                break;
            };
            let (token, after) = from.split_at(end + 1);
            rest = after;
            let named = |start: &str| token.strip_prefix(start).and_then(|id| id.strip_suffix('}'));
            let (id, kind) = match token {
                "{game}" => (Some("game"), None),
                _ => match (named("{input:"), named("{input-file:"), named("{input-folder:")) {
                    (Some(id), ..) => (Some(id), None),
                    (_, Some(id), _) => (Some(id), Some(false)),
                    (.., id) => (id, Some(true)),
                },
            };
            match id {
                Some(id) => {
                    let given = inputs.get(id).map(|s| s.trim()).unwrap_or("");
                    let fits = kind.is_none_or(|folder| Path::new(given).is_dir() == folder);
                    let value = if fits { given } else { "" };
                    omitted |= value.is_empty();
                    current.push_str(value);
                }
                None => current.push_str(&fill_templates(token, install, data)),
            }
        }
        current.push_str(rest);

        if omitted {
            if !raw_arg.starts_with('-')
                && final_args
                    .last()
                    .map(|prev| prev.starts_with('-') && !prev.contains('='))
                    .unwrap_or(false)
            {
                final_args.pop();
            }
            continue;
        }

        final_args.push(current);
    }

    final_args
}

/// What `game` starts with: its manifest may name the player's files there, `--disc1={input:disc1}`.
/// They are those of its last preparation, and an argument that wants another one is left out.
pub fn start_args(game: &GameEntry) -> Vec<String> {
    let given = game.prepare_choice.iter().flat_map(|choice| choice.inputs.clone()).collect();
    substitute_prepare_args(&game.launch_args, &given, Path::new(&game.install_dir), Path::new(&game.data_dir))
}

/// True for a game whose start names a file the player has not given yet: the prepare wizard asks
/// for it, though nothing has to be built.
pub(crate) fn waits_for_files(game: &GameEntry) -> bool {
    let given = |id: &str| game.prepare_choice.as_ref().is_some_and(|choice| choice.inputs.contains_key(id));
    let mut wanted = game.prepare_inputs.iter().filter(|spec| !spec.optional && !given(&spec.id));
    wanted.any(|spec| {
        let token = format!("{{input:{}}}", spec.id);
        game.launch_args.iter().any(|arg| arg.contains(&token))
    })
}

/// True for an input that cannot be left empty: its manifest says so, or a file given for another one
/// needs it, unless an engine Mango has does without it (Dolphin, for the Wii's key).
pub(super) fn is_needed(spec: &PrepareInputSpec, inputs: &HashMap<String, String>) -> bool {
    let kind_of = |id: &String| Path::new(inputs.get(id)?.trim()).extension().map(|kind| kind.to_string_lossy().to_lowercase());
    let spared = spec.spared_by.as_deref().is_some_and(super::wii_disc::spares);
    !spec.optional || (!spared && spec.needed_for.iter().any(|(id, kinds)| kind_of(id).is_some_and(|kind| kinds.contains(&kind))))
}

/// Runs a game's `prepare` pipeline interactively with user-selected dump paths and build options.
/// `room_seen`: the player was told how much room the disk has, and goes on. `back_up`: the saves of a
/// game built before are backed up first, its builder run again over them (W-5);
/// an update did so already.
pub async fn run_prepare_wizard(
    app: AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
    room_seen: bool,
    back_up: bool,
) -> Result<GameEntry, String> {
    // What an operation before printed is no part of this one's report
    super::trail::ended(&game.id);
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();
    // The disks it writes on: the game's, those of the files given (a .nup unpacked beside it), the
    // temporary folder's
    let mut places = vec![PathBuf::from(&game.install_dir), std::env::temp_dir()];
    places.extend(inputs.values().map(|value| PathBuf::from(value.trim())).filter(|path| path.is_absolute()));
    // A disk filled on the way is said as such, rather than in the builder's words
    let res = run_prepare_wizard_inner(&app, game, inputs, option_ids, room_seen, back_up)
        .await
        .map_err(|e| super::room::or_disk_full(e, &places));
    match res.as_ref().err() {
        Some(e) if e == STOPPED => super::trail::ended(&gid),
        Some(e) => emit_failure(&app, &gid, &gname, e),
        None => {}
    }
    res
}

/// Where the builder of `game` writes: its folder, its data's when that is elsewhere (`%LOCALAPPDATA%\<project>`), and
/// those of the files that say it is built (P-7).
fn built_in(game: &GameEntry) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = vec![PathBuf::from(&game.install_dir)];
    let done = game.prepare_done.iter().filter_map(|file| Path::new(file).parent()).map(Path::to_path_buf);
    for folder in std::iter::once(PathBuf::from(&game.data_dir)).chain(done) {
        if folder.is_absolute() && folder.is_dir() && !folders.iter().any(|known| folder.starts_with(known)) {
            folders.push(folder);
        }
    }
    folders
}

/// Whether anything of `folders` changed since `since`, Mango's own copy of a disc aside: through the links too, a
/// heavy folder the player moved to another disk is written in all the same. One that cannot be read is taken for
/// changed.
fn touched_since(folders: &[PathBuf], since: std::time::SystemTime) -> bool {
    // A file system that keeps a time to two seconds only
    let since = since.checked_sub(Duration::from_secs(2)).unwrap_or(since);
    folders.iter().any(|folder| {
        let walk = walkdir::WalkDir::new(folder).follow_links(true);
        walk.into_iter().filter_entry(|entry| entry.file_name() != ".mango-disc").any(|entry| {
            let entry = match entry {
                Ok(entry) => entry,
                // A link back to a folder above: seen already
                Err(e) => return e.loop_ancestor().is_none(),
            };
            let changed = entry.metadata().ok().and_then(|meta| meta.modified().ok());
            changed.is_none_or(|changed| changed >= since)
        })
    })
}

/// A build that failed or was stopped before it touched the game's folder: the game is as it was, playable
/// when it was. It goes on asking to be prepared otherwise.
fn as_it_was(app: &AppHandle, game: &GameEntry) {
    super::history::left_as_it_was(&game.id);
    let state = app.state::<AppState>();
    let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = lib.iter_mut().find(|g| g.id == game.id && g.needs_prepare != game.needs_prepare) {
        slot.needs_prepare = game.needs_prepare;
        let _ = save_library(&lib);
    }
}

/// The game shows to prepare while its build runs: one stopped or cut short may leave the files
/// that make it look built. Its success says otherwise.
fn to_prepare_meanwhile(app: &AppHandle, game_id: &str) {
    super::history::began(game_id);
    let state = app.state::<AppState>();
    let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = lib.iter_mut().find(|g| g.id == game_id && !g.needs_prepare) {
        slot.needs_prepare = true;
        let _ = save_library(&lib);
    }
}

pub(super) async fn run_prepare_wizard_inner(
    app: &AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
    room_seen: bool,
    back_up: bool,
) -> Result<GameEntry, String> {
    let prog_rel = game.prepare_program.as_deref().ok_or("PREPARE_NONE")?;
    let install_dir = PathBuf::from(&game.install_dir);
    let data_dir = PathBuf::from(&game.data_dir);
    let prog_path = if Path::new(prog_rel).is_absolute() {
        PathBuf::from(prog_rel)
    } else {
        install_dir.join(prog_rel)
    };
    if !is_allowed_game_path(&prog_path, &install_dir) {
        return Err(format!("PREPARE_PROGRAM_REFUSED|{}", prog_path.display()));
    }
    if !prog_path.is_file() {
        return Err(format!("PREPARE_PROGRAM_MISSING|{}", prog_path.display()));
    }
    let preparing = Preparing::start(&game.id);

    // Validate required inputs and verify file/folder existence according to `PrepareInputSpec`.
    // The label comes last in a coded error: the manifest's words may hold anything.
    for spec in &game.prepare_inputs {
        let val = inputs.get(&spec.id).map(|s| s.trim()).unwrap_or("");
        if val.is_empty() {
            if is_needed(spec, &inputs) {
                return Err(format!("PREPARE_INPUT_MISSING|{}", spec.label));
            }
            continue;
        }
        if val.contains(['\r', '\n', '\0']) {
            return Err(format!("PREPARE_INPUT_INVALID|{}", spec.label));
        }
        if let Some(code) = refusal(spec, Path::new(val)) {
            return Err(format!("{}|{}|{}", code, val, spec.label));
        }
        // A disc of another game, or of another region than the one its builder takes, before Dolphin lays
        // it out for minutes (W-1)
        if !spec.disc_ids.is_empty() {
            let found = crate::dumps::discs::disc_id_of(Path::new(val));
            if let Some(found) = found.filter(|found| !spec.disc_ids.iter().any(|id| found.starts_with(id.as_str()))) {
                return Err(format!("PREPARE_WRONG_DISC|{}|{}", found, spec.label));
            }
        }
    }

    // Too little room on the game's disk: nothing is written, unless the player was told and goes on
    if !room_seen {
        let (room_game, room_inputs) = (game.clone(), inputs.clone());
        let room = tokio::task::spawn_blocking(move || super::room::room_for(&room_game, &room_inputs))
            .await
            .ok()
            .flatten();
        if let Some(refused) = room.as_ref().and_then(super::room::refusal) {
            return Err(refused);
        }
    }

    // Its saves are kept aside before its builder runs over its folder again: built before by Mango, or by anything
    // else (P-1)
    if back_up {
        super::update::backup_saves_before(app, &game, "pre-prepare", 0.03).await?;
    }

    // The player's own files, kept for the next release
    let choice = choice_made(&game, &inputs, &option_ids);

    // A .nup whose newest title is not the whole game: the builder gets a whole folder instead
    let mut inputs = inputs;
    for spec in game.prepare_inputs.iter().filter(|s| s.accepts_folder) {
        let Some(val) = inputs.get(&spec.id).map(|v| PathBuf::from(v.trim())) else {
            continue;
        };
        let is_nup = val.extension().is_some_and(|e| e.eq_ignore_ascii_case("nup"));
        if is_nup && val.is_file() {
            if let Some(folder) = whole_game_folder(app, &preparing, &game, &val).await? {
                inputs.insert(spec.id.clone(), folder.to_string_lossy().to_string());
            }
        }
    }

    // An encrypted Wii image given without its key: Mango's Dolphin reads it with its own and lays out its
    // files, which the builder takes and copies; they go once the preparation ends. Those a preparation cut
    // short as Mango closed left go first
    let staged = super::wii_disc::laid_out_in(&install_dir);
    super::wii_disc::remove_laid_out(&staged).await;
    let mut laid_out = None;
    if let Some((id, image)) = super::wii_disc::to_lay_out(&game.prepare_inputs, &inputs) {
        laid_out = Some(StagingGuard(staged.clone()));
        let files = super::wii_disc::laid_out(app, &preparing, &game, &image, &staged).await?;
        inputs.insert(id, files.to_string_lossy().to_string());
    }

    let mut final_args = substitute_prepare_args(&game.prepare_args, &inputs, &install_dir, &data_dir);

    // Build options (DLSS, FSR 4, etc.) with template expansion: what a checked one adds, and what an
    // unchecked one says when the program would take it otherwise
    for opt in &game.prepare_options {
        let chosen = option_ids.iter().any(|id| id == &opt.id);
        let told = if chosen { &opt.args } else { &opt.off_args };
        final_args.extend(substitute_prepare_args(told, &inputs, &install_dir, &data_dir));
    }

    // The manifest's own label when it has one, in its author's words
    let label = match game.prepare_label.as_deref().map(str::trim) {
        Some(label) if !label.is_empty() => ProgressText::Raw(label.to_string()),
        _ => ProgressText::key("progress.preparing"),
    };
    emit_progress(
        app,
        &game.id,
        &game.name,
        "build",
        0.04,
        label.clone(),
        Some(format!("{} {}", prog_rel, final_args.join(" "))),
        false,
    );

    preparing.time_the_build(super::history::last_took(&game.id));
    let began = std::time::Instant::now();
    let started_at = std::time::SystemTime::now();
    let built = run_prepare_stream(
        app,
        &preparing,
        &game.name,
        &prog_path,
        &final_args,
        &game.prepare_env,
        &install_dir,
        0.05,
        0.96,
        label,
    )
    .await;
    // Looked at before Mango tidies up behind it: the copy of the disc it takes away would pass for a change (P-7)
    let untouched = match built {
        Ok(()) => false,
        Err(_) => {
            let folders = built_in(&game);
            tokio::task::spawn_blocking(move || !touched_since(&folders, started_at)).await.unwrap_or(false)
        }
    };
    // Gone before the game shows ready or the failure is told: the builder has its own copy of the files
    if laid_out.is_some() {
        super::wii_disc::remove_laid_out(&staged).await;
    }
    if let Err(e) = built {
        // One whose program never started did not even begin
        if untouched {
            as_it_was(app, &game);
        } else {
            super::history::fell_short(&game.id);
        }
        return Err(e);
    }
    drop(laid_out);

    // Said to be well, with nothing built: a script that does not pass its compiler's failure on, an antivirus that
    // took the game as it was made (P-11)
    let scanned = release_scan(&install_dir);
    if let Some(scan) = scanned.as_ref().filter(|scan| scan.needs_prepare) {
        super::history::fell_short(&game.id);
        let gone = scan.prepare_done.iter().find(|file| !Path::new(file).exists()).unwrap_or(&scan.exe_path);
        return Err(format!("PREPARE_NOTHING_BUILT|{gone}"));
    }
    super::history::went_through(&game.id, began.elapsed().as_secs());
    let fresh = scanned.unwrap_or_else(|| game.clone());
    let mut updated = persist_merged_game(app, fresh, &game, game.installed_version.as_deref(), None, false)?;
    // Prepared for this release: only a new one will ask for it again
    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = lib.iter_mut().find(|g| g.id == updated.id) {
            slot.prepared_version = slot.installed_version.clone();
            slot.prepare_choice = Some(choice);
            // The discs given now come first
            slot.last_disc = None;
            slot.needs_prepare = false;
            refresh_presence(slot);
            updated = slot.clone();
        }
        save_library(&lib)?;
    }

    emit_progress(app, &game.id, &game.name, "done", 1.0, ProgressText::key("progress.prepared"), None, true);

    Ok(updated)
}

#[cfg(test)]
mod touched_tests {
    use super::*;
    use std::time::SystemTime;

    /// P-7: a builder writes where its project does, through a junction the player made or in a folder of its own; what
    /// Mango tidies up is no change of the game.
    #[test]
    fn a_build_is_looked_for_wherever_it_writes() {
        let root = std::env::temp_dir().join(format!("mango-touched-{}", uuid::Uuid::new_v4()));
        let (game, elsewhere, data) = (root.join("game"), root.join("big disk"), root.join("local"));
        for dir in [&game, &elsewhere, &data] {
            fs::create_dir_all(dir).unwrap();
        }
        let long_ago = SystemTime::now() - Duration::from_secs(3600);
        let old = |path: &Path| {
            fs::write(path, b"old").unwrap();
            fs::File::options().write(true).open(path).unwrap().set_modified(long_ago).unwrap();
        };
        old(&game.join("game.exe"));
        old(&elsewhere.join("data.bin"));
        old(&data.join("built.dll"));
        let entry: GameEntry = serde_json::from_value(json!({
            "id": "g", "name": "G", "platform": "Wii", "adapter": "recomp_manifest", "install_dir": game, "data_dir": data,
            "exe_path": game.join("game.exe"), "launch_args": [], "launch_env": {}, "accent_color": "#000000",
            "playtime_seconds": 0, "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            "prepare_done": [elsewhere.join("data.bin"), game.join("game.exe")],
        }))
        .unwrap();
        let folders = built_in(&entry);
        assert_eq!(folders, [game.clone(), data.clone(), elsewhere.clone()]);
        // The folders themselves were made a moment ago: from a little later on
        let since = SystemTime::now() + Duration::from_secs(3);
        assert!(!touched_since(&folders, since));
        let later = |path: &Path| fs::File::options().write(true).open(path).unwrap().set_modified(since + Duration::from_secs(5)).unwrap();
        later(&data.join("built.dll"));
        assert!(touched_since(&folders, since) && !touched_since(&[game.clone()], since));
        // Through a link in the game's folder
        let link = game.join("assets");
        #[cfg(windows)]
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&elsewhere).output().unwrap().status.success();
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(&elsewhere, &link).is_ok();
        assert!(made);
        assert!(!touched_since(&[game.clone()], since));
        later(&elsewhere.join("data.bin"));
        assert!(touched_since(&[game.clone()], since));
        // The copy of the disc Mango lays out there and takes away
        #[cfg(windows)]
        let _ = fs::remove_dir(&link);
        #[cfg(not(windows))]
        let _ = fs::remove_file(&link);
        fs::create_dir_all(game.join(".mango-disc")).unwrap();
        fs::write(game.join(".mango-disc").join("disc"), b"x").unwrap();
        later(&game.join(".mango-disc").join("disc"));
        assert!(!touched_since(&[game.clone()], since));
        let _ = fs::remove_dir_all(&root);
    }
}
