//! Entorhinal's view of the fleet: every agent's name, role and avatar, and
//! which agent a harness or runner session belongs to.
//!
//! The fleet is read once, then followed through entorhinal's identity watch,
//! so an Alfonso added, renamed or retired shows on the rail as entorhinal
//! records it. The watch resumes from the read's token and sends only the
//! agents that changed; when entorhinal can no longer resume it, it asks for a
//! full read, and the watch opens again from that read's token. Entorhinal
//! keeps only eight identity watches for every caller on the computer, so
//! while it refuses one, a session that turns out to belong to an agent the
//! app has not seen makes the app read the fleet again instead.
//!
//! Session names are looked up on demand, for the sessions a pane shows. A
//! session's agent does not change, so once found, its agent id is kept; the
//! fleet supplies the agent's name. A session entorhinal does not know is
//! remembered as unknown, not as an error, and its pane falls back to naming
//! the harness and model; it is asked about again once [`UNKNOWN_FOR`] has
//! passed, since a session can be registered after it was first asked about.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use cortexkit_agent_identity::{
    AgentFleetIdentityReply, AgentSessionForRunnerReply, FleetAgentIdentity, Presence,
};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::mpsc;

use serde::Deserialize;
use subc_client_rs::SubscribeOptions;

use super::{Op, call_options, decode, request};

/// The fleet's agents by id.
#[derive(Default)]
pub struct Fleet {
    pub agents: HashMap<String, FleetAgentIdentity>,
    /// A complete identity list has answered, even if it was empty.
    pub read: bool,
    /// The last read's failure, in words for the person.
    pub failed: Option<String>,
}

/// What the identity follower learned from one read or one watch notice.
pub enum IdentityUpdate {
    /// The whole fleet, as it stands now. An empty list is a fleet with no
    /// Alfonso, not a failed read.
    Listed(Vec<FleetAgentIdentity>),
    /// Entorhinal answered that nothing changed since the last list.
    Unchanged,
    /// The read failed or was refused, with why, in words for the person.
    Failed(String),
}

impl Fleet {
    /// Takes one update from the follower. A failure keeps the Alfonsos
    /// held from the last list; an answer of any kind clears the failure.
    /// Returns whether the held fleet or its read status changed.
    pub fn apply(&mut self, update: IdentityUpdate) -> bool {
        match update {
            IdentityUpdate::Listed(agents) => self.replace(agents),
            IdentityUpdate::Unchanged => self.failed.take().is_some(),
            IdentityUpdate::Failed(reason) => {
                if self.failed.as_ref() == Some(&reason) {
                    return false;
                }
                self.failed = Some(reason);
                true
            }
        }
    }

    /// Takes the full agent list the identity follower sent.
    pub fn replace(&mut self, agents: Vec<FleetAgentIdentity>) -> bool {
        log_line!("fleet identity: {} agents", agents.len());
        let first = !std::mem::replace(&mut self.read, true);
        let recovered = self.failed.take().is_some();
        let agents = agents
            .into_iter()
            .map(|agent| (agent.agent_id.clone(), agent))
            .collect();
        let changed = self.agents != agents;
        if changed {
            self.agents = agents;
        }
        first || recovered || changed
    }

    /// An agent's name, if the fleet lists it.
    pub fn name(&self, agent_id: &str) -> Option<&str> {
        self.agents
            .get(agent_id)
            .map(|agent| agent.display_name.as_str())
    }
}

/// What entorhinal said a session belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    Agent(String),
    /// Entorhinal has no agent registered for the session.
    Unknown,
}

/// How long a session entorhinal did not know stays unknown before a pane
/// that shows it asks about it again.
pub const UNKNOWN_FOR: Duration = Duration::from_secs(10 * 60);

/// Sessions to agents, as far as they were looked up.
#[derive(Default)]
pub struct Owners {
    pub by_session: HashMap<(String, String), Owner>,
    /// When each session entorhinal did not know was last answered.
    unknown_at: HashMap<(String, String), Instant>,
    /// Asked and not yet answered, so a session is not asked twice at once.
    pending: HashSet<(String, String)>,
    asks: Option<mpsc::UnboundedSender<(String, String)>>,
    /// Asks for the fleet to be read again.
    reread: Option<mpsc::UnboundedSender<Reread>>,
}

/// A session lookup isn't evidence a failed fleet read can succeed. A
/// transition back to ready is: the service can start without a reconnect.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reread {
    UnlistedOwner,
    ServiceReady,
}

impl Owners {
    /// Two readers of the same file can wait for the same answer. A failed
    /// lookup ends the wait, just as a positive or negative answer does.
    pub fn pending(&self, key: &(String, String)) -> bool {
        self.pending.contains(key)
    }

    /// Asks for the owners of `sessions` (harness and session id) not yet
    /// known or asked for, and of those entorhinal did not know when asked
    /// [`UNKNOWN_FOR`] or longer ago.
    pub fn want<'a>(&mut self, sessions: impl IntoIterator<Item = (&'a str, &'a str)>) {
        self.want_at(sessions, Instant::now());
    }

    fn want_at<'a>(
        &mut self,
        sessions: impl IntoIterator<Item = (&'a str, &'a str)>,
        now: Instant,
    ) {
        let Some(asks) = &self.asks else { return };
        for (harness, session) in sessions {
            let key = (harness.to_string(), session.to_string());
            let settled = match self.by_session.get(&key) {
                Some(Owner::Agent(_)) => true,
                Some(Owner::Unknown) => self
                    .unknown_at
                    .get(&key)
                    .is_some_and(|at| now.duration_since(*at) < UNKNOWN_FOR),
                None => false,
            };
            if settled || self.pending.contains(&key) {
                continue;
            }
            if asks.send(key.clone()).is_ok() {
                self.pending.insert(key);
            }
        }
    }

    /// Connects the lookups to their follower ([`answer_lookups`]): `asks`
    /// takes sessions to look up, and `reread` asks for the fleet to be read
    /// again.
    pub fn connect(
        &mut self,
        asks: mpsc::UnboundedSender<(String, String)>,
        reread: mpsc::UnboundedSender<Reread>,
    ) {
        // The previous connection cannot answer any remaining lookups.
        self.pending.clear();
        self.asks = Some(asks);
        self.reread = Some(reread);
    }

    pub fn service_ready(&self) {
        if let Some(reread) = &self.reread {
            let _ = reread.send(Reread::ServiceReady);
        }
    }

    /// Applies the answer to a lookup of `key`; `None` when the lookup
    /// failed, which is forgotten so the next want asks again. `unlisted`
    /// says the session's agent isn't in the fleet held, which asks for the
    /// fleet to be read again.
    pub fn apply_answer(&mut self, key: (String, String), owner: Option<Owner>, unlisted: bool) {
        self.pending.remove(&key);
        if let Some(owner) = owner {
            self.answered(key, owner, Instant::now());
        }
        if unlisted && let Some(reread) = &self.reread {
            let _ = reread.send(Reread::UnlistedOwner);
        }
    }

    /// Records entorhinal's answer about a session; an unknown one is kept
    /// with when it was answered, to be asked about again later.
    fn answered(&mut self, key: (String, String), owner: Owner, now: Instant) {
        match owner {
            Owner::Unknown => {
                self.unknown_at.insert(key.clone(), now);
            }
            Owner::Agent(_) => {
                self.unknown_at.remove(&key);
            }
        }
        self.by_session.insert(key, owner);
    }

    /// The agent a session belongs to, if it is known.
    pub fn agent(&self, harness: &str, session: &str) -> Option<&str> {
        match self
            .by_session
            .get(&(harness.to_string(), session.to_string()))
        {
            Some(Owner::Agent(id)) => Some(id),
            _ => None,
        }
    }
}

/// Reads the fleet, then follows its changes through entorhinal's identity
/// watch, sending the full agent list to the window each time it changes, and
/// why when a read fails. While the watch is closed, a lookup can refresh
/// the list with its token. A service restart needs a fresh list and token.
pub async fn follow_identity_with_status(
    consumer: Arc<SubcConsumer>,
    reread: mpsc::UnboundedReceiver<Reread>,
    tx: mpsc::UnboundedSender<IdentityUpdate>,
) {
    follow(consumer, reread, |update| tx.send(update).is_ok()).await;
}

async fn follow(
    consumer: Arc<SubcConsumer>,
    mut reread: mpsc::UnboundedReceiver<Reread>,
    publish: impl Fn(IdentityUpdate) -> bool,
) {
    let mut held = Held::default();
    let (mut failures, mut logged) = (0, None::<String>);
    loop {
        // A full read whenever there is no point to resume from.
        if held.token.is_none() {
            match read_fleet(&consumer, &mut held.token, &publish).await {
                Ok(agents) => {
                    held.replace(agents);
                    failures = 0;
                }
                Err(None) => return,
                Err(Some(reason)) => {
                    if !publish(IdentityUpdate::Failed(reason.clone())) {
                        return;
                    }
                    failures += 1;
                    if logged.as_ref() != Some(&reason) {
                        log_line!("fleet identity: {reason}");
                        logged = Some(reason);
                    }
                    held.token = None;
                    if !wait(&mut failures, &mut reread).await {
                        return;
                    }
                    continue;
                }
            }
        }
        let pause = match watch(&consumer, &mut held, &publish, &mut reread).await {
            Watched::Resync => {
                held.token = None;
                continue;
            }
            Watched::Closed => return,
            Watched::Clean => super::REOPEN_AFTER,
            Watched::RouteDead => {
                failures += 1;
                super::retry_wait(failures)
            }
            Watched::Failed(reason) => {
                failures += 1;
                if logged.as_ref() != Some(&reason) {
                    log_line!("fleet identity: the watch ended: {reason}");
                    logged = Some(reason);
                }
                super::retry_wait(failures)
            }
        };
        // Until the watch opens again, a lookup that names an agent the app
        // has not seen reads the fleet with its token.
        let deadline = tokio::time::Instant::now() + pause;
        loop {
            match tokio::time::timeout_at(deadline, reread.recv()).await {
                Err(_) => break,
                Ok(None) => return,
                Ok(Some(why)) => {
                    let mut ready = why == Reread::ServiceReady;
                    while let Ok(why) = reread.try_recv() {
                        ready |= why == Reread::ServiceReady;
                    }
                    if ready {
                        failures = 0;
                        held.token = None;
                        break;
                    }
                    match read_fleet(&consumer, &mut held.token, &publish).await {
                        Ok(agents) => held.replace(agents),
                        Err(None) => return,
                        Err(Some(reason)) => {
                            log_line!("fleet identity: {reason}");
                            if !publish(IdentityUpdate::Failed(reason)) {
                                return;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A session lookup alone must not trigger another failed read. When the
/// service returns, keeping the old delay could leave the list of Fonsos
/// empty for up to ten minutes.
async fn wait(failures: &mut u32, reread: &mut mpsc::UnboundedReceiver<Reread>) -> bool {
    let deadline = tokio::time::Instant::now() + super::retry_wait(*failures);
    loop {
        match tokio::time::timeout_at(deadline, reread.recv()).await {
            Err(_) => return true,
            Ok(None) => return false,
            Ok(Some(Reread::ServiceReady)) => {
                *failures = 0;
                return true;
            }
            Ok(Some(Reread::UnlistedOwner)) => {}
        }
    }
}

/// The fleet as entorhinal last described it, by agent id, and the token to
/// resume from.
#[derive(Default)]
struct Held {
    agents: HashMap<String, FleetAgentIdentity>,
    token: Option<String>,
}

impl Held {
    /// Takes a read's agents, when it listed any: an unchanged read keeps what
    /// is held.
    fn replace(&mut self, agents: Option<Vec<FleetAgentIdentity>>) {
        if let Some(agents) = agents {
            self.agents = agents
                .into_iter()
                .map(|agent| (agent.agent_id.clone(), agent))
                .collect();
        }
    }

    /// Applies one notice: the agents it names replace those held, the ones it
    /// removes go, and its token becomes the point to resume from. Says
    /// whether entorhinal asked for a full read instead.
    fn apply(&mut self, notice: IdentityNotice) -> bool {
        self.token = Some(notice.token);
        match notice.kind.as_str() {
            "changes" => {
                for agent in notice.agents {
                    self.agents.insert(agent.agent_id.clone(), agent);
                }
                for gone in notice.removed {
                    self.agents.remove(&gone.agent_id);
                }
                false
            }
            // `resync`, and any kind this app does not know: only a full read
            // is sure to be right.
            _ => true,
        }
    }

    fn list(&self) -> Vec<FleetAgentIdentity> {
        self.agents.values().cloned().collect()
    }
}

/// One notice of entorhinal's identity watch.
#[derive(Deserialize)]
struct IdentityNotice {
    kind: String,
    token: String,
    /// The changed agents' after-images; a `resync` notice carries none.
    #[serde(default)]
    agents: Vec<FleetAgentIdentity>,
    /// The agents retired; a `resync` notice carries none.
    #[serde(default)]
    removed: Vec<Removed>,
}

#[derive(Deserialize)]
struct Removed {
    #[serde(rename = "agentId")]
    agent_id: String,
}

/// How a watch over the fleet ended.
enum Watched {
    /// Entorhinal can no longer resume it: the fleet needs a full read.
    Resync,
    Clean,
    RouteDead,
    Failed(String),
    /// The app is quitting.
    Closed,
}

/// The identity watch's params: it resumes from `token`.
fn watch_params(token: &str) -> serde_json::Value {
    serde_json::json!({ "token": token })
}

/// Follows entorhinal's identity watch from the held token, applying each
/// notice and sending the new list to the window. A working watch covers
/// session lookups, but its token may not survive a service restart.
async fn watch(
    consumer: &SubcConsumer,
    held: &mut Held,
    publish: &impl Fn(IdentityUpdate) -> bool,
    reread: &mut mpsc::UnboundedReceiver<Reread>,
) -> Watched {
    let token = held.token.clone().unwrap_or_default();
    let (target, identity, body) = request(Op::AgentFleetIdentityWatch, &watch_params(&token));
    let options = SubscribeOptions {
        event_buffer: 16,
        ..Default::default()
    };
    let opened = consumer.subscribe(target.clone(), identity, body, options);
    let mut subscription = match super::copy_refused::seen(consumer, target, opened).await {
        Ok(subscription) => subscription,
        Err(error) if super::watch_route_dead("entorhinal", &error) => return Watched::RouteDead,
        Err(error) => return Watched::Failed(describe(error)),
    };
    loop {
        tokio::select! {
            asked = reread.recv() => match asked {
                None => return Watched::Closed,
                Some(Reread::ServiceReady) => return Watched::Resync,
                Some(Reread::UnlistedOwner) => {}
            },
            event = subscription.events().recv() => {
                let Some(bytes) = event else {
                    return match super::ended(&mut subscription).await {
                        Ok(()) => Watched::Clean,
                        Err(error) if super::watch_route_dead("entorhinal", &error) => Watched::RouteDead,
                        Err(error) => Watched::Failed(describe(error)),
                    };
                };
                let notice = match serde_json::from_slice::<IdentityNotice>(&bytes) {
                    Ok(notice) => notice,
                    Err(error) => {
                        return Watched::Failed(format!(
                            "a fleet notice this app cannot read: {error}"
                        ));
                    }
                };
                if held.apply(notice) {
                    return Watched::Resync;
                }
                if !publish(IdentityUpdate::Listed(held.list())) {
                    return Watched::Closed;
                }
            }
        }
    }
}

async fn read_fleet(
    consumer: &SubcConsumer,
    token: &mut Option<String>,
    publish: &impl Fn(IdentityUpdate) -> bool,
) -> Result<Option<Vec<FleetAgentIdentity>>, Option<String>> {
    let params = match token {
        Some(token) => serde_json::json!({ "token": token }),
        None => serde_json::json!({}),
    };
    let (target, identity, body) = request(Op::AgentFleetIdentity, &params);
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|e| Some(describe(e)))?;
    let reply: AgentFleetIdentityReply = decode(&bytes)
        .map_err(|error| Some(format!("a fleet reply this app cannot read: {error}")))?;
    *token = Some(reply.token.clone());
    // An unchanged reply carries no agents, which is not an empty fleet.
    match reply.agents {
        Presence::Present(agents) if publish(IdentityUpdate::Listed(agents.clone())) => {
            Ok(Some(agents))
        }
        Presence::Present(_) => Err(None),
        _ if publish(IdentityUpdate::Unchanged) => Ok(None),
        _ => Err(None),
    }
}

/// The reply of `agent.for_session`; only the agent is used.
#[derive(serde::Deserialize)]
struct ForSessionReply {
    agent_id: String,
}

/// Producers whose sessions entorhinal keys by runner rather than harness.
const RUNNERS: &[&str] = &["broca", "thalamus-harness", "thalamus"];

/// Answers lookups one at a time. `None` as an answer means the lookup failed
/// and may be asked again.
pub async fn answer_lookups(
    consumer: Arc<SubcConsumer>,
    conn: super::conn::Conn,
    mut asks: mpsc::UnboundedReceiver<(String, String)>,
    answers: mpsc::UnboundedSender<((String, String), Option<Owner>)>,
) {
    while let Some((harness, session)) = asks.recv().await {
        let owner = if RUNNERS.contains(&harness.as_str()) {
            owner_for_runner(&consumer, &harness, &session).await
        } else {
            owner_of(&conn, &harness, &session).await
        };
        if answers.send(((harness, session), owner)).is_err() {
            return;
        }
    }
}

async fn owner_for_runner(consumer: &SubcConsumer, runner: &str, session: &str) -> Option<Owner> {
    let params = serde_json::json!({ "runner": runner, "session": session });
    let (target, identity, body) = request(Op::AgentSessionForRunner, &params);
    let result = super::call(consumer, target, identity, body, call_options()).await;
    decode_owner(result, |bytes| {
        decode::<AgentSessionForRunnerReply>(bytes)
            .ok()
            .map(|r| r.agent_id)
    })
}

async fn owner_of(conn: &super::conn::Conn, harness: &str, session: &str) -> Option<Owner> {
    let params = serde_json::json!({ "harness": harness, "session_id": session });
    let result = conn
        .call(Op::AgentForSession, &params, call_options())
        .await;
    decode_owner(result, |bytes| {
        decode::<ForSessionReply>(bytes).ok().map(|r| r.agent_id)
    })
}

fn decode_owner(
    result: Result<Vec<u8>, CallError>,
    agent_id: impl FnOnce(&[u8]) -> Option<String>,
) -> Option<Owner> {
    match result {
        Ok(bytes) => agent_id(&bytes).map(Owner::Agent),
        Err(CallError::Module(refusal)) if refusal.code == "not_found" => Some(Owner::Unknown),
        Err(_) => None,
    }
}

fn describe(error: CallError) -> String {
    match error {
        CallError::Module(refusal) => super::read_refusal(
            "entorhinal",
            "the list of Fonsos",
            &refusal.code,
            &refusal.message,
            true,
            None,
        ),
        other => super::out_of_reach("entorhinal", &other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_service_recovery_interrupts_a_failed_identity_read() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut owners = Owners::default();
        owners.connect(mpsc::unbounded_channel().0, tx);
        let mut failures = 5;
        let pause = super::super::retry_wait(failures);
        assert_eq!(pause, Duration::from_secs(480));
        let begin = tokio::time::Instant::now();
        owners.apply_answer(("runner".into(), "chat".into()), None, true);
        assert!(wait(&mut failures, &mut rx).await);
        assert_eq!(begin.elapsed(), pause);
        assert_eq!(failures, 5);

        let begin = tokio::time::Instant::now();
        let (again, ()) = tokio::join!(wait(&mut failures, &mut rx), async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            owners.service_ready();
        });
        assert!(again);
        assert_eq!(begin.elapsed(), Duration::from_secs(1));
        assert_eq!(failures, 0);
        drop(owners);
        assert!(!wait(&mut failures, &mut rx).await);
    }

    #[test]
    fn identity_read_status_keeps_the_last_good_list_through_a_failure() {
        let mut fleet = Fleet::default();
        let refused = "Fonsos and Projects can’t be reached right now.";
        assert!(!fleet.read && fleet.failed.is_none() && fleet.agents.is_empty());
        fleet.apply(IdentityUpdate::Failed(refused.into()));
        assert!(!fleet.read && fleet.agents.is_empty());
        assert_eq!(fleet.failed.as_deref(), Some(refused));

        let agent = serde_json::from_value(serde_json::json!({
            "agentId": "a", "displayName": "Alfonso", "tag": "", "labels": [], "role": "head",
        }))
        .unwrap();
        fleet.apply(IdentityUpdate::Listed(vec![agent]));
        assert!(fleet.read && fleet.failed.is_none());
        fleet.apply(IdentityUpdate::Failed(refused.into()));
        assert!(fleet.read);
        assert_eq!(fleet.name("a"), Some("Alfonso"));
        assert_eq!(fleet.failed.as_deref(), Some(refused));

        fleet.apply(IdentityUpdate::Unchanged);
        assert!(fleet.read && fleet.failed.is_none());
        assert_eq!(fleet.name("a"), Some("Alfonso"));
        fleet.apply(IdentityUpdate::Listed(Vec::new()));
        assert!(fleet.read && fleet.agents.is_empty());
    }

    #[test]
    fn an_unknown_session_is_asked_about_again_once_it_has_been_unknown_a_while() {
        let (asks, mut asked) = mpsc::unbounded_channel();
        let mut owners = Owners {
            asks: Some(asks),
            ..Owners::default()
        };
        let start = Instant::now();
        let head = ("opencode", "ses_head");
        let key = (head.0.to_string(), head.1.to_string());
        owners.want_at([head], start);
        assert_eq!(asked.try_recv().ok(), Some(key.clone()));
        owners.want_at([head], start);
        assert!(
            asked.try_recv().is_err(),
            "a session already asked about is not asked again"
        );
        owners.pending.remove(&key);
        owners.answered(key.clone(), Owner::Unknown, start);
        owners.want_at([head], start + UNKNOWN_FOR / 2);
        assert!(
            asked.try_recv().is_err(),
            "an unknown session waits before it is asked about again"
        );
        owners.want_at([head], start + UNKNOWN_FOR);
        assert_eq!(
            asked.try_recv().ok(),
            Some(key.clone()),
            "an unknown session is asked about again"
        );
        // Once a session's agent is known, `want` skips it.
        owners.pending.remove(&key);
        owners.answered(
            key.clone(),
            Owner::Agent("agent_head".into()),
            start + UNKNOWN_FOR,
        );
        owners.want_at([head], start + UNKNOWN_FOR * 10);
        assert!(asked.try_recv().is_err());
        assert_eq!(owners.agent(head.0, head.1), Some("agent_head"));
    }

    /// One served record's success body, `{"result": ...}`, as JSON bytes.
    fn served(file: &str, index: usize) -> Vec<u8> {
        let records: serde_json::Value = serde_json::from_str(file).unwrap();
        serde_json::to_vec(&records[index]["reply"]).unwrap()
    }

    #[test]
    fn applying_fleet_identity_reports_list_and_read_status_changes() {
        let served: serde_json::Value =
            serde_json::from_str(fixture!("agent-identity-reads-v1/fleet-identity.json")).unwrap();
        let reply: AgentFleetIdentityReply =
            decode(&serde_json::to_vec(&served[0]["reply"]).unwrap()).unwrap();
        let Presence::Present(agents) = reply.agents else {
            panic!("the full identity reply lists agents");
        };
        let mut fleet = Fleet::default();
        let failed = || IdentityUpdate::Failed("The fleet read timed out.".into());
        assert!(
            fleet.apply(IdentityUpdate::Listed(agents.clone())),
            "first list"
        );
        assert!(
            !fleet.apply(IdentityUpdate::Listed(agents.clone())),
            "equal list"
        );
        assert!(!fleet.apply(IdentityUpdate::Unchanged), "not modified");
        assert!(fleet.apply(failed()), "failure retains the fleet");
        assert_eq!(fleet.agents.len(), agents.len());
        assert!(!fleet.apply(failed()), "repeated failure");
        assert!(
            fleet.apply(IdentityUpdate::Unchanged),
            "not modified can clear a failure"
        );
        let mut renamed = agents;
        renamed[0].display_name = "A different name".into();
        assert!(fleet.apply(IdentityUpdate::Listed(renamed)));
        assert!(fleet.apply(IdentityUpdate::Listed(vec![])), "emptied list");
        assert!(
            !fleet.apply(IdentityUpdate::Listed(vec![])),
            "same empty list"
        );
        assert!(
            Fleet::default().apply(IdentityUpdate::Listed(vec![])),
            "first empty list"
        );
    }

    #[test]
    fn a_full_fleet_reply_lists_its_agents_and_an_unchanged_one_lists_none() {
        let file = fixture!("agent-identity-reads-v1/fleet-identity.json");
        let full: AgentFleetIdentityReply = decode(&served(file, 0)).unwrap();
        let Presence::Present(agents) = full.agents else {
            panic!("a full reply lists agents")
        };
        assert_eq!(
            agents
                .iter()
                .map(|a| a.display_name.as_str())
                .collect::<Vec<_>>(),
            ["Ada", "Lin", "Sam"]
        );
        let unchanged: AgentFleetIdentityReply = decode(&served(file, 1)).unwrap();
        assert!(unchanged.unchanged);
        assert!(
            unchanged.agents.is_missing(),
            "an unchanged reply must not clear the fleet"
        );
    }

    /// The fleet read once the computer reads from the hub carries no holder
    /// and reads as before.
    #[test]
    fn a_hub_fleet_reply_lists_its_agents() {
        let file = fixture!("agent-identity-reads-v1/fleet-identity-hub.json");
        let full: AgentFleetIdentityReply = decode(&served(file, 0)).unwrap();
        let Presence::Present(agents) = full.agents else {
            panic!("a full reply lists agents")
        };
        assert_eq!(
            agents
                .iter()
                .map(|a| a.display_name.as_str())
                .collect::<Vec<_>>(),
            ["Engram held", "Hub held"]
        );
    }

    /// The notice in frame `frame` of record `record` of an identity watch
    /// file, and that record's params.
    fn notice(file: &str, record: usize, frame: usize) -> (IdentityNotice, serde_json::Value) {
        let records: serde_json::Value = serde_json::from_str(file).unwrap();
        let body = serde_json::to_vec(&records[record]["frames"][frame]["body"]).unwrap();
        (
            serde_json::from_slice(&body).unwrap(),
            records[record]["request"].clone(),
        )
    }

    fn identity(id: &str, name: &str) -> FleetAgentIdentity {
        serde_json::from_value(serde_json::json!({
            "agentId": id, "displayName": name, "tag": "", "labels": [], "role": "head",
        }))
        .unwrap()
    }

    #[test]
    fn a_changes_notice_renames_and_retires_agents_and_moves_the_token() {
        let file = fixture!("fleet-watch-v1/identity-changes.json");
        let (changes, request) = notice(file, 0, 0);
        let mut held = Held::default();
        held.replace(Some(vec![
            identity("agent_0000000000000001", "Ada"),
            identity("agent_0000000000000002", "Lin"),
            identity("agent_0000000000000003", "Sam"),
        ]));
        held.token = Some("0123456789abcdef:4".into());
        // The watch resumes from the token the read gave.
        assert_eq!(watch_params(held.token.as_deref().unwrap()), request);
        assert!(!held.apply(changes), "a changes notice needs no full read");
        let mut names: Vec<_> = held
            .list()
            .into_iter()
            .map(|a| (a.agent_id, a.display_name))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                (
                    "agent_0000000000000001".to_string(),
                    "Ada Lovelace".to_string()
                ),
                ("agent_0000000000000003".to_string(), "Sam".to_string()),
            ]
        );
        assert_eq!(held.token.as_deref(), Some("0123456789abcdef:6"));
        // The same subscription later carries the next change.
        let resumed = fixture!("fleet-watch-v1/identity-resumed.json");
        let (later, request) = notice(resumed, 1, 0);
        assert_eq!(watch_params("0123456789abcdef:6"), request);
        assert!(!held.apply(later));
        assert_eq!(held.agents["agent_0000000000000001"].tag, "updated");
    }

    #[test]
    fn a_resync_notice_asks_for_a_full_read() {
        let file = fixture!("fleet-watch-v1/identity-resync.json");
        let (resync, _) = notice(file, 0, 0);
        let mut held = Held::default();
        held.replace(Some(vec![identity("agent_0000000000000001", "Ada")]));
        assert!(held.apply(resync));
        assert_eq!(held.token.as_deref(), Some("0123456789abcdef:4"));
        // What was held stays on screen until the full read replaces it.
        assert_eq!(held.list().len(), 1);
        // An unchanged read keeps it too.
        held.replace(None);
        assert_eq!(held.list().len(), 1);
    }

    #[test]
    fn both_session_lookups_name_the_agent() {
        let by_harness = fixture!("agent-sessions-v1/for-session.json");
        let reply: ForSessionReply = decode(&served(by_harness, 0)).unwrap();
        assert_eq!(reply.agent_id, "agent_0000000000000101");
        let by_runner = fixture!("agent-sessions-v1/session-for-runner.json");
        let reply: AgentSessionForRunnerReply = decode(&served(by_runner, 0)).unwrap();
        assert_eq!(reply.agent_id, "agent_0000000000000101");
    }
}
