//! The rules for following `persona.list_watch` on one connection, kept
//! apart from windows and tasks so they are tested without either.
//!
//! A watch sends the whole list in a snapshot frame, or only a digest in a
//! hint frame when the list is too long for one notice. A hint asks for one
//! `persona.list` read: while that read is out, further hints start none, and
//! one newer digest remembered from them leads to at most one follow-up read
//! once the first lands. A snapshot is newer than every hint before it, so it
//! lets go of any hint read still out.
//!
//! Only a list that differs from the one held is reported as changed
//! (`ListChange::changed`); an equal answer carries `changed: false` so the
//! caller writes nothing and rebuilds nothing. A module too old to offer the
//! watch (`unknown_method`) marks it unsupported until the next connection,
//! and ordinary page-open and post-write reads carry on meanwhile.

use crate::wire::artifacts::WatchHints;
use crate::wire::persona_authoring::private::PersonaList;

/// What one watch event (or a hint read's answer) did and what the caller
/// must do next. Plain data: applying it writes no window state by itself.
#[derive(Default)]
pub struct ListChange {
    /// The list to put in place where pages read it, when a current frame or
    /// hint read brought one. Lifecycle events carry none and keep the list.
    pub list: Option<PersonaList>,
    /// Whether that list differs from what pages showed before. The caller
    /// writes its visible cell only when this is true.
    pub changed: bool,
    /// A hint read that was out is no longer wanted (a snapshot stood in for
    /// it, or the watch went down or stopped): abort its task if still running.
    pub stop_hint_read: bool,
    /// The hint read to start now, by ticket number and the digest it answers.
    /// There is never another hint read out while this one runs.
    pub read: Option<(u64, String)>,
}

/// Bookkeeping of one app's following of `persona.list_watch` over one link.
/// Holds no editor text and no copy of the list pages show (those stay in the
/// app's held list, passed to each call for comparison).
#[derive(Default)]
pub struct ListWatch {
    /// Digest of the last watch snapshot or landed hint read applied. Cleared
    /// when an explicit read lands (whose digest the watch didn't give).
    digest: Option<String>,
    /// The module said it doesn't offer `persona.list_watch` on this link.
    unsupported: bool,
    hints: WatchHints,
    /// The ticket of the hint read out now, when one is.
    reading: Option<u64>,
    next_ticket: u64,
}

impl ListWatch {
    /// Whether the watch should run now: something in sight shows the private
    /// personas, the link is up, and the module on this link offers the watch.
    pub fn wants(&self, in_sight: bool, connected: bool) -> bool {
        in_sight && connected && !self.unsupported
    }

    /// Whether the module on this link answered that it doesn't offer the watch.
    pub fn unsupported(&self) -> bool {
        self.unsupported
    }

    /// Whether a hint read is out now.
    pub fn hint_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// The connection was lost, replaced or made again: the watch may be
    /// offered on the new link, and nothing learned from hints on the old one
    /// carries over.
    pub fn relink(&mut self) -> ListChange {
        let stop = self.reading.take().is_some();
        self.hints.superseded();
        self.digest = None;
        self.unsupported = false;
        ListChange {
            stop_hint_read: stop,
            ..ListChange::default()
        }
    }

    /// An explicit `persona.list` read landed in the app's held list: the list
    /// is no longer known by a watch digest.
    pub fn explicit_read(&mut self) {
        self.digest = None;
    }

    /// A snapshot frame brought the whole list `list` at watch digest `digest`.
    /// `current` is the list pages show now (before writing this one).
    pub fn snapshot(
        &mut self,
        list: PersonaList,
        digest: &str,
        current: Option<&PersonaList>,
    ) -> ListChange {
        let stop = self.reading.take().is_some();
        self.hints.superseded();
        self.digest = Some(digest.to_owned());
        let changed = current != Some(&list);
        ListChange {
            list: Some(list),
            changed,
            stop_hint_read: stop,
            read: None,
        }
    }

    /// A hint frame arrived with digest `digest`.
    pub fn hint(&mut self, digest: &str) -> ListChange {
        let held = self.digest.as_deref() == Some(digest);
        let next_ticket = &mut self.next_ticket;
        let ask = self
            .hints
            .hint(digest, held, || {
                *next_ticket += 1;
                *next_ticket
            })
            .map(|ask| (ask.ticket(), ask.digest().to_owned()));
        if let Some((ticket, _)) = &ask {
            self.reading = Some(*ticket);
        }
        ListChange {
            read: ask,
            ..ListChange::default()
        }
    }

    /// The hint read sent out under `ticket` (for hint digest `hint_digest`)
    /// answered with `result`. Dropped as stale if a snapshot or newer read
    /// already replaced it. A failed read keeps the held list and does not
    /// start another read by itself.
    pub fn hint_landed(
        &mut self,
        ticket: u64,
        hint_digest: &str,
        result: Result<PersonaList, String>,
        current: Option<&PersonaList>,
    ) -> ListChange {
        if self.reading != Some(ticket) {
            return ListChange::default();
        }
        let Some(newer) = self.hints.landed(Some(ticket), hint_digest) else {
            return ListChange::default();
        };
        self.reading = None;
        let Ok(list) = result else {
            self.digest = None;
            return ListChange::default();
        };
        self.digest = Some(hint_digest.to_owned());
        let changed = current != Some(&list);
        // Hints that came while this read was out ask once more for the newest
        // one, unless the list just landed already is it.
        let read = newer.and_then(|next| self.hint(&next).read);
        ListChange {
            list: Some(list),
            changed,
            stop_hint_read: false,
            read,
        }
    }

    /// The watch stream went down and will reopen after its pause. The held
    /// list stays; hint reads asked before the gap no longer back anything.
    pub fn watch_down(&mut self) -> ListChange {
        let stop = self.reading.take().is_some();
        self.hints.superseded();
        ListChange {
            stop_hint_read: stop,
            ..ListChange::default()
        }
    }

    /// The watch task ended altogether (it is no longer wanted). The held list
    /// and unsupported flag stay as they were.
    pub fn watch_stopped(&mut self) -> ListChange {
        self.watch_down()
    }

    /// The module answered that it doesn't offer `persona.list_watch`. No
    /// error goes on screen; ordinary reads keep the list current on this link.
    pub fn watch_unsupported(&mut self) -> ListChange {
        let change = self.watch_down();
        self.unsupported = true;
        self.digest = None;
        ListChange {
            list: None,
            changed: false,
            stop_hint_read: change.stop_hint_read,
            read: None,
        }
    }
}
