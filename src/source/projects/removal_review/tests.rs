//! The write and the reads over a real client connection to a stand-in
//! daemon ([`Service`]), which records every request it receives. The
//! modules behind it answer nothing: what matters is what leaves.

use std::time::{Duration, Instant};

use alfonso_core::wire::projects::removal::{Target, preview};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

use super::*;
use crate::source::quick_sessions::recorders::Service;

struct Daemon {
    runtime: Runtime,
    service: Service,
}

impl Daemon {
    fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let service = Service::start(runtime.handle(), &"a".repeat(32));
        Self { runtime, service }
    }

    /// Ends the connection and waits for the client's next one.
    fn replace_connection(&self) {
        let epoch = self.service.consumer.current_epoch();
        self.service.disconnect();
        self.service.reconnect();
        let limit = Instant::now() + Duration::from_secs(10);
        while self.service.consumer.current_epoch() == epoch {
            assert!(Instant::now() < limit, "no new connection");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn received(&self, op: &str) -> Vec<Value> {
        self.service
            .received()
            .into_iter()
            .filter(|request| request.op == op)
            .map(|request| request.body)
            .collect()
    }
}

/// The removal of "Atlas": a `project.remove` with a request key.
fn removal() -> Request {
    let body = json!({"result": {
        "project": {"project_id": "one", "name": "Atlas"},
        "shared": false,
        "computers": [],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "a6".repeat(32),
    }});
    preview(
        &Target::Project("one".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap()
    .removal("key-1")
    .0
}

#[test]
fn the_removal_leaves_once_as_it_was_built() {
    let daemon = Daemon::new();
    let request = removal();
    let consumer = &daemon.service.consumer;
    let answer = daemon
        .runtime
        .block_on(send_once(consumer, consumer.current_epoch(), &request));
    assert!(matches!(answer, Err(CallError::Module(_))), "{answer:?}");
    let sent = daemon.received("project.remove");
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0],
        serde_json::from_slice::<Value>(&request.body()).unwrap()
    );
}

#[test]
fn a_removal_confirmed_on_a_replaced_connection_never_leaves() {
    let daemon = Daemon::new();
    let consumer = &daemon.service.consumer;
    let pressed_on = consumer.current_epoch();
    daemon.replace_connection();
    let answer = daemon
        .runtime
        .block_on(send_once(consumer, pressed_on, &removal()));
    assert!(matches!(answer, Err(CallError::NotSent(_))), "{answer:?}");
    assert!(
        daemon.received("project.remove").is_empty(),
        "the removal left over a connection it wasn't confirmed on"
    );
}

#[test]
fn a_read_goes_only_over_the_connection_the_review_was_opened_on() {
    let daemon = Daemon::new();
    let consumer = &daemon.service.consumer;
    let here = Here::new(consumer.clone(), consumer.current_epoch());
    let read = roster::this_computer_read();
    let answer = daemon.runtime.block_on(here.read(&read));
    assert!(matches!(answer, Err(CallError::Module(_))), "{answer:?}");
    assert_eq!(daemon.received("node.self").len(), 1);
    daemon.replace_connection();
    let answer = daemon.runtime.block_on(here.read(&read));
    assert!(matches!(answer, Err(CallError::NotSent(_))), "{answer:?}");
    assert_eq!(daemon.received("node.self").len(), 1);
}
