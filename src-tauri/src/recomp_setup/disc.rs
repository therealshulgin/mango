//! The player's disc a recomp starts on: found in the dump folders by the code in its header, then told
//! to the project on its command line or in its environment, past its own screen. Nothing is copied.

use super::*;
use crate::dumps::discs::{read_disc, Disc, DISC_EXTENSIONS};

/// Where the disc's path goes in what a project is told, and whether the game fills the screen, as
/// one project or the other writes it.
const DISC: &str = "{disc}";
/// The second disc of a game on two, in one word with what announces it: left out when it is not there.
const SECOND_DISC: &str = "{disc2}";
const FULL_SCREEN: &str = "{fullscreen}";
const FULL_SCREEN_AS_NUMBER: &str = "{fullscreen01}";

/// An ISO NKit made smaller, `Game.nkit.iso`, which most projects cannot read.
const NKIT: &str = "nkit";

/// How `path` keeps its disc, as a catalog names it.
fn format_of(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let format = if name.ends_with(".nkit.iso") { NKIT } else { name.rsplit('.').next().unwrap_or("") };
    format.to_string()
}

/// A disc's code, and the only revision of it a project takes, if it takes no other: "GALE01@2".
fn code_and_revision(id: &str) -> Option<(&str, Option<u8>)> {
    let (code, revision) = match id.split_once('@') {
        Some((code, revision)) => (code, Some(revision.parse().ok()?)),
        None => (id, None),
    };
    (code.len() == 6 && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())).then_some((code, revision))
}

/// An argument, and what it is for when it is not always given: `GLMP01?--pal-disc`.
fn with_condition(arg: &str) -> (Option<&str>, &str) {
    arg.split_once('?').map_or((None, arg), |(when, arg)| (Some(when), arg))
}

/// Plain words, or what Mango puts in their place: never a path nor a quote of the list's own.
fn is_plain(value: &str) -> bool {
    let bare = [DISC, SECOND_DISC, FULL_SCREEN_AS_NUMBER, FULL_SCREEN].iter().fold(value.to_string(), |v, token| v.replace(token, "x"));
    (1..=80).contains(&bare.len())
        && bare.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:=;".contains(&b))
        && !bare.starts_with(['.', ':', '=', ';'])
}

fn is_plain_argument(arg: &str) -> bool {
    let (when, arg) = with_condition(arg);
    is_plain(arg) && when.is_none_or(|when| when == "fullscreen" || code_and_revision(when).is_some_and(|(_, r)| r.is_none()))
}

/// A variable of the project's own, named after it: `TTYD_SET_fullscreen`.
fn is_own_variable(name: &str) -> bool {
    (4..=40).contains(&name.len())
        && name.contains('_')
        && name.starts_with(|c: char| c.is_ascii_uppercase())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// A catalog's disc Mango can act on.
pub fn is_sound(disc: &DiscWanted) -> bool {
    !disc.name.trim().is_empty()
        && disc.name.chars().count() <= 200
        && (1..=24).contains(&disc.ids.len())
        && disc.ids.iter().all(|id| code_and_revision(id).is_some())
        && disc.formats.iter().all(|f| f == NKIT || DISC_EXTENSIONS.contains(&f.as_str()))
        && disc.args.len() <= 8
        && disc.args.iter().all(|arg| is_plain_argument(arg))
        && disc.env.len() <= 8
        && disc.env.iter().all(|(name, value)| is_own_variable(name) && is_plain(value))
        && disc.programs.iter().all(|(id, name)| disc.ids.iter().any(|known| known.starts_with(id.as_str())) && is_plain_exe_name(name))
}

/// The discs a project starts on, and the code of the first one.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Discs {
    pub first: PathBuf,
    pub second: Option<PathBuf>,
    pub code: String,
}

/// What the dump folders hold for a project.
#[derive(Debug, PartialEq, Eq)]
enum Search {
    Found(Discs),
    /// The right disc, in a format the project does not read.
    Unreadable(PathBuf),
    /// The same game, from another region or in another revision.
    Other(PathBuf),
    Missing,
}

/// The disc of `wanted` among `known`, those the game has already been told of, else in the dump folders.
fn find(wanted: &DiscWanted, known: Vec<PathBuf>, dump_dirs: &[String]) -> Search {
    let read = |path: PathBuf| read_disc(&path).map(|disc| (path, disc));
    let shelf = || {
        let mut images = crate::dumps::disc_images(dump_dirs);
        images.sort();
        images.into_iter().filter_map(read)
    };
    let mut found = match among(wanted, known.iter().cloned().filter_map(read)) {
        Search::Found(discs) => Search::Found(discs),
        _ => among(wanted, shelf()),
    };
    if let Search::Found(discs) = &mut found {
        if wanted.args.iter().any(|arg| arg.contains(SECOND_DISC)) {
            discs.second = second_of(wanted, discs, known.into_iter().filter_map(read).chain(shelf()));
        }
    }
    found
}

fn reads(wanted: &DiscWanted, path: &Path) -> bool {
    wanted.formats.is_empty() || wanted.formats.contains(&format_of(path))
}

/// The second disc of the game whose first one was found: the one beside it, if there are several.
fn second_of(wanted: &DiscWanted, discs: &Discs, all: impl Iterator<Item = (PathBuf, Disc)>) -> Option<PathBuf> {
    let its_second = |(path, disc): &(PathBuf, Disc)| disc.number == 1 && disc.id == discs.code && reads(wanted, path);
    let mut seconds: Vec<PathBuf> = all.filter(its_second).map(|(path, _)| path).collect();
    seconds.sort_by_key(|path| path.parent() != discs.first.parent());
    seconds.into_iter().next()
}

fn among(wanted: &DiscWanted, discs: impl Iterator<Item = (PathBuf, Disc)>) -> Search {
    let ids: Vec<(&str, Option<u8>)> = wanted.ids.iter().filter_map(|id| code_and_revision(id)).collect();
    let mut second_best = Search::Missing;
    for (path, disc) in discs.filter(|(_, disc)| disc.number == 0) {
        let taken = |&(code, revision): &(&str, Option<u8>)| code == disc.id && revision.is_none_or(|r| r == disc.revision);
        if ids.iter().any(taken) {
            if reads(wanted, &path) {
                return Search::Found(Discs { first: path, second: None, code: disc.id });
            }
            second_best = Search::Unreadable(path);
        } else if second_best == Search::Missing && ids.iter().any(|(code, _)| code[..3] == disc.id[..3]) {
            second_best = Search::Other(path);
        }
    }
    second_best
}

/// What starts the project straight on `discs`: its arguments, then its environment. With `full_screen` left
/// to the game (`None`), nothing that tells of the screen: its own setting stays (REC-04).
pub(super) fn told(wanted: &DiscWanted, discs: &Discs, full_screen: Option<bool>) -> (Vec<String>, Vec<(String, String)>) {
    let untold = |text: &str| full_screen.is_none() && [FULL_SCREEN, FULL_SCREEN_AS_NUMBER].iter().any(|mark| text.contains(mark));
    let full_screen = full_screen == Some(true);
    let first = discs.first.to_string_lossy();
    let second = discs.second.as_deref().map(Path::to_string_lossy);
    let fill = |value: &String| {
        let value = value
            .replace(FULL_SCREEN_AS_NUMBER, if full_screen { "1" } else { "0" })
            .replace(FULL_SCREEN, if full_screen { "true" } else { "false" });
        // Never looked for in a path put there: a folder may be called so
        let parts: Vec<String> = value.split(DISC).map(|part| part.replace(SECOND_DISC, second.as_deref().unwrap_or_default())).collect();
        parts.join(&first)
    };
    let env = wanted.env.iter().filter_map(|(name, value)| {
        // Several settings in one: `fullscreen={fullscreen01};check_updates=0`
        let parts: Vec<&str> = value.split(';').filter(|part| !untold(part)).collect();
        (!parts.is_empty()).then(|| (name.clone(), fill(&parts.join(";"))))
    });
    let env = env.collect();
    // With the option it is the value of: `--cvar video.enableFullscreen={fullscreen}`
    let option_of_untold = |i: usize| wanted.args[i].starts_with("--") && wanted.args.get(i + 1).is_some_and(|next| untold(next));
    let said = wanted.args.iter().enumerate().filter(|(i, arg)| !untold(arg) && !option_of_untold(*i)).map(|(_, arg)| arg);
    let args = said.map(|arg| with_condition(arg)).filter(|(when, _)| match when {
        Some("fullscreen") => full_screen,
        Some(other) => *other == discs.code,
        None => true,
    });
    let args = args.filter(|(_, arg)| second.is_some() || !arg.contains(SECOND_DISC));
    (args.map(|(_, arg)| fill(&arg.to_string())).collect(), env)
}

/// The disc `game` starts on: the one it was last played on, else one the player gave in the prepare
/// wizard, else one of the dump folders. With a word for the player while it is looked for, and when it is
/// not there: the project's own screen then asks for it.
pub(super) async fn look_for(
    app: &AppHandle,
    game: &GameEntry,
    wanted: &DiscWanted,
    dump_dirs: &[String],
) -> Option<Discs> {
    let (dirs, searched) = (dump_dirs.to_vec(), wanted.clone());
    let given = game.prepare_choice.iter().flat_map(|choice| choice.inputs.values());
    let known = game.last_disc.iter().chain(given).map(PathBuf::from).collect();
    let mut search = tokio::task::spawn_blocking(move || find(&searched, known, &dirs));
    // At once most of the time; a disk asleep takes a few seconds
    let found = match tokio::time::timeout(std::time::Duration::from_millis(600), &mut search).await {
        Ok(found) => found,
        Err(_) => {
            let text = ProgressText::key("progress.discSearch");
            emit_progress(app, &game.id, &game.name, "rom", 0.5, text, None, false);
            let found = search.await;
            if matches!(found, Ok(Search::Found(..))) {
                let text = ProgressText::with("progress.discFound", json!({ "disc": wanted.name }));
                emit_progress(app, &game.id, &game.name, "done", 1.0, text, None, true);
            }
            found
        }
    }
    .unwrap_or(Search::Missing);
    let name_of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (key, file) = match found {
        Search::Found(discs) => return Some(discs),
        Search::Unreadable(path) => ("progress.discUnreadable", name_of(&path)),
        Search::Other(path) => ("progress.discOther", name_of(&path)),
        Search::Missing => ("progress.discMissing", String::new()),
    };
    let formats = wanted.formats.iter().map(|f| f.to_ascii_uppercase()).collect::<Vec<_>>().join(", ");
    let values = json!({ "disc": wanted.name, "file": file, "formats": formats });
    emit_warning(app, &game.id, &game.name, ProgressText::with(key, values));
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn wanted(ids: &[&str]) -> DiscWanted {
        DiscWanted {
            name: "Test Game (USA)".into(),
            ids: ids.iter().map(|id| id.to_string()).collect(),
            formats: Vec::new(),
            args: vec!["--dvd".into(), "{disc}".into(), "--cvar".into(), "video.enableFullscreen={fullscreen}".into()],
            env: BTreeMap::from([("MANGO_DATA".into(), "{disc}".into()), ("MANGO_FULLSCREEN".into(), "{fullscreen01}".into())]),
            programs: BTreeMap::new(),
        }
    }

    fn disc(id: &str, number: u8, revision: u8) -> Disc {
        Disc {
            id: id.into(),
            number,
            revision,
            title: String::new(),
            console: crate::dumps::discs::DiscConsole::GameCube,
        }
    }

    #[test]
    fn the_disc_a_project_takes_is_told_from_the_others() {
        let shelf = |discs: &[(&str, &str, u8, u8)]| -> Vec<(PathBuf, Disc)> {
            discs.iter().map(|(file, id, number, revision)| (PathBuf::from(file), disc(id, *number, *revision))).collect()
        };
        let look = |wanted: &DiscWanted, discs: &[(&str, &str, u8, u8)]| among(wanted, shelf(discs).into_iter());
        let melee = wanted(&["GALE01@2"]);
        let found = |file: &str, code: &str| Search::Found(Discs { first: file.into(), second: None, code: code.into() });
        let first = ("a.iso", "GALE01", 0, 0);
        let right = ("b.iso", "GALE01", 0, 2);
        assert_eq!(look(&melee, &[("z.iso", "GZ2P01", 0, 0), first, right]), found("b.iso", "GALE01"));
        // Another revision, another region: said, rather than "not found"
        assert_eq!(look(&melee, &[first]), Search::Other("a.iso".into()));
        assert_eq!(look(&melee, &[("p.iso", "GALP01", 0, 0)]), Search::Other("p.iso".into()));
        assert_eq!(look(&melee, &[("z.iso", "GZ2P01", 0, 0)]), Search::Missing);
        // In a format it does not read, unless the same disc is there in another
        let strikers = DiscWanted { formats: vec!["iso".into(), "gcm".into()], ..wanted(&["G4QE01", "G4QP01"]) };
        let packed = ("s.rvz", "G4QP01", 0, 0);
        assert_eq!(look(&strikers, &[packed]), Search::Unreadable("s.rvz".into()));
        assert_eq!(look(&strikers, &[packed, ("s.ISO", "G4QP01", 0, 0)]), found("s.ISO", "G4QP01"));
        assert_eq!(look(&strikers, &[("s.nkit.iso", "G4QP01", 0, 0)]), Search::Unreadable("s.nkit.iso".into()));
        assert_eq!(look(&wanted(&["G4QP01"]), &[("s.nkit.iso", "G4QP01", 0, 0)]), found("s.nkit.iso", "G4QP01"));
        // A second disc starts nothing
        assert_eq!(look(&wanted(&["GGSPA4"]), &[("2.iso", "GGSPA4", 1, 0)]), Search::Missing);
    }

    #[test]
    fn a_project_is_told_of_the_disc_and_the_screen() {
        let on = |file: &str, code: &str| Discs { first: file.into(), second: None, code: code.into() };
        let (args, env) = told(&wanted(&["GZ2P01"]), &on(r"F:\GC\Twilight Princess.iso", "GZ2P01"), Some(true));
        assert_eq!(args, ["--dvd", r"F:\GC\Twilight Princess.iso", "--cvar", "video.enableFullscreen=true"]);
        assert_eq!(env[0], ("MANGO_DATA".to_string(), r"F:\GC\Twilight Princess.iso".to_string()));
        assert_eq!(env[1].1, "1");
        let (args, env) = told(&wanted(&["GZ2P01"]), &on("a.iso", "GZ2P01"), Some(false));
        assert_eq!((args[3].as_str(), env[1].1.as_str()), ("video.enableFullscreen=false", "0"));
        // One that has an argument for each region's disc, and another for full screen
        let args = ["GLME01?--us-disc", "GLMP01?--pal-disc", "{disc}", "fullscreen?--fullscreen"].map(String::from);
        let mansion = DiscWanted { args: args.into(), ..wanted(&["GLME01", "GLMP01"]) };
        assert!(is_sound(&mansion));
        assert_eq!(told(&mansion, &on("a.iso", "GLMP01"), Some(true)).0, ["--pal-disc", "a.iso", "--fullscreen"]);
        assert_eq!(told(&mansion, &on("a.iso", "GLME01"), Some(false)).0, ["--us-disc", "a.iso"]);
        // A game on two discs: told of the second one when it is there, whatever the folders are called
        let args = ["--disc1={disc}", "--disc2={disc2}", "--play"].map(String::from);
        let snakes = DiscWanted { args: args.into(), ..wanted(&["GGSPA4"]) };
        assert!(is_sound(&snakes));
        assert_eq!(told(&snakes, &on("1.iso", "GGSPA4"), Some(true)).0, ["--disc1=1.iso", "--play"]);
        let both = Discs { second: Some("{disc}/2.iso".into()), ..on("{disc2}/1.iso", "GGSPA4") };
        assert_eq!(told(&snakes, &both, Some(true)).0, ["--disc1={disc2}/1.iso", "--disc2={disc}/2.iso", "--play"]);
        // Left to the game, the screen is not spoken of, and the rest is
        let mut quiet = wanted(&["GZ2P01"]);
        quiet.env.insert("MANGO_SET".into(), "fullscreen={fullscreen01};check_updates=0".into());
        let (args, env) = told(&quiet, &on("a.iso", "GZ2P01"), None);
        assert_eq!(args, ["--dvd", "a.iso"]);
        assert_eq!(env, [("MANGO_DATA".to_string(), "a.iso".to_string()), ("MANGO_SET".to_string(), "check_updates=0".to_string())]);
        assert_eq!(told(&mansion, &on("a.iso", "GLME01"), None).0, ["--us-disc", "a.iso"]);
    }

    #[test]
    fn a_second_disc_is_the_one_beside_the_first() {
        let first = Discs { first: "GC/Snakes/1.iso".into(), second: None, code: "GGSPA4".into() };
        let shelf = |discs: &[(&str, &str, u8)]| {
            let read: Vec<_> = discs.iter().map(|(file, id, number)| (PathBuf::from(file), disc(id, *number, 0))).collect();
            second_of(&DiscWanted { formats: vec!["iso".into()], ..wanted(&["GGSPA4"]) }, &first, read.into_iter())
        };
        let (other_region, again) = (("GC/Snakes/2 (USA).iso", "GGSEA4", 1), ("GC/Snakes/1.iso", "GGSPA4", 0));
        assert_eq!(shelf(&[again, other_region]), None);
        assert_eq!(shelf(&[("GC/2.rvz", "GGSPA4", 1), ("GC/2.iso", "GGSPA4", 1)]), Some("GC/2.iso".into()), "a format it reads");
        assert_eq!(shelf(&[("GC/2.iso", "GGSPA4", 1), other_region, ("GC/Snakes/b.iso", "GGSPA4", 1)]), Some("GC/Snakes/b.iso".into()));
    }

    #[test]
    fn a_game_keeps_the_disc_it_was_played_on() {
        let dir = std::env::temp_dir().join(format!("mango-recomp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let image = |file: &str, id: &str| {
            std::fs::write(dir.join(file), crate::dumps::discs::tests::header(id, 0, 0, "")).unwrap();
            dir.join(file)
        };
        let (europe, usa) = (image("a (Europe).iso", "GZ2P01"), image("b (USA).iso", "GZ2E01"));
        let both = wanted(&["GZ2E01", "GZ2P01"]);
        let dirs = [dir.to_string_lossy().into_owned()];
        let start = |known: &[&PathBuf]| match find(&both, known.iter().map(|p| (*p).clone()).collect(), &dirs) {
            Search::Found(discs) => discs.first,
            other => panic!("{other:?}"),
        };
        assert_eq!(start(&[]), europe);
        assert_eq!(start(&[&usa]), usa, "played on it, although the other one comes first");
        // Gone since, or a file that is no disc
        assert_eq!(start(&[&dir.join("gone.iso"), &dir]), europe);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_sound_discs_are_taken_from_a_catalog() {
        let good = wanted(&["GZ2E01", "GALE01@2"]);
        assert!(is_sound(&good));
        for ids in [&[][..], &["GZ2"], &["gz2e01"], &["GZ2E01@"], &["GZ2E01@two"], &["GZ2E/1"]] {
            assert!(!is_sound(&DiscWanted { ids: wanted(ids).ids, ..good.clone() }), "{ids:?}");
        }
        assert!(!is_sound(&DiscWanted { name: " ".into(), ..good.clone() }));
        assert!(!is_sound(&DiscWanted { formats: vec!["exe".into()], ..good.clone() }));
        for arg in ["", "a b", "\"", r"C:\x.exe", "../x", "/x", "{other}", "=x", "windowed?--x", "GLMP01@1?--x", "GLMP01?"] {
            assert!(!is_sound(&DiscWanted { args: vec![arg.into()], ..good.clone() }), "{arg}");
        }
        let env = |name: &str, value: &str| BTreeMap::from([(name.to_string(), value.to_string())]);
        for (name, value) in [("PATH", "x"), ("mango_data", "x"), ("MANGO DATA", "x"), ("MANGO_DATA", r"C:\x")] {
            assert!(!is_sound(&DiscWanted { env: env(name, value), ..good.clone() }), "{name}={value}");
        }
        assert!(is_sound(&DiscWanted { env: env("TTYD_SET_fullscreen", "fullscreen={fullscreen01};updates=0"), ..good.clone() }));
        assert!(is_sound(&DiscWanted { programs: env("GALE01", "melee.exe"), ..good.clone() }));
        for (id, program) in [("GALP01", "melee.exe"), ("GALE01", "..\\melee.exe"), ("GALE01", "melee.bat")] {
            assert!(!is_sound(&DiscWanted { programs: env(id, program), ..good.clone() }), "{id} {program}");
        }
    }
}
