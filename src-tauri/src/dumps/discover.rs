//! The folders of this PC that hold dumps, which the first launch offers to keep.

use super::discs::{read_any_disc, DiscConsole, DISC_EXTENSIONS};
use super::wiiu::LOCKED_EXTENSIONS;
use super::*;
use crate::models::DumpFolder;
use std::collections::BTreeMap;

/// As deep as the search for installed recomps. Nobody waits for it: it has time for sleeping
/// disks.
const DISCOVERY: Reach = Reach { depth: 4, entries: 250_000, time: Duration::from_secs(30) };

/// Words that tell a folder is kept for dumps, or for a console: what it holds goes together.
const FOLDER_WORDS: &[&str] = &[
    "rom", "roms", "dump", "dumps", "nup", "nups", "nsp", "nsps", "xci", "xcis", "iso", "isos",
    "wbfs", "n64", "snes", "sfc", "nes", "switch", "switch2", "nintendo", "gamecube", "wiiu",
];

/// How long archives never seen are opened to be counted: two thousand take a hard disk 15 s, and a whole
/// arcade set holds many more. The library opens the others.
const OPENING: Duration = Duration::from_secs(30);

/// More folders than this side by side, their names telling nothing (one per game), are offered
/// as the folder that holds them.
const MAX_SIBLINGS: usize = 3;

fn named_for_dumps(name: &str) -> bool {
    words(name).iter().any(|w| FOLDER_WORDS.contains(&w.as_str()))
}

/// A recomp, or a game packed with its emulator: what it holds (its extracted game, its cache) is
/// its own.
pub(super) fn is_installed_game(dir: &Path) -> bool {
    dir.file_name().is_some_and(|name| name.eq_ignore_ascii_case("_fritchii"))
        || crate::scanner::scan_single_folder(dir).is_some()
}

/// The dumps below `roots`, known by their extensions (nothing is opened), installed games aside.
fn dumps_below(roots: &[PathBuf], reach: &Reach) -> Vec<Found> {
    let text = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
    let mut extensions = text(&["nup", "xci", "xcz", "nsp", "nsz", "z64", "n64", "v64", "sfc", "smc", "nes", "wua"]);
    extensions.extend(text(&archives::ARCHIVE_EXTENSIONS));
    extensions.extend(text(&DISC_EXTENSIONS));
    extensions.extend(text(&LOCKED_EXTENSIONS));
    walk(roots, &extensions, &text(&["prod.keys"]), true, reach, is_installed_game)
}

impl DumpFolder {
    /// Counts `found` in. The discs among `known`, the library's, are not opened again, nor an archive seen
    /// before; past `until`, no new one is.
    fn add(&mut self, found: &Found, known: &HashMap<PathBuf, String>, until: Instant) {
        match found.ext.as_str() {
            _ if found.wiiu => self.wiiu += 1,
            _ if found.folder => self.extracted += 1,
            _ if found.name == "prod.keys" => self.keys = true,
            "nup" => self.nup += 1,
            "xci" | "xcz" | "nsp" | "nsz" => self.packages += 1,
            "wua" => self.wiiu += 1,
            ext if LOCKED_EXTENSIONS.contains(&ext) => self.wiiu_locked += 1,
            ext if DISC_EXTENSIONS.contains(&ext) => match known.get(&found.path).map(String::as_str) {
                Some("GameCube") => self.gamecube += 1,
                Some("Wii") => self.wii += 1,
                _ => match read_any_disc(&found.path) {
                    Some(disc) if disc.console == DiscConsole::GameCube => self.gamecube += 1,
                    Some(disc) if disc.console == DiscConsole::Wii => self.wii += 1,
                    _ if ext == "iso" => self.iso += 1,
                    _ => {}
                },
            },
            "sfc" | "smc" => self.snes_roms += 1,
            "nes" => self.nes_roms += 1,
            ext if archives::ARCHIVE_EXTENSIONS.contains(&ext) => {
                let stamp = (found.size, found.modified);
                match archives::console_of(&found.path, stamp, Instant::now() < until).as_deref() {
                    Some("N64") => self.n64_roms += 1,
                    Some("SNES") => self.snes_roms += 1,
                    Some("NES") => self.nes_roms += 1,
                    Some("GameCube") => self.gamecube += 1,
                    Some("Wii") => self.wii += 1,
                    _ => {}
                }
            }
            _ if (0x1000..=N64_ROM_MAX_SIZE).contains(&found.size) => self.n64_roms += 1,
            _ => {}
        }
    }

    fn join(&mut self, other: DumpFolder) {
        self.n64_roms += other.n64_roms;
        self.snes_roms += other.snes_roms;
        self.nes_roms += other.nes_roms;
        self.gamecube += other.gamecube;
        self.wii += other.wii;
        self.wiiu += other.wiiu;
        self.wiiu_locked += other.wiiu_locked;
        self.nup += other.nup;
        self.packages += other.packages;
        self.iso += other.iso;
        self.extracted += other.extracted;
        self.keys |= other.keys;
    }

    fn dumps(&self) -> usize {
        let games =
            self.n64_roms + self.snes_roms + self.nes_roms + self.gamecube + self.wii + self.wiiu + self.wiiu_locked;
        games + self.nup + self.packages + self.iso + self.extracted
    }

    /// Holds something that can only be a dump: an ISO may be anything (a Windows image).
    fn is_sure(&self) -> bool {
        self.dumps() > self.iso || self.keys
    }
}

/// Looks for dumps in the likely folders of every drive.
pub fn discover_folders() -> Vec<DumpFolder> {
    let likely: Vec<String> = crate::scanner::likely_folders(named_for_dumps)
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let roots = distinct_roots(&likely);
    group(&dumps_below(&roots, &DISCOVERY), &roots)
}

/// What is in one folder, the player's choice, as far as the wizard will look. The discs among
/// `known`, the games the library has, are not read again.
pub fn dumps_in(folder: &Path, known: &HashMap<PathBuf, String>) -> DumpFolder {
    let mut all = DumpFolder { path: folder.to_string_lossy().to_string(), ..Default::default() };
    let found = dumps_below(&[folder.to_path_buf()], &WIZARD);
    let until = Instant::now() + OPENING;
    for found in &found {
        all.add(found, known, until);
    }
    archives::keep();
    all
}

/// The folders to offer for these dumps, the fullest first. A dump counts for the first folder
/// above it named for dumps ("ROMS N64", "Switch"), else for the one it lies in.
fn group(found: &[Found], roots: &[PathBuf]) -> Vec<DumpFolder> {
    let mut groups: BTreeMap<PathBuf, DumpFolder> = BTreeMap::new();
    let mut unnamed: BTreeMap<PathBuf, DumpFolder> = BTreeMap::new();
    // The first launch: no library yet
    let known = HashMap::new();
    let until = Instant::now() + OPENING;
    for f in found {
        let Some(root) = roots.iter().find(|r| f.path.starts_with(r)) else {
            continue;
        };
        // An extracted game is a folder of its own
        let above: Vec<&Path> = f
            .path
            .ancestors()
            .skip(usize::from(!f.folder))
            .take_while(|p| p.starts_with(root))
            .collect();
        let named = above.iter().rev().find(|p| {
            p.file_name().is_some_and(|name| named_for_dumps(&name.to_string_lossy()))
        });
        match (named, above.first()) {
            (Some(dir), _) => groups.entry(dir.to_path_buf()).or_default().add(f, &known, until),
            (None, Some(dir)) => unnamed.entry(dir.to_path_buf()).or_default().add(f, &known, until),
            (None, None) => {}
        }
    }

    archives::keep();
    unnamed.retain(|_, dumps| dumps.is_sure());

    let mut siblings: HashMap<PathBuf, usize> = HashMap::new();
    for parent in unnamed.keys().filter_map(|dir| dir.parent()) {
        *siblings.entry(parent.to_path_buf()).or_default() += 1;
    }
    for (dir, dumps) in unnamed {
        let holder = dir
            .parent()
            .filter(|p| siblings.get(*p).is_some_and(|&n| n > MAX_SIBLINGS))
            .filter(|p| roots.iter().any(|r| p.starts_with(r)))
            .map(Path::to_path_buf);
        groups.entry(holder.unwrap_or(dir)).or_default().join(dumps);
    }

    let mut out: Vec<DumpFolder> = crate::scanner::fold_nested(groups, DumpFolder::join)
        .into_iter()
        .filter(|(_, dumps)| dumps.dumps() > 0 || dumps.keys)
        .map(|(path, dumps)| DumpFolder { path: path.to_string_lossy().to_string(), ..dumps })
        .collect();
    out.sort_by(|a, b| b.dumps().cmp(&a.dumps()).then_with(|| a.path.cmp(&b.path)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::test_kit::{exe, native, PROGRAM};

    struct Disk(PathBuf);

    impl Disk {
        /// A folder tree with these files, each the size of a small ROM; a name ending with `\`
        /// is an extracted game.
        fn with(files: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!("mango-setup-{}", uuid::Uuid::new_v4()));
            for file in files {
                let path = root.join(native(file));
                if file.ends_with('\\') {
                    std::fs::create_dir_all(path.join("exefs")).unwrap();
                    std::fs::create_dir_all(path.join("romfs")).unwrap();
                } else {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    let mut data = vec![0u8; 0x1000];
                    if path.file_stem().is_some_and(|stem| stem == "dkb") {
                        data[..PROGRAM.len()].copy_from_slice(PROGRAM);
                    }
                    std::fs::write(&path, data).unwrap();
                }
            }
            Disk(root)
        }

        /// What is offered for the folder `root` of this disk: each folder, relative, and its dumps.
        fn offered(&self, root: &str) -> Vec<(String, DumpFolder)> {
            let roots = [self.0.join(native(root))];
            group(&dumps_below(&roots, &DISCOVERY), &roots)
                .into_iter()
                .map(|f| {
                    let rel = Path::new(&f.path).strip_prefix(&self.0).unwrap();
                    (rel.to_string_lossy().replace('/', "\\"), DumpFolder { path: String::new(), ..f })
                })
                .collect()
        }
    }

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(offered: &[(String, DumpFolder)]) -> Vec<&str> {
        offered.iter().map(|(name, _)| name.as_str()).collect()
    }

    #[test]
    fn a_folder_named_for_dumps_is_offered_whole() {
        let disk = Disk::with(&[
            r"Emulation\ROMS N64\Super Mario 64 (Europe).z64",
            r"Emulation\ROMS N64\F-Zero X (Europe).n64",
            r"Emulation\ROMS N64\prototypes\Dinosaur Planet.v64",
            r"Emulation\Switch 1 et 2\Mario Kart World.nup",
            r"Emulation\Switch 1 et 2\NUPs\Bananza.nup",
            r"Emulation\Switch 1 et 2\Wonder\base.nsp",
            r"Emulation\Switch 1 et 2\Wonder\update.nsz",
            r"Emulation\Switch 1 et 2\Wonder extracted\",
            r"Emulation\Switch 1 et 2\Bananza (dump).iso",
            r"Emulation\Switch 1 et 2\keys\prod.keys",
            r"Emulation\Notes\readme.txt",
        ]);
        let offered = disk.offered("Emulation");
        assert_eq!(names(&offered), [r"Emulation\Switch 1 et 2", r"Emulation\ROMS N64"]);
        assert_eq!(
            offered[0].1,
            DumpFolder { nup: 2, packages: 2, iso: 1, extracted: 1, keys: true, ..Default::default() }
        );
        assert_eq!(offered[1].1, DumpFolder { n64_roms: 3, ..Default::default() });
    }

    #[test]
    fn one_folder_per_game_is_offered_as_the_folder_holding_them() {
        let games = [
            r"Emulation\Zelda\zelda.nsp",
            r"Emulation\Odyssey\odyssey.xci",
            r"Emulation\Pikmin\pikmin.nsp",
        ];
        // A few are offered as they are: the folder holding them may hold much else
        let disk = Disk::with(&games);
        assert_eq!(
            names(&disk.offered("Emulation")),
            [r"Emulation\Odyssey", r"Emulation\Pikmin", r"Emulation\Zelda"]
        );
        let mut many = games.to_vec();
        many.push(r"Emulation\Metroid\metroid.nsp");
        many.push(r"Emulation\ROMs\game.z64");
        let disk = Disk::with(&many);
        let offered = disk.offered("Emulation");
        assert_eq!(names(&offered), ["Emulation"]);
        assert_eq!(offered[0].1, DumpFolder { packages: 4, n64_roms: 1, ..Default::default() });
    }

    #[test]
    fn an_iso_alone_is_not_taken_for_a_dump() {
        let disk = Disk::with(&[r"Games\windows.iso", r"Games\Dumps\Bananza.iso"]);
        assert_eq!(names(&disk.offered("Games")), [r"Games\Dumps"]);
        // Beside dumps, or in a folder the player picked, it counts
        let disk = Disk::with(&[r"Games\Pikmin.nsp", r"Games\Bananza.iso"]);
        assert_eq!(disk.offered("Games")[0].1.iso, 1);
        assert_eq!(dumps_in(&disk.0.join("Games"), &HashMap::new()).iso, 1);
    }

    #[test]
    fn gamecube_and_wii_u_games_are_counted() {
        use crate::dumps::discs::tests::header;
        let disk = Disk::with(&[r"Gamecube\ISOs\windows.iso", r"Gamecube\ISOs\wii.rvz", r"Wii\ISOs\game.wua", r"Wii\ISOs\locked.wux"]);
        let folder = disk.0.join("Gamecube").join("ISOs");
        for name in ["Zelda.iso", "Sunshine.rvz"] {
            std::fs::write(folder.join(name), header("GZ2P01", 0, 0, "Zelda")).unwrap();
        }
        let offered = disk.offered("");
        // Another console's disc is not counted, an unknown image is
        assert_eq!(
            offered,
            [
                (r"Gamecube".to_string(), DumpFolder { gamecube: 2, iso: 1, ..Default::default() }),
                (r"Wii\ISOs".to_string(), DumpFolder { wiiu: 1, wiiu_locked: 1, ..Default::default() }),
            ]
        );
        // A disc the library has is not read again
        std::fs::write(folder.join("Zelda.iso"), b"changed meanwhile").unwrap();
        assert_eq!(
            dumps_in(
                &folder,
                &HashMap::from([(folder.join("Zelda.iso"), "GameCube".to_string())])
            )
            .gamecube,
            2
        );
    }

    #[test]
    fn what_an_installed_game_holds_is_not_offered() {
        let disk = Disk::with(&[
            &format!(r"Games\Donkey Kong Bananza\{}", exe("dkb")),
            r"Games\Donkey Kong Bananza\extracted\",
            r"Games\Donkey Kong Bananza\cache\game.nup",
            r"Games\Ocarina of Time\_Fritchii\_game\game.nup",
            r"Games\Dumps\Donkey Kong Bananza.nup",
        ]);
        let offered = disk.offered("Games");
        assert_eq!(names(&offered), [r"Games\Dumps"]);
        assert_eq!(offered[0].1.nup, 1);
    }

    #[test]
    fn a_folder_the_player_picks_is_looked_into_whole() {
        let disk = Disk::with(&[
            r"My files\a\b\c\d\e\f\deep.nup",
            r"My files\one.z64",
            r"My files\prod.keys",
            r"My files\tiny.z64",
            r"Empty\notes.txt",
        ]);
        // Too small to be a ROM
        std::fs::write(disk.0.join(native(r"My files\tiny.z64")), b"no").unwrap();
        let found = dumps_in(&disk.0.join("My files"), &HashMap::new());
        assert_eq!(found.path, disk.0.join("My files").to_string_lossy());
        assert_eq!((found.nup, found.n64_roms, found.keys), (1, 1, true));
        assert_eq!(dumps_in(&disk.0.join("Empty"), &HashMap::new()).dumps(), 0);
    }

    #[test]
    fn an_archive_is_counted_for_the_console_of_its_game() {
        use crate::dumps::archives::tests::{sevenzipped, zipped};
        use crate::dumps::discs::tests::header;
        let disk = Disk::with(&[r"ROMs\Broken.zip", r"ROMs\Known.zip", r"ROMs\Loose.sfc"]);
        let folder = disk.0.join("ROMs");
        zipped(&folder.join("Mario.zip"), &[("Mario.z64", b"rom")]);
        sevenzipped(&folder.join("Zelda.7z"), &[("Zelda.smc", b"rom"), ("notes.txt", b"hello")], true);
        sevenzipped(&folder.join("Sunshine.7z"), &[("Sunshine.iso", &header("GMSP01", 0, 0, "Sunshine"))], false);
        zipped(&folder.join("Another console.zip"), &[("Game.iso", &[0u8; 0x9000])]);
        zipped(&folder.join("Photos.zip"), &[("a.png", b"png")]);
        // Known to the library, whatever it holds: not opened
        let known = folder.join("Known.zip");
        let stamp = stamp_in(&std::fs::metadata(&known).unwrap());
        archives::learn([(known.to_string_lossy().as_ref(), stamp, "SNES")].into_iter());
        let found = dumps_in(&folder, &HashMap::new());
        assert_eq!((found.n64_roms, found.snes_roms, found.gamecube, found.iso), (1, 3, 1, 0));
    }

    #[test]
    fn a_folder_is_named_for_dumps_by_whole_words() {
        for name in ["ROMs", "roms n64", "SNES", "sfc", "Switch 1 et 2", "Nintendo Switch", "NSP", "my-dumps"] {
            assert!(named_for_dumps(name), "{name}");
        }
        for name in ["Chrome", "Romans", "Emulation", "Games", "Isolation", "snes9x", "switchboard"] {
            assert!(!named_for_dumps(name), "{name}");
        }
    }
}
