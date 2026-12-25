//! The Memories place shows a project's memories as cards, two side by side
//! when the list is wide enough and one under another when it is not. These
//! rules say how many cards share a row, which lines of the list each drawn
//! row holds, and where an arrow key moves among the cards, so they can be
//! tested without a window.

use std::ops::Range;

/// The narrowest list, in points from edge to edge, in which two cards side
/// by side are each still wide enough to read: below it the cards stand in
/// one column.
pub const TWO_COLUMNS_FROM: f32 = 600.;

/// How many cards share a row in a list `width` points wide.
pub fn columns(width: f32) -> usize {
    if width >= TWO_COLUMNS_FROM { 2 } else { 1 }
}

/// What one line of the memory list is. The list keeps its lines in reading
/// order: a kind's heading, then its memories, then its "more" line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Heading,
    Card,
    More,
}

/// One row the list draws, naming the lines it holds by their place in the
/// list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRow {
    /// A kind's heading or its "more" line, which takes a row of its own.
    Line(usize),
    /// Cards side by side, left to right.
    Cards(Range<usize>),
}

impl ListRow {
    /// The lines this row holds.
    pub fn lines(&self) -> Range<usize> {
        match self {
            Self::Line(at) => *at..*at + 1,
            Self::Cards(lines) => lines.clone(),
        }
    }
}

/// Groups the list's lines into the rows it draws. A heading or a "more"
/// line stands alone; the cards of one kind fill rows `columns` at a time,
/// so a kind's last row can hold fewer, and no row holds two kinds' cards.
pub fn rows(parts: impl IntoIterator<Item = Part>, columns: usize) -> Vec<ListRow> {
    let columns = columns.max(1);
    let mut rows = Vec::new();
    for (at, part) in parts.into_iter().enumerate() {
        match (part, rows.last_mut()) {
            (Part::Card, Some(ListRow::Cards(lines))) if lines.len() < columns => {
                lines.end = at + 1
            }
            (Part::Card, _) => rows.push(ListRow::Cards(at..at + 1)),
            (Part::Heading | Part::More, _) => rows.push(ListRow::Line(at)),
        }
    }
    rows
}

/// The lines held by the drawn rows `range`, which is what the list reports
/// as in sight.
pub fn lines_in(rows: &[ListRow], range: Range<usize>) -> Range<usize> {
    let Some(first) = rows.get(range.start) else {
        return 0..0;
    };
    let last = rows.get(range.end.min(rows.len()).saturating_sub(1));
    match last {
        Some(last) if range.end > range.start => first.lines().start..last.lines().end,
        _ => first.lines().start..first.lines().start,
    }
}

/// An arrow key, as it moves among the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// The line an arrow moves to from the card on line `at`. Left and right
/// move to the card beside it in its row, so with one column they move
/// nowhere. Up and down move to the row of cards above or below, across the
/// kinds' headings, keeping the column; a row with fewer cards gives its
/// last, the nearest. `None` when no card lies that way. With no card
/// reached yet, down and right reach the first card and up and left the
/// last.
pub fn step(rows: &[ListRow], at: Option<usize>, arrow: Arrow) -> Option<usize> {
    let cards: Vec<&Range<usize>> = rows
        .iter()
        .filter_map(|row| match row {
            ListRow::Cards(lines) => Some(lines),
            ListRow::Line(_) => None,
        })
        .collect();
    let Some((row, column)) = at.and_then(|at| {
        let row = cards.iter().position(|lines| lines.contains(&at))?;
        Some((row, at - cards[row].start))
    }) else {
        return match arrow {
            Arrow::Down | Arrow::Right => cards.first().map(|lines| lines.start),
            Arrow::Up | Arrow::Left => cards.last().map(|lines| lines.end - 1),
        };
    };
    let land = |lines: &Range<usize>| (lines.start + column).min(lines.end - 1);
    let lines = cards[row];
    match arrow {
        Arrow::Left => column.checked_sub(1).map(|column| lines.start + column),
        Arrow::Right => Some(lines.start + column + 1).filter(|next| lines.contains(next)),
        Arrow::Up => row.checked_sub(1).map(|above| land(cards[above])),
        Arrow::Down => cards.get(row + 1).map(|below| land(below)),
    }
}

#[cfg(test)]
mod tests {
    use super::{Part::*, *};

    /// Two kinds: the first with five memories and more to read, the second
    /// with two. In two columns:
    ///
    /// ```text
    /// 0  heading
    ///    1  2
    ///    3  4
    ///    5
    /// 6  more
    /// 7  heading
    ///    8  9
    /// ```
    const LIST: [Part; 10] = [
        Heading, Card, Card, Card, Card, Card, More, Heading, Card, Card,
    ];

    #[test]
    fn two_cards_share_a_row_only_where_both_stay_readable() {
        assert_eq!(columns(TWO_COLUMNS_FROM), 2);
        assert_eq!(columns(1_200.), 2);
        assert_eq!(columns(TWO_COLUMNS_FROM - 1.), 1);
        assert_eq!(columns(320.), 1);
        assert_eq!(columns(0.), 1);
    }

    #[test]
    fn a_kinds_cards_fill_rows_and_never_share_one_with_the_next_kind() {
        use ListRow::{Cards, Line};
        assert_eq!(
            rows(LIST, 2),
            [
                Line(0),
                Cards(1..3),
                Cards(3..5),
                Cards(5..6),
                Line(6),
                Line(7),
                Cards(8..10)
            ]
        );
        assert_eq!(
            rows([Heading, Card, Heading, Card, Card, Card], 2),
            [Line(0), Cards(1..2), Line(2), Cards(3..5), Cards(5..6)]
        );
        let narrow = rows(LIST, 1);
        assert_eq!(narrow.len(), LIST.len());
        assert!(narrow.iter().all(|row| row.lines().len() == 1));
    }

    #[test]
    fn rows_in_sight_name_the_lines_they_hold() {
        let rows = rows(LIST, 2);
        assert_eq!(lines_in(&rows, 0..3), 0..5);
        assert_eq!(lines_in(&rows, 3..7), 5..10);
        assert_eq!(lines_in(&rows, 2..3), 3..5);
        assert_eq!(lines_in(&rows, 2..2), 3..3);
        assert_eq!(lines_in(&rows, 5..40), 7..10);
        assert_eq!(lines_in(&rows, 40..41), 0..0);
    }

    #[test]
    fn arrows_move_among_cards_by_where_they_stand() {
        use Arrow::*;
        let rows = rows(LIST, 2);
        let step = |at, arrow| step(&rows, Some(at), arrow);
        // Beside, within the row only.
        assert_eq!(step(1, Right), Some(2));
        assert_eq!(step(2, Left), Some(1));
        assert_eq!(step(1, Left), None);
        assert_eq!(step(2, Right), None);
        assert_eq!(step(5, Right), None);
        // Above and below, keeping the column.
        assert_eq!(step(1, Down), Some(3));
        assert_eq!(step(4, Up), Some(2));
        assert_eq!(step(2, Down), Some(4));
        // Into a shorter row, to its nearest card; out of it, by its column.
        assert_eq!(step(4, Down), Some(5));
        assert_eq!(step(5, Up), Some(3));
        // Across the "more" line and the next kind's heading.
        assert_eq!(step(5, Down), Some(8));
        assert_eq!(step(9, Up), Some(5));
        assert_eq!(step(8, Up), Some(5));
        // At the ends of the list.
        assert_eq!(step(1, Up), None);
        assert_eq!(step(9, Down), None);
        // From no card yet.
        assert_eq!(super::step(&rows, None, Down), Some(1));
        assert_eq!(super::step(&rows, None, Right), Some(1));
        assert_eq!(super::step(&rows, None, Up), Some(9));
        // From a line that is not a card.
        assert_eq!(super::step(&rows, Some(0), Down), Some(1));
    }

    #[test]
    fn shift_with_an_arrow_picks_the_cards_between_in_reading_order() {
        use crate::magic_context::{
            memories::{MemoryView, PageKey, PageStore},
            place::Destination,
        };
        // The memory on each line of `LIST`; headings and "more" lines have none.
        let ids = [0, 11, 12, 13, 14, 15, 0, 0, 18, 19];
        let order: Vec<u64> = ids.into_iter().filter(|&id| id != 0).collect();
        let rows = rows(LIST, 2);
        let mut view = MemoryView::new(PageKey::new(Destination::Project("pj".into()).owner()));
        let mut store = PageStore::default();
        let mut shift = |from: u64, at: usize, arrow| {
            let to = step(&rows, Some(at), arrow).unwrap();
            view.extend_pick(&order, from, ids[to], &mut store);
            (to, view.picked().to_vec())
        };
        // From the right card of the first row down to the right card of
        // the second: the left card between them is picked too.
        let (at, picked) = shift(12, 2, Arrow::Down);
        assert_eq!((at, picked), (4, vec![12, 13, 14]));
        let (at, picked) = shift(12, at, Arrow::Left);
        assert_eq!((at, picked), (3, vec![12, 13]));
        // Above the anchor, the range runs back to the start of its row.
        let (at, picked) = shift(12, at, Arrow::Up);
        assert_eq!((at, picked), (1, vec![12, 11]));
    }

    #[test]
    fn in_one_column_left_and_right_go_nowhere() {
        use Arrow::*;
        let rows = rows(LIST, 1);
        for at in [1, 2, 5, 8, 9] {
            assert_eq!(step(&rows, Some(at), Left), None);
            assert_eq!(step(&rows, Some(at), Right), None);
        }
        assert_eq!(step(&rows, Some(1), Down), Some(2));
        assert_eq!(step(&rows, Some(5), Down), Some(8));
        assert_eq!(step(&rows, Some(8), Up), Some(5));
    }
}
