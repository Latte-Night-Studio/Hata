use std::collections::BTreeSet;

use crate::Cell;

/// The modules that stand in the town. Ordered, so that everything derived from a plan comes
/// out in the same order on every run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    modules: BTreeSet<Cell>,
}

impl Plan {
    pub fn contains(&self, cell: Cell) -> bool {
        self.modules.contains(&cell)
    }

    pub fn iter(&self) -> impl Iterator<Item = Cell> + '_ {
        self.modules.iter().copied()
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    /// Whether a module may stand here without hanging in the air: on the ground or on another
    /// module. A module placed against the side of another one may overhang; that is decided by
    /// the stroke, not here.
    pub fn supported(&self, cell: Cell) -> bool {
        cell.y == 0 || self.contains(cell.below())
    }

    /// Whether this module is the highest of its stack: nothing stands directly on it.
    pub fn is_top(&self, cell: Cell) -> bool {
        self.contains(cell) && !self.contains(cell.above())
    }

    pub(crate) fn insert(&mut self, cell: Cell) -> bool {
        self.modules.insert(cell)
    }

    pub(crate) fn remove(&mut self, cell: Cell) -> bool {
        self.modules.remove(&cell)
    }
}

impl FromIterator<Cell> for Plan {
    fn from_iter<I: IntoIterator<Item = Cell>>(iter: I) -> Self {
        Plan {
            modules: iter.into_iter().collect(),
        }
    }
}
