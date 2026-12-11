use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::addition::{Addition, Additions, Side};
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
    /// Roll the town's dice again: every house is built anew from seed `to`. `from` must be the
    /// town's seed, so the command can be taken back exactly.
    Reseed { from: u64, to: u64 },
    /// Roll one house's dice again: the reroll count kept on module `cell` goes from `from`
    /// (what it is now) to `to`. The house holding that module is built from new dice; every
    /// other house keeps its own.
    Reroll { cell: Cell, from: u32, to: u32 },
    /// Put `kind` against `side` of module `cell`: the side must be a wall (nothing beside it)
    /// with no addition yet. A porch or stairs only on the ground floor; stairs only under a
    /// module, whose door they lead to.
    Add {
        cell: Cell,
        side: Side,
        kind: Addition,
    },
    /// Take `kind` away from `side` of `cell`, where it stands.
    Remove {
        cell: Cell,
        side: Side,
        kind: Addition,
    },
}

/// How many times a house was rerolled, counted on the module each reroll named. A house's dice
/// take the counts of all its modules. A count stays when its module is erased, so erasing and
/// undoing gives the same house back.
pub type Rerolls = BTreeMap<Cell, u32>;

/// When each module was placed: the index in the journal of the `Build` command that placed it
/// last, and its place among that command's cells (a stroke paints its first cell first). Only
/// modules that stand are dated, and the dates are read from the journal, never kept on their
/// own, so undo, redo and opening the file again give the same dates (R-ANCHOR).
pub type Births = BTreeMap<Cell, (u64, u32)>;

/// What commands change: the modules, the seed the houses are built from (0 at first), the
/// houses rerolled since and the additions to their walls; and when each module was placed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Town {
    pub(crate) plan: Plan,
    pub(crate) seed: u64,
    pub(crate) rerolls: Rerolls,
    pub(crate) additions: Additions,
    pub(crate) births: Births,
}

impl Town {
    /// A town made directly, not by commands: for building what is shown or tested.
    /// Its modules are not dated: each house's look belongs to its smallest module.
    pub fn new(plan: Plan, seed: u64, rerolls: Rerolls, additions: Additions) -> Self {
        Town {
            plan,
            seed,
            rerolls,
            additions,
            births: Births::new(),
        }
    }

    /// The same town with another plan (the plan during a stroke, say).
    pub fn with_plan(&self, plan: Plan) -> Town {
        Town {
            plan,
            ..self.clone()
        }
    }

    pub fn additions(&self) -> &Additions {
        &self.additions
    }
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn rerolls(&self) -> &Rerolls {
        &self.rerolls
    }

    /// The reroll count kept on one module (0 when never rerolled there).
    pub fn rerolled(&self, cell: Cell) -> u32 {
        self.rerolls.get(&cell).copied().unwrap_or(0)
    }

    /// When each standing module was placed, as the journal says.
    pub fn births(&self) -> &Births {
        &self.births
    }

    /// The module a house's look belongs to (R-ANCHOR): the oldest of `modules`. A module added
    /// to a house is younger than the house, so the house keeps its look whichever way it grows;
    /// when a module joins two houses, the older house's look wins. Modules with no date (a
    /// stroke still being painted, a town made directly) are younger than every dated one, and
    /// among them the smallest comes first.
    pub fn anchor(&self, modules: &[Cell]) -> Option<Cell> {
        modules.iter().copied().min_by_key(|c| {
            let born = self.births.get(c).copied().unwrap_or((u64::MAX, u32::MAX));
            (born, *c)
        })
    }

    /// Date the modules from the journal that made this town: each standing module by the last
    /// `Build` that placed it.
    pub(crate) fn date(&mut self, journal: &[Command]) {
        let mut births = Births::new();
        for (index, command) in journal.iter().enumerate() {
            match command {
                Command::Build { cells } => {
                    for (place, &cell) in cells.iter().enumerate() {
                        births.insert(cell, (index as u64, place as u32));
                    }
                }
                Command::Erase { cells } => {
                    for cell in cells {
                        births.remove(cell);
                    }
                }
                _ => {}
            }
        }
        self.births = births;
    }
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
    /// A reseed from a seed the town does not have, or to the same seed.
    Seed { expected: u64, found: u64 },
    /// A reroll from a count the module does not have, or to the same count.
    Reroll {
        cell: Cell,
        expected: u32,
        found: u32,
    },
    /// An addition that cannot stand there, or is not there to take away.
    Addition {
        cell: Cell,
        side: Side,
        why: &'static str,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Empty => write!(f, "the command names no cells"),
            CommandError::Repeated(c) => write!(f, "cell {c:?} is named twice"),
            CommandError::Occupied(c) => write!(f, "a module already stands at {c:?}"),
            CommandError::Missing(c) => write!(f, "no module stands at {c:?}"),
            CommandError::Level(c) => write!(f, "level {} of {c:?} is out of range", c.y),
            CommandError::Seed { expected, found } => {
                write!(f, "reseed from {expected}, but the town's seed is {found}")
            }
            CommandError::Reroll {
                cell,
                expected,
                found,
            } => write!(
                f,
                "reroll {cell:?} from {expected}, but its count is {found}"
            ),
            CommandError::Addition { cell, side, why } => {
                write!(f, "the {side:?} side of {cell:?}: {why}")
            }
        }
    }
}

impl std::error::Error for CommandError {}

impl Command {
    pub fn cells(&self) -> &[Cell] {
        match self {
            Command::Build { cells } | Command::Erase { cells } => cells,
            Command::Reseed { .. } => &[],
            Command::Reroll { cell, .. }
            | Command::Add { cell, .. }
            | Command::Remove { cell, .. } => std::slice::from_ref(cell),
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
            Command::Reseed { from, to } => Command::Reseed {
                from: *to,
                to: *from,
            },
            Command::Reroll { cell, from, to } => Command::Reroll {
                cell: *cell,
                from: *to,
                to: *from,
            },
            Command::Add { cell, side, kind } => Command::Remove {
                cell: *cell,
                side: *side,
                kind: *kind,
            },
            Command::Remove { cell, side, kind } => Command::Add {
                cell: *cell,
                side: *side,
                kind: *kind,
            },
        }
    }

    /// Whether the command applies to this town, without changing it.
    pub fn check(&self, town: &Town, style: &Style) -> Result<(), CommandError> {
        if let Command::Reseed { from, to } = *self {
            if from != town.seed || from == to {
                return Err(CommandError::Seed {
                    expected: from,
                    found: town.seed,
                });
            }
            return Ok(());
        }
        if let Command::Reroll { cell, from, to } = *self {
            if !town.plan.contains(cell) {
                return Err(CommandError::Missing(cell));
            }
            let found = town.rerolled(cell);
            if from != found || from == to {
                return Err(CommandError::Reroll {
                    cell,
                    expected: from,
                    found,
                });
            }
            return Ok(());
        }
        if let Command::Add { cell, side, kind } = *self {
            let refuse = |why| Err(CommandError::Addition { cell, side, why });
            let plan = &town.plan;
            if !plan.contains(cell) {
                return Err(CommandError::Missing(cell));
            }
            if plan.contains(cell.beside(side.face())) {
                return refuse("not a wall: a module stands beside it");
            }
            if town.additions.contains_key(&(cell, side)) {
                return refuse("it has an addition already");
            }
            if matches!(kind, Addition::Porch | Addition::Stairs) && cell.y != 0 {
                return refuse("a porch or stairs stands on the ground floor");
            }
            if kind == Addition::Stairs && !plan.contains(cell.above()) {
                return refuse("stairs lead to a floor above: there is none");
            }
            return Ok(());
        }
        if let Command::Remove { cell, side, kind } = *self {
            if town.additions.get(&(cell, side)) != Some(&kind) {
                return Err(CommandError::Addition {
                    cell,
                    side,
                    why: "that addition is not there",
                });
            }
            return Ok(());
        }
        let plan = &town.plan;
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
                Command::Reseed { .. }
                | Command::Reroll { .. }
                | Command::Add { .. }
                | Command::Remove { .. } => unreachable!("answered above"),
            }
        }
        Ok(())
    }

    /// Apply the whole command or nothing.
    pub(crate) fn apply(&self, town: &mut Town, style: &Style) -> Result<(), CommandError> {
        self.check(town, style)?;
        let plan = &mut town.plan;
        match self {
            Command::Build { cells } => cells.iter().for_each(|&c| {
                plan.insert(c);
            }),
            Command::Erase { cells } => cells.iter().for_each(|&c| {
                plan.remove(c);
            }),
            Command::Reseed { to, .. } => town.seed = *to,
            Command::Reroll { cell, to, .. } => {
                if *to == 0 {
                    town.rerolls.remove(cell);
                } else {
                    town.rerolls.insert(*cell, *to);
                }
            }
            Command::Add { cell, side, kind } => {
                town.additions.insert((*cell, *side), *kind);
            }
            Command::Remove { cell, side, .. } => {
                town.additions.remove(&(*cell, *side));
            }
        }
        Ok(())
    }
}
