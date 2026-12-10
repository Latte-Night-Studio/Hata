//! The editor's «Оновлення» section: what the updater (`hata-update`, `docs/updates.md`) does,
//! for a person. Everything that touches the network or the disk runs off the window's thread;
//! the token is taken from the clipboard and never shown.

use std::path::PathBuf;

use gpui::SharedString;
use hata_update::github::GitHub;
use hata_update::store::Store;
use hata_update::{Availability, Updater, token};
use semver::Version;

/// The repository Hata's releases come from.
pub const REPO: &str = "Latte-Night-Studio/Hata";

/// A release as the section lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub version: Version,
    pub channel: String,
    /// It has a build for this machine that this copy can install.
    pub installable: bool,
    /// Why not, when it is not.
    pub why: Option<String>,
    pub installed: bool,
    pub current: bool,
}

/// Where updates come from and go: the release API and repository, the data folder, and the
/// platform keys. The real ones by default; tests point it at a stand-in.
#[derive(Clone, Debug)]
pub struct Place {
    pub api: String,
    pub repo: String,
    pub data: Option<PathBuf>,
    /// Platform keys instead of this build's own (`None`: this build's).
    pub keys: Option<Vec<String>>,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            api: hata_update::github::API.to_owned(),
            repo: REPO.to_owned(),
            data: token::data_dir(),
            keys: None,
        }
    }
}

/// What the section shows.
#[derive(Default)]
pub struct Updates {
    pub place: Place,
    /// What is running now, if anything.
    pub busy: Option<SharedString>,
    pub rows: Vec<Row>,
    pub checked: bool,
    pub message: Option<SharedString>,
    /// A version just made current, which a restart would open.
    pub restart_into: Option<Version>,
}

/// The updater for `place`: its releases and its store.
fn updater(place: &Place) -> Result<Updater, String> {
    let root = place
        .data
        .as_ref()
        .ok_or("this system has no data folder")?;
    let store = Store::open(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let updater = Updater::new(
        GitHub::with_api(&place.api, &place.repo, token::find()),
        store,
    );
    Ok(match &place.keys {
        Some(keys) => updater.with_keys(keys.clone()),
        None => updater,
    })
}

/// The releases, newest first. Blocking: run it off the window's thread.
pub fn list(place: &Place) -> Result<Vec<Row>, String> {
    let rows = updater(place)?
        .list()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|a| {
            let why = match &a.availability {
                Availability::Ready(_) => None,
                Availability::NoBuild => Some("немає збірки для цієї системи".to_owned()),
                Availability::NeedsNewerClient(w) | Availability::Unreadable(w) => Some(w.clone()),
            };
            Row {
                installable: why.is_none(),
                why,
                channel: a.channel.unwrap_or_default(),
                installed: a.installed,
                current: a.current,
                version: a.version,
            }
        })
        .collect();
    Ok(rows)
}

/// Install `version` if it is not installed yet, and make it current. Blocking.
pub fn install_and_use(place: &Place, version: &Version) -> Result<(), String> {
    let updater = updater(place)?;
    if updater.store.run_path(version).is_none() {
        updater.install(version).map_err(|e| e.to_string())?;
    }
    updater
        .store
        .set_current(version)
        .map_err(|e| e.to_string())
}

/// The program of the current version, if one is installed and whole.
pub fn current_program(place: &Place) -> Option<PathBuf> {
    let store = Store::existing(place.data.clone()?)?;
    store.run_path(&store.current()?)
}

/// Keep a token taken from the clipboard. Returns where it went.
pub fn save_token(text: &str) -> Result<PathBuf, String> {
    let token = token::Token::new(text).ok_or("у буфері обміну немає токена")?;
    token::save(&token).map_err(|e| e.to_string())
}
