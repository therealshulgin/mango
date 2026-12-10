//! The prepare step a recomp's manifest declares: running it with live progress, and the
//! prepare wizard.

use super::*;

/// Decodes a line from a Windows child process without aborting on non-UTF-8 CP850/CP1252 bytes.
pub(super) fn decode_console_line(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        s.trim().to_string()
    } else {
        String::from_utf8_lossy(bytes).trim().to_string()
    }
}

pub(super) async fn run_prepare_stream(
    app: &AppHandle,
    game_id: &str,
    title: &str,
    program: &Path,
    args: &[String],
    cwd: &Path,
    start_p: f64,
    end_p: f64,
) -> Result<(), String> {
    if !is_allowed_game_path(program, cwd) {
        return Err(format!(
            "Programme de préparation hors du dossier d'installation refusé : {}",
            program.display()
        ));
    }

    // Invoke `Command::new(program)` directly even for `.cmd`/`.bat` so Rust's native Windows
    // batch-argument escaping (`cmd.exe /d /s /c` with outer quotes & metacharacter protection) applies.
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        cmd.creation_flags(0x08000000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Impossible de lancer {} : {}", program.display(), e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let app_out = app.clone();
    let gid_out = game_id.to_string();
    let title_out = title.to_string();

    let stdout_task = tokio::spawn(async move {
        let mut last_lines = Vec::new();
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = decode_console_line(&raw);
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Some(rest) = trimmed.strip_prefix("progress ") {
                            let mut parts = rest.splitn(2, ' ');
                            let frac = parts
                                .next()
                                .and_then(|s| s.parse::<f64>().ok())
                                .unwrap_or(0.0);
                            let msg = parts.next().unwrap_or("Mise à jour en cours...").trim();
                            let p = start_p + (end_p - start_p) * frac.clamp(0.0, 1.0);
                            emit_progress(
                                &app_out,
                                &gid_out,
                                &title_out,
                                "build",
                                p,
                                msg,
                                Some(trimmed.clone()),
                                false,
                                None,
                            );
                        } else {
                            emit_progress(
                                &app_out,
                                &gid_out,
                                &title_out,
                                "build",
                                start_p,
                                &trimmed,
                                Some(trimmed.clone()),
                                false,
                                None,
                            );
                        }
                        last_lines.push(trimmed);
                        if last_lines.len() > 15 {
                            last_lines.remove(0);
                        }
                    }
                }
            }
        }
        last_lines
    });

    let app_err = app.clone();
    let gid_err = game_id.to_string();
    let title_err = title.to_string();
    let stderr_task = tokio::spawn(async move {
        let mut errs = Vec::new();
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = decode_console_line(&raw);
                        if !trimmed.is_empty() {
                            emit_progress(
                                &app_err,
                                &gid_err,
                                &title_err,
                                "build",
                                start_p,
                                "Exécution du pipeline...",
                                Some(trimmed.clone()),
                                false,
                                None,
                            );
                            errs.push(trimmed);
                            if errs.len() > 15 {
                                errs.remove(0);
                            }
                        }
                    }
                }
            }
        }
        errs
    });

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let out_tail = stdout_task.await.unwrap_or_default();
    let err_tail = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let detail = if !err_tail.is_empty() {
            err_tail.join(" | ")
        } else if !out_tail.is_empty() {
            out_tail.join(" | ")
        } else {
            format!("Code de sortie {}", status)
        };
        return Err(format!("Le pipeline a échoué : {}", detail));
    }
    Ok(())
}

pub(super) fn expand_runtime_templates(raw: &str, install: &Path, data: &Path) -> String {
    let local = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .to_string_lossy()
        .to_string();
    raw.replace("{install}", &install.to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
        .replace("{local}", &local)
}

/// Substitutes `{game}` and `{input:<id>}` placeholders across an argument list.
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
        let mut current = expand_runtime_templates(raw_arg, install, data);
        let mut omitted = false;

        if current.contains("{game}") {
            let val = inputs.get("game").map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                omitted = true;
            } else {
                current = current.replace("{game}", val);
            }
        }

        while !omitted {
            let Some(start) = current.find("{input:") else {
                break;
            };
            let Some(rel_end) = current[start..].find('}') else {
                break;
            };
            let end = start + rel_end;
            let id = &current[start + 7..end];
            let val = inputs.get(id).map(|s| s.trim()).unwrap_or("");
            if val.is_empty() {
                omitted = true;
            } else {
                let token = current[start..=end].to_string();
                current = current.replace(&token, val);
            }
        }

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

/// Runs a game's `prepare` pipeline interactively with user-selected dump paths and build options.
pub async fn run_prepare_wizard(
    app: AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    ensure_game_not_running(&app, &game.id)?;
    let gid = game.id.clone();
    let gname = game.name.clone();
    let res = run_prepare_wizard_inner(&app, game, inputs, option_ids).await;
    if let Err(ref e) = res {
        emit_progress(&app, &gid, &gname, "error", 1.0, e, None, true, Some(e.clone()));
    }
    res
}

pub(super) async fn run_prepare_wizard_inner(
    app: &AppHandle,
    game: GameEntry,
    inputs: HashMap<String, String>,
    option_ids: Vec<String>,
) -> Result<GameEntry, String> {
    let prog_rel = game
        .prepare_program
        .as_deref()
        .ok_or("Aucun programme de préparation défini pour ce jeu.")?;
    let install_dir = PathBuf::from(&game.install_dir);
    let data_dir = PathBuf::from(&game.data_dir);
    let prog_path = if Path::new(prog_rel).is_absolute() {
        PathBuf::from(prog_rel)
    } else {
        install_dir.join(prog_rel)
    };
    if !is_allowed_game_path(&prog_path, &install_dir) {
        return Err(format!(
            "Programme de préparation hors du dossier du jeu refusé : {}",
            prog_path.display()
        ));
    }
    if !prog_path.is_file() {
        return Err(format!(
            "Outil de préparation introuvable : {}",
            prog_path.display()
        ));
    }

    // Validate required inputs and verify file/folder existence according to `PrepareInputSpec`
    for spec in &game.prepare_inputs {
        let val = inputs.get(&spec.id).map(|s| s.trim()).unwrap_or("");
        if val.is_empty() {
            if !spec.optional {
                return Err(format!("Entrée obligatoire manquante : {}", spec.label));
            }
            continue;
        }
        if val.contains(['\r', '\n', '\0']) {
            return Err(format!("Chemin invalide pour « {} ».", spec.label));
        }
        let p = Path::new(val);
        if spec.accepts_file && spec.accepts_folder {
            if !p.is_file() && !p.is_dir() {
                return Err(format!("Chemin introuvable pour « {} » : {}", spec.label, val));
            }
        } else if spec.accepts_folder {
            if !p.is_dir() {
                return Err(format!("Dossier introuvable pour « {} » : {}", spec.label, val));
            }
        } else if !p.is_file() {
            return Err(format!("Fichier introuvable pour « {} » : {}", spec.label, val));
        }
    }

    let mut final_args = substitute_prepare_args(&game.prepare_args, &inputs, &install_dir, &data_dir);

    // Append checked build options (DLSS, FSR 4, etc.) with template expansion
    for opt in &game.prepare_options {
        if option_ids.iter().any(|id| id == &opt.id) {
            let expanded_opt = substitute_prepare_args(&opt.args, &inputs, &install_dir, &data_dir);
            final_args.extend(expanded_opt);
        }
    }

    emit_progress(
        app,
        &game.id,
        &game.name,
        "build",
        0.04,
        game.prepare_label
            .as_deref()
            .unwrap_or("Préparation du jeu en cours..."),
        Some(format!("{} {}", prog_rel, final_args.join(" "))),
        false,
        None,
    );

    run_prepare_stream(
        app,
        &game.id,
        &game.name,
        &prog_path,
        &final_args,
        &install_dir,
        0.05,
        0.96,
    )
    .await?;

    let fresh = scan_single_folder(&install_dir).unwrap_or_else(|| game.clone());
    let mut updated = persist_merged_game(app, fresh, &game, game.installed_version.as_deref())?;
    // Prepared for this release: only a new one will ask for it again
    {
        let state = app.state::<AppState>();
        let mut lib = state.library.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = lib.iter_mut().find(|g| g.id == updated.id) {
            slot.prepared_version = slot.installed_version.clone();
            slot.needs_prepare = false;
            refresh_presence(slot);
            updated = slot.clone();
        }
        save_library(&lib)?;
    }

    emit_progress(
        app,
        &game.id,
        &game.name,
        "done",
        1.0,
        "Préparation terminée — prêt à jouer !",
        None,
        true,
        None,
    );

    Ok(updated)
}
