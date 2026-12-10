//! The passes of building. Positions are world blocks; a module cell `(cx, cy, cz)` covers
//! `[w·cx, w·cx + w)` × `[h·cy, h·cy + h)` × `[w·cz, w·cz + w)`. Inside a module, `rx`, `dy`,
//! `rz` count from its corner.

use hata_core::{Cell, Face};

use super::{Context, Dice, Palette, Volume, state};
use crate::{Axis, House, ModuleFrame};

/// One house being built.
pub struct Job<'a> {
    pub cx: &'a Context<'a>,
    pub house: &'a House,
    pub palette: &'a Palette,
}

impl Job<'_> {
    fn w(&self) -> i32 {
        self.cx.style.module_width as i32
    }

    fn h(&self) -> i32 {
        self.cx.style.module_height as i32
    }

    fn origin(&self, cell: Cell) -> [i32; 3] {
        [cell.x * self.w(), cell.y * self.h(), cell.z * self.w()]
    }

    fn is_wall(&self, cell: Cell, side: Face) -> bool {
        !self.cx.plan.contains(cell.beside(side))
    }

    fn frame(&self, cell: Cell) -> Option<&ModuleFrame> {
        self.cx.frames.iter().find(|f| f.cell == cell)
    }

    fn log(&self, axis: &str) -> String {
        state(&format!("{}_log", self.palette.wood), &[("axis", axis)])
    }

    fn planks(&self) -> String {
        state(&format!("{}_planks", self.palette.wood), &[])
    }

    /// Whether the block position lies inside any module of the plan.
    fn inside_any_module(&self, at: [i32; 3]) -> bool {
        let (w, h) = (self.w(), self.h());
        let cell = Cell::new(
            at[0].div_euclid(w),
            at[1].div_euclid(h),
            at[2].div_euclid(w),
        );
        self.cx.plan.contains(cell)
    }
}

/// The axis along a wall on `side`, as a log's `axis`.
fn along(side: Face) -> &'static str {
    match side {
        Face::NegZ | Face::PosZ => "x",
        _ => "z",
    }
}

/// Which way `side` faces, as Minecraft names directions.
fn facing(side: Face) -> &'static str {
    match side {
        Face::NegZ => "north",
        Face::PosZ => "south",
        Face::NegX => "west",
        Face::PosX => "east",
        Face::PosY => "up",
        Face::NegY => "down",
    }
}

/// What stands in a column of a module.
enum Column {
    Post,
    Wall(Face),
    Inside,
}

fn column(job: &Job, cell: Cell, rx: i32, rz: i32) -> Column {
    let last = job.w() - 1;
    let x_side = match rx {
        0 => Some(Face::NegX),
        r if r == last => Some(Face::PosX),
        _ => None,
    };
    let z_side = match rz {
        0 => Some(Face::NegZ),
        r if r == last => Some(Face::PosZ),
        _ => None,
    };
    match (x_side, z_side) {
        (Some(sx), Some(sz)) => {
            let (wx, wz) = (job.is_wall(cell, sx), job.is_wall(cell, sz));
            // An inner corner: both sides lead on, the diagonal does not. Without a post here
            // the two walls meeting at it would leave a diagonal gap.
            let diagonal = cell.beside(sx).beside(sz);
            if wx || wz || !job.cx.plan.contains(diagonal) {
                Column::Post
            } else {
                Column::Inside
            }
        }
        (Some(side), None) | (None, Some(side)) if job.is_wall(cell, side) => Column::Wall(side),
        _ => Column::Inside,
    }
}

/// Floors, the foundation ring, posts, beams and wall infill of every module.
pub fn shell(job: &Job, volume: &mut Volume) {
    let (w, h) = (job.w(), job.h());
    for &cell in &job.house.modules {
        let o = job.origin(cell);
        let ground = cell.y == 0;
        for rx in 0..w {
            for rz in 0..w {
                let kind = column(job, cell, rx, rz);
                for dy in 0..h {
                    let at = [o[0] + rx, o[1] + dy, o[2] + rz];
                    let block = match (&kind, dy) {
                        (Column::Inside, 0) => job.planks(),
                        (Column::Inside, _) => continue,
                        (_, 0) if ground => state(job.palette.foundation, &[]),
                        (Column::Post, _) => job.log("y"),
                        (Column::Wall(side), d) if d == 0 || d == h - 1 => job.log(along(*side)),
                        (Column::Wall(_), _) => state(job.palette.wall, &[]),
                    };
                    volume.set(at, block);
                }
            }
        }
    }
}

/// How a roof ends at one side along its ridge (R-ROOF-END).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RoofEnd {
    /// No module there: the roof overhangs, the gable is walled with a window.
    Open,
    /// A top module with a ridge the same way at the same level: the roof runs on.
    Continues,
    /// Another module: no overhang; the gable is walled so the attic does not open onto it.
    Blocked,
}

/// The ridge of a top module and how its roof ends on each side along the ridge.
struct RoofPlan {
    axis: Axis,
    low: RoofEnd,
    high: RoofEnd,
}

fn roof_plan(job: &Job, frame: &ModuleFrame) -> RoofPlan {
    let (low, high) = match frame.ridge {
        Axis::X => (Face::NegX, Face::PosX),
        Axis::Z => (Face::NegZ, Face::PosZ),
    };
    let end = |side: Face| {
        let next = frame.cell.beside(side);
        if !job.cx.plan.contains(next) {
            return RoofEnd::Open;
        }
        match job.frame(next) {
            Some(n) if n.top && n.ridge == frame.ridge => RoofEnd::Continues,
            _ => RoofEnd::Blocked,
        }
    };
    RoofPlan {
        axis: frame.ridge,
        low: end(low),
        high: end(high),
    }
}

/// A position from (along the ridge, across it, height) inside a module.
fn place(o: [i32; 3], axis: Axis, along: i32, across: i32, y: i32) -> [i32; 3] {
    match axis {
        Axis::X => [o[0] + along, y, o[2] + across],
        Axis::Z => [o[0] + across, y, o[2] + along],
    }
}

/// The height of the roof's surface over `across` (0..w), counted from the module's floor.
pub(crate) fn roof_surface(w: i32, h: i32, across: i32) -> i32 {
    h - 1 + (across + 1).min(w - across)
}

/// A gable roof over every top module: stairs climbing from an eave one block outside the walls
/// to a ridge of full blocks; open ends overhang and their gables are walled up.
pub fn roof(job: &Job, volume: &mut Volume) {
    let (w, h) = (job.w(), job.h());
    let half = w / 2;
    for &cell in &job.house.tops {
        let Some(frame) = job.frame(cell) else {
            continue;
        };
        let plan = roof_plan(job, frame);
        let o = job.origin(cell);
        let first = if plan.low == RoofEnd::Open { -1 } else { 0 };
        let last = if plan.high == RoofEnd::Open { w } else { w - 1 };
        let (low_face, high_face) = match plan.axis {
            Axis::X => ("south", "north"),
            Axis::Z => ("east", "west"),
        };
        // R-ROOF-EAVE: the eave overhangs a side only where nothing stands beside the module;
        // against a neighbour a gutter (a full roof block at beam height) closes the valley.
        let (low_side, high_side) = match plan.axis {
            Axis::X => (Face::NegZ, Face::PosZ),
            Axis::Z => (Face::NegX, Face::PosX),
        };
        let open_side = |side: Face| !job.cx.plan.contains(cell.beside(side));
        let eaves = [(open_side(low_side), 0), (open_side(high_side), w - 1)];
        for t in first..=last {
            for (open, edge) in eaves {
                if !open {
                    let gutter = place(o, plan.axis, t, edge, o[1] + h - 1);
                    volume.set(gutter, state(job.palette.roof_block, &[]));
                }
            }
            for k in 0..=half {
                let y = o[1] + h - 1 + k;
                for (across, face) in [(k - 1, low_face), (w - k, high_face)] {
                    let eave = k == 0;
                    let side_open = if across < 0 { eaves[0].0 } else { eaves[1].0 };
                    if eave && !side_open {
                        continue;
                    }
                    let stairs = state(
                        job.palette.roof_stairs,
                        &[
                            ("facing", face),
                            ("half", "bottom"),
                            ("shape", "straight"),
                            ("waterlogged", "false"),
                        ],
                    );
                    volume.set(place(o, plan.axis, t, across, y), stairs.clone());
                    // R-ROOF-FLARE: the eave kicks out one block further and one lower.
                    if eave && job.palette.flared_eaves {
                        let out = if across < 0 { across - 1 } else { across + 1 };
                        let kick = place(o, plan.axis, t, out, y - 1);
                        if volume.get(kick).is_none() && !job.inside_any_module(kick) {
                            volume.set(kick, stairs);
                        }
                    }
                }
            }
            volume.set(
                place(o, plan.axis, t, half, o[1] + roof_surface(w, h, half)),
                state(job.palette.roof_block, &[]),
            );
        }
        // Gables at open and blocked ends: wall up to just under the slopes.
        for (end, t) in [(plan.low, 0), (plan.high, w - 1)] {
            if end == RoofEnd::Continues {
                continue;
            }
            for across in 0..w {
                for y in o[1] + h..o[1] + roof_surface(w, h, across) {
                    volume.set(
                        place(o, plan.axis, t, across, y),
                        state(job.palette.wall, &[]),
                    );
                }
            }
        }
    }
}

/// The wall side a door goes in: a ground-floor wall with open ground in front for two
/// modules, preferring the house's long sides; `None` for a house that does not touch the
/// ground.
pub(crate) fn door_side(job: &Job, dice: &mut Dice) -> Option<(Cell, Face)> {
    let plan = job.cx.plan;
    let ground: Vec<(Cell, Face)> = job
        .house
        .walls
        .iter()
        .copied()
        .filter(|(c, _)| c.y == 0)
        .collect();
    let clear = |(c, s): &(Cell, Face)| !plan.contains(c.beside(*s).beside(*s));
    let long_side = |(_, s): &(Cell, Face)| match job.house.long_axis {
        Axis::X => matches!(s, Face::NegZ | Face::PosZ),
        Axis::Z => matches!(s, Face::NegX | Face::PosX),
    };
    let tiers: [Vec<(Cell, Face)>; 3] = [
        ground
            .iter()
            .copied()
            .filter(|w| clear(w) && long_side(w))
            .collect(),
        ground.iter().copied().filter(clear).collect(),
        ground.clone(),
    ];
    let pool = tiers.into_iter().find(|t| !t.is_empty())?;
    let weighted: Vec<(usize, u32)> = (0..pool.len()).map(|i| (i, 1)).collect();
    Some(pool[dice.pick(&weighted)])
}

/// A position on the wall row of `side`, `t` along it, `dy` up, inside the module.
fn on_wall(job: &Job, cell: Cell, side: Face, t: i32, dy: i32) -> [i32; 3] {
    let (o, last) = (job.origin(cell), job.w() - 1);
    match side {
        Face::NegZ => [o[0] + t, o[1] + dy, o[2]],
        Face::PosZ => [o[0] + t, o[1] + dy, o[2] + last],
        Face::NegX => [o[0], o[1] + dy, o[2] + t],
        _ => [o[0] + last, o[1] + dy, o[2] + t],
    }
}

/// The same position one block outside the wall.
fn outside(at: [i32; 3], side: Face) -> [i32; 3] {
    match side {
        Face::NegZ => [at[0], at[1], at[2] - 1],
        Face::PosZ => [at[0], at[1], at[2] + 1],
        Face::NegX => [at[0] - 1, at[1], at[2]],
        _ => [at[0] + 1, at[1], at[2]],
    }
}

/// A glass pane in a wall on `side`, joined to its neighbours along the wall.
fn pane(side: Face) -> String {
    let (along_x, along_z) = match side {
        Face::NegZ | Face::PosZ => ("true", "false"),
        _ => ("false", "true"),
    };
    state(
        "glass_pane",
        &[
            ("east", along_x),
            ("west", along_x),
            ("north", along_z),
            ("south", along_z),
            ("waterlogged", "false"),
        ],
    )
}

/// One door per house that touches the ground, windows in every other wall, and a window in
/// each walled gable. Returns where the door went.
pub fn openings(job: &Job, dice: &mut Dice, volume: &mut Volume) -> Option<(Cell, Face)> {
    let mid = job.w() / 2;
    let door = door_side(job, dice);
    if let Some((cell, side)) = door {
        for (dy, half) in [(1, "lower"), (2, "upper")] {
            let block = state(
                &format!("{}_door", job.palette.wood),
                &[
                    ("facing", facing(side)),
                    ("half", half),
                    ("hinge", "left"),
                    ("open", "false"),
                    ("powered", "false"),
                ],
            );
            volume.set(on_wall(job, cell, side, mid, dy), block);
        }
        // R-DOOR-STEP: on the ground floor, a step of the foundation's stone before the door,
        // its high side toward the house.
        if cell.y == 0 {
            let step = outside(on_wall(job, cell, side, mid, 0), side);
            if volume.get(step).is_none() && !job.inside_any_module(step) {
                let stairs = stairs_of(job.palette.foundation);
                let block = state(
                    &stairs,
                    &[
                        ("facing", facing(opposite(side))),
                        ("half", "bottom"),
                        ("shape", "straight"),
                        ("waterlogged", "false"),
                    ],
                );
                volume.set(step, block);
            }
        }
    }
    let columns: &[i32] = if job.palette.wide_windows {
        &[mid - 1, mid + 1]
    } else {
        &[mid]
    };
    for &(cell, side) in &job.house.walls {
        if door == Some((cell, side)) {
            continue;
        }
        for &t in columns {
            for dy in [2, 3] {
                volume.set(on_wall(job, cell, side, t, dy), pane(side));
            }
        }
        decorate_windows(job, cell, side, columns, volume);
    }
    let (w, h) = (job.w(), job.h());
    for &cell in &job.house.tops {
        let Some(frame) = job.frame(cell) else {
            continue;
        };
        let plan = roof_plan(job, frame);
        let o = job.origin(cell);
        let side_of = |end_high: bool| match (plan.axis, end_high) {
            (Axis::X, false) => Face::NegX,
            (Axis::X, true) => Face::PosX,
            (Axis::Z, false) => Face::NegZ,
            (Axis::Z, true) => Face::PosZ,
        };
        for (end, t, high) in [(plan.low, 0, false), (plan.high, w - 1, true)] {
            if end == RoofEnd::Open {
                let face = side_of(high);
                volume.set(place(o, plan.axis, t, mid, o[1] + h + 1), pane(face));
            }
        }
    }
    door
}

fn opposite(side: Face) -> Face {
    match side {
        Face::NegZ => Face::PosZ,
        Face::PosZ => Face::NegZ,
        Face::NegX => Face::PosX,
        Face::PosX => Face::NegX,
        Face::PosY => Face::NegY,
        Face::NegY => Face::PosY,
    }
}

/// The stairs made of a foundation stone.
fn stairs_of(stone: &str) -> String {
    match stone {
        "stone_bricks" => "stone_brick_stairs".into(),
        "mossy_stone_bricks" => "mossy_stone_brick_stairs".into(),
        other => format!("{other}_stairs"),
    }
}

/// R-SHUTTERS and R-FLOWERBOX: open shutters on both sides of the window outside, and under it
/// a shelf (a top-half trapdoor) with a potted flower in front of the lower panes. Only where
/// the outside is free.
fn decorate_windows(job: &Job, cell: Cell, side: Face, columns: &[i32], volume: &mut Volume) {
    let free =
        |at: [i32; 3], volume: &Volume| volume.get(at).is_none() && !job.inside_any_module(at);
    let trapdoor = format!("{}_trapdoor", job.palette.wood);
    let (lo, hi) = (columns[0] - 1, columns[columns.len() - 1] + 1);
    if job.palette.shutters {
        for t in [lo, hi] {
            for dy in [2, 3] {
                let at = outside(on_wall(job, cell, side, t, dy), side);
                if free(at, volume) {
                    let shutter = state(
                        &trapdoor,
                        &[
                            ("facing", facing(side)),
                            ("half", "bottom"),
                            ("open", "true"),
                            ("powered", "false"),
                            ("waterlogged", "false"),
                        ],
                    );
                    volume.set(at, shutter);
                }
            }
        }
    }
    if job.palette.flower_boxes {
        for &t in columns {
            let shelf = outside(on_wall(job, cell, side, t, 1), side);
            let pot = outside(on_wall(job, cell, side, t, 2), side);
            if free(shelf, volume) && free(pot, volume) {
                let board = state(
                    &trapdoor,
                    &[
                        ("facing", facing(side)),
                        ("half", "top"),
                        ("open", "false"),
                        ("powered", "false"),
                        ("waterlogged", "false"),
                    ],
                );
                volume.set(shelf, board);
                let flower = [
                    "potted_red_tulip",
                    "potted_azure_bluet",
                    "potted_cornflower",
                ][(t as usize) % 3];
                volume.set(pot, state(flower, &[]));
            }
        }
    }
}

/// A chimney through the roof of one top module, for some houses.
pub fn chimney(job: &Job, dice: &mut Dice, volume: &mut Volume) {
    let p = if job.house.modules.len() > 1 {
        0.7
    } else {
        0.4
    };
    if job.house.tops.is_empty() || !dice.chance(p) {
        return;
    }
    let weighted: Vec<(usize, u32)> = (0..job.house.tops.len()).map(|i| (i, 1)).collect();
    let cell = job.house.tops[dice.pick(&weighted)];
    let o = job.origin(cell);
    let (w, h) = (job.w(), job.h());
    let top = o[1] + roof_surface(w, h, w / 2) + 2;
    for y in o[1] + 1..=top {
        volume.set([o[0] + 1, y, o[2] + 1], state(job.palette.foundation, &[]));
    }
}

/// Small things by the door: a barrel, a potted plant, a bush. Only on open ground.
pub fn extras(job: &Job, door: Option<(Cell, Face)>, dice: &mut Dice, volume: &mut Volume) {
    let Some((cell, side)) = door else { return };
    let mid = job.w() / 2;
    let free =
        |at: [i32; 3], volume: &Volume| volume.get(at).is_none() && !job.inside_any_module(at);
    let spot = |t: i32| outside(on_wall(job, cell, side, t, 0), side);
    if dice.chance(0.7) {
        let at = spot(mid + 2);
        if free(at, volume) {
            volume.set(at, state("barrel", &[("facing", "up"), ("open", "false")]));
        }
    }
    if dice.chance(0.6) {
        let at = spot(mid - 2);
        if free(at, volume) {
            let plant = dice.pick(&[
                ("potted_red_tulip", 2),
                ("potted_azure_bluet", 2),
                ("potted_fern", 1),
            ]);
            volume.set(at, state(plant, &[]));
        }
    }
    if dice.chance(0.5) {
        let at = spot(job.w() - 1);
        if free(at, volume) {
            let leaves = [
                ("distance", "7"),
                ("persistent", "true"),
                ("waterlogged", "false"),
            ];
            volume.set(at, state("oak_leaves", &leaves));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_roof_profile_the_frame_shows_the_same_roof_height_as_the_blocks() {
        // One fact in two places: the style's rise (drawn by the frame view) and the roof's
        // geometry here. The ridge block's top stands `rise` above the module.
        let style = &hata_core::style::MEDIEVAL;
        let (w, h) = (style.module_width as i32, style.module_height as i32);
        let ridge_top = roof_surface(w, h, w / 2) + 1;
        assert_eq!(ridge_top - h, style.roof.rise as i32);
    }
}
