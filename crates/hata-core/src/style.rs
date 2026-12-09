//! What a style decides about the shape of the frame. Every size the model, the generator and
//! the view use comes from here, so a second style is a second value, not a code change.

/// The shape a style gives to the top of a stack of modules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofKind {
    /// Two slopes meeting at a ridge.
    Gable,
}

/// The roof of the topmost module of a stack: it makes that module's height adaptive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roof {
    pub kind: RoofKind,
    /// Blocks from the top of the module's walls to the ridge.
    pub rise: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    /// The name used in project files.
    pub id: &'static str,
    /// Blocks along X and along Z of one module.
    pub module_width: u32,
    /// Blocks from the floor of a module to the floor of the module above it.
    pub module_height: u32,
    /// The highest level a module may stand on (0 is the ground).
    pub max_level: i32,
    pub roof: Roof,
}

/// Medieval: the first style. A module is 7×7×7 blocks (the owner's decision, 2026-12-09).
pub const MEDIEVAL: Style = Style {
    id: "medieval",
    module_width: 7,
    module_height: 7,
    max_level: 11,
    roof: Roof {
        kind: RoofKind::Gable,
        rise: 5,
    },
};

/// Every style this build knows.
pub const ALL: &[&Style] = &[&MEDIEVAL];

/// The style with this id.
pub fn by_id(id: &str) -> Option<&'static Style> {
    ALL.iter().copied().find(|s| s.id == id)
}

impl Style {
    /// The world-space corner (in blocks) where a module's box starts.
    pub fn origin(&self, cell: crate::Cell) -> glam::Vec3 {
        glam::Vec3::new(
            (cell.x * self.module_width as i32) as f32,
            (cell.y * self.module_height as i32) as f32,
            (cell.z * self.module_width as i32) as f32,
        )
    }

    /// The size of one module, in blocks.
    pub fn module_size(&self) -> glam::Vec3 {
        glam::Vec3::new(
            self.module_width as f32,
            self.module_height as f32,
            self.module_width as f32,
        )
    }
}
