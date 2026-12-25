//! Two lines of Budgets that the Spending Tracker's clock decides: whether
//! paid work is stopped on this computer until it syncs with the others,
//! and the time of day the tracker's day resets.

use super::base::Base;
use super::settings;
use crate::clock::Zone;
use crate::wire::spend_limits::{Fleet, Sent, Stamp, Status, WhenUnreachable};

/// How long after its last sync this computer stops paid work with a limit,
/// under the saved choice to stop. It is not the five minutes after which
/// the Spending Tracker marks another computer's report as old.
pub const SYNC_CUTOFF_MS: i64 = 60_000;

/// The notice's strong lead before this computer's first sync.
pub const NOT_SYNCED: &str = "Not synced yet.";

/// The notice's lead once the last sync is a minute old or more.
pub const LAPSED: &str = "This computer hasn\u{2019}t synced for at least 60 seconds.";

/// A media allowance alone does not stop work on a missed sync.
pub const STOPPED_UNTIL_SYNC: &str = "Work covered by a regular spending limit stops until this \
    computer syncs. Media allowances alone use the last known totals.";

/// The whole notice when the time of the last sync isn't known.
pub const SYNC_UNKNOWN: &str = "Last sync unknown";

/// The notice about syncing, shown only while the status says paid work
/// stops when this computer can't sync.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    /// The status says this computer hasn't synced yet.
    NotYet,
    /// Its last sync is [`SYNC_CUTOFF_MS`] old or more.
    Lapsed,
    /// No time was sent, one couldn't be read, or it is in the future, which
    /// says neither that work is stopped nor that it isn't.
    Unknown,
}

impl Sync {
    /// The notice's lead, drawn strong.
    pub fn lead(self) -> &'static str {
        match self {
            Self::NotYet => NOT_SYNCED,
            Self::Lapsed => LAPSED,
            Self::Unknown => SYNC_UNKNOWN,
        }
    }

    /// What follows the lead, none when it stands alone.
    pub fn rest(self) -> Option<&'static str> {
        match self {
            Self::NotYet | Self::Lapsed => Some(STOPPED_UNTIL_SYNC),
            Self::Unknown => None,
        }
    }

    /// The whole notice, also read aloud.
    pub fn words(self) -> String {
        match self.rest() {
            Some(rest) => format!("{} {rest}", self.lead()),
            None => self.lead().to_owned(),
        }
    }
}

/// The sync notice for `now`, and when it next changes with the clock
/// alone. Only the status reply's saved choice and last sync speak to it:
/// a choice the person holds but hasn't saved never does. When the accepted
/// settings are read and their choice differs from the status reply's, a
/// change is on its way and nothing is claimed either way. Settings that
/// aren't read don't stop the status from speaking.
pub(super) fn sync(fleet: &Fleet, base: Base<'_>, now: i64) -> (Option<Sync>, Option<i64>) {
    if fleet.when_unreachable != Sent::Read(WhenUnreachable::Stop) {
        return (None, None);
    }
    if let Some(Some(word)) = base.word(settings::WHEN_UNREACHABLE)
        && word != "stop"
    {
        return (None, None);
    }
    match fleet.synced_at_ms {
        Stamp::Never => (Some(Sync::NotYet), None),
        // A bad timestamp proves neither a missed sync nor a future wake.
        Stamp::At(ms) if ms <= 0 || Zone::Utc.at(ms).is_none() => (Some(Sync::Unknown), None),
        // Once the clock reaches a future time, it reads as a sync just made.
        Stamp::At(ms) if ms > now => (Some(Sync::Unknown), Some(ms)),
        Stamp::At(ms) => {
            let lapses = ms.saturating_add(SYNC_CUTOFF_MS);
            if now >= lapses {
                (Some(Sync::Lapsed), None)
            } else {
                (None, Some(lapses))
            }
        }
        Stamp::Absent | Stamp::Unreadable => (Some(Sync::Unknown), None),
    }
}

/// When the Spending Tracker's day resets, in its own time zone, never the
/// viewer's: "Daily reset at 00:00 · UTC". A UTC tracker is said in UTC;
/// any other zone must match the viewer's time-zone identifier so the local
/// clock gives the correct offset at the reset. Omit the note if the zone
/// or the day's reset is unknown.
pub(super) fn reset_note(status: &Status, viewer_zone: &str) -> Option<String> {
    let tracker = status.time_zone.as_deref()?;
    let ms = status.overall.day.as_ref()?.resets_at_ms?;
    let zone = if tracker == "UTC" {
        Zone::Utc
    } else if tracker == viewer_zone {
        Zone::Local
    } else {
        return None;
    };
    zone.at(ms)?;
    Some(format!(
        "Daily reset at {} \u{b7} {tracker}",
        crate::model::clock(ms, zone)
    ))
}
