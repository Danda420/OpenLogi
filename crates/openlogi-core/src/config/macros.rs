//! Named macro definitions in the user config.

use serde::{Deserialize, Serialize};

use crate::binding::{Action, WorkflowStep};

/// How a macro repeats when the button it is assigned to is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroRepeat {
    /// Run the sequence once per press (the default).
    #[default]
    NoRepeat,
    /// Loop the sequence while the button is held; release stops it.
    WhileHeld,
    /// The button toggles the loop on and off.
    Toggle,
}

/// A named macro: its steps and how it repeats.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroDefinition {
    /// How the assigned button drives the sequence.
    #[serde(default)]
    pub repeat: MacroRepeat,
    /// The steps, run in order.
    #[serde(default)]
    pub steps: Vec<WorkflowStep>,
}

impl MacroDefinition {
    /// A macro of `steps` with the given repeat mode.
    #[must_use]
    pub fn new(steps: Vec<WorkflowStep>, repeat: MacroRepeat) -> Self {
        Self { repeat, steps }
    }

    /// The button action that runs this macro, carrying its repeat mode.
    #[must_use]
    pub fn action(&self) -> Action {
        match self.repeat {
            MacroRepeat::NoRepeat => Action::Workflow(self.steps.clone()),
            MacroRepeat::WhileHeld => Action::WorkflowWhileHeld(self.steps.clone()),
            MacroRepeat::Toggle => Action::WorkflowToggle(self.steps.clone()),
        }
    }
}
