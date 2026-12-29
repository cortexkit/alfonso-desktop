//! Where each Alfonso lives, from Entorhinal's placement claims
//! (`agent.where_many`). Entorhinal claims an Alfonso for the computer that
//! holds its sessions, so one with a claim is held by the computer the claim
//! names, and may be on its way to another. One with no claim has no session
//! on any computer, or was read from an Entorhinal older than those claims
//! (0.1.73), where an Alfonso that never moved had none and lived where
//! Prefrontal runs its session.
//!
//! An Alfonso's place is read when it first appears or changes residence in
//! Prefrontal's fleet view. Entorhinal's location watch (`agent.where_watch`)
//! signals another read, since moves between other computers and changes to
//! their names need not change the fleet view here. This computer's own name
//! ([`this_computer`]) is read once per connection.
//!
//! An answer marked `stale` is one Entorhinal has not confirmed with the
//! other computers, as in the seconds after it starts, when it has answered
//! "held on another computer" for an Alfonso that this computer holds. Such
//! an answer is never taken as settled: it is read again until confirmed
//! ([`Places::retry_due`]), a confirmed place stays over it, and an
//! unconfirmed "held on another computer" places nothing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::fleet::Fleet;
use super::residence::Residences;
use super::{Op, call_options, decode, request};
use crate::model::Place;

/// A paired computer's transport fingerprint and, if known, its daemon box id.
#[derive(Clone, Copy)]
pub struct PairedComputer<'a> {
    pub fingerprint: &'a str,
    pub box_id: Option<&'a str>,
}

/// Only `holder_box` confirms the computer. After a computer is removed and
/// paired again, `holder` can still refer to the previous pairing. Its value
/// can look like a box id but is not safe to use as one.
pub fn remote_box(place: &Place) -> Option<&str> {
    if place.status != "held_elsewhere" {
        return None;
    }
    let holder = place.holder_box.as_deref()?;
    if holder.len() != 32
        || !holder
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }

    Some(holder)
}

/// The fingerprint of the Fonso’s computer, when exactly one pairing matches.
pub fn holder_fingerprint<'a>(
    place: Option<&Place>,
    paired: impl IntoIterator<Item = PairedComputer<'a>>,
) -> Option<&'a str> {
    let holder = remote_box(place?)?;
    let mut matches = paired
        .into_iter()
        .filter(|computer| computer.box_id == Some(holder));
    let fingerprint = matches.next()?.fingerprint;
    if matches.next().is_some() {
        return None;
    }
    Some(fingerprint)
}

/// The most agent ids one read may name, as entorhinal takes them.
const PER_READ: usize = 64;

#[derive(Deserialize)]
struct Reply {
    /// A row for each id entorhinal knows; an unknown one is left out.
    agents: Vec<Value>,
}

/// Each Alfonso's place, by agent id, with the residence it was read for.
#[derive(Default)]
pub struct Places {
    pub by_agent: HashMap<String, Place>,
    /// The residence each Alfonso was last read for, as [`residence_key`]
    /// spells it, so a changed residence asks again.
    read_for: HashMap<String, String>,
    /// Asked for and not yet answered, by agent id and residence. True if a
    /// notice arrived after the request, so its answer may be out of date.
    pending: HashMap<(String, String), bool>,
    asks: Option<mpsc::UnboundedSender<Vec<(String, String)>>>,
    /// The Alfonsos whose last answer was unconfirmed, to be read again.
    unconfirmed: HashSet<String>,
    /// Whether a later read of the unconfirmed is already on its way, so a
    /// second one isn't started beside it.
    retrying: bool,
}

/// How asking for an Alfonso's place again ([`Places::refresh`]) went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookedUp {
    /// The answer hasn't come yet.
    Asking,
    /// The place held is the answer, and is confirmed.
    Answered,
    /// The read failed, or its answer isn't confirmed yet.
    Unanswered,
}

/// An Alfonso's residence in Prefrontal's fleet view as one string, which
/// changes when its session, harness or state does.
fn residence_key(residences: &Residences, agent: &str) -> String {
    residences
        .rows
        .get(agent)
        .and_then(|row| row.residence.as_ref())
        .map_or_else(
            || "none".into(),
            |session| {
                format!(
                    "{}/{}/{}",
                    session.harness,
                    session.session.as_deref().unwrap_or(""),
                    session.state
                )
            },
        )
}

impl Places {
    /// Connects the reads to their follower ([`answer_reads`]), which takes
    /// batches of agent ids, each with the residence it is read for.
    pub fn connect(&mut self, asks: mpsc::UnboundedSender<Vec<(String, String)>>) {
        self.asks = Some(asks);
    }

    /// Forgets that any Alfonso was read, so the next [`want`](Self::want)
    /// asks for every one, and marks the reads on their way: each still
    /// takes its answer, but stays due ([`apply`](Self::apply)). The places
    /// already shown stay until a read replaces them.
    pub fn read_again(&mut self) {
        self.read_for.clear();
        for changed in self.pending.values_mut() {
            *changed = true;
        }
    }

    /// Asks for the place of every Alfonso of `fleet` due a read, in reads of
    /// at most [`PER_READ`]: one never read, or read for a residence in
    /// Prefrontal's fleet view it has since left, and not already asked for.
    pub fn want(&mut self, fleet: &Fleet, residences: &Residences) {
        let wanted = fleet
            .agents
            .keys()
            .map(|agent| (agent.clone(), residence_key(residences, agent)))
            .collect();
        self.want_for(wanted);
    }

    /// A refusal named a new holder before the watches did. Keep the shown
    /// place, but ask for this Alfonso again, after any older read on its way.
    pub fn refresh(&mut self, residences: &Residences, agent: &str) {
        self.read_for.remove(agent);
        for ((asked, _), changed) in &mut self.pending {
            if asked == agent {
                *changed = true;
            }
        }
        self.want_for(vec![(agent.to_owned(), residence_key(residences, agent))]);
    }

    /// How the last read of `agent`'s place went.
    pub fn looked_up(&self, agent: &str) -> LookedUp {
        if self.pending.keys().any(|(asked, _)| asked == agent) {
            LookedUp::Asking
        } else if self.read_for.contains_key(agent) && !self.unconfirmed.contains(agent) {
            LookedUp::Answered
        } else {
            LookedUp::Unanswered
        }
    }

    /// [`want`](Self::want) for these agents and residences. It changes
    /// nothing when none is due.
    fn want_for(&mut self, wanted: Vec<(String, String)>) {
        let due: Vec<(String, String)> = wanted
            .into_iter()
            .filter(|(agent, key)| {
                self.read_for.get(agent) != Some(key)
                    && !self.pending.contains_key(&(agent.clone(), key.clone()))
            })
            .collect();
        if due.is_empty() {
            return;
        }
        let Some(asks) = &self.asks else { return };
        for batch in due.chunks(PER_READ) {
            if asks.send(batch.to_vec()).is_ok() {
                self.pending
                    .extend(batch.iter().cloned().map(|key| (key, false)));
            }
        }
    }

    /// Applies a read of the places `asked` for: the rows read, or `None`
    /// when it failed. An Alfonso Entorhinal left out of a read it answered
    /// has no place.
    ///
    /// Says whether [`want`](Self::want) should be called again now: a
    /// notice arrived while this read was on its way, so its answer may be
    /// from before the change and its Alfonsos are still due. A failed read
    /// never says so. It is forgotten and waits for the next change, since
    /// asking again at once would repeat without pause while Entorhinal is
    /// down.
    pub fn apply(&mut self, asked: Vec<(String, String)>, rows: Option<Vec<Place>>) -> bool {
        self.apply_observed(asked, rows).0
    }

    /// Returns whether to read again and the Alfonsos whose stored places
    /// changed, not the requests or confirmations kept for later reads.
    pub fn apply_observed(
        &mut self,
        asked: Vec<(String, String)>,
        rows: Option<Vec<Place>>,
    ) -> (bool, Vec<String>) {
        let Some(rows) = rows else {
            for key in &asked {
                self.pending.remove(key);
            }
            return (false, Vec::new());
        };
        let mut read: HashMap<String, Place> = rows
            .into_iter()
            .map(|place| (place.agent_id.clone(), place))
            .collect();
        let mut due = false;
        let mut places_changed = Vec::new();
        for request in asked {
            let changed = self.pending.remove(&request).unwrap_or(false);
            let (agent, key) = request;
            let place = match read.remove(&agent) {
                Some(place) if place.stale => {
                    let confirmed = self.by_agent.get(&agent).is_some_and(|held| !held.stale);
                    self.unconfirmed.insert(agent.clone());
                    if confirmed {
                        None
                    } else {
                        Some((place.status != "held_elsewhere").then_some(place))
                    }
                }
                Some(place) => {
                    self.unconfirmed.remove(&agent);
                    Some(Some(place))
                }
                None => {
                    self.unconfirmed.remove(&agent);
                    Some(None)
                }
            };
            if let Some(place) = place
                && self.by_agent.get(&agent) != place.as_ref()
            {
                places_changed.push(agent.clone());
                match place {
                    Some(place) => self.by_agent.insert(agent.clone(), place),
                    None => self.by_agent.remove(&agent),
                };
            }
            if changed {
                due = true;
            } else {
                self.read_for.insert(agent, key);
            }
        }
        (due, places_changed)
    }

    /// Whether a later read of the unconfirmed answers should be started
    /// now: some answer is unconfirmed and no such read is on its way. The
    /// caller then waits a while and calls [`retry`](Self::retry).
    pub fn retry_due(&mut self) -> bool {
        let due = !self.unconfirmed.is_empty() && !self.retrying;
        self.retrying |= due;
        due
    }

    /// Forgets that the unconfirmed Alfonsos were read, so the next
    /// [`want`](Self::want) asks for them again.
    pub fn retry(&mut self) {
        self.retrying = false;
        for agent in self.unconfirmed.drain() {
            self.read_for.remove(&agent);
        }
    }
}

/// What entorhinal's `node.self` says of this computer; `author` and
/// `sharing` aren't read.
#[derive(Deserialize)]
struct ThisNode {
    /// Null while sharing between computers is off, or before it is named.
    display_name: Option<String>,
}

/// This computer's name in a `node.self` reply, when it has one.
fn name_in(body: &[u8]) -> Option<String> {
    decode::<ThisNode>(body)
        .ok()?
        .display_name
        .filter(|name| !name.trim().is_empty())
}

/// This computer's display name among the computers that share an identity
/// log, when sharing is on and it has a name; none otherwise, so the rail says
/// "This computer". An error when entorhinal didn't answer or refused; one too
/// old to know this request always refuses it.
pub async fn this_computer(consumer: &SubcConsumer) -> Result<Option<String>, String> {
    let (target, identity, body) = request(Op::NodeSelf, &serde_json::json!({}));
    super::call(consumer, target, identity, body, call_options())
        .await
        .map(|bytes| name_in(&bytes))
        .map_err(|error| error.to_string())
}

/// Reads this computer's name with `read` now, again for each notice in
/// `changed`, and after a failure once its pause ends, which grows as
/// [`super::retry_wait`] says. `named` takes each answer, and says whether
/// anyone still wants the name. Notices that come during a read are one more
/// read, however many they are.
pub async fn follow_this_computer<R>(
    mut read: impl FnMut() -> R,
    mut changed: mpsc::UnboundedReceiver<()>,
    mut named: impl FnMut(Option<String>) -> bool,
) where
    R: Future<Output = Result<Option<String>, String>>,
{
    let (mut failures, mut last_failure) = (0u32, None);
    loop {
        while changed.try_recv().is_ok() {}
        let pause = match read().await {
            Ok(name) => {
                (failures, last_failure) = (0, None);
                if !named(name) {
                    return;
                }
                None
            }
            Err(reason) => {
                failures = failures.saturating_add(1);
                if last_failure.as_ref() != Some(&reason) {
                    log_line!("places: this computer's name is not known: {reason}");
                    last_failure = Some(reason);
                }
                Some(super::retry_wait(failures))
            }
        };
        let paused = async {
            match pause {
                Some(pause) => tokio::time::sleep(pause).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            notice = changed.recv() => if notice.is_none() { return },
            () = paused => {}
        }
    }
}

/// The agents and residences a read asked for, and the places it got, or
/// `None` when the read failed.
pub type Answer = (Vec<(String, String)>, Option<Vec<Place>>);

/// One notice of Entorhinal's location watch. Only its `kind` is read, to
/// tell a notice from other bytes: the notice's cursor isn't kept, because a
/// watch opened without one starts with a notice, and a notice of any kind
/// leads to the same full read.
#[derive(Deserialize)]
struct Notice {
    #[serde(rename = "kind")]
    _kind: String,
}

/// Even a notice this app doesn't understand can mean a place has changed.
pub(super) fn signal_change(
    body: &[u8],
    tx: &mpsc::UnboundedSender<()>,
    last_unreadable: &mut Option<String>,
) -> Result<(), mpsc::error::SendError<()>> {
    if let Err(error) = serde_json::from_slice::<Notice>(body) {
        let reason = error.to_string();
        if last_unreadable.as_ref() != Some(&reason) {
            log_line!("places: a watch notice this app cannot read: {reason}");
            *last_unreadable = Some(reason);
        }
    }
    tx.send(())
}

/// Follows Entorhinal's location notices, which carry no places themselves.
/// The first notice after each open covers changes made while the watch was
/// closed, so there is no cursor to resume from.
pub async fn follow_changes(consumer: Arc<SubcConsumer>, tx: mpsc::UnboundedSender<()>) {
    let (mut failures, mut last_failure, mut last_unreadable) = (0u32, None, None);
    loop {
        let (target, identity, body) = request(Op::AgentWhereWatch, &serde_json::json!({}));
        let options = SubscribeOptions {
            event_buffer: 16,
            ..Default::default()
        };
        let ended = tokio::select! {
            () = tx.closed() => return,
            result = async {
                let mut subscription = consumer.subscribe(target, identity, body, options).await?;
                while let Some(bytes) = subscription.events().recv().await {
                    failures = 0;
                    if last_failure.take().is_some() {
                        log_line!("places: following again");
                    }
                    if signal_change(&bytes, &tx, &mut last_unreadable).is_err() {
                        return Ok(());
                    }
                }
                super::ended(&mut subscription).await
            } => result,
        };
        let pause = match ended {
            Ok(()) => super::REOPEN_AFTER,
            Err(error) => {
                failures = failures.saturating_add(1);
                if !super::watch_route_dead("entorhinal", &error) {
                    let reason = error.to_string();
                    if last_failure.as_ref() != Some(&reason) {
                        log_line!("places: the watch ended: {reason}");
                        last_failure = Some(reason);
                    }
                }
                super::retry_wait(failures)
            }
        };
        tokio::select! {
            () = tx.closed() => return,
            () = tokio::time::sleep(pause) => {}
        }
    }
}

/// Reads each batch asked for.
pub async fn answer_reads(
    consumer: Arc<SubcConsumer>,
    mut asks: mpsc::UnboundedReceiver<Vec<(String, String)>>,
    answers: mpsc::UnboundedSender<Answer>,
) {
    while let Some(batch) = asks.recv().await {
        let ids: Vec<&str> = batch.iter().map(|(agent, _)| agent.as_str()).collect();
        let (target, identity, body) =
            request(Op::AgentWhereMany, &serde_json::json!({ "agentIds": ids }));
        let rows = match super::call(&consumer, target, identity, body, call_options()).await {
            Ok(bytes) => match decode::<Reply>(&bytes) {
                Ok(reply) => Some(rows(reply.agents)),
                Err(error) => {
                    log_line!("places: a reply this app cannot read: {error}");
                    None
                }
            },
            Err(error) => {
                log_line!("places: {error}");
                None
            }
        };
        if answers.send((batch, rows)).is_err() {
            return;
        }
    }
}

/// The rows this app can read; each one it cannot is reported and skipped.
pub(super) fn rows(agents: Vec<Value>) -> Vec<Place> {
    agents
        .into_iter()
        .filter_map(|row| match serde_json::from_value::<Place>(row.clone()) {
            Ok(place) => Some(place),
            Err(error) => {
                let id = row.get("agent_id").and_then(Value::as_str).unwrap_or("?");
                log_line!("places: skipped a row this app cannot read, {id}: {error}");
                None
            }
        })
        .collect()
}

/// Confirm the file named by a finished archive, without assuming that
/// the id used to follow its progress is the file's id.
pub async fn archive_at(conn: &super::conn::Conn, agent: &str) -> Option<String> {
    let result = conn
        .call(
            Op::AgentWhereMany,
            &serde_json::json!({"agentIds": [agent]}),
            call_options(),
        )
        .await;
    archive_at_reply(agent, result.ok()?.as_slice())
}

pub fn archive_at_reply(agent: &str, bytes: &[u8]) -> Option<String> {
    let reply: Reply = decode(bytes).ok()?;
    rows(reply.agents)
        .into_iter()
        .find(|place| place.agent_id == agent && place.is_archived())?
        .archive_id
        .filter(|id| !id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reply of one of entorhinal's recorded `agent.where` or
    /// `agent.where_many` calls, as the app's decoder reads it.
    fn reply(sample: &str, index: usize) -> Vec<u8> {
        let records: Value = serde_json::from_str(sample).unwrap();
        serde_json::to_vec(&records[index]["reply"]).unwrap()
    }

    #[test]
    fn both_location_watch_frames_signal_a_read() {
        let sample = fixture!("fleet-watch-v1/where-watch-hub.json");
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut unreadable = None;
        let mut frames = 0;
        for suffix in sample.split("\"body\":").skip(1) {
            // Locate the end of the value but pass the original bytes, as
            // received by the watch, rather than re-serializing the body.
            let suffix = suffix.trim_start();
            let mut json = serde_json::Deserializer::from_str(suffix).into_iter::<Value>();
            json.next().expect("a frame body").expect("valid JSON");
            let body = &suffix.as_bytes()[..json.byte_offset()];
            signal_change(body, &tx, &mut unreadable).unwrap();
            assert_eq!(rx.try_recv(), Ok(()));
            assert!(rx.try_recv().is_err(), "one signal per frame");
            assert!(unreadable.is_none(), "the frame is a bare notice");
            frames += 1;
        }
        assert_eq!(frames, 2);
    }

    #[test]
    fn unknown_and_unreadable_location_notices_also_signal_a_read() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut unreadable = None;
        signal_change(br#"{"kind":"future-kind"}"#, &tx, &mut unreadable).unwrap();
        assert_eq!(rx.try_recv(), Ok(()));
        assert!(rx.try_recv().is_err());
        assert!(unreadable.is_none(), "an unknown kind is still a notice");

        signal_change(br#"{}"#, &tx, &mut unreadable).unwrap();
        assert_eq!(rx.try_recv(), Ok(()));
        assert!(rx.try_recv().is_err());
        assert!(unreadable.is_some(), "a body without a kind is unreadable");
    }

    /// The sample asks for three ids, the last one unknown to entorhinal.
    #[test]
    fn a_read_names_each_known_alfonso_s_place_and_leaves_out_an_unknown_one() {
        let body = reply(fixture!("agent-sessions-v1/where-many-hub-mixed.json"), 0);
        let read = rows(decode::<Reply>(&body).unwrap().agents);
        let by: HashMap<&str, &Place> = read.iter().map(|p| (p.agent_id.as_str(), p)).collect();
        assert_eq!(by.len(), 2, "the unknown id has no row");
        let away = by["agent_0000000000000041"];
        assert_eq!(
            (
                away.status.as_str(),
                away.holder_name.as_deref(),
                away.stale
            ),
            ("held_elsewhere", Some("Workshop machine"), false)
        );
        assert_eq!(by["agent_0000000000000040"].status, "held_here");
    }

    /// An archived Alfonso runs on no computer, so its row names none. The
    /// computer that wrote its archive file is a separate fact, kept apart
    /// from the holder a running Alfonso's row names.
    #[test]
    fn an_archived_alfonso_s_place_is_read_and_names_no_computer() {
        let body = reply(fixture!("agent-sessions-v1/where-many-archived.json"), 0);
        let read = rows(decode::<Reply>(&body).unwrap().agents);
        let by: HashMap<&str, &Place> = read.iter().map(|p| (p.agent_id.as_str(), p)).collect();
        assert_eq!(by.len(), 3, "the archived row was set aside");
        let archived = by["agent_0000000000000042"];
        assert_eq!(
            (
                archived.status.as_str(),
                archived.holder_name.as_deref(),
                archived.holder_box.as_deref(),
                archived.stale
            ),
            ("archived", None, None, false)
        );
        assert_eq!(by["agent_0000000000000040"].status, "held_here");
        assert_eq!(by["agent_0000000000000041"].status, "held_elsewhere");
        assert_eq!(
            archived.archive_id.as_deref(),
            Some("11223344556677889900aabbccddeeff")
        );

        let mut agent = crate::dnd::test_agent();
        agent.harness = "opencode".into();
        agent.place = Some(archived.clone());
        assert_eq!(agent.computer_chip(Some("mac-garden")), None);

        let single = reply(fixture!("agent-sessions-v1/where-archived.json"), 0);
        let single = decode::<Place>(&single).unwrap();
        assert_eq!(single.status, "archived");
        assert_eq!(single.archive_id, archived.archive_id);
        for place in [&single, archived] {
            assert_eq!(
                place.archived_on.as_deref(),
                Some("fedcba9876543210fedcba9876543210")
            );
            assert_eq!(place.archived_on_name, None);
        }
    }

    #[test]
    fn archived_placement_retains_the_name_of_the_computer_that_wrote_the_file() {
        let trace: Value =
            serde_json::from_str(fixture!("agent-archive-v1/roundtrip.json")).unwrap();
        let archived = trace
            .as_array()
            .unwrap()
            .iter()
            .find(|row| {
                row["op"] == "agent.where" && row["reply"]["result"]["status"] == "archived"
            })
            .unwrap();
        let body = serde_json::to_vec(&archived["reply"]).unwrap();
        let place: Place = decode(&body).unwrap();
        assert!(place.is_archived());
        assert_eq!(
            place.archived_on.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(place.archived_on_name.as_deref(), Some("Computer A"));
        assert_eq!(place.holder_box, None);
        assert_eq!(place.holder_name, None);
    }

    const AWAY_BOX: &str = "0123456789abcdef0123456789abcdef";

    fn mixed_places() -> (Place, Place) {
        let body = reply(fixture!("agent-sessions-v1/where-many-hub-mixed.json"), 0);
        let [here, away] = rows(decode::<Reply>(&body).unwrap().agents)
            .try_into()
            .unwrap();
        (here, away)
    }

    #[test]
    fn repeated_places_keep_the_same_claims() {
        let (place, _) = mixed_places();
        let asked = vec![(place.agent_id.clone(), "broca/home/active".into())];
        let mut held = Places::default();
        assert_eq!(
            held.apply_observed(asked.clone(), Some(vec![place.clone()])),
            (false, vec![place.agent_id.clone()])
        );
        assert_eq!(
            held.apply_observed(asked.clone(), Some(vec![place.clone()])),
            (false, vec![])
        );
        assert_eq!(held.by_agent.get(&place.agent_id), Some(&place));
        assert_eq!(
            held.apply_observed(asked.clone(), Some(vec![])),
            (false, vec![place.agent_id.clone()])
        );
        assert_eq!(held.apply_observed(asked, Some(vec![])), (false, vec![]));
        assert!(held.by_agent.is_empty());
    }

    #[test]
    fn only_a_unique_paired_box_id_for_held_elsewhere_selects_the_holder() {
        let (mut here, mut away) = mixed_places();
        assert_eq!(away.holder_box.as_deref(), Some(AWAY_BOX));
        let paired = PairedComputer {
            fingerprint: "paired-a",
            box_id: Some(AWAY_BOX),
        };
        assert_eq!(holder_fingerprint(Some(&away), [paired]), Some("paired-a"));
        assert_eq!(holder_fingerprint(None, [paired]), None);
        here.holder_box = Some(AWAY_BOX.into());
        assert_eq!(holder_fingerprint(Some(&here), [paired]), None);
        for status in ["unclaimed", "future_status"] {
            here.status = status.into();
            assert_eq!(holder_fingerprint(Some(&here), [paired]), None);
        }
        let fingerprint_only = PairedComputer {
            fingerprint: AWAY_BOX,
            box_id: Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        };
        assert_eq!(holder_fingerprint(Some(&away), [fingerprint_only]), None);
        let missing_box = PairedComputer {
            fingerprint: AWAY_BOX,
            box_id: None,
        };
        assert_eq!(holder_fingerprint(Some(&away), [missing_box]), None);
        for invalid in [
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdeF",
            "0123456789abcdef0123456789abcdeg",
            "engram:0123456789abcdef0123456789abcdef",
        ] {
            away.holder_box = Some(invalid.into());
            let paired = PairedComputer {
                fingerprint: "paired-a",
                box_id: Some(invalid),
            };
            assert_eq!(
                holder_fingerprint(Some(&away), [paired]),
                None,
                "accepted {invalid}"
            );
        }
        away.holder_box = None;
        assert_eq!(holder_fingerprint(Some(&away), [paired]), None);
        let mut reply = serde_json::json!({
            "agent_id": "agent_a", "status": "held_elsewhere", "stale": false,
            "holder": AWAY_BOX, "holder_name": null
        });
        let read = |reply: &Value| serde_json::from_value::<Place>(reply.clone()).unwrap();
        assert_eq!(remote_box(&read(&reply)), None);
        assert_eq!(holder_fingerprint(Some(&read(&reply)), [paired]), None);
        reply["holder_box"] = serde_json::json!(AWAY_BOX);
        assert_eq!(
            holder_fingerprint(Some(&read(&reply)), [paired]),
            Some("paired-a")
        );
    }

    #[test]
    fn two_paired_computers_with_the_same_box_id_do_not_select_a_holder() {
        let (_, away) = mixed_places();
        let paired = ["paired-a", "paired-b"].map(|fingerprint| PairedComputer {
            fingerprint,
            box_id: Some(AWAY_BOX),
        });
        assert_eq!(holder_fingerprint(Some(&away), paired), None);
    }

    /// A computer holding an agent may have no recorded name, and a record
    /// written before the computers shared a hub names its holder as
    /// `engram:` plus an id. Either reads as held elsewhere, by a computer
    /// the app doesn't name.
    #[test]
    fn a_holder_with_no_recorded_name_reads_as_held_elsewhere_unnamed() {
        let body = reply(fixture!("agent-sessions-v1/where-many-hub.json"), 0);
        let read = rows(decode::<Reply>(&body).unwrap().agents);
        assert_eq!(read.len(), 2);
        for place in &read {
            assert_eq!(
                (
                    place.status.as_str(),
                    place.holder_name.as_deref(),
                    place.stale
                ),
                ("held_elsewhere", None, false),
                "{}",
                place.agent_id
            );
        }
    }

    /// While an agent moves, its status still says who holds it: this
    /// computer at the source, the other one at the receiver. The chip says
    /// the move on both sides, never "Lives on". The third sample is a move
    /// a module holds up, which adds its reason to `moving`; the app doesn't
    /// read the reason, and the move reads as any other.
    #[test]
    fn a_move_names_its_side_and_the_other_computer() {
        for (sample, status, side, peer, chip) in [
            (
                fixture!("agent-sessions-v1/where-moving-hub-source.json"),
                "held_here",
                "source",
                "Studio",
                "Moving to Studio",
            ),
            (
                fixture!("agent-sessions-v1/where-moving-hub-receiver.json"),
                "held_elsewhere",
                "receiver",
                "Workshop",
                "Coming from Workshop",
            ),
            (
                fixture!("agent-sessions-v1/where-moving-hold-message.json"),
                "held_here",
                "source",
                "Studio",
                "Moving to Studio",
            ),
        ] {
            let body = reply(sample, 0);
            let mut row: Value = decode(&body).unwrap();
            row["agent_id"] = "agent_0000000000000040".into();
            let place: Place = serde_json::from_value(row).unwrap();
            assert_eq!(place.status, status);
            let moving = place.moving.clone().expect("a move is open");
            assert_eq!(
                (moving.side.as_str(), moving.peer_name.as_deref()),
                (side, Some(peer))
            );
            let mut agent: crate::model::Agent = serde_json::from_value(serde_json::json!({
                "id": "agent_0000000000000040", "tint": "", "project": "",
                "harness": "opencode2", "status": "", "accent": "", "model": "",
                "mc": false, "state": "idle", "since": 0
            }))
            .unwrap();
            agent.place = Some(place);
            let (words, _) = agent.computer_chip(None).expect("a chip");
            assert_eq!(words.as_deref(), Some(chip));
        }
    }

    /// In the seconds after entorhinal starts it hasn't confirmed anything
    /// with the other computers. The sample's second read answers then, for
    /// an agent this computer holds and one another computer holds. The
    /// confirmed read that follows settles both.
    #[test]
    fn entorhinal_s_answers_at_its_start_are_read_again_until_confirmed() {
        let agents = |sample: &str, index: usize| {
            rows(decode::<Reply>(&reply(sample, index)).unwrap().agents)
        };
        let asked = || {
            ["agent_0000000000000040", "agent_0000000000000041"]
                .map(|agent| (agent.to_string(), "opencode2/s/active".to_string()))
                .to_vec()
        };
        let mut places = Places::default();

        let early = agents(fixture!("agent-sessions-v1/where-many-hub-startup.json"), 1);
        assert!(early.iter().all(|place| place.stale));
        places.apply(asked(), Some(early));
        let here = &places.by_agent["agent_0000000000000040"];
        assert_eq!((here.status.as_str(), here.stale), ("held_here", true));
        assert!(
            !places.by_agent.contains_key("agent_0000000000000041"),
            "an unconfirmed \"held on another computer\" places nothing"
        );
        assert!(places.retry_due(), "both are read again");

        places.retry();
        let settled = agents(fixture!("agent-sessions-v1/where-many-hub-mixed.json"), 0);
        places.apply(asked(), Some(settled));
        let here = &places.by_agent["agent_0000000000000040"];
        assert_eq!((here.status.as_str(), here.stale), ("held_here", false));
        assert_eq!(
            places.by_agent["agent_0000000000000041"]
                .holder_name
                .as_deref(),
            Some("Workshop machine")
        );
        assert!(!places.retry_due(), "nothing is left to confirm");
    }

    #[test]
    fn this_computer_has_a_name_only_when_sharing_gives_one() {
        let sample = fixture!("agent-sessions-v1/node-self.json");
        let names: Vec<Option<String>> = (0..3).map(|i| name_in(&reply(sample, i))).collect();
        assert_eq!(names, [None, Some("Workshop machine".into()), None]);
    }

    /// The name is asked for again when a notice comes and after a failure,
    /// so one that failed as the app started, or was given later, shows.
    #[tokio::test(start_paused = true)]
    async fn this_computers_name_is_read_again_after_a_failure_and_a_notice() {
        use std::time::Duration;

        let answers = std::sync::Mutex::new(std::collections::VecDeque::from([
            Err("restarting".to_string()),
            Err("restarting".to_string()),
            Ok(None),
            Ok(Some("Workshop machine".to_string())),
            Ok(Some("Studio".to_string())),
        ]));
        let start = tokio::time::Instant::now();
        let reads = std::sync::Mutex::new(Vec::new());
        let (notice, changed) = mpsc::unbounded_channel();
        let (tx, mut names) = mpsc::unbounded_channel();
        let follow = follow_this_computer(
            || {
                reads.lock().unwrap().push(start.elapsed().as_secs());
                std::future::ready(
                    answers
                        .lock()
                        .unwrap()
                        .pop_front()
                        .expect("one read too many"),
                )
            },
            changed,
            |name| tx.send(name).is_ok(),
        );
        let script = async {
            assert_eq!(names.recv().await, Some(None), "sharing gives no name yet");
            // A burst during one read, or before it, is one more read.
            notice.send(()).unwrap();
            notice.send(()).unwrap();
            assert_eq!(names.recv().await, Some(Some("Workshop machine".into())));
            tokio::time::sleep(Duration::from_secs(3_600)).await;
            notice.send(()).unwrap();
            assert_eq!(names.recv().await, Some(Some("Studio".into())));
            drop(notice);
        };
        // The clock is the test's own, so a read that never comes ends this at once.
        let both = async { tokio::join!(follow, script) };
        tokio::time::timeout(Duration::from_secs(10_000), both)
            .await
            .expect("the name wasn't read again");
        // Two failures wait 30 and 60 seconds; an answer waits for a notice.
        assert_eq!(*reads.lock().unwrap(), [0, 30, 90, 90, 3_690]);
    }

    #[test]
    fn a_never_moved_alfonso_is_unclaimed_with_no_holder() {
        let body = reply(fixture!("agent-sessions-v1/where-sharing-off.json"), 0);
        let mut row: Value = decode(&body).unwrap();
        row["agent_id"] = "agent_0000000000000105".into();
        let place: Place = serde_json::from_value(row).unwrap();
        assert_eq!(
            (
                place.status.as_str(),
                place.holder_name,
                place.holder_box,
                place.moving
            ),
            ("unclaimed", None, None, None)
        );
    }

    #[test]
    fn a_fleet_update_reads_an_alfonso_again_only_if_its_residence_changes() {
        let mut places = Places::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        places.connect(tx);
        let pair = |key: &str| vec![("agent_a".to_string(), key.to_string())];
        let place = || Place {
            agent_id: "agent_a".into(),
            status: "unclaimed".into(),
            holder_name: None,
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };
        places.want_for(pair("none"));
        let asked = rx.try_recv().expect("a new Fonso is read");
        // Asked and not answered, it isn't asked twice.
        places.want_for(pair("none"));
        assert!(rx.try_recv().is_err());
        // A failed read is forgotten, so the next change asks again.
        places.apply(asked, None);
        places.want_for(pair("none"));
        let asked = rx.try_recv().expect("read again after a failed read");
        places.apply(asked, Some(vec![place()]));
        assert!(places.by_agent.contains_key("agent_a"));
        // Read, it isn't read again while its residence stays.
        places.want_for(pair("none"));
        assert!(rx.try_recv().is_err(), "read again with nothing changed");
        // A new residence, as a move gives it, reads it again; a read that
        // leaves it out forgets its place.
        places.want_for(pair("opencode2/s/active"));
        let asked = rx.try_recv().expect("read again for a new residence");
        places.apply(asked, Some(Vec::new()));
        assert!(!places.by_agent.contains_key("agent_a"));
    }

    #[test]
    fn a_notice_reads_an_alfonso_again_with_unchanged_residence() {
        let mut fleet = Fleet::default();
        fleet.replace(vec![
            serde_json::from_value(serde_json::json!({
                "agentId": "agent_a", "displayName": "Ada", "tag": "", "labels": [], "role": "head"
            }))
            .unwrap(),
        ]);
        let residences = Residences::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut places = Places::default();
        places.connect(tx);

        places.want(&fleet, &residences);
        let asked = rx.try_recv().expect("an initial read");
        assert!(!places.apply(asked.clone(), Some(Vec::new())));
        places.want(&fleet, &residences);
        assert!(rx.try_recv().is_err(), "already read at this residence");

        places.read_again();
        places.want(&fleet, &residences);
        assert_eq!(rx.try_recv(), Ok(asked));
    }

    #[test]
    fn a_notice_during_a_read_leaves_its_answer_due_one_follow_up() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut places = Places::default();
        places.connect(tx);
        let wanted = vec![("agent_a".into(), "none".into())];
        let place = |holder: &str| Place {
            agent_id: "agent_a".into(),
            status: "held_elsewhere".into(),
            holder_name: Some(holder.into()),
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };

        places.want_for(wanted.clone());
        let asked = rx.try_recv().expect("an initial read");
        places.read_again();
        places.want_for(wanted.clone());
        assert!(rx.try_recv().is_err(), "the first read is still pending");

        let due = places.apply(asked, Some(vec![place("Workshop")]));
        assert_eq!(
            places.by_agent["agent_a"].holder_name.as_deref(),
            Some("Workshop")
        );
        assert!(due, "a notice during the read leaves a follow-up due");
        places.want_for(wanted.clone());
        let asked = rx.try_recv().expect("the follow-up read");
        assert!(!places.apply(asked, Some(vec![place("Studio")])));
        assert_eq!(
            places.by_agent["agent_a"].holder_name.as_deref(),
            Some("Studio")
        );
        places.want_for(wanted);
        assert!(rx.try_recv().is_err(), "the follow-up settles the place");
    }

    #[test]
    fn a_failed_read_after_a_notice_does_not_request_a_follow_up() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut places = Places::default();
        places.connect(tx);
        let wanted = vec![("agent_a".into(), "none".into())];

        places.want_for(wanted.clone());
        let asked = rx.try_recv().expect("an initial read");
        places.read_again();
        places.want_for(wanted.clone());
        assert!(rx.try_recv().is_err(), "the first read is still pending");

        assert!(
            !places.apply(asked, None),
            "a failure cannot trigger a read"
        );
        places.want_for(wanted.clone());
        assert_eq!(rx.try_recv(), Ok(wanted), "the next change can ask again");
    }

    /// A place held from before is no answer to a new question.
    #[test]
    fn asking_again_is_answered_only_by_a_confirmed_read_made_since() {
        let mut places = Places::default();
        let (place, _) = mixed_places();
        let agent = place.agent_id.clone();
        let residences = Residences::default();
        places.refresh(&residences, &agent);
        assert_eq!(places.looked_up(&agent), LookedUp::Unanswered, "no reader");
        let (tx, mut rx) = mpsc::unbounded_channel();
        places.connect(tx);
        places.refresh(&residences, &agent);
        assert_eq!(places.looked_up(&agent), LookedUp::Asking);
        // Asked again meanwhile: the read on its way may be from before.
        places.refresh(&residences, &agent);
        let asked = rx.try_recv().unwrap();
        assert!(places.apply(asked, Some(vec![place.clone()])));
        assert_eq!(places.looked_up(&agent), LookedUp::Unanswered);
        for (rows, went) in [
            (Some(vec![place.clone()]), LookedUp::Answered),
            (None, LookedUp::Unanswered),
            (
                Some(vec![Place {
                    stale: true,
                    ..place.clone()
                }]),
                LookedUp::Unanswered,
            ),
            (Some(Vec::new()), LookedUp::Answered),
        ] {
            places.refresh(&residences, &agent);
            let asked = rx.try_recv().unwrap();
            places.apply(asked, rows);
            assert_eq!(places.looked_up(&agent), went);
        }
    }

    /// An answer Entorhinal hasn't confirmed is never the last word. At its
    /// start Entorhinal has answered "held on another computer" for Alfonsos
    /// this computer holds; kept until their residence next changed, that
    /// answer would stay for hours.
    #[test]
    fn an_unconfirmed_answer_is_read_again_and_never_replaces_a_confirmed_one() {
        let mut places = Places::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        places.connect(tx);
        let pair = || vec![("agent_a".to_string(), "opencode2/s/active".to_string())];
        let place = |status: &str, stale: bool| Place {
            agent_id: "agent_a".into(),
            status: status.into(),
            holder_name: None,
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale,
            moving: None,
        };
        let mut read = |places: &mut Places, answer: Place| {
            places.want_for(pair());
            let asked = rx.try_recv().expect("the Fonso is read");
            places.apply(asked, Some(vec![answer]));
        };

        // Unconfirmed and elsewhere, with nothing confirmed: no place, and
        // one later read is due.
        read(&mut places, place("held_elsewhere", true));
        assert!(!places.by_agent.contains_key("agent_a"));
        assert!(places.retry_due());
        assert!(!places.retry_due(), "one later read at a time");

        // The later read is confirmed: the place is kept and nothing more
        // is due.
        places.retry();
        read(&mut places, place("held_here", false));
        assert_eq!(places.by_agent["agent_a"].status, "held_here");
        assert!(!places.retry_due());

        // An unconfirmed answer after that leaves the confirmed place and
        // is read again.
        places.read_for.clear();
        read(&mut places, place("held_elsewhere", true));
        assert_eq!(
            (
                places.by_agent["agent_a"].status.as_str(),
                places.by_agent["agent_a"].stale
            ),
            ("held_here", false)
        );
        assert!(places.retry_due());

        // With nothing confirmed, an unconfirmed "here" is shown meanwhile.
        let mut fresh = Places::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        fresh.connect(tx);
        fresh.want_for(pair());
        let asked = rx.try_recv().unwrap();
        fresh.apply(asked, Some(vec![place("held_here", true)]));
        assert_eq!(fresh.by_agent["agent_a"].status, "held_here");
        assert!(fresh.retry_due());
    }
}
