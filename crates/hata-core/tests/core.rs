//! The model's contract: commands apply whole or not at all, the journal replays to the same
//! plan, a stroke keeps to its level, and picking finds the module or ground under a ray.

use glam::Vec3;
use hata_core::style::MEDIEVAL;
use hata_core::{
    Cell, Command, CommandError, Document, Face, Hit, Plan, Project, ProjectError, Ray, Stroke,
    Tool, pick, pick_at_level, plane_cell,
};

fn c(x: i32, y: i32, z: i32) -> Cell {
    Cell::new(x, y, z)
}

fn build(cells: &[Cell]) -> Command {
    Command::Build {
        cells: cells.to_vec(),
    }
}

fn erase(cells: &[Cell]) -> Command {
    Command::Erase {
        cells: cells.to_vec(),
    }
}

fn cells(plan: &Plan) -> Vec<Cell> {
    plan.iter().collect()
}

#[test]
fn a_hand_written_project_file_replays_to_the_plan_it_describes() {
    let text = include_str!("data/two-modules.hata.json");
    let project = Project::from_json(text).unwrap();
    let doc = Document::from_project(&project).unwrap();
    // Built (0,0,0) and (1,0,0), then (0,1,0) on top, then erased (1,0,0).
    assert_eq!(cells(doc.plan()), vec![c(0, 0, 0), c(0, 1, 0)]);
    assert_eq!(doc.history().len(), 3);
}

#[test]
fn a_saved_document_replays_to_the_same_plan() {
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0), c(1, 0, 0), c(2, 0, 0)]))
        .unwrap();
    doc.execute(build(&[c(1, 1, 0)])).unwrap();
    doc.execute(erase(&[c(2, 0, 0)])).unwrap();
    doc.execute(build(&[c(-3, 0, 5)])).unwrap();
    doc.undo();
    let text = doc.to_project().to_json();
    let again = Document::from_project(&Project::from_json(&text).unwrap()).unwrap();
    assert_eq!(again.plan(), doc.plan());
    assert_eq!(
        cells(again.plan()),
        vec![c(0, 0, 0), c(1, 0, 0), c(1, 1, 0)]
    );
    // The undone command is not part of the project.
    assert_eq!(again.history().len(), 3);
}

#[test]
fn undo_and_redo_walk_the_journal_both_ways() {
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0)])).unwrap();
    doc.execute(build(&[c(0, 1, 0)])).unwrap();
    let full = doc.plan().clone();
    assert!(doc.undo());
    assert_eq!(cells(doc.plan()), vec![c(0, 0, 0)]);
    assert!(doc.undo());
    assert!(doc.plan().is_empty());
    assert!(!doc.undo());
    assert!(doc.redo());
    assert!(doc.redo());
    assert!(!doc.redo());
    assert_eq!(doc.plan(), &full);
    // A new command drops what was undone.
    doc.undo();
    doc.execute(build(&[c(5, 0, 5)])).unwrap();
    assert!(!doc.can_redo());
}

#[test]
fn a_refused_command_names_its_reason_and_changes_nothing() {
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0)])).unwrap();
    let before = doc.plan().clone();
    let cases = [
        (build(&[]), CommandError::Empty),
        (
            build(&[c(1, 0, 0), c(1, 0, 0)]),
            CommandError::Repeated(c(1, 0, 0)),
        ),
        (
            build(&[c(1, 0, 0), c(0, 0, 0)]),
            CommandError::Occupied(c(0, 0, 0)),
        ),
        (
            erase(&[c(0, 0, 0), c(9, 0, 9)]),
            CommandError::Missing(c(9, 0, 9)),
        ),
        (build(&[c(0, -1, 0)]), CommandError::Level(c(0, -1, 0))),
        (
            build(&[c(0, MEDIEVAL.max_level + 1, 0)]),
            CommandError::Level(c(0, MEDIEVAL.max_level + 1, 0)),
        ),
    ];
    for (command, reason) in cases {
        assert_eq!(doc.execute(command.clone()), Err(reason), "{command:?}");
        assert_eq!(doc.plan(), &before, "{command:?} changed the plan");
    }
    assert_eq!(doc.history().len(), 1);
}

#[test]
fn a_project_from_a_newer_or_foreign_format_is_refused_by_name() {
    let newer =
        r#"{"format":"hata.project","version":2,"style":"medieval","journal":[],"layers":[]}"#;
    assert!(matches!(
        Project::from_json(newer),
        Err(ProjectError::Version(2))
    ));
    let foreign = r#"{"format":"something","version":1}"#;
    assert!(
        matches!(Project::from_json(foreign), Err(ProjectError::Format(f)) if f == "something")
    );
    let style = Project::new("desert", vec![]);
    assert!(matches!(Document::from_project(&style), Err(ProjectError::Style(s)) if s == "desert"));
    let broken = Project::new("medieval", vec![build(&[c(0, 0, 0)]), build(&[c(0, 0, 0)])]);
    assert!(matches!(
        Document::from_project(&broken),
        Err(ProjectError::Command {
            index: 1,
            error: CommandError::Occupied(_)
        })
    ));
}

/// A ray straight down onto the block column (x, z).
fn down(x: f32, z: f32) -> Ray {
    Ray {
        origin: Vec3::new(x, 100.0, z),
        dir: Vec3::new(0.0, -1.0, 0.0),
    }
}

#[test]
fn picking_finds_the_ground_cell_under_the_ray_on_both_sides_of_zero() {
    let plan = Plan::default();
    // A module is 7 blocks wide: x = 10.5 is in module column 1, x = -0.5 in column -1.
    let Some(Hit::Ground { cell, .. }) = pick(&plan, &MEDIEVAL, down(10.5, 3.5)) else {
        panic!("expected ground")
    };
    assert_eq!(cell, c(1, 0, 0));
    let Some(Hit::Ground { cell, .. }) = pick(&plan, &MEDIEVAL, down(-0.5, -7.5)) else {
        panic!("expected ground")
    };
    assert_eq!(cell, c(-1, 0, -2));
}

#[test]
fn picking_finds_the_face_the_ray_enters_and_building_goes_against_it() {
    let plan: Plan = [c(0, 0, 0), c(0, 1, 0)].into_iter().collect();
    // From above: the top of the stack, level 1; a new module goes on level 2.
    let hit = pick(&plan, &MEDIEVAL, down(3.5, 3.5)).unwrap();
    assert!(matches!(hit, Hit::Module { cell, face: Face::PosY, .. } if cell == c(0, 1, 0)));
    assert_eq!(hit.build_target(), Some(c(0, 2, 0)));
    // From the +X side at the height of level 0: the module beside it is (1, 0, 0).
    let side = Ray {
        origin: Vec3::new(50.0, 3.0, 3.5),
        dir: Vec3::new(-1.0, 0.0, 0.0),
    };
    let hit = pick(&plan, &MEDIEVAL, side).unwrap();
    assert!(matches!(hit, Hit::Module { cell, face: Face::PosX, .. } if cell == c(0, 0, 0)));
    assert_eq!(hit.build_target(), Some(c(1, 0, 0)));
    // From below the ground nothing is built under level 0.
    let up = Ray {
        origin: Vec3::new(3.5, -5.0, 3.5),
        dir: Vec3::new(0.0, 1.0, 0.0),
    };
    let hit = pick(&plan, &MEDIEVAL, up).unwrap();
    assert!(matches!(
        hit,
        Hit::Module {
            face: Face::NegY,
            ..
        }
    ));
    assert_eq!(hit.build_target(), None);
}

#[test]
fn a_drag_keeps_to_its_level_and_builds_only_on_support() {
    let plan: Plan = [c(0, 0, 0), c(1, 0, 0)].into_iter().collect();
    // Press on the roof of (0,0,0): the stroke builds on level 1.
    let hit = pick(&plan, &MEDIEVAL, down(3.5, 3.5)).unwrap();
    let mut stroke = Stroke::begin(Tool::Build, 1, &plan, &MEDIEVAL, hit).unwrap();
    assert_eq!(stroke.level(), 1);
    assert_eq!(
        stroke.drag_to(&plan, c(1, 1, 0)),
        1,
        "on (1,0,0): supported"
    );
    assert_eq!(
        stroke.drag_to(&plan, c(2, 1, 0)),
        0,
        "over bare ground: not supported"
    );
    assert_eq!(
        stroke.drag_to(&plan, c(2, 0, 0)),
        0,
        "another level: ignored"
    );
    assert_eq!(stroke.cells(), &[c(0, 1, 0), c(1, 1, 0)]);
    let after = stroke.preview(&plan);
    assert!(after.contains(c(1, 1, 0)) && !after.contains(c(2, 1, 0)));
    assert_eq!(stroke.command(), build(&[c(0, 1, 0), c(1, 1, 0)]));
}

#[test]
fn a_fast_drag_fills_the_cells_it_jumped_over() {
    let plan = Plan::default();
    let hit = pick(&plan, &MEDIEVAL, down(3.5, 3.5)).unwrap();
    let mut stroke = Stroke::begin(Tool::Build, 1, &plan, &MEDIEVAL, hit).unwrap();
    assert_eq!(stroke.drag_to(&plan, c(4, 0, 0)), 4);
    assert_eq!(stroke.drag_to(&plan, c(4, 0, 2)), 2);
    let expected = [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (4, 1), (4, 2)];
    let expected: Vec<Cell> = expected.iter().map(|&(x, z)| c(x, 0, z)).collect();
    assert_eq!(stroke.cells(), expected.as_slice());
}

#[test]
fn an_erasing_drag_takes_only_its_own_level() {
    let plan: Plan = [c(0, 0, 0), c(1, 0, 0), c(0, 1, 0)].into_iter().collect();
    let ray = Ray {
        origin: Vec3::new(3.5, 3.0, -30.0),
        dir: Vec3::new(0.0, 0.0, 1.0),
    };
    let hit = pick(&plan, &MEDIEVAL, ray).unwrap();
    let mut stroke = Stroke::begin(Tool::Erase, 1, &plan, &MEDIEVAL, hit).unwrap();
    assert_eq!(stroke.level(), 0);
    assert_eq!(stroke.drag_to(&plan, c(0, 1, 0)), 0);
    assert_eq!(stroke.drag_to(&plan, c(1, 0, 0)), 1);
    assert_eq!(stroke.command(), erase(&[c(0, 0, 0), c(1, 0, 0)]));
    // A press on bare ground erases nothing.
    let ground = pick(&plan, &MEDIEVAL, down(30.5, 30.5)).unwrap();
    assert_eq!(
        Stroke::begin(Tool::Erase, 1, &plan, &MEDIEVAL, ground),
        None
    );
}

#[test]
fn the_floor_plane_of_a_level_and_the_modules_of_a_level_are_found_by_the_ray() {
    let plan: Plan = [c(0, 0, 0), c(0, 1, 0)].into_iter().collect();
    // Level 1's floor is at y = 7.
    let ray = Ray {
        origin: Vec3::new(10.0, 17.0, 3.5),
        dir: Vec3::new(0.0, -1.0, 0.0),
    };
    assert_eq!(plane_cell(&MEDIEVAL, ray, 1), Some(c(1, 1, 0)));
    assert_eq!(
        plane_cell(&MEDIEVAL, ray, 3),
        None,
        "the plane is behind the ray"
    );
    let ray = Ray {
        origin: Vec3::new(3.5, 50.0, 3.5),
        dir: Vec3::new(0.0, -1.0, 0.0),
    };
    assert_eq!(pick_at_level(&plan, &MEDIEVAL, ray, 0), Some(c(0, 0, 0)));
    assert_eq!(pick_at_level(&plan, &MEDIEVAL, ray, 1), Some(c(0, 1, 0)));
    assert_eq!(pick_at_level(&plan, &MEDIEVAL, ray, 2), None);
}

#[test]
fn a_reseed_is_a_command_undone_and_replayed_like_any_other() {
    let mut doc = Document::new(&MEDIEVAL);
    assert_eq!(doc.seed(), 0, "a new town starts from seed 0");
    doc.execute(build(&[c(0, 0, 0)])).unwrap();
    doc.execute(Command::Reseed { from: 0, to: 5 }).unwrap();
    assert_eq!(doc.seed(), 5);
    assert_eq!(
        doc.execute(Command::Reseed { from: 0, to: 6 }),
        Err(CommandError::Seed {
            expected: 0,
            found: 5
        })
    );
    assert_eq!(
        doc.execute(Command::Reseed { from: 5, to: 5 }),
        Err(CommandError::Seed {
            expected: 5,
            found: 5
        })
    );
    doc.undo();
    assert_eq!(doc.seed(), 0);
    doc.redo();
    assert_eq!(doc.seed(), 5);
    let text = doc.to_project().to_json();
    assert!(text.contains("\"op\": \"reseed\""), "{text}");
    let again = Document::from_project(&Project::from_json(&text).unwrap()).unwrap();
    assert_eq!((again.seed(), again.plan()), (5, doc.plan()));
}

#[test]
fn a_reroll_counts_on_one_module_and_undo_takes_it_back() {
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0), c(1, 0, 0)])).unwrap();
    let before = doc.town().clone();
    let reroll = Command::Reroll {
        cell: c(1, 0, 0),
        from: 0,
        to: 1,
    };
    doc.execute(reroll.clone()).unwrap();
    assert_eq!(doc.town().rerolled(c(1, 0, 0)), 1);
    assert_eq!(doc.town().rerolled(c(0, 0, 0)), 0);
    // From a count the module does not have, or onto no module: refused, nothing changes.
    let stale = doc.execute(reroll.clone());
    assert_eq!(
        stale,
        Err(CommandError::Reroll {
            cell: c(1, 0, 0),
            expected: 0,
            found: 1
        })
    );
    let nowhere = Command::Reroll {
        cell: c(5, 0, 5),
        from: 0,
        to: 1,
    };
    assert_eq!(doc.execute(nowhere), Err(CommandError::Missing(c(5, 0, 5))));
    assert!(doc.undo());
    assert_eq!(doc.town(), &before, "undo leaves no count behind");
    assert!(doc.redo());
    assert_eq!(doc.town().rerolled(c(1, 0, 0)), 1);
    // The journal keeps it: saved and replayed, the same town.
    let json = doc.to_project().to_json();
    let replayed = Document::from_project(&Project::from_json(&json).unwrap()).unwrap();
    assert_eq!(replayed.town(), doc.town());
    assert!(json.contains("\"reroll\""), "{json}");
}

fn sorted(cells: &[Cell]) -> Vec<(i32, i32, i32)> {
    let mut v: Vec<(i32, i32, i32)> = cells.iter().map(|c| (c.x, c.y, c.z)).collect();
    v.sort();
    v
}

#[test]
fn a_wider_brush_paints_a_square_around_the_pointer_where_it_may() {
    // Radius 2: a square of 3 × 3 modules around the cell under the pointer.
    let empty = Plan::default();
    let ground = pick(&empty, &MEDIEVAL, down(10.5, 10.5)).unwrap(); // cell (1, 0, 1)
    let stroke = Stroke::begin(Tool::Build, 2, &empty, &MEDIEVAL, ground).unwrap();
    let mut square: Vec<(i32, i32, i32)> = (0..3)
        .flat_map(|x| (0..3).map(move |z| (x, 0, z)))
        .collect();
    square.sort();
    assert_eq!(sorted(stroke.cells()), square);
    assert_eq!(
        stroke.cells()[0],
        c(1, 0, 1),
        "the cell under the pointer first"
    );
    // Radius 3: 5 × 5; larger radii are clamped to it.
    let big = Stroke::reach(Tool::Build, 3, &empty, &MEDIEVAL, ground);
    assert_eq!(big.len(), 25);
    assert_eq!(
        Stroke::reach(Tool::Build, 9, &empty, &MEDIEVAL, ground).len(),
        25
    );
    assert_eq!(
        hata_core::square(c(0, 0, 0), 9).count(),
        25,
        "the square itself is clamped"
    );
    assert_eq!(hata_core::square(c(0, 0, 0), 0).count(), 1);
    // On a roof, only where a module stands below; the pressed one may hang over an edge.
    let house: Plan = [c(0, 0, 0), c(1, 0, 0)].into_iter().collect();
    let roof = pick(&house, &MEDIEVAL, down(3.5, 3.5)).unwrap(); // on (0,0,0)
    let up = Stroke::reach(Tool::Build, 2, &house, &MEDIEVAL, roof);
    assert_eq!(sorted(&up), vec![(0, 1, 0), (1, 1, 0)]);
    // Dragging paints a band as wide as the brush, without gaps.
    let mut band = Stroke::begin(Tool::Build, 2, &empty, &MEDIEVAL, ground).unwrap();
    band.drag_to(&empty, c(5, 0, 1));
    let cells = sorted(band.cells());
    for x in 0..=6 {
        for z in 0..=2 {
            assert!(cells.contains(&(x, 0, z)), "gap at ({x}, {z})");
        }
    }
    assert_eq!(cells.len(), 21, "nothing outside the band");
    // Erasing takes only modules that are there, on the stroke's level.
    let town: Plan = [c(0, 0, 0), c(1, 0, 0), c(0, 1, 0), c(4, 0, 4)]
        .into_iter()
        .collect();
    let ray = Ray {
        origin: Vec3::new(3.5, 3.0, -30.0),
        dir: Vec3::new(0.0, 0.0, 1.0),
    };
    let on = pick(&town, &MEDIEVAL, ray).unwrap(); // the side of (0,0,0)
    let erased = Stroke::reach(Tool::Erase, 2, &town, &MEDIEVAL, on);
    assert_eq!(sorted(&erased), vec![(0, 0, 0), (1, 0, 0)]);
    // One stroke is still one command.
    let stroke = Stroke::begin(Tool::Erase, 2, &town, &MEDIEVAL, on).unwrap();
    assert!(matches!(stroke.command(), Command::Erase { cells } if cells.len() == 2));
}

#[test]
fn additions_stand_on_walls_where_their_kind_may_and_undo_takes_them_off() {
    use hata_core::{Addition, Side};
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0), c(1, 0, 0), c(0, 1, 0)]))
        .unwrap();
    let add = |cell, side, kind| Command::Add { cell, side, kind };
    let refused = |doc: &mut Document, cmd: Command| {
        let before = doc.town().clone();
        let r = doc.execute(cmd);
        assert_eq!(doc.town(), &before, "a refused command changes nothing");
        r.is_err()
    };
    // Not a wall: (1,0,0) stands east of (0,0,0).
    assert!(refused(
        &mut doc,
        add(c(0, 0, 0), Side::East, Addition::Porch)
    ));
    // A porch on the upper floor, stairs with no floor above, on no module: refused.
    assert!(refused(
        &mut doc,
        add(c(0, 1, 0), Side::North, Addition::Porch)
    ));
    assert!(refused(
        &mut doc,
        add(c(1, 0, 0), Side::North, Addition::Stairs)
    ));
    assert!(refused(
        &mut doc,
        add(c(5, 0, 5), Side::North, Addition::Awning)
    ));
    // On walls: a porch on the ground, stairs under the upper module, an awning upstairs.
    doc.execute(add(c(0, 0, 0), Side::North, Addition::Porch))
        .unwrap();
    doc.execute(add(c(0, 0, 0), Side::West, Addition::Stairs))
        .unwrap();
    doc.execute(add(c(0, 1, 0), Side::South, Addition::Awning))
        .unwrap();
    assert_eq!(doc.additions().len(), 3);
    // One per wall side.
    assert!(refused(
        &mut doc,
        add(c(0, 0, 0), Side::North, Addition::Awning)
    ));
    // Taking away only what is there.
    let remove = |cell, side, kind| Command::Remove { cell, side, kind };
    assert!(refused(
        &mut doc,
        remove(c(0, 0, 0), Side::North, Addition::Awning)
    ));
    doc.execute(remove(c(0, 0, 0), Side::North, Addition::Porch))
        .unwrap();
    assert!(!doc.additions().contains_key(&(c(0, 0, 0), Side::North)));
    assert!(doc.undo());
    assert_eq!(
        doc.additions().get(&(c(0, 0, 0), Side::North)),
        Some(&Addition::Porch)
    );
    // The journal keeps them, sides named as the game names them.
    let json = doc.to_project().to_json();
    assert!(json.contains("\"add\"") && json.contains("\"north\"") && json.contains("\"porch\""));
    let replayed = Document::from_project(&Project::from_json(&json).unwrap()).unwrap();
    assert_eq!(replayed.town(), doc.town());
    // Every side maps to its face and back.
    for side in Side::ALL {
        assert_eq!(Side::of(side.face()), Some(side));
    }
    assert_eq!(Side::of(Face::PosY), None);
    assert_eq!(
        Side::North.face(),
        Face::NegZ,
        "north is −Z, as in the game"
    );
}

/// R-ANCHOR: every standing module is dated by the last `Build` that placed it, from the journal
/// alone, so undo, redo and opening the file again give the same dates; a house's look belongs
/// to its oldest module, and a stroke's first cell is older than the rest of the stroke.
#[test]
fn r_anchor_modules_are_dated_by_the_journal_and_the_oldest_carries_the_look() {
    let mut doc = Document::new(&MEDIEVAL);
    doc.execute(build(&[c(0, 0, 0)])).unwrap();
    doc.execute(build(&[c(-1, 0, 0), c(-2, 0, 0)])).unwrap();
    let house = [c(-2, 0, 0), c(-1, 0, 0), c(0, 0, 0)];
    assert_eq!(
        doc.town().anchor(&house),
        Some(c(0, 0, 0)),
        "the first module, not the smallest"
    );
    let dates = doc.town().births().clone();
    assert_eq!(
        dates.get(&c(-1, 0, 0)),
        Some(&(1, 0)),
        "a stroke's first cell is its oldest"
    );
    assert_eq!(dates.get(&c(-2, 0, 0)), Some(&(1, 1)));

    // undo and redo, erase and its undo: the dates are those of the journal each time
    doc.undo();
    assert_eq!(doc.town().births().len(), 1);
    doc.redo();
    assert_eq!(doc.town().births(), &dates);
    doc.execute(erase(&[c(0, 0, 0)])).unwrap();
    assert_eq!(doc.town().anchor(&house[..2]), Some(c(-1, 0, 0)));
    assert!(
        !doc.town().births().contains_key(&c(0, 0, 0)),
        "an erased module has no date"
    );
    doc.undo();
    assert_eq!(
        doc.town().births(),
        &dates,
        "undoing an erase gives the old dates back"
    );
    let again = Document::from_project(&doc.to_project()).unwrap();
    assert_eq!(
        again.town(),
        doc.town(),
        "the file replays to the same dates"
    );

    // a module placed again after it was erased is a new one: the house's look moves on
    doc.execute(erase(&[c(0, 0, 0)])).unwrap();
    doc.execute(build(&[c(0, 0, 0)])).unwrap();
    assert_eq!(doc.town().anchor(&house), Some(c(-1, 0, 0)));

    // modules not dated (a stroke being painted) are younger than every dated one
    let shown = doc
        .town()
        .with_plan([c(-3, 0, 0)].into_iter().chain(house).collect());
    assert_eq!(shown.anchor(&[c(-3, 0, 0), c(-2, 0, 0)]), Some(c(-2, 0, 0)));
}
