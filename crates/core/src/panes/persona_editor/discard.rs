//! What closing a persona editor would lose. Compare editable content, not
//! revision counts: returning a field or choice to its original value is clean.

use super::Start;
use super::draft::{Draft, Field};
use super::lists::Lists;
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
        [Field::Title, Field::Name, Field::Summary]
            .into_iter()
            .any(|field| self.overview.text(field) != overview.text(field))
            || self.overview.builds_on() != overview.builds_on()
            || self.overview.base_version() != overview.base_version()
            || self.lists.capabilities() != lists.capabilities()
            || self.lists.skills() != lists.skills()
            || self.lists.flows() != lists.flows()
            || self.options.own() != options.own()
            || self.instructions.text() != instructions.text()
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
