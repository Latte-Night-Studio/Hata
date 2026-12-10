//! Versions installed side by side (`docs/updates.md`, «Розкладка на диску»).
//!
//! `versions/<version>/` holds each version whole; `installed.json` records what was installed
//! and from which file; `current` names the active version. The records are claims about the
//! disk: every read reconciles them with it, and the disk wins.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use serde::{Deserialize, Serialize};

const LEDGER: &str = "installed.json";
const LEDGER_FORMAT: &str = "hata.installed";
const LEDGER_VERSION: u32 = 1;
const CURRENT: &str = "current";
const VERSIONS: &str = "versions";
const DOWNLOADS: &str = "downloads";
/// The unpacked size an archive may reach.
const MAX_UNPACKED: u64 = 4 << 30;

/// What was installed: the version, the release file it came from, that file's digest, and
/// the program to start inside the version's folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub version: Version,
    pub asset: String,
    pub sha256: String,
    pub run: String,
}

/// What the disk says about a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// The folder and its program are there.
    Ready,
    /// The version's folder is gone.
    Missing,
    /// The folder is there, its program is not.
    Incomplete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub record: Record,
    pub health: Health,
}

#[derive(Default, Serialize, Deserialize)]
struct Ledger {
    format: String,
    version: u32,
    installed: Vec<Record>,
}

#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    /// The version is installed and whole already.
    AlreadyInstalled(Version),
    /// The version is not installed, or its files are gone.
    NotReady(Version),
    /// The archive cannot be read, or packs a file outside its folder.
    Archive(String),
    /// The program the manifest names is not in the archive.
    RunMissing(String),
    /// `installed.json` was written by a newer Hata; this one leaves it alone.
    NewerLedger(u32),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "{e}"),
            StoreError::AlreadyInstalled(v) => write!(f, "{v} is installed already"),
            StoreError::NotReady(v) => write!(f, "{v} is not installed, or its files are gone"),
            StoreError::Archive(e) => write!(f, "archive: {e}"),
            StoreError::RunMissing(run) => write!(f, "the archive has no {run}"),
            StoreError::NewerLedger(v) => write!(
                f,
                "installed.json is version {v}, written by a newer Hata; install with that one"
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// One file name with nothing that could make it a path, on any system.
pub fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0'])
        && is_inside(Path::new(name))
}

/// A relative path with no `..`, no root and no prefix: one that stays inside a folder.
fn is_inside(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join(VERSIONS))?;
        fs::create_dir_all(root.join(DOWNLOADS))?;
        Ok(Store { root })
    }

    /// The store at `root` if one was ever made there; nothing is created.
    pub fn existing(root: PathBuf) -> Option<Self> {
        root.join(VERSIONS).is_dir().then_some(Store { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of a version.
    pub fn dir(&self, version: &Version) -> PathBuf {
        self.root.join(VERSIONS).join(version.to_string())
    }

    /// Where downloads are kept until they are checked and unpacked.
    pub fn downloads(&self) -> PathBuf {
        self.root.join(DOWNLOADS)
    }

    /// The ledger as recorded. An unreadable one claims nothing (the folders are still on disk);
    /// one written by a newer Hata is read for what this one understands but never rewritten.
    fn ledger(&self) -> Ledger {
        let read = fs::read_to_string(self.root.join(LEDGER)).ok();
        let ledger = read.and_then(|text| serde_json::from_str::<Ledger>(&text).ok());
        ledger
            .filter(|l| l.format == LEDGER_FORMAT)
            .unwrap_or_default()
    }

    /// Whether this copy may rewrite the ledger: not when a newer Hata wrote it, whose records
    /// this one would drop.
    fn ledger_writable(&self) -> Result<(), StoreError> {
        let ledger = self.ledger();
        if ledger.version > LEDGER_VERSION {
            return Err(StoreError::NewerLedger(ledger.version));
        }
        Ok(())
    }

    fn write_ledger(&self, installed: Vec<Record>) -> io::Result<()> {
        let ledger = Ledger {
            format: LEDGER_FORMAT.into(),
            version: LEDGER_VERSION,
            installed,
        };
        let text = serde_json::to_string_pretty(&ledger).expect("a ledger serializes");
        write_durably(&self.root, LEDGER, text.as_bytes())
    }

    fn health(&self, record: &Record) -> Health {
        let dir = self.dir(&record.version);
        if !dir.is_dir() {
            Health::Missing
        } else if !dir.join(&record.run).is_file() {
            Health::Incomplete
        } else {
            Health::Ready
        }
    }

    /// Every recorded version with what the disk says about it, newest first.
    pub fn installed(&self) -> Vec<Installed> {
        let mut all: Vec<Installed> = self
            .ledger()
            .installed
            .into_iter()
            .map(|record| Installed {
                health: self.health(&record),
                record,
            })
            .collect();
        all.sort_by(|a, b| b.record.version.cmp(&a.record.version));
        all
    }

    fn ready(&self, version: &Version) -> Option<Record> {
        self.installed()
            .into_iter()
            .find(|i| &i.record.version == version && i.health == Health::Ready)
            .map(|i| i.record)
    }

    /// Unpack a checked archive as `record.version`. The folder appears whole or not at all.
    pub fn install_zip(&self, record: Record, archive: &Path) -> Result<Installed, StoreError> {
        if self.ready(&record.version).is_some() {
            return Err(StoreError::AlreadyInstalled(record.version));
        }
        self.ledger_writable()?;
        if !is_inside(Path::new(&record.run)) {
            return Err(StoreError::Archive(format!(
                "program path {:?} leaves the folder",
                record.run
            )));
        }
        let partial = self
            .root
            .join(VERSIONS)
            .join(format!(".partial-{}", record.version));
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        let unpacked = unpack_zip(archive, &partial);
        if let Err(e) = unpacked {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }
        if !partial.join(&record.run).is_file() {
            let _ = fs::remove_dir_all(&partial);
            return Err(StoreError::RunMissing(record.run));
        }
        let dir = self.dir(&record.version);
        if dir.exists() {
            // A broken earlier attempt of the same version.
            fs::remove_dir_all(&dir)?;
        }
        fs::rename(&partial, &dir)?;
        let mut records: Vec<Record> = self
            .ledger()
            .installed
            .into_iter()
            .filter(|r| r.version != record.version)
            .collect();
        records.push(record.clone());
        self.write_ledger(records)?;
        Ok(Installed {
            health: self.health(&record),
            record,
        })
    }

    /// The active version, if it is still whole on disk.
    pub fn current(&self) -> Option<Version> {
        let text = fs::read_to_string(self.root.join(CURRENT)).ok()?;
        let version = Version::parse(text.trim()).ok()?;
        self.ready(&version).map(|r| r.version)
    }

    /// Make an installed, whole version the active one.
    pub fn set_current(&self, version: &Version) -> Result<(), StoreError> {
        if self.ready(version).is_none() {
            return Err(StoreError::NotReady(version.clone()));
        }
        write_durably(&self.root, CURRENT, version.to_string().as_bytes())?;
        Ok(())
    }

    /// The program of an installed, whole version.
    pub fn run_path(&self, version: &Version) -> Option<PathBuf> {
        self.ready(version).map(|r| self.dir(version).join(r.run))
    }
}

/// Replace `dir/name` with `bytes` so that after a crash it holds either the old or the new
/// content: a synced temporary file renamed over it.
fn write_durably(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    let partial = dir.join(format!("{name}.partial"));
    let mut file = fs::File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&partial, dir.join(name))?;
    #[cfg(unix)]
    if let Ok(folder) = fs::File::open(dir) {
        let _ = folder.sync_all();
    }
    Ok(())
}

fn unpack_zip(archive: &Path, into: &Path) -> Result<(), StoreError> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| StoreError::Archive(e.to_string()))?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| StoreError::Archive(e.to_string()))?;
        let name = entry
            .name()
            .map(|n| n.into_owned())
            .unwrap_or_else(|_| format!("entry {i}"));
        let relative = entry
            .enclosed_name()
            .filter(|p| is_inside(p))
            .ok_or_else(|| StoreError::Archive(format!("{name:?} leaves the folder")))?;
        let path = into.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&path)?;
        let left = MAX_UNPACKED - total;
        let copied = io::copy(&mut (&mut entry).take(left + 1), &mut out)?;
        total += copied;
        if total > MAX_UNPACKED {
            return Err(StoreError::Archive(format!(
                "unpacks to more than {MAX_UNPACKED} bytes"
            )));
        }
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode & 0o755))?;
        }
    }
    Ok(())
}

use std::io::Read as _;
