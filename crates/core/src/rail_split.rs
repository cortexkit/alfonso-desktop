//! How the rail shares its height between the Alfonsos and the places: where
//! the line between them stands, which places fold into the More row, and
//! what More shows.
//!
//! The person moves the line by whole place rows, and the app keeps it as a
//! number of rows, not points, so a taller or shorter window keeps the same
//! places in sight while it can. The places keep their order: the last ones
//! fold first, so a place never moves on the rail by itself.

/// The words of the More row and its panel.
pub const MORE: &str = "More";
/// What a screen reader calls More and the panel of places it opens.
pub const MORE_PLACES: &str = "More places";
/// What a screen reader calls the line between the Alfonsos and the places.
pub const LINE: &str = "Move the line between the Fonsos and the places";

/// The heights, in points, the rail draws its parts at in one of its widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    /// One place's row, More's included.
    pub place: f32,
    /// The room between two place rows.
    pub place_gap: f32,
    /// The least the Alfonsos' part keeps, so three Alfonsos stay in sight.
    pub alfonsos: f32,
    /// The line between the two parts.
    pub line: f32,
}

impl Metrics {
    /// How far the line moves for one place row.
    pub fn pitch(&self) -> f32 {
        self.place + self.place_gap
    }

    /// How many place rows fit in `room` points that the places share with
    /// the line and the Alfonsos' least part. The places part always keeps
    /// at least one row, for More.
    pub fn rows_fitting(&self, room: f32) -> usize {
        let left = room - self.line - self.alfonsos + self.place_gap;
        let rows = (left / self.pitch()).floor();
        if rows.is_finite() && rows > 1. {
            rows as usize
        } else {
            1
        }
    }

    /// How many rows a drag of the line `dy` points down (negative: up)
    /// moves it by, up counted as more places. The line moves by whole rows,
    /// once the pointer is past half of one, so a place is never cut.
    pub fn rows_dragged(&self, dy: f32) -> isize {
        let rows = (-dy / self.pitch()).round();
        if rows.is_finite() { rows as isize } else { 0 }
    }
}

/// Where the line stands for a list of places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    /// How many places the rail lists.
    pub places: usize,
    /// How many rows the places part shows, More's included.
    pub rows: usize,
    /// The most rows the window has room for, never more than the places.
    pub limit: usize,
}

impl Split {
    /// The line for `places` places when the person put it at `wanted` rows
    /// (none: where every place fits), in `room` points shared with the line
    /// and the Alfonsos. Before the rail is first laid out its room is
    /// unknown, and only the places themselves limit it. A window too short
    /// for the line's place keeps the Alfonsos' least part and folds more
    /// places; `wanted` is left as it is, so the line goes back when the
    /// window grows.
    pub fn new(places: usize, wanted: Option<u32>, room: Option<f32>, metrics: &Metrics) -> Self {
        let fitting = room.map_or(usize::MAX, |room| metrics.rows_fitting(room));
        let limit = places.min(fitting);
        let wanted = wanted.map_or(places, |rows| rows as usize);
        Self {
            places,
            rows: wanted.clamp(1, limit.max(1)).min(limit),
            limit,
        }
    }

    /// Whether every place shows in its own row, with no More.
    pub fn all(&self) -> bool {
        self.rows >= self.places
    }

    /// How many places show in their own rows, counted from the first.
    pub fn shown(&self) -> usize {
        if self.all() {
            self.places
        } else {
            self.rows - 1
        }
    }

    /// The places folded into More, by their position in the list: the last
    /// ones. Empty while every place shows.
    pub fn folded(&self) -> std::ops::Range<usize> {
        self.shown()..self.places
    }

    /// Where the line stands after moving `by` rows from here, up counted
    /// as more places: never under one row, nor over the room or the places.
    pub fn moved(&self, by: isize) -> usize {
        let limit = self.limit.max(1);
        self.rows.saturating_add_signed(by).clamp(1, limit)
    }

    /// What is kept for the line standing at `rows`: none where every place
    /// fits, which is also where a double-click puts it.
    pub fn kept(&self, rows: usize) -> Option<u32> {
        (rows < self.places).then(|| u32::try_from(rows).unwrap_or(u32::MAX))
    }

    /// What More shows, while places are folded into it. `news[i]` is
    /// whether place `i` has something new (Rooms' dot), and `open` the
    /// place showing, if one is.
    pub fn more(&self, news: &[bool], open: Option<usize>) -> Option<More> {
        let folded = self.folded();
        if folded.is_empty() {
            return None;
        }
        Some(More {
            count: folded.len(),
            news: folded
                .clone()
                .any(|place| news.get(place).copied().unwrap_or(false)),
            open: open.filter(|place| folded.contains(place)),
        })
    }
}

/// The More row: how many places it holds, and what it marks of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct More {
    pub count: usize,
    /// Whether a folded place has something new, which puts a dot on More.
    pub news: bool,
    /// The place showing, when it is folded: More then stands raised, the
    /// way an open place does.
    pub open: Option<usize>,
}

impl More {
    /// What a screen reader says for More: how many places it holds, that
    /// one has something new, and which, if any, is open. `open_name` names
    /// the place showing.
    pub fn spoken(&self, open_name: Option<&str>) -> String {
        let mut words = format!("{MORE_PLACES}, {}", self.count);
        if self.news {
            words.push_str(", something new");
        }
        if let (Some(_), Some(name)) = (self.open, open_name) {
            words.push_str(&format!(", {name} open"));
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The open rail's sizes: rows of 36 with 4 between, a line of 13, and
    /// 172 kept for three Alfonsos.
    const OPEN: Metrics = Metrics {
        place: 36.,
        place_gap: 4.,
        alfonsos: 172.,
        line: 13.,
    };

    /// The room eleven places need under the Alfonsos' least part: eleven
    /// rows of 36 and ten gaps of 4 make 436.
    const ROOM_FOR_ALL: f32 = 13. + 172. + 436.;

    #[test]
    fn nothing_set_shows_every_place_the_room_allows() {
        let split = Split::new(11, None, Some(ROOM_FOR_ALL + 300.), &OPEN);
        assert_eq!((split.rows, split.limit), (11, 11));
        assert!(split.all());
        assert_eq!(split.shown(), 11);
        assert!(split.folded().is_empty());
        assert_eq!(
            split.more(&[true; 11], Some(10)),
            None,
            "no More while all fit"
        );
    }

    #[test]
    fn an_unmeasured_rail_is_limited_only_by_its_places() {
        assert_eq!(Split::new(11, None, None, &OPEN).rows, 11);
        assert_eq!(Split::new(11, Some(6), None, &OPEN).rows, 6);
        assert_eq!(Split::new(11, Some(40), None, &OPEN).rows, 11);
    }

    #[test]
    fn the_last_places_fold_first_into_one_more_row() {
        // Six rows: five places in order, then More with the six after them.
        let split = Split::new(11, Some(6), Some(ROOM_FOR_ALL), &OPEN);
        assert_eq!(split.rows, 6);
        assert_eq!(split.shown(), 5);
        assert_eq!(split.folded(), 5..11);
        // More never holds a single place: one row short of all of them
        // folds two.
        let split = Split::new(11, Some(10), Some(ROOM_FOR_ALL), &OPEN);
        assert_eq!((split.shown(), split.folded().len()), (9, 2));
    }

    #[test]
    fn the_places_keep_at_least_the_more_row() {
        let split = Split::new(11, Some(0), Some(ROOM_FOR_ALL), &OPEN);
        assert_eq!(split.rows, 1);
        assert_eq!(split.shown(), 0);
        assert_eq!(split.folded(), 0..11);
        let tiny = Split::new(11, None, Some(20.), &OPEN);
        assert_eq!(tiny.rows, 1, "even a window with no room keeps More");
        let none = Split::new(0, None, Some(20.), &OPEN);
        assert_eq!((none.rows, none.shown()), (0, 0));
        assert!(none.all());
    }

    #[test]
    fn a_short_window_keeps_three_alfonsos_and_folds_more_places() {
        // 100 points short of every place is two and a half rows of 40, so
        // three rows fewer fit.
        let short = ROOM_FOR_ALL - 100.;
        assert_eq!(OPEN.rows_fitting(short), 8);
        let split = Split::new(11, None, Some(short), &OPEN);
        assert_eq!((split.rows, split.limit), (8, 8));
        assert_eq!(split.folded(), 7..11);
        // A line set below what fits keeps its place.
        assert_eq!(Split::new(11, Some(5), Some(short), &OPEN).rows, 5);
        // The same line, the window grown again, stands where it was set.
        assert_eq!(Split::new(11, Some(10), Some(short), &OPEN).rows, 8);
        assert_eq!(Split::new(11, Some(10), Some(ROOM_FOR_ALL), &OPEN).rows, 10);
    }

    #[test]
    fn a_drag_moves_the_line_by_whole_rows() {
        assert_eq!(OPEN.rows_dragged(0.), 0);
        assert_eq!(OPEN.rows_dragged(19.), 0, "under half a row stays");
        assert_eq!(OPEN.rows_dragged(21.), -1, "down, toward more Fonsos");
        assert_eq!(OPEN.rows_dragged(-61.), 2, "up, toward more places");
        assert_eq!(OPEN.rows_dragged(f32::NAN), 0);
    }

    #[test]
    fn moving_the_line_stays_between_one_row_and_the_room() {
        let split = Split::new(11, Some(6), Some(ROOM_FOR_ALL - 100.), &OPEN);
        assert_eq!(split.moved(-1), 5);
        assert_eq!(split.moved(-20), 1);
        assert_eq!(split.moved(1), 7);
        assert_eq!(
            split.moved(20),
            8,
            "no further than the window has room for"
        );
        let all = Split::new(11, None, Some(ROOM_FOR_ALL), &OPEN);
        assert_eq!(all.moved(1), 11, "no further than every place");
    }

    #[test]
    fn the_line_is_kept_as_rows_or_as_none_where_every_place_fits() {
        let split = Split::new(11, None, Some(ROOM_FOR_ALL), &OPEN);
        assert_eq!(split.kept(6), Some(6));
        assert_eq!(split.kept(10), Some(10));
        assert_eq!(split.kept(11), None);
    }

    #[test]
    fn more_marks_a_folded_place_with_news_and_the_open_place_folded() {
        let split = Split::new(4, Some(2), None, &OPEN);
        assert_eq!(split.folded(), 1..4);
        let mut news = [false; 4];
        news[0] = true;
        let more = split.more(&news, Some(0)).unwrap();
        assert_eq!(
            more,
            More {
                count: 3,
                news: false,
                open: None
            },
            "place 0 shows in its own row"
        );
        news[2] = true;
        let more = split.more(&news, Some(3)).unwrap();
        assert_eq!(
            more,
            More {
                count: 3,
                news: true,
                open: Some(3)
            }
        );
        assert_eq!(
            more.spoken(Some("Usage")),
            "More places, 3, something new, Usage open"
        );
        let quiet = More {
            count: 6,
            news: false,
            open: None,
        };
        assert_eq!(quiet.spoken(Some("Rooms")), "More places, 6");
    }
}
