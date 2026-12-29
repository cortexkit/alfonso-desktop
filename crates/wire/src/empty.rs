//! What a pane with nothing to show says in place of its list: a short
//! title, and a line under it saying what will show there once there is
//! something. A pane too short for both says one line instead, the
//! sentence it said before the title and line existed.
//!
//! Only a list that is truly empty says this. A search or filter that
//! matches nothing, a read still on its way and a failed read each keep
//! their own one line.

use crate::phrases::Sentences as _;

/// An empty pane's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Empty {
    /// A few words saying the pane is empty, such as "No lanes yet".
    pub title: String,
    /// What will show in the pane once there is something.
    pub line: String,
    /// The one line a pane too short for the title and line says instead.
    pub short: String,
}

impl Empty {
    pub fn new(
        title: impl Into<String>,
        line: impl Into<String>,
        short: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            line: line.into(),
            short: short.into(),
        }
    }

    /// What a screen reader says for the title and line together, read as
    /// one: the title, then the line.
    pub fn spoken(&self) -> String {
        [&self.title, &self.line].sentences()
    }
}

/// What a list says in place of its rows when it says something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quiet {
    /// The list is truly empty.
    Empty(Empty),
    /// One line, such as a read still on its way or a filter that matches
    /// nothing.
    Line(&'static str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_pane_is_spoken_as_its_title_then_its_line() {
        let empty = Empty::new(
            "No notes yet",
            "Notes Fonso keeps for later show here.",
            "No notes.",
        );
        assert_eq!(
            empty.spoken(),
            "No notes yet. Notes Fonso keeps for later show here."
        );
    }
}
