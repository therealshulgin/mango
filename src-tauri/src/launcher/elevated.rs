//! Windows games that ask for an administrator: started, and ended, through the prompt Windows
//! shows for it (UAC), their play time counted all the same.

use super::{lock_recover, stop::stop_failure, AppState};
use crate::config::app_data_dir;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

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
fn quote_windows_arg(arg: &str) -> String {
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

/// The error Windows gives for a program that asks for an administrator.
pub(super) const NEEDS_ELEVATION: i32 = 740;

/// Launches an executable requiring Windows elevation (`os error 740`) via `RunAs`,
/// waits for UAC confirmation (up to 120s), captures the real game PID, and stays alive
/// asynchronously until the elevated game exits so playtime tracking works.
pub(super) async fn spawn_elevated(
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

    ps.creation_flags(0x08000000);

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

/// Ends a game started as administrator, through another prompt.
pub(super) async fn kill_elevated(state: &AppState, game_id: &str, pid: u32) -> Result<(), String> {
    let mut ps = Command::new("powershell.exe");
    ps.kill_on_drop(true)
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", PS_ELEVATED_TASKKILL])
        .env("MANGO_KILL_PID", pid.to_string())
        .creation_flags(0x08000000);
    let out = ps.output().await.map_err(|e| format!("STOP_FAILED|{}", e))?;
    if out.status.success() || !lock_recover(&state.running).contains_key(game_id) {
        return Ok(());
    }
    if out.status.code() == Some(1223) {
        return Err("UAC_CANCELLED".into());
    }
    Err(stop_failure(&out.stderr))
}

#[cfg(test)]
mod tests {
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
}
