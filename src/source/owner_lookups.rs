//! Resolve a note recipient when a local Markdown file came from an older
//! chat or a worker session. Browsing Runs never requests a lookup.

use std::sync::Arc;

use alfonso_core::wire::{conn::Conn, fleet};
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc;

use super::Out;

pub(super) fn follow(
    consumer: Arc<SubcConsumer>,
    out: &Out,
    reread: mpsc::UnboundedSender<fleet::Reread>,
) {
    let (ask_tx, ask_rx) = mpsc::unbounded_channel();
    let (answer_tx, answer_rx) = mpsc::unbounded_channel();
    // These lookups attribute this computer's sessions, so both forms of
    // lookup must stay on this computer even when per-Alfonso reads move.
    let conn = Conn::Here(consumer.clone());
    tokio::spawn(fleet::answer_lookups(consumer, conn, ask_rx, answer_tx));
    out.change(move |data| data.owners.connect(ask_tx, reread));
    out.forward(answer_rx, |data, (key, answer)| {
        let unlisted = match &answer {
            Some(fleet::Owner::Agent(id)) => !data.fleet.agents.contains_key(id),
            _ => false,
        };
        data.owners.apply_answer(key, answer, unlisted);
    });
}
