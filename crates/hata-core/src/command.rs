use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Cell, Plan, Style};

/// An order to change the plan. A command holds only the cells it really changes, so its
/// inverse is exact and the journal replays to the same plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Place a module in each cell. Every cell must be free.
    Build { cells: Vec<Cell> },
    /// Remove the module from each cell. Every cell must hold one.
    Erase { cells: Vec<Cell> },
}

/// Why a command was refused. A refused command changes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    /// The command names no cells.
    Empty,
    /// The same cell is named twice.
    Repeated(Cell),
    /// A module already stands there.
    Occupied(Cell),
    /// No module stands there.
    Missing(Cell),
    /// The level is below the ground or above the style's highest level.
    Level(Cell),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Empty => write!(f, "the command names no cells"),
            CommandError::Repeated(c) => write!(f, "cell {c:?} is named twice"),
            CommandError::Occupied(c) => write!(f, "a module already stands at {c:?}"),
            CommandError::Missing(c) => write!(f, "no module stands at {c:?}"),
            CommandError::Level(c) => write!(f, "level {} of {c:?} is out of range", c.y),
        }
    }
}

impl std::error::Error for CommandError {}

impl Command {
    pub fn cells(&self) -> &[Cell] {
        match self {
            Command::Build { cells } | Command::Erase { cells } => cells,
        }
    }

    /// The command that takes this one back.
    pub fn inverse(&self) -> Command {
        match self {
            Command::Build { cells } => Command::Erase {
                cells: cells.clone(),
            },
            Command::Erase { cells } => Command::Build {
                cells: cells.clone(),
            },
        }
    }

    /// Whether the command applies to this plan, without changing it.
    pub fn check(&self, plan: &Plan, style: &Style) -> Result<(), CommandError> {
        let cells = self.cells();
        if cells.is_empty() {
            return Err(CommandError::Empty);
        }
        let mut seen = BTreeSet::new();
        for &cell in cells {
            if !seen.insert(cell) {
                return Err(CommandError::Repeated(cell));
            }
            match self {
                Command::Build { .. } => {
                    if cell.y < 0 || cell.y > style.max_level {
                        return Err(CommandError::Level(cell));
                    }
                    if plan.contains(cell) {
                        return Err(CommandError::Occupied(cell));
                    }
                }
                Command::Erase { .. } => {
                    if !plan.contains(cell) {
                        return Err(CommandError::Missing(cell));
                    }
                }
            }
        }
        Ok(())
    }

    /// Apply the whole command or nothing.
    pub(crate) fn apply(&self, plan: &mut Plan, style: &Style) -> Result<(), CommandError> {
        self.check(plan, style)?;
        match self {
            Command::Build { cells } => cells.iter().for_each(|&c| {
                plan.insert(c);
            }),
            Command::Erase { cells } => cells.iter().for_each(|&c| {
                plan.remove(c);
            }),
        }
        Ok(())
    }
}
