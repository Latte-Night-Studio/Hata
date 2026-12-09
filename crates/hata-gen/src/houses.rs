//! Processing, the combining step: modules that touch by a face are one house (`CONCEPT.md`,
//! «Конвеєр»: «сусідні модулі стають одним будинком»). Each house is measured: its footprint,
//! extent, levels, longer side, top modules and the module sides open to the air, where its
//! walls will stand.

use std::collections::BTreeSet;

use hata_core::{Cell, Face, Plan};

use crate::Axis;

/// The sides of a module a wall can be on.
pub const SIDES: [Face; 4] = [Face::PosX, Face::NegX, Face::PosZ, Face::NegZ];
/// Every face, for the faces that join modules into one house.
const FACES: [Face; 6] = [
    Face::PosX,
    Face::NegX,
    Face::PosY,
    Face::NegY,
    Face::PosZ,
    Face::NegZ,
];

/// One house: modules joined face to face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct House {
    /// Its modules, in order.
    pub modules: Vec<Cell>,
    /// The ground columns `(x, z)` under any of its modules, in order.
    pub footprint: Vec<(i32, i32)>,
    /// The corners of its bounding box, in module cells.
    pub min: Cell,
    pub max: Cell,
    /// Levels from its lowest module to its highest.
    pub levels: i32,
    /// The horizontal axis it is longer along (its bounding box); X when square.
    pub long_axis: Axis,
    /// Its modules that nothing stands on: they carry the roof.
    pub tops: Vec<Cell>,
    /// Module sides open to the air: where walls stand. In order of module, then side.
    pub walls: Vec<(Cell, Face)>,
}

/// The houses of the plan, ordered by their first module, so the same plan always gives the
/// same houses in the same order.
pub fn houses(plan: &Plan) -> Vec<House> {
    let mut seen = BTreeSet::new();
    let mut houses = Vec::new();
    for start in plan.iter() {
        if !seen.insert(start) {
            continue;
        }
        let mut modules = BTreeSet::from([start]);
        let mut queue = vec![start];
        while let Some(cell) = queue.pop() {
            for face in FACES {
                let next = cell.beside(face);
                if plan.contains(next) && seen.insert(next) {
                    modules.insert(next);
                    queue.push(next);
                }
            }
        }
        houses.push(measure_house(plan, modules));
    }
    houses
}

fn measure_house(plan: &Plan, modules: BTreeSet<Cell>) -> House {
    let first = *modules.first().expect("a house has a module");
    let (mut min, mut max) = (first, first);
    for c in &modules {
        min = Cell::new(min.x.min(c.x), min.y.min(c.y), min.z.min(c.z));
        max = Cell::new(max.x.max(c.x), max.y.max(c.y), max.z.max(c.z));
    }
    let footprint: BTreeSet<(i32, i32)> = modules.iter().map(|c| (c.x, c.z)).collect();
    let long_axis = if max.z - min.z > max.x - min.x {
        Axis::Z
    } else {
        Axis::X
    };
    let tops = modules
        .iter()
        .copied()
        .filter(|&c| plan.is_top(c))
        .collect();
    let walls = modules
        .iter()
        .flat_map(|&c| SIDES.into_iter().map(move |side| (c, side)))
        .filter(|&(c, side)| !plan.contains(c.beside(side)))
        .collect();
    House {
        footprint: footprint.into_iter().collect(),
        levels: max.y - min.y + 1,
        modules: modules.into_iter().collect(),
        min,
        max,
        long_axis,
        tops,
        walls,
    }
}

/// For each module of the plan, the index of its house in [`houses`].
pub fn house_of(houses: &[House]) -> std::collections::BTreeMap<Cell, usize> {
    houses
        .iter()
        .enumerate()
        .flat_map(|(i, h)| h.modules.iter().map(move |&c| (c, i)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(cells: &[(i32, i32, i32)]) -> Plan {
        cells.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect()
    }

    fn c(x: i32, y: i32, z: i32) -> Cell {
        Cell::new(x, y, z)
    }

    #[test]
    fn a_lone_module_is_a_house_with_four_walls() {
        let h = houses(&plan(&[(2, 0, 3)]));
        assert_eq!(h.len(), 1);
        let h = &h[0];
        assert_eq!(h.footprint, vec![(2, 3)]);
        assert_eq!((h.levels, h.long_axis), (1, Axis::X));
        assert_eq!(h.tops, vec![c(2, 0, 3)]);
        assert_eq!(h.walls.len(), 4);
    }

    #[test]
    fn a_row_is_one_house_longer_along_its_row_with_no_walls_between() {
        let h = houses(&plan(&[(0, 0, 0), (0, 0, 1), (0, 0, 2)]));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].long_axis, Axis::Z);
        // 3 modules × 4 sides, minus the 2 joints × 2 sides.
        assert_eq!(h[0].walls.len(), 8);
        assert!(!h[0].walls.contains(&(c(0, 0, 0), Face::PosZ)));
        assert!(h[0].walls.contains(&(c(0, 0, 0), Face::NegZ)));
    }

    #[test]
    fn modules_touching_only_at_an_edge_or_a_corner_are_two_houses() {
        let diagonal = houses(&plan(&[(0, 0, 0), (1, 0, 1)]));
        assert_eq!(diagonal.len(), 2);
        let stepped = houses(&plan(&[(0, 0, 0), (1, 1, 0)]));
        assert_eq!(stepped.len(), 2, "an edge in X-Y is not a face");
        // Ordered by their first module.
        assert_eq!(diagonal[0].modules, vec![c(0, 0, 0)]);
        assert_eq!(diagonal[1].modules, vec![c(1, 0, 1)]);
    }

    #[test]
    fn a_stack_joins_its_levels_and_only_the_highest_modules_are_tops() {
        let h = houses(&plan(&[(0, 0, 0), (0, 1, 0), (1, 0, 0)]));
        assert_eq!(h.len(), 1);
        let h = &h[0];
        assert_eq!(h.levels, 2);
        assert_eq!(h.footprint, vec![(0, 0), (1, 0)]);
        assert_eq!(h.tops, vec![c(0, 1, 0), c(1, 0, 0)]);
        // (0,0,0) and (1,0,0) share a side: 3 + 3; (0,1,0) stands alone on its level: 4.
        assert_eq!(h.walls.len(), 10);
        assert_eq!((h.min, h.max), (c(0, 0, 0), c(1, 1, 0)));
    }

    #[test]
    fn an_overhang_joined_by_a_side_belongs_to_the_house_it_hangs_from() {
        let h = houses(&plan(&[(0, 0, 0), (0, 1, 0), (1, 1, 0)]));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].footprint, vec![(0, 0), (1, 0)]);
        let index = house_of(&h);
        assert_eq!(index[&c(1, 1, 0)], 0);
    }

    /// A small deterministic generator, so the property test needs no dependency.
    fn random_plan(seed: u64, count: usize) -> Plan {
        let mut state = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let mut next = |n: u64| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 33) % n) as i32
        };
        (0..count)
            .map(|_| Cell::new(next(6) - 3, next(3), next(6) - 3))
            .collect()
    }

    #[test]
    fn houses_partition_the_plan_into_face_connected_groups_with_exact_walls_and_tops() {
        for seed in 0..300 {
            let plan = random_plan(seed, 1 + (seed as usize % 40));
            let found = houses(&plan);
            let index = house_of(&found);
            // Every module in exactly one house.
            let total: usize = found.iter().map(|h| h.modules.len()).sum();
            assert_eq!(total, plan.len(), "seed {seed}");
            assert!(plan.iter().all(|c| index.contains_key(&c)), "seed {seed}");
            for (i, house) in found.iter().enumerate() {
                // No face contact with another house.
                for &m in &house.modules {
                    for face in FACES {
                        if let Some(&j) = index.get(&m.beside(face)) {
                            assert_eq!(i, j, "seed {seed}: {m:?} touches house {j} by {face:?}");
                        }
                    }
                }
                // Face-connected inside.
                let mut reached = BTreeSet::from([house.modules[0]]);
                let mut queue = vec![house.modules[0]];
                while let Some(m) = queue.pop() {
                    for face in FACES {
                        let n = m.beside(face);
                        if house.modules.contains(&n) && reached.insert(n) {
                            queue.push(n);
                        }
                    }
                }
                assert_eq!(
                    reached.len(),
                    house.modules.len(),
                    "seed {seed}: house {i} is split"
                );
                // Walls and tops by their definitions.
                let walls: usize = house
                    .modules
                    .iter()
                    .map(|&m| {
                        SIDES
                            .iter()
                            .filter(|&&s| !plan.contains(m.beside(s)))
                            .count()
                    })
                    .sum();
                assert_eq!(house.walls.len(), walls, "seed {seed}");
                let tops: Vec<Cell> = house
                    .modules
                    .iter()
                    .copied()
                    .filter(|m| !plan.contains(m.above()))
                    .collect();
                assert_eq!(house.tops, tops, "seed {seed}");
            }
            // The same plan gives the same houses.
            assert_eq!(houses(&plan), found, "seed {seed}");
        }
    }

    #[test]
    fn an_l_shape_is_one_house() {
        let h = houses(&plan(&[(0, 0, 0), (1, 0, 0), (0, 0, 1)]));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].walls.len(), 8);
        assert_eq!(h[0].long_axis, Axis::X, "a square bounding box takes X");
    }
}
