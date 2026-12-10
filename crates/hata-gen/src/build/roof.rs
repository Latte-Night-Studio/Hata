//! The roof (`docs/building.md`, R-ROOF-*). Every top module carries a gable: a prism whose
//! ridge runs along the module's row. A wing that runs into the side of another roof («Г», «Т»)
//! carries its prism on to that roof's ridge, and a dormer is a small prism across a slope.
//! Where prisms overlap, the higher one wins each column, so two roofs meet in a valley
//! (an ендова) instead of cutting through each other. How steeply a roof climbs is the house's
//! [`RoofProfile`]; the same profile tells the frame view how high the roof stands.

use std::collections::{BTreeMap, BTreeSet};

use hata_core::{Face, Style};

use super::passes::{Job, pane};
use super::{Dice, Volume, state};
use crate::{Axis, ModuleFrame};

/// How steeply a house's roof climbs (R-ROOF-PROFILE). The house's dice choose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RoofProfile {
    /// Half a block up for every block in: slabs, bottom and top halves in turn.
    Shallow,
    /// A block up for every block in: stairs at 45°.
    Standard,
    /// Two blocks up for every block in: a full block under every stair.
    Steep,
    /// Standard, with eaves that kick out one block further and one lower.
    Overhang,
}

/// What one block of a roof column is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Stairs,
    Full,
    BottomSlab,
    TopSlab,
}

impl RoofProfile {
    pub const ALL: [RoofProfile; 4] = [
        RoofProfile::Shallow,
        RoofProfile::Standard,
        RoofProfile::Steep,
        RoofProfile::Overhang,
    ];

    /// The step of the ridge. Columns across a module count steps from its eave: 0 one block
    /// outside the wall, 1 above the wall, and so on to this one in the middle.
    pub(crate) fn ridge_step(w: i32) -> i32 {
        w / 2 + 1
    }

    /// The blocks of the roof column `step` steps in from the eave, bottom first, as (height
    /// above the module's floor, piece). Step −1 is the kick beyond the eave: only the
    /// overhanging profile has one. `w` and `h` are the module's width and height.
    pub(crate) fn column(self, w: i32, h: i32, step: i32) -> Vec<(i32, Piece)> {
        let ridge = Self::ridge_step(w);
        let k = step;
        match self {
            RoofProfile::Standard | RoofProfile::Overhang => match k {
                -1 if self == RoofProfile::Overhang => vec![(h - 2, Piece::Stairs)],
                k if k < 0 => vec![],
                k if k < ridge => vec![(h - 1 + k, Piece::Stairs)],
                k => vec![(h - 1 + k, Piece::Full)],
            },
            RoofProfile::Steep => match k {
                k if k < 0 => vec![],
                0 => vec![(h - 1, Piece::Stairs)],
                k if k < ridge => {
                    vec![(h + 2 * k - 2, Piece::Full), (h + 2 * k - 1, Piece::Stairs)]
                }
                k => vec![(h + 2 * k - 2, Piece::Full)],
            },
            RoofProfile::Shallow => {
                if k < 0 {
                    return vec![];
                }
                // The top of the column, in half blocks: the eave's top is level with the walls.
                let halves = 2 * h + k;
                if halves % 2 == 1 {
                    vec![((halves - 1) / 2, Piece::BottomSlab)]
                } else if k >= ridge {
                    vec![(halves / 2 - 1, Piece::Full)]
                } else {
                    vec![(halves / 2 - 1, Piece::TopSlab)]
                }
            }
        }
    }

    /// Blocks from the top of a top module's walls to the top of its ridge: how high the frame
    /// view draws this roof.
    pub fn rise(self, style: &Style) -> f32 {
        let (w, h) = (style.module_width as i32, style.module_height as i32);
        let column = self.column(w, h, Self::ridge_step(w));
        let &(y, piece) = column.last().expect("every profile has a ridge");
        let top = y as f32 + if piece == Piece::BottomSlab { 0.5 } else { 1.0 };
        top - h as f32
    }

    /// Whether the attic is tall enough for dormers (R-DORMER). Under a shallow roof it is
    /// one block high in the middle.
    fn dormers(self) -> bool {
        self != RoofProfile::Shallow
    }
}

/// How a roof ends at one side along its ridge (R-ROOF-END).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoofEnd {
    /// No module there: the roof overhangs, the gable is walled with a window.
    Open,
    /// A top module with its ridge the same way: the roof runs on.
    Continues,
    /// A top module with its ridge across this one («Г», «Т»): this roof runs on to that
    /// ridge and the two meet in valleys (R-ROOF-VALLEY).
    Joins,
    /// Any other module (a taller stack): no overhang; the gable is walled so the attic does
    /// not open onto it.
    Blocked,
}

/// The ridge of a top module and how its roof ends on each side along the ridge.
pub(crate) struct RoofPlan {
    pub axis: Axis,
    pub low: RoofEnd,
    pub high: RoofEnd,
}

pub(crate) fn roof_plan(job: &Job, frame: &ModuleFrame) -> RoofPlan {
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
            Some(n) if n.top => RoofEnd::Joins,
            _ => RoofEnd::Blocked,
        }
    };
    RoofPlan {
        axis: frame.ridge,
        low: end(low),
        high: end(high),
    }
}

/// One gable: its ridge runs along `axis` over `centre` (an across coordinate), and its
/// slopes fall away from it on both sides. Coordinates are world blocks: `along` is X for a
/// ridge along X, `across` the other horizontal axis.
struct Prism {
    /// The level and floor height of the module it roofs.
    level: i32,
    floor: i32,
    axis: Axis,
    along: (i32, i32),
    across: (i32, i32),
    centre: i32,
}

impl Prism {
    fn step(&self, across: i32, ridge: i32) -> i32 {
        ridge - (across - self.centre).abs()
    }

    fn world(&self, along: i32, across: i32, y: i32) -> [i32; 3] {
        match self.axis {
            Axis::X => [along, y, across],
            Axis::Z => [across, y, along],
        }
    }

    fn across_of(&self, x: i32, z: i32) -> i32 {
        match self.axis {
            Axis::X => z,
            Axis::Z => x,
        }
    }

    /// Where the high side of a stair at `across` is: toward the ridge.
    fn facing(&self, across: i32) -> &'static str {
        let toward_plus = across < self.centre;
        match (self.axis, toward_plus) {
            (Axis::X, true) => "south",
            (Axis::X, false) => "north",
            (Axis::Z, true) => "east",
            (Axis::Z, false) => "west",
        }
    }
}

/// The frame of one module in (along, across) terms.
struct Span {
    along0: i32,
    across0: i32,
}

impl Span {
    fn of(o: [i32; 3], axis: Axis) -> Self {
        match axis {
            Axis::X => Span {
                along0: o[0],
                across0: o[2],
            },
            Axis::Z => Span {
                along0: o[2],
                across0: o[0],
            },
        }
    }
}

/// A walled gable: the row `along` of a module, across its width, and the side its window
/// looks to (an open end has one).
struct Gable {
    prism: usize,
    along: i32,
    window: Option<Face>,
}

/// A dormer's front: the row `across` of a module's slope, three blocks wide around `centre`.
struct DormerFront {
    main: usize,
    across: i32,
    centre: i32,
    side: Face,
}

/// The side a slope faces, from the module's ridge and which side of it the slope is on.
fn slope_side(axis: Axis, high: bool) -> Face {
    match (axis, high) {
        (Axis::X, false) => Face::NegZ,
        (Axis::X, true) => Face::PosZ,
        (Axis::Z, false) => Face::NegX,
        (Axis::Z, true) => Face::PosX,
    }
}

fn across_axis(axis: Axis) -> Axis {
    match axis {
        Axis::X => Axis::Z,
        Axis::Z => Axis::X,
    }
}

/// The slab made of the same material as a roof's stairs.
fn slab_of(stairs: &str) -> String {
    stairs
        .strip_suffix("_stairs")
        .map(|base| format!("{base}_slab"))
        .unwrap_or_else(|| stairs.to_owned())
}

/// Whether a roof block of a module on `level` may stand at `at`: outside every module, or in
/// a top module of this house on the same level (whose roof it is part of).
fn may_roof(job: &Job, level: i32, at: [i32; 3]) -> bool {
    let cell = job.cell_of(at);
    !job.cx.plan.contains(cell) || (cell.y == level && job.house.tops.contains(&cell))
}

/// Every roof of the house: slopes, ridges, walled gables with their windows, dormers.
pub fn roof(job: &Job, dice: &mut Dice, volume: &mut Volume) {
    let profile = job.palette.roof;
    let (w, h) = (job.w(), job.h());
    let half = w / 2;
    let ridge = RoofProfile::ridge_step(w);
    let mut prisms: Vec<Prism> = Vec::new();
    let mut gables: Vec<Gable> = Vec::new();
    let mut fronts: Vec<DormerFront> = Vec::new();
    for &cell in &job.house.tops {
        let Some(frame) = job.frame(cell) else {
            continue;
        };
        let plan = roof_plan(job, frame);
        let o = job.origin(cell);
        let s = Span::of(o, plan.axis);
        // R-ROOF-EAVE: an eave only over a side with nothing beside it.
        let open = |high: bool| {
            !job.cx
                .plan
                .contains(cell.beside(slope_side(plan.axis, high)))
        };
        let (open_low, open_high) = (open(false), open(true));
        let along_low = match plan.low {
            RoofEnd::Open => s.along0 - 1,
            _ => s.along0,
        };
        let along_high = match plan.high {
            RoofEnd::Open => s.along0 + w,
            _ => s.along0 + w - 1,
        };
        let main = prisms.len();
        prisms.push(Prism {
            level: cell.y,
            floor: o[1],
            axis: plan.axis,
            along: (along_low, along_high),
            across: (
                // Over an open side: the eave and the kick beyond it, where the profile has one.
                s.across0 - if open_low { 2 } else { 0 },
                s.across0 + w - 1 + if open_high { 2 } else { 0 },
            ),
            centre: s.across0 + half,
        });
        // R-ROOF-VALLEY: a roof that joins another runs on, inside the other module, to its
        // ridge.
        for (end, along) in [
            (plan.low, (s.along0 - w + half, s.along0 - 1)),
            (plan.high, (s.along0 + w, s.along0 + w + half)),
        ] {
            if end == RoofEnd::Joins {
                prisms.push(Prism {
                    level: cell.y,
                    floor: o[1],
                    axis: plan.axis,
                    along,
                    across: (s.across0, s.across0 + w - 1),
                    centre: s.across0 + half,
                });
            }
        }
        for (end, along, face) in [
            (plan.low, s.along0, low_face(plan.axis)),
            (plan.high, s.along0 + w - 1, high_face(plan.axis)),
        ] {
            if matches!(end, RoofEnd::Open | RoofEnd::Blocked) {
                gables.push(Gable {
                    prism: main,
                    along,
                    window: (end == RoofEnd::Open).then_some(face),
                });
            }
        }
        // R-DORMER: one dormer on an open slope of every top module, in the middle of it.
        if profile.dormers() {
            let sides: Vec<bool> = [false, true]
                .into_iter()
                .filter(|&high| if high { open_high } else { open_low })
                .collect();
            if !sides.is_empty() {
                let high = if sides.len() == 2 {
                    dice.chance(0.5)
                } else {
                    sides[0]
                };
                let (front, back) = if high {
                    (s.across0 + w - 2, s.across0 + half)
                } else {
                    (s.across0 + 1, s.across0 + half)
                };
                let centre = s.along0 + half;
                fronts.push(DormerFront {
                    main,
                    across: front,
                    centre,
                    side: slope_side(plan.axis, high),
                });
                prisms.push(Prism {
                    level: cell.y,
                    floor: o[1],
                    axis: across_axis(plan.axis),
                    along: (front.min(back), front.max(back)),
                    across: (centre - 1, centre + 1),
                    centre,
                });
            }
        }
    }

    // Each column of each level takes the highest step any prism gives it.
    let mut top: BTreeMap<(i32, i32, i32), (i32, usize)> = BTreeMap::new();
    for (i, p) in prisms.iter().enumerate() {
        for along in p.along.0..=p.along.1 {
            for across in p.across.0..=p.across.1 {
                let step = p.step(across, ridge);
                if profile.column(w, h, step).is_empty() {
                    continue;
                }
                let at = p.world(along, across, 0);
                let key = (p.floor, at[0], at[2]);
                if top.get(&key).is_none_or(|&(best, _)| step > best) {
                    top.insert(key, (step, i));
                }
            }
        }
    }
    let column_at = |key: (i32, i32, i32)| -> Vec<(i32, Piece)> {
        top.get(&key)
            .map(|&(step, _)| profile.column(w, h, step))
            .unwrap_or_default()
    };
    let gable_key = |g: &Gable, across: i32| {
        let p = &prisms[g.prism];
        let at = p.world(g.along, across, 0);
        (p.floor, at[0], at[2])
    };
    let walled: BTreeSet<(i32, i32, i32)> = gables
        .iter()
        .flat_map(|g| {
            let a0 = prisms[g.prism].centre - half;
            (a0..a0 + w).map(move |a| (g, a))
        })
        .map(|(g, a)| gable_key(g, a))
        .collect();

    let stairs = |facing: &str| {
        state(
            job.palette.roof_stairs,
            &[
                ("facing", facing),
                ("half", "bottom"),
                ("shape", "straight"),
                ("waterlogged", "false"),
            ],
        )
    };
    let slab = |kind: &str| {
        state(
            &slab_of(job.palette.roof_stairs),
            &[("type", kind), ("waterlogged", "false")],
        )
    };
    for (&key, &(step, i)) in &top {
        let p = &prisms[i];
        let (floor, x, z) = key;
        for (dy, piece) in profile.column(w, h, step) {
            let at = [x, floor + dy, z];
            if !may_roof(job, p.level, at) {
                continue;
            }
            // Under a walled gable a top slab would leave half a block open: a full block.
            let piece = match piece {
                Piece::TopSlab if walled.contains(&key) => Piece::Full,
                other => other,
            };
            let block = match piece {
                Piece::Stairs => stairs(p.facing(p.across_of(x, z))),
                Piece::Full => state(job.palette.roof_block, &[]),
                Piece::BottomSlab => slab("bottom"),
                Piece::TopSlab => slab("top"),
            };
            volume.set(at, block);
        }
    }

    // R-ROOF-END: open and blocked ends are walled up to just under the roof; an open one has
    // a window: up to two panes from the second block above the attic floor, with wall above.
    let wall = state(job.palette.wall, &[]);
    for g in &gables {
        let p = &prisms[g.prism];
        let a0 = p.centre - half;
        for across in a0..a0 + w {
            let key = gable_key(g, across);
            let Some(&(lowest, _)) = column_at(key).first() else {
                continue;
            };
            for y in p.floor + h..p.floor + lowest {
                volume.set(p.world(g.along, across, y), wall.clone());
            }
            if let Some(face) = g.window.filter(|_| across == p.centre) {
                for y in p.floor + h + 1..=(p.floor + h + 2).min(p.floor + lowest - 2) {
                    volume.set(p.world(g.along, across, y), pane(face));
                }
            }
        }
    }

    // R-DORMER: the dormer's front is walled from the slope in front of it up to its own roof,
    // with a window where the slope's top would have been.
    for f in &fronts {
        let main = &prisms[f.main];
        let slope = profile.column(w, h, main.step(f.across, ridge));
        let (Some(&(from, _)), Some(&(window, _))) = (slope.first(), slope.last()) else {
            continue;
        };
        for t in f.centre - 1..=f.centre + 1 {
            let key = {
                let at = main.world(t, f.across, 0);
                (main.floor, at[0], at[2])
            };
            let Some(&(to, _)) = column_at(key).first() else {
                continue;
            };
            for y in main.floor + from..main.floor + to {
                let at = main.world(t, f.across, y);
                let block = if t == f.centre && y == main.floor + window {
                    pane(f.side)
                } else {
                    wall.clone()
                };
                volume.set(at, block);
            }
        }
    }
}

fn low_face(axis: Axis) -> Face {
    match axis {
        Axis::X => Face::NegX,
        Axis::Z => Face::NegZ,
    }
}

fn high_face(axis: Axis) -> Face {
    match axis {
        Axis::X => Face::PosX,
        Axis::Z => Face::PosZ,
    }
}

/// The value of property `key` in a block state.
fn property<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    let inner = block.split_once('[')?.1.strip_suffix(']')?;
    inner
        .split(',')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// The same block state with `key` set to `value`.
fn with_property(block: &str, key: &str, value: &str) -> String {
    let (name, inner) = match block.split_once('[') {
        Some((name, rest)) => (name, rest.strip_suffix(']').unwrap_or(rest)),
        None => (block, ""),
    };
    let mut props: Vec<(&str, &str)> = inner
        .split(',')
        .filter_map(|kv| kv.split_once('='))
        .filter(|(k, _)| *k != key)
        .collect();
    props.push((key, value));
    state(name, &props)
}

fn step(facing: &str) -> Option<[i32; 3]> {
    Some(match facing {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => return None,
    })
}

fn counter_clockwise(facing: &str) -> &'static str {
    match facing {
        "north" => "west",
        "west" => "south",
        "south" => "east",
        _ => "north",
    }
}

fn opposite(facing: &str) -> &'static str {
    match facing {
        "north" => "south",
        "south" => "north",
        "west" => "east",
        _ => "west",
    }
}

fn same_axis(a: &str, b: &str) -> bool {
    a == b || opposite(a) == b
}

/// R-STAIR-SHAPE: every stair takes the shape Minecraft itself gives it from its neighbours on
/// the same level (an inner corner in a valley, an outer one on a hip), so a pasted
/// schematic looks as the game would draw it after a block update.
pub fn stair_shapes(volume: &mut Volume) {
    let stair = |volume: &Volume, at: [i32; 3]| -> Option<(String, String)> {
        let b = volume.get(at)?;
        let name = b.split('[').next().unwrap_or(b);
        if !name.ends_with("_stairs") {
            return None;
        }
        Some((
            property(b, "facing")?.to_owned(),
            property(b, "half")?.to_owned(),
        ))
    };
    let add = |a: [i32; 3], d: [i32; 3]| [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
    let mut shaped = Vec::new();
    for (at, _) in volume.iter() {
        let Some((facing, half)) = stair(volume, at) else {
            continue;
        };
        let Some(ahead) = step(&facing) else { continue };
        let behind = step(opposite(&facing)).expect("a horizontal facing");
        // Minecraft's rule: a stair may turn toward a side unless the block there is a stair
        // facing the same way at the same half.
        let may_turn = |side: &str| {
            let Some(d) = step(side) else { return false };
            match stair(volume, add(at, d)) {
                Some((f, h)) => f != facing || h != half,
                None => true,
            }
        };
        let shape = match stair(volume, add(at, ahead)) {
            Some((f, h)) if h == half && !same_axis(&f, &facing) && may_turn(opposite(&f)) => {
                if f == counter_clockwise(&facing) {
                    "outer_left"
                } else {
                    "outer_right"
                }
            }
            _ => match stair(volume, add(at, behind)) {
                Some((f, h)) if h == half && !same_axis(&f, &facing) && may_turn(&f) => {
                    if f == counter_clockwise(&facing) {
                        "inner_left"
                    } else {
                        "inner_right"
                    }
                }
                _ => "straight",
            },
        };
        shaped.push((at, shape));
    }
    for (at, shape) in shaped {
        let block = volume.get(at).expect("listed above").to_owned();
        if property(&block, "shape") != Some(shape) {
            volume.set(at, with_property(&block, "shape", shape));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_climbs_from_the_walls_and_tops_out_at_its_rise() {
        let style = &hata_core::style::MEDIEVAL;
        let (w, h) = (style.module_width as i32, style.module_height as i32);
        for profile in RoofProfile::ALL {
            let mut last_top = f32::MIN;
            for k in 0..=RoofProfile::ridge_step(w) {
                let column = profile.column(w, h, k);
                let &(y, piece) = column.last().unwrap();
                let top = y as f32 + if piece == Piece::BottomSlab { 0.5 } else { 1.0 };
                assert!(top > last_top, "{profile:?}: step {k} does not climb");
                last_top = top;
            }
            assert_eq!(last_top - h as f32, profile.rise(style), "{profile:?}");
        }
        assert_eq!(RoofProfile::Standard.rise(style), 4.0);
        assert_eq!(RoofProfile::Shallow.rise(style), 2.0);
        assert_eq!(RoofProfile::Steep.rise(style), 7.0);
    }

    #[test]
    fn with_property_keeps_one_spelling() {
        assert_eq!(
            with_property(
                "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]",
                "shape",
                "inner_left"
            ),
            "minecraft:oak_stairs[facing=north,half=bottom,shape=inner_left,waterlogged=false]"
        );
    }
}
