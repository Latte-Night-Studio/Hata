//! The passes of building. Positions are world blocks; a module cell `(cx, cy, cz)` covers
//! `[w·cx, w·cx + w)` × `[h·cy, h·cy + h)` × `[w·cz, w·cz + w)`. Inside a module, `rx`, `dy`,
//! `rz` count from its corner.

use hata_core::{Addition, Cell, Face, Side};

use super::roof::RoofProfile;
use super::{Context, Dice, Palette, Volume, state};
use crate::{Axis, House, ModuleFrame};

/// One house being built.
pub struct Job<'a> {
    pub cx: &'a Context<'a>,
    pub house: &'a House,
    pub palette: &'a Palette,
}

impl Job<'_> {
    pub(super) fn w(&self) -> i32 {
        self.cx.style.module_width as i32
    }

    pub(super) fn h(&self) -> i32 {
        self.cx.style.module_height as i32
    }

    pub(super) fn origin(&self, cell: Cell) -> [i32; 3] {
        [cell.x * self.w(), cell.y * self.h(), cell.z * self.w()]
    }

    pub(super) fn is_wall(&self, cell: Cell, side: Face) -> bool {
        !self.cx.plan.contains(cell.beside(side))
    }

    pub(super) fn frame(&self, cell: Cell) -> Option<&ModuleFrame> {
        self.cx.frames.iter().find(|f| f.cell == cell)
    }

    pub(super) fn log(&self, axis: &str) -> String {
        state(&format!("{}_log", self.palette.wood), &[("axis", axis)])
    }

    pub(super) fn planks(&self) -> String {
        state(&format!("{}_planks", self.palette.wood), &[])
    }

    /// The module cell a block position lies in.
    pub(super) fn cell_of(&self, at: [i32; 3]) -> Cell {
        let (w, h) = (self.w(), self.h());
        Cell::new(
            at[0].div_euclid(w),
            at[1].div_euclid(h),
            at[2].div_euclid(w),
        )
    }

    /// What stands against one of this house's walls (`House::walls`): an addition named there
    /// that can stand now (a porch or stairs on the ground floor; stairs under a module whose
    /// same side is a wall too). Any other is left unbuilt and changes nothing.
    pub(super) fn addition(&self, cell: Cell, side: Face) -> Option<Addition> {
        let s = Side::of(side)?;
        let kind = self.cx.additions.get(&(cell, s)).copied()?;
        let stands = self.house.modules.contains(&cell)
            && match kind {
                Addition::Awning => true,
                Addition::Porch => cell.y == 0,
                Addition::Stairs => {
                    cell.y == 0
                        && self.house.modules.contains(&cell.above())
                        && self.is_wall(cell.above(), side)
                }
            };
        stands.then_some(kind)
    }

    /// Whether the block position lies inside any module of the plan.
    pub(super) fn inside_any_module(&self, at: [i32; 3]) -> bool {
        self.cx.plan.contains(self.cell_of(at))
    }
}

/// The axis along a wall on `side`, as a log's `axis`.
pub(super) fn along(side: Face) -> &'static str {
    match side {
        Face::NegZ | Face::PosZ => "x",
        _ => "z",
    }
}

/// Which way `side` faces, as Minecraft names directions.
pub(super) fn facing(side: Face) -> &'static str {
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

/// Floors, the foundation ring, posts, beams and wall infill of every module, and the attic
/// floor of every top module.
pub fn shell(job: &Job, volume: &mut Volume) {
    let (w, h) = (job.w(), job.h());
    for &cell in &job.house.modules {
        let o = job.origin(cell);
        let ground = cell.y == 0;
        let top = job.house.tops.contains(&cell);
        for rx in 0..w {
            for rz in 0..w {
                let kind = column(job, cell, rx, rz);
                for dy in 0..h {
                    let at = [o[0] + rx, o[1] + dy, o[2] + rz];
                    let block = match (&kind, dy) {
                        (Column::Inside, 0) => job.planks(),
                        // R-ATTIC: under the roof, the beams' level is the attic's floor.
                        (Column::Inside, d) if top && d == h - 1 => job.planks(),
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

/// The wall side a door goes in: a ground-floor wall with open ground in front for two
/// modules, preferring the house's long sides; `None` for a house that does not touch the
/// ground.
pub(crate) fn door_side(job: &Job, dice: &mut Dice) -> Option<(Cell, Face)> {
    let plan = job.cx.plan;
    // R-DOOR with additions: never behind outside stairs; on a porch's wall when there is one.
    let ground: Vec<(Cell, Face)> = job
        .house
        .walls
        .iter()
        .copied()
        .filter(|(c, _)| c.y == 0)
        .filter(|&(c, s)| job.addition(c, s) != Some(Addition::Stairs))
        .collect();
    let porch = |&(c, s): &(Cell, Face)| job.addition(c, s) == Some(Addition::Porch);
    let clear = |(c, s): &(Cell, Face)| !plan.contains(c.beside(*s).beside(*s));
    let long_side = |(_, s): &(Cell, Face)| match job.house.long_axis {
        Axis::X => matches!(s, Face::NegZ | Face::PosZ),
        Axis::Z => matches!(s, Face::NegX | Face::PosX),
    };
    let tiers: [Vec<(Cell, Face)>; 4] = [
        ground.iter().copied().filter(porch).collect(),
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
pub(super) fn on_wall(job: &Job, cell: Cell, side: Face, t: i32, dy: i32) -> [i32; 3] {
    let (o, last) = (job.origin(cell), job.w() - 1);
    match side {
        Face::NegZ => [o[0] + t, o[1] + dy, o[2]],
        Face::PosZ => [o[0] + t, o[1] + dy, o[2] + last],
        Face::NegX => [o[0], o[1] + dy, o[2] + t],
        _ => [o[0] + last, o[1] + dy, o[2] + t],
    }
}

/// The same position one block outside the wall.
pub(super) fn outside(at: [i32; 3], side: Face) -> [i32; 3] {
    match side {
        Face::NegZ => [at[0], at[1], at[2] - 1],
        Face::PosZ => [at[0], at[1], at[2] + 1],
        Face::NegX => [at[0] - 1, at[1], at[2]],
        _ => [at[0] + 1, at[1], at[2]],
    }
}

/// A glass pane in a wall on `side`, joined to its neighbours along the wall.
pub(super) fn pane(side: Face) -> String {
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

/// One door per house that touches the ground and windows in every other wall (the gables'
/// windows are the roof's). Returns where the door went.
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
    door
}

pub(super) fn opposite(side: Face) -> Face {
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
pub(super) fn stairs_of(stone: &str) -> String {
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
    let ridge = job.palette.roof.column(w, h, RoofProfile::ridge_step(w));
    let &(ridge_top, _) = ridge.last().expect("every profile has a ridge");
    let top = o[1] + ridge_top + 2;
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
