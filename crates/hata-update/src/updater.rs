use std::fmt;
use std::fs;
use std::io::{self, Write};

use semver::Version;
use sha2::{Digest, Sha256};

use crate::github::{FetchError, GitHub, Release};
use crate::manifest::{self, Component, MANIFEST_ASSET, Manifest, ManifestError};
use crate::platform;
use crate::store::{Health, Installed, Record, Store, StoreError};

/// The component of a release that the editor is.
pub const EDITOR: &str = "editor";

/// Whether a release can be installed here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    /// Its manifest names a file for this platform.
    Ready(Component),
    /// The release has no build for this platform.
    NoBuild,
    /// Its manifest is newer than this client reads.
    NeedsNewerClient(String),
    /// Its manifest could not be fetched or read, or does not match its tag.
    Unreadable(String),
}

/// A release as the update list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Available {
    pub version: Version,
    pub tag: String,
    pub prerelease: bool,
    pub channel: Option<String>,
    pub published: Option<String>,
    pub notes: Option<String>,
    pub availability: Availability,
    pub installed: bool,
    pub current: bool,
}

#[derive(Debug)]
pub enum UpdateError {
    Fetch(FetchError),
    /// No release of that version, or none this client can install.
    NotAvailable {
        version: Version,
        why: String,
    },
    /// The release did not publish a digest for the file; it is not installed unchecked.
    NoDigest(String),
    /// The file is not the one the manifest describes.
    Digest {
        asset: String,
        expected: String,
        actual: String,
    },
    Size {
        asset: String,
        expected: u64,
        actual: u64,
    },
    Store(StoreError),
    Io(io::Error),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UpdateError::Fetch(e) => write!(f, "{e}"),
            UpdateError::NotAvailable { version, why } => {
                write!(f, "{version} cannot be installed: {why}")
            }
            UpdateError::NoDigest(a) => {
                write!(f, "the release published no digest for {a}; not installed")
            }
            UpdateError::Digest {
                asset,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "{asset} is not the published file: SHA-256 {actual}, expected {expected}"
                )
            }
            UpdateError::Size {
                asset,
                expected,
                actual,
            } => {
                write!(f, "{asset} has {actual} bytes, the release says {expected}")
            }
            UpdateError::Store(e) => write!(f, "{e}"),
            UpdateError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<FetchError> for UpdateError {
    fn from(e: FetchError) -> Self {
        UpdateError::Fetch(e)
    }
}

impl From<StoreError> for UpdateError {
    fn from(e: StoreError) -> Self {
        UpdateError::Store(e)
    }
}

impl From<io::Error> for UpdateError {
    fn from(e: io::Error) -> Self {
        UpdateError::Io(e)
    }
}

/// A file that hashes what is written to it.
struct Hashing {
    file: fs::File,
    hasher: Sha256,
}

impl Write for Hashing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.file.write(bytes)?;
        self.hasher.update(&bytes[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Releases on GitHub and the versions on this disk, together.
pub struct Updater {
    pub github: GitHub,
    pub store: Store,
    keys: Vec<String>,
    component: String,
}

impl Updater {
    pub fn new(github: GitHub, store: Store) -> Self {
        Updater {
            github,
            store,
            keys: platform::keys(),
            component: EDITOR.to_owned(),
        }
    }

    /// Ask for another platform's keys (to look at what a release offers elsewhere, and in tests).
    pub fn with_keys(mut self, keys: Vec<String>) -> Self {
        self.keys = keys;
        self
    }

    fn availability(&self, release: &Release) -> Option<(Option<Manifest>, Availability)> {
        let asset = release.asset(MANIFEST_ASSET)?;
        let text = match self.github.fetch_text(asset, manifest::MAX_BYTES) {
            Ok(text) => text,
            Err(e) => return Some((None, Availability::Unreadable(e.to_string()))),
        };
        let manifest = match Manifest::from_json(&text) {
            Ok(m) => m,
            Err(e @ ManifestError::Newer(_)) => {
                return Some((None, Availability::NeedsNewerClient(e.to_string())));
            }
            Err(e) => return Some((None, Availability::Unreadable(e.to_string()))),
        };
        if release.tag_name != format!("v{}", manifest.release) {
            let why = format!(
                "tag {} does not match manifest release {}",
                release.tag_name, manifest.release
            );
            return Some((Some(manifest), Availability::Unreadable(why)));
        }
        let availability = match manifest.component(&self.component, &self.keys) {
            Some(component) => Availability::Ready(component.clone()),
            None => Availability::NoBuild,
        };
        Some((Some(manifest), availability))
    }

    /// Every release that carries a manifest, newest first, with what this copy can do with it.
    pub fn list(&self) -> Result<Vec<Available>, UpdateError> {
        let installed: Vec<Version> = self
            .store
            .installed()
            .into_iter()
            .filter(|i| i.health == Health::Ready)
            .map(|i| i.record.version)
            .collect();
        let current = self.store.current();
        let mut list = Vec::new();
        for release in self.github.releases()? {
            let Some((manifest, availability)) = self.availability(&release) else {
                continue;
            };
            let version = match &manifest {
                Some(m) => m.release.clone(),
                None => match Version::parse(release.tag_name.trim_start_matches('v')) {
                    Ok(v) => v,
                    Err(_) => continue,
                },
            };
            list.push(Available {
                installed: installed.contains(&version),
                current: current.as_ref() == Some(&version),
                tag: release.tag_name.clone(),
                prerelease: release.prerelease,
                channel: manifest.as_ref().map(|m| m.channel.clone()),
                published: manifest.as_ref().and_then(|m| m.published.clone()),
                notes: manifest.as_ref().and_then(|m| m.notes.clone()),
                availability,
                version,
            });
        }
        list.sort_by(|a, b| b.version.cmp(&a.version));
        Ok(list)
    }

    /// Download, check and install one version beside the others. The current version is not
    /// changed: that is [`Store::set_current`].
    pub fn install(&self, version: &Version) -> Result<Installed, UpdateError> {
        let not = |why: &str| UpdateError::NotAvailable {
            version: version.clone(),
            why: why.to_owned(),
        };
        let releases = self.github.releases()?;
        let release = releases
            .iter()
            .find(|r| r.tag_name == format!("v{version}"))
            .ok_or_else(|| not("there is no such release"))?;
        let component = match self.availability(release) {
            None => return Err(not("the release has no manifest")),
            Some((_, Availability::Ready(component))) => component,
            Some((_, Availability::NoBuild)) => return Err(not("no build for this platform")),
            Some((_, Availability::NeedsNewerClient(why)))
            | Some((_, Availability::Unreadable(why))) => {
                return Err(not(&why));
            }
        };
        if component.archive != "zip" {
            return Err(not(&format!(
                "packed as {:?}, which needs a newer Hata",
                component.archive
            )));
        }
        let expected = component
            .sha256
            .clone()
            .ok_or_else(|| UpdateError::NoDigest(component.asset.clone()))?;
        let asset = release
            .asset(&component.asset)
            .ok_or_else(|| not(&format!("the release has no file {}", component.asset)))?;
        // The asset name becomes a file name here: it must be one plain name.
        if !crate::store::is_plain_name(&component.asset) {
            return Err(not(&format!(
                "file name {:?} is not a plain name",
                component.asset
            )));
        }
        let part = self
            .store
            .downloads()
            .join(format!("{}.part", component.asset));
        let result = self
            .download_checked(asset, &component, &expected, &part)
            .and_then(|()| {
                let record = Record {
                    version: version.clone(),
                    asset: component.asset.clone(),
                    sha256: expected.to_ascii_lowercase(),
                    run: component.run.clone(),
                };
                Ok(self.store.install_zip(record, &part)?)
            });
        let _ = fs::remove_file(&part);
        result
    }

    fn download_checked(
        &self,
        asset: &crate::github::Asset,
        component: &Component,
        expected: &str,
        part: &std::path::Path,
    ) -> Result<(), UpdateError> {
        let mut sink = Hashing {
            file: fs::File::create(part)?,
            hasher: Sha256::new(),
        };
        let got = self.github.download(asset, component.size, &mut sink)?;
        sink.flush()?;
        if got != component.size {
            return Err(UpdateError::Size {
                asset: component.asset.clone(),
                expected: component.size,
                actual: got,
            });
        }
        let actual = hex(&sink.hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(UpdateError::Digest {
                asset: component.asset.clone(),
                expected: expected.to_owned(),
                actual,
            });
        }
        Ok(())
    }
}
