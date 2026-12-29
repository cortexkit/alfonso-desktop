//! Access reads belong to the open device row. Writes belong to the press that sent them.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, atomic::AtomicI64},
};

use alfonso_core::{
    panes::computers::device_access::Editor,
    wire::{
        SnapshotEvent,
        device_access::{self as wire, Failure, Write},
    },
};
use tokio::{sync::mpsc, task::JoinHandle};

use super::{Data, Live};
use crate::{shown::Shown, state::App};

#[derive(Default)]
pub(super) struct Driver {
    watches: HashMap<String, Follow>,
}

struct Follow {
    alive: Arc<()>,
    watch: JoinHandle<()>,
    preview: Option<u64>,
    refresh: Option<u64>,
}

impl Drop for Follow {
    fn drop(&mut self) {
        self.watch.abort();
    }
}

pub(crate) fn edit(data: &mut Data, fingerprint: &str, change: impl FnOnce(&mut Editor)) {
    Shown::apply(&mut data.device_access, |editors| {
        let current = editors.get(fingerprint);
        let mut next = current.cloned().unwrap_or_default();
        change(&mut next);
        if current == Some(&next) || current.is_none() && next == Editor::default() {
            false
        } else {
            editors.insert(fingerprint.into(), next);
            true
        }
    });
}

/// Once this computer can ask who is there, the refusals that said it
/// couldn't go. The choices stay, and nothing is saved by itself.
pub(crate) fn drop_cannot_ask(data: &mut Data) {
    Shown::apply(&mut data.device_access, |editors| {
        let mut dropped = false;
        for editor in editors.values_mut() {
            dropped |= editor.drop_cannot_ask();
        }
        dropped
    });
}

impl Live {
    pub(crate) fn follow_device_access(&mut self, data: &mut Data, wanted: &HashSet<String>) {
        self.device_access
            .watches
            .retain(|fingerprint, _| wanted.contains(fingerprint));
        let Some(consumer) = self.consumer.get().cloned() else {
            return;
        };
        for fingerprint in wanted {
            let follow = self
                .device_access
                .watches
                .entry(fingerprint.clone())
                .or_insert_with(|| {
                    let (events, mut incoming) = mpsc::unbounded_channel();
                    let consumer = consumer.clone();
                    let out = self.out.clone();
                    let alive = Arc::new(());
                    let fence = Arc::downgrade(&alive);
                    let fingerprint = fingerprint.clone();
                    let watch = self.runtime.spawn(async move {
                        // Dropping the row aborts the subscription rather than waiting on an idle timeout.
                        let subscription = wire::watch(
                            consumer,
                            &fingerprint,
                            Arc::new(AtomicI64::new(i64::MAX)),
                            events,
                        );
                        tokio::pin!(subscription);
                        loop {
                            let event = tokio::select! {
                                () = &mut subscription => break,
                                event = incoming.recv() => event,
                            };
                            let Some(event) = event else {
                                break;
                            };
                            let fingerprint = fingerprint.clone();
                            let fence = fence.clone();
                            if !out.change(move |data| {
                                if fence.upgrade().is_none() {
                                    return;
                                }
                                match event {
                                    SnapshotEvent::Notice(access, _)
                                        if access.fingerprint == fingerprint =>
                                    {
                                        edit(data, &fingerprint, |editor| editor.report(access))
                                    }
                                    SnapshotEvent::Notice(_, _) | SnapshotEvent::Down(Some(_)) => {
                                        edit(data, &fingerprint, Editor::failed_read)
                                    }
                                    _ => {}
                                }
                            }) {
                                break;
                            }
                        }
                    });
                    Follow {
                        alive,
                        watch,
                        preview: None,
                        refresh: None,
                    }
                });
            let Some(editor) = Shown::peek(&data.device_access).get(fingerprint) else {
                continue;
            };
            let refresh = editor.refresh();
            if refresh != follow.refresh {
                follow.refresh = refresh;
                if let Some(version) = refresh {
                    let out = self.out.clone();
                    let consumer = consumer.clone();
                    let fingerprint = fingerprint.clone();
                    let fence = Arc::downgrade(&follow.alive);
                    self.runtime.spawn(async move {
                        let result = wire::read(&consumer, &fingerprint).await.and_then(|body| {
                            if body.fingerprint == fingerprint {
                                Ok(body)
                            } else {
                                Err(Failure::Unknown)
                            }
                        });
                        out.change(move |data| {
                            if fence.upgrade().is_some() {
                                edit(data, &fingerprint, |editor| {
                                    editor.refreshed(version, result)
                                });
                            }
                        });
                    });
                }
            }
            if let Some(ticket) = editor.preview_request()
                && follow.preview != Some(ticket.sequence)
            {
                follow.preview = Some(ticket.sequence);
                let out = self.out.clone();
                let consumer = consumer.clone();
                let fence = Arc::downgrade(&follow.alive);
                self.runtime.spawn(async move {
                    let result = wire::preview(&consumer, &ticket.request).await;
                    out.change(move |data| {
                        if fence.upgrade().is_some() {
                            edit(data, &ticket.request.fingerprint, |editor| {
                                editor.previewed(&ticket, result)
                            });
                        }
                    });
                });
            }
        }
    }
}

/// A deliberate second press authorizes this one write. Its result never sends another.
pub(crate) fn send(s: &mut App, write: Write) {
    let fingerprint = write.fingerprint.clone();
    edit(&mut s.data, &fingerprint, |editor| {
        editor.began(write.clone())
    });
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        let op = write.op();
        if let Some(answer) =
            transport(op, alfonso_core::wire::request(op, &write.params()).2, None)
        {
            let result = wire::decode_write(op, answer);
            edit(&mut s.data, &fingerprint, |editor| {
                editor.finished(&write, result)
            });
        }
        return;
    }
    if let Some(live) = &*s.live
        && let Some(consumer) = live.consumer.get().cloned()
    {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let result = wire::send(&consumer, &write).await;
            out.change(move |data| {
                edit(data, &fingerprint, |editor| editor.finished(&write, result))
            });
        });
    } else {
        edit(&mut s.data, &fingerprint, |editor| {
            editor.finished(&write, Err(Failure::NotSent))
        });
    }
}
