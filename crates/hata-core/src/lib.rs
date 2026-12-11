//! The model of Hata: modules placed on a grid, the commands that change them, the journal
//! that undoes and replays those commands, and the project file.
//!
//! Nothing here knows about a window or a GPU: the editor, the command line and the tests all
//! drive the same [`Document`].

mod addition;
mod cell;
mod command;
mod document;
mod pick;
mod plan;
mod project;
mod stroke;
pub mod style;

pub use addition::{Addition, Additions, Side};
pub use cell::{Cell, Face};
pub use command::{Births, Command, CommandError, Rerolls, Town};
pub use document::Document;
pub use pick::{Hit, Ray, pick, pick_at_level, plane_cell};
pub use plan::Plan;
pub use project::{FORMAT, Project, ProjectError, VERSION};
pub use stroke::{MAX_RADIUS, Stroke, Tool, square};
pub use style::Style;
