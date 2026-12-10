//! A town's blocks as a scene: in Minecraft's textures when the user's jar is found
//! (`ROADMAP.md`, M4), in a fallback palette of colours without it. Stairs are drawn as their
//! parts (with inner and outer corners), slabs as half blocks, glass panes, doors and trapdoors
//! as plates where the game's models put them, potted plants as a pot and crossed planes,
//! everything else as a full block.

use glam::Vec3;
use hata_gen::Volume;

use crate::scene::{Instance, Scene, Skin, linear, rgba};
use crate::textures::{Look, Textures};

/// The colour of a block by its id (without the namespace), and whether light shows through.
/// Stairs and slabs take the colour of the block they are made of (`stone_brick_stairs` →
/// `stone_bricks`, `spruce_slab` → `spruce_planks`).
fn colour(name: &str) -> (u32, f32) {
    if let Some(base) = name
        .strip_suffix("_stairs")
        .or_else(|| name.strip_suffix("_slab"))
    {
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

/// The half of a block's footprint toward a direction, as (min, max) in (x, z).
fn half_toward(direction: &str) -> ([f32; 2], [f32; 2]) {
    match direction {
        "north" => ([0.0, 0.0], [1.0, 0.5]),
        "south" => ([0.0, 0.5], [1.0, 1.0]),
        "west" => ([0.0, 0.0], [0.5, 1.0]),
        _ => ([0.5, 0.0], [1.0, 1.0]),
    }
}

fn overlap(a: ([f32; 2], [f32; 2]), b: ([f32; 2], [f32; 2])) -> ([f32; 2], [f32; 2]) {
    (
        [a.0[0].max(b.0[0]), a.0[1].max(b.0[1])],
        [a.1[0].min(b.1[0]), a.1[1].min(b.1[1])],
    )
}

/// The footprint of a stair's raised step, as Minecraft's stair models have it: the half
/// toward `facing`; an outer corner keeps only its quarter on the turned side, an inner
/// corner adds the quarter on that side behind it. Left is counter-clockwise from `facing`.
fn stair_step(state: &str) -> Vec<([f32; 2], [f32; 2])> {
    let facing = property(state, "facing").unwrap_or("north");
    let (left, right, back) = match facing {
        "north" => ("west", "east", "south"),
        "south" => ("east", "west", "north"),
        "west" => ("south", "north", "east"),
        _ => ("north", "south", "west"),
    };
    let front = half_toward(facing);
    match property(state, "shape") {
        Some("outer_left") => vec![overlap(front, half_toward(left))],
        Some("outer_right") => vec![overlap(front, half_toward(right))],
        Some("inner_left") => vec![front, overlap(half_toward(back), half_toward(left))],
        Some("inner_right") => vec![front, overlap(half_toward(back), half_toward(right))],
        _ => vec![front],
    }
}

/// Where a thin part lies in its block: against the side opposite to where it faces (a
/// closed door, an open trapdoor), as the game's models put them. (min, size).
fn against_back(facing: &str, thickness: f32) -> (Vec3, Vec3) {
    match facing {
        "north" => (
            Vec3::new(0.0, 0.0, 1.0 - thickness),
            Vec3::new(1.0, 1.0, thickness),
        ),
        "south" => (Vec3::ZERO, Vec3::new(1.0, 1.0, thickness)),
        "west" => (
            Vec3::new(1.0 - thickness, 0.0, 0.0),
            Vec3::new(thickness, 1.0, 1.0),
        ),
        _ => (Vec3::ZERO, Vec3::new(thickness, 1.0, 1.0)),
    }
}

/// Biome colour of a tinted texture (the game's plains foliage), sRGB.
const FOLIAGE: u32 = 0x77ab2f;

/// The parts of one block at `p`, wearing `look` when the jar gave one.
fn parts(p: Vec3, state: &str, look: Option<Look>, out: &mut Scene) {
    let name = state
        .split('[')
        .next()
        .unwrap_or(state)
        .trim_start_matches("minecraft:");
    let (hex, alpha) = match look {
        // A textured block shows its texture; a tinted one takes the biome's colour.
        Some(look) if look.skin.bits & (0x888888) != 0 => (FOLIAGE, 1.0),
        Some(_) => (0xffffff, 1.0),
        None => colour(name),
    };
    let colour = linear(rgba(hex, alpha));
    let skin = look.map_or(Skin::NONE, |l| l.skin);
    // See-through: a colour with alpha, or a texture the game blends (R-LOOK-ATLAS).
    let see_through = alpha < 1.0 || look.is_some_and(|l| l.translucent);
    let push = |out: &mut Scene, instance: Instance| {
        let instance = instance.with_skin(skin);
        if see_through {
            out.translucent.push(instance)
        } else {
            out.opaque.push(instance)
        }
    };
    let pixel = 1.0 / 16.0;
    if name.ends_with("_stairs") {
        let top = property(state, "half") == Some("top");
        let (slab_y, step_y) = if top { (0.5, 0.0) } else { (0.0, 0.5) };
        push(
            out,
            Instance::aabb(
                p + Vec3::new(0.0, slab_y, 0.0),
                Vec3::new(1.0, 0.5, 1.0),
                colour,
            ),
        );
        for (min, max) in stair_step(state) {
            push(
                out,
                Instance::aabb(
                    p + Vec3::new(min[0], step_y, min[1]),
                    Vec3::new(max[0] - min[0], 0.5, max[1] - min[1]),
                    colour,
                ),
            );
        }
    } else if name.ends_with("_slab") {
        let (y, height) = match property(state, "type") {
            Some("top") => (0.5, 0.5),
            Some("double") => (0.0, 1.0),
            _ => (0.0, 0.5),
        };
        push(
            out,
            Instance::aabb(
                p + Vec3::new(0.0, y, 0.0),
                Vec3::new(1.0, height, 1.0),
                colour,
            ),
        );
    } else if name.ends_with("_trapdoor") {
        let thick = 3.0 * pixel;
        let (min, size) = if property(state, "open") == Some("true") {
            against_back(property(state, "facing").unwrap_or("north"), thick)
        } else if property(state, "half") == Some("top") {
            (Vec3::new(0.0, 1.0 - thick, 0.0), Vec3::new(1.0, thick, 1.0))
        } else {
            (Vec3::ZERO, Vec3::new(1.0, thick, 1.0))
        };
        push(out, Instance::aabb(p + min, size, colour));
    } else if name.ends_with("_door") {
        let (min, size) = against_back(property(state, "facing").unwrap_or("north"), 3.0 * pixel);
        push(out, Instance::aabb(p + min, size, colour));
    } else if name == "glass_pane" {
        // A plate across the middle of the block, along the sides it joins.
        let along_x = property(state, "east") == Some("true");
        let t = 2.0 * pixel;
        let (min, size) = if along_x {
            (Vec3::new(0.0, 0.0, 0.5 - t / 2.0), Vec3::new(1.0, 1.0, t))
        } else {
            (Vec3::new(0.5 - t / 2.0, 0.0, 0.0), Vec3::new(t, 1.0, 1.0))
        };
        push(out, Instance::aabb(p + min, size, colour));
    } else if let Some(plant) = name.strip_prefix("potted_") {
        // The pot, 6 pixels wide and tall, and the plant in it.
        let pot = Instance::aabb(
            p + Vec3::new(5.0, 0.0, 5.0) * pixel,
            Vec3::new(6.0, 6.0, 6.0) * pixel,
            colour,
        );
        match look.and_then(|l| l.plant) {
            Some(layer) => {
                out.opaque.push(pot.with_skin(skin));
                // Two crossed planes, as the game draws plants.
                let plant_skin = Skin {
                    layers: [layer; 6],
                    bits: Skin::PART_UV,
                };
                let white = linear(rgba(0xffffff, 1.0));
                let (lo, hi, y0) = (0.15, 0.85, 4.0 * pixel);
                for (from, to) in [((lo, lo), (hi, hi)), ((hi, lo), (lo, hi))] {
                    let origin = p + Vec3::new(from.0, y0, from.1);
                    let ax = Vec3::new(to.0 - from.0, 0.0, to.1 - from.1);
                    let ay = Vec3::new(0.0, 1.0 - y0, 0.0);
                    let plane = Instance::slab(origin, ax, ay, 0.01, white).with_skin(plant_skin);
                    out.opaque.push(plane);
                }
            }
            None => {
                out.opaque.push(Instance {
                    color: linear(rgba(0xa65a36, 1.0)),
                    ..pot
                });
                let green = if plant.contains("fern") {
                    0x4f7f2c
                } else {
                    0x5f8f3a
                };
                out.opaque.push(Instance::aabb(
                    p + Vec3::new(6.5, 6.0, 6.5) * pixel,
                    Vec3::new(3.0, 7.0, 3.0) * pixel,
                    linear(rgba(green, 1.0)),
                ));
            }
        }
    } else {
        push(out, Instance::aabb(p, Vec3::ONE, colour));
    }
}

/// Whether a block hides what is behind it on every side.
fn opaque_block(state: &str) -> bool {
    let n = state.split('[').next().unwrap_or(state);
    !(n.ends_with("_stairs")
        || (n.ends_with("_slab") && !state.contains("type=double"))
        || n.ends_with("glass_pane")
        || n.ends_with("_door")
        || n.ends_with("_trapdoor")
        || n.contains("leaves")
        || n.contains("potted"))
}

fn scene_of(volume: &Volume, mut look: impl FnMut(&str) -> Option<Look>) -> Scene {
    let mut scene = Scene::default();
    let solid = |at: [i32; 3]| volume.get(at).is_some_and(opaque_block);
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
        let p = Vec3::new(x as f32, y as f32, z as f32);
        parts(p, state, look(state), &mut scene);
    }
    scene
}

/// The scene of a town's blocks in the fallback colours. Blocks hidden on all six sides by full
/// blocks are left out.
pub fn block_scene(volume: &Volume) -> Scene {
    scene_of(volume, |_| None)
}

/// The scene of a town's blocks wearing Minecraft's textures where the jar knows the block, in
/// colours where it does not. Textures the blocks need are added to `textures`' atlas.
pub fn textured_block_scene(volume: &Volume, textures: &mut Textures) -> Scene {
    scene_of(volume, |state| textures.look(state))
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
            None,
            &mut scene,
        );
        assert_eq!(scene.opaque.len(), 2);
        assert_eq!(scene.opaque[1].origin, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(scene.opaque[1].az, Vec3::new(0.0, 0.0, 0.5));
    }

    /// The raised quarters of a stair, as the (x, z) centres of the quarters it covers.
    fn quarters(state: &str) -> Vec<[f32; 2]> {
        let mut out = Vec::new();
        for (min, max) in stair_step(state) {
            for cx in [0.25, 0.75] {
                for cz in [0.25, 0.75] {
                    if (min[0]..max[0]).contains(&cx) && (min[1]..max[1]).contains(&cz) {
                        out.push([cx, cz]);
                    }
                }
            }
        }
        out.sort_by(|a, b| a.partial_cmp(b).unwrap());
        out
    }

    #[test]
    fn stair_corners_raise_the_quarters_minecraft_models_raise() {
        // From Minecraft's own models: `inner_stairs` and `outer_stairs` unrotated are
        // facing=east, shape=*_right: the inner one raises the east half and the south-west
        // quarter, the outer one the south-east quarter.
        assert_eq!(
            quarters("x_stairs[facing=east,shape=inner_right]"),
            vec![[0.25, 0.75], [0.75, 0.25], [0.75, 0.75]]
        );
        assert_eq!(
            quarters("x_stairs[facing=east,shape=outer_right]"),
            vec![[0.75, 0.75]]
        );
        // Left turns the other way: facing north, outer_left keeps the north-west quarter.
        assert_eq!(
            quarters("x_stairs[facing=north,shape=outer_left]"),
            vec![[0.25, 0.25]]
        );
        assert_eq!(
            quarters("x_stairs[facing=north,shape=straight]"),
            vec![[0.25, 0.25], [0.75, 0.25]]
        );
    }

    /// The boxes of one block's parts as (min, size) within the block, and their skins.
    fn boxes(state: &str, look: Option<Look>) -> Vec<(Vec3, Vec3, Skin)> {
        let mut scene = Scene::default();
        parts(Vec3::ZERO, state, look, &mut scene);
        scene
            .opaque
            .iter()
            .chain(&scene.translucent)
            .map(|i| (i.origin, Vec3::new(i.ax.x, i.ay.y, i.az.z), i.skin))
            .collect()
    }

    fn sixteenths(min: [f32; 3], max: [f32; 3]) -> (Vec3, Vec3) {
        let min = Vec3::from(min) / 16.0;
        (min, Vec3::from(max) / 16.0 - min)
    }

    #[test]
    fn r_look_shape_plates_lie_where_the_game_s_models_put_them() {
        let plate = |state: &str| {
            let b = boxes(state, None);
            assert_eq!(b.len(), 1, "{state}: {b:?}");
            (b[0].0, b[0].1)
        };
        // Doors and open trapdoors stand against the side opposite to where they face: in 26.3
        // `door_bottom_left` (facing east, unturned) is x 0…3, `template_trapdoor_open`
        // (facing north, unturned) is z 13…16.
        let door = "minecraft:oak_door[facing=east,half=lower,hinge=left,open=false,powered=false]";
        assert_eq!(plate(door), sixteenths([0., 0., 0.], [3., 16., 16.]));
        let door =
            "minecraft:oak_door[facing=north,half=upper,hinge=left,open=false,powered=false]";
        assert_eq!(plate(door), sixteenths([0., 0., 13.], [16., 16., 16.]));
        let open = "minecraft:oak_trapdoor[facing=north,half=bottom,open=true,powered=false,waterlogged=false]";
        assert_eq!(plate(open), sixteenths([0., 0., 13.], [16., 16., 16.]));
        let open = "minecraft:oak_trapdoor[facing=west,half=bottom,open=true,powered=false,waterlogged=false]";
        assert_eq!(plate(open), sixteenths([13., 0., 0.], [16., 16., 16.]));
        // Closed trapdoors lie at the bottom or the top of their block, 3 pixels thick.
        let low = "minecraft:oak_trapdoor[facing=north,half=bottom,open=false,powered=false,waterlogged=false]";
        assert_eq!(plate(low), sixteenths([0., 0., 0.], [16., 3., 16.]));
        let high = "minecraft:oak_trapdoor[facing=north,half=top,open=false,powered=false,waterlogged=false]";
        assert_eq!(plate(high), sixteenths([0., 13., 0.], [16., 16., 16.]));
        // A pane is 2 pixels thick in the middle, along the sides it joins.
        let ew =
            "minecraft:glass_pane[east=true,north=false,south=false,waterlogged=false,west=true]";
        assert_eq!(plate(ew), sixteenths([0., 0., 7.], [16., 16., 9.]));
        let ns =
            "minecraft:glass_pane[east=false,north=true,south=true,waterlogged=false,west=false]";
        assert_eq!(plate(ns), sixteenths([7., 0., 0.], [9., 16., 16.]));
        // A pot is 6 pixels wide and tall in the middle; with the jar's plant, two crossed
        // planes stand in it, textured over themselves.
        let pot = sixteenths([5., 0., 5.], [11., 6., 11.]);
        let look = Look {
            skin: Skin::all(0),
            plant: Some(1),
            translucent: false,
        };
        let potted = boxes("minecraft:potted_red_tulip", Some(look));
        assert_eq!(potted.len(), 3, "{potted:?}");
        assert_eq!((potted[0].0, potted[0].1), pot);
        for plane in &potted[1..] {
            assert_eq!(plane.2.layers, [1; 6]);
            assert_ne!(plane.2.bits & Skin::PART_UV, 0);
        }
    }

    #[test]
    fn r_look_fallback_without_a_jar_every_part_shows_its_colour() {
        let plan: hata_core::Plan = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)]
            .iter()
            .map(|&(x, y, z)| hata_core::Cell::new(x, y, z))
            .collect();
        let white = linear(rgba(0xffffff, 1.0));
        for seed in 0..12 {
            let scene = block_scene(&hata_gen::build(&plan, &hata_core::style::MEDIEVAL, seed));
            assert!(!scene.opaque.is_empty());
            for part in scene.opaque.iter().chain(&scene.translucent) {
                assert_eq!(part.skin, Skin::NONE, "seed {seed}: a skin without a jar");
                assert_ne!(part.color, white, "seed {seed}: a part without its colour");
            }
        }
        // A potted plant without the jar: the pot and a green plant, in colours.
        let potted = boxes("minecraft:potted_fern", None);
        assert_eq!(potted.len(), 2);
        assert_eq!(
            (potted[0].0, potted[0].1),
            sixteenths([5., 0., 5.], [11., 6., 11.])
        );
    }
}
