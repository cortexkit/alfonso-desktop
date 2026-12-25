use std::{sync::Arc, time::Duration};

use alfonso_core::{
    panes::spending::settings as limits,
    wire::{
        self,
        setting_status::{RecordSet, SettingRecords},
    },
};
use subc_client_rs::{SubcConsumer, SubscribeOptions};

use super::{Frame, Group, Keys, Snapshot, Status, Task, Turn};
use crate::{shown::Shown, source::Live};

type Route = (u64, Arc<SubcConsumer>);
const READ_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) fn status(live: &Live, (epoch, consumer): Route, turn: Turn) -> Task {
    let out = live.out.clone();
    let read = live.runtime.spawn(async move {
        if consumer.current_epoch() != epoch {
            return;
        }
        let status =
            match tokio::time::timeout(READ_TIMEOUT, consumer.config_fleet_status(None)).await {
                Ok(Ok(rows)) => Status::of(|pointer| {
                    SettingRecords::from_status(&rows, limits::MODULE, pointer)
                }),
                _ => Status::Failed,
            };
        out.change(move |data| {
            if consumer.current_epoch() == epoch {
                Shown::apply(&mut data.settings_reads, |inbox| {
                    inbox.delivery.status_answer(turn, status)
                });
            }
        });
    });
    Task(turn, read.abort_handle())
}

pub(super) fn group(
    live: &Live,
    route: &Route,
    turn: Turn,
    keys: Keys,
    records: RecordSet,
) -> Group {
    let report = {
        let consumer = route.1.clone();
        let out = live.out.clone();
        move |frame| {
            let keys = keys.clone();
            let consumer = consumer.clone();
            out.change(move |data| {
                if consumer.current_epoch() == turn.epoch {
                    Shown::apply(&mut data.settings_reads, |inbox| {
                        inbox.delivery.record_answer(&keys, turn, frame)
                    });
                }
            })
        }
    };
    let read = {
        let (route, records, report) = (route.clone(), records.clone(), report.clone());
        live.runtime.spawn(async move {
            report(Frame::Read(read(&route, &records).await));
        })
    };
    let route = route.clone();
    let watch = live.runtime.spawn(follow(route, records, move |snapshot| {
        report(Frame::Watch(snapshot))
    }));
    Group {
        turn,
        _watch: Task(turn, watch.abort_handle()),
        read: Some(Task(turn, read.abort_handle())),
        snapshot: None,
        watched: false,
    }
}

async fn read((epoch, consumer): &Route, records: &RecordSet) -> Option<Snapshot> {
    let (target, identity, body) = records.read_request();
    let options = wire::call_options();
    let bytes = tokio::time::timeout(READ_TIMEOUT, async {
        if consumer.current_epoch() != *epoch {
            return None;
        }
        let handle = consumer
            .open_route(target, identity, options.clone())
            .await
            .ok()?;
        if consumer.current_epoch() != *epoch {
            return None;
        }
        consumer.request(&handle, body, options).await.ok()
    })
    .await
    .ok()??;
    // Connected Devices sends a bare snapshot for both the read and stream.
    records.decode(&bytes).ok()
}

/// The watch task remains active between subscription attempts. Dropping the
/// group aborts it at any point, including while subscribing or waiting.
async fn follow((epoch, consumer): Route, records: RecordSet, deliver: impl Fn(Snapshot) -> bool) {
    let mut failures = 0u32;
    while consumer.current_epoch() == epoch {
        let (target, identity, body) = records.watch_request();
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let opened = tokio::time::timeout(
            READ_TIMEOUT,
            consumer.subscribe(target, identity, body, options),
        )
        .await;
        let clean = match opened {
            Ok(Ok(mut stream)) => loop {
                let bytes = stream.events().recv().await;
                if consumer.current_epoch() != epoch {
                    return;
                }
                let Some(bytes) = bytes else {
                    break wire::ended(&mut stream).await.is_ok();
                };
                let Ok(snapshot) = records.decode(&bytes) else {
                    break false;
                };
                failures = 0;
                if !deliver(snapshot) {
                    return;
                }
            },
            _ => false,
        };
        let wait = if clean {
            wire::REOPEN_AFTER
        } else {
            failures = failures.saturating_add(1);
            wire::retry_wait(failures)
        };
        tokio::time::sleep(wait).await;
    }
}
