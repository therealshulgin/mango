//! Preparing a game again by itself. A preparation builds a game for one release: after an update,
//! it is made again with the files and options of the last one, which the library keeps. The
//! prepare wizard opens when those will not do.

use super::*;
use crate::models::{DumpCandidate, PrepareChoice, PrepareInputSpec};

/// What a preparation that succeeded was made with.
pub(super) fn choice_made(
    game: &GameEntry,
    inputs: &HashMap<String, String>,
    option_ids: &[String],
) -> PrepareChoice {
    let given = |spec: &PrepareInputSpec| {
        let path = inputs.get(&spec.id).map(|path| path.trim()).filter(|path| !path.is_empty());
        // Built from the copy it keeps, the dump not given again: where it was stays known, should that copy go (P-10)
        let before = || game.prepare_choice.as_ref()?.inputs.get(&spec.id).map(String::as_str).filter(|_| spec.copy_kept);
        path.or_else(before).map(|path| (spec.id.clone(), path.to_string()))
    };
    PrepareChoice {
        inputs: game.prepare_inputs.iter().filter_map(given).collect(),
        options: game.prepare_options.iter().map(|o| (o.id.clone(), option_ids.contains(&o.id))).collect(),
    }
}

/// Why an input cannot take `path`, as the start of a coded error: there is nothing there, or not
/// what it wants.
pub(super) fn refusal(spec: &PrepareInputSpec, path: &Path) -> Option<&'static str> {
    if spec.accepts_file && spec.accepts_folder {
        (!path.is_file() && !path.is_dir()).then_some("PREPARE_PATH_NOT_FOUND")
    } else if spec.accepts_folder {
        (!path.is_dir()).then_some("PREPARE_FOLDER_NOT_FOUND")
    } else {
        (!path.is_file()).then_some("PREPARE_FILE_NOT_FOUND")
    }
}

/// The inputs and options of the last preparation, when they will do for the release that is there
/// now. `None` when the player has to be asked: nothing kept, a file that is not there any more, an
/// input that was not needed before, or an option this release brings and turns on by itself. Some
/// send reports to their author; one that is off stays off.
pub(super) fn same_choice(game: &GameEntry) -> Option<(HashMap<String, String>, Vec<String>)> {
    let choice = game.prepare_choice.as_ref()?;
    let mut inputs = HashMap::new();
    for spec in &game.prepare_inputs {
        match choice.inputs.get(&spec.id) {
            // A builder that keeps what it needs of the dump does without it (`keeps_copy`): given again, an
            // image would be read whole once more, laid out by Dolphin for minutes (RW-08). That one alone: an update
            // whose manifest does not say what it is has the role of a game too (P-10)
            Some(_) if spec.copy_kept => {}
            Some(path) if refusal(spec, Path::new(path)).is_none() => {
                inputs.insert(spec.id.clone(), path.clone());
            }
            // Any other file was there for something: an update, a DLC left out would not be noticed
            None if spec.optional => {}
            _ => return None,
        }
    }
    if game.prepare_options.iter().any(|o| o.default_checked && !choice.options.contains_key(&o.id)) {
        return None;
    }
    let options = game.prepare_options.iter().filter(|o| choice.options.get(&o.id) == Some(&true));
    Some((inputs, options.map(|o| o.id.clone()).collect()))
}

/// Prepares `game` again as it was the last time. `None` when the wizard has to ask.
pub async fn prepare_again(app: AppHandle, game: GameEntry) -> Result<Option<GameEntry>, String> {
    match same_choice(&game).filter(|_| game.needs_prepare) {
        // Nobody is there to be told the disk is short: it stops before it starts. Its saves are backed up: an update
        // did so a moment ago, a release put back from the catalog did not (P-1)
        Some((inputs, options)) => run_prepare_wizard(app, game, inputs, options, false, true).await.map(Some),
        None => Ok(None),
    }
}

/// What was `found` for each input of the wizard, with the files of the last preparation ahead,
/// those still there: the wizard fills in its rows with the first ones.
pub fn with_last_files(
    game: &GameEntry,
    mut found: HashMap<String, Vec<DumpCandidate>>,
) -> HashMap<String, Vec<DumpCandidate>> {
    let Some(choice) = &game.prepare_choice else {
        return found;
    };
    for spec in &game.prepare_inputs {
        let Some(path) = choice.inputs.get(&spec.id).map(Path::new).filter(|p| refusal(spec, p).is_none()) else {
            continue;
        };
        let files = found.entry(spec.id.clone()).or_default();
        let known = files.iter().position(|c| path_key(Path::new(&c.path)) == path_key(path));
        let last = known.map(|at| files.remove(at)).unwrap_or_else(|| DumpCandidate {
            path: path.to_string_lossy().into_owned(),
            folder: path.is_dir(),
            reason: "last".into(),
            source: None,
            confident: true,
            size: fs::metadata(path).map(|meta| meta.len()).unwrap_or(0),
        });
        files.insert(0, DumpCandidate { confident: true, ..last });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PrepareOptionSpec;
    use crate::system::test_kit::{exe, PROGRAM};

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("mango-again-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        fn file(&self, name: &str) -> String {
            let path = self.0.join(name);
            fs::write(&path, b"dump").unwrap();
            path.to_string_lossy().into_owned()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn input(id: &str, role: &str, optional: bool) -> PrepareInputSpec {
        PrepareInputSpec {
            id: id.into(),
            label: id.into(),
            role: role.into(),
            optional,
            accepts_file: true,
            accepts_folder: false,
            extensions: Vec::new(),
            needed_for: Default::default(),
            copy_kept: false,
            spared_by: None,
            disc_ids: Vec::new(),
        }
    }

    fn option(id: &str, default_checked: bool) -> PrepareOptionSpec {
        PrepareOptionSpec { id: id.into(), label: id.into(), note: None, args: Vec::new(), off_args: Vec::new(), default_checked, gpu: None }
    }

    /// A game to prepare, with these inputs and options, in a folder of its own.
    fn game(dir: &Dir, inputs: Vec<PrepareInputSpec>, options: Vec<PrepareOptionSpec>) -> GameEntry {
        let manifest = json!({ "name": "Game", "repo": "someone/game-recomp", "start": { "program": [exe("game")] } });
        fs::write(dir.0.join("recomplauncher.json"), manifest.to_string()).unwrap();
        fs::write(dir.0.join(exe("game")), PROGRAM).unwrap();
        GameEntry {
            prepare_program: Some("setup".into()),
            prepare_inputs: inputs,
            prepare_options: options,
            needs_prepare: true,
            ..scan_described_folder(&dir.0).expect("a game")
        }
    }

    fn made_with(game: &GameEntry, inputs: &[(&str, &str)], options: &[&str]) -> GameEntry {
        let inputs = inputs.iter().map(|(id, path)| (id.to_string(), path.to_string())).collect();
        let options: Vec<String> = options.iter().map(|id| id.to_string()).collect();
        GameEntry { prepare_choice: Some(choice_made(game, &inputs, &options)), ..game.clone() }
    }

    #[test]
    fn the_next_release_is_prepared_as_the_last_one_was() {
        let dir = Dir::new();
        let (dump, update) = (dir.file("game.nsp"), dir.file("update.nsp"));
        let asked = vec![input("game", "game", false), input("update", "update", true), input("dlc", "dlc", true)];
        let first = game(&dir, asked, vec![option("dlss", true), option("fsr", false)]);
        assert_eq!(same_choice(&first), None, "never prepared: the wizard asks");

        // Nothing given for the DLC, DLSS unchecked, FSR checked
        let prepared = made_with(&first, &[("game", &dump), ("update", &format!(" {update} ")), ("dlc", " ")], &["fsr"]);
        let (inputs, options) = same_choice(&prepared).expect("the same again");
        assert_eq!(inputs, HashMap::from([("game".into(), dump.clone()), ("update".into(), update.clone())]));
        assert_eq!(options, ["fsr"]);

        // The next release drops an option and brings another, off: it stays so
        let mut next = prepared.clone();
        next.prepare_options = vec![option("dlss", true), option("hdr", false)];
        assert_eq!(same_choice(&next).unwrap().1, Vec::<String>::new());
        // One that is on by itself is shown to the player first
        let mut reports = next.clone();
        reports.prepare_options.push(option("send_reports", true));
        assert_eq!(same_choice(&reports), None);
        // It brings an input it can do without, then one it cannot
        next.prepare_inputs.push(input("amiibo", "other", true));
        assert!(same_choice(&next).is_some());
        next.prepare_inputs.push(input("keys", "key", false));
        assert_eq!(same_choice(&next), None, "asked to the player");
    }

    #[test]
    fn a_file_that_is_gone_is_asked_for_again() {
        let dir = Dir::new();
        let (dump, update) = (dir.file("game.nsp"), dir.file("update.nsp"));
        let asked = vec![input("game", "game", false), input("update", "update", true)];
        let prepared = made_with(&game(&dir, asked, Vec::new()), &[("game", &dump), ("update", &update)], &[]);
        assert!(same_choice(&prepared).is_some());

        // The update it was made with: building without it would go unnoticed
        fs::remove_file(&update).unwrap();
        assert_eq!(same_choice(&prepared), None);
        dir.file("update.nsp");
        // The dump itself, which a builder that kept a copy can do without
        fs::remove_file(&dump).unwrap();
        assert_eq!(same_choice(&prepared), None);
        let mut kept = prepared.clone();
        (kept.prepare_inputs[0].optional, kept.prepare_inputs[0].copy_kept) = (true, true);
        let (inputs, _) = same_choice(&kept).expect("the copy is enough");
        assert_eq!(inputs.keys().collect::<Vec<_>>(), ["update"]);
        // P-10: where the dump was stays known, should the copy go; and an update whose manifest gives it no role of
        // its own is never left out without a word
        let again = made_with(&kept, &[("update", &update)], &[]);
        assert_eq!(again.prepare_choice.unwrap().inputs.get("game"), Some(&dump));
        let mut no_role = prepared.clone();
        dir.file("game.nsp");
        no_role.prepare_inputs[1] = input("update", "game", true);
        assert_eq!(same_choice(&no_role).unwrap().0.len(), 2);
        fs::remove_file(&dump).unwrap();

        // The next release wants a folder where a file did
        let mut folder = prepared.clone();
        dir.file("game.nsp");
        folder.prepare_inputs[0] = PrepareInputSpec { accepts_file: false, accepts_folder: true, ..input("game", "game", false) };
        assert_eq!(same_choice(&folder), None);
    }

    #[test]
    fn the_wizard_starts_from_the_last_files() {
        let dir = Dir::new();
        let (dump, update, other) = (dir.file("game.nsp"), dir.file("update.nsp"), dir.file("other.nsp"));
        let asked = vec![input("game", "game", false), input("update", "update", true), input("dlc", "dlc", true)];
        let first = game(&dir, asked, Vec::new());
        let prepared = made_with(&first, &[("game", &dump), ("update", &update), ("dlc", "/gone/dlc.nsp")], &[]);
        let candidate = |path: &str, reason: &str| DumpCandidate {
            path: path.into(),
            folder: false,
            reason: reason.into(),
            source: None,
            confident: false,
            size: 4,
        };
        let searched = || HashMap::from([("game".to_string(), vec![candidate(&other, "name"), candidate(&dump, "id")])]);
        let found = with_last_files(&prepared, searched());
        let told = |id: &str| found.get(id).into_iter().flatten().map(|c| (c.path.as_str(), c.reason.as_str(), c.confident)).collect::<Vec<_>>();
        // Found in the dump folders too: ahead, with what the search says of it
        assert_eq!(told("game"), [(dump.as_str(), "id", true), (other.as_str(), "name", false)]);
        assert_eq!(told("update"), [(update.as_str(), "last", true)]);
        assert!(told("dlc").is_empty(), "gone");
        assert_eq!(with_last_files(&first, searched())["game"].len(), 2, "nothing kept, nothing changed");
    }

    #[test]
    fn the_choice_stays_with_the_game() {
        let dir = Dir::new();
        let dump = dir.file("game.nsp");
        let prepared = made_with(&game(&dir, vec![input("game", "game", false)], Vec::new()), &[("game", &dump)], &[]);
        // A scan, an update, a restart of Mango
        let scanned = crate::scanner::merge_one(scan_described_folder(&dir.0).unwrap(), Some(prepared.clone()));
        assert_eq!(scanned.prepare_choice, prepared.prepare_choice);
        let saved = serde_json::to_string(&scanned).unwrap();
        assert_eq!(serde_json::from_str::<GameEntry>(&saved).unwrap().prepare_choice, prepared.prepare_choice);
        // A library from before it was kept
        let mut older: Value = serde_json::from_str(&saved).unwrap();
        older.as_object_mut().unwrap().remove("prepare_choice");
        assert_eq!(serde_json::from_value::<GameEntry>(older).unwrap().prepare_choice, None);
    }
}
