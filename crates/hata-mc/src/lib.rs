//! What Hata knows about Minecraft: whether a block state is one the game has, judged by the
//! game's own report (`java -DbundlerMainClass=net.minecraft.data.Main -jar <client or server
//! jar> --reports` writes `generated/reports/blocks.json`), and what a block looks like, read
//! from the client jar the user already has ([`find_client_jar`], [`Assets`]). Both are
//! Mojang's data: read on the user's machine, never shipped (`CONCEPT.md`).

mod assets;
mod jar;

pub use assets::{AssetError, Assets, BlockLook, Pixels, SIDES, SideLook, TEXTURE_SIZE, frame};
pub use jar::{
    ClientJar, JAR_VARIABLE, Launcher, PACKS_VARIABLE, choose_jar, find_client_jar, newest,
    packs_from, release, resource_packs,
};

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    properties: BTreeMap<String, Vec<String>>,
}

/// The blocks of one Minecraft version and the properties each takes.
pub struct BlockReport {
    blocks: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

/// What the report says about one state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The block exists and every property is given with an allowed value.
    Valid,
    /// Valid, but some properties are left out (the game fills in its defaults).
    Partial(Vec<String>),
    Invalid(String),
}

#[derive(Debug)]
pub struct ReportError(pub String);

impl fmt::Display for ReportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "blocks report: {}", self.0)
    }
}

impl std::error::Error for ReportError {}

impl BlockReport {
    pub fn from_json(text: &str) -> Result<Self, ReportError> {
        let entries: BTreeMap<String, Entry> =
            serde_json::from_str(text).map_err(|e| ReportError(e.to_string()))?;
        if entries.is_empty() {
            return Err(ReportError("no blocks in it".into()));
        }
        Ok(BlockReport {
            blocks: entries
                .into_iter()
                .map(|(k, v)| (k, v.properties))
                .collect(),
        })
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Judge `minecraft:name[key=value,…]`.
    pub fn check(&self, state: &str) -> Verdict {
        let (id, props) = match state.split_once('[') {
            Some((id, rest)) => match rest.strip_suffix(']') {
                Some(props) => (id, props),
                None => return Verdict::Invalid("unclosed properties".into()),
            },
            None => (state, ""),
        };
        let id = if id.contains(':') {
            id.to_owned()
        } else {
            format!("minecraft:{id}")
        };
        let Some(allowed) = self.blocks.get(&id) else {
            return Verdict::Invalid(format!("no block {id}"));
        };
        let mut given = Vec::new();
        for pair in props.split(',').filter(|p| !p.is_empty()) {
            let Some((key, value)) = pair.split_once('=') else {
                return Verdict::Invalid(format!("{pair:?} is not key=value"));
            };
            match allowed.get(key) {
                None => return Verdict::Invalid(format!("{id} has no property {key}")),
                Some(values) if !values.iter().any(|v| v == value) => {
                    return Verdict::Invalid(format!(
                        "{id}: {key}={value} (allowed: {})",
                        values.join(", ")
                    ));
                }
                _ => {}
            }
            if given.contains(&key) {
                return Verdict::Invalid(format!("{key} given twice"));
            }
            given.push(key);
        }
        let missing: Vec<String> = allowed
            .keys()
            .filter(|k| !given.contains(&k.as_str()))
            .cloned()
            .collect();
        if missing.is_empty() {
            Verdict::Valid
        } else {
            Verdict::Partial(missing)
        }
    }
}
