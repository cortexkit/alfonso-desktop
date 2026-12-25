//! Follow account approvals for the title bar and the Device approvals pane.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use alfonso_core::wire::device_approvals::{self, DeviceApprovals, REREAD};
use alfonso_core::wire::{SnapshotEvent, renew_snapshot};
use tokio::sync::watch;

use super::{Data, Live};
use crate::state::{App, Which};
use crate::views::Component;

pub(crate) const FALLBACK: Duration = Duration::from_secs(60);

pub(super) struct Driver {
    shown: watch::Sender<bool>,
    watching: Arc<AtomicBool>,
}

impl Default for Driver {
    fn default() -> Self {
        Self {
            shown: watch::channel(false).0,
            watching: Default::default(),
        }
    }
}

fn begin_due(store: &mut DeviceApprovals, shown: bool) -> bool {
    if shown && store.due_after(FALLBACK) {
        store.begin_read();
        true
    } else {
        false
    }
}

fn start_watch(store: &mut DeviceApprovals, wanted: bool) -> Option<Arc<AtomicI64>> {
    if !wanted {
        return None;
    }
    let clock = store.watch.start()?;
    store.watch.want();
    Some(clock)
}

/// A person can see the title bar's approval count even when the pane is hidden.
pub(crate) fn visible(s: &App, which: impl Which) -> bool {
    !s.sample()
        && s.data.link.is_connected()
        && (s.run().has_real_window() || pane_visible(s, which))
}

pub(crate) fn pane_visible(s: &App, which: impl Which) -> bool {
    s.shown_panes(which)
        .into_iter()
        .any(|(_, component)| component == Component::DeviceApprovals)
}

// The device approvals watch requires periodic renewal. The runtime keeps
// it alive while the window wants the account list, even if no frame is drawn.
async fn renew_while_shown(
    mut shown: watch::Receiver<bool>,
    wanted: &AtomicI64,
    interval: Duration,
) {
    loop {
        let visible = *shown.borrow_and_update();
        if visible {
            renew_snapshot(wanted);
            tokio::select! {
                result = shown.changed() => if result.is_err() { return; },
                _ = tokio::time::sleep(interval) => {},
            }
        } else if shown.changed().await.is_err() {
            return;
        }
    }
}

impl Live {
    pub fn read_account(&self, data: &mut Data, shown: bool) {
        let driver = &self.account_reads;
        driver.shown.send_if_modified(|was| {
            let changed = *was != shown;
            *was = shown;
            changed
        });
        let Some(consumer) = self.consumer.get().filter(|_| shown) else {
            return;
        };
        let store = &mut data.device_approvals;
        if let Some(wanted) = start_watch(store, shown) {
            if let Some(mut receiver) = store.watch.receiver() {
                let watching = driver.watching.clone();
                let out = self.out.clone();
                self.runtime.spawn(async move {
                    while let Some(event) = receiver.recv().await {
                        let watching = watching.clone();
                        if !out.change(move |data| {
                            data.device_approvals.apply(event);
                            watching.store(data.device_approvals.watch.live(), Ordering::Relaxed);
                        }) {
                            return;
                        }
                    }
                });
            }
            let (consumer, tx, shown) = (
                consumer.clone(),
                store.watch.sender(),
                driver.shown.subscribe(),
            );
            self.runtime.spawn(async move {
                tokio::select! {
                    _ = renew_while_shown(shown, &wanted, REREAD) => {},
                    _ = device_approvals::watch_approvals(consumer, wanted.clone(), tx) => {},
                }
            });
        }
        if begin_due(store, shown) {
            let (consumer, tx) = (consumer.clone(), store.watch.sender());
            self.runtime.spawn(async move {
                let _ = tx.send(SnapshotEvent::Read(
                    device_approvals::fetch(&consumer).await,
                ));
            });
            // A working watch supplies its own updates, without timed reads.
            let (shown, watching, waker) = (
                driver.shown.subscribe(),
                driver.watching.clone(),
                self.out.waker.clone(),
            );
            self.runtime.spawn(async move {
                tokio::time::sleep(FALLBACK).await;
                if *shown.borrow() && !watching.load(Ordering::Relaxed) {
                    waker();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_window_opens_one_account_watch_with_or_without_the_device_pane() {
        use crate::screen_tests::{settle, window_of};
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            *s.data.link = alfonso_core::wire::Link::Connected {
                modules: 1,
                ready: 1,
            };
            crate::pane_alone(s, Component::Permissions);
        });
        settle(&mut rt, 3);
        let watch = |s: &mut App| {
            let shown = visible(s, crate::state::FIRST);
            usize::from(start_watch(&mut s.data.device_approvals, shown).is_some())
        };
        let mut starts = watch(&mut rt.state);
        assert_eq!(starts, 1, "the bar starts the watch without a device pane");
        assert!(begin_due(&mut rt.state.data.device_approvals, true));
        rt.update(|s, _| crate::pane_alone(s, Component::DeviceApprovals));
        settle(&mut rt, 3);
        starts += watch(&mut rt.state);
        assert_eq!(starts, 1, "the device pane shares the same watch");
        assert!(
            !begin_due(&mut rt.state.data.device_approvals, true),
            "only one read can be in flight"
        );
        rt.update(|s, _| crate::pane_alone(s, Component::Needs));
        settle(&mut rt, 3);
        starts += watch(&mut rt.state);
        assert_eq!(starts, 1, "the Asks pane does not start a second watch");
    }

    #[test]
    fn a_visible_account_list_is_asked_once_until_due_even_after_a_refusal() {
        let mut store = DeviceApprovals::default();
        assert!(!begin_due(&mut store, false));
        assert!(begin_due(&mut store, true));
        assert!(
            !begin_due(&mut store, true),
            "do not duplicate an in-flight read"
        );
        store.apply(SnapshotEvent::Down(Some(
            "The account didn’t answer in time.".into(),
        )));
        store.apply(SnapshotEvent::Read(Err(
            "The account didn’t answer in time.".into(),
        )));
        assert!(
            !begin_due(&mut store, true),
            "fallback must wait for core's deadline"
        );
        store.ask_now();
        assert!(!begin_due(&mut store, false));
        assert!(begin_due(&mut store, true));
    }

    #[tokio::test]
    async fn the_watch_renews_without_frames_while_the_window_wants_it() {
        let (shown, receiver) = watch::channel(false);
        let wanted = Arc::new(AtomicI64::new(0));
        let live_wanted = wanted.clone();
        let tick = Duration::from_millis(10);
        let task =
            tokio::spawn(async move { renew_while_shown(receiver, &live_wanted, tick).await });
        tokio::time::sleep(tick * 2).await;
        assert_eq!(wanted.load(Ordering::Relaxed), 0);
        let wanted_ref = &wanted;
        let wait_after = |previous| async move {
            tokio::time::timeout(Duration::from_secs(1), async {
                loop {
                    let at = wanted_ref.load(Ordering::Relaxed);
                    if at > previous {
                        return at;
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .expect("wanted timestamp did not advance")
        };
        shown.send(true).unwrap();
        let first = wait_after(0).await;
        assert!(
            wait_after(first).await > first,
            "no frame was drawn to renew the watch"
        );
        shown.send(false).unwrap();
        tokio::time::sleep(tick * 2).await;
        let last = wanted.load(Ordering::Relaxed);
        tokio::time::sleep(tick * 2).await;
        assert_eq!(wanted.load(Ordering::Relaxed), last);
        drop(shown);
        task.await.unwrap();
    }
}
