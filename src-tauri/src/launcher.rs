use crate::config::{app_data_dir, save_library};
use crate::models::{AdapterKind, GameEntry, GameStatusEvent};
use chrono::Utc;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

pub struct RunningProcess {
    pub pid: u32,
    pub started_at: Instant,
    pub elevated: bool,
    /// When the game was asked to close: asked again later, it is forced to.
    pub asked_to_close: Option<Instant>,
}

pub struct AppState {
    pub config: Mutex<crate::models::MangoConfig>,
    pub library: Mutex<Vec<GameEntry>>,
    pub running: Arc<Mutex<HashMap<String, RunningProcess>>>,
}

fn lock_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Removes an uncommitted launch reservation from `state.running` if spawning or UAC fails/cancels.
struct LaunchReservation {
    running: Arc<Mutex<HashMap<String, RunningProcess>>>,
    game_id: String,
    committed: bool,
}

impl Drop for LaunchReservation {
    fn drop(&mut self) {
        if !self.committed {
            lock_recover(&self.running).remove(&self.game_id);
        }
    }
}

/// Cleans up temporary UAC specification files on drop.
struct TempFilesGuard(Vec<PathBuf>);

impl Drop for TempFilesGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

/// Quotes a single Windows command-line argument following `CommandLineToArgvW` rules
/// (doubling consecutive backslashes before `"` and before the closing `"`).
#[allow(dead_code)]
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '"')) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 4);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            out.push(ch);
            backslashes = 0;
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

fn format_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|a| quote_windows_arg(a))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Serialize)]
struct ElevatedLaunchSpec<'a> {
    exe: &'a str,
    cwd: &'a str,
    args: String,
    env: HashMap<String, String>,
    pid_file: String,
}

/// Static PowerShell script for direct UAC elevation when `launch_env` is empty.
/// Reads every input from `$env:MANGO_*` — zero string interpolation.
/// `Start-Process` reads its working directory as a wildcard pattern: a folder named
/// `[0100…] Game` matched nothing and the launch failed (EXEC-04), hence the escape. The
/// program's path needs none: Start-Process falls back to it as it is.
const PS_ELEVATE_DIRECT: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $splat = @{
    FilePath = $env:MANGO_EXE
    WorkingDirectory = [Management.Automation.WildcardPattern]::Escape($env:MANGO_WORKDIR)
    Verb = 'RunAs'
    PassThru = $true
  }
  if ($env:MANGO_ARGS -and $env:MANGO_ARGS.Length -gt 0) {
    $splat['ArgumentList'] = $env:MANGO_ARGS
  }
  $p = Start-Process @splat
  $gp = 0
  if ($p) { try { $gp = [int]$p.Id } catch {} }
  [Console]::Out.WriteLine("STARTED:$gp")
  [Console]::Out.Flush()
  if ($p) { $p.WaitForExit() }
} catch {
  $native = 0
  if ($_.Exception.InnerException -and ($_.Exception.InnerException -is [System.ComponentModel.Win32Exception])) {
    $native = $_.Exception.InnerException.NativeErrorCode
  } elseif ($_.Exception -is [System.ComponentModel.Win32Exception]) {
    $native = $_.Exception.NativeErrorCode
  }
  [Console]::Error.WriteLine($_.Exception.Message)
  if ($native -eq 1223) { exit 1223 }
  exit 1
}"#;

/// Static runner executed INSIDE the elevated PowerShell session when `launch_env` is non-empty,
/// because `ShellExecuteEx("runas")` does not inherit environment variables from an unelevated caller.
/// Its working directory is escaped like `PS_ELEVATE_DIRECT`'s.
const PS_ELEVATED_ENV_RUNNER: &str = r#"param([string]$SpecPath)
$ErrorActionPreference = 'Stop'
$raw = [System.IO.File]::ReadAllText($SpecPath, [System.Text.Encoding]::UTF8)
Remove-Item -LiteralPath $SpecPath -Force -ErrorAction SilentlyContinue
$spec = $raw | ConvertFrom-Json
if ($spec.env) {
  foreach ($prop in $spec.env.PSObject.Properties) {
    [System.Environment]::SetEnvironmentVariable($prop.Name, [string]$prop.Value, 'Process')
  }
}
$splat = @{
  FilePath = [string]$spec.exe
  WorkingDirectory = [Management.Automation.WildcardPattern]::Escape([string]$spec.cwd)
  PassThru = $true
}
if ($spec.args -and ([string]$spec.args).Length -gt 0) {
  $splat['ArgumentList'] = [string]$spec.args
}
$gp = Start-Process @splat
$pidVal = 0
if ($gp) { try { $pidVal = [int]$gp.Id } catch {} }
[System.IO.File]::WriteAllText([string]$spec.pid_file, "$pidVal", [System.Text.Encoding]::ASCII)
if ($gp) { $gp.WaitForExit() }
"#;

/// Static outer watcher that elevates `PS_ELEVATED_ENV_RUNNER`, retrieves the real game PID, and waits.
const PS_ELEVATE_WITH_ENV_OUTER: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $p = Start-Process -FilePath 'powershell.exe' -ArgumentList $env:MANGO_ELEV_ARGS -Verb RunAs -WindowStyle Hidden -PassThru
  $gp = 0
  for ($i = 0; $i -lt 100; $i++) {
    if ([System.IO.File]::Exists($env:MANGO_PID_FILE)) {
      $txt = [System.IO.File]::ReadAllText($env:MANGO_PID_FILE).Trim()
      Remove-Item -LiteralPath $env:MANGO_PID_FILE -Force -ErrorAction SilentlyContinue
      [int]::TryParse($txt, [ref]$gp) | Out-Null
      break
    }
    if ($p -and $p.HasExited) { break }
    Start-Sleep -Milliseconds 50
  }
  if ($gp -le 0 -and $p) { try { $gp = [int]$p.Id } catch {} }
  Remove-Item -LiteralPath $env:MANGO_RUNNER_FILE -Force -ErrorAction SilentlyContinue
  [Console]::Out.WriteLine("STARTED:$gp")
  [Console]::Out.Flush()
  if ($p) { $p.WaitForExit() }
} catch {
  $native = 0
  if ($_.Exception.InnerException -and ($_.Exception.InnerException -is [System.ComponentModel.Win32Exception])) {
    $native = $_.Exception.InnerException.NativeErrorCode
  } elseif ($_.Exception -is [System.ComponentModel.Win32Exception]) {
    $native = $_.Exception.NativeErrorCode
  }
  [Console]::Error.WriteLine($_.Exception.Message)
  if ($native -eq 1223) { exit 1223 }
  exit 1
}"#;

/// Static PowerShell script for elevated `taskkill` — reads PID from `$env:MANGO_KILL_PID`.
const PS_ELEVATED_TASKKILL: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $targetPid = [uint32]$env:MANGO_KILL_PID
  $p = Start-Process -FilePath 'taskkill.exe' -ArgumentList "/PID $targetPid /T /F" -Verb RunAs -WindowStyle Hidden -Wait -PassThru
  if ($p -and $p.ExitCode -ne 0 -and $p.ExitCode -ne 128) {
    exit $p.ExitCode
  }
} catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1223
}"#;

/// Launches an executable requiring Windows elevation (`os error 740`) via `RunAs`,
/// waits for UAC confirmation (up to 120s), captures the real game PID, and stays alive
/// asynchronously until the elevated game exits so playtime tracking works.
async fn spawn_elevated_windows(
    exe_path: &Path,
    work_dir: &Path,
    launch_args: &[String],
    launch_env: &HashMap<String, String>,
) -> Result<(tokio::process::Child, u32), String> {
    let clean_env: HashMap<String, String> = launch_env
        .iter()
        .filter(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let formatted_args = format_windows_args(launch_args);
    let mut temp_guard = TempFilesGuard(Vec::new());

    let mut ps = Command::new("powershell.exe");
    ps.kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    if clean_env.is_empty() {
        ps.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            PS_ELEVATE_DIRECT,
        ])
        .env("MANGO_EXE", exe_path.as_os_str())
        .env("MANGO_WORKDIR", work_dir.as_os_str())
        .env("MANGO_ARGS", &formatted_args);
    } else {
        let dir = app_data_dir();
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let spec_path = dir.join(format!(".uac-spec-{}.json", nonce));
        let runner_path = dir.join(format!(".uac-runner-{}.ps1", nonce));
        let pid_path = dir.join(format!(".uac-pid-{}.txt", nonce));

        let spec = ElevatedLaunchSpec {
            exe: &exe_path.to_string_lossy(),
            cwd: &work_dir.to_string_lossy(),
            args: formatted_args,
            env: clean_env,
            pid_file: pid_path.to_string_lossy().to_string(),
        };
        let spec_json = serde_json::to_string(&spec).map_err(|e| e.to_string())?;
        fs::write(&spec_path, spec_json).map_err(|e| e.to_string())?;
        fs::write(&runner_path, PS_ELEVATED_ENV_RUNNER).map_err(|e| {
            let _ = fs::remove_file(&spec_path);
            e.to_string()
        })?;
        temp_guard.0.push(spec_path.clone());
        temp_guard.0.push(runner_path.clone());
        temp_guard.0.push(pid_path.clone());

        let elev_args = format_windows_args(&[
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-WindowStyle".into(),
            "Hidden".into(),
            "-File".into(),
            runner_path.to_string_lossy().to_string(),
            spec_path.to_string_lossy().to_string(),
        ]);

        ps.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            PS_ELEVATE_WITH_ENV_OUTER,
        ])
        .env("MANGO_ELEV_ARGS", &elev_args)
        .env("MANGO_PID_FILE", pid_path.as_os_str())
        .env("MANGO_RUNNER_FILE", runner_path.as_os_str());
    }

    #[cfg(windows)]
    {
        ps.creation_flags(0x08000000);
    }

    let mut child = ps
        .spawn()
        .map_err(|e| format!("ELEVATION_FAILED|{}", e))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "ELEVATION_FAILED|stdout".to_string())?;
    let mut stderr = child.stderr.take();

    let mut reader = BufReader::new(stdout).lines();
    let first_line = tokio::time::timeout(Duration::from_secs(120), reader.next_line()).await;

    match first_line {
        Ok(Ok(Some(line))) if line.trim().starts_with("STARTED:") => {
            let parsed_pid = line
                .trim()
                .strip_prefix("STARTED:")
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&p| p > 0);
            let pid = parsed_pid
                .or_else(|| child.id().filter(|&p| p > 0))
                .unwrap_or(0);
            // Temp files are removed by the runner/outer script; clean any remnants now
            drop(temp_guard);
            Ok((child, pid))
        }
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            Err("UAC_TIMEOUT".into())
        }
        _ => {
            let mut err_buf = String::new();
            if let Some(ref mut se) = stderr {
                let _ = tokio::time::timeout(Duration::from_secs(3), se.read_to_string(&mut err_buf))
                    .await;
            }
            let status = child.wait().await.ok();
            let exit_code = status.and_then(|s| s.code());
            let trimmed = err_buf.trim();
            let lc = trimmed.to_lowercase();
            if exit_code == Some(1223)
                || trimmed.is_empty()
                || lc.contains("cancel")
                || lc.contains("annul")
                || lc.contains("1223")
            {
                Err("UAC_CANCELLED".into())
            } else {
                // What PowerShell said, on one line: a coded error ends with its line
                Err(format!("ELEVATION_FAILED|{}", trimmed.replace(['\r', '\n'], " ")))
            }
        }
    }
}

fn resolve_working_directory<'a>(exe_path: &'a Path, game: &'a GameEntry) -> &'a Path {
    if let Some(parent) = exe_path.parent().filter(|p| !p.as_os_str().is_empty() && p.is_dir()) {
        return parent;
    }
    let data = Path::new(&game.data_dir);
    if !data.as_os_str().is_empty() && data.is_dir() {
        return data;
    }
    let install = Path::new(&game.install_dir);
    if !install.as_os_str().is_empty() && install.is_dir() {
        return install;
    }
    Path::new(".")
}

/// What starts `game` past its project's own screen: LASRecomp's `--play`, or the command the
/// catalog checked for its project (`--game dk64` skips an N64 recomp's menu). Nothing for an
/// emulated game, which gopher64 opens straight away.
pub fn direct_args(game: &GameEntry) -> Vec<String> {
    match game.adapter {
        AdapterKind::Emulated => Vec::new(),
        AdapterKind::LasRecomp => vec!["--play".into()],
        _ => game
            .repo
            .as_deref()
            .and_then(crate::catalog::find_by_repo)
            .map(|item| item.play_args)
            .unwrap_or_default(),
    }
}

pub async fn launch_game_process(
    app: AppHandle,
    game: GameEntry,
    minimize: bool,
) -> Result<(), String> {
    let exe_path = Path::new(&game.exe_path);
    if !exe_path.is_file() {
        return Err(format!("EXE_NOT_FOUND|{}", game.exe_path));
    }

    let state = app.state::<AppState>();
    let mut reservation = {
        let mut running = lock_recover(&state.running);
        if running.contains_key(&game.id) {
            return Err("ALREADY_RUNNING".into());
        }
        running.insert(
            game.id.clone(),
            RunningProcess {
                pid: 0,
                started_at: Instant::now(),
                elevated: false,
                asked_to_close: None,
            },
        );
        LaunchReservation {
            running: Arc::clone(&state.running),
            game_id: game.id.clone(),
            committed: false,
        }
    };

    let work_dir = resolve_working_directory(exe_path, &game);
    let is_batch = exe_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("cmd") || s.eq_ignore_ascii_case("bat"))
        .unwrap_or(false);

    let mut cmd = Command::new(exe_path);
    cmd.current_dir(work_dir);
    cmd.args(&game.launch_args);
    for (k, v) in &game.launch_env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    if is_batch {
        cmd.creation_flags(0x08000000);
    }

    let (mut child, pid, elevated) = match cmd.spawn() {
        Ok(c) => {
            let p = c.id().unwrap_or(0);
            (c, p, false)
        }
        Err(e) if e.raw_os_error() == Some(740) => {
            let (c, p) =
                spawn_elevated_windows(exe_path, work_dir, &game.launch_args, &game.launch_env)
                    .await?;
            (c, p, true)
        }
        Err(e) => return Err(format!("{} : {}", game.name, e)),
    };
    // Its window may open behind Mango if the player touched the mouse meanwhile
    #[cfg(windows)]
    if pid != 0 {
        crate::front::hand_over(pid);
    }

    let now_iso = Utc::now().to_rfc3339();
    let game_id = game.id.clone();

    let current_playtime = {
        let mut lib = lock_recover(&state.library);
        let mut pt = game.playtime_seconds;
        if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
            entry.last_played = Some(now_iso.clone());
            pt = entry.playtime_seconds;
        }
        let _ = save_library(&lib);
        pt
    };

    {
        let mut running = lock_recover(&state.running);
        running.insert(
            game_id.clone(),
            RunningProcess {
                pid,
                started_at: Instant::now(),
                elevated,
                asked_to_close: None,
            },
        );
        reservation.committed = true;
    }

    let _ = app.emit(
        "game-status",
        GameStatusEvent {
            game_id: game_id.clone(),
            running: true,
            playtime_seconds: current_playtime,
            last_played: Some(now_iso),
        },
    );

    if minimize {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.minimize();
        }
    }

    let app_clone = app.clone();
    let gid = game_id.clone();
    tokio::spawn(async move {
        let _ = child.wait().await;
        let state = app_clone.state::<AppState>();
        let elapsed = {
            let mut running = lock_recover(&state.running);
            running
                .remove(&gid)
                .map(|r| r.started_at.elapsed().as_secs())
                .unwrap_or(0)
        };

        let (total_playtime, last_played) = {
            let mut lib = lock_recover(&state.library);
            let mut pt = 0u64;
            let mut lp = None;
            if let Some(entry) = lib.iter_mut().find(|g| g.id == gid) {
                entry.playtime_seconds = entry.playtime_seconds.saturating_add(elapsed);
                pt = entry.playtime_seconds;
                lp = entry.last_played.clone();
            }
            let _ = save_library(&lib);
            (pt, lp)
        };

        let _ = app_clone.emit(
            "game-status",
            GameStatusEvent {
                game_id: gid,
                running: false,
                playtime_seconds: total_playtime,
                last_played,
            },
        );

        // Avoid stealing focus back from a real game window if `exe_path` was a fast-exiting bootstrapper
        if minimize && elapsed >= 5 {
            if let Some(win) = app_clone.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
    });

    Ok(())
}

/// Ends a game and the programs it started, without asking them.
async fn force_to_close(pid: u32) -> Result<std::process::Output, std::io::Error> {
    let mut tk = Command::new("taskkill.exe");
    tk.kill_on_drop(true).args(["/PID", &pid.to_string(), "/T", "/F"]);
    #[cfg(windows)]
    {
        tk.creation_flags(0x08000000);
    }
    tk.output().await
}

/// How long a game asked to close has to write its save, before it is forced to: 1.5 s cut a save
/// short on a slow disk, and lost it (R2-EXEC-07).
const CLOSE_GRACE: Duration = Duration::from_secs(15);

/// Asked to close again after this long (the interface has said by then that the game is closing),
/// it is forced to at once. Sooner, it is a double click.
const FORCE_AFTER: Duration = Duration::from_millis(1500);

pub async fn stop_game_process(app: &AppHandle, game_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let target = {
        let mut running = lock_recover(&state.running);
        running.get_mut(game_id).map(|r| {
            let asked = r.asked_to_close;
            if r.pid != 0 && !r.elevated && asked.is_none() {
                r.asked_to_close = Some(Instant::now());
            }
            (r.pid, r.elevated, asked)
        })
    };
    let Some((pid, elevated, asked)) = target else {
        return Err("NOT_RUNNING".into());
    };
    if pid == 0 {
        return Err("GAME_STARTING".into());
    }
    if asked.is_some_and(|at| at.elapsed() < FORCE_AFTER) {
        return Ok(());
    }

    // 1. Asked as by its own cross, so that it writes its save and its settings
    #[cfg(windows)]
    if !elevated && asked.is_none() && crate::close::ask_to_close(pid) {
        let until = Instant::now() + CLOSE_GRACE;
        while Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if !lock_recover(&state.running).contains_key(game_id) {
                return Ok(());
            }
        }
    }

    // 2. Forced termination (`/T /F`)
    let forced = force_to_close(pid).await;
    let succeeded = forced
        .as_ref()
        .map(|o| o.status.success() || o.status.code() == Some(128))
        .unwrap_or(false);
    if succeeded || !lock_recover(&state.running).contains_key(game_id) {
        return Ok(());
    }

    // 3. Elevated fallback via static PowerShell (`-Verb RunAs`) when stopping an elevated game
    if elevated {
        let mut ps = Command::new("powershell.exe");
        ps.kill_on_drop(true)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                PS_ELEVATED_TASKKILL,
            ])
            .env("MANGO_KILL_PID", pid.to_string());
        #[cfg(windows)]
        {
            ps.creation_flags(0x08000000);
        }
        let out = ps
            .output()
            .await
            .map_err(|e| format!("STOP_FAILED|{}", e))?;
        if out.status.success() || !lock_recover(&state.running).contains_key(game_id) {
            return Ok(());
        }
        if out.status.code() == Some(1223) {
            return Err("UAC_CANCELLED".into());
        }
        return Err(stop_failure(&out.stderr));
    }

    Err(forced.map_or_else(|_| "STOP_REFUSED".to_string(), |o| stop_failure(&o.stderr)))
}

/// Why a game could not be stopped: what the system said, on one line, or nothing to add.
fn stop_failure(stderr: &[u8]) -> String {
    let said = String::from_utf8_lossy(stderr).trim().replace(['\r', '\n'], " ");
    if said.is_empty() {
        "STOP_REFUSED".into()
    } else {
        format!("STOP_FAILED|{}", said)
    }
}

#[cfg(all(test, windows))]
mod elevation_tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    /// Both elevation scripts, run without `RunAs` (no UAC prompt), with rundll32, which
    /// exits at once and opens no window, as the game.
    fn game_folder_with_brackets() -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("mango-elevate-{}", uuid::Uuid::new_v4()));
        // Title ID folders are named so by convention (EXEC-04)
        let game = root.join("[0100F2C0115B6000] Game");
        fs::create_dir_all(&game).unwrap();
        (root, game)
    }

    fn program() -> PathBuf {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(windows).join("System32").join("rundll32.exe")
    }

    #[test]
    fn an_elevated_launch_starts_in_a_folder_with_brackets() {
        let (root, game) = game_folder_with_brackets();
        let script: String = PS_ELEVATE_DIRECT
            .lines()
            .filter(|l| !l.contains("Verb = 'RunAs'"))
            .collect::<Vec<_>>()
            .join("\n");
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .env("MANGO_EXE", program())
            .env("MANGO_WORKDIR", &game)
            .env("MANGO_ARGS", "")
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let _ = fs::remove_dir_all(&root);
        assert!(
            out.status.success() && stdout.trim().starts_with("STARTED:"),
            "{stdout} {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn an_elevated_launch_with_its_environment_starts_in_a_folder_with_brackets() {
        let (root, game) = game_folder_with_brackets();
        let spec_path = root.join("spec.json");
        let runner_path = root.join("runner.ps1");
        let pid_path = root.join("pid.txt");
        let (exe, cwd) = (program(), game.to_string_lossy().to_string());
        let spec = ElevatedLaunchSpec {
            exe: &exe.to_string_lossy(),
            cwd: &cwd,
            args: String::new(),
            env: HashMap::from([("MANGO_TEST".to_string(), "1".to_string())]),
            pid_file: pid_path.to_string_lossy().to_string(),
        };
        fs::write(&spec_path, serde_json::to_string(&spec).unwrap()).unwrap();
        fs::write(&runner_path, PS_ELEVATED_ENV_RUNNER).unwrap();
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&runner_path)
            .arg(&spec_path)
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        let pid = fs::read_to_string(&pid_path).unwrap_or_default();
        let _ = fs::remove_dir_all(&root);
        assert!(
            out.status.success() && pid.trim().parse::<u32>().is_ok_and(|p| p > 0),
            "pid {pid:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn a_game_starts_past_its_project_s_screen_where_mango_knows_how() {
        let game = |adapter: &str, repo: Option<&str>| -> GameEntry {
            serde_json::from_value(serde_json::json!({
                "id": "game-1", "name": "Game", "platform": "N64", "adapter": adapter,
                "install_dir": "", "data_dir": "", "exe_path": "", "launch_args": [], "repo": repo,
                "launch_env": {}, "accent_color": "#E4000F", "playtime_seconds": 0,
                "settings_schema": [], "prepare_args": [], "manual": false, "hidden": false,
            }))
            .unwrap()
        };
        // Checked in the project's code: its menu is skipped once its ROM was chosen there
        assert_eq!(direct_args(&game("recomp_manifest", Some("Vidanox/BanjoTooieRecompiled"))), ["--game", "bt"]);
        assert_eq!(direct_args(&game("las_recomp", None)), ["--play"]);
        // Not known how, or nothing to skip
        assert!(direct_args(&game("recomp_manifest", Some("Zelda64Recomp/Zelda64Recomp"))).is_empty());
        assert!(direct_args(&game("recomp_manifest", Some("someone/unknown"))).is_empty());
        assert!(direct_args(&game("emulated", None)).is_empty());
    }
}
