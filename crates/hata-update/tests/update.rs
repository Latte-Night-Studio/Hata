//! The updater against a server that answers like GitHub: the API on one port, the files on
//! another behind a redirect. Everything checked here is planted by the test itself: the
//! releases, the archives, their digests, the token.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use hata_update::github::{FetchError, GitHub};
use hata_update::store::{Health, Store, StoreError};
use hata_update::testing::{FakeGitHub, KEY, Planted, REPO, Seen, sha256, zip_of};
use hata_update::token::Token;
use hata_update::{Availability, UpdateError, Updater};
use semver::Version;

const TOKEN: &str = "github_pat_planted_secret_123";

struct World {
    updater: Updater,
    api_base: String,
    api_log: Arc<Mutex<Vec<Seen>>>,
    files_log: Arc<Mutex<Vec<Seen>>>,
    root: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn world(name: &str, releases: Vec<Planted>) -> World {
    world_with(name, releases, Some(TOKEN))
}

fn world_with(name: &str, releases: Vec<Planted>, token: Option<&str>) -> World {
    let fake = FakeGitHub::start(&releases);
    let root = std::env::temp_dir().join(format!("hata-update-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let github = GitHub::with_api(&fake.api, REPO, token.and_then(Token::new));
    let updater = Updater::new(github, Store::open(&root).unwrap()).with_keys(vec![KEY.to_owned()]);
    World {
        updater,
        api_base: fake.api,
        api_log: fake.api_log,
        files_log: fake.files_log,
        root,
    }
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

#[test]
fn the_list_shows_every_release_with_a_manifest_newest_first() {
    let mut newer = Planted::new("0.2.0-alpha.1");
    newer.manifest_version = 2;
    let mut elsewhere = Planted::new("0.1.0-alpha.3");
    elsewhere.platforms = vec!["another-platform"];
    let mut bare = Planted::new("0.0.9");
    bare.with_manifest = false;
    let mut draft = Planted::new("0.1.0-beta.1");
    draft.draft = true;
    let w = world(
        "list",
        vec![
            Planted::new("0.1.0-alpha.1"),
            Planted::new("0.1.0-alpha.2"),
            newer,
            elsewhere,
            bare,
            draft,
        ],
    );
    let list = w.updater.list().unwrap();
    let versions: Vec<String> = list.iter().map(|a| a.version.to_string()).collect();
    assert_eq!(
        versions,
        [
            "0.2.0-alpha.1",
            "0.1.0-alpha.3",
            "0.1.0-alpha.2",
            "0.1.0-alpha.1"
        ]
    );
    assert!(
        matches!(list[0].availability, Availability::NeedsNewerClient(_)),
        "{:?}",
        list[0]
    );
    assert_eq!(list[1].availability, Availability::NoBuild);
    assert!(
        matches!(&list[2].availability, Availability::Ready(c) if c.asset == "hata-0.1.0-alpha.2-test.zip")
    );
    assert!(
        list.iter()
            .all(|a| a.prerelease && !a.installed && !a.current)
    );
    assert_eq!(list[3].notes.as_deref(), Some("notes of 0.1.0-alpha.1"));
}

#[test]
fn any_alpha_installs_beside_the_others_and_the_current_one_can_go_back() {
    let w = world(
        "install",
        vec![Planted::new("0.1.0-alpha.1"), Planted::new("0.1.0-alpha.2")],
    );
    let store = &w.updater.store;
    for version in ["0.1.0-alpha.2", "0.1.0-alpha.1"] {
        let installed = w.updater.install(&v(version)).unwrap();
        assert_eq!(installed.health, Health::Ready);
        let program = std::fs::read_to_string(store.run_path(&v(version)).unwrap()).unwrap();
        assert_eq!(program, format!("editor {version}"));
    }
    assert!(
        store
            .dir(&v("0.1.0-alpha.1"))
            .join("data/readme.txt")
            .is_file()
    );
    assert_eq!(store.current(), None);
    store.set_current(&v("0.1.0-alpha.2")).unwrap();
    assert_eq!(store.current(), Some(v("0.1.0-alpha.2")));
    // Back to the older one: no network needed, both are on disk.
    store.set_current(&v("0.1.0-alpha.1")).unwrap();
    assert_eq!(store.current(), Some(v("0.1.0-alpha.1")));
    let list = w.updater.list().unwrap();
    assert!(list.iter().all(|a| a.installed));
    assert!(
        list.iter()
            .find(|a| a.current)
            .is_some_and(|a| a.version == v("0.1.0-alpha.1"))
    );
    // Installing an installed version again is refused, not repeated.
    assert!(matches!(
        w.updater.install(&v("0.1.0-alpha.1")),
        Err(UpdateError::Store(StoreError::AlreadyInstalled(_)))
    ));
    // Nothing is left in downloads.
    assert_eq!(std::fs::read_dir(store.downloads()).unwrap().count(), 0);
}

#[test]
fn the_token_goes_to_the_api_and_never_to_the_file_host_or_a_message() {
    let w = world("token", vec![Planted::new("0.1.0-alpha.1")]);
    w.updater.install(&v("0.1.0-alpha.1")).unwrap();
    let api = w.api_log.lock().unwrap().clone();
    let files = w.files_log.lock().unwrap().clone();
    assert!(!api.is_empty() && !files.is_empty());
    let bearer = format!("Bearer {TOKEN}");
    assert!(
        api.iter()
            .all(|s| s.auth.as_deref() == Some(bearer.as_str())),
        "{api:?}"
    );
    assert!(
        files.iter().all(|s| s.path.starts_with("/blob/")),
        "{files:?}"
    );
    assert!(
        files.iter().all(|s| s.auth.is_none()),
        "the token reached the file host: {files:?}"
    );
    // An error names the address and never the token.
    let missing = hata_update::github::Asset {
        name: "x".into(),
        browser_download_url: None,
        url: format!("{}/repos/o/r/releases/assets/missing", w.api_base),
        size: 1,
    };
    let error = w.updater.github.fetch_text(&missing, 10).unwrap_err();
    assert!(matches!(error, FetchError::Status { status: 404, .. }));
    assert!(!format!("{error} {error:?}").contains(TOKEN));
    assert_eq!(format!("{:?}", Token::new(TOKEN).unwrap()), "Token(***)");
}

fn nothing_installed(w: &World, version: &str) {
    let store = &w.updater.store;
    assert!(!store.dir(&v(version)).exists(), "a folder was left");
    assert!(store.installed().is_empty(), "a record was left");
    let leftovers: Vec<_> = std::fs::read_dir(store.root().join("versions"))
        .unwrap()
        .collect();
    assert!(leftovers.is_empty(), "partial folders left: {leftovers:?}");
    assert_eq!(
        std::fs::read_dir(store.downloads()).unwrap().count(),
        0,
        "a download was left"
    );
}

#[test]
fn a_file_that_is_not_the_published_one_is_not_installed() {
    let mut wrong = Planted::new("0.1.0-alpha.1");
    wrong.digest = Some(sha256(b"some other bytes"));
    let w = world("digest", vec![wrong]);
    let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
    assert!(matches!(error, UpdateError::Digest { .. }), "{error}");
    nothing_installed(&w, "0.1.0-alpha.1");
}

#[test]
fn a_release_without_a_digest_is_not_installed_unchecked() {
    let mut bare = Planted::new("0.1.0-alpha.1");
    bare.digest = None;
    let w = world("nodigest", vec![bare]);
    let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
    assert!(matches!(error, UpdateError::NoDigest(_)), "{error}");
    nothing_installed(&w, "0.1.0-alpha.1");
}

#[test]
fn a_file_longer_or_shorter_than_published_is_refused() {
    for (name, delta) in [("long", -10i64), ("short", 10)] {
        let mut odd = Planted::new("0.1.0-alpha.1");
        odd.size = Some((odd.archive.len() as i64 + delta) as u64);
        let w = world(name, vec![odd]);
        let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
        let expected = if delta < 0 {
            matches!(error, UpdateError::Fetch(FetchError::TooLarge { .. }))
        } else {
            matches!(error, UpdateError::Size { .. })
        };
        assert!(expected, "{name}: {error}");
        nothing_installed(&w, "0.1.0-alpha.1");
    }
}

#[test]
fn the_disk_wins_over_the_record() {
    let w = world("disk", vec![Planted::new("0.1.0-alpha.1")]);
    let store = &w.updater.store;
    w.updater.install(&v("0.1.0-alpha.1")).unwrap();
    store.set_current(&v("0.1.0-alpha.1")).unwrap();
    std::fs::remove_file(store.dir(&v("0.1.0-alpha.1")).join("hata.exe")).unwrap();
    assert_eq!(store.installed()[0].health, Health::Incomplete);
    assert_eq!(store.current(), None, "a broken version is not current");
    std::fs::remove_dir_all(store.dir(&v("0.1.0-alpha.1"))).unwrap();
    assert_eq!(store.installed()[0].health, Health::Missing);
    assert!(matches!(
        store.set_current(&v("0.1.0-alpha.1")),
        Err(StoreError::NotReady(_))
    ));
    // A broken version installs again.
    assert_eq!(
        w.updater.install(&v("0.1.0-alpha.1")).unwrap().health,
        Health::Ready
    );
}

#[test]
fn an_archive_that_leaves_its_folder_is_refused() {
    let mut evil = Planted::new("0.1.0-alpha.1");
    evil.archive = zip_of(&[("hata.exe", b"x"), ("../escaped.txt", b"out")]);
    evil.digest = Some(sha256(&evil.archive));
    evil.size = Some(evil.archive.len() as u64);
    let w = world("escape", vec![evil]);
    let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
    assert!(
        matches!(error, UpdateError::Store(StoreError::Archive(_))),
        "{error}"
    );
    assert!(!w.root.join("versions").join("escaped.txt").exists());
    assert!(!w.root.join("escaped.txt").exists());
    nothing_installed(&w, "0.1.0-alpha.1");
}

#[test]
fn the_archive_is_found_by_the_name_the_manifest_gives_whatever_it_is() {
    // The client never composes a file name: a release may call its archive anything.
    let mut odd = Planted::new("0.1.0-alpha.1");
    odd.asset = "editor build #7 (any name).bin".to_owned();
    let w = world("names", vec![odd]);
    w.updater.install(&v("0.1.0-alpha.1")).unwrap();
    let record = &w.updater.store.installed()[0].record;
    assert_eq!(record.asset, "editor build #7 (any name).bin");
}

#[test]
fn a_copy_hands_the_start_to_the_current_version_and_only_then() {
    use hata_update::launch::{Decision, decide};
    let w = world(
        "launch",
        vec![Planted::new("0.1.0-alpha.1"), Planted::new("0.1.0-alpha.2")],
    );
    let store = &w.updater.store;
    let (old, new) = (v("0.1.0-alpha.1"), v("0.1.0-alpha.2"));
    let elsewhere = std::path::Path::new("/somewhere/downloaded/hata");
    // Nothing current yet: run here.
    assert_eq!(
        decide(Some(store), &old, elsewhere, false, false),
        Decision::Here
    );
    w.updater.install(&old).unwrap();
    w.updater.install(&new).unwrap();
    store.set_current(&new).unwrap();
    let new_run = store.run_path(&new).unwrap();
    // An old copy forwards to the current one.
    assert_eq!(
        decide(Some(store), &old, elsewhere, false, false),
        Decision::Forward(new_run.clone())
    );
    // Not when it was itself forwarded, told to stay, is the current version, or is that program.
    assert_eq!(
        decide(Some(store), &old, elsewhere, true, false),
        Decision::Here
    );
    assert_eq!(
        decide(Some(store), &old, elsewhere, false, true),
        Decision::Here
    );
    assert_eq!(
        decide(Some(store), &new, elsewhere, false, false),
        Decision::Here
    );
    assert_eq!(
        decide(Some(store), &old, &new_run, false, false),
        Decision::Here
    );
    // A current version whose files are gone is not forwarded to.
    std::fs::remove_dir_all(store.dir(&new)).unwrap();
    assert_eq!(
        decide(Some(store), &old, elsewhere, false, false),
        Decision::Here
    );
    assert_eq!(decide(None, &old, elsewhere, false, false), Decision::Here);
}

#[test]
fn without_a_token_files_come_from_their_public_addresses_and_spare_the_api() {
    let w = world_with("public", vec![Planted::new("0.1.0-alpha.1")], None);
    w.updater.install(&v("0.1.0-alpha.1")).unwrap();
    let api = w.api_log.lock().unwrap().clone();
    let files = w.files_log.lock().unwrap().clone();
    assert!(
        api.iter()
            .all(|s| s.path.starts_with("/repos/o/r/releases?")),
        "files went through the API: {api:?}"
    );
    let paths: Vec<&str> = files.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(
        paths,
        ["/blob/0/m", "/blob/0/a"],
        "install reads the manifest, then the archive"
    );
    assert!(api.iter().chain(&files).all(|s| s.auth.is_none()));
}

#[test]
fn a_file_name_that_is_a_path_is_refused() {
    for name in ["../escape.zip", "sub/dir.zip", "c:evil.zip", "..\\up.zip"] {
        let mut odd = Planted::new("0.1.0-alpha.1");
        odd.asset = name.to_owned();
        let w = world("pathname", vec![odd]);
        let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
        assert!(
            matches!(error, UpdateError::NotAvailable { .. }),
            "{name}: {error}"
        );
        nothing_installed(&w, "0.1.0-alpha.1");
    }
}

#[test]
fn a_ledger_written_by_a_newer_hata_is_left_alone() {
    let w = world("newer-ledger", vec![Planted::new("0.1.0-alpha.1")]);
    let ledger = w.root.join("installed.json");
    let newer = r#"{"format":"hata.installed","version":2,"installed":[],"profiles":["kept"]}"#;
    std::fs::write(&ledger, newer).unwrap();
    let error = w.updater.install(&v("0.1.0-alpha.1")).unwrap_err();
    assert!(
        matches!(error, UpdateError::Store(StoreError::NewerLedger(2))),
        "{error}"
    );
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), newer);
}

#[test]
fn a_current_version_that_cannot_start_lets_this_copy_run() {
    let missing = std::path::Path::new("/nonexistent/hata-test/hata");
    assert_eq!(hata_update::launch::forward(missing, &[]), None);
}

#[test]
fn a_saved_token_is_for_its_owner_only_even_over_a_looser_file() {
    let dir = std::env::temp_dir().join(format!("hata-token-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(hata_update::token::TOKEN_FILE);
    std::fs::write(&path, "old-token").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    hata_update::token::save_in(&dir, &Token::new(TOKEN).unwrap()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TOKEN);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the token file is {mode:o}");
    }
    assert_eq!(hata_update::token::find_in(&dir), Token::new(TOKEN));
    // As Windows editors save it: UTF-8 with a byte order mark, and UTF-16LE.
    std::fs::write(&path, format!("\u{feff}{TOKEN}\r\n")).unwrap();
    assert_eq!(hata_update::token::find_in(&dir), Token::new(TOKEN));
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(TOKEN.encode_utf16().flat_map(|u| u.to_le_bytes()))
        .collect();
    std::fs::write(&path, utf16).unwrap();
    assert_eq!(hata_update::token::find_in(&dir), Token::new(TOKEN));
    let _ = std::fs::remove_dir_all(&dir);
}
