//! Runs one removal request on the connection the press saw. Reads follow
//! the operation id without holding a window or renewing a watch.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use alfonso_core::account_login::{Secret, account_page};
use alfonso_core::panes::computers::removal::flow::{
    Cancel, Confirm, Flow, Saved, Send, Step, Ticket,
};
use alfonso_core::wire::device_removal::{Failure, Method, Phase, Reply};
use rune::Tx;

use crate::dialog::one_holder::Held;
use crate::shown::Shown;
use crate::source::Data;
use crate::state::{App, WindowId};

#[derive(Default)]
pub(crate) struct Store {
    pub(crate) flows: BTreeMap<String, Flow>,
    pub(crate) seen_ends: BTreeSet<String>,
    pub(crate) keys: super::keys::Keys,
    pending: Vec<Event>,
    browser: BTreeMap<String, Browser>,
    loaded: bool,
    pub(crate) offered_on: Option<u64>,
}

struct Browser {
    id: String,
    window: WindowId,
    epoch: u64,
    page: Secret,
}

struct Event {
    target: String,
    id: String,
    ticket: Ticket,
    outcome: Result<Reply, Failure>,
    browser_in: Option<WindowId>,
}

pub(crate) fn offer(data: &mut Data, offered: Option<u64>) {
    Shown::apply(&mut data.device_removal, |store| {
        if store.offered_on == offered {
            return false;
        }
        store.offered_on = offered;
        true
    });
}

pub(super) fn epoch(s: &App) -> Option<u64> {
    if s.run().looks_only() || !s.data.link.is_connected() {
        return None;
    }
    let epoch = s.live.as_ref()?.consumer.get()?.current_epoch();
    (epoch > 0 && s.data.sign_ins_transport_epoch == Some(epoch)).then_some(epoch)
}

pub(super) fn allowed(s: &App, window: WindowId) -> bool {
    let window = s.windows.get(window);
    !s.run().looks_only() && window.on_screen && !window.gate.looks_only()
}

pub(crate) fn can_start(s: &App, window: WindowId, drawn_epoch: u64) -> bool {
    allowed(s, window)
        && epoch(s) == Some(drawn_epoch)
        && s.data.device_removal.offered_on == Some(drawn_epoch)
}

pub(crate) fn send_start(
    s: &mut App,
    window: WindowId,
    initial: Saved,
    method: Method,
    epoch: u64,
) -> bool {
    if !can_start(s, window, epoch) {
        return false;
    }
    let target = initial.target_fingerprint.clone();
    if s.data
        .device_removal
        .flows
        .get(&target)
        .is_some_and(Flow::unfinished)
    {
        return false;
    }
    let mut list = saved_except(s, &target);
    list.push(initial.clone());
    // No request is sent until this id can be recovered after a crash.
    if !s.save_device_removals(&list) {
        return false;
    }
    let Some(mut flow) = Flow::starting(initial, method) else {
        return false;
    };
    flow.connection(Some(epoch));
    let Some(send) = flow.start(epoch, true) else {
        return false;
    };
    s.data.device_removal.flows.insert(target.clone(), flow);
    dispatch(s, target, send, Some(window));
    true
}

pub(crate) fn retry(s: &mut App, target: &str, window: WindowId, drawn_epoch: u64) {
    if !can_start(s, window, drawn_epoch) {
        return;
    }
    let Some(flow) = Shown::quiet(&mut s.data.device_removal)
        .flows
        .get_mut(target)
    else {
        return;
    };
    let Some(send) = flow.start(drawn_epoch, true) else {
        return;
    };
    let _ = &mut *s.data.device_removal;
    dispatch(s, target.into(), send, Some(window));
}

pub(crate) fn send_confirm(s: &mut App, target: &str, window: WindowId, drawn: &Confirm) {
    if !can_start(s, window, drawn.epoch) {
        return;
    }
    let now = crate::state::now_ms();
    let Some(flow) = Shown::quiet(&mut s.data.device_removal)
        .flows
        .get_mut(target)
    else {
        return;
    };
    let Some(send) = flow.confirm(drawn, true, now) else {
        return;
    };
    let _ = &mut *s.data.device_removal;
    dispatch(s, target.into(), send, None);
}

pub(crate) fn send_cancel(s: &mut App, target: &str, window: WindowId, drawn: &Cancel) {
    if !allowed(s, window) || epoch(s) != Some(drawn.epoch) {
        return;
    }
    let Some(flow) = Shown::quiet(&mut s.data.device_removal)
        .flows
        .get_mut(target)
    else {
        return;
    };
    let Some(send) = flow.cancel(drawn) else {
        return;
    };
    let _ = &mut *s.data.device_removal;
    dispatch(s, target.into(), send, None);
}

fn dispatch(s: &mut App, target: String, send: Send, browser_in: Option<WindowId>) {
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let Some(flow) = Shown::peek(&s.data.device_removal).flows.get(&target) else {
        return;
    };
    let id = flow.saved.id.clone();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let outcome = send.call.send(&consumer, send.ticket.epoch).await;
        let event = Event {
            target,
            id,
            ticket: send.ticket,
            outcome,
            browser_in,
        };
        out.change(move |data| Shown::quiet(&mut data.device_removal).pending.push(event));
    });
}

pub(super) fn saved_except(s: &App, target: &str) -> Vec<Saved> {
    Shown::peek(&s.data.device_removal)
        .flows
        .iter()
        .filter(|(key, flow)| key.as_str() != target && flow.keep())
        .map(|(_, flow)| flow.saved.clone())
        .collect()
}

pub(crate) fn forget(s: &mut App, target: &str) {
    if !Shown::peek(&s.data.device_removal)
        .flows
        .contains_key(target)
    {
        return;
    }
    let list = saved_except(s, target);
    if s.save_device_removals(&list) {
        s.data.device_removal.flows.remove(target);
        s.data.device_removal.seen_ends.remove(target);
    }
}

fn effect(s: &mut App, event: Event, now: Instant) -> bool {
    let mut changed = false;
    let mut saved = false;
    let mut reread = false;
    let now_ms = crate::state::now_ms();
    Shown::apply(&mut s.data.device_removal, |store| {
        let Some(flow) = store
            .flows
            .get_mut(&event.target)
            .filter(|flow| flow.saved.id == event.id)
        else {
            return false;
        };
        let before = (
            flow.step.clone(),
            flow.review_changed,
            flow.browser_failed,
            flow.confirm_drawn(true, now_ms),
            flow.cancel_drawn(),
        );
        let original = flow.saved.clone();
        let kept = flow.keep();
        let applied = flow.apply(event.ticket, event.outcome, now, now_ms);
        changed = before
            != (
                flow.step.clone(),
                flow.review_changed,
                flow.browser_failed,
                flow.confirm_drawn(true, now_ms),
                flow.cancel_drawn(),
            );
        saved = original != flow.saved || kept != flow.keep();
        reread = applied.reread_devices;
        if let (Some(page), Some(window)) = (applied.browser, event.browser_in) {
            store.browser.insert(
                event.target.clone(),
                Browser {
                    id: flow.saved.id.clone(),
                    window,
                    epoch: event.ticket.epoch,
                    page,
                },
            );
        }
        if original.id != flow.saved.id {
            let id = flow.saved.id.clone();
            super::keys::adopted(store, &event.target, &original.id, &id);
        }
        changed || saved
    });
    if saved {
        let list = saved_except(s, "");
        s.save_device_removals(&list);
    }
    if reread {
        Shown::quiet(&mut s.data.computers).ask_now();
        reread_inventory(s, event.ticket.epoch);
    }
    changed || saved
}

fn reread_inventory(s: &App, epoch: u64) {
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let before = s.data.computers.inventory.clone();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        use alfonso_core::wire::computers::{DeviceEvent, introductions};
        if let Some(inventory) = introductions::read(&consumer, epoch).await {
            out.change(move |data| {
                if data.sign_ins_transport_epoch == Some(epoch)
                    && data.computers.inventory == before
                {
                    data.apply_computer_devices(DeviceEvent::Snapshot(inventory));
                }
            });
        }
    });
}

fn shows_browser(flow: &Flow, id: &str) -> bool {
    flow.saved.id == id
        && matches!(
            flow.step,
            Step::State {
                phase: Phase::Browser {
                    browser: alfonso_core::wire::device_removal::Browser::Waiting { .. },
                    ..
                },
                ..
            }
        )
}

fn browser_failed(s: &mut App, target: &str, id: &str) {
    Shown::apply(&mut s.data.device_removal, |store| {
        let Some(flow) = store
            .flows
            .get_mut(target)
            .filter(|flow| shows_browser(flow, id))
        else {
            return false;
        };
        if flow.browser_failed {
            return false;
        }
        flow.browser_failed = true;
        true
    });
}

fn open_browser(s: &mut App, tx: &mut Tx, window: WindowId, current: Option<u64>) {
    let targets: Vec<_> = Shown::peek(&s.data.device_removal)
        .browser
        .iter()
        .filter(|(_, pending)| pending.window == window || !s.windows.has(pending.window))
        .map(|(target, _)| target.clone())
        .collect();
    for target in targets {
        let Some(Browser {
            id,
            epoch,
            page,
            window: owner,
        }) = Shown::quiet(&mut s.data.device_removal)
            .browser
            .remove(&target)
        else {
            continue;
        };
        if current != Some(epoch)
            || !s
                .data
                .device_removal
                .flows
                .get(&target)
                .is_some_and(|flow| shows_browser(flow, &id))
        {
            continue;
        }
        if owner != window || !allowed(s, window) {
            browser_failed(s, &target, &id);
            continue;
        }
        launch_browser(s, tx, &target, &id, &page);
    }
}

fn launch_browser(s: &mut App, tx: &mut Tx, target: &str, id: &str, page: &Secret) {
    let Some(url) = account_page(page) else {
        browser_failed(s, target, id);
        return;
    };
    let (to, operation) = (target.to_owned(), id.to_owned());
    let started = tx.open_url_redacted_then(url, move |s: &mut App, result, _| {
        if result.is_err() {
            browser_failed(s, &to, &operation);
        }
    });
    if started.is_err() {
        browser_failed(s, target, id);
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.run().looks_only() {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let visible: Vec<_> = s
        .windows
        .ids()
        .into_iter()
        .filter(|&window| allowed(s, window))
        .collect();
    if visible.is_empty() {
        return false;
    }
    if !Shown::peek(&s.data.device_removal).loaded {
        let saved = s.kept_device_removals();
        let lists = super::keys::restore(s);
        Shown::apply(&mut s.data.device_removal, move |store| {
            store.loaded = true;
            store.keys.lists = lists;
            for record in saved {
                if let Some(flow) = Flow::restore(record) {
                    store
                        .flows
                        .entry(flow.saved.target_fingerprint.clone())
                        .or_insert(flow);
                }
            }
            !store.flows.is_empty() || !store.keys.lists.is_empty()
        });
    }
    let current = epoch(s);
    let now = crate::gate::now(s);
    let now_ms = s.model.now;
    Shown::apply(&mut s.data.device_removal, |store| {
        let mut changed = false;
        for flow in store.flows.values_mut() {
            let before = (
                flow.step.clone(),
                flow.confirm_drawn(true, now_ms),
                flow.cancel_drawn(),
            );
            flow.connection(current);
            changed |= before
                != (
                    flow.step.clone(),
                    flow.confirm_drawn(true, now_ms),
                    flow.cancel_drawn(),
                );
        }
        changed
    });
    let pending = std::mem::take(&mut Shown::quiet(&mut s.data.device_removal).pending);
    let mut changed = false;
    for event in pending {
        changed |= effect(s, event, now);
    }
    changed |= super::keys::poll(s, current);
    open_browser(s, tx, window, current);
    let dialogs: BTreeMap<_, _> = s
        .data
        .device_removal
        .flows
        .keys()
        .map(|target| {
            (
                target.clone(),
                visible
                    .iter()
                    .any(|&window| s.window_holds(&Held::AccountRemoval(target.clone()), window)),
            )
        })
        .collect();
    let mut sends = Vec::new();
    let mut wake = None;
    for (target, flow) in &mut Shown::quiet(&mut s.data.device_removal).flows {
        let dialog = dialogs.get(target).copied().unwrap_or(false);
        if let Some(send) = flow.read(true, dialog, now) {
            sends.push((target.clone(), send));
        }
        if let Some(due) = flow.next_read(true, dialog, now) {
            wake = Some(wake.map_or(due, |held: Instant| held.min(due)));
        }
    }
    if allowed(s, window)
        && let Some(wake) = wake
    {
        tx.wake_at(tx.clock() + wake.saturating_duration_since(now).as_secs_f64());
    }
    for (target, send) in sends {
        dispatch(s, target, send, None);
    }
    changed
}

#[cfg(test)]
tests_in! { source: mod tests {
    use super::*;
    use alfonso_core::panes::computers::removal::flow::words;
    use alfonso_core::wire::device_removal::{Browser, Entries, Kind, Scope};

    #[test]
    fn removal_refused_browser_hides_the_address_and_saves_nothing() {
        let mut rt = crate::screen_tests::window_of((800., 600.));
        rt.update(|s, tx| {
            let saved = Saved {
                id: "00000000000000000000000000000001".into(),
                target_fingerprint: "80000000000000000000000000000001".into(),
                name: "Laptop".into(),
                kind: Kind::Computer,
                check_id: None,
                ended: false,
            };
            let mut flow = Flow::restore(saved.clone()).unwrap();
            flow.step = Step::State {
                phase: Phase::Browser {
                    expires_at_ms: s.model.now + 60_000,
                    browser: Browser::Waiting { comparison_phrase: Secret::new("blue tree") },
                    preview: Entries { scope: Scope::Account, entries: Vec::new(), last_approver_warning: false },
                },
                update_required: false,
            };
            let target = &saved.target_fingerprint;
            s.data.device_removal.flows.insert(target.clone(), flow);
            // The account host is accepted, but the browser opener refuses a space in the address.
            let address = Secret::new("https://account.cortexkit.io/invented private-browser-token");
            assert!(account_page(&address).is_some());
            launch_browser(s, tx, target, &saved.id, &address);
            let flow = &s.data.device_removal.flows[target];
            let page = words::page(flow, s.zone()).unwrap();
            assert!(page.lines.iter().any(|line| matches!(line, words::Line::Text(words) if words == "Your browser couldn’t be opened.")));
            assert_eq!(flow.saved, saved);
            assert!(!format!("{:?} {address:?}", flow.step).contains("private-browser-token"));
        });
        assert!(rt.take_url_requests().is_empty());
    }
} }
