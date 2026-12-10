//! What stands against the walls (`docs/building.md`, R-PORCH, R-AWNING, R-STAIRS). Positions
//! are given against one wall side of one module: `t` along the wall (0…W−1, as `on_wall`
//! counts it), `d` blocks out from it (1 is the first block outside), `dy` up from the module's
//! floor.

use hata_core::{Addition, Cell, Face};

use super::passes::{Job, facing, on_wall, opposite, outside};
use super::{Volume, state};

/// The position `t` along, `d` out and `dy` up from `side` of `cell`.
fn at(job: &Job, cell: Cell, side: Face, t: i32, d: i32, dy: i32) -> [i32; 3] {
    let mut p = on_wall(job, cell, side, t, dy);
    for _ in 0..d {
        p = outside(p, side);
    }
    p
}

/// Which way a stair climbing toward larger `t` faces (its high side), for a wall on `side`.
fn up_along(side: Face) -> &'static str {
    match side {
        Face::NegZ | Face::PosZ => "east",
        _ => "south",
    }
}

/// Every addition on this house's walls that can stand (`Job::addition`), in order of module
/// and side.
pub fn additions(job: &Job, volume: &mut Volume) {
    for &(cell, side) in &job.house.walls {
        match job.addition(cell, side) {
            Some(Addition::Porch) => porch(job, cell, side, volume),
            Some(Addition::Awning) => awning(job, cell, side, volume),
            Some(Addition::Stairs) => stairs(job, cell, side, volume),
            None => {}
        }
    }
}

/// Roof stairs with their high side toward the wall.
fn roof_stair(job: &Job, side: Face) -> String {
    state(
        job.palette.roof_stairs,
        &[
            ("facing", facing(opposite(side))),
            ("half", "bottom"),
            ("shape", "straight"),
            ("waterlogged", "false"),
        ],
    )
}

/// Set `block` at `p` unless `p` lies inside a module (another house's, say).
fn put(job: &Job, volume: &mut Volume, p: [i32; 3], block: String) {
    if !job.inside_any_module(p) {
        volume.set(p, block);
    }
}

/// R-PORCH: a plank floor 2 deep and 5 wide before the wall, log posts at its outer corners, a
/// railing between them with the middle open, and a lean-to roof of three rows sloping away.
fn porch(job: &Job, cell: Cell, side: Face, volume: &mut Volume) {
    let w = job.w();
    for d in 1..=2 {
        for t in 1..=w - 2 {
            put(job, volume, at(job, cell, side, t, d, 0), job.planks());
        }
    }
    let (lo, hi) = (1, w - 2);
    for t in [lo, hi] {
        for dy in 1..=3 {
            put(job, volume, at(job, cell, side, t, 2, dy), job.log("y"));
        }
    }
    // The railing joins the posts; the middle stays open, before the door.
    let fence = format!("{}_fence", job.palette.wood);
    let along_x = matches!(side, Face::NegZ | Face::PosZ);
    for (t, toward_low) in [(lo + 1, true), (hi - 1, false)] {
        let (east, west, north, south) = match (along_x, toward_low) {
            (true, true) => ("false", "true", "false", "false"),
            (true, false) => ("true", "false", "false", "false"),
            (false, true) => ("false", "false", "true", "false"),
            (false, false) => ("false", "false", "false", "true"),
        };
        let rail = state(
            &fence,
            &[
                ("east", east),
                ("north", north),
                ("south", south),
                ("waterlogged", "false"),
                ("west", west),
            ],
        );
        put(job, volume, at(job, cell, side, t, 2, 1), rail);
    }
    for (d, dy) in [(1, 5), (2, 4), (3, 3)] {
        for t in 0..w {
            put(
                job,
                volume,
                at(job, cell, side, t, d, dy),
                roof_stair(job, side),
            );
        }
    }
}

/// R-AWNING: two rows of roof stairs above the windows, the upper one against the wall.
fn awning(job: &Job, cell: Cell, side: Face, volume: &mut Volume) {
    for (d, dy) in [(1, 4), (2, 3)] {
        for t in 0..job.w() {
            put(
                job,
                volume,
                at(job, cell, side, t, d, dy),
                roof_stair(job, side),
            );
        }
    }
}

/// R-STAIRS: a run of stairs one block out along the wall, from the ground up to a landing
/// before a door on the floor above; the run stands on stone, the landing on a stone pier.
fn stairs(job: &Job, cell: Cell, side: Face, volume: &mut Volume) {
    let above = cell.above();
    let (w, h) = (job.w(), job.h());
    let door_t = w - 2;
    let stone = state(job.palette.foundation, &[]);
    let step = state(
        &super::passes::stairs_of(job.palette.foundation),
        &[
            ("facing", up_along(side)),
            ("half", "bottom"),
            ("shape", "straight"),
            ("waterlogged", "false"),
        ],
    );
    // Steps rise one a block to the landing: the last one is one below the upper floor.
    let first = door_t - h;
    for (i, t) in (first..door_t).enumerate() {
        let dy = i as i32;
        for below in 0..dy {
            put(job, volume, at(job, cell, side, t, 1, below), stone.clone());
        }
        put(job, volume, at(job, cell, side, t, 1, dy), step.clone());
    }
    // The landing is level with the upper floor, on stone to the ground.
    for t in door_t..w {
        for dy in 0..h {
            put(job, volume, at(job, cell, side, t, 1, dy), stone.clone());
        }
        put(job, volume, at(job, cell, side, t, 1, h), job.planks());
    }
    // The door on the floor above, and nothing in front of it.
    for (dy, half) in [(1, "lower"), (2, "upper")] {
        let door = state(
            &format!("{}_door", job.palette.wood),
            &[
                ("facing", facing(side)),
                ("half", half),
                ("hinge", "left"),
                ("open", "false"),
                ("powered", "false"),
            ],
        );
        volume.set(on_wall(job, above, side, door_t, dy), door);
        volume.remove(at(job, above, side, door_t, 1, dy));
    }
}
