use crate::Additions;
use crate::command::{Rerolls, Town};
use crate::{Command, CommandError, Plan, Project, ProjectError, Style, style};

/// A plan with its history. Every change goes through [`Document::execute`], so undo, redo,
/// saving and replaying all see the same list of commands.
#[derive(Clone, Debug)]
pub struct Document {
    style: &'static Style,
    town: Town,
    done: Vec<Command>,
    undone: Vec<Command>,
}

impl Document {
    pub fn new(style: &'static Style) -> Self {
        Document {
            style,
            town: Town::default(),
            done: Vec::new(),
            undone: Vec::new(),
        }
    }

    pub fn style(&self) -> &'static Style {
        self.style
    }

    pub fn plan(&self) -> &Plan {
        &self.town.plan
    }

    /// The seed the houses are built from: 0, then whatever the last reseed set.
    pub fn seed(&self) -> u64 {
        self.town.seed
    }

    /// How many times each house was rerolled, by the modules the rerolls named.
    pub fn rerolls(&self) -> &Rerolls {
        &self.town.rerolls
    }

    /// What stands against the walls.
    pub fn additions(&self) -> &Additions {
        &self.town.additions
    }

    /// The town: plan, seed and rerolls, as the commands so far left them.
    pub fn town(&self) -> &Town {
        &self.town
    }

    /// The commands that made the plan, oldest first.
    pub fn history(&self) -> &[Command] {
        &self.done
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Apply a command and record it. A new command drops what was undone.
    pub fn execute(&mut self, command: Command) -> Result<(), CommandError> {
        command.apply(&mut self.town, self.style)?;
        self.done.push(command);
        self.undone.clear();
        self.town.date(&self.done);
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        let Some(command) = self.done.pop() else {
            return false;
        };
        command
            .inverse()
            .apply(&mut self.town, self.style)
            .expect("the inverse of an applied command applies");
        self.undone.push(command);
        self.town.date(&self.done);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(command) = self.undone.pop() else {
            return false;
        };
        command
            .apply(&mut self.town, self.style)
            .expect("an undone command applies again");
        self.done.push(command);
        self.town.date(&self.done);
        true
    }

    /// The project file of this document: the style and the commands, not the plan. The plan
    /// is what the commands make, so it is not stored twice.
    pub fn to_project(&self) -> Project {
        Project::new(self.style.id, self.done.clone())
    }

    /// Replay a project's journal into a new document.
    pub fn from_project(project: &Project) -> Result<Self, ProjectError> {
        let style = style::by_id(&project.style)
            .ok_or_else(|| ProjectError::Style(project.style.clone()))?;
        let mut document = Document::new(style);
        for (index, command) in project.journal.iter().enumerate() {
            document
                .execute(command.clone())
                .map_err(|error| ProjectError::Command { index, error })?;
        }
        Ok(document)
    }
}
