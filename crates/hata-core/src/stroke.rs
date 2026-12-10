use crate::{Cell, Command, Hit, Plan, Style};

/// What the brush does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Place modules (working name «Будівельник»).
    Build,
    /// Remove modules.
    Erase,
}

/// The largest brush radius: a radius `r` covers a square of `2r − 1` modules a side.
pub const MAX_RADIUS: u32 = 3;

/// One press, drag and release of the brush. It collects the cells it changes and becomes one
/// command, so one stroke is one step of undo.
///
/// A stroke keeps to the level where it began: building on the ground paints the ground
/// floor, building on a roof paints the floor above. Dragging places a module only where it
/// stands on something; the first module of a stroke may also hang from the side of another
/// one (an overhang). A brush of radius `r` paints the square of `2r − 1` modules a side around
/// each cell under the pointer, on the stroke's level; around the first one too, where those
/// stand on something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
    tool: Tool,
    radius: u32,
    level: i32,
    cells: Vec<Cell>,
    /// The last cell the pointer was over, taken or not: a fast drag is filled in from here.
    last: Cell,
}

/// The cells of a brush of `radius` around `centre`, on its level, the centre first.
pub fn square(centre: Cell, radius: u32) -> impl Iterator<Item = Cell> {
    let r = radius.clamp(1, MAX_RADIUS) as i32 - 1;
    std::iter::once(centre).chain((-r..=r).flat_map(move |dz| {
        (-r..=r)
            .filter(move |&dx| (dx, dz) != (0, 0))
            .map(move |dx| Cell::new(centre.x + dx, centre.y, centre.z + dz))
    }))
}

impl Stroke {
    /// Start where the pointer pressed; `None` if the brush has nothing to do there.
    pub fn begin(tool: Tool, radius: u32, plan: &Plan, style: &Style, hit: Hit) -> Option<Stroke> {
        let cell = match tool {
            Tool::Build => {
                let target = hit.build_target()?;
                let free = !plan.contains(target);
                let in_range = (0..=style.max_level).contains(&target.y);
                (free && in_range).then_some(target)?
            }
            Tool::Erase => match hit {
                Hit::Module { cell, .. } => cell,
                Hit::Ground { .. } => return None,
            },
        };
        let mut stroke = Stroke {
            tool,
            radius: radius.clamp(1, MAX_RADIUS),
            level: cell.y,
            cells: vec![cell],
            last: cell,
        };
        for c in square(cell, stroke.radius).skip(1) {
            stroke.offer(plan, c);
        }
        Some(stroke)
    }

    /// The cells a press at `hit` would change: what the brush's preview shows.
    pub fn reach(tool: Tool, radius: u32, plan: &Plan, style: &Style, hit: Hit) -> Vec<Cell> {
        Stroke::begin(tool, radius, plan, style, hit)
            .map(|s| s.cells)
            .unwrap_or_default()
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// The level the stroke keeps to.
    pub fn level(&self) -> i32 {
        self.level
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The pointer moved over `cell` (on the stroke's level). Every cell on the straight line
    /// from the previous one is offered too, so a fast drag leaves no gaps. Returns how many
    /// cells were taken.
    pub fn drag_to(&mut self, plan: &Plan, cell: Cell) -> usize {
        if cell.y != self.level || cell == self.last {
            return 0;
        }
        let radius = self.radius;
        let taken = line(self.last, cell)
            .flat_map(|c| square(c, radius))
            .filter(|&c| self.offer(plan, c))
            .count();
        self.last = cell;
        taken
    }

    fn offer(&mut self, plan: &Plan, cell: Cell) -> bool {
        if self.cells.contains(&cell) {
            return false;
        }
        let wanted = match self.tool {
            Tool::Build => !plan.contains(cell) && plan.supported(cell),
            Tool::Erase => plan.contains(cell),
        };
        if wanted {
            self.cells.push(cell);
        }
        wanted
    }

    /// The command this stroke becomes when it ends.
    pub fn command(&self) -> Command {
        let cells = self.cells.clone();
        match self.tool {
            Tool::Build => Command::Build { cells },
            Tool::Erase => Command::Erase { cells },
        }
    }

    /// The plan as it will be when the stroke ends: what the editor shows during the drag.
    pub fn preview(&self, plan: &Plan) -> Plan {
        match self.tool {
            Tool::Build => plan.iter().chain(self.cells.iter().copied()).collect(),
            Tool::Erase => plan.iter().filter(|c| !self.cells.contains(c)).collect(),
        }
    }
}

/// The cells on a straight line from `a` (excluded) to `b` (included), on `a`'s level.
fn line(a: Cell, b: Cell) -> impl Iterator<Item = Cell> {
    let (dx, dz) = (b.x - a.x, b.z - a.z);
    let steps = dx.abs().max(dz.abs());
    (1..=steps).map(move |i| {
        let t = i as f64 / steps as f64;
        Cell::new(
            a.x + (dx as f64 * t).round() as i32,
            a.y,
            a.z + (dz as f64 * t).round() as i32,
        )
    })
}
