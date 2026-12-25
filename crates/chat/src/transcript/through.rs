//! The chat's rules over a channel, as the app's connection runs them, so
//! that a test reads the updates one after another.

use super::*;
use tokio::sync::mpsc;

fn passed_on<T>(tx: &mpsc::UnboundedSender<Update>, rule: impl FnOnce(&mut Vec<Update>) -> T) -> T {
    let mut updates = Vec::new();
    let said = rule(&mut updates);
    for update in updates {
        let _ = tx.send(update);
    }
    said
}

pub fn take_notice(
    held: &mut Held,
    intake: &mut bool,
    session: &str,
    bytes: &[u8],
    tx: &mpsc::UnboundedSender<Update>,
) -> Watch {
    passed_on(tx, |out| {
        super::take_notice(held, intake, session, bytes, out)
    })
}

pub fn apply_claimed(
    held: &Held,
    claimed: &Claimed,
    tx: &mpsc::UnboundedSender<Update>,
) -> Option<Held> {
    passed_on(tx, |out| super::apply_claimed(held, claimed, out))
}

pub fn send_facts(claimed: &Claimed, tx: &mpsc::UnboundedSender<Update>) {
    passed_on(tx, |out| super::send_facts(claimed, out));
}

/// A task that reads a chat, as the app hands one over.
pub struct Reading {
    task: tokio::task::AbortHandle,
    shown: tokio::sync::watch::Sender<bool>,
}

impl Reading {
    /// What a chat holds while `task` reads it.
    pub fn held(task: &tokio::task::JoinHandle<()>) -> Option<Box<dyn FollowTask>> {
        let (shown, _) = tokio::sync::watch::channel(false);
        Some(Box::new(Self::new(task.abort_handle(), shown, None)))
    }

    pub fn new(
        task: tokio::task::AbortHandle,
        shown: tokio::sync::watch::Sender<bool>,
        _bindings: Option<()>,
    ) -> Self {
        Self { task, shown }
    }
}

impl FollowTask for Reading {
    fn stop(&self) {
        self.task.abort();
    }

    fn show(&self, shown: bool) {
        self.shown.send_replace(shown);
    }
}

/// The stored messages numbered `from` to `through`, each with one call.
pub fn rows(from: u64, through: u64) -> Vec<Message> {
    page(
        &serde_json::to_vec(
            &serde_json::json!({"result": {"messages": (from..=through).map(|i| serde_json::json!({
        "messageId": format!("m{i}"), "ordinal": i, "role": "assistant", "timestamp": 0,
        "parts": [{"type": "tool", "callKey": format!("call{i}"), "tool": "read"}],
    })).collect::<Vec<_>>() } }),
        )
        .unwrap(),
    )
    .unwrap()
    .messages
}

/// A live chat that holds its first `len` messages and can read on from
/// them.
pub fn chat(len: u64) -> Transcript {
    let messages = rows(1, len);
    assert_eq!(messages.len() as u64, len);
    Transcript {
        held: Some(Held {
            copy: Some("served".into()),
            ..Held::of(&messages, Some("v1")).unwrap()
        }),
        messages,
        older: Some(Before::Cursor("old cursor".into())),
        readable: Readable::Ready,
        state: State::Live,
        ..Transcript::default()
    }
}
