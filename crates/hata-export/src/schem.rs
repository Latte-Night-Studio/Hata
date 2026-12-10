//! Sponge schematics (`.schem`), versions 2 and 3: what WorldEdit and most tools read.
//!
//! Blocks fill the bounding box of the town, air where there is nothing; the index of a block is
//! `x + z·Width + y·Width·Length`. The palette lists air first, then every other state in
//! name order, so the same blocks always give the same ids.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use hata_gen::Volume;

use crate::nbt::{self, Tag};

pub const AIR: &str = "minecraft:air";

/// Minecraft 26.3's data version (`world_version` in its client jar's `version.json`): what an
/// export says it was made for unless told otherwise. One place for the editor and the CLI.
pub const DEFAULT_DATA_VERSION: i32 = 5023;

/// Which version of the format to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Sponge v2: the root compound is the schematic.
    V2,
    /// Sponge v3: the schematic is the child `Schematic` of an unnamed root; WorldEdit 7.3+.
    V3,
}

/// What a schematic holds, read back or about to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schematic {
    pub version: i32,
    pub data_version: i32,
    pub size: [u16; 3],
    pub offset: [i32; 3],
    pub palette: Vec<String>,
    /// Palette index of every position, in index order.
    pub blocks: Vec<u32>,
}

#[derive(Debug)]
pub enum SchemError {
    /// The town is wider, taller or longer than a schematic can say (65 535).
    TooLarge([i64; 3]),
    Nbt(nbt::ReadError),
    Gzip(String),
    /// A field is missing or of the wrong kind, or the block data does not match the size.
    Format(String),
}

impl fmt::Display for SchemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemError::TooLarge(s) => write!(
                f,
                "{}×{}×{} blocks is larger than a schematic holds",
                s[0], s[1], s[2]
            ),
            SchemError::Nbt(e) => write!(f, "{e}"),
            SchemError::Gzip(e) => write!(f, "gzip: {e}"),
            SchemError::Format(e) => write!(f, "not a Sponge schematic: {e}"),
        }
    }
}

impl std::error::Error for SchemError {}

fn varint(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

impl Schematic {
    /// The blocks of a town, in its bounding box, with Minecraft's `data_version`.
    pub fn from_volume(volume: &Volume, data_version: i32) -> Result<Self, SchemError> {
        let Some((lo, hi)) = volume.bounds() else {
            return Ok(Schematic {
                version: 3,
                data_version,
                size: [0, 0, 0],
                offset: [0, 0, 0],
                palette: vec![AIR.into()],
                blocks: vec![],
            });
        };
        let size = [0, 1, 2].map(|i| (hi[i] - lo[i]) as i64 + 1);
        if size.iter().any(|&s| s > u16::MAX as i64) {
            return Err(SchemError::TooLarge(size));
        }
        let [w, h, l] = size.map(|s| s as usize);
        let states: BTreeSet<&str> = volume
            .iter()
            .map(|(_, s)| s)
            .filter(|s| *s != AIR)
            .collect();
        let palette: Vec<String> = std::iter::once(AIR.to_owned())
            .chain(states.into_iter().map(str::to_owned))
            .collect();
        let mut blocks = vec![0u32; w * h * l];
        for (at, state) in volume.iter() {
            let (x, y, z) = (
                (at[0] - lo[0]) as usize,
                (at[1] - lo[1]) as usize,
                (at[2] - lo[2]) as usize,
            );
            let id = palette.binary_search_by(|p| {
                // Air sorts first by construction; the rest are in name order.
                if p == AIR {
                    std::cmp::Ordering::Less
                } else {
                    p.as_str().cmp(state)
                }
            });
            let id = if state == AIR {
                0
            } else {
                id.expect("every state is in the palette")
            };
            blocks[x + z * w + y * w * l] = id as u32;
        }
        Ok(Schematic {
            version: 3,
            data_version,
            size: size.map(|s| s as u16),
            offset: lo,
            palette,
            blocks,
        })
    }

    fn block_data(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.blocks.len());
        self.blocks.iter().for_each(|&b| varint(&mut data, b));
        data
    }

    fn palette_tag(&self) -> Tag {
        Tag::Compound(
            self.palette
                .iter()
                .enumerate()
                .map(|(i, s)| (s.clone(), Tag::Int(i as i32)))
                .collect(),
        )
    }

    /// The file: gzip-compressed NBT, the same bytes for the same blocks.
    pub fn write(&self, format: Format) -> Vec<u8> {
        let [w, h, l] = self.size.map(|s| Tag::Short(s as i16));
        let offset = Tag::IntArray(self.offset.to_vec());
        let data = Tag::ByteArray(self.block_data());
        let bytes = match format {
            Format::V2 => nbt::write(
                "Schematic",
                &Tag::Compound(vec![
                    ("Version".into(), Tag::Int(2)),
                    ("DataVersion".into(), Tag::Int(self.data_version)),
                    ("Width".into(), w),
                    ("Height".into(), h),
                    ("Length".into(), l),
                    ("Offset".into(), offset),
                    ("PaletteMax".into(), Tag::Int(self.palette.len() as i32)),
                    ("Palette".into(), self.palette_tag()),
                    ("BlockData".into(), data),
                ]),
            ),
            Format::V3 => nbt::write(
                "",
                &Tag::Compound(vec![(
                    "Schematic".into(),
                    Tag::Compound(vec![
                        ("Version".into(), Tag::Int(3)),
                        ("DataVersion".into(), Tag::Int(self.data_version)),
                        ("Width".into(), w),
                        ("Height".into(), h),
                        ("Length".into(), l),
                        ("Offset".into(), offset),
                        (
                            "Blocks".into(),
                            Tag::Compound(vec![
                                ("Palette".into(), self.palette_tag()),
                                ("Data".into(), data),
                            ]),
                        ),
                    ]),
                )]),
            ),
        };
        // No file name, time 0, a fixed level: nothing in the header changes between runs.
        let mut gz = GzEncoder::new(Vec::new(), Compression::new(9));
        gz.write_all(&bytes).expect("writing to memory");
        gz.finish().expect("writing to memory")
    }

    /// Read a v2 or v3 schematic, gzip-compressed or not. Refuses block data that does not
    /// decode to exactly Width·Height·Length entries or points past the palette.
    pub fn read(file: &[u8]) -> Result<Self, SchemError> {
        let raw = if file.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            GzDecoder::new(file)
                .read_to_end(&mut out)
                .map_err(|e| SchemError::Gzip(e.to_string()))?;
            out
        } else {
            file.to_vec()
        };
        let (_, root) = nbt::read(&raw).map_err(SchemError::Nbt)?;
        let s = root
            .get("Schematic")
            .filter(|t| t.get("Version").is_some())
            .unwrap_or(&root);
        let bad = |what: &str| SchemError::Format(what.to_owned());
        let int = |t: Option<&Tag>, what: &str| match t {
            Some(Tag::Int(v)) => Ok(*v),
            _ => Err(bad(what)),
        };
        let short = |name: &str| match s.get(name) {
            Some(Tag::Short(v)) => Ok(*v as u16),
            _ => Err(bad(name)),
        };
        let version = int(s.get("Version"), "Version")?;
        let data_version = int(s.get("DataVersion"), "DataVersion")?;
        let size = [short("Width")?, short("Height")?, short("Length")?];
        let offset = match s.get("Offset") {
            Some(Tag::IntArray(v)) if v.len() == 3 => [v[0], v[1], v[2]],
            None => [0, 0, 0],
            _ => return Err(bad("Offset")),
        };
        let (palette_tag, data) = if version >= 3 {
            let b = s.get("Blocks").ok_or_else(|| bad("Blocks"))?;
            (b.get("Palette"), b.get("Data"))
        } else {
            (s.get("Palette"), s.get("BlockData"))
        };
        let Some(Tag::Compound(entries)) = palette_tag else {
            return Err(bad("Palette"));
        };
        let mut palette = vec![String::new(); entries.len()];
        for (name, id) in entries {
            let id = int(Some(id), "Palette id")?;
            let slot = palette
                .get_mut(id as usize)
                .ok_or_else(|| bad("Palette id out of range"))?;
            *slot = name.clone();
        }
        let Some(Tag::ByteArray(data)) = data else {
            return Err(bad("block data"));
        };
        let count = size.iter().map(|&s| s as usize).product::<usize>();
        let mut blocks = Vec::with_capacity(count.min(data.len()));
        let (mut value, mut shift) = (0u32, 0);
        for &byte in data {
            value |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                if value as usize >= palette.len() {
                    return Err(bad("a block points past the palette"));
                }
                blocks.push(value);
                (value, shift) = (0, 0);
            } else {
                shift += 7;
                if shift > 28 {
                    return Err(bad("a varint is too long"));
                }
            }
        }
        if blocks.len() != count || shift != 0 {
            return Err(bad(&format!(
                "{} blocks for a {}×{}×{} box",
                blocks.len(),
                size[0],
                size[1],
                size[2]
            )));
        }
        Ok(Schematic {
            version,
            data_version,
            size,
            offset,
            palette,
            blocks,
        })
    }

    /// Every block that is not air, with its world position.
    pub fn solid(&self) -> impl Iterator<Item = ([i32; 3], &str)> + '_ {
        let [w, _, l] = self.size.map(|s| s as usize);
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| self.palette[**b as usize] != AIR)
            .map(move |(i, &b)| {
                let (x, z, y) = (i % w, (i / w) % l, i / (w * l));
                let p = [
                    self.offset[0] + x as i32,
                    self.offset[1] + y as i32,
                    self.offset[2] + z as i32,
                ];
                (p, self.palette[b as usize].as_str())
            })
    }
}
