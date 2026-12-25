//! What one open permission review holds for proving its card: one visit at
//! a time, and the two ways a still-open review may form a visit after it
//! opened without reopening.
//!
//! - A review of this computer's own card opened before the inventory named
//!   this computer could form no visit. It forms its first one once the
//!   fingerprint arrives, while the connection it opened on still stands.
//! - A failure of the filing list retires the card's evidence. A review
//!   that finds a failure recorded since it last looked, and the identical
//!   card delivered again by an ordinary read after it, forms one new visit
//!   on the route its earlier visit was formed on. It finds the failure by
//!   the list's failure number, so a failure read away before the review
//!   looked again still counts, as does one that came while the review was
//!   covered or its window hidden: the review looks again once it can read.
//!   Like any new visit, the new one lists once and reads registration only
//!   if no proof is left.
//!
//! Nothing else brings a spent or retired visit back: a lost connection with
//! no read after it, a list that did not confirm the card or a changed card
//! still wait for the person to open the review again.

use std::sync::{Arc, Weak};

use subc_client_rs::SubcConsumer;

use super::super::grant::StatusDemand;
use super::{Data, Visit, local_computer};
use crate::shown::Shown;
use crate::source::reach::WritePlace;
use crate::state::App;

pub(crate) struct Visits {
    visit: Option<Visit>,
    /// This computer's connection as the review opened on it, while the
    /// review waits for the inventory to name this computer.
    unformed: Option<Connection>,
    /// The filing list as the review last looked at it while it could read.
    /// Kept unchanged while the list shows a failure, and taken up anew
    /// when a new visit is formed for a failure, so each failure forms at
    /// most one.
    seen: Seen,
    /// The card stopped being the one the review opened on, or its filing
    /// changed: no visit is formed again.
    ended: bool,
    /// The version of the approvals at which the review last found its
    /// card unchanged.
    pub(crate) list_version: u64,
    /// The opening of the review these visits belong to.
    serial: u64,
    /// The number of the last read owed to this review after its own setup
    /// ended ([`Reread`]) that it has dealt with, so each is taken once.
    ///
    /// [`Reread`]: super::super::owner::grant_setup::Reread
    reread: u64,
}

/// The filing list's last failure and the card's last ordinary delivery.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Seen {
    /// The list's failure number ([`alfonso_core::wire::consent::Approvals::grant_list_failure`]).
    failure: u64,
    /// The observation number of the last ordinary read or watch delivery
    /// that carried the card.
    delivered: Option<u64>,
}

impl Seen {
    fn of(data: &Data, id: &str) -> Self {
        let approvals = &data.approvals;
        Self {
            failure: approvals.grant_list_failure(approvals.computer_of(id)),
            delivered: approvals.observed.get(id).copied(),
        }
    }
}

/// This computer's connection, by the consumer the window's live connection
/// holds and the epoch last reported for it.
struct Connection {
    consumer: Weak<SubcConsumer>,
    reported: u64,
}

impl Connection {
    /// The connection a review of this computer's own card at `id` opened
    /// on, when only this computer's fingerprint kept it from forming a
    /// visit.
    fn awaiting_fingerprint(s: &App, id: &str, place: &WritePlace) -> Option<Self> {
        let data = &s.data;
        if data.approvals.computer_of(id).is_some()
            || !matches!(place, WritePlace::Here)
            || local_computer(data).is_some()
        {
            return None;
        }
        let consumer = s.live.as_ref()?.consumer.get()?;
        let reported = data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0)?;
        (consumer.current_epoch() == reported).then(|| Self {
            consumer: Arc::downgrade(consumer),
            reported,
        })
    }

    fn stands(&self, s: &App) -> bool {
        s.live
            .as_ref()
            .and_then(|live| live.consumer.get())
            .is_some_and(|now| {
                Weak::ptr_eq(&self.consumer, &Arc::downgrade(now))
                    && now.current_epoch() == self.reported
            })
            && s.data.sign_ins_transport_epoch == Some(self.reported)
    }
}

impl Visits {
    /// What a review of the card at `id` answered at `place`, opened as
    /// `serial`, holds as it opens; none if it can never prove its card.
    pub(crate) fn opened(s: &App, id: &str, serial: u64, place: &WritePlace) -> Option<Self> {
        let visit = Visit::new(s, id, place);
        let unformed = match visit {
            Some(_) => None,
            None => Connection::awaiting_fingerprint(s, id, place),
        };
        (visit.is_some() || unformed.is_some()).then(|| Self {
            visit,
            unformed,
            seen: Seen::of(&s.data, id),
            ended: false,
            list_version: Shown::version(&s.data.approvals),
            serial,
            reread: 0,
        })
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// The card is no longer the one the review opened on.
    pub(crate) fn end(&mut self) {
        self.ended = true;
        self.unformed = None;
        if let Some(visit) = &mut self.visit {
            visit.finish();
        }
    }

    /// The visit that may still read for the review, after forming one if
    /// the review may now. The caller has checked that the dialog still
    /// shows the card listed under `id`, filed where it opened;
    /// `identical` checks the whole served card against the one the review
    /// opened on.
    pub(crate) fn current(
        &mut self,
        s: &App,
        id: &str,
        place: &WritePlace,
        identical: impl Fn() -> bool,
    ) -> Option<&mut Visit> {
        let data = &s.data;
        let now = Seen::of(data, id);
        match &mut self.visit {
            None => {
                let connection = self.unformed.as_ref()?;
                if !connection.stands(s) {
                    self.unformed = None;
                    return None;
                }
                if identical() {
                    self.visit = Visit::new(s, id, place);
                    if self.visit.is_some() {
                        self.unformed = None;
                        self.seen = now;
                    }
                }
            }
            // A failing list keeps what the review saw before the failure.
            Some(_) if list_failed(data, data.approvals.computer_of(id)) => {}
            Some(_) if now.failure == self.seen.failure => self.seen = now,
            // A failure with no ordinary read of the card after it, such as
            // a lost connection, waits for one.
            Some(_) if now.delivered == self.seen.delivered => {}
            Some(visit) => {
                self.seen = now;
                // The failure retired the card's evidence, which ends a
                // visit formed before it. One formed after the failure is
                // still current and lists by itself.
                if (visit.done() || !visit.current(data, id))
                    && visit.route_unchanged(data, id)
                    && identical()
                    && let Some(fresh) = Visit::new(s, id, place)
                {
                    *visit = fresh;
                }
            }
        }
        self.reread(s, id, place, &identical);
        self.visit.as_mut().filter(|visit| !visit.done())
    }

    /// Takes the newest read owed to this review after a setup it started
    /// ended with the route's status proof used up ([`Reread`]). While the
    /// review's setup still waits to know whether a read is due, it waits
    /// too. Then it is taken once: a review whose proof is back, or whose
    /// visit is still under way and reads by itself, needs no more. A spent
    /// visit is formed anew to read once only if nothing has changed since
    /// it was formed: the same card, filed the same way, on the same route,
    /// pairing and account key, with no failing list. A visit that ended
    /// stays ended.
    ///
    /// [`Reread`]: super::super::owner::grant_setup::Reread
    fn reread(&mut self, s: &App, id: &str, place: &WritePlace, identical: &impl Fn() -> bool) {
        let data = &s.data;
        let keys = &data.approval_keys;
        let Some(visit) = &mut self.visit else {
            return;
        };
        let Some(owed) = keys
            .owed_reread(self.serial, id)
            .filter(|owed| owed.number > self.reread)
        else {
            return;
        };
        if s.windows.find(owed.window).is_none() {
            return;
        }
        let demand =
            keys.grant
                .registration_status_demand(s.windows.number(owed.window), self.serial, id);
        if matches!(demand, StatusDemand::Wait) {
            return;
        }
        self.reread = owed.number;
        if matches!(demand, StatusDemand::Done) || !visit.done() {
            return;
        }
        let computer = data.approvals.computer_of(id);
        if owed.place == *place
            && visit.formed_on(owed)
            && visit.filing_unchanged(data, id)
            && !list_failed(data, computer)
            && visit.route_unchanged(data, id)
            && identical()
            && let Some(fresh) = Visit::new(s, id, place)
        {
            *visit = fresh;
        }
    }
}

/// Whether the last word on the list `computer` holds (this computer's own
/// for none) is that its watch or read failed.
fn list_failed(data: &Data, computer: Option<&str>) -> bool {
    let approvals = &data.approvals;
    match computer {
        None => approvals.failed.is_some(),
        Some(computer) => approvals
            .listed_on(computer)
            .is_some_and(|list| list.failed.is_some()),
    }
}
