//! An encrypted Wii image (`.wbfs`, `.iso`, `.ciso`) given without the console's common key, which Mango
//! never gives: Mango's own Dolphin, when it is installed, reads the image with the key it has and lays out
//! its game's files, which the builder takes in place of the image (FaceShip). They are Mango's for the
//! time of the preparation only: the builder keeps its own copy.

use super::*;
use crate::models::PrepareInputSpec;

/// Dolphin's tool beside it, once Mango installed Dolphin. On Windows only: the Wii's recomp is.
fn dolphin_tool() -> Option<PathBuf> {
    if cfg!(not(windows)) {
        return None;
    }
    let pin = &crate::emulation::engine::DOLPHIN;
    let tool = crate::emulation::engine::engine_dir(pin).join("DolphinTool.exe");
    (crate::emulation::engine::is_installed(pin) && tool.is_file()).then_some(tool)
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

/// The game's files of `image`, laid out by Dolphin in `into` (the disc's game partition: `sys`, `files`):
/// in the banner as the builder is, and stopped as it is.
pub(super) async fn laid_out(app: &AppHandle, preparing: &Preparing, game: &GameEntry, image: &Path, into: &Path) -> Result<PathBuf, String> {
    let tool = dolphin_tool().ok_or("WII_EXTRACT_FAILED|Dolphin")?;
    if preparing.stopped() {
        return Err(STOPPED.into());
    }
    // Its settings beside it, in Mango's folder: never in the player's own Dolphin's
    let portable = tool.with_file_name("portable.txt");
    if !portable.is_file() {
        fs::write(&portable, "").map_err(|e| e.to_string())?;
    }
    if into.exists() {
        crate::guards::retrying(|| fs::remove_dir_all(into)).map_err(|e| format!("{} : {}", into.display(), e))?;
    }
    emit_progress(app, &game.id, &game.name, "build", 0.04, ProgressText::key("progress.wiiExtract"), None, false);

    let mut command = Command::new(&tool);
    command
        .args(["extract", "-q", "-g", "-i"])
        .arg(image)
        .arg("-o")
        .arg(into)
        .current_dir(tool.parent().unwrap_or(Path::new(".")))
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let mut child = command.spawn().map_err(|e| format!("PROGRAM_START_FAILED|{}|{}", tool.display(), e))?;
    preparing.runs(child.id());
    if let Some(pid) = child.id().filter(|_| preparing.stopped()) {
        let _ = crate::launcher::force_to_close(pid).await;
    }
    // What it says is an error: kept for the failure, shown in the banner's lines
    let stderr = child.stderr.take();
    let (app_err, gid, title) = (app.clone(), game.id.clone(), game.name.clone());
    let said = tokio::spawn(async move {
        let mut lines = Vec::new();
        if let Some(err) = stderr {
            let mut reader = BufReader::new(err);
            let mut raw = Vec::new();
            while matches!(reader.read_until(b'\n', &mut raw).await, Ok(n) if n > 0) {
                let line = decode_console_line(&raw);
                raw.clear();
                if !line.is_empty() {
                    emit_progress(&app_err, &gid, &title, "build", 0.04, ProgressText::key("progress.wiiExtract"), Some(line.clone()), false);
                    lines.push(line);
                }
            }
        }
        lines
    });
    let status = tokio::time::timeout(LAYING_OUT, child.wait()).await;
    preparing.runs(None);
    let lines: Vec<String> = drained(said, Duration::from_secs(3)).await;
    let gone = |e: String| {
        let _ = fs::remove_dir_all(into);
        Err(e)
    };
    match status {
        _ if preparing.stopped() => return gone(STOPPED.into()),
        Err(_) => return gone("WII_EXTRACT_FAILED|timeout".into()),
        Ok(Err(e)) => return gone(format!("WII_EXTRACT_FAILED|{e}")),
        Ok(Ok(status)) if !status.success() => {
            let why = lines.last().cloned().unwrap_or_else(|| format!("exit {}", status.code().unwrap_or(-1)));
            return gone(format!("WII_EXTRACT_FAILED|{why}"));
        }
        Ok(Ok(_)) => {}
    }
    // The game partition, as Dolphin names it
    let files = into.join("DATA");
    if !files.join("sys").join("main.dol").is_file() {
        return gone("WII_EXTRACT_FAILED|sys/main.dol".into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            spared_by: Some("dolphin".into()),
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
}
