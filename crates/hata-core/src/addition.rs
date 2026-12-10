//! Additions to a house's walls (M5): a porch, an awning, outside stairs. Each stands on one
//! wall side of one module; the generator builds it (`docs/building.md`, R-PORCH, R-AWNING,
//! R-STAIRS).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Cell, Face};

/// A horizontal side of a module, named as Minecraft names directions (north is −Z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    North,
    South,
    East,
    West,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::North, Side::South, Side::East, Side::West];

    pub fn face(self) -> Face {
        match self {
            Side::North => Face::NegZ,
            Side::South => Face::PosZ,
            Side::East => Face::PosX,
            Side::West => Face::NegX,
        }
    }

    /// The side a face looks to; `None` for up and down.
    pub fn of(face: Face) -> Option<Side> {
        Side::ALL.into_iter().find(|s| s.face() == face)
    }
}

/// What stands against a wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Addition {
    /// A floor before the wall with posts, a railing and a small roof; the door goes there.
    /// Ground floor only.
    Porch,
    /// A short roof over the wall's windows. Any floor.
    Awning,
    /// A stair run along the wall to a door on the floor above. Ground floor, under a module.
    Stairs,
}

/// The additions of a town, by the wall they stand on. One per wall side.
pub type Additions = BTreeMap<(Cell, Side), Addition>;
