//! Chooses the home sessions to follow in Magic Context and keeps their names
//! current from Entorhinal's session bindings.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::wire::context::SessionRef;
use crate::wire::details::AgentDetails;
use crate::wire::fleet::Owners;
use crate::wire::residence::Residences;
use crate::wire::sessions::Sessions;
use crate::wire::transcript::Key;

/// The focused Alfonso first, then the ones windows show, each once.
pub fn shown_agents(focus: Option<String>, shown: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut agents = Vec::new();
    for agent in focus.into_iter().chain(shown) {
        if !agent.is_empty() && !agents.contains(&agent) {
            agents.push(agent);
        }
    }
    agents
}

/// The Alfonso session `session` of `harness` belongs to: the one Prefrontal
/// names it home of, or else the one Entorhinal names as its owner. A
/// conflicting assignment is not enough to address notes to either one.
pub fn agent_of_session(
    harness: &str,
    session: &str,
    residences: &Residences,
    owners: &Owners,
) -> Option<String> {
    if harness.trim().is_empty() || session.trim().is_empty() {
        return None;
    }
    let mut homes = residences
        .rows
        .values()
        .filter(|r| {
            r.residence.as_ref().is_some_and(|home| {
                home.harness == harness && home.session.as_deref() == Some(session)
            })
        })
        .map(|r| r.agent_id.as_str())
        .chain(owners.agent(harness, session));
    let agent = homes.next()?;
    (!agent.trim().is_empty() && homes.all(|other| other == agent)).then(|| agent.to_owned())
}

/// The harness and id of the session Prefrontal names as `agent`'s home.
pub fn home_session(agent: &str, residences: &Residences) -> Option<Key> {
    let home = residences.rows.get(agent)?.residence.as_ref()?;
    Some((home.harness.clone(), home.session.clone()?))
}

/// Every chat key the app may hold data for on behalf of one Alfonso,
/// identified by its fleet agent id.
/// All three sources use the chat's harness, including delegated work.
pub fn sessions_of(
    agent: &str,
    residences: &Residences,
    sessions: &Sessions,
    details: &AgentDetails,
) -> HashSet<Key> {
    let workers = details
        .work_rows(agent)
        .flat_map(|row| row.tasks().into_iter().map(|task| task.key));
    home_session(agent, residences)
        .into_iter()
        .chain(sessions.keys_of(agent))
        .chain(workers)
        .chain(details.workers_let_go(agent).cloned())
        .collect()
}

/// A shown Alfonso and its home, for renewing demand on the binding watch.
pub struct ShownHome {
    pub agent: String,
    pub key: Key,
}

/// The live sessions to watch and read. Only what was read under one of
/// these names is kept; a runner change makes the old name obsolete.
pub struct ContextSessions(Vec<SessionRef>);

impl ContextSessions {
    pub fn for_homes(homes: &[ShownHome], runners: &Runners) -> Self {
        Self(
            homes
                .iter()
                .filter_map(|home| runners.context_ref(home.key.clone()))
                .collect(),
        )
    }

    pub fn sessions(&self) -> &[SessionRef] {
        &self.0
    }

    pub fn keeps(&self, session: &SessionRef) -> bool {
        self.0.contains(session)
    }
}

/// The runners that host heads on Thalamus, as Entorhinal names them. A
/// head is an Alfonso's own session, as opposed to a worker's. Magic Context
/// names a head on one of these by its runner; Broca's workers are not
/// heads, so a Broca session is never named here.
const HEAD_RUNNERS: &[&str] = &["thalamus-harness", "thalamus-pi"];

/// How long a runner, once looked up, is trusted when Magic Context says a
/// session belongs to another runner: a head that moved since is looked up
/// again, but at most this often, so a disagreement between Entorhinal and
/// Magic Context can't turn into a loop of reads.
const RUNNER_TRUSTED: Duration = Duration::from_secs(60);

/// The runner Magic Context names a head by, of the one Entorhinal records:
/// one of [`HEAD_RUNNERS`], or None when the head is named by its harness.
fn head_runner(runner: Option<String>) -> Option<String> {
    runner.filter(|runner| HEAD_RUNNERS.contains(&runner.as_str()))
}

/// The last known name: a Thalamus runner, or the harness when no Thalamus
/// runner serves the session or the lookup failed.
struct Looked {
    runner: Option<String>,
    at: Instant,
}

/// Which runner serves each home session, for naming it to Magic Context.
#[derive(Default)]
pub struct Runners {
    known: HashMap<Key, Looked>,
    asking: HashSet<Key>,
    watched: HashSet<Key>,
}

/// A change to make when checking a session's binding. A driver can check
/// read-only first so a pass that changes nothing wakes no observers.
pub enum LookUp {
    /// The sessions watch answered: the head's runner, or none when the
    /// session is named by its harness.
    Watched(Option<String>),
    /// The watch cannot answer. `lost_watch` says it answered before and
    /// stopped; `ask` says a timed lookup is due and may be sent now.
    Fallback { lost_watch: bool, ask: bool },
}

impl Runners {
    /// Drops the runner answer, outstanding lookup and watch authority for a
    /// session that will now be read from another computer.
    pub fn forget(&mut self, key: &Key) {
        self.known.remove(key);
        self.asking.remove(key);
        self.watched.remove(key);
    }

    /// Makes a fresh lookup of the session due over another link to the same
    /// computer. The name held stays until it answers.
    pub fn read_over(&mut self, key: &Key, now: Instant) {
        self.asking.remove(key);
        self.watched.remove(key);
        if let Some(known) = self.known.get_mut(key) {
            known.at = now.checked_sub(RUNNER_TRUSTED).unwrap_or(now);
        }
    }

    /// Whether an answer, a lookup or a watch's say is held for the session.
    pub fn holds(&self, key: &Key) -> bool {
        self.known.contains_key(key) || self.asking.contains(key) || self.watched.contains(key)
    }

    /// A head on one of Thalamus's runners is named by that runner, any
    /// other by its harness. Without a recorded answer there is no name yet.
    /// Reads are filed under this name, so their consumers use it too.
    pub fn context_ref(&self, home: Key) -> Option<SessionRef> {
        let runner = self.known.get(&home)?.runner.clone();
        let (harness, session) = home;
        Some(SessionRef {
            runner: runner.unwrap_or_else(|| harness.clone()),
            harness,
            session,
        })
    }

    /// A complete, healthy watch answers even when it names no runner.
    /// Only while it cannot answer is a timed lookup used instead.
    pub fn look_up(
        &self,
        home: &Key,
        watched: Option<Option<String>>,
        can_ask: bool,
        now: Instant,
    ) -> Option<LookUp> {
        let was_watched = self.watched.contains(home);
        let known = self.known.get(home);
        if let Some(runner) = watched {
            let runner = head_runner(runner);
            return (!was_watched || known.is_none_or(|known| known.runner != runner))
                .then_some(LookUp::Watched(runner));
        }
        let due =
            was_watched || known.is_none_or(|known| now.duration_since(known.at) >= RUNNER_TRUSTED);
        let ask = can_ask && due && !self.asking.contains(home);
        (was_watched || ask).then_some(LookUp::Fallback {
            lost_watch: was_watched,
            ask,
        })
    }

    /// Records the watch's name or that a fallback request is starting.
    /// Returns whether to send the fallback request and whether the name a
    /// reader uses for the session changed.
    pub fn apply_lookup(&mut self, home: &Key, next: LookUp, now: Instant) -> (bool, bool) {
        match next {
            LookUp::Watched(runner) => {
                self.watched.insert(home.clone());
                (false, self.remember(home.clone(), runner, now))
            }
            LookUp::Fallback { lost_watch, ask } => {
                if lost_watch {
                    self.watched.remove(home);
                    // Keep the last name usable while asking again, but make
                    // the fallback due as soon as the watch loses authority.
                    // A clock that started less than a minute ago can't be
                    // set back that far; the lookup this same call asks for
                    // covers that case.
                    if let Some(known) = self.known.get_mut(home) {
                        known.at = now.checked_sub(RUNNER_TRUSTED).unwrap_or(now);
                    }
                }
                if ask {
                    self.asking.insert(home.clone());
                }
                (ask, false)
            }
        }
    }

    /// Finishes a fallback request. A recovered watch takes precedence over
    /// the reply. A failed request keeps the name held for the same minute as
    /// a successful lookup, and names a session that has none by its harness:
    /// a failure says nothing of a move, and what was read is held under the
    /// name. Reports whether the name (including its first answer) changed.
    pub fn answered(
        &mut self,
        home: Key,
        answer: Result<Option<String>, ()>,
        watched: Option<Option<String>>,
        now: Instant,
    ) -> bool {
        self.asking.remove(&home);
        let said = watched.map_or(answer, Ok);
        let runner = match (said, self.known.get(&home)) {
            (Ok(runner), _) => head_runner(runner),
            (Err(()), Some(known)) => known.runner.clone(),
            (Err(()), None) => None,
        };
        self.remember(home, runner, now)
    }

    fn remember(&mut self, home: Key, runner: Option<String>, now: Instant) -> bool {
        if let Some(known) = self.known.get_mut(&home) {
            let harness = home.0.as_str();
            let changed =
                known.runner.as_deref().unwrap_or(harness) != runner.as_deref().unwrap_or(harness);
            known.runner = runner;
            known.at = now;
            changed
        } else {
            self.known.insert(home, Looked { runner, at: now });
            true
        }
    }

    /// Takes the different runner named in a refusal. Returns whether to read
    /// again and whether the name a reader uses for the session changed.
    /// Without another name, the session is read again only if the last
    /// lookup is stale, once, beside the fresh lookup that is due then. The
    /// old name stays until that one answers, with what was read under it.
    pub fn take_refusal(
        &mut self,
        session: &SessionRef,
        named: Option<String>,
        now: Instant,
    ) -> (bool, bool) {
        let key = (session.harness.clone(), session.session.clone());
        // A healthy binding watch is authoritative. A conflicting context
        // refusal must not alternate names and trigger an endless reread.
        if self.watched.contains(&key) {
            return (false, false);
        }
        match named {
            Some(runner) if runner != session.runner => {
                let runner = head_runner(Some(runner));
                (true, self.remember(key, runner, now))
            }
            _ => (self.stale(&key, now), false),
        }
    }

    /// Whether `key`'s runner was looked up at least a minute ago and no
    /// newer lookup is on its way.
    fn stale(&self, key: &Key, now: Instant) -> bool {
        !self.asking.contains(key)
            && self
                .known
                .get(key)
                .is_some_and(|looked| now.duration_since(looked.at) >= RUNNER_TRUSTED)
    }

    /// Seeds the exact name for a fixture that already has Magic Context data.
    #[cfg(feature = "test-support")]
    pub fn knowing(home: Key, runner: String, now: Instant) -> Self {
        let mut runners = Self::default();
        runners.known.insert(
            home,
            Looked {
                runner: Some(runner),
                at: now,
            },
        );
        runners
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{SnapshotEvent, details, sessions};
    use serde_json::{Value, json};

    #[test]
    fn forgetting_a_runner_lets_the_new_connection_answer() {
        let [key, other] = ["s", "other"].map(|id| ("opencode2".into(), id.into()));
        let mut runners = Runners::default();
        let now = Instant::now();
        let watched = Some(Some("thalamus-harness".to_string()));
        for session in [&key, &other] {
            let fallback = runners.look_up(session, None, true, now).unwrap();
            assert!(runners.apply_lookup(session, fallback, now).0);
            let answer = runners
                .look_up(session, watched.clone(), true, now)
                .unwrap();
            assert!(!runners.apply_lookup(session, answer, now).0);
        }
        let other_ref = runners.context_ref(other.clone()).unwrap();
        assert_eq!(other_ref.runner, "thalamus-harness");
        runners.forget(&key);

        assert!(runners.context_ref(key.clone()).is_none());
        assert!(matches!(
            runners.look_up(&key, None, true, now),
            Some(LookUp::Fallback {
                lost_watch: false,
                ask: true
            })
        ));
        assert_eq!(runners.context_ref(other.clone()), Some(other_ref));
        assert!(runners.look_up(&other, watched, true, now).is_none());
        assert!(matches!(
            runners.look_up(&other, None, true, now),
            Some(LookUp::Fallback {
                lost_watch: true,
                ask: false
            })
        ));
        assert_eq!(runners.known[&other].at, now);
    }

    fn residences(homes: &[(&str, &str)]) -> Residences {
        let mut residences = Residences::default();
        for &(agent, session) in homes {
            let row = serde_json::from_value(serde_json::json!({
                "agentId": agent, "activity": "idle",
                "residence": {"harness": "opencode", "session": session, "state": "active"},
            }))
            .unwrap();
            residences.rows.insert(agent.into(), row);
        }
        residences
    }

    #[test]
    fn a_session_needs_one_unambiguous_recipient() {
        let mut owners = Owners::default();
        let one = residences(&[("a", "chat")]);
        let both = residences(&[("a", "chat"), ("b", "chat")]);
        fn recipient(homes: &Residences, owners: &Owners) -> Option<String> {
            agent_of_session("opencode", "chat", homes, owners)
        }
        assert_eq!(recipient(&one, &owners).as_deref(), Some("a"));
        assert_eq!(recipient(&both, &owners), None);
        owners.apply_answer(
            key("chat"),
            Some(crate::wire::fleet::Owner::Agent("b".into())),
            false,
        );
        assert_eq!(recipient(&one, &owners), None);
        assert_eq!(
            recipient(&Residences::default(), &owners).as_deref(),
            Some("b")
        );
        assert_eq!(agent_of_session("other", "chat", &one, &owners), None);
    }

    fn key(session: &str) -> Key {
        ("opencode".into(), session.into())
    }

    fn watch_rows(sessions: &mut Sessions, agent: &str, rows: Value) {
        let body = json!({"kind": "resync", "sessions": rows});
        let (notice, unreadable) = sessions::notice(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(unreadable.is_empty());
        sessions
            .agent(agent)
            .apply(SnapshotEvent::Notice(notice, unreadable));
    }

    fn work_page(work: Value) -> Result<details::Read, (String, bool)> {
        let body = json!({"result": {
            "work": work, "closedAsks": [], "statusHistory": [], "workCursor": "after-first"
        }});
        let (page, unreadable) = details::details(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(unreadable.is_empty());
        Ok((page, unreadable))
    }

    fn worker_row(id: &str, runner: &str, session: &str) -> Value {
        json!({
            "kind": "mason", "id": id, "title": id, "status": "settled",
            "session": {"harness": "opencode", "runner": runner, "session": session}
        })
    }

    #[test]
    fn sessions_of_uses_the_fleet_home_on_its_own() {
        let fleet = residences(&[("a", "home")]);
        assert_eq!(
            sessions_of("a", &fleet, &Sessions::default(), &AgentDetails::default()),
            HashSet::from([key("home")])
        );
    }

    #[test]
    fn sessions_of_includes_head_and_delegated_watch_rows_on_their_own() {
        let mut sessions = Sessions::default();
        watch_rows(
            &mut sessions,
            "a",
            json!([
                {"harness": "opencode", "session": "head", "runner": "thalamus-harness"},
                {"harness": "opencode", "session": "delegated", "role": "delegated"}
            ]),
        );
        let expected = HashSet::from([key("head"), key("delegated")]);
        let keys = |sessions: &Sessions| {
            sessions_of(
                "a",
                &Residences::default(),
                sessions,
                &AgentDetails::default(),
            )
        };
        assert_eq!(keys(&sessions), expected);
        sessions.agent("a").apply(SnapshotEvent::Stopped);
        assert_eq!(keys(&sessions), expected);
    }

    #[test]
    fn sessions_of_includes_workers_from_every_details_page() {
        let mut details = AgentDetails::default();
        details.apply(
            "a".into(),
            work_page(json!([worker_row(
                "current",
                "thalamus-harness",
                "current-worker"
            )])),
        );
        details.apply_more(
            "a",
            None,
            work_page(json!([{
                "kind": "sidekick", "id": "old", "title": "Old", "status": "settled",
                "executions": [
                    {"runner": "thalamus-pi", "harness":"pi", "session": "old-task"},
                    {"runner": "thalamus-pi", "harness":"pi", "session": "retry-task"},
                    {"runner":"thalamus-harness", "session":"no-harness"},
                    {"session": "no-openable-key"}
                ]
            }])),
        );
        details.apply_more(
            "a",
            Some("mason"),
            work_page(json!([worker_row(
                "old",
                "thalamus-pi",
                "old-filtered-worker"
            )])),
        );
        assert_eq!(
            sessions_of("a", &Residences::default(), &Sessions::default(), &details),
            HashSet::from([
                key("current-worker"),
                ("pi".into(), "old-task".into()),
                ("pi".into(), "retry-task".into()),
                key("old-filtered-worker"),
            ]),
            "work transcripts use the harness and can name sessions from any details page"
        );
        assert!(details.let_go_older("a", crate::wire::details::List::Work));
        assert_eq!(
            sessions_of("a", &Residences::default(), &Sessions::default(), &details).len(),
            4,
            "a worker's chat stays its Alfonso's after its row was let go"
        );
    }

    #[test]
    fn sessions_of_unions_sources_without_mixing_agents() {
        let fleet = residences(&[("a", "home"), ("b", "other-home")]);
        let mut sessions = Sessions::default();
        let mut details = AgentDetails::default();
        for (agent, home, worker) in [("a", "home", "worker"), ("b", "other-home", "other-worker")]
        {
            watch_rows(
                &mut sessions,
                agent,
                json!([
                    {"harness": "opencode", "session": home},
                    {"harness": "opencode", "session": worker, "role": "delegated"}
                ]),
            );
            details.apply(
                agent.into(),
                work_page(json!([worker_row("current", "thalamus-pi", worker)])),
            );
        }
        watch_rows(
            &mut sessions,
            "a",
            json!([
                {"harness": "opencode", "session": "watch-only"},
                {"harness": "opencode", "session": "home"},
                {"harness": "opencode", "session": "worker", "role": "delegated"}
            ]),
        );
        details.apply_more(
            "a",
            None,
            work_page(json!([worker_row(
                "older",
                "thalamus-harness",
                "details-only"
            )])),
        );
        assert_eq!(
            sessions_of("a", &fleet, &sessions, &details),
            HashSet::from([
                key("home"),
                key("watch-only"),
                key("worker"),
                key("details-only"),
            ])
        );
        assert!(sessions_of("unknown", &fleet, &sessions, &details).is_empty());
    }

    #[test]
    fn a_head_is_named_to_magic_context_by_the_runner_that_serves_it() {
        let residences = residences(&[("moved", "ses_moved"), ("plugin", "ses_plugin")]);
        let mut runners = Runners::default();
        let runner = |agent, runners: &Runners| {
            runners
                .context_ref(home_session(agent, &residences)?)
                .map(|session| session.runner)
        };
        // Until Entorhinal says which runner serves it, a head is not named.
        assert!(runner("moved", &runners).is_none());
        let now = Instant::now();
        runners.answered(
            key("ses_moved"),
            Ok(Some("thalamus-harness".into())),
            None,
            now,
        );
        runners.answered(key("ses_plugin"), Ok(None), None, now);
        assert_eq!(
            runner("moved", &runners).as_deref(),
            Some("thalamus-harness")
        );
        // A head no Thalamus runner serves is named by its harness.
        assert_eq!(runner("plugin", &runners).as_deref(), Some("opencode"));
        // A Broca session's runner never names a head.
        assert_eq!(head_runner(Some("broca".into())), None);
        assert_eq!(
            head_runner(Some("thalamus-pi".into())).as_deref(),
            Some("thalamus-pi")
        );
    }

    #[test]
    fn another_link_looks_a_runner_up_again_and_keeps_its_name() {
        let key = key("ses_a");
        let now = Instant::now() + RUNNER_TRUSTED;
        let mut runners = Runners::default();
        runners.answered(key.clone(), Ok(Some("thalamus-pi".into())), None, now);
        let named = runners.context_ref(key.clone());
        assert!(runners.look_up(&key, None, true, now).is_none());
        runners.read_over(&key, now);
        assert_eq!(runners.context_ref(key.clone()), named);
        assert!(runners.look_up(&key, None, true, now).is_some());
    }

    #[test]
    fn a_refused_runner_is_looked_up_again_at_most_once_a_minute() {
        let key = key("ses_a");
        let mut runners = Runners::default();
        let now = Instant::now();
        runners.known.insert(
            key.clone(),
            Looked {
                runner: None,
                at: now,
            },
        );
        let named = runners.context_ref(key.clone()).unwrap();
        assert_eq!(
            runners.take_refusal(&named, None, now),
            (false, false),
            "a fresh runner was looked up again"
        );
        let later = now + RUNNER_TRUSTED;
        assert_eq!(runners.take_refusal(&named, None, later), (true, false));
        // What was read is held under the name, so it stays meanwhile.
        assert_eq!(runners.context_ref(key.clone()), Some(named.clone()));
        let next = runners.look_up(&key, None, true, later).unwrap();
        assert!(runners.apply_lookup(&key, next, later).0);
        assert_eq!(
            runners.take_refusal(&named, None, later),
            (false, false),
            "a refusal before the lookup answered read again"
        );
    }

    /// Entorhinal restarting ends its watch and fails the lookup that
    /// follows. The context shown is held under the runner's name, so a name
    /// that fell back to the harness would empty it.
    #[test]
    fn a_failed_lookup_keeps_the_runners_name() {
        let key = key("ses_a");
        let now = Instant::now();
        let mut runners = Runners::default();
        let watched = Some(Some("thalamus-pi".into()));
        let next = runners.look_up(&key, watched, true, now).unwrap();
        runners.apply_lookup(&key, next, now);
        let named = runners.context_ref(key.clone());
        let next = runners.look_up(&key, None, true, now).unwrap();
        assert!(runners.apply_lookup(&key, next, now).0);
        assert!(!runners.answered(key.clone(), Err(()), None, now));
        assert_eq!(runners.context_ref(key), named);
    }

    #[test]
    fn a_refusal_naming_the_runner_is_taken_at_once_and_one_naming_the_same_is_not() {
        let key = key("ses_moved");
        let mut runners = Runners::default();
        let now = Instant::now();
        runners.known.insert(
            key.clone(),
            Looked {
                runner: None,
                at: now,
            },
        );
        // Named by its harness, the moved head is refused naming its runner.
        let harness_name = runners.context_ref(key.clone()).unwrap();
        assert!(
            runners
                .take_refusal(&harness_name, Some("thalamus-harness".into()), now)
                .0
        );
        let moved = runners.context_ref(key).unwrap();
        assert_eq!(moved.runner, "thalamus-harness");
        // A refusal naming the runner already used changes nothing, so it
        // can't loop; nor does one naming none within the trusted minute.
        assert!(
            !runners
                .take_refusal(&moved, Some("thalamus-harness".into()), now)
                .0
        );
        assert!(!runners.take_refusal(&moved, None, now).0);
    }

    #[test]
    fn an_authoritative_watch_ignores_a_conflicting_context_refusal() {
        let key = key("ses_a");
        let now = Instant::now();
        let mut runners = Runners::default();
        let watched = Some(Some("thalamus-pi".into()));
        let next = runners.look_up(&key, watched.clone(), true, now).unwrap();
        assert!(!runners.apply_lookup(&key, next, now).0);
        let session = runners.context_ref(key.clone()).unwrap();
        let later = now + RUNNER_TRUSTED;
        assert!(runners.look_up(&key, watched, true, later).is_none());
        assert!(
            !runners
                .take_refusal(&session, Some("thalamus-harness".into()), later)
                .0,
            "an authoritative watch must not change names after a refusal"
        );
        assert_eq!(runners.context_ref(key), Some(session));
    }

    #[test]
    fn a_lost_watch_keeps_its_name_but_allows_one_fallback_immediately() {
        let key = key("ses_a");
        let now = Instant::now();
        let mut runners = Runners::default();
        // A complete watch with no binding still answers and names by harness.
        let next = runners.look_up(&key, Some(None), true, now).unwrap();
        assert!(!runners.apply_lookup(&key, next, now).0);
        let session = runners.context_ref(key.clone()).unwrap();
        assert_eq!(session.runner, "opencode");

        // Losing authority makes the lookup due even if there is no connection yet.
        let next = runners.look_up(&key, None, false, now).unwrap();
        assert!(!runners.apply_lookup(&key, next, now).0);
        assert_eq!(runners.context_ref(key.clone()), Some(session));
        let next = runners.look_up(&key, None, true, now).unwrap();
        assert!(runners.apply_lookup(&key, next, now).0);
        assert!(runners.look_up(&key, None, true, now).is_none());

        runners.answered(key.clone(), Err(()), None, now);
        assert_eq!(runners.context_ref(key.clone()).unwrap().runner, "opencode");
        assert!(
            runners
                .look_up(&key, None, true, now + Duration::from_secs(59))
                .is_none()
        );
        assert!(
            runners
                .look_up(&key, None, true, now + RUNNER_TRUSTED)
                .is_some()
        );
    }

    #[test]
    fn an_equal_runner_answer_refreshes_the_timestamp_without_reporting_a_new_name() {
        let mut runners = Runners::default();
        let home: Key = ("opencode".into(), "home".into());
        let start = Instant::now();
        let reply = || Ok(Some("thalamus-pi".into()));
        assert!(runners.answered(home.clone(), reply(), None, start));
        let later = start + RUNNER_TRUSTED;
        assert!(!runners.answered(home.clone(), reply(), None, later));
        assert!(runners.look_up(&home, None, true, later).is_none());
        assert!(
            runners
                .look_up(&home, None, true, later + RUNNER_TRUSTED)
                .is_some()
        );
        assert!(runners.answered(home.clone(), Ok(None), None, later));
        assert!(!runners.answered(home.clone(), Err(()), None, later));
        assert!(runners.answered(home, reply(), None, later));
    }

    #[test]
    fn a_recovered_watch_wins_over_a_pending_lookup() {
        let key = key("ses_a");
        let now = Instant::now();
        let mut runners = Runners::default();
        let next = runners.look_up(&key, None, true, now).unwrap();
        assert!(runners.apply_lookup(&key, next, now).0);
        runners.answered(key.clone(), Ok(Some("thalamus-pi".into())), Some(None), now);
        assert_eq!(runners.context_ref(key).unwrap().runner, "opencode");
    }

    #[test]
    fn the_shown_fonsos_are_named_once_each_the_focused_one_first() {
        let shown = shown_agents(
            Some("moved".into()),
            [
                "pending".into(),
                "moved".into(),
                String::new(),
                "no-home".into(),
            ],
        );
        assert_eq!(shown, ["moved", "pending", "no-home"]);
    }

    #[test]
    fn context_reads_keep_only_the_current_names_of_shown_homes() {
        let homes = [("moved", "ses_moved"), ("pending", "ses_pending")].map(|(agent, session)| {
            ShownHome {
                agent: agent.into(),
                key: key(session),
            }
        });

        let now = Instant::now();
        let mut runners = Runners::default();
        runners.answered(
            key("ses_moved"),
            Ok(Some("thalamus-harness".into())),
            None,
            now,
        );
        runners.answered(key("ses_hidden"), Ok(None), None, now);
        let reads = ContextSessions::for_homes(&homes, &runners);
        let current = SessionRef {
            harness: "opencode".into(),
            runner: "thalamus-harness".into(),
            session: "ses_moved".into(),
        };
        assert_eq!(reads.sessions(), std::slice::from_ref(&current));
        assert!(reads.keeps(&current));
        assert!(!reads.keeps(&SessionRef {
            runner: "opencode".into(),
            ..current
        }));
    }
}
