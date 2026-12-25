//! What it means when a computer doesn't know a review.
//!
//! A Fonso's reviews move with it. The computer it left then answers a read
//! or a round of one with the same `review_not_found` as one where the
//! review never was. So that answer alone never says that a review is gone:
//! the app first asks where the Fonso lives now ([`Places::refresh`]), and
//! only the computer it lives on has the last word.
//!
//! The app makes the reads and holds what waits for them; this file only
//! decides.
//!
//! [`Places::refresh`]: super::places::Places::refresh

use super::places::LookedUp;
use crate::model::Place;

/// Where a Fonso lives, as far as asking for it again has shown. A computer
/// is a paired one by its fingerprint, or none for this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    Computer(Option<String>),
    /// On a computer this one isn't paired with, which the app can't ask, or
    /// in an archive, on no computer.
    OutOfReach,
    /// The question had no certain answer: the read failed, the place isn't
    /// confirmed, or the Fonso is on its way between two computers.
    Unknown,
}

impl Home {
    /// From the Fonso's `place`, the paired computer `holder` it names, and
    /// how asking for it again went. None while that is still asked.
    pub fn of(place: Option<&Place>, holder: Option<String>, looked_up: LookedUp) -> Option<Self> {
        match looked_up {
            LookedUp::Asking => return None,
            LookedUp::Unanswered => return Some(Self::Unknown),
            LookedUp::Answered => {}
        }
        Some(match place {
            Some(place) if place.stale || place.moving.is_some() => Self::Unknown,
            Some(place) if place.status == "held_elsewhere" => match holder {
                Some(holder) => Self::Computer(Some(holder)),
                None => Self::OutOfReach,
            },
            Some(place) if place.is_archived() => Self::OutOfReach,
            // One that no computer claims lives on this one.
            _ => Self::Computer(None),
        })
    }
}

/// What a computer's answer that it knows no such review means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unlisted {
    /// The Fonso lives there, so the review is gone.
    Gone,
    /// The Fonso lives on this other computer, which may know it.
    Moved(Option<String>),
    /// It may be on a computer the app can't name or ask now.
    MaybeMoved,
}

/// What it means that the computer `asked` doesn't know a review whose Fonso
/// lives at `home`.
pub fn unlisted(asked: Option<&str>, home: &Home) -> Unlisted {
    match home {
        Home::Computer(computer) if computer.as_deref() == asked => Unlisted::Gone,
        Home::Computer(computer) => Unlisted::Moved(computer.clone()),
        Home::OutOfReach | Home::Unknown => Unlisted::MaybeMoved,
    }
}

/// Said in place of a review that may be on another computer and can't be
/// read there now.
pub const ELSEWHERE: &str =
    "This review may be on another computer now. It can\u{2019}t be read right now.";

#[cfg(test)]
mod tests;
