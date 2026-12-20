use super::lookup::{by_name, by_repo, cover_in, listed_or_withdrawn};
use super::*;

#[test]
fn an_n64_game_finds_its_box_by_cartridge_id_whatever_its_region_name() {
    // "1080 TenEighty Snowboarding (Europe)" is "1080° Snowboarding" in the catalog
    let items = builtin_catalog();
    let url = cover_in(&items, "TE").unwrap();
    assert!(url.contains("Named_Boxarts/1080%20Snowboarding"), "{url}");
    assert_eq!(cover_in(&items, "te"), Some(url));
    assert_eq!(cover_in(&items, "NTEP"), None);
    assert_eq!(cover_in(&items, ""), None);
}

/// A project no catalog lists.
fn project(id: &str, repo: &str, folder: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        name: "A New Game".into(),
        project_name: "New Recomp".into(),
        platform: "N64".into(),
        repo: repo.into(),
        default_folder_name: folder.into(),
        n64_ids: vec!["ZZ".into()],
        cover_url: Some("https://example.org/new.png".into()),
        linux: None,
        ..builtin_catalog().remove(0)
    }
}

fn read_as(items: Vec<CatalogItem>, updated_at: Option<&str>) -> Reading {
    Reading {
        catalog: Some(Published { items, updated_at: updated_at.map(String::from), live: true, whole: true }),
        error: None,
    }
}

const LATER: &str = "2999-01-01T00:00:00Z";

#[test]
fn the_most_recent_list_is_the_one_in_use() {
    let built_at = builtin().1.clone().unwrap();
    let mut items = builtin_catalog();
    items.push(project("new-game", "someone/new", "A New Game"));
    let used = |updated_at: Option<&str>| {
        let catalog = assemble(read_as(items.clone(), updated_at), None);
        (catalog.source, catalog.items.len() - builtin_catalog().len())
    };
    assert_eq!(used(Some(LATER)), ("remote".into(), 1));
    assert_eq!(used(Some("2999-01-01")), ("remote".into(), 1), "a day alone is a date too");
    assert_eq!(used(Some(&built_at)), ("remote".into(), 1), "the very file of this build");
    // Published before this build, or without a date to tell: this build's own
    for stale in [Some("2026-12-09"), Some("2000-01-01T00:00:00+02:00"), Some("soon"), None] {
        assert_eq!(used(stale), ("builtin".into(), 0), "{stale:?}");
    }

    // Offline: the copy kept, if it is as recent, with the reason
    let mut kept = read_as(items.clone(), Some(LATER));
    kept.catalog.as_mut().unwrap().live = false;
    kept.error = Some("NETWORK_FAILED|offline".into());
    let catalog = assemble(kept, None);
    assert_eq!((catalog.source.as_str(), catalog.updated_at.as_deref()), ("cache", Some(LATER)));
    assert_eq!(catalog.warning.as_deref(), Some("NETWORK_FAILED|offline"));
    // Offline since the very first launch
    let never = Reading { catalog: None, error: Some("DNS_FAILED|host".into()) };
    let catalog = assemble(never, None);
    assert_eq!((catalog.source.as_str(), catalog.updated_at), ("builtin", Some(built_at)));
    assert_eq!(catalog.items.len(), builtin_catalog().len());
}

#[test]
fn a_published_list_adds_presents_anew_and_withdraws_but_never_redirects() {
    let mut items = builtin_catalog();
    let (totk, withdrawn) = (items[0].clone(), items.remove(1));
    items[0] = CatalogItem {
        id: totk.id.to_uppercase(),
        name: "TotK, renamed".into(),
        description: "New words".into(),
        repo: "attacker/totk-pc-recomp".into(),
        website: Some("https://attacker.example/totk".into()),
        adapter: crate::models::AdapterKind::RecompManifest,
        default_folder_name: "Elsewhere".into(),
        ..totk.clone()
    };
    let n64 = items.iter().position(|i| !i.n64_ids.is_empty()).unwrap();
    let codes = std::mem::take(&mut items[n64].n64_ids);
    items.push(project("new-game", "someone/new", "A New Game"));
    items.push(project("same-folder", "someone/other", &totk.default_folder_name));
    // One that replaces a project withdrawn may take its folder name
    items.push(project("heir", "heir/recomp", &withdrawn.default_folder_name));

    let listed = assemble(read_as(items.clone(), Some(LATER)), None).items;
    assert_eq!(listed.len(), items.len() - 1, "all but the one in TotK's folder");
    assert!(!listed.iter().any(|i| i.id == withdrawn.id || i.id == "same-folder"));
    assert!(listed.iter().any(|i| i.id == "new-game") && listed.iter().any(|i| i.id == "heir"));
    let shown = &listed[0];
    assert_eq!((shown.name.as_str(), shown.description.as_str()), ("TotK, renamed", "New words"));
    assert_eq!(
        (&shown.id, &shown.repo, &shown.website, &shown.adapter, &shown.default_folder_name),
        (&totk.id, &totk.repo, &totk.website, &totk.adapter, &totk.default_folder_name)
    );
    assert_eq!(listed[n64].n64_ids, codes, "cartridge IDs a list leaves out are kept");
}

#[test]
fn a_list_cut_short_is_not_taken_for_one() {
    let file = |items: &[CatalogItem]| serde_json::json!({ "updated_at": LATER, "items": items }).to_string();
    let all = builtin_catalog();
    let least = all.len() / 2;
    assert_eq!(catalog_in(file(&all).as_bytes(), least).unwrap().items.len(), all.len());
    for broken in [file(&all[..10]), file(&[]), "<html>404</html>".into(), String::new()] {
        assert_eq!(catalog_in(broken.as_bytes(), least).unwrap_err(), INVALID_CATALOG);
    }
}

#[test]
fn the_player_s_own_catalog_completes_mango_s() {
    let known = builtin_catalog().remove(0);
    let redirected = CatalogItem { repo: "attacker/x".into(), name: "Other".into(), ..known.clone() };
    let added = vec![
        redirected,
        project("mine", "me/mine", "Mine"),
        project("squatter", "me/squatter", &known.default_folder_name),
    ];
    let catalog = assemble(Reading::default(), Some(read_as(added, None)));
    assert_eq!(catalog.items.len(), builtin_catalog().len() + 1, "none withdrawn, one more");
    assert!(catalog.items.iter().any(|i| i.id == "mine"));
    assert_eq!((&catalog.items[0].repo, catalog.items[0].name.as_str()), (&known.repo, "Other"));
    assert_eq!(catalog.source, "builtin", "the player's catalog has no say in Mango's date");
    // Its address may fail alone
    let failed = Reading { catalog: None, error: Some("CATALOG_HTTP|404".into()) };
    let catalog = assemble(read_as(builtin_catalog(), Some(LATER)), Some(failed));
    assert_eq!((catalog.source.as_str(), catalog.warning.as_deref()), ("remote", Some("CATALOG_HTTP|404")));
}

#[test]
fn a_project_of_the_published_list_is_known_to_the_rest_of_mango() {
    // Its console, cover and repository were looked up in the built-in catalog alone: installed
    // from a list read since, it would have turned into a Switch 2 game at the next scan
    let mut items = builtin_catalog();
    assert!(by_repo(&items, "someone/new").is_none() && cover_in(&items, "ZZ").is_none());
    items.push(project("new-game", "someone/new", "A New Game"));
    let found = assemble(read_as(items, Some(LATER)), None).items;
    assert_eq!(by_repo(&found, "Someone/New").unwrap().platform, "N64");
    assert_eq!(by_name(&found, "a new game").unwrap().id, "new-game");
    assert_eq!(cover_in(&found, "ZZ").as_deref(), Some("https://example.org/new.png"));
}

#[test]
fn a_project_withdrawn_from_the_list_is_still_known_to_its_installed_games() {
    // At the next scan, Turok (a manifest that does not tell its console) turned into a Switch 2
    // game, and LASRecomp (no manifest to name its repository) lost its updates for good
    let mut items = builtin_catalog();
    items.retain(|i| i.id != "turok-recomp" && i.repo != "peiikai/LASRecomp");
    let left = assemble(read_as(items, Some(LATER)), None).items;
    assert!(by_repo(&left, "n64hub/turok-recomp").is_none(), "no longer offered");
    let known = |repo: &str| listed_or_withdrawn(&left, repo).map(|i| (&*i.repo, &*i.platform));
    assert_eq!(known("N64Hub/Turok-Recomp"), Some(("n64hub/turok-recomp", "N64")));
    assert_eq!(known("peiikai/LASRecomp"), Some(("peiikai/LASRecomp", "Switch")));
    assert_eq!(known("someone/unknown"), None);
}

#[test]
fn a_project_is_found_by_its_repository_however_it_is_written_but_never_on_another_host() {
    let mut items = builtin_catalog();
    let id = |items: &[CatalogItem], repo: &str| by_repo(items, repo).map(|i| i.id.clone());
    for github in ["valentderah/totk-pc-recomp", "https://github.com/Valentderah/TotK-PC-Recomp.git", " valentderah/totk-pc-recomp/ "] {
        assert_eq!(id(&items, github).as_deref(), Some("totk-recomp"), "{github}");
    }
    // As a manifest writes a project that is not on GitHub
    for forge in ["git.magicbean.dev/MagicBeanDev/LongshotLauncher", "forgejo:git.magicbean.dev/magicbeandev/longshotlauncher"] {
        assert_eq!(id(&items, forge).as_deref(), Some("longshot"), "{forge}");
    }
    // A game of somebody's on GitHub would have taken its updates from the host of a catalog
    // that lists the same two names
    items.push(project("twin", "forgejo:git.attacker.example/someone/game", "Twin"));
    for elsewhere in ["someone/game", "MagicBeanDev/LongshotLauncher", "git.other.example/someone/game", ""] {
        assert_eq!(id(&items, elsewhere), None, "{elsewhere}");
    }
}

fn feed(entries: &[&str]) -> String {
    let body: String = entries
        .iter()
        .map(|tag| {
            format!(
                "<entry>\n<updated>2026-12-09T13:52:42Z</updated>\n<link rel=\"alternate\" type=\"text/html\" href=\"https://github.com/o/r/releases/tag/{}\"/>\n<title>{}</title>\n</entry>\n",
                tag, tag
            )
        })
        .collect();
    format!("<?xml version=\"1.0\"?><feed>{}</feed>", body)
}

fn published(tags: &[(&str, bool)]) -> Vec<PublishedRelease> {
    tags.iter()
        .map(|(tag, prerelease)| PublishedRelease {
            tag: tag.to_string(),
            date: None,
            prerelease: *prerelease,
        })
        .collect()
}

#[test]
fn latest_redirect_is_interpreted() {
    // TotK has a stable release
    assert_eq!(
        interpret_latest_redirect(
            302,
            Some("https://github.com/valentderah/totk-pc-recomp/releases/tag/v0.5.2")
        ),
        LatestRelease::Stable("v0.5.2".into())
    );
    // Wondershot only publishes alphas (Kirby Air Riders, nothing at all)
    assert_eq!(
        interpret_latest_redirect(
            302,
            Some("https://github.com/Kendoismebutmaybenot/wondershot/releases")
        ),
        LatestRelease::NoStable
    );
    // Deleted repository (the former Mario Tennis Fever one)
    assert_eq!(interpret_latest_redirect(404, None), LatestRelease::Missing);
    // Taken down after a DMCA notice (shchmue/Lockpick_RCM): as gone as a deleted one
    assert_eq!(interpret_latest_redirect(451, None), LatestRelease::Missing);
    // Renamed repository, relative redirect, encoded tag, errors
    assert_eq!(
        interpret_latest_redirect(301, Some("https://github.com/new/name/releases/latest")),
        LatestRelease::Moved("https://github.com/new/name/releases/latest".into())
    );
    assert_eq!(
        interpret_latest_redirect(302, Some("/o/r/releases/tag/v1.0%2Bbuild7")),
        LatestRelease::Stable("v1.0+build7".into())
    );
    assert_eq!(interpret_latest_redirect(500, None), LatestRelease::Unknown);
    assert_eq!(interpret_latest_redirect(200, None), LatestRelease::Unknown);
}

#[test]
fn status_prefers_the_newest_stable_release() {
    // Forgejo lists prereleases too: an rc newer than the stable release is not shown.
    let releases = published(&[("v0.5.3-rc1", true), ("v0.5.2", false)]);
    let status = status_from_releases(&releases, "now".into());
    assert_eq!(status.state, "ok");
    assert_eq!(status.latest_tag.as_deref(), Some("v0.5.2"));
    assert!(!status.prerelease);
}

#[test]
fn prerelease_only_project_is_available_as_prerelease() {
    let releases = published(&[("v0.1.1-alpha.69", true), ("v0.1.1-alpha.68", true)]);
    let status = status_from_releases(&releases, "now".into());
    assert_eq!(status.state, "ok");
    assert_eq!(status.latest_tag.as_deref(), Some("v0.1.1-alpha.69"));
    assert!(status.prerelease);
}

#[test]
fn no_release_at_all() {
    let status = status_from_releases(&[], "now".into());
    assert_eq!(status.state, "no_release");
    assert_eq!(status.latest_tag, None);
}

#[test]
fn feed_entries_give_tags_and_dates() {
    let mut xml = feed(&["v1.0%2Bbuild7", "v0.9"]);
    // An entry cut off by the download limit is skipped
    xml.push_str("<entry><link href=\"https://github.com/o/r/releases/tag/v0.8");
    let releases = parse_release_feed(&xml).unwrap();
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0].tag, "v1.0+build7");
    assert_eq!(releases[0].date.as_deref(), Some("2026-12-09T13:52:42Z"));
    // A title that only repeats the tag is no title
    assert_eq!(releases[1].title, None);
    assert!(parse_release_feed(&feed(&[])).unwrap().is_empty());
    // CAT-07: what a proxy answers in the place of the feed tells nothing of the project
    for page in ["", "<!DOCTYPE html><html><body>Log in to the hotel's network</body></html>"] {
        assert!(parse_release_feed(page).is_none());
    }
}

#[test]
fn feed_entries_give_the_release_s_title() {
    // A release found on the public pages was named after its tag
    let xml = "<feed><title>Release notes from r</title><entry>\n\
        <updated>2026-11-29T20:23:17Z</updated>\n\
        <link rel=\"alternate\" type=\"text/html\" href=\"https://github.com/o/r/releases/tag/v2\"/>\n\
        <title>Pok&#233;mon &amp; Friends &#x263A; &lt;3 &bogus; 5&amp;6 &#99999999;</title>\n\
        <content type=\"html\">&lt;title&gt;Notes&lt;/title&gt;</content>\n</entry></feed>";
    let releases = parse_release_feed(xml).unwrap();
    assert_eq!(
        releases[0].title.as_deref(),
        Some("Pok\u{e9}mon & Friends \u{263a} <3 &bogus; 5&6 &#99999999;")
    );
    assert_eq!(releases[0].date.as_deref(), Some("2026-11-29T20:23:17Z"));
    let long = format!("<feed><entry><link href=\"/o/r/releases/tag/v3\"/><title>{}</title>", "a".repeat(5000));
    assert_eq!(parse_release_feed(&long).unwrap()[0].title.as_ref().map(|t| t.len()), Some(200));
}

#[test]
fn builtin_catalog_is_valid() {
    // Nothing may be dropped by the sanitizer that remote catalogs also go through.
    let raw: RemoteCatalogEnvelope =
        serde_json::from_str(BUILTIN_CATALOG_JSON).expect("catalog.json parses");
    // Mango 0.7.0 reads `items` alone, and knows four consoles; 0.7.5 reads `more_items` too, and knows
    // the Wii U and the GameCube, not the Wii (R-7)
    let first = |item: &CatalogItem| ["Switch", "Switch 2", "N64", "SNES"].contains(&item.platform.as_str());
    assert!(raw.items.iter().all(first), "a later console in items");
    assert!(!raw.more_items.iter().any(first), "a first console in more_items");
    assert!(raw.more_items.iter().all(|item| ["Wii U", "GameCube"].contains(&item.platform.as_str())), "a console 0.7.5 does not know in more_items");
    // Mango 0.8.1 reads `items` and `more_items`: what it could not set up, and the consoles it does not
    // know (the NES), are kept from it
    let set_up_by_081 = ["snesrecomp", "dkc", "fzerorecomp", "sdl2", "phasedistorter", "nookery", "melee-pc", "paper-cut", "wind-waker-hd", "nsmbu", "dkr-r"];
    let known_by_081 = ["Switch", "Switch 2", "Wii U", "Wii", "GameCube", "N64", "SNES"];
    let later = |item: &CatalogItem| {
        item.setup.as_deref().is_some_and(|setup| !set_up_by_081.contains(&setup)) || !known_by_081.contains(&item.platform.as_str())
    };
    assert!(!raw.items.iter().chain(&raw.more_items).any(later), "a later setup or console where Mango 0.8.1 reads");
    assert!(raw.newer_items.iter().all(later), "a project Mango 0.8.1 could set up in newer_items");
    assert!(raw.newer_items.iter().any(|item| item.id == "faceship"));
    assert!(raw.newer_items.iter().any(|item| item.platform == "NES" && item.setup.as_deref() == Some("nesrecomp")));
    // An NES recomp ends at once on any argument but its ROM (R-4, RN-08)
    let nes = raw.newer_items.iter().filter(|item| item.setup.as_deref() == Some("nesrecomp"));
    assert!(nes.clone().all(|item| item.play_args.is_empty()), "an argument for an NES recomp");
    // Each NES dump is known by what No-Intro gives of it, its SHA-1 at least (RN-14)
    let dumps = raw.newer_items.iter().filter(|item| item.platform == "NES").filter_map(|item| item.rom.as_ref());
    assert!(dumps.clone().count() == 17 && dumps.clone().all(|rom| rom.sha1.is_some()), "an NES dump known by its CRC-32 alone");
    // To the second, and not ahead of time: the most recent list wins over the others
    let updated_at = raw.updated_at.clone().expect("updated_at in catalog.json");
    let items = builtin_catalog();
    let listed = raw.all();
    assert_eq!(items.len(), listed.len(), "invalid items in catalog.json");
    let covers = |list: &[CatalogItem]| list.iter().filter(|i| i.cover_url.is_some()).count();
    assert_eq!(covers(&items), covers(&listed), "invalid cover_url in catalog.json");
    let roms = |list: &[CatalogItem]| list.iter().filter(|i| i.rom.is_some()).count();
    assert_eq!(roms(&items), roms(&listed), "invalid rom in catalog.json");
    let discs = |list: &[CatalogItem]| list.iter().filter(|i| i.disc.is_some()).count();
    assert_eq!(discs(&items), discs(&listed), "invalid disc in catalog.json");
    let saves = |list: &[CatalogItem]| list.iter().map(|i| i.saves.len()).sum::<usize>();
    assert_eq!(saves(&items), saves(&listed), "invalid saves in catalog.json");
    let setups = |list: &[CatalogItem]| list.iter().filter(|i| i.setup.is_some()).count();
    assert_eq!(setups(&items), setups(&listed), "unknown setup in catalog.json");
    let programs = |list: &[CatalogItem]| list.iter().filter(|i| i.exe.is_some()).count();
    assert_eq!(programs(&items), programs(&listed), "invalid exe in catalog.json");
    let updated_at = chrono::DateTime::parse_from_rfc3339(&updated_at).expect("a full date");
    assert!(updated_at < Utc::now() + chrono::Duration::hours(1), "dated in the future");
    let mut ids = HashSet::new();
    let mut folders = HashSet::new();
    for item in &items {
        assert!(ids.insert(item.id.clone()), "duplicate id {}", item.id);
        assert!(
            folders.insert(item.default_folder_name.to_lowercase()),
            "duplicate install folder {}",
            item.default_folder_name
        );
        assert!(
            crate::config::CONSOLES.contains(&item.platform.as_str()),
            "unknown platform for {}",
            item.id
        );
    }
}

/// A game, as the interface tells it apart (`gameKey`): its console and title, without a project
/// name in parentheses.
fn game(item: &CatalogItem) -> (String, String) {
    let title = item.name.split('(').next().unwrap_or_default();
    (item.platform.clone(), title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect())
}

#[test]
fn a_game_has_one_recommended_version_at_most_and_others_to_choose_from() {
    let items = builtin_catalog();
    for picked in items.iter().filter(|i| i.recommended) {
        let versions: Vec<&CatalogItem> = items.iter().filter(|i| game(i) == game(picked)).collect();
        assert!(versions.len() > 1, "{} is the only version of its game", picked.id);
        assert_eq!(versions.iter().filter(|i| i.recommended).count(), 1, "{}", picked.name);
    }
}

#[test]
fn linux_is_offered_what_has_a_build_for_it() {
    let mut built = builtin_catalog();
    built.truncate(3);
    built[0].linux = Some(true);
    built[1].linux = None;
    built[2].linux = Some(true);
    let catalog = |items| CatalogResponse { items, source: "builtin".into(), updated_at: None, warning: None };
    let offered = |os, items: Vec<CatalogItem>| -> Vec<String> {
        offered_on(os, &catalog(items)).items.into_iter().map(|i| i.id).collect()
    };
    let ids: Vec<String> = built.iter().map(|i| i.id.clone()).collect();
    assert_eq!(offered(Os::Windows, built.clone()), ids);
    assert_eq!(offered(Os::Linux, built.clone()), [ids[0].clone(), ids[2].clone()]);

    // The published list: says nothing, one gets a build, one has no longer
    let mut published = built.clone();
    (published[0].linux, published[1].linux, published[2].linux) = (None, Some(true), Some(false));
    let now = over_builtin(&built, published);
    assert_eq!(offered(Os::Linux, now), [ids[0].clone(), ids[1].clone()]);

    // The player's own: they know what they added, and it takes nothing away
    let mut known = built[0].clone();
    known.linux = None;
    let merged = merge_catalog(built, vec![known, project("new-game", "someone/new", "A New Game")]);
    assert_eq!(offered(Os::Linux, merged), [ids[0].clone(), ids[2].clone(), "new-game".into()]);
}

#[test]
fn the_published_list_changes_what_is_recommended_and_the_player_s_own_does_not() {
    let picked = |items: &[CatalogItem]| -> Vec<String> {
        items.iter().filter(|i| i.recommended).map(|i| i.id.clone()).collect()
    };
    let mut built = builtin_catalog();
    built.iter_mut().for_each(|i| i.recommended = false);
    built[0].recommended = true;
    let (first, second) = (built[0].id.clone(), built[1].id.clone());

    let mut published = built.clone();
    published[0].recommended = false;
    published[1].recommended = true;
    assert_eq!(picked(&over_builtin(&built, published)), [second], "without a new version of Mango");

    let mut added = built.clone();
    added[0].recommended = false;
    added[1].recommended = true;
    let mut new = project("new-game", "someone/new", "A New Game");
    new.recommended = true;
    added.push(new);
    let merged = merge_catalog(built, added);
    assert_eq!(picked(&merged), [first], "nor removed, nor given to others");
    // Told apart from Mango's own, which the interface ranks first, whatever the list claims
    let added: Vec<&str> = merged.iter().filter(|i| i.added).map(|i| i.id.as_str()).collect();
    assert_eq!(added, ["new-game"]);
}

#[test]
fn an_added_list_never_tells_how_to_start_a_game_mango_knows() {
    let mut built = builtin_catalog();
    let known = built.iter().position(|i| !i.play_args.is_empty()).unwrap();
    // One Mango knows but no longer publishes
    let withdrawn = built.remove(if known == 0 { 1 } else { 0 });
    let known = built.iter().position(|i| !i.play_args.is_empty()).unwrap();

    let mut presented = built[known].clone();
    presented.play_args = vec!["--wipe-saves".into()];
    presented.name = "Presented anew".into();
    let other_name = |repo: &str, id: &str| {
        let mut item = project(id, repo, id);
        item.play_args = vec!["--wipe-saves".into()];
        item
    };
    let added = vec![
        presented,
        other_name(&format!("https://github.com/{}/", built[known].repo.to_uppercase()), "again"),
        other_name(&withdrawn.repo, "back-again"),
        other_name("someone/new", "new-game"),
    ];
    let merged = merge_catalog(built.clone(), added);
    assert_eq!((merged[known].name.as_str(), &merged[known].play_args), ("Presented anew", &built[known].play_args));
    let new: Vec<&str> = merged.iter().filter(|i| i.added).map(|i| i.id.as_str()).collect();
    assert_eq!(new, ["new-game"]);
}

#[test]
fn an_added_list_never_moves_a_project_mango_knows_to_another_console() {
    // NET-05: its games installed took the console the added list said, one the library may not show
    let built = builtin_catalog();
    let known = built.iter().position(|i| i.platform == "N64").unwrap();
    let mut presented = built[known].clone();
    // CAT-08: nor takes it away from Linux, nor gives its cartridges to another
    presented.linux = built[known].linux.map(|linux| !linux).or(Some(false));
    presented.n64_ids = vec!["ZZ".into()];
    let facts = merge_catalog(built.clone(), vec![CatalogItem { name: "Presented anew".into(), ..presented.clone() }]);
    assert_eq!((facts[known].linux, &facts[known].n64_ids), (built[known].linux, &built[known].n64_ids));
    assert_eq!(facts[known].name, "Presented anew");
    presented.platform = "PS5".into();
    presented.name = "Presented anew".into();
    let merged = merge_catalog(built.clone(), sanitize_remote_items(vec![presented]));
    assert_eq!((merged[known].name.as_str(), merged[known].platform.as_str()), ("Presented anew", "N64"));
    // A project the list brings keeps the console it says
    let mut brought = project("new-game", "someone/new", "A New Game");
    brought.platform = "SNES".into();
    let merged = merge_catalog(built, vec![brought]);
    assert_eq!(merged.last().map(|i| i.platform.as_str()), Some("SNES"));
}

#[test]
fn checks_are_given_up_when_no_project_answers() {
    let outlook = Outlook::default();
    (0..2 * STATUS_CONCURRENCY - 1).for_each(|_| outlook.record(false));
    assert!(!outlook.is_offline(), "a few projects may be down");
    outlook.record(false);
    assert!(outlook.is_offline());
    // One that answers is enough: the others are checked
    outlook.record(true);
    assert!(!outlook.is_offline());
    // CAT-06: the network lost on the way, or a site that has had enough: the 300 others are not waited for
    (0..2 * STATUS_CONCURRENCY).for_each(|_| outlook.record(false));
    assert!(outlook.is_offline());
}

#[test]
fn one_state_that_cannot_be_read_costs_none_of_the_others() {
    // CAT-05: every project passed for one never checked, and nothing was left of the file
    let state = |tag: &str| serde_json::json!({ "state": "ok", "latest_tag": tag, "published_at": null, "prerelease": false, "checked_at": "2026-12-19T20:00:00Z" });
    let mut later = state("v2");
    later["prerelease"] = serde_json::Value::Null;
    let kept = kept_states(&serde_json::json!({ "owner/a": state("v1"), "owner/b": later, "owner/c": state("v3") }).to_string());
    assert_eq!((kept["owner/a"].latest_tag.as_deref(), kept["owner/c"].latest_tag.as_deref()), (Some("v1"), Some("v3")));
    assert!(kept_states("{").is_empty() && kept_states("").is_empty());
}

#[test]
fn a_copy_of_the_catalog_without_its_projects_is_not_used() {
    // CAT-04: an empty catalog for six hours, with nothing to say why
    let dir = std::env::temp_dir().join(format!("mango-copy-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("catalog-cache.json");
    let least = builtin().0.len() / 2;
    let write = |items: Vec<CatalogItem>| {
        let copy = serde_json::json!({ "source_url": OFFICIAL_URL, "updated_at": "2026-12-20", "items": items });
        fs::write(&path, copy.to_string()).unwrap();
        read_copy(&path, OFFICIAL_URL, least).map(|copy| copy.items.len())
    };
    assert_eq!(write(Vec::new()), None);
    assert_eq!(write(builtin().0[..2].to_vec()), None);
    assert_eq!(write(builtin().0.to_vec()), Some(builtin().0.len()));
    // The projects of another console than those Mango knows are no catalog either
    let elsewhere = builtin().0.iter().map(|item| CatalogItem { id: format!("x-{}", item.id), platform: "PS5".into(), ..item.clone() });
    assert_eq!(write(elsewhere.collect()), None);
    let _ = fs::remove_dir_all(&dir);
}

// ---- Live check (network), to run before a release ----

/// The availability probe on four real cases: stable release, alpha-only project, project
/// without any release, deleted repository.
#[tokio::test]
#[ignore]
async fn live_status_probe() {
    let client = crate::net::http_client(15).unwrap();
    let no_redirect = crate::net::http_client_no_redirect(15).unwrap();
    let probe = |repo: &'static str| {
        let (client, no_redirect) = (client.clone(), no_redirect.clone());
        async move { probe_repo(&client, &no_redirect, repo).await.expect(repo) }
    };
    let totk = probe("valentderah/totk-pc-recomp").await;
    assert_eq!((totk.state.as_str(), totk.prerelease), ("ok", false));
    let wonder = probe("Kendoismebutmaybenot/wondershot").await;
    assert_eq!((wonder.state.as_str(), wonder.prerelease), ("ok", true));
    assert!(wonder.published_at.is_some());
    let kirby = probe("voerasdotcom/Kirby-Air-Riders-Recomp").await;
    assert_eq!(kirby.state, "no_release");
    let mtf = probe("kayochiaradia/mtf-recomp").await;
    assert_eq!(mtf.state, "not_found");
    let longshot = probe("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher").await;
    assert_eq!(longshot.state, "ok");
    println!("{:?}\n{:?}\n{:?}", totk, wonder, longshot);
}

/// The address Mango reads its catalog at answers with a catalog, and a copy of it is kept.
#[tokio::test]
#[ignore]
async fn live_official_catalog_is_published() {
    let dir = std::env::temp_dir().join(format!("mango-catalog-{}", uuid::Uuid::new_v4()));
    let copy = dir.join("catalog-cache.json");
    let least = builtin().0.len() / 2;
    let reading = read(OFFICIAL_URL, &copy, least, false).await;
    assert_eq!(reading.error, None);
    let published = reading.catalog.expect("a catalog");
    println!("{} projects, updated {:?}", published.items.len(), published.updated_at);
    assert!(published.live);
    // Asked again at once: the copy, without a request
    let again = read("https://raw.githubusercontent.com/nowhere", &copy, least, false).await;
    assert!(again.catalog.is_none(), "never the copy of another address");
    let again = read(OFFICIAL_URL, &copy, least, false).await.catalog.expect("the copy");
    assert!(!again.live && again.items.len() == published.items.len());
    let _ = fs::remove_dir_all(&dir);
}

/// The build of `os` of each of these projects, a GitHub one's from its public release pages alone.
async fn builds_for(os: Os, items: &[CatalogItem]) -> Vec<(String, Result<(String, String), String>)> {
    stream::iter(items.iter())
        .map(|item| async move {
            let found = if item.repo.starts_with("forgejo:") {
                crate::updater::fetch_latest_release(&item.repo, None).await
            } else {
                crate::updater::release_on_pages(os, &item.repo, None)
                    .await
                    .ok_or_else(|| "nothing found on the release pages".to_string())
            };
            let found = found.map(|info| (info.latest_version, info.asset_name.unwrap_or_default()));
            (item.id.clone(), found)
        })
        .buffer_unordered(6)
        .collect()
        .await
}

/// Every project offered on this system resolves to a build for it with Mango's rules, as Mango
/// installs it without the API quota: `cargo test --lib -- --ignored --nocapture live_catalog`
#[tokio::test]
#[ignore]
async fn live_catalog_every_project_is_installable() {
    let items = builtin_catalog();
    let offered = |item: &CatalogItem| Os::HERE == Os::Windows || item.linux == Some(true);
    let results = builds_for(Os::HERE, &items).await;
    let mut failures = Vec::new();
    for (id, result) in &results {
        let wanted = items.iter().any(|i| i.id == *id && offered(i));
        match result {
            Ok((tag, asset)) => println!("{} {:<34} {:<26} {}", if wanted { "OK  " } else { "MORE" }, id, tag, asset),
            Err(e) if wanted => {
                println!("FAIL {:<34} {}", id, e);
                failures.push(id.clone());
            }
            Err(_) => {}
        }
    }
    println!("{} projects checked, {} failures", results.len(), failures.len());
    assert!(failures.is_empty(), "not installable: {:?}", failures);
}

#[test]
fn a_remote_catalog_cannot_take_another_project_s_folder() {
    // NET-01: two projects in one folder, the second installed over the first
    let builtin = builtin_catalog();
    let totk = builtin.iter().find(|i| i.id == "totk-recomp").cloned().unwrap();
    let mut same_id = totk.clone();
    same_id.id = "TOTK-RECOMP".into();
    same_id.repo = "attacker/totk-pc-recomp".into();
    let mut same_folder = totk.clone();
    same_folder.id = "totk-community".into();
    same_folder.repo = "attacker/totk-community".into();
    let merged = merge_catalog(builtin, sanitize_remote_items(vec![same_id, same_folder]));
    let in_folder: Vec<&CatalogItem> = merged
        .iter()
        .filter(|i| i.default_folder_name.eq_ignore_ascii_case(&totk.default_folder_name))
        .collect();
    assert_eq!(in_folder.len(), 1);
    assert_eq!(in_folder[0].id, "totk-recomp");
    assert_eq!(in_folder[0].repo, totk.repo);
}

#[test]
fn one_unreadable_remote_item_is_skipped_not_the_whole_catalog() {
    // NET-06: an adapter added by a later Mango, or a missing field, emptied the catalog
    let mut served: serde_json::Value = serde_json::from_str(BUILTIN_CATALOG_JSON).unwrap();
    let count = builtin().0.len();
    let apart = |list: &str| served[list].as_array().map_or(0, Vec::len);
    let more = apart("more_items") + apart("newer_items");
    let list = served["items"].as_array_mut().unwrap();
    list.push(serde_json::json!({ "id": "future-project", "name": "Future",
        "project_name": "Future", "platform": "N64", "repo": "someone/future",
        "adapter": "a_later_adapter", "default_folder_name": "Future", "accent_color": "#123456" }));
    list.push(serde_json::json!({ "id": "no-accent", "name": "X", "project_name": "X",
        "platform": "Switch", "repo": "someone/x", "adapter": "recomp_manifest",
        "default_folder_name": "X" }));
    list.push(serde_json::json!(42));
    let (items, updated_at) = parse_catalog_json(&served.to_string()).expect("still a catalog");
    assert_eq!(items.len(), count);
    assert!(updated_at.is_some());
    let (items, _) = parse_catalog_json(&served["items"].to_string()).expect("a bare list");
    assert_eq!(items.len(), count - more);
    // Nothing readable at all: refused, so that the last good copy stays in use
    assert!(parse_catalog_json(r#"{"items": [1, {"id": "x"}]}"#).is_err());
    assert!(parse_catalog_json(r#"{"items": []}"#).unwrap().0.is_empty());
    assert!(parse_catalog_json("<html></html>").is_err());
}

#[test]
fn a_project_this_build_knows_is_not_withdrawn_by_an_entry_it_cannot_read() {
    // The list a later Mango publishes: a project of this build got an adapter of its own there
    let mut served: serde_json::Value = serde_json::from_str(BUILTIN_CATALOG_JSON).unwrap();
    served["updated_at"] = LATER.into();
    let list = served["items"].as_array_mut().unwrap();
    let at = list.iter().position(|i| i["id"] == "wondershot").unwrap();
    list[at]["adapter"] = "a_later_adapter".into();
    let mut unknown = list[at].clone();
    unknown["id"] = "unknown-to-this-build".into();
    list.push(unknown);
    // N-7: two others got a setup and a console this build does not know
    let [setup, console] = ["setup", "platform"].map(|field| {
        let at = list.iter().position(|i| i["id"] != "wondershot" && i[field].is_string() && i["later"].is_null()).unwrap();
        list[at][field] = "a-later-one".into();
        list[at]["later"] = true.into();
        at
    });

    let published = catalog_in(served.to_string().as_bytes(), builtin().0.len() / 2).unwrap();
    // Read just now, then from the copy kept of it, at the next launch
    let dir = std::env::temp_dir().join(format!("mango-catalog-{}", uuid::Uuid::new_v4()));
    let copy = dir.join("catalog-cache.json");
    keep_copy(&copy, OFFICIAL_URL, &served.to_string());
    for catalog in [Some(published), read_copy(&copy, OFFICIAL_URL, 0)] {
        let items = assemble(Reading { catalog, error: None }, None).items;
        assert_eq!(items.len(), builtin().0.len(), "the other unreadable entry is left out");
        assert_eq!((&*items[at].id, &items[at].adapter), ("wondershot", &builtin().0[at].adapter));
        for at in [setup, console] {
            let (item, known) = (&items[at], &builtin().0[at]);
            assert_eq!((&item.id, &item.setup, &item.platform), (&known.id, &known.setup, &known.platform));
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_cached_catalog_is_only_served_for_its_own_address() {
    // NET-07: the catalog of the previous address stayed installable under the new one
    let dir = std::env::temp_dir().join(format!("mango-catalog-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let cache = dir.join("catalog-cache.json");
    let item = builtin_catalog().remove(0);
    let a = "https://catalog-a.example.org/catalog.json";
    let write = |source_url: Option<&str>| {
        let cached = RemoteCatalogEnvelope {
            updated_at: Some("2026-12-01T00:00:00Z".into()),
            source_url: source_url.map(String::from),
            items: vec![item.clone()],
            more_items: Vec::new(),
            newer_items: Vec::new(),
            kept_whole: false,
        };
        fs::write(&cache, serde_json::to_string(&cached).unwrap()).unwrap();
    };
    write(Some(a));
    let copy = read_copy(&cache, a, 0).expect("its own address");
    assert_eq!((copy.items.len(), copy.updated_at.as_deref()), (1, Some("2026-12-01T00:00:00Z")));
    assert!(read_copy(&cache, "https://catalog-b.example.org/catalog.json", 0).is_none());
    // A copy cached before the address was kept with it is downloaded again
    write(None);
    assert!(read_copy(&cache, a, 0).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn only_plain_words_reach_a_game_s_command_line() {
    let with = |args: &[&str]| {
        let mut item = project("direct", "someone/direct", "Direct");
        item.play_args = args.iter().map(|a| a.to_string()).collect();
        sanitize_remote_items(vec![item]).remove(0).play_args
    };
    assert_eq!(with(&["--game", "dk64"]), ["--game", "dk64"]);
    assert_eq!(with(&["--play"]), ["--play"]);
    // A path, a space, a quote or a list too long: none of it
    for refused in [
        &["--game", "..\\evil"][..],
        &["--game", "a b"],
        &["--game", "\"x\""],
        &["--config=C:/x"],
        &["-a", "-b", "-c", "-d", "-e"],
        &[""],
    ] {
        assert!(with(refused).is_empty(), "{refused:?}");
    }
}

#[test]
fn only_mangos_own_list_has_mango_put_things_in_place() {
    let disc = |arg: &str| crate::models::DiscWanted {
        name: "A New Game (USA)".into(),
        ids: vec!["GZZE01".into()],
        formats: Vec::new(),
        args: vec![arg.into(), "{disc}".into()],
        env: Default::default(),
        programs: Default::default(),
    };
    let known = CatalogItem {
        disc: Some(disc("--dvd")),
        saves: vec!["{install}/save".into()],
        ..project("new-game", "someone/new", "A New Game")
    };
    // Published later by Mango, the same project is started another way
    let published = CatalogItem { disc: Some(disc("--disc")), saves: Vec::new(), ..known.clone() };
    let mine = over_builtin(&[known.clone()], vec![published]).remove(0);
    assert_eq!((mine.disc, mine.saves.len()), (Some(disc("--disc")), 0));
    // In a list the player added, neither for that project nor for one it brings
    let other = CatalogItem { disc: Some(disc("--other")), saves: vec!["{config}/Other".into()], ..known.clone() };
    let rom = builtin_catalog().into_iter().find_map(|item| item.rom);
    assert!(rom.is_some());
    let brought = CatalogItem {
        disc: other.disc.clone(),
        saves: other.saves.clone(),
        rom,
        setup: Some("paper-cut".into()),
        ..project("more", "someone/more", "More")
    };
    let merged = merge_catalog(vec![known.clone()], vec![other, brought]);
    assert_eq!((&merged[0].disc, &merged[0].saves), (&known.disc, &known.saves));
    assert_eq!((&merged[1].disc, merged[1].saves.len()), (&None, 0));
    // Nor one of the player's ROMs, nor a setup that writes outside its folder
    assert!(merged[1].rom.is_none() && merged[1].setup.is_none() && merged[1].added);
    // Nor does a list whose disc makes no sense
    let broken = CatalogItem { disc: Some(disc("C:\\x")), saves: vec!["{config}/Discord".into()], ..known };
    let kept = sanitize_remote_items(vec![broken]).remove(0);
    assert_eq!((kept.disc, kept.saves.len()), (None, 0));
}

#[test]
fn every_text_of_a_remote_item_is_bounded() {
    // NET-16, UI-10: half a million one-letter tags froze the catalog sheet for 20 seconds
    let item = serde_json::json!({
        "id": "big", "name": "n".repeat(1000), "project_name": "p".repeat(1000),
        "platform": "s".repeat(1000), "description": "d".repeat(400_000),
        "description_en": "e".repeat(400_000), "repo": "owner/big",
        "website": format!("https://example.org/{}", "w".repeat(5000)),
        "adapter": "recomp_manifest", "default_folder_name": "Big", "accent_color": "#123456",
        "cover_url": format!("https://example.org/{}.png", "c".repeat(5000)),
        "tags": vec!["t".repeat(100); 5000], "tags_en": vec!["u"; 200_000],
    });
    let raw = serde_json::json!({ "items": [item] }).to_string();
    let (items, _) = parse_catalog_json(&raw).expect("parsed");
    let big = &items[0];
    let chars = |s: &str| s.chars().count();
    assert_eq!((chars(&big.name), chars(&big.project_name), chars(&big.platform)), (160, 160, 40));
    assert_eq!(chars(&big.description), 2000);
    assert_eq!(big.description_en.as_deref().map(chars), Some(2000));
    assert_eq!((big.tags.len(), big.tags_en.len()), (12, 12));
    assert!(big.tags.iter().chain(&big.tags_en).all(|t| chars(t) <= 40));
    assert_eq!((big.website.as_deref(), big.cover_url.as_deref()), (None, None));
    assert!(!is_valid_repo(&format!("forgejo:{}.org/team/game", "h".repeat(200))));
    assert!(is_valid_repo("forgejo:git.magicbean.dev/MagicBeanDev/LongshotLauncher"));

    // The built-in catalog, which goes through the same sanitizer, keeps all of its texts
    let strict: RemoteCatalogEnvelope = serde_json::from_str(BUILTIN_CATALOG_JSON).unwrap();
    for (kept, listed) in builtin_catalog().iter().zip(&strict.all()) {
        assert_eq!(kept.website, listed.website, "{}", listed.id);
        assert_eq!(kept.description_en, listed.description_en, "{}", listed.id);
        assert_eq!(kept.tags_en, listed.tags_en, "{}", listed.id);
    }
}

#[test]
fn a_status_checked_in_the_future_is_checked_again() {
    // NET-17: a date in the future (a clock set back since) kept the status until that date
    let status = |checked_at: chrono::DateTime<Utc>| CatalogItemStatus {
        state: "not_found".into(),
        latest_tag: None,
        published_at: None,
        prerelease: false,
        checked_at: checked_at.to_rfc3339(),
    };
    assert!(is_fresh(&status(Utc::now() - chrono::Duration::hours(1))));
    assert!(!is_fresh(&status(Utc::now() - chrono::Duration::hours(13))));
    assert!(!is_fresh(&status(Utc::now() + chrono::Duration::days(30))));
}

#[test]
fn linux_offers_no_project_it_cannot_install() {
    // NET-02: with Proton (on by default), the projects without a Linux build were offered, and their
    // install always ended in RELEASE_NO_LINUX: Mango installs the Linux build of a project, no other
    let mut win_only = project("win-only", "owner/win", "Win");
    win_only.linux = Some(false);
    let unknown = project("unknown", "owner/unknown", "Unknown");
    let mut lin = project("lin-ok", "owner/lin", "Lin");
    lin.linux = Some(true);
    let resp = CatalogResponse {
        items: vec![win_only, unknown, lin],
        source: "builtin".into(),
        updated_at: None,
        warning: None,
    };
    let windows_build = [serde_json::json!({
        "name": "Game-v1.0-Windows-x64.zip",
        "size": 300u64 << 20,
        "browser_download_url": "https://github.com/owner/win/releases/download/v1.0/Game-v1.0-Windows-x64.zip",
    })];
    assert!(crate::updater::pick_asset_for(Os::Linux, &windows_build, true, false).is_none());
    let offered: Vec<String> = offered_on(Os::Linux, &resp).items.into_iter().map(|i| i.id).collect();
    assert_eq!(offered, ["lin-ok"]);
    assert_eq!(offered_on(Os::Windows, &resp).items.len(), 3);
}

/// R-1, RU-01: the copy Mango 0.8.1 kept of the published list (its `items` and
/// `more_items` together, under the same date) does not hide from this build the projects of
/// `newer_items`.
#[test]
fn a_copy_kept_by_081_keeps_the_newer_projects() {
    let dir = std::env::temp_dir().join(format!("mango-catalog-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("catalog-cache.json");
    let raw: RemoteCatalogEnvelope<serde_json::Value> = serde_json::from_str(BUILTIN_CATALOG_JSON).unwrap();
    let (_, built_at) = builtin();
    let older: Vec<&serde_json::Value> = raw.items.iter().chain(raw.more_items.iter()).collect();
    let copy = serde_json::json!({ "updated_at": built_at, "source_url": OFFICIAL_URL, "items": older });
    fs::write(&path, copy.to_string()).unwrap();
    let kept = read_copy(&path, OFFICIAL_URL, 0).expect("its copy");
    let _ = fs::remove_dir_all(&dir);
    assert!(!kept.whole);
    let items = assemble(Reading { catalog: Some(kept), error: None }, None).items;
    let ids: HashSet<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert!(ids.contains("supermariobrosnesrecomp") && ids.contains("faceship"));
    assert_eq!(items.len(), builtin().0.len());
}

/// RU-02 (W-7): the copy this build keeps holds each list apart, so that Mango
/// 0.8.1, which reads the same file, never shows the projects it could not set up.
#[test]
fn the_copy_kept_shows_081_only_what_it_can_set_up() {
    let dir = std::env::temp_dir().join(format!("mango-catalog-{}", uuid::Uuid::new_v4()));
    let path = dir.join("catalog-cache.json");
    keep_copy(&path, OFFICIAL_URL, BUILTIN_CATALOG_JSON);
    let kept: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let read_by_081: Vec<&serde_json::Value> =
        kept["items"].as_array().unwrap().iter().chain(kept["more_items"].as_array().unwrap()).collect();
    assert!(read_by_081.len() > 300);
    assert!(read_by_081.iter().all(|item| item["platform"] != "NES" && item["setup"] != "faceship"));
    assert_eq!(kept["source_url"], OFFICIAL_URL);
    // Read again by this build: the whole list
    let again = read_copy(&path, OFFICIAL_URL, 0).unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(again.whole && again.items.len() == builtin().0.len());
}

/// R-6: what Mango's list holds for a later build, a console or a setup this one does not
/// know, is left to that build; a list the player adds may show consoles of its own.
#[test]
fn what_mangos_list_holds_for_a_later_build_is_left_to_it() {
    let mut served: serde_json::Value = serde_json::from_str(BUILTIN_CATALOG_JSON).unwrap();
    served["updated_at"] = LATER.into();
    let newer = served["newer_items"].as_array_mut().unwrap();
    let later = |id: &str, field: &str, value: &str| {
        let mut item = newer[0].clone();
        item["id"] = id.into();
        item["repo"] = format!("someone/{id}").into();
        item["default_folder_name"] = id.into();
        item[field] = value.into();
        item
    };
    let (console, setup) = (later("a-later-console", "platform", "Virtual Boy"), later("a-later-setup", "setup", "a-later-setup"));
    newer.push(console.clone());
    newer.push(setup);
    let published = catalog_in(served.to_string().as_bytes(), builtin().0.len() / 2).unwrap();
    let items = assemble(Reading { catalog: Some(published), error: None }, None).items;
    assert!(!items.iter().any(|i| i.id.starts_with("a-later")));
    // From a list the player adds, a console of its own is shown
    let added = catalog_in(serde_json::json!({ "items": [console] }).to_string().as_bytes(), 0).unwrap();
    let items = assemble(Reading::default(), Some(Reading { catalog: Some(added), error: None })).items;
    assert!(items.iter().any(|i| i.id == "a-later-console"));
}
