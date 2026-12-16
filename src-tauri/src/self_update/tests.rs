use super::manifest::{signed_text, verify, MAX_FILE};
use super::*;
use base64::Engine as _;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use std::fs;
use tokio::io::AsyncReadExt;

/// A release key of the tests' own.
struct Signer(Ed25519KeyPair);

impl Signer {
    fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Signer(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
    }

    fn public(&self) -> [u8; 32] {
        self.0.public_key().as_ref().try_into().unwrap()
    }

    /// `mango-update.json` with these fields, signed as the signing tool does.
    fn fields(&self, version: &str, size: u64, sha256: &str) -> serde_json::Value {
        let text = signed_text(Version::parse(version).unwrap(), size, sha256);
        let signature = base64::engine::general_purpose::STANDARD.encode(self.0.sign(text.as_bytes()));
        json!({ "version": version, "size": size, "sha256": sha256, "signature": signature })
    }

    fn manifest(&self, version: &str, exe: &[u8]) -> Vec<u8> {
        let sha256 = hex_upper(&Sha256::digest(exe));
        self.fields(version, exe.len() as u64, &sha256).to_string().into_bytes()
    }
}

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir()
        .join("mango-tests")
        .join(format!("self-update-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A server on this PC answering each path with its file, and 404 otherwise.
async fn serve(files: Vec<(&'static str, Vec<u8>)>) -> Source {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let files = files.clone();
            tokio::spawn(async move {
                let mut request = vec![0u8; 4096];
                let read = socket.read(&mut request).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).to_string();
                let path = request.split_whitespace().nth(1).unwrap_or("");
                let (status, body) = match files.iter().find(|(served, _)| *served == path) {
                    Some((_, body)) => ("200 OK", body.clone()),
                    None => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    Source { base, local: true }
}

#[test]
fn a_manifest_is_read_once_its_signature_is_checked() {
    let signer = Signer::new();
    let read = verify(&signer.manifest("0.7.0", b"new exe"), &signer.public()).unwrap();
    assert_eq!(read.version, Version::parse("0.7.0").unwrap());
    assert_eq!(read.size, 7);
    assert_eq!(read.sha256, hex_upper(&Sha256::digest(b"new exe")));
}

#[test]
fn a_manifest_changed_after_its_signature_is_refused() {
    let signer = Signer::new();
    let signed: serde_json::Value = serde_json::from_slice(&signer.manifest("0.7.0", b"exe")).unwrap();
    let other_signature = base64::engine::general_purpose::STANDARD.encode([7u8; 64]);
    for (field, value) in [
        ("version", json!("0.7.1")),
        ("size", json!(4)),
        ("sha256", json!("AB".repeat(32))),
        ("signature", json!(other_signature)),
    ] {
        let mut changed = signed.clone();
        changed[field] = value;
        let refused = verify(changed.to_string().as_bytes(), &signer.public());
        assert_eq!(refused, Err("SELF_UPDATE_SIGNATURE".to_string()), "{field}");
    }
    // Signed by another key: the one Mango ships, here
    assert!(verify(&Signer::new().manifest("0.7.0", b"exe"), &signer.public()).is_err());
    assert!(verify(&signer.manifest("99.0.0", b"exe"), &RELEASE_KEY).is_err());
    for bytes in [&b""[..], b"{}", b"<html>Not Found</html>"] {
        assert!(verify(bytes, &signer.public()).is_err());
    }
}

#[test]
fn a_signed_manifest_still_describes_a_plausible_exe() {
    let signer = Signer::new();
    let sha256 = "AB".repeat(32);
    for (size, sha256) in [(0, sha256.as_str()), (MAX_FILE + 1, sha256.as_str()), (10, "not hex")] {
        let manifest = signer.fields("0.7.0", size, sha256).to_string();
        assert!(verify(manifest.as_bytes(), &signer.public()).is_err(), "{size} {sha256}");
    }
    // Lowercase hex is the same digest
    let lower = signer.fields("0.7.0", 10, &sha256).to_string().replace(&sha256, &sha256.to_lowercase());
    assert_eq!(verify(lower.as_bytes(), &signer.public()).unwrap().sha256, sha256);
}

#[test]
fn only_plain_versions_are_read() {
    for raw in [
        "1.2", "1.2.3.4", "v1.2.3", "01.2.3", "1.2.3-beta", "", "1..3", "1.2.3 ", "1.2.a", "1.2.3-beta.",
        "1.2.3-beta.01", "1.2.3-beta.x", "1.2.3-beta.1.2", "1.2.3-beta.1-beta.2", "1.2.3-rc.1", "1.2.3-beta.1/..",
    ] {
        assert_eq!(Version::parse(raw), None, "{raw}");
    }
    let parse = |raw: &str| Version::parse(raw).unwrap();
    assert!(parse("0.10.0") > parse("0.9.12"));
    assert!(parse("1.0.0") > parse("0.99.99"));
    assert_eq!(parse("0.7.0").to_string(), "0.7.0");
    // A beta comes before the version it prepares, and after the one before
    let order = ["0.7.0", "0.7.1-beta.1", "0.7.1-beta.2", "0.7.1-beta.10", "0.7.1", "0.7.2-beta.1"];
    assert!(order.windows(2).all(|pair| parse(pair[0]) < parse(pair[1])));
    assert!(order.iter().all(|raw| parse(raw).to_string() == *raw));
    assert!(Version::current().is_some(), "this build's own version");
}

#[test]
fn the_shipped_key_is_a_real_one() {
    assert_ne!(RELEASE_KEY, [0u8; 32]);
    assert!(ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, RELEASE_KEY)
        .verify(b"x", &[0u8; 64])
        .is_err());
}

#[test]
fn only_a_server_on_this_pc_replaces_github() {
    for url in ["http://127.0.0.1:8080", "http://127.0.0.1:8080/releases/", " http://127.0.0.1:1 "] {
        assert!(is_loopback_http(url), "{url}");
    }
    for url in [
        "https://127.0.0.1:8080",
        "http://localhost:8080",
        "http://192.168.1.2:8080",
        "http://127.0.0.1.example.com",
        "http://user:pw@127.0.0.1:8080",
        "https://github.com/therealshulgin/mango/releases",
        "",
    ] {
        assert!(!is_loopback_http(url), "{url}");
    }
}

/// Where each system reads its unified release assets.
const MANIFEST_PATH: &str = match cfg!(windows) {
    true => "/latest/download/mango-update.json",
    false => "/latest/download/mango-update-linux.json",
};
const FILE_PATH: &str = match cfg!(windows) {
    true => "/download/v99.0.0/Mango.exe",
    false => "/download/v99.0.0/Mango-x86_64.AppImage",
};

#[test]
fn unified_release_urls_match_platform_assets() {
    let source = Source { base: RELEASES.to_string(), local: false };
    assert_eq!(source.manifest_url(), format!("{RELEASES}{MANIFEST_PATH}"));
    assert_eq!(
        source.file_url(Version::parse("99.0.0").unwrap()),
        format!("{RELEASES}{FILE_PATH}")
    );
    assert!(!source.manifest_url().contains("linux-beta"));
    assert!(!source.file_url(Version::parse("0.7.7").unwrap()).contains("linux-beta"));
    // Existing Linux beta installs upgrade cleanly to the unified stable version
    assert!(Version::parse("0.7.6-beta.1").unwrap() < Version::parse("0.7.7").unwrap());
}

#[tokio::test]
async fn a_newer_release_is_downloaded_checked_and_put_in_place() {
    let signer = Signer::new();
    let new_exe = b"the new Mango".to_vec();
    let source = serve(vec![
        (MANIFEST_PATH, signer.manifest("99.0.0", &new_exe)),
        (FILE_PATH, new_exe.clone()),
    ])
    .await;
    let found = latest_manifest(&source, &signer.public()).await.unwrap().unwrap();
    assert_eq!(found.version, Version::parse("99.0.0").unwrap());

    let dir = temp_dir();
    let exe = dir.join("Mango.exe");
    fs::write(&exe, b"the old Mango").unwrap();
    crate::system::let_run(&exe);
    let part = swap::download_path(&exe);
    download(&source, &found, &part).await.unwrap();
    swap::replace(&exe, &part).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), new_exe);
    #[cfg(not(windows))]
    assert!(crate::system::may_run(&exe), "it can be started as the old one could");
    // Windows cannot delete the one that runs
    assert_eq!(fs::read(swap::old_path(&exe)).ok(), cfg!(windows).then(|| b"the old Mango".to_vec()));
    assert!(!part.exists());

    // At the next start
    swap::clean_leftovers(&exe);
    assert!(!swap::old_path(&exe).exists());
    assert_eq!(fs::read(&exe).unwrap(), new_exe);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_file_other_than_the_signed_one_is_refused() {
    let signer = Signer::new();
    let signed_exe = b"the signed Mango".to_vec();
    let found = verify(&signer.manifest("99.0.0", &signed_exe), &signer.public()).unwrap();
    let dir = temp_dir();
    // The second one finds what the first one left
    for served in [b"the other Mango!".to_vec(), b"shorter".to_vec(), [signed_exe.clone(), b"++".to_vec()].concat()] {
        let source = serve(vec![(FILE_PATH, served)]).await;
        let part = dir.join("Mango.exe.new");
        assert_eq!(download(&source, &found, &part).await, Err("SELF_UPDATE_FILE".to_string()));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_release_that_says_nothing_of_itself_offers_nothing() {
    let source = serve(vec![]).await;
    assert_eq!(latest_manifest(&source, &RELEASE_KEY).await, Ok(None));
    // A manifest another key signed is refused from the network too
    let signer = Signer::new();
    let source = serve(vec![(MANIFEST_PATH, signer.manifest("99.0.0", b"x"))]).await;
    assert_eq!(latest_manifest(&source, &RELEASE_KEY).await, Err("SELF_UPDATE_SIGNATURE".to_string()));
}

#[test]
fn the_exe_stays_as_it_was_when_the_new_one_cannot_take_its_place() {
    let dir = temp_dir();
    let exe = dir.join("Mango.exe");
    fs::write(&exe, b"the old Mango").unwrap();
    let missing = swap::download_path(&exe);
    assert!(swap::replace(&exe, &missing).unwrap_err().starts_with("FILE_WRITE_FAILED|"));
    assert_eq!(fs::read(&exe).unwrap(), b"the old Mango");
    assert!(!swap::old_path(&exe).exists());

    // An old exe left by an earlier update does not stop the next one
    fs::write(swap::old_path(&exe), b"an older Mango").unwrap();
    fs::write(&missing, b"the new Mango").unwrap();
    swap::replace(&exe, &missing).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"the new Mango");
    let old: &[u8] = if cfg!(windows) { b"the old Mango" } else { b"an older Mango" };
    assert_eq!(fs::read(swap::old_path(&exe)).unwrap(), old);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
#[cfg(not(windows))]
async fn a_link_in_the_download_s_place_leads_nowhere() {
    let signer = Signer::new();
    let new_exe = b"the new Mango".to_vec();
    let found = verify(&signer.manifest("99.0.0", &new_exe), &signer.public()).unwrap();
    let source = serve(vec![(FILE_PATH, new_exe.clone())]).await;
    let dir = temp_dir();
    let (theirs, part) = (dir.join("save.dat"), dir.join("Mango.AppImage.new"));
    fs::write(&theirs, b"a save").unwrap();
    std::os::unix::fs::symlink(&theirs, &part).unwrap();
    download(&source, &found, &part).await.unwrap();
    assert_eq!((fs::read(&theirs).unwrap(), fs::read(&part).unwrap()), (b"a save".to_vec(), new_exe));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(windows)]
fn an_antivirus_reading_the_new_exe_is_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = temp_dir();
    let exe = dir.join("Mango.exe");
    let part = swap::download_path(&exe);
    fs::write(&exe, b"the old Mango").unwrap();
    fs::write(&part, b"the new Mango").unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(&part).unwrap();
    let reader = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(held);
    });
    swap::replace(&exe, &part).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"the new Mango");
    assert_eq!(fs::read(swap::old_path(&exe)).unwrap(), b"the old Mango");
    reader.join().unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mango_knows_whether_it_may_write_beside_its_exe() {
    let dir = temp_dir();
    let exe = dir.join("Mango.exe");
    fs::write(&exe, b"Mango").unwrap();
    assert!(swap::can_write_beside(&exe));
    assert!(!swap::can_write_beside(&dir.join("missing").join("Mango.exe")));
    // Nothing left behind but the exe
    let left: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(Result::ok).map(|e| e.file_name()).collect();
    assert_eq!(left, vec![std::ffi::OsString::from("Mango.exe")]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_restarted_mango_knows_which_one_to_wait_for() {
    let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    assert_eq!(pid_after_update(&args(&["Mango.exe", "--after-update", "4242"])), Some(4242));
    assert_eq!(pid_after_update(&args(&["Mango.exe"])), None);
    assert_eq!(pid_after_update(&args(&["Mango.exe", "--after-update"])), None);
    assert_eq!(pid_after_update(&args(&["Mango.exe", "--after-update", "x"])), None);
}

#[test]
fn a_restarted_mango_waits_for_the_one_that_leaves() {
    use std::time::Instant;
    let (shell, script) = match cfg!(windows) {
        true => ("cmd", ["/C", "ping -n 2 127.0.0.1 >nul"]),
        false => ("sh", ["-c", "sleep 0.8"]),
    };
    let mut leaving = std::process::Command::new(shell).args(script).spawn().unwrap();
    let started = Instant::now();
    wait_for_exit(leaving.id(), Duration::from_secs(15));
    assert!(started.elapsed() >= Duration::from_millis(500), "{:?}", started.elapsed());
    assert!(leaving.try_wait().unwrap().is_some(), "it has ended");
    // One that has already ended is not waited for
    let started = Instant::now();
    wait_for_exit(leaving.id(), Duration::from_secs(15));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn two_installs_never_run_at_once() {
    let first = Installing::start().expect("the first one");
    assert!(Installing::start().is_none());
    drop(first);
    assert!(Installing::start().is_some());
}
