use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Command, CommandError};

/// The `format` field of every project file.
pub const FORMAT: &str = "hata.project";
/// The project format this build writes and the newest it reads.
pub const VERSION: u32 = 1;

/// A project file, version 1: the style and the journal of commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub format: String,
    pub version: u32,
    pub style: String,
    pub journal: Vec<Command>,
}

/// The fields every version keeps, read first so a newer file is refused by its version and
/// not by whatever field it added.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

#[derive(Debug)]
pub enum ProjectError {
    Json(serde_json::Error),
    Format(String),
    Version(u32),
    Style(String),
    Command { index: usize, error: CommandError },
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProjectError::Json(e) => write!(f, "not a project file: {e}"),
            ProjectError::Format(s) => write!(f, "format is {s:?}, expected {FORMAT:?}"),
            ProjectError::Version(v) => {
                write!(
                    f,
                    "project version {v} is not supported (this build reads up to {VERSION})"
                )
            }
            ProjectError::Style(s) => write!(f, "unknown style {s:?}"),
            ProjectError::Command { index, error } => {
                write!(f, "journal command {index} does not apply: {error}")
            }
        }
    }
}

impl std::error::Error for ProjectError {}

impl Project {
    pub fn new(style: &str, journal: Vec<Command>) -> Self {
        Project {
            format: FORMAT.to_owned(),
            version: VERSION,
            style: style.to_owned(),
            journal,
        }
    }

    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let header: Header = serde_json::from_str(text).map_err(ProjectError::Json)?;
        if header.format != FORMAT {
            return Err(ProjectError::Format(header.format));
        }
        if header.version != VERSION {
            return Err(ProjectError::Version(header.version));
        }
        serde_json::from_str(text).map_err(ProjectError::Json)
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).expect("a project always serializes");
        text.push('\n');
        text
    }
}
