//! Exports of a town's blocks. Every export of the same blocks is the same file, byte for byte
//! (`CONCEPT.md`, «Пропозиції»): the palette is ordered, the NBT is written field by field in a
//! fixed order, and gzip carries no time.

pub mod nbt;
pub mod schem;
