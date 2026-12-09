use serde::{Deserialize, Serialize};

/// A place on the module grid. `y` is the level: 0 stands on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "[i32; 3]", into = "[i32; 3]")]
pub struct Cell {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl From<[i32; 3]> for Cell {
    fn from([x, y, z]: [i32; 3]) -> Self {
        Cell { x, y, z }
    }
}

impl From<Cell> for [i32; 3] {
    fn from(c: Cell) -> Self {
        [c.x, c.y, c.z]
    }
}

/// A side of a module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl Cell {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Cell { x, y, z }
    }

    /// The cell on the other side of `face`.
    pub fn beside(self, face: Face) -> Cell {
        let Cell { x, y, z } = self;
        match face {
            Face::PosX => Cell::new(x + 1, y, z),
            Face::NegX => Cell::new(x - 1, y, z),
            Face::PosY => Cell::new(x, y + 1, z),
            Face::NegY => Cell::new(x, y - 1, z),
            Face::PosZ => Cell::new(x, y, z + 1),
            Face::NegZ => Cell::new(x, y, z - 1),
        }
    }

    pub fn above(self) -> Cell {
        self.beside(Face::PosY)
    }

    pub fn below(self) -> Cell {
        self.beside(Face::NegY)
    }
}
