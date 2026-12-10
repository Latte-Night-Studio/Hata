//! Building: from the measured frame to blocks (`CONCEPT.md`, «Конвеєр»). Passes run in order
//! over each house: shell (floors, walls, posts, beams), roof, openings (door, windows),
//! chimney, extras. Each house has its own dice, seeded from the town's seed and the house's
//! first module, so equal shapes come out different and the same input always gives the same
//! blocks.

mod dice;
mod palette;
mod passes;
mod volume;

pub use dice::Dice;
pub use palette::{Palette, palette};
pub use volume::{Volume, state};

use hata_core::{Plan, Style};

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

/// Build every house of the plan.
pub fn build(plan: &Plan, style: &Style, seed: u64) -> Volume {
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
        let first = house.modules[0];
        let mut dice = Dice::new(seed, [first.x, first.y, first.z]);
        let palette = palette(style, &mut dice);
        let job = passes::Job {
            cx: &cx,
            house,
            palette: &palette,
        };
        passes::shell(&job, &mut volume);
        passes::roof(&job, &mut volume);
        let door = passes::openings(&job, &mut dice, &mut volume);
        passes::chimney(&job, &mut dice, &mut volume);
        passes::extras(&job, door, &mut dice, &mut volume);
    }
    volume
}
