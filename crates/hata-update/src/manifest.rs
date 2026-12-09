//! The release manifest, format `hata.release`, version 1 (`docs/updates.md`).

use std::fmt;

use serde::{Deserialize, Serialize};

/// The file name every release carries its manifest under. Never changes.
pub const MANIFEST_ASSET: &str = "hata-manifest.json";
/// The `format` field of a manifest.
pub const FORMAT: &str = "hata.release";
/// The manifest version this client reads.
pub const VERSION: u32 = 1;
/// A manifest larger than this is not a manifest.
pub const MAX_BYTES: u64 = 1 << 20;

/// What a release says about itself. Fields this client does not know are ignored, so a
/// release may add some without breaking it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub release: semver::Version,
    pub channel: String,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    pub components: Vec<Component>,
}

/// One file of a release and what it is for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Component {
    /// What it is: `editor`, `launcher`, …
    pub id: String,
    /// The platform keys it serves (`docs/updates.md`, «Маніфест»).
    pub platforms: Vec<String>,
    /// The release file that holds it.
    pub asset: String,
    /// Its exact size in bytes.
    pub size: u64,
    /// Its SHA-256 as hex. Optional in the type only so that a missing digest is reported as
    /// such; the client never installs without one.
    #[serde(default)]
    pub sha256: Option<String>,
    /// How it is packed: `zip` is the one this client unpacks.
    pub archive: String,
    /// The program to start, a relative path inside the archive.
    pub run: String,
}

#[derive(Debug)]
pub enum ManifestError {
    Json(serde_json::Error),
    /// Not a Hata release manifest.
    Format(String),
    /// A newer manifest version: this client is too old to read it.
    Newer(u32),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Json(e) => write!(f, "not a release manifest: {e}"),
            ManifestError::Format(s) => write!(f, "format is {s:?}, expected {FORMAT:?}"),
            ManifestError::Newer(v) => {
                write!(
                    f,
                    "manifest version {v} needs a newer Hata (this one reads {VERSION})"
                )
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// The fields every manifest version keeps, read before the rest.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

impl Manifest {
    pub fn from_json(text: &str) -> Result<Self, ManifestError> {
        let header: Header = serde_json::from_str(text).map_err(ManifestError::Json)?;
        if header.format != FORMAT {
            return Err(ManifestError::Format(header.format));
        }
        if header.version > VERSION {
            return Err(ManifestError::Newer(header.version));
        }
        serde_json::from_str(text).map_err(ManifestError::Json)
    }

    /// The component `id` for this client: the first of `keys` (most specific first) that a
    /// component serves.
    pub fn component(&self, id: &str, keys: &[String]) -> Option<&Component> {
        keys.iter().find_map(|key| {
            self.components
                .iter()
                .find(|c| c.id == id && c.platforms.iter().any(|p| p == key))
        })
    }
}
