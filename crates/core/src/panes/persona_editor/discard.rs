//! What closing a persona editor would lose. Compare editable content, not
//! revision counts: returning a field or choice to its original value is clean.

use super::draft::{Draft, Field};
use super::lists::Lists;
use super::{Start, Tab};
use crate::panes::persona_template::condition::Instructions;
use crate::panes::persona_template::options::Options;
use crate::wire::persona_authoring::Body;

pub struct Baseline {
    pub overview: Draft,
    lists: Lists,
    options: Options,
    instructions: Instructions,
}

impl Baseline {
    pub fn new(start: &Start, overview: &Draft) -> Self {
        Self {
            overview: overview.clone(),
            lists: Lists::new(start),
            options: Options::new(start),
            instructions: Instructions::new(start),
        }
    }

    /// What an edit or copy starts with can arrive after it opens. Loading
    /// follows the same rules as the editor, without taking any typed text.
    pub fn load_body(&mut self, body: &Body) {
        self.lists.load(body);
        self.options.load(body);
    }

    pub fn load_prompt(&mut self, prompt: &str) {
        self.instructions.load(prompt);
    }

    pub fn differs(
        &self,
        overview: &Draft,
        lists: &Lists,
        options: &Options,
        instructions: &Instructions,
    ) -> bool {
        Tab::ALL
            .into_iter()
            .any(|tab| self.changed(tab, overview, lists, options, instructions))
    }

    pub fn changed(
        &self,
        tab: Tab,
        draft: &Draft,
        lists: &Lists,
        options: &Options,
        instructions: &Instructions,
    ) -> bool {
        let instructions_changed = self.instructions.text() != instructions.text();
        match tab {
            Tab::Persona => {
                instructions_changed
                    || [Field::Title, Field::Summary]
                        .into_iter()
                        .any(|field| self.overview.text(field) != draft.text(field))
            }
            Tab::Advanced => {
                instructions_changed
                    || self.overview.builds_on() != draft.builds_on()
                    || self.overview.base_version() != draft.base_version()
                    || self.options.own() != options.own()
            }
            Tab::Tools => self.lists.capabilities() != lists.capabilities(),
            Tab::Skills => self.lists.skills() != lists.skills(),
            Tab::Flows => self.lists.flows() != lists.flows(),
        }
    }
}

pub fn words(start: &Start) -> (&'static str, &'static str) {
    match start {
        Start::New => ("Discard this persona?", "What you typed is lost."),
        Start::ForkCatalog { .. } | Start::ForkPrivate { .. } => {
            ("Discard this copy?", "What you typed is lost.")
        }
        Start::Edit { .. } => ("Discard your changes?", "The persona stays as it was."),
    }
}

#[cfg(test)]
mod tests;
