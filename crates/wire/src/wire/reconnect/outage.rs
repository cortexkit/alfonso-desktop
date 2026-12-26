//! How long the window waits before it says that there is no connection. One
//! that breaks often comes back at once, and an ordinary start is over before
//! a sentence could be read. The app passes the clock in, the one its input
//! gate uses.

use std::time::{Duration, Instant};

use super::{Unlinked, unlinked};
use crate::model::Source;
use crate::wire::Link;

/// How long a window keeps what it showed after its connection broke.
pub const KEPT_FOR: Duration = Duration::from_secs(2);
/// How long the first try is out before the page for it says so.
pub const QUIET_FOR: Duration = Duration::from_millis(500);
/// How long after a break the page only says that Alfonso connects. After it
/// the page offers a way out.
pub const HOPED_FOR: Duration = Duration::from_secs(15);

/// Why a live window has no connection now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost<'a> {
    /// The first try is out and has not answered.
    Starting,
    /// The last try failed, with the reason to show.
    Failed(&'a str),
    /// The connection was made and dropped. The client library makes it anew
    /// by itself, and `link` still says that it is there.
    Broke,
}

/// [`unlinked`], and also a connection that dropped after it was made, which
/// `dropped` says.
pub fn lost(source: Source, started: bool, link: &Link, dropped: bool) -> Option<Lost<'_>> {
    match unlinked(source, started, link) {
        Some(Unlinked::Connecting) => Some(Lost::Starting),
        Some(Unlinked::Unavailable(reason)) => Some(Lost::Failed(reason)),
        None if source == Source::Live && started && link.is_connected() && dropped => {
            Some(Lost::Broke)
        }
        None => None,
    }
}

/// What the window makes of a connection that is gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// Nothing: there is a connection, or it broke only a moment ago.
    #[default]
    Kept,
    /// The page stands, without its words.
    Quiet,
    /// The page says what is going on.
    Said,
    /// The connection broke and stayed away: the page offers what the person
    /// can do.
    Overdue,
}

/// How long the connection has been gone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outage {
    since: Option<Instant>,
    /// The window showed its panes until the connection went. It doesn't at the
    /// start, nor where another page stood in their place.
    had_panes: bool,
    /// The stage a sample window is drawn at for a picture. No time changes it.
    fixed: Option<Stage>,
    next: Option<Instant>,
}

impl Outage {
    /// One that stands at `stage` until there is a connection.
    pub fn fixed(stage: Stage) -> Self {
        Self {
            fixed: Some(stage),
            ..Self::default()
        }
    }

    /// Takes in how the connection stands at `now`. `panes` says whether the
    /// window shows its panes while there is one.
    pub fn look(&mut self, lost: Option<Lost<'_>>, panes: bool, now: Instant) -> Stage {
        let Some(lost) = lost else {
            *self = Self {
                had_panes: panes,
                ..Self::default()
            };
            return Stage::Kept;
        };
        if let Some(stage) = self.fixed {
            return stage;
        }
        let since = *self.since.get_or_insert(now);
        let gone = now.saturating_duration_since(since);
        let (stage, until) = if self.had_panes && gone < KEPT_FOR {
            (Stage::Kept, Some(KEPT_FOR))
        } else {
            match lost {
                Lost::Starting if gone < QUIET_FOR => (Stage::Quiet, Some(QUIET_FOR)),
                Lost::Broke if gone < HOPED_FOR => (Stage::Said, Some(HOPED_FOR)),
                Lost::Broke => (Stage::Overdue, None),
                Lost::Starting | Lost::Failed(_) => (Stage::Said, None),
            }
        };
        self.next = until.map(|until| since + until);
        stage
    }

    /// When the stage changes by itself, for the window to wake then.
    pub fn deadline(&self) -> Option<Instant> {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::recognition::Recovery;

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn only_a_live_window_loses_a_connection_and_a_drop_counts_after_it_was_made() {
        let linked = Link::Connected {
            modules: 2,
            ready: 2,
        };
        let failed = Link::Unavailable("It isn't running.".into());
        let live = |link, dropped| lost(Source::Live, true, link, dropped);
        assert_eq!(live(&linked, false), None);
        assert_eq!(live(&linked, true), Some(Lost::Broke));
        assert_eq!(live(&Link::Connecting, false), Some(Lost::Starting));
        assert_eq!(live(&failed, true), Some(Lost::Failed("It isn't running.")));
        // Subconscious answered, and that state has a page of its own.
        assert_eq!(live(&Link::Recovery(Recovery::Installed), true), None);
        for (source, started) in [(Source::Sample, true), (Source::Live, false)] {
            for link in [&linked, &failed, &Link::Connecting] {
                assert_eq!(lost(source, started, link, true), None);
            }
        }
    }

    #[test]
    fn a_break_keeps_the_window_for_two_seconds_and_offers_a_way_out_after_fifteen() {
        let start = Instant::now();
        let mut outage = Outage::default();
        assert_eq!(outage.look(None, true, start), Stage::Kept);
        assert_eq!(outage.deadline(), None);
        let mut at = |millis| {
            let stage = outage.look(Some(Lost::Broke), false, after(start, millis));
            (stage, outage.deadline())
        };
        // The time runs from the break and not from the start.
        let page = Some(after(start, 9_000));
        assert_eq!(at(7_000), (Stage::Kept, page));
        assert_eq!(at(8_999), (Stage::Kept, page));
        let way_out = Some(after(start, 22_000));
        assert_eq!(at(9_000), (Stage::Said, way_out));
        assert_eq!(at(21_999), (Stage::Said, way_out));
        assert_eq!(at(22_000), (Stage::Overdue, None));
        // The next break has its own two seconds.
        assert_eq!(outage.look(None, true, after(start, 30_000)), Stage::Kept);
        assert_eq!(
            outage.look(Some(Lost::Broke), true, after(start, 40_000)),
            Stage::Kept
        );
        assert_eq!(outage.deadline(), Some(after(start, 42_000)));
    }

    #[test]
    fn the_start_says_nothing_for_half_a_second_and_a_failed_try_speaks_at_once() {
        let start = Instant::now();
        let mut outage = Outage::default();
        let starting = Some(Lost::Starting);
        assert_eq!(outage.look(starting, false, start), Stage::Quiet);
        assert_eq!(outage.deadline(), Some(after(start, 500)));
        let mut early = outage;
        assert_eq!(
            early.look(Some(Lost::Failed("why")), false, after(start, 100)),
            Stage::Said
        );
        assert_eq!(early.deadline(), None);
        assert_eq!(
            outage.look(starting, false, after(start, 499)),
            Stage::Quiet
        );
        assert_eq!(outage.look(starting, false, after(start, 500)), Stage::Said);
        assert_eq!(outage.deadline(), None);
    }

    /// There is nothing to keep where a page stood in place of the panes.
    #[test]
    fn a_break_behind_another_page_shows_at_once() {
        let start = Instant::now();
        let mut outage = Outage::default();
        let _ = outage.look(None, true, start);
        let _ = outage.look(None, false, start);
        assert_eq!(outage.look(Some(Lost::Broke), false, start), Stage::Said);
    }

    #[test]
    fn a_pictures_stage_stands_until_there_is_a_connection() {
        let start = Instant::now();
        let mut outage = Outage::fixed(Stage::Overdue);
        for millis in [0, 60_000] {
            assert_eq!(
                outage.look(Some(Lost::Broke), true, after(start, millis)),
                Stage::Overdue
            );
        }
        assert_eq!(outage.look(None, true, start), Stage::Kept);
        assert_eq!(outage.look(Some(Lost::Broke), true, start), Stage::Kept);
    }
}
