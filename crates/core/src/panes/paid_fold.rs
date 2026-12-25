//! Models paid for by the token fold under one heading, below the models an
//! account's plan covers, where an Alfonso (one of the person's agents) moves
//! to another harness and takes a model there. With API keys set up, routing lists
//! a hundred or more of them, and it never picks one on its own, so in one
//! list they would bury the plan's few. The heading starts closed and opens
//! by itself when the model picked is one of them, so the pick stays in
//! sight.

use crate::wire::head_model::{Billing, Choice};

/// The heading's words.
pub const HEADING: &str = "Paid per use";

/// Whether routing marks `choice` as paid for by the token. A choice routing
/// doesn't mark stays with the plan's models.
pub fn paid(choice: &Choice) -> bool {
    choice.billing == Billing::PayPerToken
}

/// The heading over the paid models, as a list draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading {
    /// How many paid models it holds.
    pub count: usize,
    /// Whether they show under it.
    pub open: bool,
    /// Whether the list's arrow keys stand on it.
    pub held: bool,
}

impl Heading {
    /// The words drawn on it: "Paid per use · 114".
    pub fn words(&self) -> String {
        format!("{HEADING} \u{b7} {}", self.count)
    }

    /// What a screen reader says of it: "Paid per use, 114 models, closed".
    pub fn spoken(&self) -> String {
        format!(
            "{HEADING}, {} {}, {}",
            self.count,
            if self.count == 1 { "model" } else { "models" },
            if self.open { "open" } else { "closed" }
        )
    }
}

/// One line of a list that folds its paid models: a model, or the heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<T = usize> {
    Model(T),
    Heading(Heading),
}

impl<T> Line<T> {
    /// The model on this line, if it isn't the heading.
    pub fn model(self) -> Option<T> {
        match self {
            Self::Model(model) => Some(model),
            Self::Heading(_) => None,
        }
    }
}

/// The places in `places` in the order a list with the fold shows them: the
/// plan's models first, then the paid ones, each in the list's order. With
/// them, where the paid ones start, when the list holds both kinds; a list
/// of one kind has no heading.
pub fn ordered(places: &[usize], paid: impl Fn(usize) -> bool) -> (Vec<usize>, Option<usize>) {
    let (per_use, plan): (Vec<usize>, Vec<usize>) = places.iter().partition(|&&at| paid(at));
    if plan.is_empty() || per_use.is_empty() {
        return (places.to_vec(), None);
    }
    let from = plan.len();
    (plan.into_iter().chain(per_use).collect(), Some(from))
}

/// The place a list starts on when nothing it lists is wanted: its first
/// line, which is a plan's model whenever it lists one.
pub fn first(count: usize, paid: impl Fn(usize) -> bool) -> Option<usize> {
    (0..count)
        .find(|&at| !paid(at))
        .or((count > 0).then_some(0))
}

/// Whether a list's paid models show, and whether its arrow keys stand on
/// the heading rather than on the model picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fold {
    open: bool,
    held: bool,
}

impl Fold {
    /// The lines for the models at `places`, where `paid` says which are paid
    /// per use: the plan's models, the heading, then the paid models while
    /// it is open (see [`ordered`]).
    pub fn lines(&self, places: &[usize], paid: impl Fn(usize) -> bool) -> Vec<Line> {
        let (order, from) = ordered(places, paid);
        let Some(from) = from else {
            return order.into_iter().map(Line::Model).collect();
        };
        let heading = Heading {
            count: order.len() - from,
            open: self.open,
            held: self.held,
        };
        let shown = if self.open { order.len() } else { from };
        let mut lines: Vec<Line> = order[..from].iter().copied().map(Line::Model).collect();
        lines.push(Line::Heading(heading));
        lines.extend(order[from..shown].iter().copied().map(Line::Model));
        lines
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the arrow keys stand on the heading.
    pub fn held(&self) -> bool {
        self.held
    }

    /// Opens or closes the paid models; true when that changed anything.
    pub fn set_open(&mut self, open: bool) -> bool {
        let changed = self.open != open;
        self.open = open;
        changed
    }

    /// A press on the heading opens or closes it, and the arrow keys then
    /// stand on it.
    pub fn press(&mut self) {
        self.open = !self.open;
        self.held = true;
    }

    /// A model was picked: the arrow keys stand on it, and the paid models
    /// open when it is one of them, so its mark shows.
    pub fn picked(&mut self, paid: bool) {
        self.held = false;
        if paid {
            self.open = true;
        }
    }

    /// Starts over for another list: closed, unless the model picked in it
    /// is paid per use.
    pub fn reset(&mut self, picked_paid: bool) {
        *self = Self::default();
        self.picked(picked_paid);
    }

    /// Moves the arrow keys `by` lines, from the heading when they stand on
    /// it and otherwise from the model `picked`. A picked model hidden under
    /// the closed heading counts as the heading, and with nothing picked the
    /// keys go to the first line. Returns the line reached when it is
    /// another: the heading, or a model to pick by its place.
    pub fn step(&mut self, lines: &[Line], picked: Option<usize>, by: isize) -> Option<Line> {
        if lines.is_empty() {
            return None;
        }
        let heading = lines
            .iter()
            .position(|line| matches!(line, Line::Heading(_)));
        let on_model = picked.and_then(|at| lines.iter().position(|line| *line == Line::Model(at)));
        let held = if self.held { heading } else { None };
        let now = held.or(on_model).or(heading.filter(|_| picked.is_some()));
        let next = now.map_or(0, |now| now.saturating_add_signed(by).min(lines.len() - 1));
        if Some(next) == now {
            return None;
        }
        let line = lines[next];
        self.held = matches!(line, Line::Heading(_));
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Places 1, 3 and 4 are paid per use.
    fn paid_at(at: usize) -> bool {
        [1, 3, 4].contains(&at)
    }

    fn heading(count: usize, open: bool, held: bool) -> Line {
        Line::Heading(Heading { count, open, held })
    }

    fn is_heading(line: Option<Line>) -> bool {
        matches!(line, Some(Line::Heading(_)))
    }

    #[test]
    fn the_plans_models_come_first_and_the_paid_ones_fold_under_a_closed_heading() {
        let places = [0, 1, 2, 3, 4];
        let mut fold = Fold::default();
        assert_eq!(
            fold.lines(&places, paid_at),
            [Line::Model(0), Line::Model(2), heading(3, false, false)]
        );
        fold.set_open(true);
        assert_eq!(
            fold.lines(&places, paid_at),
            [
                Line::Model(0),
                Line::Model(2),
                heading(3, true, false),
                Line::Model(1),
                Line::Model(3),
                Line::Model(4)
            ],
            "the paid models keep the list's order under the open heading"
        );
    }

    #[test]
    fn a_list_of_one_kind_has_no_heading() {
        let fold = Fold::default();
        assert_eq!(
            fold.lines(&[1, 3, 4], paid_at),
            [Line::Model(1), Line::Model(3), Line::Model(4)],
            "every model paid per use: just the list"
        );
        assert_eq!(
            fold.lines(&[0, 2], paid_at),
            [Line::Model(0), Line::Model(2)]
        );
        assert_eq!(fold.lines(&[], paid_at), []);
    }

    #[test]
    fn the_heading_says_how_many_it_holds_and_whether_it_is_open() {
        let closed = Heading {
            count: 114,
            open: false,
            held: false,
        };
        assert_eq!(closed.words(), "Paid per use · 114");
        assert_eq!(closed.spoken(), "Paid per use, 114 models, closed");
        let one = Heading {
            count: 1,
            open: true,
            held: false,
        };
        assert_eq!(one.spoken(), "Paid per use, 1 model, open");
    }

    #[test]
    fn a_paid_pick_opens_the_heading_and_another_list_starts_closed() {
        let mut fold = Fold::default();
        fold.picked(false);
        assert!(!fold.is_open());
        fold.picked(true);
        assert!(fold.is_open(), "the paid pick's mark shows");
        fold.reset(false);
        assert!(!fold.is_open());
        fold.reset(true);
        assert!(fold.is_open());
    }

    #[test]
    fn the_arrows_move_through_the_plans_models_the_heading_and_the_shown_paid_models() {
        let places = [0, 1, 2, 3, 4];
        let mut fold = Fold::default();
        let lines = fold.lines(&places, paid_at);
        assert_eq!(fold.step(&lines, Some(0), 1), Some(Line::Model(2)));
        assert!(is_heading(fold.step(&lines, Some(2), 1)));
        assert!(fold.held());
        let lines = fold.lines(&places, paid_at);
        assert_eq!(
            fold.step(&lines, Some(2), 1),
            None,
            "nothing shows under the closed heading"
        );
        // Opened, the paid models follow it.
        fold.set_open(true);
        let lines = fold.lines(&places, paid_at);
        assert_eq!(fold.step(&lines, Some(2), 1), Some(Line::Model(1)));
        assert!(!fold.held());
        assert!(is_heading(fold.step(&lines, Some(1), -1)));
        let lines = fold.lines(&places, paid_at);
        assert_eq!(fold.step(&lines, Some(1), -1), Some(Line::Model(2)));
    }

    #[test]
    fn a_pick_hidden_under_the_closed_heading_steps_from_the_heading() {
        let places = [0, 1, 2, 3, 4];
        let mut fold = Fold::default();
        let lines = fold.lines(&places, paid_at);
        assert_eq!(fold.step(&lines, Some(3), -1), Some(Line::Model(2)));
        assert_eq!(
            fold.step(&lines, None, 1),
            Some(Line::Model(0)),
            "nothing picked: the first line"
        );
    }

    #[test]
    fn a_list_starts_on_its_first_plan_model() {
        assert_eq!(first(5, |at| at < 2), Some(2));
        assert_eq!(first(2, |_| true), Some(0), "every model paid per use");
        assert_eq!(first(0, |_| false), None);
    }
}
