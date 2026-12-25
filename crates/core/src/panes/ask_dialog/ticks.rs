//! The ticks after the time on the person's own entries in an ask's thread,
//! which say how far their words have gone, the way a messaging app does:
//! one grey tick while they are on their way from this app, one green tick
//! once Prefrontal keeps them with the ask, and two green ticks once they
//! landed in the asking Alfonso's chat. Green means Prefrontal has them, so
//! the person sees their words were accepted before the Alfonso has them. A question Prefrontal turned away
//! shows none: it leaves the thread, and its words wait in the question's
//! field with why.

use crate::clock::Zone;
use crate::model::ThreadEntry;

/// How far the person's words in an ask's thread have gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ticks {
    /// One grey tick: the words left this app, and Prefrontal hasn't
    /// answered the send yet.
    Sending,
    /// One green tick: Prefrontal keeps the words with the ask (the entry is
    /// in the thread it served), and they are on their way into the asking
    /// Alfonso's chat.
    Sent,
    /// Two green ticks: the words landed in the asking Alfonso's chat at
    /// this time, in epoch milliseconds. The Alfonso reads them at its next
    /// step; nothing finer is known.
    Reached(i64),
}

/// What one green tick says.
pub const SENT: &str = "Sent";

impl Ticks {
    /// How many ticks show: one until the asking Alfonso's chat has the
    /// words, two after.
    pub fn count(self) -> usize {
        if matches!(self, Self::Reached(_)) {
            2
        } else {
            1
        }
    }

    /// Whether the ticks show green: Prefrontal has the words.
    pub fn green(self) -> bool {
        self != Self::Sending
    }

    /// What the pointer resting on the ticks shows, and what a screen reader
    /// says for them, for an ask whose Alfonso is called `name`: "Sending to
    /// Nova", "Sent", or "Reached Nova at 17:15", with the day before the
    /// time when that isn't today ([`crate::model::written_at`]).
    pub fn said(self, name: &str, now: i64, zone: Zone) -> String {
        match self {
            Self::Sending => format!("Sending to {name}"),
            Self::Sent => SENT.into(),
            Self::Reached(at) => match crate::model::written_at(at, now, zone) {
                when if when.is_empty() => format!("Reached {name}"),
                when => format!("Reached {name} at {when}"),
            },
        }
    }
}

/// How far the words of `entry`, an entry in an ask's thread, have gone:
/// none for the agent's, [`Ticks::Reached`] once Prefrontal says when the
/// Alfonso's chat had them, and [`Ticks::Sent`] until then. An entry is only
/// in the thread once Prefrontal has it, so [`Ticks::Sending`] is for the
/// question the dialog shows after the thread until then.
pub fn of(entry: &ThreadEntry) -> Option<Ticks> {
    super::is_mine(entry).then(|| entry.delivered_ms.map_or(Ticks::Sent, Ticks::Reached))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(who: &str, delivered_ms: Option<i64>) -> ThreadEntry {
        ThreadEntry {
            who: who.into(),
            text: "Is the lakeside path open?".into(),
            at_ms: 1_000,
            attachments: Vec::new(),
            delivered_ms,
        }
    }

    #[test]
    fn the_persons_entry_is_sent_until_prefrontal_says_when_the_alfonso_had_it() {
        assert_eq!(of(&entry("user", None)), Some(Ticks::Sent));
        assert_eq!(of(&entry("user", Some(2_000))), Some(Ticks::Reached(2_000)));
        // The agent's words carry no ticks, even with a time on them.
        assert_eq!(of(&entry("agent", None)), None);
        assert_eq!(of(&entry("agent", Some(2_000))), None);
    }

    #[test]
    fn one_grey_tick_on_the_way_then_one_green_then_two_green() {
        let shown = |ticks: Ticks| (ticks.count(), ticks.green());
        assert_eq!(shown(Ticks::Sending), (1, false));
        assert_eq!(shown(Ticks::Sent), (1, true));
        assert_eq!(shown(Ticks::Reached(0)), (2, true));
    }

    #[test]
    fn the_ticks_say_where_the_words_are_and_when_they_reached_the_alfonso() {
        let at = |d, h, min| {
            chrono::NaiveDate::from_ymd_opt(2026, 12, d)
                .unwrap()
                .and_hms_opt(h, min, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let now = at(4, 17, 20);
        let said = |ticks: Ticks| ticks.said("Nova", now, Zone::Utc);
        assert_eq!(said(Ticks::Sending), "Sending to Nova");
        assert_eq!(said(Ticks::Sent), "Sent");
        assert_eq!(said(Ticks::Reached(at(4, 17, 15))), "Reached Nova at 17:15");
        assert_eq!(
            said(Ticks::Reached(at(3, 23, 50))),
            "Reached Nova at 3 Dec 23:50"
        );
    }
}
