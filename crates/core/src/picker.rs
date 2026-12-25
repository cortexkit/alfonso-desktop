//! The rules of a picker, without the window: a long list of named choices
//! the person narrows by typing and then picks one of. The rows are known
//! only by their labels, so any list of names can use these rules; the app
//! draws the list under the button that opened it.
//!
//! Typing keeps the rows whose label holds the typed words, ranked as the
//! command list ranks names. The highlight sits on the best match until an
//! arrow key or the pointer moves it; the arrows move it through the
//! matches, wrapping at either end, and Return picks the row under it. A
//! first Escape clears typed words, as the command list's does; with nothing
//! typed, Escape closes the list.

use crate::commands::{Section, filter, select_by};

/// The rows of `labels` whose label holds `query`, ignoring case and outer
/// spaces, by their place in `labels`. Matches at the start of a word come
/// before matches inside one, and rows of equal rank keep their order, as in
/// the command list. With nothing typed, every row, in order.
pub fn matches<L: AsRef<str>>(labels: &[L], query: &str) -> Vec<usize> {
    let rows = [Section {
        title: None,
        entries: labels
            .iter()
            .map(AsRef::as_ref)
            .enumerate()
            .collect::<Vec<_>>(),
    }];
    filter(&rows, query, |row| (row.1, None))
        .into_iter()
        .flat_map(|section| section.entries)
        .map(|row| row.0)
        .collect()
}

/// Whether the list shows its one quiet line saying nothing matches:
/// something is typed and no row holds it.
pub fn none_match(query: &str, matches: &[usize]) -> bool {
    matches.is_empty() && !query.trim().is_empty()
}

/// A search follows the best match until the person moves the highlight.
/// Losing an explicit choice on refresh is different from starting a search:
/// Return must not quietly select the new first match in its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlight {
    #[default]
    Best,
    Row(usize),
    Lost,
}

impl Highlight {
    /// The highlight as the list opens: on the row already picked, so
    /// Return keeps the pick, or else on the first row.
    pub fn opened(picked: Option<usize>) -> Self {
        picked.map_or(Self::Best, Self::Row)
    }

    /// The highlight once the typed words change: the best match leads, so
    /// Return picks what the typing found.
    pub fn typed() -> Self {
        Self::Best
    }

    /// The highlight on the row the pointer is over.
    pub fn hovered(row: usize) -> Self {
        Self::Row(row)
    }

    /// Only the list's owner can say which new row is the old choice.
    /// A renamed choice might still exist but no longer match the search.
    pub fn refreshed(self, matches: &[usize], locate: impl FnOnce(usize) -> Option<usize>) -> Self {
        match self {
            Self::Row(old) => locate(old)
                .filter(|row| matches.contains(row))
                .map_or(Self::Lost, Self::Row),
            other => other,
        }
    }

    /// The row under the highlight among `matches`, which is the row Return
    /// picks: the one it was put on while that still matches, or else the
    /// best match. None when nothing matches or a refresh lost the choice.
    pub fn row(self, matches: &[usize]) -> Option<usize> {
        match self {
            Self::Row(row) if matches.contains(&row) => Some(row),
            Self::Lost => None,
            _ => matches.first().copied(),
        }
    }

    /// The highlight moved `by` rows through `matches` (Up is -1, Down is
    /// 1), wrapping at either end.
    pub fn step(self, matches: &[usize], by: isize) -> Self {
        let at = self
            .row(matches)
            .and_then(|row| matches.iter().position(|&at| at == row));
        Self::opened(select_by(at, matches.len(), by).map(|at| matches[at]))
    }
}

/// What Escape does in a picker's search field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    /// Clears the typed words and keeps the list open.
    Clear,
    /// Closes the list, leaving the pick as it was.
    Close,
}

/// What Escape does with `query` typed.
pub fn escape(query: &str) -> Escape {
    if query.is_empty() {
        Escape::Close
    } else {
        Escape::Clear
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLEET: [&str; 6] = ["Every Fonso", "Olive", "Mae", "OMP", "Anton", "Hammock"];

    #[test]
    fn typing_keeps_the_rows_whose_label_holds_the_words_in_any_case() {
        assert_eq!(matches(&FLEET, "mae"), [2]);
        assert_eq!(matches(&FLEET, " Om "), [3]);
        assert_eq!(matches(&FLEET, "fonso"), [0]);
        assert_eq!(matches(&FLEET, "alfonso"), Vec::<usize>::new());
        assert_eq!(matches(&FLEET, "zz"), Vec::<usize>::new());
    }

    #[test]
    fn a_match_at_the_start_of_a_word_comes_before_one_inside_a_word() {
        // "o" starts the words Olive and OMP, so they lead; it is only inside
        // Every Fonso, Anton and Hammock, which follow in the list's order.
        assert_eq!(matches(&FLEET, "o"), [1, 3, 0, 4, 5]);
        assert_eq!(matches(&["Hamcrest", "Mcintosh"], "mc"), [1, 0]);
    }

    #[test]
    fn with_nothing_typed_every_row_shows_in_order() {
        assert_eq!(matches(&FLEET, ""), [0, 1, 2, 3, 4, 5]);
        assert_eq!(matches(&FLEET, "   "), [0, 1, 2, 3, 4, 5]);
        assert_eq!(matches(&[] as &[&str], ""), Vec::<usize>::new());
    }

    #[test]
    fn only_typed_words_that_match_nothing_say_so() {
        assert!(none_match("zz", &[]));
        assert!(!none_match("mc", &[2]));
        // An empty list with nothing typed has no line to show.
        assert!(!none_match("", &[]));
        assert!(!none_match("  ", &[]));
    }

    #[test]
    fn the_highlight_opens_on_the_pick_and_typing_moves_it_to_the_best_match() {
        let all = matches(&FLEET, "");
        assert_eq!(Highlight::opened(Some(3)).row(&all), Some(3));
        assert_eq!(Highlight::opened(None).row(&all), Some(0));
        // A highlighted row that typing hides gives way to the best match.
        let found = matches(&FLEET, "mae");
        assert_eq!(Highlight::opened(Some(3)).row(&found), Some(2));
        assert_eq!(Highlight::typed().row(&matches(&FLEET, "o")), Some(1));
        assert_eq!(Highlight::typed().row(&matches(&FLEET, "zz")), None);
    }

    #[test]
    fn the_arrows_move_through_the_matches_and_wrap_at_either_end() {
        let shown = matches(&FLEET, "o");
        let mut highlight = Highlight::typed();
        highlight = highlight.step(&shown, 1);
        assert_eq!(highlight.row(&shown), Some(3));
        highlight = highlight.step(&shown, -1).step(&shown, -1);
        assert_eq!(highlight.row(&shown), Some(5), "Up from the first wraps");
        highlight = highlight.step(&shown, 1);
        assert_eq!(highlight.row(&shown), Some(1), "Down from the last wraps");
        // One match: Down stays on it, so Return still picks it.
        let one = matches(&FLEET, "mae");
        assert_eq!(Highlight::typed().step(&one, 1).row(&one), Some(2));
        assert_eq!(Highlight::typed().step(&[], 1).row(&[]), None);
    }

    #[test]
    fn a_refresh_keeps_a_deliberate_choice_or_requires_another_one() {
        let picked = Highlight::hovered(1);
        let rows = [0, 2, 3];
        let moved = picked.refreshed(&rows, |old| Some(old + 2));
        assert_eq!(moved.row(&rows), Some(3));
        for gone in [None, Some(1)] {
            let lost = moved.refreshed(&rows, |_| gone);
            assert_eq!(lost.row(&rows), None);
            assert_eq!(lost.refreshed(&rows, Some).row(&rows), None);
            assert_eq!(lost.step(&rows, 1).row(&rows), Some(0));
            assert_eq!(lost.step(&rows, -1).row(&rows), Some(3));
        }
        assert_eq!(
            Highlight::typed().refreshed(&rows, |_| None).row(&rows),
            Some(0)
        );
    }

    #[test]
    fn the_pointer_moves_the_highlight_to_the_row_it_is_over() {
        let all = matches(&FLEET, "");
        let highlight = Highlight::hovered(4);
        assert_eq!(highlight.row(&all), Some(4));
        assert_eq!(highlight.step(&all, 1).row(&all), Some(5));
    }

    #[test]
    fn a_first_escape_clears_typed_words_and_the_next_closes() {
        assert_eq!(escape("mc"), Escape::Clear);
        assert_eq!(escape(" "), Escape::Clear);
        assert_eq!(escape(""), Escape::Close);
    }
}
