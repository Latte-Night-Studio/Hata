//! Against the user's own Minecraft jar, found as the editor finds it. Mojang's files are never
//! in the repository or in CI: where there is no jar, `HATA_NO_JAR=1` says so and the test is
//! skipped; without it a missing jar fails, so a machine that should check does not pass
//! unexamined.

use std::collections::BTreeSet;

use hata_core::{Cell, Plan, style::MEDIEVAL};
use hata_render::{NO_LAYER, Textures};

fn jar() -> Option<hata_mc::ClientJar> {
    match hata_mc::find_client_jar() {
        Some(jar) => Some(jar),
        None if std::env::var_os("HATA_NO_JAR").is_some() => {
            eprintln!("skipped, HATA_NO_JAR set");
            None
        }
        None => panic!("no Minecraft client jar found (set HATA_NO_JAR=1 where there is none)"),
    }
}

/// Every block state the generator makes for a few shapes and many seeds.
fn generated_states() -> BTreeSet<String> {
    let shapes: [&[(i32, i32, i32)]; 4] = [
        &[(0, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (0, 0, 1)],
        &[(0, 0, 0), (0, 1, 0), (1, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (2, 0, 0), (1, 0, 1), (1, 0, 2)],
    ];
    let mut states = BTreeSet::new();
    for shape in shapes {
        let plan: Plan = shape.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect();
        for seed in 0..60 {
            for (_, state) in hata_gen::build(&plan, &MEDIEVAL, seed).iter() {
                states.insert(state.to_owned());
            }
        }
    }
    states
}

#[test]
fn every_block_the_generator_makes_wears_the_game_s_textures() {
    let Some(jar) = jar() else { return };
    let mut textures = Textures::open(&jar, &[]).unwrap();
    let states = generated_states();
    assert!(states.len() > 100, "{} states", states.len());
    for state in &states {
        let look = textures
            .look(state)
            .unwrap_or_else(|| panic!("{} has no look for {state}", jar.version));
        let textured = look.skin.layers.iter().filter(|&&l| l != NO_LAYER).count();
        // A door half has no face on the side where its other half stands.
        let wanted = if state.contains("_door[") { 5 } else { 6 };
        assert!(textured >= wanted, "{state}: {textured} sides textured");
        if state.contains("potted_") {
            assert!(look.plant.is_some(), "{state}: no plant");
        }
    }
    assert!(textures.atlas().len() <= hata_render::MAX_LAYERS);
}

#[test]
fn logs_show_their_ends_along_their_axis_as_in_the_game() {
    let Some(jar) = jar() else { return };
    let mut assets = hata_mc::Assets::open(&jar.path).unwrap();
    for (axis, ends) in [("x", [0, 1]), ("y", [2, 3]), ("z", [4, 5])] {
        let look = assets
            .block(&format!("minecraft:spruce_log[axis={axis}]"))
            .unwrap();
        for (i, side) in look.sides.iter().enumerate() {
            let side = side.as_ref().unwrap();
            let end = side.texture == "minecraft:block/spruce_log_top";
            assert_eq!(end, ends.contains(&i), "axis {axis}, side {i}: {side:?}");
        }
    }
}
