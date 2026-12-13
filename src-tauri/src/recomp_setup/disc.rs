//! The player's disc a recomp starts on: found in the dump folders by the code in its header, then told
//! to the project on its command line or in its environment, past its own screen. Nothing is copied.

use super::*;
use crate::dumps::discs::{read_disc, Disc, DISC_EXTENSIONS};

/// Where the disc's path goes in what a project is told, and whether the game fills the screen, as
/// one project or the other writes it.
const DISC: &str = "{disc}";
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
    let bare = [DISC, FULL_SCREEN_AS_NUMBER, FULL_SCREEN].iter().fold(value.to_string(), |v, token| v.replace(token, "x"));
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

/// What the dump folders hold for a project.
#[derive(Debug, PartialEq, Eq)]
enum Search {
    /// Where the disc is, and its code.
    Found(PathBuf, String),
    /// The right disc, in a format the project does not read.
    Unreadable(PathBuf),
    /// The same game, from another region or in another revision.
    Other(PathBuf),
    Missing,
}

fn find(wanted: &DiscWanted, dump_dirs: &[String]) -> Search {
    let mut images = crate::dumps::disc_images(dump_dirs);
    images.sort();
    let discs = images.into_iter().filter_map(|path| read_disc(&path).map(|disc| (path, disc)));
    among(wanted, discs)
}

fn among(wanted: &DiscWanted, discs: impl Iterator<Item = (PathBuf, Disc)>) -> Search {
    let ids: Vec<(&str, Option<u8>)> = wanted.ids.iter().filter_map(|id| code_and_revision(id)).collect();
    let reads = |path: &Path| wanted.formats.is_empty() || wanted.formats.contains(&format_of(path));
    let mut second_best = Search::Missing;
    for (path, disc) in discs.filter(|(_, disc)| disc.number == 0) {
        let taken = |&(code, revision): &(&str, Option<u8>)| code == disc.id && revision.is_none_or(|r| r == disc.revision);
        if ids.iter().any(taken) {
            if reads(&path) {
                return Search::Found(path, disc.id);
            }
            second_best = Search::Unreadable(path);
        } else if second_best == Search::Missing && ids.iter().any(|(code, _)| code[..3] == disc.id[..3]) {
            second_best = Search::Other(path);
        }
    }
    second_best
}

/// What starts the project straight on `disc`, of this `code`: its arguments, then its environment.
pub(super) fn told(wanted: &DiscWanted, disc: &Path, code: &str, full_screen: bool) -> (Vec<String>, Vec<(String, String)>) {
    let disc = disc.to_string_lossy();
    let fill = |value: &String| {
        value
            .replace(FULL_SCREEN_AS_NUMBER, if full_screen { "1" } else { "0" })
            .replace(FULL_SCREEN, if full_screen { "true" } else { "false" })
            .replace(DISC, &disc)
    };
    let env = wanted.env.iter().map(|(name, value)| (name.clone(), fill(value))).collect();
    let args = wanted.args.iter().map(|arg| with_condition(arg)).filter(|(when, _)| match when {
        Some("fullscreen") => full_screen,
        Some(other) => *other == code,
        None => true,
    });
    (args.map(|(_, arg)| fill(&arg.to_string())).collect(), env)
}

/// The disc `game` starts on and its code, with a word for the player while it is looked for, and when
/// it is not there: the project's own screen then asks for it.
pub(super) async fn look_for(
    app: &AppHandle,
    game: &GameEntry,
    wanted: &DiscWanted,
    dump_dirs: &[String],
) -> Option<(PathBuf, String)> {
    let (dirs, searched) = (dump_dirs.to_vec(), wanted.clone());
    let mut search = tokio::task::spawn_blocking(move || find(&searched, &dirs));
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
    let (key, file) = match &found {
        Search::Found(path, code) => return Some((path.clone(), code.clone())),
        Search::Unreadable(path) => ("progress.discUnreadable", name_of(path)),
        Search::Other(path) => ("progress.discOther", name_of(path)),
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
        Disc { id: id.into(), number, revision, title: String::new() }
    }

    #[test]
    fn the_disc_a_project_takes_is_told_from_the_others() {
        let shelf = |discs: &[(&str, &str, u8, u8)]| -> Vec<(PathBuf, Disc)> {
            discs.iter().map(|(file, id, number, revision)| (PathBuf::from(file), disc(id, *number, *revision))).collect()
        };
        let look = |wanted: &DiscWanted, discs: &[(&str, &str, u8, u8)]| among(wanted, shelf(discs).into_iter());
        let melee = wanted(&["GALE01@2"]);
        let found = |file: &str, code: &str| Search::Found(file.into(), code.into());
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
        let (args, env) = told(&wanted(&["GZ2P01"]), Path::new(r"F:\GC\Twilight Princess.iso"), "GZ2P01", true);
        assert_eq!(args, ["--dvd", r"F:\GC\Twilight Princess.iso", "--cvar", "video.enableFullscreen=true"]);
        assert_eq!(env[0], ("MANGO_DATA".to_string(), r"F:\GC\Twilight Princess.iso".to_string()));
        assert_eq!(env[1].1, "1");
        let (args, env) = told(&wanted(&["GZ2P01"]), Path::new("a.iso"), "GZ2P01", false);
        assert_eq!((args[3].as_str(), env[1].1.as_str()), ("video.enableFullscreen=false", "0"));
        // One that has an argument for each region's disc, and another for full screen
        let args = ["GLME01?--us-disc", "GLMP01?--pal-disc", "{disc}", "fullscreen?--fullscreen"].map(String::from);
        let mansion = DiscWanted { args: args.into(), ..wanted(&["GLME01", "GLMP01"]) };
        assert!(is_sound(&mansion));
        assert_eq!(told(&mansion, Path::new("a.iso"), "GLMP01", true).0, ["--pal-disc", "a.iso", "--fullscreen"]);
        assert_eq!(told(&mansion, Path::new("a.iso"), "GLME01", false).0, ["--us-disc", "a.iso"]);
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
