//! Runs the two inventory reads. The opaque check id is consumed before
//! reading the checklist, so a restart never repeats a list lookup.

use std::collections::BTreeMap;

use alfonso_core::panes::computers::removal::flow::checklist::{Checklist, Row};
use alfonso_core::wire::device_removal::{
    Phase,
    copies::{self, Check, List},
};

use crate::shown::Shown;
use crate::state::{App, WindowId};

use super::live::{allowed, epoch, saved_except};

#[derive(Default)]
pub(crate) struct Keys {
    offered_on: Option<u64>,
    opened: u64,
    checks: BTreeMap<String, Checked>,
    pub(crate) lists: Vec<Checklist>,
    pending: Vec<Event>,
}

struct Checked {
    opening: u64,
    epoch: u64,
    owner: Option<String>,
    check: Option<(String, i64)>,
}

enum Event {
    Checked {
        target: String,
        opening: u64,
        epoch: u64,
        outcome: Result<Check, copies::Failure>,
    },
    Listed {
        removal: String,
        target: String,
        device: String,
        epoch: u64,
        outcome: Result<List, copies::Failure>,
    },
}

pub(crate) fn vault_offer(s: &mut crate::source::Data, offered: Option<u64>) {
    Shown::apply(&mut s.device_removal, |store| {
        if store.keys.offered_on == offered {
            return false;
        }
        store.keys.offered_on = offered;
        true
    });
}

pub(crate) fn check_on_open(s: &mut App, window: WindowId, target: &str) {
    let Some(epoch) =
        epoch(s).filter(|epoch| s.data.device_removal.keys.offered_on == Some(*epoch))
    else {
        return;
    };
    if !allowed(s, window) {
        return;
    }
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let keys = &mut Shown::quiet(&mut s.data.device_removal).keys;
    keys.opened += 1;
    let opening = keys.opened;
    let target = target.to_owned();
    keys.checks.insert(
        target.clone(),
        Checked {
            opening,
            epoch,
            owner: None,
            check: None,
        },
    );
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let outcome = copies::check(&consumer, epoch, &target).await;
        out.change(move |data| {
            Shown::quiet(&mut data.device_removal)
                .keys
                .pending
                .push(Event::Checked {
                    target,
                    opening,
                    epoch,
                    outcome,
                })
        });
    });
}

pub(crate) fn check_id(s: &App, target: &str) -> Option<String> {
    let (id, expires_at_ms) = s
        .data
        .device_removal
        .keys
        .checks
        .get(target)?
        .check
        .as_ref()?;
    (*expires_at_ms > s.model.now).then(|| id.clone())
}

pub(crate) fn associate(s: &mut App, target: &str) {
    let store = Shown::quiet(&mut s.data.device_removal);
    if let Some(check) = store.keys.checks.get_mut(target) {
        check.owner = store.flows.get(target).map(|flow| flow.saved.id.clone());
    }
}

pub(super) fn adopted(store: &mut super::live::Store, target: &str, old: &str, new: &str) {
    if let Some(check) = store.keys.checks.get_mut(target)
        && check.owner.as_deref() == Some(old)
    {
        check.owner = Some(new.to_owned());
    }
}

pub(super) fn restore(s: &App) -> Vec<Checklist> {
    s.kept_removal_checklists()
}

pub(super) fn poll(s: &mut App, current: Option<u64>) -> bool {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.device_removal).keys.pending);
    let mut changed = false;
    for event in events {
        match event {
            Event::Checked {
                target,
                opening,
                epoch,
                outcome,
            } => {
                if current != Some(epoch) {
                    continue;
                }
                let store = Shown::quiet(&mut s.data.device_removal);
                let Some(check) = store
                    .keys
                    .checks
                    .get_mut(&target)
                    .filter(|check| check.opening == opening && check.epoch == epoch)
                else {
                    continue;
                };
                if let Ok(Check::Taken {
                    check_id,
                    expires_at_ms,
                }) = outcome
                {
                    check.check = Some((check_id.clone(), expires_at_ms));
                    let mut persist = false;
                    if let Some(flow) = store
                        .flows
                        .get_mut(&target)
                        .filter(|flow| check.owner.as_ref() == Some(&flow.saved.id))
                    {
                        flow.saved.check_id = Some(check_id);
                        persist = flow.keep();
                    }
                    let _ = &mut *s.data.device_removal;
                    if persist {
                        s.save_device_removals(&saved_except(s, ""));
                    }
                    changed = true;
                }
            }
            Event::Listed {
                removal,
                target,
                device,
                epoch,
                outcome,
            } => {
                let store = Shown::quiet(&mut s.data.device_removal);
                if current != Some(epoch) {
                    continue;
                }
                if let Ok(list) = outcome
                    && let Some(checklist) = Checklist::received(removal, target, device, list)
                {
                    let mut next = store.keys.lists.clone();
                    next.push(checklist);
                    if s.save_removal_file(
                        alfonso_core::panes::computers::removal::flow::checklist::FILE,
                        &next,
                    ) {
                        s.data.device_removal.keys.lists = next;
                        changed = true;
                    }
                }
            }
        }
    }
    let Some(epoch) = current.filter(|epoch| s.data.device_removal.keys.offered_on == Some(*epoch))
    else {
        return changed;
    };
    let wanted: Vec<_> = s
        .data
        .device_removal
        .flows
        .iter()
        .filter_map(|(target, flow)| {
            if !matches!(
                flow.step,
                alfonso_core::panes::computers::removal::flow::Step::State {
                    phase: Phase::Removed { .. } | Phase::Retiring { .. },
                    ..
                }
            ) {
                return None;
            }
            Some((
                target.clone(),
                flow.saved.id.clone(),
                flow.saved.name.clone(),
                flow.saved.check_id.clone()?,
            ))
        })
        .collect();
    for (target, removal, device, id) in wanted {
        let store = Shown::quiet(&mut s.data.device_removal);
        if let Some(flow) = store.flows.get_mut(&target) {
            flow.saved.check_id = None;
        }
        if !s.save_device_removals(&saved_except(s, "")) {
            continue;
        }
        let Some(live) = s.live.as_ref() else {
            continue;
        };
        let Some(consumer) = live.consumer.get().cloned() else {
            continue;
        };
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let outcome = copies::list(&consumer, epoch, &id).await;
            out.change(move |data| {
                Shown::quiet(&mut data.device_removal)
                    .keys
                    .pending
                    .push(Event::Listed {
                        removal,
                        target,
                        device,
                        epoch,
                        outcome,
                    })
            });
        });
    }
    changed
}

pub(crate) fn tick(s: &mut App, id: &str, at: usize, drawn: &Row) {
    let mut next = s.data.device_removal.keys.lists.clone();
    let Some(row) = next
        .iter_mut()
        .find(|list| list.removal == id)
        .and_then(|list| list.rows.get_mut(at))
    else {
        return;
    };
    if row != drawn {
        return;
    }
    row.done = !row.done;
    store(s, next);
}

pub(crate) fn delete(s: &mut App, id: &str) -> bool {
    let mut next = s.data.device_removal.keys.lists.clone();
    next.retain(|list| list.removal != id);
    store(s, next)
}

fn store(s: &mut App, next: Vec<Checklist>) -> bool {
    if !s.save_removal_file(
        alfonso_core::panes::computers::removal::flow::checklist::FILE,
        &next,
    ) {
        return false;
    }
    s.data.device_removal.keys.lists = next;
    true
}
