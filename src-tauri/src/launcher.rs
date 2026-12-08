use crate::config::save_library;
use crate::models::{GameEntry, GameStatusEvent};
use chrono::Utc;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

pub struct RunningProcess {
    pub pid: u32,
    pub started_at: Instant,
    pub elevated: bool,
}

pub struct AppState {
    pub config: Mutex<crate::models::MangoConfig>,
    pub library: Mutex<Vec<GameEntry>>,
    pub running: Arc<Mutex<HashMap<String, RunningProcess>>>,
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn format_windows_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() || a.contains([' ', '\t', '"']) {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Launches an executable requiring Windows elevation (os error 740 / RUNASADMIN / UAC manifest)
/// via ShellExecute `RunAs`, waits for UAC confirmation, captures the real game PID, and keeps
/// waiting asynchronously until the elevated game exits so playtime tracking still works.
async fn spawn_elevated_windows(
    exe_path: &Path,
    work_dir: &Path,
    launch_args: &[String],
    launch_env: &HashMap<String, String>,
) -> Result<(tokio::process::Child, u32), String> {
    let mut script = String::from("$ErrorActionPreference = 'Stop'; ");
    for (k, v) in launch_env {
        let safe_k: String = k
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !safe_k.is_empty() {
            script.push_str(&format!("$env:{} = '{}'; ", safe_k, ps_quote(v)));
        }
    }

    let arg_part = if launch_args.is_empty() {
        String::new()
    } else {
        format!(" -ArgumentList '{}'", ps_quote(&format_windows_args(launch_args)))
    };

    script.push_str(&format!(
        "try {{ \
           $p = Start-Process -FilePath '{}' -WorkingDirectory '{}'{} -Verb RunAs -PassThru; \
           $gp = 0; \
           if ($p) {{ try {{ $gp = $p.Id }} catch {{}} }}; \
           [Console]::Out.WriteLine(\"STARTED:$gp\"); \
           [Console]::Out.Flush(); \
           if ($p) {{ $p.WaitForExit() }} \
         }} catch {{ \
           [Console]::Error.WriteLine($_.Exception.Message); \
           exit 1223 \
         }}",
        ps_quote(&exe_path.to_string_lossy()),
        ps_quote(&work_dir.to_string_lossy()),
        arg_part
    ));

    let mut ps = Command::new("powershell.exe");
    ps.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        &script,
    ])
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW so no PowerShell console flashes
        ps.creation_flags(0x08000000);
    }

    let mut child = ps
        .spawn()
        .map_err(|e| format!("Elevation launcher failed: {}", e))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Unable to capture elevation output".to_string())?;
    let mut stderr = child.stderr.take();

    let mut reader = BufReader::new(stdout).lines();
    match reader.next_line().await {
        Ok(Some(line)) if line.trim().starts_with("STARTED:") => {
            let pid = line
                .trim()
                .strip_prefix("STARTED:")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or_else(|| child.id().unwrap_or(0));
            Ok((child, pid))
        }
        _ => {
            let mut err_buf = String::new();
            if let Some(ref mut se) = stderr {
                let _ = se.read_to_string(&mut err_buf).await;
            }
            let _ = child.wait().await;
            let trimmed = err_buf.trim();
            if trimmed.is_empty()
                || trimmed.to_lowercase().contains("cancel")
                || trimmed.to_lowercase().contains("annul")
            {
                Err("UAC_CANCELLED".into())
            } else {
                Err(trimmed.to_string())
            }
        }
    }
}

pub async fn launch_game_process(
    app: AppHandle,
    game: GameEntry,
    minimize: bool,
) -> Result<(), String> {
    let exe_path = Path::new(&game.exe_path);
    if !exe_path.is_file() {
        return Err(format!("Executable not found: {}", game.exe_path));
    }

    let state = app.state::<AppState>();
    {
        let running = state.running.lock().map_err(|e| e.to_string())?;
        if running.contains_key(&game.id) {
            return Err("ALREADY_RUNNING".into());
        }
    }

    let work_dir = exe_path
        .parent()
        .unwrap_or_else(|| Path::new(&game.data_dir));

    let mut cmd = Command::new(exe_path);
    cmd.current_dir(work_dir);
    cmd.args(&game.launch_args);
    for (k, v) in &game.launch_env {
        cmd.env(k, v);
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

    let now_iso = Utc::now().to_rfc3339();
    let game_id = game.id.clone();

    let current_playtime = {
        let mut lib = state.library.lock().map_err(|e| e.to_string())?;
        let mut pt = game.playtime_seconds;
        if let Some(entry) = lib.iter_mut().find(|g| g.id == game_id) {
            entry.last_played = Some(now_iso.clone());
            pt = entry.playtime_seconds;
        }
        let _ = save_library(&lib);
        pt
    };

    {
        let mut running = state.running.lock().map_err(|e| e.to_string())?;
        running.insert(
            game_id.clone(),
            RunningProcess {
                pid,
                started_at: Instant::now(),
                elevated,
            },
        );
    }

    let _ = app.emit(
        "game-status",
        GameStatusEvent {
            game_id: game_id.clone(),
            running: true,
            playtime_seconds: current_playtime,
            last_played: Some(now_iso.clone()),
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
            let mut running = state.running.lock().unwrap();
            running
                .remove(&gid)
                .map(|r| r.started_at.elapsed().as_secs())
                .unwrap_or(0)
        };

        let (total_playtime, last_played) = {
            let mut lib = state.library.lock().unwrap();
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

        if minimize {
            if let Some(win) = app_clone.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
    });

    Ok(())
}

pub fn stop_game_process(app: &AppHandle, game_id: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let target = {
        let running = state.running.lock().map_err(|e| e.to_string())?;
        running.get(game_id).map(|r| (r.pid, r.elevated))
    };
    if let Some((pid, elevated)) = target {
        if pid > 0 {
            let mut tk = std::process::Command::new("taskkill");
            tk.args(["/PID", &pid.to_string(), "/T", "/F"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                tk.creation_flags(0x08000000);
            }
            let res = tk.output();
            let succeeded = res.as_ref().map(|o| o.status.success()).unwrap_or(false);
            if !succeeded && elevated {
                let ps_cmd = format!(
                    "Start-Process -FilePath 'taskkill.exe' -ArgumentList '/PID {} /T /F' -Verb RunAs -WindowStyle Hidden -Wait",
                    pid
                );
                let mut ps = std::process::Command::new("powershell.exe");
                ps.args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-WindowStyle",
                    "Hidden",
                    "-Command",
                    &ps_cmd,
                ]);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    ps.creation_flags(0x08000000);
                }
                let _ = ps.output();
            }
        }
        Ok(())
    } else {
        Err("NOT_RUNNING".into())
    }
}
