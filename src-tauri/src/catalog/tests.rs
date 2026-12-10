use super::*;

#[test]
fn an_n64_game_finds_its_box_by_cartridge_id_whatever_its_region_name() {
    // "1080 TenEighty Snowboarding (Europe)" is "1080° Snowboarding" in the catalog
    let url = builtin_cover_by_n64_id("TE").unwrap();
    assert!(url.contains("Named_Boxarts/1080%20Snowboarding"), "{url}");
    assert_eq!(builtin_cover_by_n64_id("te"), Some(url));
    assert_eq!(builtin_cover_by_n64_id("NTEP"), None);
    assert_eq!(builtin_cover_by_n64_id(""), None);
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
    let releases = parse_release_feed(&xml);
    assert_eq!(releases.len(), 2);
    assert_eq!(releases[0].tag, "v1.0+build7");
    assert_eq!(releases[0].date.as_deref(), Some("2026-12-09T13:52:42Z"));
    // A title that only repeats the tag is no title
    assert_eq!(releases[1].title, None);
    assert!(parse_release_feed(&feed(&[])).is_empty());
}

#[test]
fn feed_entries_give_the_release_s_title() {
    // A release found on the public pages was named after its tag (HANDOVER-15)
    let xml = "<feed><title>Release notes from r</title><entry>\n\
        <updated>2026-11-29T20:23:17Z</updated>\n\
        <link rel=\"alternate\" type=\"text/html\" href=\"https://github.com/o/r/releases/tag/v2\"/>\n\
        <title>Pok&#233;mon &amp; Friends &#x263A; &lt;3 &bogus; 5&amp;6 &#99999999;</title>\n\
        <content type=\"html\">&lt;title&gt;Notes&lt;/title&gt;</content>\n</entry></feed>";
    let releases = parse_release_feed(xml);
    assert_eq!(
        releases[0].title.as_deref(),
        Some("Pok\u{e9}mon & Friends \u{263a} <3 &bogus; 5&6 &#99999999;")
    );
    assert_eq!(releases[0].date.as_deref(), Some("2026-11-29T20:23:17Z"));
    let long = format!("<entry><link href=\"/o/r/releases/tag/v3\"/><title>{}</title>", "a".repeat(5000));
    assert_eq!(parse_release_feed(&long)[0].title.as_ref().map(|t| t.len()), Some(200));
}

#[test]
fn builtin_catalog_is_valid() {
    // Nothing may be dropped by the sanitizer that remote catalogs also go through.
    let raw: RemoteCatalogEnvelope =
        serde_json::from_str(BUILTIN_CATALOG_JSON).expect("catalog.json parses");
    let items = builtin_catalog();
    assert_eq!(items.len(), raw.items.len(), "invalid items in catalog.json");
    let covers = |list: &[CatalogItem]| list.iter().filter(|i| i.cover_url.is_some()).count();
    assert_eq!(covers(&items), covers(&raw.items), "invalid cover_url in catalog.json");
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
            matches!(item.platform.as_str(), "Switch" | "Switch 2" | "N64"),
            "unknown platform for {}",
            item.id
        );
    }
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

/// Every catalog project resolves to a Windows build with Mango's rules, a GitHub one from its
/// public release pages alone, as Mango installs it without the API quota:
/// `cargo test --lib -- --ignored --nocapture live_catalog`
#[tokio::test]
#[ignore]
async fn live_catalog_every_project_is_installable() {
    let items = builtin_catalog();
    let results: Vec<(String, Result<(String, String), String>)> = stream::iter(items.iter())
        .map(|item| async move {
            let found = if item.repo.starts_with("forgejo:") {
                crate::updater::fetch_latest_release(&item.repo, None).await
            } else {
                crate::updater::release_from_pages(&item.repo, None)
                    .await
                    .ok_or_else(|| "nothing found on the release pages".to_string())
            };
            let found = found.map(|info| (info.latest_version, info.asset_name.unwrap_or_default()));
            (item.id.clone(), found)
        })
        .buffer_unordered(6)
        .collect()
        .await;
    let mut failures = Vec::new();
    for (id, result) in &results {
        match result {
            Ok((tag, asset)) => println!("OK   {:<34} {:<26} {}", id, tag, asset),
            Err(e) => {
                println!("FAIL {:<34} {}", id, e);
                failures.push(id.clone());
            }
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
    let count = served["items"].as_array().unwrap().len();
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
    assert_eq!(items.len(), count);
    // Nothing readable at all: refused, so that the last good copy stays in use
    assert!(parse_catalog_json(r#"{"items": [1, {"id": "x"}]}"#).is_err());
    assert!(parse_catalog_json(r#"{"items": []}"#).unwrap().0.is_empty());
    assert!(parse_catalog_json("<html></html>").is_err());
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
        };
        fs::write(&cache, serde_json::to_string(&cached).unwrap()).unwrap();
    };
    write(Some(a));
    let (items, updated_at) = read_cache_for(&cache, a).expect("its own address");
    assert_eq!((items.len(), updated_at.as_deref()), (1, Some("2026-12-01T00:00:00Z")));
    assert!(read_cache_for(&cache, "https://catalog-b.example.org/catalog.json").is_none());
    // A copy cached before the address was kept with it is downloaded again
    write(None);
    assert!(read_cache_for(&cache, a).is_none());
    let _ = fs::remove_dir_all(&dir);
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
    for (kept, listed) in builtin_catalog().iter().zip(&strict.items) {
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
