//! Each Alfonso's stored creature genome, from entorhinal's
//! `agent.avatar_read`.
//!
//! The fleet identity names each Alfonso's creature by fingerprint, without
//! its genome. When a fingerprint appears that the app holds no genome for,
//! the app reads that Alfonso's genome, at most 64 Alfonsos per read as
//! entorhinal allows. A genome is read once per fingerprint, so a quiet fleet
//! reads none. One entorhinal leaves out of its answer isn't asked for again
//! until its fingerprint changes, and a read that failed goes again after a
//! pause ([`AskAgain`]).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Instant,
};

use cortexkit_agent_identity::Presence;
use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc;

use super::ask_again::AskAgain;
use super::fleet::Fleet;
use super::{Op, call_options, decode, request};

/// The most Alfonsos one `agent.avatar_read` may name.
const PER_READ: usize = 64;

/// A stored genome as entorhinal sends it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredGenome {
    pub agent_id: String,
    /// Hex-encoded genome bytes.
    pub genome: String,
    #[serde(rename = "type")]
    pub avatar_type: String,
    /// Which generator draws the genome. A row without it cannot be drawn:
    /// guessing a version could draw a different creature than the stored
    /// one.
    pub version: Option<u32>,
}

#[derive(Deserialize)]
struct Reply {
    /// Rows only for the Alfonsos that have a creature; the others are left
    /// out.
    avatars: Vec<Value>,
}

/// Genomes by agent id, with the fingerprint each was read for.
#[derive(Default)]
pub struct Genomes {
    pub by_agent: HashMap<String, (String, StoredGenome)>,
    /// Asked for and not yet answered, by agent id and fingerprint.
    pending: HashSet<(String, String)>,
    /// Those whose read failed, and when each goes again.
    again: AskAgain<(String, String), Instant>,
    /// Answered with no genome this app can read: asking again would bring
    /// the same answer.
    left_out: HashSet<(String, String)>,
    asks: Option<mpsc::UnboundedSender<Vec<(String, String)>>>,
}

impl Genomes {
    /// Connects the reads to their follower ([`answer_reads`]), which takes
    /// batches of agent ids and fingerprints to read.
    pub fn connect(&mut self, asks: mpsc::UnboundedSender<Vec<(String, String)>>) {
        self.asks = Some(asks);
    }

    /// Asks for the genome of every creature `fleet` names that isn't held,
    /// already asked for or left out of an answer, in reads of at most
    /// [`PER_READ`]. The app calls it after everything that arrives, a
    /// refusal of these reads included.
    pub fn want_missing(&mut self, fleet: &Fleet) {
        self.want_missing_at(fleet, Instant::now());
    }

    fn want_missing_at(&mut self, fleet: &Fleet, now: Instant) {
        let named: HashSet<(String, String)> = fleet
            .agents
            .values()
            .filter_map(|agent| match &agent.avatar {
                Presence::Present(avatar) => {
                    Some((agent.agent_id.clone(), avatar.fingerprint.clone()))
                }
                _ => None,
            })
            .collect();
        self.left_out.retain(|key| named.contains(key));
        self.again.retain(|key| named.contains(key));
        let Some(asks) = &self.asks else { return };
        let mut missing: Vec<(String, String)> = named
            .into_iter()
            .filter(|key| {
                let (agent, fingerprint) = key;
                let held = self
                    .by_agent
                    .get(agent)
                    .is_some_and(|(held, _)| held == fingerprint);
                !held
                    && !self.pending.contains(key)
                    && !self.left_out.contains(key)
                    && self.again.may_ask(key, now)
            })
            .collect();
        missing.sort_unstable();
        for batch in missing.chunks(PER_READ) {
            if asks.send(batch.to_vec()).is_ok() {
                self.pending.extend(batch.iter().cloned());
            }
        }
    }

    /// The link the reads go over is another one: those that failed go at
    /// the next [`Self::want_missing`].
    pub fn link_changed(&mut self) {
        self.again.all_at_once();
    }

    /// How long until a read that failed may go again.
    pub fn asks_again_in(&self) -> Option<std::time::Duration> {
        let next = self.again.next()?;
        Some(next.saturating_duration_since(Instant::now()))
    }

    /// Applies a read of the genomes `asked` for: the rows read, or `None`
    /// when it failed, so that it goes again after a pause. Returns whether a
    /// held genome or its fingerprint changed.
    pub fn apply(&mut self, asked: Vec<(String, String)>, rows: Option<Vec<StoredGenome>>) -> bool {
        self.apply_at(asked, rows, Instant::now())
    }

    fn apply_at(
        &mut self,
        asked: Vec<(String, String)>,
        rows: Option<Vec<StoredGenome>>,
        now: Instant,
    ) -> bool {
        for key in &asked {
            self.pending.remove(key);
        }
        let Some(rows) = rows else {
            for key in asked {
                self.again.failed(key, now);
            }
            return false;
        };
        for key in &asked {
            self.again.answered(key);
            if !rows.iter().any(|row| row.agent_id == key.0) {
                self.left_out.insert(key.clone());
            }
        }
        let fingerprints: HashMap<&str, &str> = asked
            .iter()
            .map(|(agent, fingerprint)| (agent.as_str(), fingerprint.as_str()))
            .collect();
        let rows: HashMap<_, _> = rows
            .into_iter()
            .filter_map(|row| {
                let &fingerprint = fingerprints.get(row.agent_id.as_str())?;
                Some((row.agent_id.clone(), (fingerprint, row)))
            })
            .collect();
        let mut changed = false;
        for (id, (fingerprint, row)) in rows {
            if self
                .by_agent
                .get(&id)
                .is_some_and(|(held_fp, held)| held_fp == fingerprint && *held == row)
            {
                continue;
            }
            self.by_agent.insert(id, (fingerprint.to_owned(), row));
            changed = true;
        }
        changed
    }
}

/// The agents and fingerprints a read asked for, and the rows it got, or
/// `None` when the read failed.
type Answer = (Vec<(String, String)>, Option<Vec<StoredGenome>>);

/// Reads each batch asked for.
pub async fn answer_reads(
    consumer: Arc<SubcConsumer>,
    mut asks: mpsc::UnboundedReceiver<Vec<(String, String)>>,
    answers: mpsc::UnboundedSender<Answer>,
) {
    while let Some(batch) = asks.recv().await {
        let ids: Vec<&str> = batch.iter().map(|(agent, _)| agent.as_str()).collect();
        let (target, identity, body) =
            request(Op::AgentAvatarRead, &serde_json::json!({ "agentIds": ids }));
        let rows = match super::call(&consumer, target, identity, body, call_options()).await {
            Ok(bytes) => match decode::<Reply>(&bytes) {
                Ok(reply) => Some(rows_for(&batch, reply.avatars)),
                Err(error) => {
                    log_line!("avatars: a reply this app cannot read: {error}");
                    None
                }
            },
            Err(error) => {
                log_line!("avatars: {error}");
                None
            }
        };
        if answers.send((batch, rows)).is_err() {
            return;
        }
    }
}

fn rows_for(asked: &[(String, String)], avatars: Vec<Value>) -> Vec<StoredGenome> {
    // A creature can change after the fleet named it but before this read
    // answered. Pixels from the newer genome must not be kept under the
    // old fingerprint. Older services didn't return the field.
    rows(
        avatars
            .into_iter()
            .filter(|row| {
                let Some(fingerprint) = row.get("fingerprint") else {
                    return true;
                };
                asked.iter().any(|(id, expected)| {
                    row["agentId"].as_str() == Some(id.as_str())
                        && fingerprint.as_str() == Some(expected.as_str())
                })
            })
            .collect(),
    )
}

/// The rows this app can read; each one it cannot is reported and skipped.
fn rows(avatars: Vec<Value>) -> Vec<StoredGenome> {
    avatars
        .into_iter()
        .filter_map(
            |row| match serde_json::from_value::<StoredGenome>(row.clone()) {
                Ok(genome) => Some(genome),
                Err(error) => {
                    let id = row.get("agentId").and_then(Value::as_str).unwrap_or("?");
                    log_line!("avatars: skipped a row this app cannot read, {id}: {error}");
                    None
                }
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_of_a_newer_creature_does_not_supply_the_old_fingerprint() {
        let served: Value =
            serde_json::from_str(fixture!("agent-identity-reads-v1/avatar-read.json")).unwrap();
        let row = &served[0]["reply"]["result"]["avatars"][0];
        let id = row["agentId"].as_str().unwrap().to_owned();
        let fp = row["fingerprint"].as_str().unwrap().to_owned();
        assert!(rows_for(&[(id.clone(), "old".into())], vec![row.clone()]).is_empty());
        assert_eq!(rows_for(&[(id, fp)], vec![row.clone()]).len(), 1);
    }

    #[test]
    fn applying_genomes_reports_changes_to_held_rows_and_fingerprints() {
        let mut genomes = Genomes::default();
        let asked = |fp: &str| vec![("agent".into(), fp.into())];
        let row = StoredGenome {
            agent_id: "agent".into(),
            genome: "aa".into(),
            avatar_type: "creature.classic".into(),
            version: Some(2),
        };
        assert!(!genomes.apply(asked("fp"), None));
        assert!(!genomes.apply(asked("fp"), Some(vec![])));
        assert!(genomes.apply(asked("fp"), Some(vec![row.clone()])));
        assert!(!genomes.apply(asked("fp"), Some(vec![row.clone()])));
        assert!(genomes.apply(asked("new-fp"), Some(vec![row.clone()])));
        let mut changed = row.clone();
        changed.version = None;
        assert!(!genomes.apply(asked("new-fp"), Some(vec![changed.clone(), row])));
        assert!(genomes.apply(asked("new-fp"), Some(vec![changed.clone()])));
        assert!(!genomes.apply(asked("new-fp"), None));
        assert!(!genomes.apply(asked("new-fp"), Some(vec![])));
        assert_eq!(genomes.by_agent["agent"].1, changed);
    }

    /// The fleet of the recorded identity reply, and genomes whose reads the
    /// returned queue takes.
    fn wanting() -> (
        Fleet,
        Genomes,
        mpsc::UnboundedReceiver<Vec<(String, String)>>,
    ) {
        let identity: Value =
            serde_json::from_str(fixture!("agent-identity-reads-v1/fleet-identity.json")).unwrap();
        let reply: cortexkit_agent_identity::AgentFleetIdentityReply =
            decode(&serde_json::to_vec(&identity[0]["reply"]).unwrap()).unwrap();
        let Presence::Present(agents) = reply.agents else {
            panic!("the reply lists agents");
        };
        let mut fleet = Fleet::default();
        fleet.replace(agents);
        let (tx, rx) = mpsc::unbounded_channel();
        let mut genomes = Genomes::default();
        genomes.connect(tx);
        (fleet, genomes, rx)
    }

    /// The app asks for what is missing after everything that arrives, so a
    /// refusal must not itself bring the next request.
    #[test]
    fn a_refused_read_goes_again_only_after_a_pause_or_over_a_new_link() {
        let (fleet, mut genomes, mut reads) = wanting();
        let start = Instant::now();
        let at = |seconds| start + std::time::Duration::from_secs(seconds);
        genomes.want_missing_at(&fleet, start);
        let asked = reads.try_recv().expect("the first read");
        genomes.apply_at(asked.clone(), None, start);
        for second in 0..30 {
            genomes.want_missing_at(&fleet, at(second));
            assert!(reads.try_recv().is_err(), "asked after {second} seconds");
        }
        genomes.want_missing_at(&fleet, at(30));
        assert_eq!(reads.try_recv().unwrap(), asked);
        genomes.want_missing_at(&fleet, at(300));
        assert!(reads.try_recv().is_err(), "a second one beside it");
        genomes.apply_at(asked.clone(), None, at(30));
        genomes.want_missing_at(&fleet, at(89));
        assert!(reads.try_recv().is_err(), "the second pause isn't longer");
        genomes.link_changed();
        genomes.want_missing_at(&fleet, at(89));
        assert_eq!(reads.try_recv().unwrap(), asked);
    }

    #[test]
    fn a_creature_left_out_of_an_answer_is_asked_for_again_with_a_new_fingerprint() {
        let (mut fleet, mut genomes, mut reads) = wanting();
        let start = Instant::now();
        let later = start + std::time::Duration::from_secs(86_400);
        genomes.want_missing_at(&fleet, start);
        let asked = reads.try_recv().expect("the first read");
        genomes.apply_at(asked.clone(), Some(Vec::new()), start);
        genomes.want_missing_at(&fleet, later);
        assert!(reads.try_recv().is_err(), "the same answer was asked for");

        let changed = asked[0].0.clone();
        let agent = fleet.agents.get_mut(&changed).unwrap();
        let Presence::Present(avatar) = &mut agent.avatar else {
            panic!("it was asked for by its fingerprint");
        };
        avatar.fingerprint = "another".into();
        genomes.want_missing_at(&fleet, later);
        assert_eq!(
            reads.try_recv().unwrap(),
            [(changed, "another".to_string())]
        );
        assert!(reads.try_recv().is_err());
    }

    #[test]
    fn a_read_keeps_type_and_version_as_stored_and_a_missing_version_missing() {
        let served: Value =
            serde_json::from_str(fixture!("fleet-two-call-v3/entorhinal-served.json")).unwrap();
        let body = serde_json::to_vec(
            &serde_json::json!({ "result": served["avatar_read"]["all_present"]["result"] }),
        )
        .unwrap();
        let reply: Reply = decode(&body).unwrap();
        let rows = rows(reply.avatars);
        let shape: Vec<_> = rows
            .iter()
            .map(|r| (r.agent_id.as_str(), r.avatar_type.as_str(), r.version))
            .collect();
        assert_eq!(
            shape,
            [
                ("agent_0000000000000001", "creature.classic", Some(2)),
                ("agent_0000000000000002", "creature.classic", None)
            ]
        );
    }

    /// Entorhinal's served `agent.avatar_read` replies, whose entries now
    /// also carry the avatar's fingerprint, read row for row: every entry
    /// keeps its agent, type and version, and the refusals don't read as
    /// avatars.
    #[test]
    fn served_avatar_reads_with_their_fingerprint_decode() {
        let served: Value =
            serde_json::from_str(fixture!("agent-identity-reads-v1/avatar-read.json")).unwrap();
        let cases = served.as_array().unwrap();
        let mut read = 0;
        for case in cases {
            let body = serde_json::to_vec(&case["reply"]).unwrap();
            let entries = case["reply"]["result"]["avatars"].as_array();
            match (decode::<Reply>(&body), entries) {
                (Ok(reply), Some(entries)) => {
                    assert!(entries.iter().all(|e| e.get("fingerprint").is_some()));
                    let rows = rows(reply.avatars);
                    assert_eq!(rows.len(), entries.len(), "{}", case["request"]);
                    read += rows.len();
                }
                (Err(_), None) => {}
                (decoded, _) => panic!("{}: {:?}", case["request"], decoded.err()),
            }
        }
        assert!(read >= 4, "only {read} rows read");
    }
}
