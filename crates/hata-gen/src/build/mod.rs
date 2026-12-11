//! Building: from the measured frame to blocks (`CONCEPT.md`, «Конвеєр»). Passes run in order
//! over each house: shell (floors, walls, posts, beams), roof, openings (door, windows),
//! chimney, extras; then every stair takes its shape from its neighbours. Each house has its
//! own dice, seeded from the town's seed and the house's oldest module (R-ANCHOR), so equal
//! shapes come out different, a house keeps its look as it grows, and the same input always
//! gives the same blocks.

mod additions;
mod dice;
mod palette;
mod passes;
mod roof;
mod volume;

pub use dice::Dice;
pub use palette::{Palette, palette};
pub use roof::{RoofProfile, stair_shapes};
pub use volume::{Volume, state};

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use hata_core::{Addition, Additions, Cell, Plan, Rerolls, Side, Style, Town};

use crate::{House, ModuleFrame, houses, measure};

/// What a pass works with: the plan, the style, every house and module as processing measured
/// them, the town's seed and the additions to its walls.
pub struct Context<'a> {
    pub plan: &'a Plan,
    pub style: &'a Style,
    pub houses: &'a [House],
    pub frames: &'a [ModuleFrame],
    pub seed: u64,
    pub additions: &'a Additions,
}

/// The rerolls counted on a house's modules.
fn reroll_count(rerolls: &Rerolls, house: &House) -> u64 {
    house
        .modules
        .iter()
        .map(|c| u64::from(rerolls.get(c).copied().unwrap_or(0)))
        .fold(0u64, u64::wrapping_add)
}

/// The module a house's look belongs to: its oldest (R-ANCHOR).
fn anchor(town: &Town, house: &House) -> Cell {
    town.anchor(&house.modules).expect("a house has a module")
}

/// The dice of one house: from the town's seed and the house's oldest module, rolled on by the
/// rerolls counted on its modules (R-SEED, R-ANCHOR, R-REROLL).
fn house_dice(town: &Town, house: &House) -> Dice {
    let a = anchor(town, house);
    Dice::new(town.seed(), [a.x, a.y, a.z]).rerolled(reroll_count(town.rerolls(), house))
}

/// What every house of the plan looks like, in the order of [`houses`]: the palette
/// [`build_town`] builds it from.
pub fn looks(town: &Town, style: &Style) -> Vec<Palette> {
    houses(town.plan())
        .iter()
        .map(|house| palette(style, &mut house_dice(town, house)))
        .collect()
}

/// How high each house's roof rises above its top modules' walls, in the order of [`houses`]:
/// what the frame view draws (R-ROOF-PROFILE).
pub fn roof_rises(town: &Town, style: &Style) -> Vec<f32> {
    looks(town, style)
        .iter()
        .map(|look| look.roof.rise(style))
        .collect()
}

/// Build every house of the plan from the town's seed, no house rerolled.
pub fn build(plan: &Plan, style: &Style, seed: u64) -> Volume {
    let town = Town::new(plan.clone(), seed, Rerolls::new(), Additions::new());
    build_town(&town, style)
}

/// Build every house of the plan from the town's seed and the rerolls of single houses.
pub fn build_town(town: &Town, style: &Style) -> Volume {
    Builder::default().build(town, style)
}

/// How far, in modules, a house looks at the plan around it: doors keep two modules of open
/// ground, eaves and extras reach into the next cell.
const REACH: i32 = 2;

/// Everything a house's blocks depend on (R-REBUILD): its modules and the oldest of them, the
/// modules of the plan within its reach, the additions to its walls, the style, the seed and its
/// reroll count.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HouseKey {
    style: &'static str,
    seed: u64,
    rerolls: u64,
    anchor: Cell,
    modules: Vec<Cell>,
    around: Vec<Cell>,
    additions: Vec<(Cell, Side, Addition)>,
}

impl HouseKey {
    fn of(town: &Town, style: &Style, house: &House) -> Self {
        let (plan, seed, rerolls) = (town.plan(), town.seed(), town.rerolls());
        let own: BTreeSet<Cell> = house.modules.iter().copied().collect();
        let mut around = BTreeSet::new();
        for m in &house.modules {
            for dx in -REACH..=REACH {
                for dz in -REACH..=REACH {
                    for dy in -1..=1 {
                        let c = Cell::new(m.x + dx, m.y + dy, m.z + dz);
                        if !own.contains(&c) && plan.contains(c) {
                            around.insert(c);
                        }
                    }
                }
            }
        }
        HouseKey {
            style: style.id,
            seed,
            rerolls: reroll_count(rerolls, house),
            anchor: anchor(town, house),
            modules: house.modules.clone(),
            around: around.into_iter().collect(),
            additions: town
                .additions()
                .iter()
                .filter(|((cell, _), _)| own.contains(cell))
                .map(|(&(cell, side), &kind)| (cell, side, kind))
                .collect(),
        }
    }
}

/// Builds towns house by house and keeps each house's blocks, so a change rebuilds only the
/// houses it touches (R-REBUILD). Houses are built each into its own volume and laid together
/// in the order of [`houses`], a later one over an earlier one where they overlap; then every
/// stair takes its shape from its neighbours.
#[derive(Debug, Default)]
pub struct Builder {
    cache: HashMap<HouseKey, Arc<Volume>>,
    built: usize,
}

impl Builder {
    /// How many houses this builder has built (not taken from its store) so far.
    pub fn houses_built(&self) -> usize {
        self.built
    }

    /// How many houses it keeps: those of the last town it built.
    pub fn houses_stored(&self) -> usize {
        self.cache.len()
    }

    /// The town's blocks, as [`build_town`] gives them; houses unchanged since the last call
    /// are not built again. Houses no longer in the town are forgotten.
    pub fn build(&mut self, town: &Town, style: &Style) -> Volume {
        let plan = town.plan();
        let houses = houses(plan);
        let frames = measure(plan);
        let cx = Context {
            plan,
            style,
            houses: &houses,
            frames: &frames,
            seed: town.seed(),
            additions: town.additions(),
        };
        let mut kept = HashMap::new();
        let mut volume = Volume::default();
        for house in &houses {
            let key = HouseKey::of(town, style, house);
            let blocks = match self.cache.remove(&key) {
                Some(blocks) => blocks,
                None => {
                    self.built += 1;
                    Arc::new(build_house(&cx, town, house))
                }
            };
            for (at, state) in blocks.iter() {
                volume.set(at, state.to_owned());
            }
            kept.insert(key, blocks);
        }
        self.cache = kept;
        roof::stair_shapes(&mut volume);
        volume
    }
}

/// One house's blocks, built on their own: the passes read only this house's blocks and the plan.
fn build_house(cx: &Context, town: &Town, house: &House) -> Volume {
    let mut volume = Volume::default();
    let mut dice = house_dice(town, house);
    let palette = palette(cx.style, &mut dice);
    let job = passes::Job {
        cx,
        house,
        palette: &palette,
    };
    passes::shell(&job, &mut volume);
    roof::roof(&job, &mut dice, &mut volume);
    let door = passes::openings(&job, &mut dice, &mut volume);
    passes::chimney(&job, &mut dice, &mut volume);
    additions::additions(&job, &mut volume);
    passes::extras(&job, door, &mut dice, &mut volume);
    volume
}
