//! The daemon schedules its own software checks. Only a press asks for a
//! fresh one; the Catalog's timer must never start a second software check.

use alfonso_core::wire::updates::{Feed, Report};

use super::catalog_reads;
use crate::{shown::Shown, state::App};

#[cfg(test)]
tests_in! { source: mod tests; }

fn eligible(s: &App) -> bool {
    Shown::peek(&s.data.updates).is_some()
        && s.windows.iter().next().is_some()
        && catalog_reads::updates_allowed(s)
}

fn current(s: &App) -> Option<u64> {
    if !eligible(s) {
        return None;
    }
    let epoch = Shown::peek(&s.live)
        .as_ref()?
        .consumer
        .get()?
        .current_epoch();
    let restored = s.data.sign_ins_transport_epoch;
    (epoch != 0 && restored.is_none_or(|seen| seen == epoch)).then_some(epoch)
}

/// A press belongs to the link that supplied the page. A late press cannot
/// queue a refresh for a computer that is still reconnecting.
pub(crate) fn check_again(s: &mut App) {
    if !eligible(s) {
        return;
    }
    catalog_reads::request(s, true, true);
    if let Some(epoch) = current(s)
        && let Some(live) = Shown::quiet(&mut s.live).as_mut()
        && let Some(feed) = &mut live.software
        && feed.epoch() == epoch
        && let Some(consumer) = live.consumer.get()
    {
        let wake = live.out.waker.clone();
        feed.request(live.runtime.handle(), consumer.clone(), move || wake());
    }
    s.wake_for_poll();
}

/// The live connection owns the feed, not the window that happens to poll
/// first. Discard its inbox before taking any report from a replacement.
pub(crate) fn poll(s: &mut App) -> bool {
    let changed = receive(s);
    catalog_reads::refresh_updates(s) || changed
}

fn receive(s: &mut App) -> bool {
    let epoch = current(s);
    let live = Shown::quiet(&mut s.live);
    let mut answered = false;
    let next = if let (Some(epoch), Some(live)) = (epoch, live.as_mut()) {
        if live
            .software
            .as_ref()
            .is_none_or(|feed| feed.epoch() != epoch)
        {
            live.software = None;
            let consumer = live.consumer.get().expect("current connection");
            let wake = live.out.waker.clone();
            live.software = Some(Feed::start(
                live.runtime.handle(),
                consumer.clone(),
                epoch,
                move || wake(),
            ));
        }
        let Some(next) = live.software.as_mut().and_then(Feed::take) else {
            return false;
        };
        answered = !matches!(next.0, Report::Opening);
        next
    } else {
        if let Some(live) = live.as_mut() {
            live.software = None;
        }
        Default::default()
    };
    let mut next = next;
    let held = Shown::peek(&s.data.software);
    // The watch ends now and then, and opens again with a whole report. Until
    // that one is here, the last report is still what is known.
    if let (Report::Snapshot(_), Report::Opening | Report::Unavailable) = (&held.0, &next.0) {
        next.0 = held.0.clone();
    }
    let before = crate::shown::write_stamp();
    if answered {
        Shown::apply(&mut s.data.updates, |source| {
            source
                .as_mut()
                .is_some_and(|source| source.software_answered())
        });
    }
    if *held == next {
        return crate::shown::write_stamp() != before;
    }
    *s.data.software = next;
    true
}
