//! The building rules of `docs/building.md`, one test per rule, on planted plans. Positions
//! are world blocks; a Medieval module is 7×7×7, so module (cx, cy, cz) starts at
//! (7cx, 7cy, 7cz).

use std::collections::BTreeSet;

use hata_core::{Cell, Plan, style::MEDIEVAL};
use hata_gen::{Volume, build};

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

#[test]
fn r_roof_profile_a_lone_module_gets_a_full_gable_four_above_it() {
    let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, 1);
    // A lone module takes a ridge along X; both ends are open, so it runs x = -1..=7.
    for x in -1..=7 {
        let ridge = at(&v, x, 10, 3);
        assert!(
            !ridge.contains("stairs") && ridge != "air",
            "ridge at ({x},10,3): {ridge}"
        );
        for (k, (z_low, z_high)) in [(-1, 7), (0, 6), (1, 5), (2, 4)].into_iter().enumerate() {
            let y = 6 + k as i32;
            if x == 1 && z_low == 1 {
                continue; // R-CHIMNEY may stand in column (1, 1) and replace this stair
            }
            let (low, high) = (at(&v, x, y, z_low), at(&v, x, y, z_high));
            assert!(
                low.contains("stairs") && low.contains("facing=south"),
                "({x},{y},{z_low}) {low}"
            );
            assert!(
                high.contains("stairs") && high.contains("facing=north"),
                "({x},{y},{z_high}) {high}"
            );
        }
    }
}

#[test]
fn r_roof_end_open_ends_overhang_and_are_walled_continuing_roofs_are_whole() {
    let v = build(&plan(&[(0, 0, 0), (1, 0, 0), (2, 0, 0)]), &MEDIEVAL, 3);
    // One ridge over the whole row, overhanging one block at both open ends.
    for x in -1..=21 {
        assert_ne!(at(&v, x, 10, 3), "air", "ridge gap at x = {x}");
    }
    assert_eq!(at(&v, -2, 10, 3), "air");
    assert_eq!(at(&v, 22, 10, 3), "air");
    // The gable at the open end x = 0 is walled under the slopes (one block may be a window).
    let gable = [
        (1, 7),
        (2, 7),
        (2, 8),
        (3, 7),
        (3, 8),
        (3, 9),
        (4, 7),
        (4, 8),
        (5, 7),
    ];
    for (z, y) in gable {
        assert_ne!(at(&v, 0, y, z), "air", "gable hole at (0,{y},{z})");
    }
    // No gable where the roof continues, between the modules.
    for x in [6, 7] {
        assert_eq!(at(&v, x, 8, 3), "air", "a gable inside the row at x = {x}");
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
    let mut seen = 0;
    for seed in 0..40 {
        let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        if at(&v, 1, 12, 1) != "air" {
            seen += 1;
            for y in 1..=12 {
                let b = at(&v, 1, y, 1);
                assert!(
                    !b.contains("stairs") && !name(b).ends_with("_planks"),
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

#[test]
fn r_roof_eave_and_end_an_l_closes_its_valley_and_its_attic() {
    // A (0,0,0), B (1,0,0) along X, C (0,0,1) along Z. A's ridge takes X (a tie); C's runs
    // along Z into A: C's end at z = 7 is blocked by A, and A has C beside it on +Z.
    let v = build(&plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 1)]), &MEDIEVAL, 1);
    for x in 1..6 {
        // A's +Z side: no eave into C, a gutter at beam height instead.
        let gutter = at(&v, x, 6, 6);
        assert!(
            gutter != "air" && !gutter.contains("stairs"),
            "A's gutter ({x},6,6): {gutter}"
        );
        assert!(
            !at(&v, x, 6, 7).contains("facing=north"),
            "A's eave pokes into C at ({x},6,7)"
        );
    }
    // C's blocked end z = 7 is walled under its slopes: no attic opening onto A's lower roof.
    for (x, y) in [
        (1, 7),
        (2, 7),
        (2, 8),
        (3, 7),
        (3, 8),
        (3, 9),
        (4, 7),
        (4, 8),
        (5, 7),
    ] {
        assert_ne!(at(&v, x, y, 7), "air", "C's gable hole at ({x},{y},7)");
    }
    // The open north side of A still overhangs.
    assert!(at(&v, 3, 6, -1).contains("stairs"));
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
fn r_roof_flare_kicks_the_eave_out_and_down_on_open_sides() {
    let mut flared = 0;
    for seed in 0..30 {
        let v = build(&plan(&[(0, 0, 0)]), &MEDIEVAL, seed);
        let kicks: Vec<bool> = (-1..=7)
            .map(|x| at(&v, x, 5, -2).contains("stairs"))
            .collect();
        if kicks.iter().any(|&k| k) {
            flared += 1;
            assert!(
                kicks.iter().all(|&k| k),
                "seed {seed}: a broken flare {kicks:?}"
            );
            for x in -1..=7 {
                assert!(
                    at(&v, x, 5, 8).contains("facing=north"),
                    "seed {seed}: the other side has no flare at x {x}"
                );
            }
        }
    }
    assert!(
        (3..=27).contains(&flared),
        "flared eaves are a coin toss: {flared}/30"
    );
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
