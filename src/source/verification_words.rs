//! A single on-demand read serves the notices beside service-confirmed writes.

use std::cell::Cell;

use alfonso_core::wire::{Op, operation_prompt, settings::WatchEvent};
use serde_json::Value;
use tokio::sync::mpsc;

use crate::{shown::Shown, state::App};

const MODULE: &str = "daemon";

#[derive(Default)]
pub(crate) struct Setting {
    generation: Option<u64>,
    revision: u64,
    read: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Read {
    epoch: u64,
    revision: u64,
}

type Answers = (
    mpsc::UnboundedSender<(Read, Option<Value>)>,
    mpsc::UnboundedReceiver<(Read, Option<Value>)>,
);

#[derive(Default)]
pub(crate) struct Driver {
    demand: Cell<bool>,
    attempted: Option<Read>,
    pending: Option<Read>,
    answers: Option<Answers>,
}

impl Driver {
    fn request(&self, read: Read) -> bool {
        self.attempted != Some(read) && !self.demand.replace(true)
    }

    fn begin(&mut self, read: Read) -> bool {
        if self.pending.is_some() || !self.demand.replace(false) || self.attempted == Some(read) {
            return false;
        }
        self.attempted = Some(read);
        self.pending = Some(read);
        true
    }
}

pub(crate) fn announce(s: &App, op: Op) -> bool {
    let setting = &s.data.verification_words;
    if setting.read.is_none() && !s.sample() && s.run().has_real_window() {
        let driver = &s.verification_words;
        if s.data.sign_ins_transport_epoch.is_some_and(|epoch| {
            driver.request(Read {
                epoch,
                revision: setting.revision,
            })
        }) {
            s.wake_for_poll();
        }
    }
    operation_prompt(
        op.name(),
        s.data.module_names.confirm_operations(op.module()),
        setting.read.as_ref(),
    )
    .announces()
}

pub(crate) fn notice(setting: &mut Shown<Setting>, event: &WatchEvent) {
    let (generation, changed) = match event {
        WatchEvent::Resync(rows) => (
            rows.modules
                .iter()
                .find(|row| row.module_id == MODULE)
                .and_then(|row| row.active_generation),
            false,
        ),
        WatchEvent::Change {
            module_id,
            project_id: None,
            active_generation,
            ..
        } if module_id == MODULE => (*active_generation, true),
        _ => return,
    };
    let held = Shown::peek(setting);
    if held.generation != generation || (generation.is_none() && changed) {
        let held = &mut **setting;
        held.generation = generation;
        held.revision += 1;
        held.read = None;
    }
}

pub(crate) fn poll(s: &mut App) {
    let driver = &mut s.verification_words;
    let setting = &mut s.data.verification_words;
    let epoch = s.data.sign_ins_transport_epoch;
    if driver
        .attempted
        .is_some_and(|read| Some(read.epoch) != epoch)
    {
        driver.attempted = None;
        driver.pending = None;
        driver.answers = None;
        if Shown::peek(setting).read.is_some() {
            setting.read = None;
        }
    }
    let Some((live, consumer)) = s.live.as_ref().and_then(|live| {
        live.consumer
            .get()
            .filter(|consumer| Some(consumer.current_epoch()) == epoch)
            .map(|consumer| (live, consumer.clone()))
    }) else {
        return;
    };
    let read = Read {
        epoch: consumer.current_epoch(),
        revision: Shown::peek(setting).revision,
    };
    while let Some((finished, value)) = driver
        .answers
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        if driver.pending == Some(finished) {
            driver.pending = None;
            if finished == read && Shown::peek(setting).read != value {
                setting.read = value;
            }
        }
    }
    if !driver.begin(read) {
        return;
    }
    let send = driver
        .answers
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    let wake = live.poll_waker();
    live.launch(async move {
        let value = match consumer.config_show(MODULE.to_owned(), None, None).await {
            Ok(reply) if reply.module_id == MODULE && reply.effective.is_object() => Some(
                reply
                    .effective
                    .pointer("/routine_actions")
                    .cloned()
                    .unwrap_or(Value::Null),
            ),
            Ok(_) => None,
            Err(error) => {
                alfonso_core::log_line!("reading the service’s routine-action setting: {error}");
                None
            }
        };
        if send.send((read, value)).is_ok() {
            wake();
        }
    });
}

// Screenshot scenes and tests set this in memory, without asking the service.
pub(crate) fn pictured(data: &mut super::Data, value: &str) {
    if Shown::peek(&data.verification_words)
        .read
        .as_ref()
        .and_then(Value::as_str)
        != Some(value)
    {
        data.verification_words.read = Some(Value::String(value.to_owned()));
    }
}

#[cfg(test)]
tests_in! { source:
    #[test]
    fn verification_words_reads_on_demand_and_shares_an_in_flight_read() {
        let mut driver = Driver::default();
        let first = Read { epoch: 1, revision: 1 };
        assert!(!driver.begin(first));
        assert!(driver.request(first));
        assert!(!driver.request(first));
        assert!(driver.begin(first));
        assert!(!driver.request(first));

        let changed = Read { revision: 2, ..first };
        assert!(driver.request(changed));
        assert!(!driver.begin(changed));
        driver.pending = None;
        assert!(driver.begin(changed));
        assert!(!driver.request(changed));
    }

    #[test]
    fn verification_words_expires_only_on_the_daemon_setting_watch() {
        use alfonso_core::wire::settings::decode_watch;
        use serde_json::json;

        let change = |module_id, generation| {
            let event = json!({"event": "change", "module_id": module_id,
                "status": "active", "active_generation": generation});
            decode_watch(event.to_string().as_bytes()).unwrap().unwrap()
        };
        let mut setting = Shown::new(Setting {
            generation: Some(1), revision: 1, read: Some(json!("prompt")),
        });
        notice(&mut setting, &change("plexus", 2));
        notice(&mut setting, &change("daemon", 1));
        assert_eq!(setting.read.as_ref().and_then(Value::as_str), Some("prompt"));
        notice(&mut setting, &change("daemon", 2));
        assert!(setting.read.is_none());
        assert_eq!(setting.revision, 2);
    }
}
