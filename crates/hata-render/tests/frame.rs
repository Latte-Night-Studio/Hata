//! The frame view against the blocks it stands for: the roof the frame draws over each house is
//! as high as the roof the generator builds there (R-ROOF-PROFILE, «каркас показує висоту даху
//! саме цього будинку»).

use hata_core::{Cell, Plan, Rerolls, Town, style::MEDIEVAL};
use hata_render::frame_scene;

#[test]
fn the_frame_draws_each_house_s_roof_as_high_as_its_blocks() {
    // Three lone houses far apart: each rolls its own roof.
    let plan: Plan = [0, 3, 6].map(|x| Cell::new(x, 0, 0)).into_iter().collect();
    let mut heights = std::collections::BTreeSet::new();
    for seed in 0..30 {
        let town = Town::new(plan.clone(), seed, Rerolls::new(), Default::default());
        let volume = hata_gen::build_town(&town, &MEDIEVAL);
        let rises = hata_gen::roof_rises(&town, &MEDIEVAL);
        let frames = hata_gen::measure(&plan);
        let scene = frame_scene(&plan, &MEDIEVAL, &frames, &rises, &[]);
        for x0 in [0, 21, 42] {
            // The blocks: the top of the ridge column in the middle of the module.
            let top = (0..40)
                .rev()
                .find(|&y| volume.get([x0 + 3, y, 3]).is_some())
                .expect("a roof") as f32
                + 1.0;
            // The frame: its highest beam over this module is the ridge.
            let drawn = scene
                .opaque
                .iter()
                .map(|i| i.centre())
                .filter(|c| (x0 as f32..x0 as f32 + 7.0).contains(&c.x))
                .map(|c| c.y)
                .fold(f32::MIN, f32::max);
            assert_eq!(drawn, top, "seed {seed}: the house at x = {x0}");
            heights.insert(top as i32);
        }
    }
    assert!(
        heights.len() >= 3,
        "every house the same height: {heights:?}"
    );
}
