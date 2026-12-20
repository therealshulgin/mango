//! The cover kept for each game, and its icon: saved, replaced, taken back, and gone with the game.

use super::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// The games whose cover the player chose by hand since Mango started, by the turn of their last choice. Held while a
/// cover is put in place: a search begun before that choice is late, and leaves theirs (JAQ-01).
static CHOSEN: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
static TURNS: AtomicU64 = AtomicU64::new(0);
/// The games whose cover is being searched for.
static SEARCHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Requests without an answer, in a row, after which a round asks for nothing more: the network is gone.
const SILENCES: usize = 6;

/// A search for the covers of the library's games, which share one network.
#[derive(Default)]
pub struct Round {
    silent: AtomicUsize,
}

/// The search of one game's cover, as old as its start.
pub struct Search {
    game_id: String,
    turn: u64,
    round: Arc<Round>,
    unanswered: AtomicBool,
}

impl Search {
    /// `None` when this game's is being searched for already.
    pub fn begin(game_id: &str, round: &Arc<Round>) -> Option<Self> {
        let turn = TURNS.fetch_add(1, SeqCst);
        held(&SEARCHED).insert(game_id.to_string()).then(|| Search {
            game_id: game_id.to_string(),
            turn,
            round: Arc::clone(round),
            unanswered: AtomicBool::new(false),
        })
    }

    /// True once the player chose a cover for this game by hand since.
    pub fn is_late(&self) -> bool {
        chosen_since(&held(&CHOSEN), &self.game_id, Some(self.turn))
    }

    /// True when a site it asked did not answer: whether it has a cover is not known.
    pub fn is_unanswered(&self) -> bool {
        self.unanswered.load(SeqCst)
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        held(&SEARCHED).remove(&self.game_id);
    }
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn chosen_since(chosen: &BTreeMap<String, u64>, game_id: &str, turn: Option<u64>) -> bool {
    turn.is_some_and(|turn| chosen.get(game_id).is_some_and(|last| *last > turn))
}

/// One client for every cover and every search, so that requests to the same site share their connection.
pub(super) fn client() -> Result<&'static reqwest::Client, String> {
    crate::net::ensure_online()?;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = crate::net::http_client(30)?;
    Ok(CLIENT.get_or_init(|| client))
}

/// Asks a site for something, within `seconds`. A search asks for nothing more once its round had no answer so many
/// times: with the network down, two thousand games took hours to find nothing.
pub(super) async fn ask(
    search: Option<&Search>,
    seconds: u64,
    request: impl FnOnce(&reqwest::Client) -> reqwest::RequestBuilder,
) -> Result<reqwest::Response, String> {
    let answer = if search.is_some_and(|search| search.round.silent.load(SeqCst) >= SILENCES) {
        Err("no answer".to_string())
    } else {
        match client() {
            Ok(client) => request(client).timeout(Duration::from_secs(seconds)).send().await.map_err(|e| e.to_string()),
            Err(e) => Err(e),
        }
    };
    if let Some(search) = search {
        match &answer {
            Ok(_) => search.round.silent.store(0, SeqCst),
            Err(_) => drop(search.round.silent.fetch_add(1, SeqCst)),
        }
        // Too many asked at once, or the site is down: it says nothing of the cover
        if answer.as_ref().map_or(true, |answer| answer.status().is_server_error() || answer.status().as_u16() == 429) {
            search.unanswered.store(true, SeqCst);
        }
    }
    answer
}

/// What a cover's file holds, and its extension. A picture the window shows as it is stays as it came, downloaded
/// or picked on the disk: made a PNG, it was 2 to 5 times heavier, and a WebP of 8 MB passed the limit of what is read
/// back (JAQ-09). Other formats become PNG.
fn cover_contents<'a>(bytes: &'a [u8], img: &DynamicImage) -> Result<(&'static str, Cow<'a, [u8]>), String> {
    match image::guess_format(bytes) {
        Ok(ImageFormat::Png) => Ok(("png", Cow::Borrowed(bytes))),
        Ok(ImageFormat::Jpeg) => Ok(("jpg", Cow::Borrowed(bytes))),
        Ok(ImageFormat::WebP) => Ok(("webp", Cow::Borrowed(bytes))),
        _ => {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, ImageFormat::Png).map_err(|e| format!("IMAGE_ENCODE_FAILED|{}", e))?;
            Ok(("png", Cow::Owned(buf.into_inner())))
        }
    }
}

/// The game a cover's file is for, and what it is named after otherwise: `<game_id>-<millis>.<ext>`, or `<game_id>.png`
/// from the first versions of Mango.
fn games_of(file_name: &str) -> Option<(&str, &str)> {
    let (name, _) = file_name.rsplit_once('.').filter(|(_, ext)| matches!(*ext, "png" | "jpg" | "webp"))?;
    let stamped = name.rsplit_once('-').filter(|(_, stamp)| !stamp.is_empty() && stamp.bytes().all(|b| b.is_ascii_digit()));
    Some((stamped.map_or(name, |(game, _)| game), name))
}

/// True for the names of the covers of this game only: ids sharing a prefix (`cat-totk` / `cat-totk-recomp`) never
/// delete each other's.
pub(super) fn is_cover_file_of(file_name: &str, game_id: &str) -> bool {
    file_name.strip_suffix(".png") == Some(game_id) || games_of(file_name).is_some_and(|(game, name)| game == game_id && game != name)
}

/// The files of `folder`, with their names.
fn files_in(folder: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).filter(|(_, path)| path.is_file())
}

/// Makes the picture the game's cover, with its icon, and only then removes the older ones: a cover whose icon could not
/// be made used to cost the previous one (NET-10). `turn` is the search's it comes from; without one, the player chose it.
fn keep(game_id: &str, bytes: &[u8], img: DynamicImage, turn: Option<u64>) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let (kind, contents) = cover_contents(bytes, &img)?;
    let icon = icon_of(img, true)?;
    adopt([&artwork_dir(), &icons_dir()], game_id, (kind, &contents), &icon, turn)
}

fn adopt([covers, icons]: [&Path; 2], game_id: &str, (kind, contents): (&str, &[u8]), icon: &[u8], turn: Option<u64>) -> Result<(String, String), String> {
    let mut chosen = held(&CHOSEN);
    if chosen_since(&chosen, game_id, turn) {
        // Told to nobody: the search that gets it leaves the game alone
        return Err("a cover was chosen since".into());
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let cover = covers.join(format!("{game_id}-{stamp}.{kind}"));
    crate::config::write_atomic(&cover, contents)?;
    let icon_path = icons.join(format!("{game_id}.ico"));
    if let Err(e) = crate::config::write_atomic(&icon_path, icon) {
        let _ = fs::remove_file(&cover);
        return Err(e);
    }
    for (name, old) in files_in(covers).filter(|(name, path)| *path != cover && is_cover_file_of(name, game_id)) {
        if let Err(e) = fs::remove_file(old) {
            eprintln!("[mango] could not remove old cover {name}: {e}");
        }
    }
    if turn.is_none() {
        chosen.insert(game_id.to_string(), TURNS.fetch_add(1, SeqCst));
    }
    Ok((cover.to_string_lossy().into_owned(), icon_path.to_string_lossy().into_owned()))
}

/// Imports a local image file as the game's cover, which the player chose.
pub fn import_local_artwork(game_id: &str, source_path: &Path) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let (bytes, img) = open_image_with_bytes(source_path)?;
    keep(game_id, &bytes, img, None)
}

/// Downloads an image (public https only, 20 MB max) as the game's cover: the one the player chose, or what `search` found.
pub async fn download_artwork(game_id: &str, url: &str, search: Option<&Search>) -> Result<(String, String), String> {
    ensure_safe_game_id(game_id)?;
    let address = crate::net::validate_public_https_url(url).await;
    if let (Some(search), Err(_)) = (search, &address) {
        // Its name leads nowhere: no network, as often as not
        search.unanswered.store(true, SeqCst);
        search.round.silent.fetch_add(1, SeqCst);
    }
    let address = address?;
    let failed = |e: String| format!("DOWNLOAD_FAILED|{e}");
    let resp = ask(search, 30, |client| client.get(address)).await.map_err(failed)?;
    let resp = resp.error_for_status().map_err(|e| failed(e.to_string()))?;
    let bytes = crate::net::read_body_limited(resp, MAX_IMAGE_BYTES as usize).await?;
    let (game_id, turn) = (game_id.to_string(), search.map(|search| search.turn));
    tokio::task::spawn_blocking(move || {
        let img = decode_image_bytes(&bytes)?;
        keep(&game_id, &bytes, img, turn)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The covers in Mango's cache, the newest of each game. Read once for all of them: the folder was listed again for
/// each game without one, thousands of files each time (JAQ-04).
pub fn saved_covers() -> HashMap<String, PathBuf> {
    let mut newest: HashMap<String, (std::time::SystemTime, PathBuf)> = HashMap::new();
    for (name, path) in files_in(&artwork_dir()) {
        let Some(((game, _), at)) = games_of(&name).zip(fs::metadata(&path).and_then(|meta| meta.modified()).ok()) else {
            continue;
        };
        if newest.get(game).is_none_or(|(last, _)| *last < at) {
            newest.insert(game.to_string(), (at, path));
        }
    }
    newest.into_iter().map(|(game, (_, path))| (game, path)).collect()
}

/// Gives a game back the cover `saved` for it by a search that was cut short, Mango closed midway.
pub fn take_back(search: &Search, saved: &Path) -> Option<(String, String)> {
    let icon = icon_of(open_image_robust(saved).ok()?, true).ok()?;
    let chosen = held(&CHOSEN);
    if chosen_since(&chosen, &search.game_id, Some(search.turn)) {
        return None;
    }
    let icon_path = icons_dir().join(format!("{}.ico", search.game_id));
    crate::config::write_atomic(&icon_path, &icon).ok()?;
    Some((saved.to_string_lossy().into_owned(), icon_path.to_string_lossy().into_owned()))
}

/// Removes the covers and the icons of games gone from the library, or of those whose folder a new one took: it wore the
/// cover of the game before it (JAQ-08).
pub fn forget(games: &HashSet<String>) {
    if games.is_empty() {
        return;
    }
    let covers = files_in(&artwork_dir()).filter(|(name, _)| games.iter().any(|game| is_cover_file_of(name, game)));
    let icons = files_in(&icons_dir()).filter(|(name, _)| name.rsplit_once('.').is_some_and(|(game, _)| games.contains(game)));
    for (name, path) in covers.chain(icons) {
        if let Err(e) = fs::remove_file(path) {
            eprintln!("[mango] {name} stays behind its game: {e}");
        }
    }
}

/// Removes the covers and icons that no game of the library has any more, but for the latest: a search may have been
/// cut short. Returns how many went.
pub fn sweep_orphans(library: &[GameEntry]) -> usize {
    sweep_in([&artwork_dir(), &icons_dir()], library, Duration::from_secs(24 * 3600))
}

fn sweep_in(folders: [&Path; 2], library: &[GameEntry], recent: Duration) -> usize {
    // Nothing is known of a library that is empty: it may have been lost
    if library.is_empty() {
        return 0;
    }
    let ids: HashSet<&str> = library.iter().flat_map(|game| std::iter::once(&game.id).chain(&game.former_ids)).map(String::as_str).collect();
    let shown: HashSet<PathBuf> = library.iter().flat_map(|game| [&game.cover_path, &game.icon_path]).flatten().map(PathBuf::from).collect();
    let old = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|ago| ago > recent));
    let orphans = folders.into_iter().flat_map(files_in).filter(|(name, path)| {
        let games = games_of(name).or_else(|| name.strip_suffix(".ico").map(|game| (game, game)));
        games.is_some_and(|(game, whole)| !ids.contains(game) && !ids.contains(whole)) && !shown.contains(path) && old(path)
    });
    orphans.filter(|(_, path)| fs::remove_file(path).is_ok()).count()
}

/// What was asked of every site for a game, without an answer to show, and when.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Miss {
    asked: String,
    at: i64,
}

/// The covers found nowhere: `data/artwork-misses.json`. They were searched for again at every start (JAQ-04).
pub type Misses = BTreeMap<String, Miss>;

/// How long a cover found nowhere is not searched for again, unless the player asks for it.
const MISS_LASTS: i64 = 7 * 24 * 3600;

fn misses_path() -> PathBuf {
    crate::config::app_data_dir().join("artwork-misses.json")
}

pub fn misses() -> Misses {
    let text = crate::own_files::read(&misses_path()).ok().flatten().unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// What a search for `game` asks for: renamed, or with a key for SteamGridDB, it is another one.
fn asked_for(game: &GameEntry, with_key: bool) -> String {
    format!("{}|{}|{with_key}", game.name, game.platform)
}

pub fn was_missed(misses: &Misses, game: &GameEntry, with_key: bool) -> bool {
    let now = chrono::Utc::now().timestamp();
    misses.get(&game.id).is_some_and(|miss| miss.asked == asked_for(game, with_key) && (0..MISS_LASTS).contains(&(now - miss.at)))
}

/// Notes the covers found nowhere by a search, and forgets those that were `found` since, or long ago.
pub fn note_misses(missed: &[GameEntry], found: &[String], with_key: bool) {
    let (mut misses, now) = (misses(), chrono::Utc::now().timestamp());
    let before = misses.clone();
    misses.retain(|game, miss| !found.contains(game) && (0..MISS_LASTS).contains(&(now - miss.at)));
    misses.extend(missed.iter().map(|game| (game.id.clone(), Miss { asked: asked_for(game, with_key), at: now })));
    if misses != before {
        let text = serde_json::to_string_pretty(&misses).unwrap_or_default();
        if let Err(e) = crate::config::write_atomic(&misses_path(), text.as_bytes()) {
            eprintln!("[mango] covers found nowhere not noted: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("mango-covers-{tag}-{}", uuid::Uuid::new_v4()));
        let (covers, icons) = (root.join("artwork"), root.join("icons"));
        fs::create_dir_all(&covers).unwrap();
        fs::create_dir_all(&icons).unwrap();
        (root, covers, icons)
    }

    #[test]
    fn a_picture_the_window_shows_is_kept_as_it_is() {
        // NET-10, JAQ-09: made a PNG, a photo or a WebP grew past the size its icon was read back from
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x * 4) as u8, (y * 5) as u8, 128])));
        let encoded = |format: ImageFormat| {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, format).unwrap();
            buf.into_inner()
        };
        for (format, kind) in [(ImageFormat::Jpeg, "jpg"), (ImageFormat::Png, "png"), (ImageFormat::WebP, "webp")] {
            let bytes = encoded(format);
            assert_eq!(cover_contents(&bytes, &img).unwrap(), (kind, Cow::Borrowed(bytes.as_slice())));
        }
        let bmp = encoded(ImageFormat::Bmp);
        let (kind, contents) = cover_contents(&bmp, &img).unwrap();
        assert_eq!((kind, image::guess_format(&contents).ok()), ("png", Some(ImageFormat::Png)));
    }

    #[test]
    fn covers_are_recognised_in_every_kept_format() {
        assert!(is_cover_file_of("n64-a03cf036bcc1c5d2-1765371234567.jpg", "n64-a03cf036bcc1c5d2"));
        assert!(is_cover_file_of("game-1-1765371234567.png", "game-1"));
        assert!(is_cover_file_of("game-1-1765371234567.webp", "game-1"));
        assert!(is_cover_file_of("game-1.png", "game-1"));
        assert!(!is_cover_file_of("game-1-recomp-1765371234567.png", "game-1"));
        assert!(!is_cover_file_of("game-1-1765371234567.gif", "game-1"));
        assert!(!is_cover_file_of("game-1-.png", "game-1"));
    }

    #[test]
    fn the_previous_cover_stays_until_the_new_one_has_its_icon() {
        let (root, covers, icons) = folders("previous");
        let file = |name: &str| {
            fs::write(covers.join(name), b"png").unwrap();
            covers.join(name)
        };
        let (previous, other_game) = (file("game-ab12-1000.png"), file("game-ab12-cd-1000.png"));
        // Its icon cannot be written: the one there before stays, and the new one leaves nothing behind
        assert!(adopt([&covers, &root.join("none").join("\0")], "game-ab12", ("png", b"new"), b"icon", None).is_err());
        assert_eq!(files_in(&covers).count(), 2);
        let (cover, icon) = adopt([&covers, &icons], "game-ab12", ("jpg", b"new"), b"icon", None).unwrap();
        assert!(cover.ends_with(".jpg") && fs::read(icon).unwrap() == b"icon");
        assert!(Path::new(&cover).is_file() && !previous.is_file() && other_game.is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cover_chosen_by_hand_is_not_replaced_by_a_search_begun_before() {
        // JAQ-01: the search ended after the player's choice, put its own cover there, and the file of theirs was gone
        let (root, covers, icons) = folders("race");
        let (round, game) = (Arc::new(Round::default()), format!("game-{}", uuid::Uuid::new_v4()));
        let search = Search::begin(&game, &round).unwrap();
        assert!(Search::begin(&game, &round).is_none(), "one search at a time for a game");
        let (mine, _) = adopt([&covers, &icons], &game, ("png", b"mine"), b"i", None).unwrap();
        assert!(search.is_late());
        assert_eq!(adopt([&covers, &icons], &game, ("png", b"found"), b"i", Some(search.turn)), Err("a cover was chosen since".into()));
        assert_eq!(fs::read(&mine).unwrap(), b"mine");
        drop(search);
        // Asked for again since: the player wants what it finds
        let again = Search::begin(&game, &round).unwrap();
        let (found, _) = adopt([&covers, &icons], &game, ("png", b"found"), b"i", Some(again.turn)).unwrap();
        assert!(!again.is_late() && Path::new(&found).is_file() && !Path::new(&mine).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    fn game(id: &str) -> GameEntry {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "Game", "platform": "Switch", "adapter": "manual", "install_dir": "", "data_dir": "", "exe_path": "",
            "launch_args": [], "launch_env": {}, "accent_color": "#E60012", "playtime_seconds": 0, "settings_schema": [],
            "prepare_args": [], "manual": false, "hidden": false,
        }))
        .unwrap()
    }

    #[test]
    fn only_the_covers_of_no_game_are_swept() {
        let (root, covers, icons) = folders("orphans");
        for name in ["game-1-1000.png", "gone-1-1000.png", "gone-2.png", "cat-foo-2.png", "old-1000.jpg", "shown-1000.webp", "notes.txt"] {
            fs::write(covers.join(name), b"x").unwrap();
        }
        for name in ["game-1.ico", "gone-1.ico"] {
            fs::write(icons.join(name), b"x").unwrap();
        }
        let mut renamed = game("new");
        renamed.former_ids = vec!["old".into()];
        renamed.cover_path = Some(covers.join("shown-1000.webp").to_string_lossy().into_owned());
        let library = [game("game-1"), game("cat-foo-2"), renamed];
        assert_eq!(sweep_in([&covers, &icons], &library, Duration::from_secs(60)), 0, "those of a moment ago stay");
        assert_eq!(sweep_in([&covers, &icons], &[], Duration::ZERO), 0, "a library that was lost says nothing");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(sweep_in([&covers, &icons], &library, Duration::ZERO), 3);
        let mut left: Vec<String> = files_in(&covers).chain(files_in(&icons)).map(|(name, _)| name).collect();
        left.sort();
        assert_eq!(left, ["cat-foo-2.png", "game-1-1000.png", "game-1.ico", "notes.txt", "old-1000.jpg", "shown-1000.webp"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_cover_found_nowhere_is_not_searched_for_at_each_start() {
        let (here, now) = (game("game-1"), chrono::Utc::now().timestamp());
        let miss = |at: i64| Misses::from([("game-1".to_string(), Miss { asked: asked_for(&here, false), at })]);
        assert!(was_missed(&miss(now - 3600), &here, false));
        assert!(!was_missed(&miss(now - 3600), &here, true), "SteamGridDB has not been asked");
        assert!(!was_missed(&miss(now - MISS_LASTS), &here, false) && !was_missed(&miss(now + 3600), &here, false));
        let renamed = GameEntry { name: "Other".into(), ..here.clone() };
        assert!(!was_missed(&miss(now - 3600), &renamed, false));
    }
}
