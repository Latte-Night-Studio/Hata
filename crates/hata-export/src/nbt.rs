//! The part of Minecraft's NBT that schematics use: writing exactly, and reading back.

use std::fmt;

/// A tag's payload.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    ByteArray(Vec<u8>),
    String(String),
    /// Element type id and elements (all of that type).
    List(u8, Vec<Tag>),
    /// Named children in the order written.
    Compound(Vec<(String, Tag)>),
    IntArray(Vec<i32>),
}

impl Tag {
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(..) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
        }
    }

    /// The child `name` of a compound.
    pub fn get(&self, name: &str) -> Option<&Tag> {
        match self {
            Tag::Compound(children) => children.iter().find(|(n, _)| n == name).map(|(_, t)| t),
            _ => None,
        }
    }
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    // Schematic names are ASCII, where modified UTF-8 and UTF-8 agree.
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) {
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::ByteArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            out.extend_from_slice(v);
        }
        Tag::String(s) => write_str(out, s),
        Tag::List(kind, items) => {
            out.push(if items.is_empty() { 0 } else { *kind });
            out.extend_from_slice(&(items.len() as i32).to_be_bytes());
            items.iter().for_each(|t| write_payload(out, t));
        }
        Tag::Compound(children) => {
            for (name, child) in children {
                out.push(child.id());
                write_str(out, name);
                write_payload(out, child);
            }
            out.push(0);
        }
        Tag::IntArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            v.iter()
                .for_each(|i| out.extend_from_slice(&i.to_be_bytes()));
        }
    }
}

/// A named root tag, uncompressed.
pub fn write(name: &str, root: &Tag) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(root.id());
    write_str(&mut out, name);
    write_payload(&mut out, root);
    out
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReadError(pub String);

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NBT: {}", self.0)
    }
}

impl std::error::Error for ReadError {}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], ReadError> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.bytes.len());
        let end =
            end.ok_or_else(|| ReadError(format!("{n} bytes wanted at {}, file ends", self.at)))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ReadError> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    /// A length, refused when it is negative or longer than what is left of the file.
    fn len(&mut self, unit: usize) -> Result<usize, ReadError> {
        let n = i32::from_be_bytes(self.array()?);
        let left = self.bytes.len() - self.at;
        usize::try_from(n)
            .ok()
            .filter(|&n| n.saturating_mul(unit) <= left)
            .ok_or_else(|| ReadError(format!("length {n} at {} does not fit the file", self.at)))
    }

    fn string(&mut self) -> Result<String, ReadError> {
        let n = u16::from_be_bytes(self.array()?) as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|e| ReadError(e.to_string()))
    }

    fn payload(&mut self, id: u8, depth: usize) -> Result<Tag, ReadError> {
        if depth > 64 {
            return Err(ReadError("nested too deep".into()));
        }
        Ok(match id {
            1 => Tag::Byte(self.array::<1>()?[0] as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(i32::from_be_bytes(self.array()?)),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Int(i32::from_be_bytes(self.array()?)),
            6 => Tag::Long(i64::from_be_bytes(self.array()?)),
            7 => {
                let n = self.len(1)?;
                Tag::ByteArray(self.take(n)?.to_vec())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let kind = self.array::<1>()?[0];
                let n = self.len(1)?;
                let items = (0..n)
                    .map(|_| self.payload(kind, depth + 1))
                    .collect::<Result<_, _>>()?;
                Tag::List(kind, items)
            }
            10 => {
                let mut children = Vec::new();
                loop {
                    let kind = self.array::<1>()?[0];
                    if kind == 0 {
                        break;
                    }
                    let name = self.string()?;
                    children.push((name, self.payload(kind, depth + 1)?));
                }
                Tag::Compound(children)
            }
            11 => {
                let n = self.len(4)?;
                Tag::IntArray(
                    (0..n)
                        .map(|_| self.array().map(i32::from_be_bytes))
                        .collect::<Result<_, _>>()?,
                )
            }
            12 => {
                let n = self.len(8)?;
                let longs: Vec<Tag> = (0..n)
                    .map(|_| self.array().map(|b| Tag::Long(i64::from_be_bytes(b))))
                    .collect::<Result<_, _>>()?;
                Tag::List(4, longs)
            }
            other => return Err(ReadError(format!("unknown tag {other} at {}", self.at))),
        })
    }
}

/// The named root tag of uncompressed NBT.
pub fn read(bytes: &[u8]) -> Result<(String, Tag), ReadError> {
    let mut r = Reader { bytes, at: 0 };
    let id = r.array::<1>()?[0];
    let name = r.string()?;
    let tag = r.payload(id, 0)?;
    Ok((name, tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_written_compound_reads_back_and_writes_the_same_bytes() {
        // {"": {a: 1b, s: "hi"}} written by hand from the NBT format.
        let bytes = [
            10, 0, 0, 1, 0, 1, b'a', 1, 8, 0, 1, b's', 0, 2, b'h', b'i', 0,
        ];
        let (name, tag) = read(&bytes).unwrap();
        assert_eq!(name, "");
        assert_eq!(tag.get("a"), Some(&Tag::Byte(1)));
        assert_eq!(tag.get("s"), Some(&Tag::String("hi".into())));
        assert_eq!(write("", &tag), bytes);
    }

    #[test]
    fn a_length_past_the_end_of_the_file_is_refused_not_allocated() {
        // A byte array claiming 2 GB in a 12-byte file.
        let bytes = [10, 0, 0, 7, 0, 1, b'x', 0x7f, 0xff, 0xff, 0xff, 0];
        assert!(read(&bytes).is_err());
    }
}
