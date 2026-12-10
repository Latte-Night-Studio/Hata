//! The generator: frame → processing → building (`CONCEPT.md`, «Конвеєр»).
//!
//! [`build`] turns the frame into blocks. Processing so far: which modules end a stack and so carry the roof, which way that roof's
//! ridge runs ([`measure`]), and which modules make one house and how it measures ([`houses`]).

pub mod build;
mod houses;

pub use build::{Builder, Palette, RoofProfile, Volume, build, build_town, looks, roof_rises};
pub use houses::{House, SIDES, house_of, houses};

use hata_core::{Cell, Plan};

/// The horizontal axis a ridge runs along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// A module as processing sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleFrame {
    pub cell: Cell,
    /// Nothing stands on it: its height adapts to the roof.
    pub top: bool,
    /// The ridge of its roof, meaningful when `top`.
    pub ridge: Axis,
    /// The index of its house in [`houses`].
    pub house: usize,
}

/// Measure every module of the plan, in the plan's order.
///
/// Rule R-RIDGE-ROW: a top module's ridge runs along the row of top modules it belongs to: the
/// axis with more top neighbours on the same level; X when they are equal (a lone module).
pub fn measure(plan: &Plan) -> Vec<ModuleFrame> {
    let index = house_of(&houses(plan));
    let top_at = |c: Cell| plan.is_top(c);
    plan.iter()
        .map(|cell| {
            let top = plan.is_top(cell);
            let along = |dx: i32, dz: i32| {
                [
                    Cell::new(cell.x + dx, cell.y, cell.z + dz),
                    Cell::new(cell.x - dx, cell.y, cell.z - dz),
                ]
                .into_iter()
                .filter(|&n| top_at(n))
                .count()
            };
            let ridge = if along(0, 1) > along(1, 0) {
                Axis::Z
            } else {
                Axis::X
            };
            let house = index[&cell];
            ModuleFrame {
                cell,
                top,
                ridge,
                house,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(cells: &[(i32, i32, i32)]) -> Plan {
        cells.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect()
    }

    fn frame(frames: &[ModuleFrame], x: i32, y: i32, z: i32) -> ModuleFrame {
        *frames
            .iter()
            .find(|f| f.cell == Cell::new(x, y, z))
            .unwrap()
    }

    #[test]
    fn only_the_highest_module_of_a_stack_is_top() {
        let f = measure(&plan(&[(0, 0, 0), (0, 1, 0), (0, 2, 0), (3, 0, 0)]));
        assert!(!frame(&f, 0, 0, 0).top);
        assert!(!frame(&f, 0, 1, 0).top);
        assert!(frame(&f, 0, 2, 0).top);
        assert!(frame(&f, 3, 0, 0).top);
    }

    #[test]
    fn a_ridge_runs_along_its_row_and_a_lone_module_takes_x() {
        let f = measure(&plan(&[(0, 0, 0), (0, 0, 1), (0, 0, 2), (5, 0, 5)]));
        assert_eq!(frame(&f, 0, 0, 1).ridge, Axis::Z);
        assert_eq!(
            frame(&f, 0, 0, 0).ridge,
            Axis::Z,
            "the end of a row along Z"
        );
        assert_eq!(frame(&f, 5, 0, 5).ridge, Axis::X);
    }

    #[test]
    fn a_neighbour_with_a_module_on_it_does_not_pull_the_ridge() {
        // (0,0,1) carries (0,1,1), so it is not top and does not count for (0,0,0).
        let f = measure(&plan(&[(0, 0, 0), (0, 0, 1), (0, 1, 1), (1, 0, 0)]));
        assert_eq!(frame(&f, 0, 0, 0).ridge, Axis::X);
    }
}
