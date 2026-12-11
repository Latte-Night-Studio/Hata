//! The building rules of `docs/building.md`, one test per rule, on planted plans. Positions
//! are world blocks; a Medieval module is 7×7×7, so module (cx, cy, cz) starts at
//! (7cx, 7cy, 7cz).

use std::collections::BTreeSet;

use hata_core::{Additions, Cell, Command, Document, Plan, Rerolls, Town, style::MEDIEVAL};
use hata_gen::{RoofProfile, Volume, build, build_town, houses, looks};

/// A town of this plan, seed and rerolls, with no additions.
fn town(p: &Plan, seed: u64, rerolls: &Rerolls) -> Town {
    Town::new(p.clone(), seed, rerolls.clone(), Additions::new())
}

fn plan(cells: &[(i32, i32, i32)]) -> Plan {
    cells.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect()
}

fn name(block: &str) -> &str {
    block
        .split('[')
        .next()
        .unwrap()
        .trim_start_matches("minecraft:")
}

fn at(v: &Volume, x: i32, y: i32, z: i32) -> &str {
    v.get([x, y, z]).unwrap_or("air")
}

fn is_post(block: &str) -> bool {
    name(block).ends_with("_log") && block.contains("axis=y")
}

/// The roof profile the dice gave house `i` of the plan.
fn profile(p: &Plan, seed: u64, i: usize) -> RoofProfile {
    looks(&town(p, seed, &Rerolls::new()), &MEDIEVAL)[i].roof
}

/// Up to `n` seeds whose first house rolls `wanted`.
fn seeds_with(p: &Plan, wanted: RoofProfile, n: usize) -> Vec<u64> {
    let seeds: Vec<u64> = (0..400)
        .filter(|&s| profile(p, s, 0) == wanted)
        .take(n)
        .collect();
    assert!(!seeds.is_empty(), "no seed in 400 rolls {wanted:?}");
    seeds
}

/// The y of the ridge block of a module on the ground: the roof rises above its 7-high walls
/// and the ridge is the top block.
fn ridge_y(p: &Plan, seed: u64, i: usize) -> i32 {
    7 + profile(p, seed, i).rise(&MEDIEVAL) as i32 - 1
}

/// A block of a roof: stairs, slabs, or a roof's full block.
fn is_roof(block: &str) -> bool {
    let n = name(block);
    n.ends_with("_stairs")
        || n.ends_with("_slab")
        || matches!(
            n,
            "deepslate_tiles" | "spruce_planks" | "dark_oak_planks" | "bricks"
        )
}

/// What a roof block is, in the words of `docs/building.md`.
fn kind(block: &str) -> String {
    let n = name(block);
    if n.ends_with("_stairs") {
        format!("stairs {}", facing_of(block))
    } else if n.ends_with("_slab") {
        if block.contains("type=top") {
            "top slab".into()
        } else {
            "bottom slab".into()
        }
    } else {
        "full".into()
    }
}

fn doors(v: &Volume) -> Vec<([i32; 3], String)> {
    v.iter()
        .filter(|(_, b)| name(b).ends_with("_door"))
        .map(|(p, b)| (p, b.to_owned()))
        .collect()
}

#[test]
fn r_floor_inside_planks_and_a_foundation_ring_on_the_ground() {
    let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, 1);
    for x in 1..=5 {
        for z in 1..=5 {
            assert!(
                name(at(&v, x, 0, z)).ends_with("_planks"),
                "({x},0,{z}) {}",
                at(&v, x, 0, z)
            );
        }
    }
    let ring: BTreeSet<&str> = (0..7)
        .flat_map(|t| [(t, 0), (t, 6), (0, t), (6, t)])
        .map(|(x, z)| name(at(&v, x, 0, z)))
        .collect();
    assert_eq!(ring.len(), 1, "one foundation stone all round: {ring:?}");
    assert!(!ring.iter().next().unwrap().ends_with("_planks"));
}

#[test]
fn r_post_in_every_outer_corner_and_in_the_inner_corner_of_an_l() {
    let lone = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, 1);
    for (x, z) in [(0, 0), (6, 0), (0, 6), (6, 6)] {
        for y in 1..7 {
            assert!(
                is_post(at(&lone, x, y, z)),
                "corner ({x},{y},{z}): {}",
                at(&lone, x, y, z)
            );
        }
    }
    // A (0,0,0), B (1,0,0) along +X, C (0,0,1) along +Z: the inner corner is A's (6, 6).
    let l = build(&plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 1)]), &MEDIEVAL, 1);
    // Up to the walls' top; at beam height a valley gutter may cover the post (R-ROOF-EAVE).
    for y in 1..6 {
        assert!(
            is_post(at(&l, 6, y, 6)),
            "inner corner (6,{y},6): {}",
            at(&l, 6, y, 6)
        );
        assert!(is_post(at(&l, 7, y, 6)), "B's corner on its open side");
        assert!(is_post(at(&l, 6, y, 7)), "C's corner on its open side");
    }
}

#[test]
fn r_wall_on_open_sides_only_with_beams_on_top() {
    // Three modules along X: one house, no walls between them.
    let v = build(&plan(&[(0, 0, 0), (1, 0, 0), (2, 0, 0)]), &MEDIEVAL, 3);
    for x in [6, 7, 13, 14] {
        for y in 1..6 {
            for z in 2..5 {
                assert_eq!(at(&v, x, y, z), "air", "inside the house at ({x},{y},{z})");
            }
        }
    }
    // The long north wall (z = 0) carries a beam along X.
    for x in [1, 2, 4, 8, 15, 19] {
        let beam = at(&v, x, 6, 0);
        assert!(
            name(beam).ends_with("_log") && beam.contains("axis=x"),
            "({x},6,0): {beam}"
        );
    }
}

/// The roof column of a lone module (ridge along X) at `z`, as `docs/building.md` writes each
/// profile: (y, what), bottom first. Rows 0…6 are above the module, −1 and 7 the eaves, −2 and 8
/// the overhanging profile's kick.
fn written_column(profile: RoofProfile, z: i32) -> Vec<(i32, String)> {
    let a = z.min(6 - z); // steps in from the nearer eave row, 0 above the wall
    let side = if z < 3 { "south" } else { "north" };
    let stairs = || format!("stairs {side}");
    let full = || "full".to_string();
    match profile {
        RoofProfile::Standard | RoofProfile::Overhang => match a {
            -2 if profile == RoofProfile::Overhang => vec![(5, stairs())],
            -2 => vec![],
            3 => vec![(10, full())],
            a => vec![(7 + a, stairs())],
        },
        RoofProfile::Steep => match a {
            -2 => vec![],
            -1 => vec![(6, stairs())],
            3 => vec![(13, full())],
            a => vec![(7 + 2 * a, full()), (8 + 2 * a, stairs())],
        },
        RoofProfile::Shallow => match a {
            -2 => vec![],
            -1 => vec![(6, "top slab".into())],
            0 => vec![(7, "bottom slab".into())],
            1 => vec![(7, "top slab".into())],
            2 => vec![(8, "bottom slab".into())],
            _ => vec![(8, full())],
        },
    }
}

#[test]
fn r_roof_profile_every_profile_climbs_as_written() {
    let p = plan(&[(0, 0, 0)]);
    for wanted in RoofProfile::ALL {
        for seed in seeds_with(&p, wanted, 4) {
            let v = build(&p, &MEDIEVAL, seed);
            // Row x = 5 is clear of the chimney (x = 1), the dormer (x = 2…4) and the gables
            // (x = 0, 6); row x = −1 overhangs the open end.
            for x in [5, -1] {
                for z in -2..=8 {
                    // Above the walls inside the module; outside it above the windows' decor.
                    let from = if (0..7).contains(&z) { 7 } else { 4 };
                    let found: Vec<(i32, String)> = (from..24)
                        .filter(|&y| at(&v, x, y, z) != "air")
                        .map(|y| (y, kind(at(&v, x, y, z))))
                        .collect();
                    assert_eq!(
                        found,
                        written_column(wanted, z),
                        "{wanted:?} seed {seed}: column ({x}, {z})"
                    );
                }
            }
        }
    }
}

#[test]
fn r_roof_profile_the_dice_give_every_profile() {
    let p = plan(&[(0, 0, 0)]);
    let mut counts = std::collections::BTreeMap::new();
    for seed in 0..200 {
        *counts.entry(profile(&p, seed, 0)).or_insert(0) += 1;
    }
    // Weights 3 : 3 : 2 : 2 (standard, overhanging, steep, shallow).
    for (wanted, share) in [
        (RoofProfile::Standard, 0.3),
        (RoofProfile::Overhang, 0.3),
        (RoofProfile::Steep, 0.2),
        (RoofProfile::Shallow, 0.2),
    ] {
        let got = counts.get(&wanted).copied().unwrap_or(0) as f64 / 200.0;
        assert!((got - share).abs() < 0.1, "{wanted:?}: {got} of rolls");
    }
}

#[test]
fn r_roof_end_open_ends_overhang_and_are_walled_continuing_roofs_are_whole() {
    let p = plan(&[(0, 0, 0), (1, 0, 0), (2, 0, 0)]);
    for seed in 0..12 {
        let v = build(&p, &MEDIEVAL, seed);
        let ridge = ridge_y(&p, seed, 0);
        // One ridge over the whole row, overhanging one block at both open ends.
        for x in -1..=21 {
            assert!(
                is_roof(at(&v, x, ridge, 3)),
                "seed {seed}: ridge gap at x = {x}"
            );
        }
        assert_eq!(at(&v, -2, ridge, 3), "air");
        assert_eq!(at(&v, 22, ridge, 3), "air");
        // The gable at the open end x = 0 is walled from the walls' top up to the roof.
        for z in 0..7 {
            let roof = (7..24)
                .find(|&y| is_roof(at(&v, 0, y, z)))
                .expect("a roof over every column");
            for y in 7..roof {
                assert_ne!(
                    at(&v, 0, y, z),
                    "air",
                    "seed {seed}: gable hole (0,{y},{z})"
                );
            }
        }
        assert!(!is_roof(at(&v, 0, 7, 3)), "seed {seed}: no gable at all");
        // Over a walled gable no slab leaves its lower half open.
        for z in 0..7 {
            for y in 7..24 {
                assert!(
                    !at(&v, 0, y, z).contains("type=top"),
                    "seed {seed}: a half-open gable at (0,{y},{z})"
                );
            }
        }
        // Its window: in the middle, from the second block above the attic floor, up to two
        // panes with wall above them; none under a shallow roof.
        let panes: Vec<i32> = (7..24)
            .filter(|&y| name(at(&v, 0, y, 3)) == "glass_pane")
            .collect();
        let expected: Vec<i32> = match profile(&p, seed, 0) {
            RoofProfile::Shallow => vec![],
            RoofProfile::Steep => vec![8, 9],
            _ => vec![8],
        };
        assert_eq!(panes, expected, "seed {seed}: the gable window");
        // No gable where the roof continues, between the modules: the attic runs through.
        for x in [6, 7] {
            assert_eq!(
                at(&v, x, 7, 3),
                "air",
                "seed {seed}: a gable inside the row"
            );
        }
    }
}

#[test]
fn r_roof_end_a_roof_meeting_a_taller_neighbour_does_not_overhang_into_it() {
    // A two-level stack at (0,·,0) and a one-level module B at (1,0,0) against it.
    let v = build(&plan(&[(0, 0, 0), (0, 1, 0), (1, 0, 0)]), &MEDIEVAL, 5);
    for y in 6..=10 {
        for z in -1..=7 {
            let b = at(&v, 6, y, z);
            assert!(
                !b.contains("stairs"),
                "B's roof pokes into the stack at (6,{y},{z}): {b}"
            );
        }
    }
    // The stack's top (level 1) carries the roof, its ridge 7 higher than a ground roof's.
    assert_ne!(at(&v, 3, 17, 3), "air");
    // The lower module of the stack has no roof of its own.
    assert!(!at(&v, 3, 9, 0).contains("stairs"));
}

#[test]
fn r_door_one_per_house_facing_open_ground_never_toward_a_close_neighbour() {
    for seed in 0..25 {
        let lone = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        let d = doors(&lone);
        assert_eq!(d.len(), 2, "seed {seed}: one door is two blocks: {d:?}");
        assert!(d.iter().any(|(_, b)| b.contains("half=lower")));
        assert!(d.iter().any(|(_, b)| b.contains("half=upper")));
        // Two houses one module apart: neither door looks at the other house.
        let pair = build(&plan(&[(0, 0, 0), (2, 0, 0)]), &MEDIEVAL, seed);
        let pair_doors = doors(&pair);
        assert_eq!(pair_doors.len(), 4, "seed {seed}: one door per house");
        for (p, b) in pair_doors {
            let east_of_first = p[0] == 6 && b.contains("facing=east");
            let west_of_second = p[0] == 14 && b.contains("facing=west");
            assert!(
                !east_of_first && !west_of_second,
                "seed {seed}: door at {p:?} {b} faces the neighbour"
            );
        }
    }
}

/// The wall line a door stands in, from which way it faces.
fn door_wall(door: &([i32; 3], String)) -> &'static str {
    ["north", "south", "west", "east"]
        .into_iter()
        .find(|f| door.1.contains(&format!("facing={f}")))
        .unwrap()
}

#[test]
fn r_door_goes_to_the_long_side_that_does_not_face_a_close_neighbour() {
    // Two rows of two along X, one module apart in Z: each row's long sides are its ±Z walls,
    // and one of them faces the other row.
    let p = plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 2), (1, 0, 2)]);
    for seed in 0..25 {
        let v = build(&p, &MEDIEVAL, seed);
        for (pos, b) in doors(&v) {
            if pos[2] < 7 {
                assert!(
                    b.contains("facing=north"),
                    "seed {seed}: the first row's door {pos:?} {b}"
                );
            } else {
                assert!(
                    b.contains("facing=south"),
                    "seed {seed}: the second row's door {pos:?} {b}"
                );
            }
        }
    }
}

#[test]
fn r_window_in_every_wall_but_the_door_wall() {
    for seed in 0..12 {
        let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        let door = door_wall(&doors(&v)[0]);
        for (wall, on) in [
            ("north", (|p: [i32; 3]| p[2] == 0) as fn([i32; 3]) -> bool),
            ("south", |p| p[2] == 6),
            ("west", |p| p[0] == 0),
            ("east", |p| p[0] == 6),
        ] {
            let panes = v
                .iter()
                .filter(|(p, b)| name(b) == "glass_pane" && p[1] < 7 && on(*p))
                .count();
            if wall == door {
                assert_eq!(panes, 0, "seed {seed}: windows in the door wall");
            } else {
                assert!(
                    panes == 2 || panes == 4,
                    "seed {seed}: {panes} panes in the {wall} wall"
                );
            }
        }
    }
}

#[test]
fn r_chimney_rises_two_above_the_ridge_when_a_house_has_one() {
    let p = plan(&[(0, 0, 0)]);
    let mut seen = 0;
    for seed in 0..40 {
        let v = build(&p, &MEDIEVAL, seed);
        let top = ridge_y(&p, seed, 0) + 2;
        if at(&v, 1, top, 1) != "air" {
            seen += 1;
            assert_eq!(at(&v, 1, top + 1, 1), "air", "seed {seed}: too tall");
            for y in 1..=top {
                let b = at(&v, 1, y, 1);
                assert!(
                    !is_roof(b) && !name(b).ends_with("_planks") && b != "air",
                    "seed {seed}: y {y}: {b}"
                );
            }
        }
    }
    assert!(
        (5..=30).contains(&seen),
        "a lone house has a chimney 40 % of the time: {seen}/40"
    );
}

#[test]
fn r_extras_stand_on_open_ground_outside_every_module() {
    let p = plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 2)]);
    for seed in 0..30 {
        let v = build(&p, &MEDIEVAL, seed);
        for (pos, b) in v.iter() {
            let n = name(b);
            if n == "barrel" || n.starts_with("potted_") || n == "oak_leaves" {
                let cell = Cell::new(
                    pos[0].div_euclid(7),
                    pos[1].div_euclid(7),
                    pos[2].div_euclid(7),
                );
                assert!(
                    !p.contains(cell),
                    "seed {seed}: {n} inside a module at {pos:?}"
                );
                // On the ground, or (a flower box, R-FLOWERBOX) on a shelf.
                let below = at(&v, pos[0], pos[1] - 1, pos[2]);
                let on_shelf = name(below).ends_with("_trapdoor") && below.contains("half=top");
                assert!(
                    pos[1] == 0 || (n.starts_with("potted_") && on_shelf),
                    "seed {seed}: {n} at {pos:?} on {below}"
                );
            }
        }
    }
}

#[test]
fn r_state_every_block_has_one_spelling() {
    let v = build(
        &plan(&[(0, 0, 0), (1, 0, 0), (0, 1, 0), (3, 0, 3)]),
        &MEDIEVAL,
        9,
    );
    for (_, b) in v.iter() {
        let (id, props) = match b.split_once('[') {
            Some((id, rest)) => (id, rest.strip_suffix(']').expect("closed")),
            None => (b, ""),
        };
        let bare = id.strip_prefix("minecraft:").expect("namespaced");
        assert!(
            bare.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{b}"
        );
        if !props.is_empty() {
            let keys: Vec<&str> = props
                .split(',')
                .map(|kv| kv.split_once('=').expect("k=v").0)
                .collect();
            let mut sorted = keys.clone();
            sorted.sort();
            assert_eq!(keys, sorted, "{b}");
        }
    }
}

#[test]
fn r_seed_same_input_same_blocks_other_seeds_other_looks() {
    let p = plan(&[(0, 0, 0), (1, 0, 0), (0, 1, 0)]);
    assert_eq!(build(&p, &MEDIEVAL, 42), build(&p, &MEDIEVAL, 42));
    let looks: BTreeSet<String> = (0..20)
        .map(|s| name(at(&build(&p, &MEDIEVAL, s), 0, 2, 3)).to_owned())
        .collect();
    assert!(looks.len() >= 2, "twenty seeds gave one wall: {looks:?}");
}

/// The look the town gives the house holding `cell`.
fn look_of(t: &Town, cell: (i32, i32, i32)) -> String {
    let cell = Cell::new(cell.0, cell.1, cell.2);
    let i = houses(t.plan())
        .iter()
        .position(|h| h.modules.contains(&cell))
        .expect("a house holds the cell");
    format!("{:?}", looks(t, &MEDIEVAL)[i])
}

fn placed(doc: &mut Document, cells: &[(i32, i32, i32)]) {
    let cells = cells.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect();
    doc.execute(Command::Build { cells }).unwrap();
}

#[test]
fn r_anchor_a_house_keeps_its_look_whichever_way_it_grows_and_while_it_is_painted() {
    for seed in 1..=40 {
        let mut doc = Document::new(&MEDIEVAL);
        doc.execute(Command::Reseed { from: 0, to: seed }).unwrap();
        placed(&mut doc, &[(0, 0, 0)]);
        let look = look_of(doc.town(), (0, 0, 0));
        for grown in [(-1, 0, 0), (0, 0, -1), (1, 0, 0), (0, 0, 1), (0, 1, 0)] {
            let mut d = doc.clone();
            placed(&mut d, &[grown]);
            assert_eq!(houses(d.plan()).len(), 1);
            assert_eq!(
                look_of(d.town(), (0, 0, 0)),
                look,
                "seed {seed}: grown to {grown:?}"
            );
            // the same module still being painted (not in the journal yet)
            let painting = doc.town().with_plan(d.plan().clone());
            assert_eq!(
                look_of(&painting, (0, 0, 0)),
                look,
                "seed {seed}: painting {grown:?}"
            );
        }
    }
}

#[test]
fn r_anchor_a_module_joining_two_houses_gives_them_the_older_ones_look() {
    let mut differ = 0;
    for seed in 1..=20 {
        let mut doc = Document::new(&MEDIEVAL);
        doc.execute(Command::Reseed { from: 0, to: seed }).unwrap();
        placed(&mut doc, &[(2, 0, 0)]); // older, though not the smaller
        placed(&mut doc, &[(0, 0, 0)]);
        let (older, younger) = (
            look_of(doc.town(), (2, 0, 0)),
            look_of(doc.town(), (0, 0, 0)),
        );
        differ += usize::from(older != younger);
        placed(&mut doc, &[(1, 0, 0)]);
        assert_eq!(houses(doc.plan()).len(), 1);
        assert_eq!(look_of(doc.town(), (0, 0, 0)), older, "seed {seed}");
    }
    assert!(
        differ >= 15,
        "the two houses looked alike in {} of 20 seeds",
        20 - differ
    );
}

#[test]
fn r_anchor_the_builder_builds_again_when_only_the_oldest_module_changed() {
    let mut moved = 0;
    for seed in 1..=10 {
        let mut doc = Document::new(&MEDIEVAL);
        doc.execute(Command::Reseed { from: 0, to: seed }).unwrap();
        placed(&mut doc, &[(0, 0, 0)]);
        placed(&mut doc, &[(1, 0, 0)]);
        let mut builder = hata_gen::Builder::default();
        let before = builder.build(doc.town(), &MEDIEVAL);
        // the same modules, but (0, 0, 0) is now the younger one: the look moves to (1, 0, 0)
        doc.execute(Command::Erase {
            cells: vec![Cell::new(0, 0, 0)],
        })
        .unwrap();
        placed(&mut doc, &[(0, 0, 0)]);
        let after = builder.build(doc.town(), &MEDIEVAL);
        assert_eq!(
            after,
            build_town(doc.town(), &MEDIEVAL),
            "seed {seed}: a kept house was served"
        );
        moved += usize::from(after != before);
    }
    assert!(moved >= 8, "the look moved in only {moved} of 10 seeds");
}

/// The topmost block of a column at or above y = 7.
fn top_of(v: &Volume, x: i32, z: i32) -> &str {
    (7..24)
        .rev()
        .map(|y| at(v, x, y, z))
        .find(|b| *b != "air")
        .unwrap_or("air")
}

#[test]
fn r_roof_valley_a_wing_runs_on_to_the_ridge_it_joins() {
    // A (0,0,0), B (1,0,0) along X, C (0,0,1) along Z. A's ridge takes X (a tie), C's runs
    // along Z into A's side: C's roof runs on over A to A's ridge at z = 3.
    let p = plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 1)]);
    for seed in 0..24 {
        let v = build(&p, &MEDIEVAL, seed);
        let ridge = ridge_y(&p, seed, 0);
        for z in 3..=13 {
            assert!(
                is_roof(at(&v, 3, ridge, z)),
                "seed {seed}: C's ridge stops before A's at z = {z}"
            );
        }
        // No gable between them: C's attic opens into A's.
        assert_eq!(
            at(&v, 3, 7, 7),
            "air",
            "seed {seed}: a wall across the attic"
        );
        // The two roofs meet in valleys along the diagonals: inner corners of stairs.
        if profile(&p, seed, 0) != RoofProfile::Shallow {
            for (x, z) in [(0, 6), (1, 5), (2, 4), (4, 4), (5, 5), (6, 6)] {
                let b = top_of(&v, x, z);
                assert!(
                    name(b).ends_with("_stairs") && b.contains("shape=inner_"),
                    "seed {seed}: no valley at ({x}, {z}): {b}"
                );
            }
        }
        // R-ROOF-EAVE: A has no eave over C, and the attic floor closes the valley's foot.
        for x in 1..6 {
            assert!(
                name(at(&v, x, 6, 6)).ends_with("_planks"),
                "seed {seed}: ({x},6,6) {}",
                at(&v, x, 6, 6)
            );
            assert!(
                !at(&v, x, 6, 7).contains("facing=north"),
                "seed {seed}: A's eave pokes into C at ({x},6,7)"
            );
        }
        // The open north side of A still overhangs.
        assert!(is_roof(at(&v, 3, 6, -1)), "seed {seed}");
    }
}

#[test]
fn r_roof_valley_a_wing_from_the_other_side_joins_with_its_far_end() {
    // The same «Г» mirrored: C (0,0,0) runs along Z into the side of A (0,0,1), whose ridge
    // is at z = 10; C's roof runs on to it with its far (+Z) end.
    let p = plan(&[(0, 0, 1), (1, 0, 1), (0, 0, 0)]);
    for seed in 0..24 {
        let v = build(&p, &MEDIEVAL, seed);
        let ridge = ridge_y(&p, seed, 0);
        for z in 0..=10 {
            assert!(is_roof(at(&v, 3, ridge, z)), "seed {seed}: z = {z}");
        }
        assert_eq!(
            at(&v, 3, 7, 6),
            "air",
            "seed {seed}: a wall across the attic"
        );
        if profile(&p, seed, 0) != RoofProfile::Shallow {
            for (x, z) in [(0, 7), (1, 8), (2, 9), (4, 9), (5, 8), (6, 7)] {
                if at(&v, x, 7, z) != "air" {
                    continue; // R-CHIMNEY's column (1, 1) of A
                }
                let b = top_of(&v, x, z);
                assert!(
                    b.contains("shape=inner_"),
                    "seed {seed}: no valley at ({x}, {z}): {b}"
                );
            }
        }
    }
}

#[test]
fn r_roof_valley_a_t_meets_the_row_on_both_sides_of_the_wing() {
    // A row of three along X and a wing from the middle along +Z.
    let p = plan(&[(0, 0, 0), (1, 0, 0), (2, 0, 0), (1, 0, 1), (1, 0, 2)]);
    for seed in 0..12 {
        let v = build(&p, &MEDIEVAL, seed);
        let ridge = ridge_y(&p, seed, 0);
        for z in 3..=20 {
            assert!(is_roof(at(&v, 10, ridge, z)), "seed {seed}: z = {z}");
        }
        if profile(&p, seed, 0) != RoofProfile::Shallow {
            for (x, z) in [(7, 6), (8, 5), (9, 4), (11, 4), (12, 5), (13, 6)] {
                let b = top_of(&v, x, z);
                assert!(
                    b.contains("shape=inner_"),
                    "seed {seed}: no valley at ({x}, {z}): {b}"
                );
            }
        }
    }
}

#[test]
fn r_attic_a_floor_under_every_roof_and_none_between_storeys() {
    for seed in 0..12 {
        let lone = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        for x in 1..=5 {
            for z in 1..=5 {
                if (x, z) == (1, 1) {
                    continue; // R-CHIMNEY may pass through
                }
                assert!(
                    name(at(&lone, x, 6, z)).ends_with("_planks"),
                    "seed {seed}: ({x},6,{z}) {}",
                    at(&lone, x, 6, z)
                );
            }
        }
        // A two-storey stack: the lower module's ceiling is the upper one's floor.
        let stack = build(&plan(&[(0, 0, 0), (0, 1, 0)]), &MEDIEVAL, seed);
        assert_eq!(at(&stack, 3, 6, 3), "air", "seed {seed}");
        assert!(name(at(&stack, 3, 7, 3)).ends_with("_planks"));
        assert!(name(at(&stack, 3, 13, 3)).ends_with("_planks"));
    }
}

#[test]
fn r_dormer_one_window_on_an_open_slope_of_every_top_module() {
    let lone = plan(&[(0, 0, 0)]);
    let row = plan(&[(0, 0, 0), (1, 0, 0)]);
    for seed in 0..40 {
        let v = build(&lone, &MEDIEVAL, seed);
        // Gable windows stand in the end walls x = 0 and 6; any other pane above the walls is a
        // dormer's.
        let dormers: Vec<[i32; 3]> = v
            .iter()
            .filter(|(p, b)| name(b) == "glass_pane" && p[1] >= 7 && p[0] != 0 && p[0] != 6)
            .map(|(p, _)| p)
            .collect();
        if profile(&lone, seed, 0) == RoofProfile::Shallow {
            assert!(
                dormers.is_empty(),
                "seed {seed}: a dormer under a shallow roof"
            );
            continue;
        }
        assert_eq!(dormers.len(), 1, "seed {seed}: {dormers:?}");
        let [x, y, z] = dormers[0];
        assert_eq!(x, 3, "seed {seed}: in the middle of the slope");
        assert!(
            z == 1 || z == 5,
            "seed {seed}: one row in from the wall: {z}"
        );
        let (front, back) = if z == 1 { (0, 2) } else { (6, 4) };
        assert_eq!(
            at(&v, x, y, front),
            "air",
            "seed {seed}: the window looks out"
        );
        assert_eq!(at(&v, x, y, back), "air", "seed {seed}: and into the attic");
        assert!(is_roof(at(&v, x, y + 1, z)) || at(&v, x, y + 1, z) != "air");
        for side in [2, 4] {
            assert!(
                !is_roof(at(&v, side, y, z)) && at(&v, side, y, z) != "air",
                "seed {seed}: the dormer's cheek ({side},{y},{z})"
            );
        }
        // A row of two: a dormer on each module.
        let r = build(&row, &MEDIEVAL, seed);
        if profile(&row, seed, 0) != RoofProfile::Shallow {
            let n = r
                .iter()
                .filter(|(p, b)| {
                    name(b) == "glass_pane" && p[1] >= 7 && p[0] % 7 != 0 && p[0] % 7 != 6
                })
                .count();
            assert_eq!(n, 2, "seed {seed}: dormers on a row of two");
        }
    }
}

/// The direction one step toward the house from a block outside a wall facing `facing`.
fn inward(facing: &str) -> [i32; 3] {
    match facing {
        "north" => [0, 0, 1],
        "south" => [0, 0, -1],
        "west" => [1, 0, 0],
        _ => [-1, 0, 0],
    }
}

fn facing_of(b: &str) -> &str {
    ["north", "south", "west", "east"]
        .into_iter()
        .find(|f| b.contains(&format!("facing={f}")))
        .unwrap_or("")
}

#[test]
fn r_shutters_hang_open_on_the_wall_beside_windows() {
    let mut seen = 0;
    for seed in 0..30 {
        let v = build(&plan(&[(0, 0, 0), (1, 0, 0)]), &MEDIEVAL, seed);
        for (p, b) in v.iter() {
            if name(b).ends_with("_trapdoor") && b.contains("open=true") {
                seen += 1;
                assert!(
                    matches!(p[1] % 7, 2 | 3),
                    "seed {seed}: a shutter at the height of no window: {p:?}"
                );
                let d = inward(facing_of(b));
                let wall = at(&v, p[0] + d[0], p[1], p[2] + d[2]);
                assert!(
                    wall != "air" && name(wall) != "glass_pane",
                    "seed {seed}: shutter {p:?} hangs on {wall}"
                );
            }
        }
    }
    assert!(seen > 0, "no house in 30 seeds had shutters");
}

#[test]
fn r_flowerbox_a_shelf_and_a_flower_under_windows() {
    let mut seen = 0;
    for seed in 0..30 {
        let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        for (p, b) in v.iter() {
            if name(b).ends_with("_trapdoor") && b.contains("half=top") && b.contains("open=false")
            {
                seen += 1;
                assert!(
                    name(at(&v, p[0], p[1] + 1, p[2])).starts_with("potted_"),
                    "seed {seed}: empty shelf at {p:?}"
                );
                let d = inward(facing_of(b));
                let pane = at(&v, p[0] + d[0], p[1] + 1, p[2] + d[2]);
                assert_eq!(
                    name(pane),
                    "glass_pane",
                    "seed {seed}: the box at {p:?} is under no window"
                );
            }
        }
    }
    assert!(seen > 0, "no house in 30 seeds had flower boxes");
}

#[test]
fn r_roof_profile_an_overhanging_roof_kicks_its_eaves_out_and_down() {
    let p = plan(&[(0, 0, 0)]);
    for seed in 0..30 {
        let v = build(&p, &MEDIEVAL, seed);
        let overhang = profile(&p, seed, 0) == RoofProfile::Overhang;
        for x in -1..=7 {
            for (z, facing) in [(-2, "south"), (8, "north")] {
                let kick = at(&v, x, 5, z);
                assert_eq!(
                    kick.contains("stairs") && kick.contains(&format!("facing={facing}")),
                    overhang,
                    "seed {seed}: ({x},5,{z}) {kick}"
                );
            }
        }
    }
}

/// The direction a stair's `facing` names: where its high side is.
fn direction(facing: &str) -> [i32; 3] {
    match facing {
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

#[test]
fn r_door_step_before_every_ground_door() {
    for seed in 0..20 {
        let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        let (door, b) = doors(&v)
            .into_iter()
            .find(|(_, b)| b.contains("half=lower"))
            .unwrap();
        let toward_house = inward(facing_of(&b));
        let step = at(&v, door[0] - toward_house[0], 0, door[2] - toward_house[2]);
        assert!(
            step.contains("stairs"),
            "seed {seed}: no step before the door: {step}"
        );
        assert_eq!(
            direction(facing_of(step)),
            toward_house,
            "seed {seed}: the step's high side is not toward the house: {step}"
        );
    }
}

#[test]
fn r_stair_shape_corners_turn_as_minecraft_turns_them() {
    use hata_gen::build::{stair_shapes, state};
    let stairs = |facing: &str, half: &str| {
        state(
            "oak_stairs",
            &[
                ("facing", facing),
                ("half", half),
                ("shape", "straight"),
                ("waterlogged", "false"),
            ],
        )
    };
    let shaped = |blocks: &[([i32; 3], &str, &str)]| {
        let mut v = Volume::default();
        for &(p, facing, half) in blocks {
            v.set(p, stairs(facing, half));
        }
        stair_shapes(&mut v);
        v
    };
    let shape = |v: &Volume, p: [i32; 3]| {
        let b = at(v, p[0], p[1], p[2]).to_owned();
        b.split("shape=")
            .nth(1)
            .unwrap()
            .split(',')
            .next()
            .unwrap()
            .to_owned()
    };
    // A valley: behind a north-facing stair, one facing east: an inner corner, turned right.
    let v = shaped(&[
        ([0, 0, 0], "north", "bottom"),
        ([0, 0, 1], "east", "bottom"),
    ]);
    assert_eq!(shape(&v, [0, 0, 0]), "inner_right");
    assert_eq!(shape(&v, [0, 0, 1]), "straight");
    let v = shaped(&[
        ([0, 0, 0], "north", "bottom"),
        ([0, 0, 1], "west", "bottom"),
    ]);
    assert_eq!(shape(&v, [0, 0, 0]), "inner_left");
    // A hip: in front of a north-facing stair, one facing east: an outer corner.
    let v = shaped(&[
        ([0, 0, 0], "north", "bottom"),
        ([0, 0, -1], "east", "bottom"),
    ]);
    assert_eq!(shape(&v, [0, 0, 0]), "outer_right");
    let v = shaped(&[
        ([0, 0, 0], "north", "bottom"),
        ([0, 0, -1], "west", "bottom"),
    ]);
    assert_eq!(shape(&v, [0, 0, 0]), "outer_left");
    // It may not turn toward a stair that faces its own way: a straight run stays straight.
    let v = shaped(&[
        ([0, 0, 0], "north", "bottom"),
        ([0, 0, -1], "east", "bottom"),
        ([-1, 0, 0], "north", "bottom"),
    ]);
    assert_eq!(shape(&v, [0, 0, 0]), "straight");
    // Halves do not join.
    let v = shaped(&[([0, 0, 0], "north", "bottom"), ([0, 0, 1], "east", "top")]);
    assert_eq!(shape(&v, [0, 0, 0]), "straight");
}

#[test]
fn r_reroll_new_dice_for_one_house_the_others_keep_theirs() {
    // House one: two modules at x = 0…13; house two: a lone module at x = 28…34.
    let p = plan(&[(0, 0, 0), (1, 0, 0), (4, 0, 0)]);
    let base = build(&p, &MEDIEVAL, 5);
    assert_eq!(build_town(&town(&p, 5, &Rerolls::new()), &MEDIEVAL), base);
    let part = |v: &Volume, second: bool| -> Vec<([i32; 3], String)> {
        v.iter()
            .filter(|(q, _)| (q[0] >= 21) == second)
            .map(|(q, b)| (q, b.to_owned()))
            .collect()
    };
    let mut seen = BTreeSet::new();
    let mut changed = 0;
    for n in 1..=8u32 {
        // A reroll counts on whichever module of the house it named.
        for cell in [Cell::new(0, 0, 0), Cell::new(1, 0, 0)] {
            let rerolls = Rerolls::from([(cell, n)]);
            let v = build_town(&town(&p, 5, &rerolls), &MEDIEVAL);
            assert_eq!(
                part(&v, true),
                part(&base, true),
                "n {n}: the other house changed"
            );
            changed += usize::from(part(&v, false) != part(&base, false));
            seen.insert(format!("{:?}", looks(&town(&p, 5, &rerolls), &MEDIEVAL)[0]));
        }
    }
    assert!(
        changed >= 12,
        "rerolls changed the house {changed} times of 16"
    );
    assert!(seen.len() >= 4, "eight counts gave {} looks", seen.len());
    // A count kept on a cell with no module changes nothing.
    let stray = Rerolls::from([(Cell::new(9, 0, 9), 3)]);
    assert_eq!(build_town(&town(&p, 5, &stray), &MEDIEVAL), base);
}

#[test]
fn r_roof_eave_a_roof_never_reaches_into_another_module() {
    // Two houses touching only at a corner, and a stack beside a low house: every eave and
    // overhang that would reach into another module stays out of it.
    let diagonal = plan(&[(0, 0, 0), (1, 0, 1)]);
    for seed in 0..12 {
        let v = build(&diagonal, &MEDIEVAL, seed);
        for y in 1..=6 {
            assert!(
                is_post(at(&v, 6, y, 6)),
                "seed {seed}: (6,{y},6) {}",
                at(&v, 6, y, 6)
            );
            assert!(
                is_post(at(&v, 7, y, 7)),
                "seed {seed}: (7,{y},7) {}",
                at(&v, 7, y, 7)
            );
        }
    }
}

#[test]
fn r_rebuild_a_change_rebuilds_only_the_houses_it_touches() {
    use hata_gen::Builder;
    let fresh =
        |p: &Plan, seed: u64, rerolls: &Rerolls| build_town(&town(p, seed, rerolls), &MEDIEVAL);
    let none = Rerolls::new();
    // Three houses far apart: a row of two at x 0…1, lone ones at x 6 and x 12.
    let mut cells = vec![(0, 0, 0), (1, 0, 0), (6, 0, 0), (12, 0, 0)];
    let mut b = Builder::default();
    let v = b.build(&town(&plan(&cells), 3, &none), &MEDIEVAL);
    assert_eq!(v, fresh(&plan(&cells), 3, &none));
    assert_eq!(b.houses_built(), 3);
    // Nothing changed: nothing built.
    assert_eq!(b.build(&town(&plan(&cells), 3, &none), &MEDIEVAL), v);
    assert_eq!(b.houses_built(), 3);
    // A module on top of the first house: only that house again.
    cells.push((0, 1, 0));
    let p = plan(&cells);
    assert_eq!(b.build(&town(&p, 3, &none), &MEDIEVAL), fresh(&p, 3, &none));
    assert_eq!(b.houses_built(), 4);
    // A reroll of the house at x 6: only it.
    let rerolled = Rerolls::from([(Cell::new(6, 0, 0), 1)]);
    assert_eq!(
        b.build(&town(&p, 3, &rerolled), &MEDIEVAL),
        fresh(&p, 3, &rerolled)
    );
    assert_eq!(b.houses_built(), 5);
    // A new lone module two cells from the house at x 12 (where its door looks for open
    // ground): the new house, and that house, which may now face elsewhere.
    cells.push((14, 0, 0));
    let p = plan(&cells);
    assert_eq!(
        b.build(&town(&p, 3, &rerolled), &MEDIEVAL),
        fresh(&p, 3, &rerolled)
    );
    assert_eq!(b.houses_built(), 7);
    // Another seed: every house.
    assert_eq!(
        b.build(&town(&p, 4, &rerolled), &MEDIEVAL),
        fresh(&p, 4, &rerolled)
    );
    assert_eq!(b.houses_built(), 11);
    // It keeps only the houses of the last town, not every house it ever built.
    assert_eq!(b.houses_stored(), 4);
    let fewer = plan(&[(0, 0, 0)]);
    assert_eq!(
        b.build(&town(&fewer, 4, &rerolled), &MEDIEVAL),
        fresh(&fewer, 4, &rerolled)
    );
    assert_eq!(b.houses_stored(), 1);
}

#[test]
fn r_rebuild_where_two_houses_meet_the_later_one_wins() {
    // An «Г» along Z and a module touching it only at a corner: their roof overhangs cross at
    // (6, 7, 14), outside both. The houses go in order of their first modules, (0,0,0) first.
    let both = build(&plan(&[(0, 0, 0), (0, 0, 1), (1, 0, 2)]), &MEDIEVAL, 0);
    let first = build(&plan(&[(0, 0, 0), (0, 0, 1)]), &MEDIEVAL, 0);
    let second = build(&plan(&[(1, 0, 2)]), &MEDIEVAL, 0);
    let what = |b: &str| (name(b).to_owned(), facing_of(b).to_owned());
    let (f, s) = (at(&first, 6, 7, 14), at(&second, 6, 7, 14));
    assert_ne!(
        what(f),
        what(s),
        "both houses put a block there, different ones"
    );
    assert_eq!(
        what(at(&both, 6, 7, 14)),
        what(s),
        "the later house's block stands"
    );
}

/// A town of this plan with these additions, seed `seed`.
fn with_additions(
    cells: &[(i32, i32, i32)],
    additions: &[((i32, i32, i32), hata_core::Side, hata_core::Addition)],
    seed: u64,
) -> Town {
    let adds: Additions = additions
        .iter()
        .map(|&((x, y, z), side, kind)| ((Cell::new(x, y, z), side), kind))
        .collect();
    Town::new(plan(cells), seed, Rerolls::new(), adds)
}

#[test]
fn r_porch_a_floor_posts_a_railing_and_a_roof_before_the_door() {
    use hata_core::{Addition, Side};
    for seed in 0..20 {
        let t = with_additions(
            &[(0, 0, 0)],
            &[((0, 0, 0), Side::North, Addition::Porch)],
            seed,
        );
        let v = build_town(&t, &MEDIEVAL);
        // The north wall is z = 0; the porch is z = −1 and −2, x = 1…5.
        for x in 1..=5 {
            for z in [-1, -2] {
                assert!(
                    name(at(&v, x, 0, z)).ends_with("_planks"),
                    "seed {seed}: floor ({x},0,{z})"
                );
            }
        }
        for x in [1, 5] {
            for y in 1..=3 {
                assert!(is_post(at(&v, x, y, -2)), "seed {seed}: post ({x},{y},-2)");
            }
        }
        assert!(
            name(at(&v, 2, 1, -2)).ends_with("_fence") && at(&v, 2, 1, -2).contains("west=true")
        );
        assert!(
            name(at(&v, 4, 1, -2)).ends_with("_fence") && at(&v, 4, 1, -2).contains("east=true")
        );
        assert_eq!(at(&v, 3, 1, -2), "air", "seed {seed}: the way in");
        for (z, y) in [(-1, 5), (-2, 4), (-3, 3)] {
            for x in 0..7 {
                let b = at(&v, x, y, z);
                assert!(
                    b.contains("_stairs") && b.contains("facing=south"),
                    "seed {seed}: roof ({x},{y},{z}) {b}"
                );
            }
        }
        // R-DOOR: the door is the porch's, and nothing stands before it.
        let lower = doors(&v)
            .into_iter()
            .find(|(_, b)| b.contains("half=lower"))
            .unwrap();
        assert_eq!(
            lower.0,
            [3, 1, 0],
            "seed {seed}: the door is on the porch's wall"
        );
        assert!(lower.1.contains("facing=north"));
        assert_eq!(at(&v, 3, 1, -1), "air");
        assert_eq!(at(&v, 3, 2, -1), "air");
    }
}

#[test]
fn r_awning_two_rows_of_roof_above_the_windows_on_any_floor() {
    use hata_core::{Addition, Side};
    let t = with_additions(
        &[(0, 0, 0), (0, 1, 0)],
        &[
            ((0, 0, 0), Side::East, Addition::Awning),
            ((0, 1, 0), Side::East, Addition::Awning),
        ],
        4,
    );
    let v = build_town(&t, &MEDIEVAL);
    for floor in [0, 7] {
        for z in 0..7 {
            for (x, y) in [(7, floor + 4), (8, floor + 3)] {
                let b = at(&v, x, y, z);
                assert!(
                    b.contains("_stairs") && b.contains("facing=west"),
                    "({x},{y},{z}) {b}"
                );
            }
        }
    }
}

#[test]
fn r_stairs_a_run_along_the_wall_to_a_door_upstairs() {
    use hata_core::{Addition, Side};
    for seed in 0..12 {
        let t = with_additions(
            &[(0, 0, 0), (0, 1, 0)],
            &[((0, 0, 0), Side::North, Addition::Stairs)],
            seed,
        );
        let v = build_town(&t, &MEDIEVAL);
        // One block out from the north wall (z = −1), rising one a block eastward from the
        // ground at x = −2 to a landing level with the upper floor at x = 5…6.
        for (i, x) in (-2..=4).enumerate() {
            let y = i as i32;
            let b = at(&v, x, y, -1);
            assert!(
                b.contains("_stairs") && b.contains("facing=east"),
                "seed {seed}: step ({x},{y},-1) {b}"
            );
            for below in 0..y {
                assert!(!is_roof(at(&v, x, below, -1)) && at(&v, x, below, -1) != "air");
            }
            assert_eq!(
                at(&v, x, y + 1, -1),
                "air",
                "seed {seed}: room above ({x},{},-1)",
                y + 1
            );
        }
        for x in [5, 6] {
            assert!(
                name(at(&v, x, 7, -1)).ends_with("_planks"),
                "seed {seed}: landing x {x}"
            );
            for y in 0..7 {
                assert_ne!(
                    at(&v, x, y, -1),
                    "air",
                    "seed {seed}: the pier ({x},{y},-1)"
                );
            }
        }
        // The door upstairs, before the landing, with its way clear.
        let upper: Vec<_> = doors(&v).into_iter().filter(|(p, _)| p[1] >= 7).collect();
        assert_eq!(upper.len(), 2, "seed {seed}: {upper:?}");
        assert!(upper.iter().any(|(p, b)| *p == [5, 8, 0]
            && b.contains("half=lower")
            && b.contains("facing=north")));
        assert_eq!(at(&v, 5, 8, -1), "air");
        assert_eq!(at(&v, 5, 9, -1), "air");
        // R-DOOR: the ground door is never behind the stairs.
        let ground = doors(&v)
            .into_iter()
            .find(|(p, b)| p[1] < 7 && b.contains("half=lower"))
            .unwrap();
        assert_ne!(
            ground.0[2], 0,
            "seed {seed}: the ground door on the stairs' wall"
        );
    }
}

#[test]
fn r_additions_stand_only_while_their_side_is_a_wall() {
    use hata_core::{Addition, Side};
    // A porch on the east of (0,0,0) once (1,0,0) stands there, and stairs whose upper module
    // is gone: neither is built; nothing of them shows.
    let t = with_additions(
        &[(0, 0, 0), (1, 0, 0)],
        &[
            ((0, 0, 0), Side::East, Addition::Porch),
            ((1, 0, 0), Side::North, Addition::Stairs),
        ],
        3,
    );
    let v = build_town(&t, &MEDIEVAL);
    assert_eq!(v, build(&plan(&[(0, 0, 0), (1, 0, 0)]), &MEDIEVAL, 3));
    // Stairs whose upper floor has a module beside it on their side: no door to lead to.
    let cells = [(0, 0, 0), (0, 1, 0), (0, 1, -1)];
    let t = with_additions(&cells, &[((0, 0, 0), Side::North, Addition::Stairs)], 3);
    assert_eq!(
        build_town(&t, &MEDIEVAL),
        build(&plan(&cells), &MEDIEVAL, 3)
    );
}

#[test]
fn r_rebuild_an_addition_rebuilds_only_its_house() {
    use hata_core::{Addition, Side};
    let cells = [(0, 0, 0), (6, 0, 0)];
    let mut b = hata_gen::Builder::default();
    b.build(&with_additions(&cells, &[], 2), &MEDIEVAL);
    assert_eq!(b.houses_built(), 2);
    let t = with_additions(&cells, &[((6, 0, 0), Side::West, Addition::Awning)], 2);
    assert_eq!(b.build(&t, &MEDIEVAL), build_town(&t, &MEDIEVAL));
    assert_eq!(b.houses_built(), 3, "only the house with the awning");
}
