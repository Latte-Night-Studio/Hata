//! The materials a house is built from, rolled per house from the style's weighted lists.

use hata_core::Style;

use super::Dice;
use super::roof::RoofProfile;

/// A house's materials. Names are Minecraft block ids without the namespace; `wood` is the
/// species every wooden part shares (`{wood}_log`, `{wood}_planks`, `{wood}_door`, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// The ring a house stands on, and the chimney.
    pub foundation: &'static str,
    /// The infill between posts and beams.
    pub wall: &'static str,
    pub wood: &'static str,
    /// The roof's slopes (stairs) and its ridge (full block).
    pub roof_stairs: &'static str,
    pub roof_block: &'static str,
    /// Two windows side by side, or one in the middle of a wall.
    pub wide_windows: bool,
    /// Open wooden shutters beside every window.
    pub shutters: bool,
    /// A shelf with a potted flower under every window.
    pub flower_boxes: bool,
    /// How steeply the roof climbs (R-ROOF-PROFILE).
    pub roof: RoofProfile,
}

const MEDIEVAL_FOUNDATIONS: &[(&str, u32)] = &[
    ("stone_bricks", 4),
    ("cobblestone", 3),
    ("mossy_stone_bricks", 1),
];
const MEDIEVAL_WALLS: &[(&str, u32)] = &[
    ("white_terracotta", 3),
    ("calcite", 2),
    ("smooth_quartz", 1),
];
const MEDIEVAL_WOODS: &[(&str, u32)] = &[("spruce", 4), ("oak", 2), ("dark_oak", 2)];
/// (stairs, full block) of a roof.
const MEDIEVAL_ROOFS: &[((&str, &str), u32)] = &[
    (("deepslate_tile_stairs", "deepslate_tiles"), 4),
    (("spruce_stairs", "spruce_planks"), 2),
    (("dark_oak_stairs", "dark_oak_planks"), 2),
    (("brick_stairs", "bricks"), 1),
];
const MEDIEVAL_ROOF_PROFILES: &[(RoofProfile, u32)] = &[
    (RoofProfile::Standard, 3),
    (RoofProfile::Overhang, 3),
    (RoofProfile::Steep, 2),
    (RoofProfile::Shallow, 2),
];

/// Roll a house's palette for `style`.
pub fn palette(style: &Style, dice: &mut Dice) -> Palette {
    // One style so far; the lists move into style data with templates (ROADMAP, M6).
    debug_assert_eq!(style.id, "medieval");
    let (roof_stairs, roof_block) = dice.pick(MEDIEVAL_ROOFS);
    Palette {
        foundation: dice.pick(MEDIEVAL_FOUNDATIONS),
        wall: dice.pick(MEDIEVAL_WALLS),
        wood: dice.pick(MEDIEVAL_WOODS),
        roof_stairs,
        roof_block,
        wide_windows: dice.chance(0.5),
        shutters: dice.chance(0.5),
        flower_boxes: dice.chance(0.4),
        roof: dice.pick(MEDIEVAL_ROOF_PROFILES),
    }
}
