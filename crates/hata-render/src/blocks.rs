//! A town's blocks as a scene, in a fallback palette of colours: what the view shows before
//! (or without) Minecraft's own textures (`ROADMAP.md`, M4). Stairs are drawn as their two
//! parts, glass panes and doors as thin plates, everything else as a full block.

use glam::Vec3;
use hata_gen::Volume;

use crate::scene::{Instance, Scene, linear, rgba};

/// The colour of a block by its id (without the namespace), and whether light shows through.
/// Stairs take the colour of the block they are made of (`stone_brick_stairs` → `stone_bricks`).
fn colour(name: &str) -> (u32, f32) {
    if let Some(base) = name.strip_suffix("_stairs") {
        for material in [
            base.to_owned(),
            format!("{base}s"),
            format!("{base}_planks"),
        ] {
            let found = block_colour(&material);
            if found.0 != MISSING {
                return found;
            }
        }
    }
    block_colour(name)
}

/// What a block without a colour shows as: loud, so it is noticed.
const MISSING: u32 = 0xff00ff;

fn block_colour(name: &str) -> (u32, f32) {
    let wood = |species: &str| match species {
        "spruce" => 0x6e5232,
        "dark_oak" => 0x46301a,
        _ => 0xa2834f,
    };
    let species = ["dark_oak", "spruce", "oak"]
        .into_iter()
        .find(|s| name.starts_with(s));
    match name {
        n if n.ends_with("_log") => (
            match species {
                Some("spruce") => 0x3d2b1b,
                Some("dark_oak") => 0x3a2c1a,
                _ => 0x6b5336,
            },
            1.0,
        ),
        n if n.ends_with("_planks") || n.ends_with("_door") || n.ends_with("_trapdoor") => {
            (wood(species.unwrap_or("oak")), 1.0)
        }
        "stone_bricks" => (0x7b7b7b, 1.0),
        "cobblestone" => (0x6f6f6f, 1.0),
        "mossy_stone_bricks" => (0x6b7a5a, 1.0),
        "white_terracotta" => (0xd2b3a2, 1.0),
        "calcite" => (0xdfe0dc, 1.0),
        "smooth_quartz" => (0xebe5dd, 1.0),
        "deepslate_tiles" => (0x38383c, 1.0),
        "bricks" => (0x955a4c, 1.0),
        "glass_pane" | "glass" => (0xb4d8ec, 0.45),
        "barrel" => (0x7a5a36, 1.0),
        "oak_leaves" => (0x4c7a2a, 1.0),
        n if n.starts_with("potted_") => (0xa65a36, 1.0),
        _ => (MISSING, 1.0),
    }
}

/// The value of property `key` in a block state, if any.
fn property<'a>(state: &'a str, key: &str) -> Option<&'a str> {
    let inner = state.split_once('[')?.1.strip_suffix(']')?;
    inner
        .split(',')
        .find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

/// The parts of one block at `p`.
fn parts(p: Vec3, state: &str, out: &mut Scene) {
    let name = state
        .split('[')
        .next()
        .unwrap_or(state)
        .trim_start_matches("minecraft:");
    let (hex, alpha) = colour(name);
    let colour = linear(rgba(hex, alpha));
    let push = |out: &mut Scene, instance: Instance| {
        if alpha < 1.0 {
            out.translucent.push(instance)
        } else {
            out.opaque.push(instance)
        }
    };
    if name.ends_with("_stairs") {
        // The bottom half whole, the top half on the side the stairs face.
        push(out, Instance::aabb(p, Vec3::new(1.0, 0.5, 1.0), colour));
        let (min, size) = match property(state, "facing") {
            Some("north") => (Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.0, 0.5, 0.5)),
            Some("south") => (Vec3::new(0.0, 0.5, 0.5), Vec3::new(1.0, 0.5, 0.5)),
            Some("west") => (Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.5, 0.5, 1.0)),
            _ => (Vec3::new(0.5, 0.5, 0.0), Vec3::new(0.5, 0.5, 1.0)),
        };
        push(out, Instance::aabb(p + min, size, colour));
    } else if name == "glass_pane" || name.ends_with("_door") {
        // A plate across the wall: along X when it joins east and west, else along Z.
        let along_x = property(state, "east") == Some("true")
            || matches!(property(state, "facing"), Some("north") | Some("south"));
        let t = if name == "glass_pane" { 0.125 } else { 0.1875 };
        let (min, size) = if along_x {
            (Vec3::new(0.0, 0.0, 0.5 - t / 2.0), Vec3::new(1.0, 1.0, t))
        } else {
            (Vec3::new(0.5 - t / 2.0, 0.0, 0.0), Vec3::new(t, 1.0, 1.0))
        };
        push(out, Instance::aabb(p + min, size, colour));
    } else {
        push(out, Instance::aabb(p, Vec3::ONE, colour));
    }
}

/// The scene of a town's blocks. Blocks hidden on all six sides by full blocks are left out.
pub fn block_scene(volume: &Volume) -> Scene {
    let mut scene = Scene::default();
    let solid = |at: [i32; 3]| {
        volume.get(at).is_some_and(|s| {
            let n = s.split('[').next().unwrap_or(s);
            !(n.ends_with("_stairs")
                || n.ends_with("glass_pane")
                || n.ends_with("_door")
                || n.contains("leaves")
                || n.contains("potted"))
        })
    };
    for (at, state) in volume.iter() {
        let [x, y, z] = at;
        let around = [
            [x + 1, y, z],
            [x - 1, y, z],
            [x, y + 1, z],
            [x, y - 1, z],
            [x, y, z + 1],
            [x, y, z - 1],
        ];
        if around.iter().all(|&n| solid(n)) {
            continue;
        }
        parts(Vec3::new(x as f32, y as f32, z as f32), state, &mut scene);
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_the_builder_makes_has_a_colour() {
        let plan: hata_core::Plan = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
            .iter()
            .map(|&(x, y, z)| hata_core::Cell::new(x, y, z))
            .collect();
        for seed in 0..60 {
            for (_, state) in hata_gen::build(&plan, &hata_core::style::MEDIEVAL, seed).iter() {
                let name = state
                    .split('[')
                    .next()
                    .unwrap()
                    .trim_start_matches("minecraft:");
                assert_ne!(colour(name).0, MISSING, "no colour for {name}");
            }
        }
    }

    #[test]
    fn a_stair_is_drawn_as_its_bottom_and_its_raised_half() {
        let mut scene = Scene::default();
        parts(
            Vec3::ZERO,
            "minecraft:spruce_stairs[facing=north,half=bottom]",
            &mut scene,
        );
        assert_eq!(scene.opaque.len(), 2);
        assert_eq!(scene.opaque[1].origin, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(scene.opaque[1].az, Vec3::new(0.0, 0.0, 0.5));
    }
}
