//! Windows games that ask for an administrator: started, and ended, through the prompt Windows
//! shows for it (UAC), their play time counted all the same.

use super::{lock_recover, stop::stop_failure, AppState};
use crate::config::app_data_dir;
use crate::system::{one_line, tool};
use base64::Engine;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

/// Encodes a PowerShell script as UTF-16LE Base64 for `-EncodedCommand` (no `.ps1` file on disk).
fn encode_powershell_command(script: &str) -> String {
    let bytes: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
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

/// Static runner body executed INSIDE the elevated PowerShell session via `-EncodedCommand`
/// when `launch_env` is non-empty, because `ShellExecuteEx("runas")` does not inherit environment
/// variables from an unelevated caller. Reads `$SpecPath` (held read-only by the caller during UAC).
const PS_ELEVATED_ENV_RUNNER_BODY: &str = r#"$ErrorActionPreference = 'Stop'
$raw = [System.IO.File]::ReadAllText($SpecPath, [System.Text.Encoding]::UTF8)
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

/// Static outer watcher that elevates the encoded env runner, retrieves the real game PID, and waits.
const PS_ELEVATE_WITH_ENV_OUTER: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $p = Start-Process -FilePath "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -ArgumentList $env:MANGO_ELEV_ARGS -Verb RunAs -WindowStyle Hidden -PassThru
  $gp = 0
  for ($i = 0; $i -lt 600; $i++) {
    if ([System.IO.File]::Exists($env:MANGO_PID_FILE)) {
      $txt = [System.IO.File]::ReadAllText($env:MANGO_PID_FILE).Trim()
      Remove-Item -LiteralPath $env:MANGO_PID_FILE -Force -ErrorAction SilentlyContinue
      [int]::TryParse($txt, [ref]$gp) | Out-Null
      break
    }
    if ($p -and $p.HasExited) { break }
    Start-Sleep -Milliseconds 50
  }
  if ($gp -le 0) {
    if ($p -and $p.HasExited) {
      $code = 1
      try { if ($p.ExitCode -ne 0) { $code = [int]$p.ExitCode } } catch {}
      exit $code
    }
    if ($p) { try { $gp = [int]$p.Id } catch {} }
  }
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
  $p = Start-Process -FilePath "$env:SystemRoot\System32\taskkill.exe" -ArgumentList "/PID $targetPid /T /F" -Verb RunAs -WindowStyle Hidden -Wait -PassThru
  if ($p -and $p.ExitCode -ne 0 -and $p.ExitCode -ne 128) {
    exit $p.ExitCode
  }
} catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1223
}"#;

/// Static runner body executed INSIDE the elevated PowerShell session via `-EncodedCommand` when
/// stopping an elevated game gracefully (R2-EXEC-07): sends `WM_CLOSE` to visible non-console
/// windows of the game and its children, waits up to `$GraceMs` for the process to flush its save
/// and exit, and only forces termination if no window could be asked or the grace period expires.
const PS_ELEVATED_CLOSE_RUNNER_BODY: &str = r#"$ErrorActionPreference = 'Stop'
$proc = $null
try {
  $proc = [System.Diagnostics.Process]::GetProcessById([int]$TargetPid)
} catch [System.ArgumentException] {
  exit 0
}
$code = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class MangoElevatedClose {
    private const uint TH32CS_SNAPPROCESS = 0x00000002;
    private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
    private const uint WM_CLOSE = 0x0010;
    private static readonly IntPtr INVALID_HANDLE_VALUE = new IntPtr(-1);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct PROCESSENTRY32W {
        public uint dwSize;
        public uint cntUsage;
        public uint th32ProcessID;
        public IntPtr th32DefaultHeapID;
        public uint th32ModuleID;
        public uint cntThreads;
        public uint th32ParentProcessID;
        public int pcPriClassBase;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string szExeFile;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FILETIME {
        public uint dwLowDateTime;
        public uint dwHighDateTime;
    }

    private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint pid);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Process32FirstW(IntPtr snapshot, ref PROCESSENTRY32W entry);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern bool Process32NextW(IntPtr snapshot, ref PROCESSENTRY32W entry);

    [DllImport("kernel32.dll")]
    private static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);

    [DllImport("kernel32.dll")]
    private static extern bool GetProcessTimes(IntPtr h, out FILETIME created, out FILETIME exited, out FILETIME kernel, out FILETIME user);

    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr h);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hWnd);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(IntPtr hWnd, StringBuilder buf, int maxCount);

    [DllImport("user32.dll")]
    private static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);

    private static ulong StartedAt(uint pid) {
        IntPtr h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if (h == IntPtr.Zero) return 0;
        try {
            FILETIME c, e, k, u;
            if (!GetProcessTimes(h, out c, out e, out k, out u)) return 0;
            return ((ulong)c.dwHighDateTime << 32) | (ulong)c.dwLowDateTime;
        } finally {
            CloseHandle(h);
        }
    }

    private static HashSet<uint> WithChildren(uint root) {
        var parents = new List<KeyValuePair<uint, uint>>();
        IntPtr snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snap != INVALID_HANDLE_VALUE) {
            try {
                var entry = new PROCESSENTRY32W();
                entry.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32W));
                if (Process32FirstW(snap, ref entry)) {
                    do {
                        parents.Add(new KeyValuePair<uint, uint>(entry.th32ProcessID, entry.th32ParentProcessID));
                    } while (Process32NextW(snap, ref entry));
                }
            } finally {
                CloseHandle(snap);
            }
        }
        var tree = new HashSet<uint>();
        tree.Add(root);
        var stack = new Stack<uint>();
        stack.Push(root);
        while (stack.Count > 0) {
            uint parent = stack.Pop();
            ulong born = StartedAt(parent);
            if (born == 0) continue;
            foreach (var pair in parents) {
                if (pair.Value == parent) {
                    ulong childBorn = StartedAt(pair.Key);
                    if (childBorn >= born && tree.Add(pair.Key)) {
                        stack.Push(pair.Key);
                    }
                }
            }
        }
        return tree;
    }

    public static bool AskToClose(uint root) {
        var tree = WithChildren(root);
        bool asked = false;
        EnumWindows(delegate(IntPtr hWnd, IntPtr lParam) {
            uint owner = 0;
            GetWindowThreadProcessId(hWnd, out owner);
            if (tree.Contains(owner) && IsWindowVisible(hWnd)) {
                var cls = new StringBuilder(64);
                int len = GetClassNameW(hWnd, cls, cls.Capacity);
                if (len <= 0 || cls.ToString() != "ConsoleWindowClass") {
                    if (PostMessageW(hWnd, WM_CLOSE, IntPtr.Zero, IntPtr.Zero)) {
                        asked = true;
                    }
                }
            }
            return true;
        }, IntPtr.Zero);
        return asked;
    }
}
'@
Add-Type -TypeDefinition $code
$asked = [MangoElevatedClose]::AskToClose($TargetPid)
if ($asked -and $GraceMs -gt 0) {
  if ($proc.WaitForExit($GraceMs)) {
    exit 0
  }
}
if ($proc.HasExited) {
  exit 0
}
$p = Start-Process -FilePath "$env:SystemRoot\System32\taskkill.exe" -ArgumentList "/PID $TargetPid /T /F" -WindowStyle Hidden -Wait -PassThru
if ($p -and $p.ExitCode -ne 0 -and $p.ExitCode -ne 128) {
  exit $p.ExitCode
}
"#;

/// Static outer script that elevates the encoded close runner with a single UAC prompt.
const PS_ELEVATED_CLOSE_OUTER: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $p = Start-Process -FilePath "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -ArgumentList $env:MANGO_CLOSE_ARGS -Verb RunAs -WindowStyle Hidden -Wait -PassThru
  if ($p -and $p.ExitCode -ne 0) {
    exit $p.ExitCode
  }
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

/// The error Windows gives for a program that asks for an administrator.
pub(super) const NEEDS_ELEVATION: i32 = 740;

fn build_env_runner_encoded(spec_path: &Path) -> String {
    let b64_path = base64::engine::general_purpose::STANDARD
        .encode(spec_path.to_string_lossy().as_bytes());
    let script = format!(
        "$SpecPath = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{b64_path}'))\n{PS_ELEVATED_ENV_RUNNER_BODY}"
    );
    encode_powershell_command(&script)
}

fn build_close_runner_encoded(pid: u32, grace_ms: i32) -> String {
    let script = format!(
        "[uint32]$TargetPid = {pid}\n[int]$GraceMs = {grace_ms}\n{PS_ELEVATED_CLOSE_RUNNER_BODY}"
    );
    encode_powershell_command(&script)
}

/// Launches an executable requiring Windows elevation (`os error 740`) via `RunAs`,
/// waits for UAC confirmation (Windows gives it 120 s), captures the real game PID, and stays alive
/// asynchronously until the elevated game exits so playtime tracking works.
pub(super) async fn spawn_elevated(
    exe_path: &Path,
    work_dir: &Path,
    launch_args: &[String],
    launch_env: &HashMap<String, String>,
) -> Result<(tokio::process::Child, u32), String> {
    // Refuse automatic UAC elevation on batch scripts (`.cmd`/`.bat`).
    if exe_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        return Err("ELEVATION_FAILED|script".into());
    }

    let clean_env: HashMap<String, String> = launch_env
        .iter()
        .filter(|(k, _)| crate::guards::is_safe_game_env_key(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let formatted_args = one_line(launch_args);
    let mut temp_guard = TempFilesGuard(Vec::new());
    let mut _spec_lock: Option<fs::File> = None;

    let mut ps = Command::new(tool("powershell.exe"));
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
        // Hold read-only share lock (`FILE_SHARE_READ = 1`, no write/delete sharing) during UAC
        // so nothing can tamper with the spec JSON while the elevation prompt is open.
        let lock_handle = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&spec_path)
            .map_err(|e| {
                let _ = fs::remove_file(&spec_path);
                e.to_string()
            })?;
        _spec_lock = Some(lock_handle);
        temp_guard.0.push(spec_path.clone());
        temp_guard.0.push(pid_path.clone());

        let encoded = build_env_runner_encoded(&spec_path);
        let elev_args = one_line(&[
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-WindowStyle".into(),
            "Hidden".into(),
            "-EncodedCommand".into(),
            encoded,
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
        .env("MANGO_PID_FILE", pid_path.as_os_str());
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
    let first_line = tokio::time::timeout(Duration::from_secs(155), reader.next_line()).await;

    // Release read-only spec lock BEFORE `temp_guard` removes `.uac-spec-*.json`.
    drop(_spec_lock);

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

/// Asks an elevated game's windows to close cleanly through a single UAC prompt, waits up to
/// `grace` for it to write its save and exit, and only forces termination if it stays alive.
pub(super) async fn close_elevated(
    state: &AppState,
    game_id: &str,
    pid: u32,
    grace: Duration,
) -> Result<(), String> {
    let grace_ms = grace.as_millis().min(i32::MAX as u128) as i32;
    let encoded = build_close_runner_encoded(pid, grace_ms);
    let close_args = one_line(&[
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-WindowStyle".into(),
        "Hidden".into(),
        "-EncodedCommand".into(),
        encoded,
    ]);

    let mut ps = Command::new(tool("powershell.exe"));
    ps.kill_on_drop(true)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            PS_ELEVATED_CLOSE_OUTER,
        ])
        .env("MANGO_CLOSE_ARGS", &close_args)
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

/// Ends a game started as administrator, through another prompt.
pub(super) async fn kill_elevated(state: &AppState, game_id: &str, pid: u32) -> Result<(), String> {
    let mut ps = Command::new(tool("powershell.exe"));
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
        let _spec_lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&spec_path)
            .unwrap();
        let encoded = build_env_runner_encoded(&spec_path);
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        drop(_spec_lock);
        let pid = fs::read_to_string(&pid_path).unwrap_or_default();
        let _ = fs::remove_dir_all(&root);
        assert!(
            out.status.success() && pid.trim().parse::<u32>().is_ok_and(|p| p > 0),
            "pid {pid:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn elevated_close_lets_a_windowed_game_write_its_save_and_kills_windowless_processes() {
        let root = std::env::temp_dir().join(format!("mango-elev-close-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();

        // 1. A windowed process that writes a save file 400 ms after receiving WM_CLOSE
        let ready = root.join("ready.txt");
        let saved = root.join("saved.txt");
        let fake_game_script = format!(
            r#"Add-Type -AssemblyName System.Windows.Forms
$f = New-Object System.Windows.Forms.Form
$f.Width = 120; $f.Height = 80; $f.ShowInTaskbar = $false; $f.Opacity = 0
$f.Add_Shown({{ [System.IO.File]::WriteAllText('{}', 'ok') }})
$f.Add_FormClosing({{ Start-Sleep -Milliseconds 400; [System.IO.File]::WriteAllText('{}', 'saved') }})
[System.Windows.Forms.Application]::Run($f)"#,
            ready.display(),
            saved.display()
        );
        let game_ps1 = root.join("fake-game.ps1");
        fs::write(&game_ps1, fake_game_script).unwrap();
        let mut fake_game = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&game_ps1)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();

        // Wait up to 8 s for the test form to show
        let mut shown = false;
        for _ in 0..80 {
            if ready.is_file() {
                shown = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(shown, "test window did not open");

        let encoded_win = build_close_runner_encoded(fake_game.id(), 6000);
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded_win])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        let _ = fake_game.wait();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(
            fs::read_to_string(&saved).ok().as_deref(),
            Some("saved"),
            "elevated close must send WM_CLOSE and let the game flush its save"
        );

        // 2. A windowless process gets force-killed cleanly
        let mut bg = std::process::Command::new("cmd.exe")
            .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let encoded_bg = build_close_runner_encoded(bg.id(), 2000);
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded_bg])
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        let _ = bg.wait();
        let _ = fs::remove_dir_all(&root);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
}
