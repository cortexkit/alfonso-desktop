//! Where Prefrontal sent something that needs the person: to this desktop, to
//! the phone, or nowhere.
//!
//! Prefrontal decides once, from what the person's devices last reported about
//! where they are (presence), when an approval card, an ask or a room post
//! mentioning the person arrives, and records it. This app raises a system
//! notification only for what Prefrontal sent to the desktop; the phone gets
//! the rest. An ask row and a room event carry the decision as `deliver`; an
//! approval card comes from Cingulate, the module that holds approval cards
//! and knows nothing of where Prefrontal sent one, and a notice's row carries
//! no decision either, so the app follows the decisions for the cards and
//! notices it waits on with `presence.delivery_watch`, which answers at once
//! and again whenever a decision changes.
//!
//! The contracts are Prefrontal's `test-vectors/presence-delivery-v1` and
//! `test-vectors/bus-rows-v1/presence.delivery_watch` in CortexKit's
//! prefrontal repository, pinned at the tags `presence-delivery-vectors-v1`
//! and `presence-delivery-watch-v1`.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::mpsc::UnboundedSender;

use super::{Op, SnapshotEvent, request};

/// Where Prefrontal sent an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deliver {
    /// To this desktop, which then shows a system notification.
    Desktop,
    /// To the phone.
    Phone,
    /// Nowhere: the person is already looking at it, or it needs no push.
    Nowhere,
}

impl Deliver {
    /// The decision Prefrontal's word names, or `None` for a word this app
    /// doesn't know. Such an item raises nothing here, so a newer Prefrontal's
    /// word can never notify twice.
    pub fn of(word: &str) -> Option<Deliver> {
        match word {
            "desktop" => Some(Deliver::Desktop),
            "phone" => Some(Deliver::Phone),
            "none" => Some(Deliver::Nowhere),
            _ => None,
        }
    }
}

/// What kind of item a lookup names, as Prefrontal keeps them apart: the same
/// id may have a different decision in another kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A cingulate approval card, by its card id.
    Card,
    /// An ask, by its request id.
    Ask,
    /// A room post mentioning the person, by [`mention_id`].
    Mention,
    /// A notice to the person, by [`notice_id`].
    Notice,
    /// The hourly summary of attention notices, always [`NOTICE_SUMMARY`].
    NoticeSummary,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Card => "card",
            Kind::Ask => "ask",
            Kind::Mention => "mention",
            Kind::Notice => "notice",
            Kind::NoticeSummary => "notice_summary",
        }
    }
}

/// The id Prefrontal keeps a room mention's decision under.
pub fn mention_id(room: &str, seq: u64) -> String {
    format!("room_mention:{room}:{seq}")
}

/// The id Prefrontal keeps a notice's decision under.
pub fn notice_id(notice: u64) -> String {
    format!("notice-{notice}")
}

/// The notice a decision's id names, by [`notice_id`].
pub fn notice_of(id: &str) -> Option<u64> {
    id.strip_prefix("notice-")?.parse().ok()
}

/// The one id the hourly notice summary's decision is kept under; each
/// summary replaces the last.
pub const NOTICE_SUMMARY: &str = "notice-summary";

/// The most ids one lookup may name; Prefrontal refuses more.
pub const MAX_IDS: usize = 100;

/// `presence.delivery_get`'s and `presence.delivery_watch`'s params for
/// `ids` of `kind`, at most [`MAX_IDS`] of them.
fn params(kind: Kind, ids: &[String]) -> Value {
    json!({ "ids": ids, "kind": kind.word() })
}

#[derive(Deserialize)]
struct Reply {
    deliveries: Vec<Decided>,
}

#[derive(Deserialize)]
struct Decided {
    id: String,
    deliver: String,
}

/// The decisions in a reply, each id once. An id Prefrontal has no decision
/// for is left out, and so is one whose decision this app doesn't know.
fn decisions(body: &[u8]) -> Result<Vec<(String, Deliver)>, String> {
    let reply: Reply = super::decode(body).map_err(|error| {
        format!(
            "{module}\u{2019}s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        )
    })?;
    Ok(reply
        .deliveries
        .into_iter()
        .filter_map(|decided| Some((decided.id, Deliver::of(&decided.deliver)?)))
        .collect())
}

/// Decisions by id, as a read or a watch notice gives them.
type Decisions = Vec<(String, Deliver)>;

/// A watch notice's decisions: a snapshot's body is the read's answer.
fn frame_decisions(body: &[u8]) -> Result<(Decisions, Vec<String>), String> {
    decisions(body).map(|decided| (decided, Vec::new()))
}

/// What following a kind's decisions reports.
#[derive(Debug, PartialEq)]
pub enum Watched {
    /// The decisions Prefrontal holds now for the ids followed. An id still
    /// undecided isn't among them.
    Decided(Vec<(String, Deliver)>),
    /// The watch stopped, and why; it opens again after a pause.
    Down(String),
}

/// What one notice of a delivery watch says: the decisions in a snapshot,
/// or `None` for a hint, whose answer was too big for a notice and must be
/// read.
fn notice(bytes: &[u8]) -> Result<Option<Decisions>, String> {
    match super::read_snapshot(Op::CorePresenceDeliveryWatch, bytes, frame_decisions)? {
        SnapshotEvent::Versioned(_, decided, _, _) => Ok(Some(decided)),
        _ => Ok(None),
    }
}

/// Follows where Prefrontal sends `ids` of `kind`, at most [`MAX_IDS`] of them,
/// until `updates` closes: each notice brings the decisions Prefrontal holds
/// for them now, from the notice itself or, when Prefrontal sends only a hint,
/// from `presence.delivery_get`. The first notice answers at once, so the
/// watch needs no read of its own. A stream that ends cleanly opens again
/// after [`super::REOPEN_AFTER`]; a refused or lost one after a growing pause.
pub async fn watch(
    consumer: Arc<SubcConsumer>,
    kind: Kind,
    ids: Vec<String>,
    updates: UnboundedSender<Watched>,
) {
    use super::{WatchFailure, describe_core};
    let describe = |error: &CallError| describe_core(error, "the delivery information", true);

    let mut failures = 0u32;
    while !updates.is_closed() {
        let (target, identity, body) = request(
            Op::CorePresenceDeliveryWatch,
            &params(kind, &ids[..ids.len().min(MAX_IDS)]),
        );
        let options = subc_client_rs::SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let result = match consumer.subscribe(target, identity, body, options).await {
            Err(error) => Err(WatchFailure::of("prefrontal", &error, describe)),
            Ok(mut stream) => loop {
                let bytes = tokio::select! {
                    bytes = stream.events().recv() => bytes,
                    () = updates.closed() => return,
                };
                let Some(bytes) = bytes else {
                    break super::snapshot_end(super::ended(&mut stream), "prefrontal", describe)
                        .await;
                };
                let decided = match notice(&bytes) {
                    Ok(Some(decided)) => decided,
                    Ok(None) => match get(Arc::clone(&consumer), kind, ids.clone()).await {
                        Ok(decided) => decided,
                        Err(reason) => break Err(WatchFailure::Failed(reason)),
                    },
                    Err(reason) => break Err(WatchFailure::Failed(reason)),
                };
                failures = 0;
                if updates.send(Watched::Decided(decided)).is_err() {
                    return;
                }
            },
        };
        let wait = match result {
            Ok(()) => super::REOPEN_AFTER,
            Err(reason) => {
                failures = failures.saturating_add(1);
                if let WatchFailure::Failed(reason) = reason
                    && updates.send(Watched::Down(reason)).is_err()
                {
                    return;
                }
                super::retry_wait(failures)
            }
        };
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = updates.closed() => return,
        }
    }
}

/// Where Prefrontal sent each of `ids` of `kind`, looked up [`MAX_IDS`] at a
/// time. An id Prefrontal has no decision for isn't in the answer.
pub async fn get(
    consumer: Arc<SubcConsumer>,
    kind: Kind,
    ids: Vec<String>,
) -> Result<Vec<(String, Deliver)>, String> {
    let mut found = Vec::new();
    for chunk in ids.chunks(MAX_IDS) {
        let (target, identity, body) = request(Op::CorePresenceDeliveryGet, &params(kind, chunk));
        let reply = super::call(&consumer, target, identity, body, super::call_options())
            .await
            .map_err(|error| super::describe_core(&error, "the delivery information", false))?;
        found.extend(decisions(&reply)?);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Value {
        let text = match name {
            "card" => fixture!("presence-delivery-v1/get-card.json"),
            "mention" => fixture!("presence-delivery-v1/get-mention.json"),
            "empty" => fixture!("presence-delivery-v1/get-empty.json"),
            other => panic!("no sample {other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_lookup_is_asked_for_and_read_as_core_records_it() {
        let card = sample("card");
        let ids: Vec<String> =
            serde_json::from_value(card["request"]["params"]["ids"].clone()).unwrap();
        assert_eq!(
            card["request"]["method"],
            Op::CorePresenceDeliveryGet.name()
        );
        assert_eq!(params(Kind::Card, &ids), card["request"]["params"]);
        let reply = serde_json::to_vec(&card["reply"]).unwrap();
        // The unknown id and the repeated one are Prefrontal's to leave out.
        assert_eq!(
            decisions(&reply).unwrap(),
            vec![
                ("card-desktop".into(), Deliver::Desktop),
                ("card-phone".into(), Deliver::Phone),
                ("card-none".into(), Deliver::Nowhere),
            ]
        );
        let empty = serde_json::to_vec(&sample("empty")["reply"]).unwrap();
        assert!(decisions(&empty).unwrap().is_empty());
    }

    #[test]
    fn a_mention_is_looked_up_by_its_room_and_post() {
        let mention = sample("mention");
        assert_eq!(
            mention["request"]["params"]["ids"][0],
            mention_id("rm_release", 7).as_str()
        );
        assert_eq!(
            params(Kind::Mention, &[mention_id("rm_release", 7)])["kind"],
            mention["request"]["params"]["kind"]
        );
    }

    fn watch_sample(name: &str) -> Value {
        let text = match name {
            "snapshot" => fixture!("presence-delivery-watch-v1/snapshot.json"),
            "hint" => fixture!("presence-delivery-watch-v1/hint.json"),
            other => panic!("no sample {other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_watch_samples_are_the_tagged_bytes() {
        use sha2::{Digest, Sha256};
        let root = format!(
            "{}/../../fixtures/presence-delivery-watch-v1",
            env!("CARGO_MANIFEST_DIR")
        );
        let manifest = std::fs::read(format!("{root}/SHA256SUMS")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&manifest)),
            "55bb7de50c10ed45336dfa0e2181e8d347f092ebaaca3f5ab6082a777086c807"
        );
        for line in std::str::from_utf8(&manifest).unwrap().lines() {
            let (hash, name) = line.split_once("  ").unwrap();
            let bytes = std::fs::read(format!("{root}/{name}")).unwrap();
            assert_eq!(format!("{:x}", Sha256::digest(bytes)), hash, "{name}");
        }
    }

    /// The watch is asked for as the read is, and each snapshot carries the
    /// read's answer: the first at once, a later one when a decision changes.
    #[test]
    fn a_watch_notice_carries_the_decisions_as_the_read_does() {
        let sample = watch_sample("snapshot");
        assert_eq!(
            sample["request"]["method"],
            Op::CorePresenceDeliveryWatch.name()
        );
        let ids: Vec<String> =
            serde_json::from_value(sample["request"]["params"]["ids"].clone()).unwrap();
        assert_eq!(params(Kind::Card, &ids), sample["request"]["params"]);
        let first = serde_json::to_vec(&sample["snapshot"]).unwrap();
        assert_eq!(
            notice(&first).unwrap(),
            Some(vec![
                ("card-one".into(), Deliver::Desktop),
                ("card-two".into(), Deliver::Phone),
            ])
        );
        let read = serde_json::to_vec(&json!({ "result": sample["read"] })).unwrap();
        assert_eq!(
            notice(&first).unwrap().unwrap(),
            decisions(&read).unwrap(),
            "a snapshot is the read's answer"
        );
        let changed = serde_json::to_vec(&sample["changed"]).unwrap();
        assert_eq!(
            notice(&changed).unwrap(),
            Some(vec![
                ("card-one".into(), Deliver::Nowhere),
                ("card-two".into(), Deliver::Phone),
            ])
        );
    }

    /// An answer too big for a notice comes as a hint, which the watch reads.
    #[test]
    fn a_hint_is_read_rather_than_taken_for_no_decisions() {
        let sample = watch_sample("hint");
        for frame in ["hint", "changedHint"] {
            let bytes = serde_json::to_vec(&sample[frame]).unwrap();
            assert_eq!(notice(&bytes).unwrap(), None, "{frame}");
        }
        // Prefrontal sends notices bare; one wrapped as a reply is refused.
        let wrapped = serde_json::to_vec(&json!({ "result": sample["hint"] })).unwrap();
        assert!(notice(&wrapped).is_err());
    }

    #[test]
    fn a_decision_this_app_doesnt_know_raises_nothing() {
        let reply =
            br#"{"result":{"deliveries":[{"id":"a","deliver":"watch","decided_at_ms":1}]}}"#;
        assert!(decisions(reply).unwrap().is_empty());
        assert_eq!(Deliver::of("desktop"), Some(Deliver::Desktop));
    }
}
