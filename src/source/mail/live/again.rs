//! Reads that were refused, asked again while somebody looks at the page.
//!
//! A refusal can end without a notice: a computer that started before its
//! network did has nothing new to tell once it's there. Without this, the
//! page would say that mail couldn't be read until the app starts again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alfonso_core::panes::details_dialog::mail::{Answer, Request, Source};
use alfonso_core::wire::ask_again::AskAgain;
use rune::{Tx, WakeKey};

use super::Offers;
use crate::state::{App, WindowId};

const WAKE: WakeKey = WakeKey::new(0x4d41_494c_4147_4149);
const FIRST: Duration = Duration::from_secs(5);
const MOST: Duration = Duration::from_secs(30);

/// One Fonso's assignments, or what one source says of its addresses.
type Key = (String, Option<Source>);

pub(super) struct Again {
    owed: AskAgain<Key, Instant>,
    /// Whose page each window shows. Opening it asks at once.
    looking: HashMap<WindowId, String>,
}

impl Default for Again {
    fn default() -> Self {
        Self {
            owed: AskAgain::pausing(FIRST, MOST),
            looking: HashMap::new(),
        }
    }
}

impl Again {
    pub(super) fn answered(&mut self, request: &Request, answer: &Answer, now: Instant) {
        let (key, failed) = match (request, answer) {
            (Request::Overview { agent }, Answer::Overview(read)) => {
                ((agent.clone(), None), read.is_err())
            }
            (Request::Addresses { agent, source }, Answer::Addresses(read)) => {
                ((agent.clone(), Some(*source)), read.is_err())
            }
            (Request::Addresses { agent, source }, Answer::AppleAddresses { .. }) => {
                ((agent.clone(), Some(*source)), false)
            }
            _ => return,
        };
        if failed {
            self.owed.failed(key, now);
        } else {
            self.owed.answered(&key);
        }
    }

    /// The refusals came over a connection that is gone.
    pub(super) fn all_at_once(&mut self) {
        self.owed = AskAgain::pausing(FIRST, MOST);
    }
}

/// Asks again for what the page in this window misses.
pub(super) fn poll(s: &mut App, offers: Offers, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let shown = crate::source::mail::result::shown(s, window).map(str::to_owned);
    let now = crate::gate::now(s);
    let mail = &mut s.data.mail;
    let windows = &s.windows;
    let looking = &mut mail.transport.again.looking;
    looking.retain(|id, _| windows.has(*id));
    let Some(agent) = shown else {
        looking.remove(&window);
        tx.cancel_wake(WAKE);
        return;
    };
    let opened = looking.insert(window, agent.clone()).as_ref() != Some(&agent);
    let mut wake: Option<Instant> = None;
    for source in [None, Some(Source::Gmail), Some(Source::AppleMail)] {
        if source.is_some_and(|source| !offers.gives(source)) {
            continue;
        }
        let key = (agent.clone(), source);
        let owed = &mut mail.transport.again.owed;
        if opened {
            owed.at_once(&key);
        }
        if owed.is_due(&key, now) {
            owed.begin(&key);
            match source {
                None => mail.overview(&agent),
                Some(source) => mail.addresses_from(&agent, source),
            }
        } else if let Some(ends) = owed.pause_ends(&key) {
            wake = Some(wake.map_or(ends, |first| first.min(ends)));
        }
    }
    match wake {
        Some(at) => tx.wake_after_key(WAKE, at.saturating_duration_since(now)),
        None => tx.cancel_wake(WAKE),
    }
}

/// What [`super::poll`] does for a page whose service refused its read, for
/// tests that have no service.
#[cfg(test)]
pub(crate) fn refuse(s: &mut App, agent: &str) {
    use alfonso_core::panes::details_dialog::mail::Refusal;

    let request = Request::Overview {
        agent: agent.into(),
    };
    let now = crate::gate::now(s);
    let flight = &mut s.data.mail.flight;
    flight.retain(|_, (call, _)| call.request != request);
    s.data
        .mail
        .transport
        .again
        .answered(&request, &Answer::Overview(Err(Refusal::Other)), now);
    s.data.mail.assignment_answer(agent, Err(Refusal::Other));
}

#[cfg(test)]
pub(crate) fn poll_ready(s: &mut App, tx: &mut Tx) {
    poll(s, super::Offers::ready(), tx);
}
