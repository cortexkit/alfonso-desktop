//! In tests, every time a pane has taken a change of its chat its rows are
//! held to the ones made from the top of the chat's items, which are right
//! by definition ([`alfonso_chat::rows::rows_with`]).

use std::cell::Cell;
use std::collections::HashMap;

use alfonso_chat::rows::fold::Live;
use alfonso_chat::rows::{self as whole, rows_with};
use alfonso_chat::transcript::NoFacts;

use super::super::fold::Summary as Line;
use super::super::items::{Item, Pinned};
use super::super::rows::{Above, Held, Parts, Row, Steps, Summary, ViewChange, What};
use super::PaneChat;
use super::shared::Shared;

thread_local! {
    /// How many row names the list on screen read on this thread.
    pub(super) static NAMES_READ: Cell<usize> = const { Cell::new(0) };
}

/// What one row shows, in words that compare.
fn words(above: Above, what: &What, stretch: Option<&str>, standing: bool) -> String {
    let what = match what {
        What::Item(item) => format!("{item:?}"),
        What::Entry(entry) => format!("{entry:?}"),
        What::Line { summary, open } => {
            let Summary {
                phrases,
                failed,
                long,
                took,
                tokens,
                ..
            } = &**summary;
            line(phrases, *failed, &(long, took, tokens), *open)
        }
        What::Now(now) => format!("{now:?}"),
        What::End => "the end".into(),
    };
    format!("{above:?} {stretch:?} {standing} {what}")
}

fn line(phrases: &[String], failed: usize, rest: &dyn std::fmt::Debug, open: bool) -> String {
    format!("line {phrases:?} {failed} {rest:?} {open}")
}

/// `row`, made from the top, as the rows of its own that each entry of its
/// block is in the list.
fn split(row: &whole::Row) -> Vec<String> {
    let stretch = row.stretch.as_deref();
    let one = |above, what: String| {
        let standing = row.show_standing;
        format!("{above:?} {stretch:?} {standing} {what}")
    };
    let room = Above::Room(row.above);
    match &row.what {
        whole::What::Item(item) => vec![one(room, format!("{item:?}"))],
        whole::What::Block(entries) => entries
            .iter()
            .enumerate()
            .map(|(at, entry)| {
                let above = if at == 0 { room } else { Above::SameBlock };
                one(above, format!("{entry:?}"))
            })
            .collect(),
        whole::What::Stretch { summary, open, .. } => {
            let Line {
                phrases,
                failed,
                long,
                took,
                tokens,
                ..
            } = summary;
            let words = line(phrases, *failed, &(long, took, tokens), *open);
            vec![one(room, words)]
        }
        whole::What::Now(now) => vec![one(room, format!("{now:?}"))],
        whole::What::End => vec![one(room, "the end".into())],
    }
}

impl PaneChat {
    /// [`Self::check`] for a chat that is one list: its rows are the ones that
    /// a view makes of all parts at once.
    pub(super) fn check_drawn(&self, parts: &Parts) {
        if self.taken == 0 {
            // Nothing was ever said of the chat, so the pane has no rows yet.
            return;
        }
        let mut whole = Steps::new(self.settings.clone(), sentences::Language::English);
        for (key, open) in self.chosen() {
            let (key, open) = (key.clone(), *open);
            whole.set(parts, ViewChange::Opened { key, open });
        }
        whole.set(parts, ViewChange::Remembers(self.view.memory()));
        whole.set(parts, ViewChange::Working(self.live));
        let line = |row: &Row| {
            let shows = words(
                row.above,
                &row.what,
                row.stretch.as_deref(),
                row.show_standing,
            );
            format!("{} {} {shows}", row.key, row.stopped)
        };
        let expected: Vec<String> = whole.rows().map(line).collect();
        let rows = self.list.rows().iter();
        let drawn: Vec<String> = rows.map(|held| line(&held.row)).collect();
        assert_eq!(drawn, expected, "the rows made from the top");
    }

    /// Whether the chat's last line is shut although its Fonso has worked, and
    /// nobody shut it. Without what the view remembers, it would be open.
    fn goes_on_below_a_shut_line(&self) -> bool {
        let last = self.list.rows().iter().rev().find_map(|held| {
            let What::Line { open, .. } = &held.row.what else {
                return None;
            };
            Some((&held.row.key, *open))
        });
        self.view.has_worked()
            && last.is_some_and(|(key, open)| !open && !self.chosen().contains_key(key))
    }

    /// Fails with the first row that differs. `items` are what `chat`
    /// was last made of.
    pub(super) fn check(&self, chat: &Shared, items: &[Item]) {
        assert_eq!(self.taken, chat.number(), "the pane took the last change");
        let chosen: HashMap<String, bool> = self
            .chosen()
            .iter()
            .map(|(key, open)| (key.to_string(), *open))
            .collect();
        let whole = rows_with(
            items,
            &self.settings,
            &chosen,
            match (self.live, self.view.has_worked()) {
                (true, _) => Live::Works,
                (false, true) => Live::HasWorked,
                (false, false) => Live::Rests,
            },
            &NoFacts,
            sentences::Language::English,
        );
        let expected: Vec<String> = whole.iter().flat_map(split).collect();
        let row = |held: &Held| {
            let row = &held.row;
            words(
                row.above,
                &row.what,
                row.stretch.as_deref(),
                row.show_standing,
            )
        };
        let drawn: Vec<String> = self.list.rows().iter().map(row).collect();
        if let Some(at) =
            (0..drawn.len().max(expected.len())).find(|at| drawn.get(*at) != expected.get(*at))
        {
            if self.goes_on_below_a_shut_line() {
                // Only a view knows which steps were folded when the Fonso
                // went on, so the rows are held to the ones of a new view.
                return self.check_drawn(&self.parts.get());
            }
            panic!(
                "row {at} differs from the one made from the top\n   is {:?}\n  not {:?}",
                drawn.get(at),
                expected.get(at)
            );
        }
        // The calls whose records a line in sight has read, as well.
        let lines = whole.iter().filter_map(|row| match &row.what {
            whole::What::Stretch { summary, .. } => Some((&row.key, &summary.calls)),
            _ => None,
        });
        let parts = self.parts.get();
        for (key, calls) in lines {
            let under: Vec<&Pinned> = self.view.calls_under(&parts, key).map(|c| &**c).collect();
            let calls: Vec<&Pinned> = calls.iter().map(|call| &**call).collect();
            assert_eq!(under, calls, "the calls under {key}");
        }
    }
}
