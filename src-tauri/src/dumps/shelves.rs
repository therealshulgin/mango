//! What the archives of a folder hold, told from a few of them: a collection keeps one console to a folder, and
//! a hard disk takes 15 s to open two thousand.

use super::*;
use std::collections::BTreeMap;

/// How long archives never seen are opened to be counted: a whole arcade set holds many more than there is time
/// for. The library opens the others.
const OPENING: Duration = Duration::from_secs(30);

/// Opened in a folder before the rest of it is taken for the same.
const FEW: usize = 12;

/// The console of each archive among `found` that holds a game. A few are opened in every folder first: where
/// these are all of one console, so is the rest. The folders that hold several, or no game so far, are opened
/// whole afterwards, while there is time: they never keep the others from being known.
pub(super) fn consoles_of(found: &[Found]) -> HashMap<&Path, String> {
    consoles_until(found, Instant::now() + OPENING)
}

fn consoles_until(found: &[Found], until: Instant) -> HashMap<&Path, String> {
    let open = |f: &Found| archives::console_of(&f.path, (f.size, f.modified), Instant::now() < until);
    let mut consoles: HashMap<&Path, String> = HashMap::new();
    let mut whole: Vec<&Found> = Vec::new();
    for shelf in shelves(found) {
        let few = few_of(&shelf);
        let mut told = Vec::new();
        for f in &few {
            if let Some(console) = open(f) {
                consoles.insert(&f.path, console.clone());
                told.push(console);
            }
        }
        let rest = shelf.iter().filter(|f| !few.iter().any(|seen| seen.path == f.path));
        match told.first().filter(|first| told.len() * 2 >= few.len() && told.iter().all(|c| c == *first)) {
            Some(console) => rest.for_each(|f| {
                // One already known says it itself
                let its_own = archives::console_of(&f.path, (f.size, f.modified), false);
                consoles.insert(&f.path, its_own.unwrap_or_else(|| console.clone()));
            }),
            None => whole.extend(rest),
        }
    }
    for f in whole {
        if let Some(console) = open(f) {
            consoles.insert(&f.path, console);
        }
    }
    consoles
}

/// The archives kept together: in one folder, or each in a folder of its own beside the others, as some
/// collections are.
fn shelves(found: &[Found]) -> Vec<Vec<&Found>> {
    let folder = |f: &Found| f.path.parent().map(Path::to_path_buf).unwrap_or_default();
    let archives = || found.iter().filter(|f| !f.folder && archives::ARCHIVE_EXTENSIONS.contains(&f.ext.as_str()));
    let mut beside: HashMap<PathBuf, usize> = HashMap::new();
    for f in archives() {
        *beside.entry(folder(f)).or_default() += 1;
    }
    let mut shelves: BTreeMap<PathBuf, Vec<&Found>> = BTreeMap::new();
    for f in archives() {
        let own = folder(f);
        let alone = beside.get(&own) == Some(&1);
        let shelf = own.parent().filter(|_| alone).map(Path::to_path_buf).unwrap_or(own);
        shelves.entry(shelf).or_default().push(f);
    }
    shelves.into_values().collect()
}

/// `FEW` of them, spread from the first to the last: a collection is often sorted by name, its hacks together.
fn few_of<'a>(shelf: &[&'a Found]) -> Vec<&'a Found> {
    if shelf.len() <= FEW {
        return shelf.to_vec();
    }
    (0..FEW).map(|i| shelf[i * shelf.len() / FEW]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dumps::archives::tests::zipped;

    struct Disk(PathBuf);

    impl Disk {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("mango-shelves-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            Disk(root)
        }

        /// The archive `path`, which holds `inside`.
        fn put(&self, path: &str, inside: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            zipped(&path, &[(inside, b"rom")]);
        }

        fn found(&self) -> Vec<Found> {
            let reach = Reach { depth: 6, entries: 10_000, time: Duration::from_secs(60) };
            walk(std::slice::from_ref(&self.0), &HashSet::from(["zip".to_string()]), &HashSet::new(), false, &reach, |_| false)
        }

        /// How many archives of `found` are told to hold a game of each console, and how many were opened.
        fn counted(&self, until: Instant) -> (BTreeMap<String, usize>, usize) {
            let found = self.found();
            let consoles = consoles_until(&found, until);
            let mut counts = BTreeMap::new();
            for console in consoles.values() {
                *counts.entry(console.clone()).or_default() += 1;
            }
            let opened = found.iter().filter(|f| archives::console_of(&f.path, (f.size, f.modified), false).is_some());
            (counts, opened.count())
        }
    }

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    fn counts(of: &[(&str, usize)]) -> BTreeMap<String, usize> {
        of.iter().map(|(console, n)| (console.to_string(), *n)).collect()
    }

    #[test]
    fn a_collection_is_known_by_a_few_of_its_archives() {
        let disk = Disk::new();
        for i in 0..40 {
            disk.put(&format!("NES/Game {i}.zip"), &format!("Game {i}.nes"));
            // One folder a game, as some keep them
            disk.put(&format!("SNES/Game {i}/Game {i}.zip"), &format!("Game {i}.sfc"));
        }
        assert_eq!(disk.counted(later()), (counts(&[("NES", 40), ("SNES", 40)]), 2 * FEW));
    }

    #[test]
    fn a_folder_of_several_consoles_is_opened_whole() {
        let disk = Disk::new();
        for i in 0..30 {
            disk.put(&format!("ROMs/Game {i}.zip"), &format!("Game {i}.{}", ["nes", "sfc", "z64"][i % 3]));
        }
        assert_eq!(disk.counted(later()), (counts(&[("N64", 10), ("NES", 10), ("SNES", 10)]), 30));
    }

    #[test]
    fn archives_that_hold_no_game_do_not_hide_the_others() {
        let disk = Disk::new();
        for i in 0..30 {
            // Before the games by its name, and it says nothing of what it holds
            disk.put(&format!("Arcade/set {i}.zip"), "program.rom");
            // A collection has a few without a game
            disk.put(&format!("NES/Game {i}.zip"), if i % 10 == 0 { "read me.txt" } else { "Game.nes" });
        }
        disk.put("Arcade/set 99.zip", "Lost.sfc");
        let (found, _) = disk.counted(later());
        assert!((27..=30).contains(&found["NES"]), "{found:?}");
        // The one lost among the others is found too, as there is time
        assert_eq!(found["SNES"], 1);
    }

    #[test]
    fn out_of_time_nothing_is_opened_nor_made_up() {
        let disk = Disk::new();
        disk.put("NES/Game.zip", "Game.nes");
        assert_eq!(disk.counted(Instant::now()), (counts(&[]), 0));
    }
}
