//! Building: from the measured frame to blocks (`CONCEPT.md`, «Конвеєр»). Passes run in order
//! over each house: shell (floors, walls, posts, beams), roof, openings (door, windows),
//! chimney, extras; then every stair takes its shape from its neighbours. Each house has its
//! own dice, seeded from the town's seed and the house's first module, so equal shapes come
//! out different and the same input always gives the same blocks.

mod dice;
mod palette;
mod passes;
mod roof;
mod volume;

pub use dice::Dice;
pub use palette::{Palette, palette};
pub use roof::{RoofProfile, stair_shapes};
pub use volume::{Volume, state};

use hata_core::{Plan, Rerolls, Style};

use crate::{House, ModuleFrame, houses, measure};

/// What a pass works with: the plan, the style, every house and module as processing measured
/// them, and the town's seed.
pub struct Context<'a> {
    pub plan: &'a Plan,
    pub style: &'a Style,
    pub houses: &'a [House],
    pub frames: &'a [ModuleFrame],
    pub seed: u64,
}

/// The dice of one house: from the town's seed and the house's first module, rolled on by the
/// rerolls counted on its modules (R-SEED, R-REROLL).
fn house_dice(seed: u64, rerolls: &Rerolls, house: &House) -> Dice {
    let first = house.modules[0];
    let times = house
        .modules
        .iter()
        .map(|c| u64::from(rerolls.get(c).copied().unwrap_or(0)))
        .fold(0u64, u64::wrapping_add);
    Dice::new(seed, [first.x, first.y, first.z]).rerolled(times)
}

/// What every house of the plan looks like, in the order of [`houses`]: the palette
/// [`build_town`] builds it from.
pub fn looks(plan: &Plan, style: &Style, seed: u64, rerolls: &Rerolls) -> Vec<Palette> {
    houses(plan)
        .iter()
        .map(|house| palette(style, &mut house_dice(seed, rerolls, house)))
        .collect()
}

/// How high each house's roof rises above its top modules' walls, in the order of [`houses`]:
/// what the frame view draws (R-ROOF-PROFILE).
pub fn roof_rises(plan: &Plan, style: &Style, seed: u64, rerolls: &Rerolls) -> Vec<f32> {
    looks(plan, style, seed, rerolls)
        .iter()
        .map(|look| look.roof.rise(style))
        .collect()
}

/// Build every house of the plan from the town's seed, no house rerolled.
pub fn build(plan: &Plan, style: &Style, seed: u64) -> Volume {
    build_town(plan, style, seed, &Rerolls::new())
}

/// Build every house of the plan from the town's seed and the rerolls of single houses.
pub fn build_town(plan: &Plan, style: &Style, seed: u64, rerolls: &Rerolls) -> Volume {
    let houses = houses(plan);
    let frames = measure(plan);
    let cx = Context {
        plan,
        style,
        houses: &houses,
        frames: &frames,
        seed,
    };
    let mut volume = Volume::default();
    for house in &houses {
        let mut dice = house_dice(seed, rerolls, house);
        let palette = palette(style, &mut dice);
        let job = passes::Job {
            cx: &cx,
            house,
            palette: &palette,
        };
        passes::shell(&job, &mut volume);
        roof::roof(&job, &mut dice, &mut volume);
        let door = passes::openings(&job, &mut dice, &mut volume);
        passes::chimney(&job, &mut dice, &mut volume);
        passes::extras(&job, door, &mut dice, &mut volume);
    }
    roof::stair_shapes(&mut volume);
    volume
}
