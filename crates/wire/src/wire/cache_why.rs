//! Why Magic Context built each view version, kept independently of the
//! current head so a cache-chart step can look up an older rewrite.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::{Duration, Instant},
};

use serde::{Deserialize, Deserializer};

use super::{
    Op,
    conn::Conn,
    context::{SessionMoves, SessionRef},
    memories,
};
pub use memories::{Failure, RefusalKind};

/// Uses the other Magic Context reads' session subject and decoder, which
/// requires the reply inside `{"result": …}` and refuses a bare body.
/// The caller supplies distinct versions;
/// [`CacheWhy::due`] enforces the service's 100-version batch limit.
pub fn read(session: &SessionRef, versions: &[u64]) -> Read {
    Read(memories::read(
        Op::McContextCacheWhy,
        serde_json::json!({"session": session, "views": versions}),
    ))
}

/// Reuses the memories reply format without sending a session read through
/// the consumer used for this computer's memories.
pub struct Read(memories::Read<Ready>);

impl Read {
    pub fn op(&self) -> Op {
        self.0.op()
    }

    pub fn params(&self) -> &serde_json::Value {
        self.0.params()
    }

    pub fn decode(&self, bytes: &[u8]) -> Result<memories::Reply<Ready>, Failure> {
        self.0.decode(bytes)
    }

    pub async fn fetch(
        &self,
        conn: &Conn,
        moves: &SessionMoves,
    ) -> Result<memories::Reply<Ready>, Failure> {
        let (bytes, _) = moves
            .read(conn, self.op(), self.params().clone())
            .await
            .map_err(|error| Failure::from_call(&error))?;
        self.decode(&bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cause {
    OverLimit,
    CacheLost,
    HistoryChanged,
    HistoryRefresh,
    Execute,
    ExplicitFlush,
    Other(String),
}

impl<'de> Deserialize<'de> for Cause {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "over_limit" => Self::OverLimit,
            "cache_lost" => Self::CacheLost,
            "history_changed" => Self::HistoryChanged,
            "history_refresh" => Self::HistoryRefresh,
            "execute" => Self::Execute,
            "explicit_flush" => Self::ExplicitFlush,
            other => Self::Other(other.to_string()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Offered,
    Accepted,
    Applied,
    Refused,
    Undelivered,
    Other(String),
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "offered" => Self::Offered,
            "accepted" => Self::Accepted,
            "applied" => Self::Applied,
            "refused" => Self::Refused,
            "undelivered" => Self::Undelivered,
            other => Self::Other(other.to_string()),
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ModelChange {
    /// Null before the session has a previously recorded model.
    pub prev: Option<String>,
    pub new: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Changes {
    /// Null or absent when the model did not change.
    pub model: Option<ModelChange>,
    /// The producer sends only null today; the non-null shape is not yet
    /// set. Keep any future payload without guessing a structure for it.
    pub system_prompt: Option<serde_json::Value>,
    /// Like system_prompt, only null has a defined shape today. A future
    /// payload is retained so a reader can tell whether the tool set changed.
    pub tool_set: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Decision {
    pub view_version: u64,
    pub at_ms: i64,
    pub cause: Cause,
    pub status: Status,
    pub dropped_count: u64,
    pub dropped_tokens: u64,
    pub emergency: bool,
    pub materialized: bool,
    /// Not every offered view has an input-token reading.
    pub input_tokens: Option<u64>,
    pub changes: Changes,
    pub identity_delta: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Retention {
    pub days: u64,
    /// Null when the session has no retained decision.
    pub oldest_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum State {
    Ready,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Ready {
    state: State,
    /// Decode rows independently: a malformed decision must not hide the
    /// readable decisions in the same batch. The list itself is required.
    #[serde(deserialize_with = "memories::rows")]
    pub decisions: Vec<Decision>,
    pub missing: Vec<u64>,
    pub retention: Retention,
}

/// A version absent from the cache has never been asked for (or was evicted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    InFlight,
    Known(Box<Decision>),
    /// The service never built this version, or its record aged out.
    Missing,
    Failed {
        at: Instant,
        failure: Failure,
    },
}

const RETRY_AFTER: Duration = Duration::from_secs(30);
const MAX_BATCH: usize = 100;
const MAX_VERSIONS: usize = 200;

#[derive(Default)]
pub struct CacheWhy {
    sessions: HashMap<SessionRef, Session>,
}

#[derive(Default)]
struct Session {
    versions: BTreeMap<u64, Version>,
    revision: u64,
}

impl CacheWhy {
    pub fn of(&self, session: &SessionRef, version: u64) -> Option<&Version> {
        self.sessions.get(session)?.versions.get(&version)
    }

    /// Read-only, so asking on every draw never notifies observers or starts
    /// another read for a final answer, an in-flight batch or a recent failure.
    pub fn due(&self, session: &SessionRef, versions: &[u64]) -> Vec<u64> {
        self.due_at(session, versions, Instant::now())
    }

    fn due_at(&self, session: &SessionRef, versions: &[u64], now: Instant) -> Vec<u64> {
        let mut seen = HashSet::new();
        versions
            .iter()
            .copied()
            .filter(|version| seen.insert(*version))
            .filter(|version| available(self.of(session, *version), now) == Availability::Due)
            .take(MAX_BATCH)
            .collect()
    }

    /// Whether anything is held, or being read, for a session `gone` names.
    pub fn holds(&self, gone: impl Fn(&SessionRef) -> bool) -> bool {
        self.sessions
            .iter()
            .any(|(session, held)| gone(session) && !held.versions.is_empty())
    }

    /// Drops what is held for the sessions `gone` names, the reads under way
    /// included: nothing will answer those. The count of changes goes on, so
    /// a [`Batch`] looks at what is due again.
    pub fn forget(&mut self, gone: impl Fn(&SessionRef) -> bool) {
        for (session, held) in &mut self.sessions {
            if gone(session) && !held.versions.is_empty() {
                held.versions.clear();
                held.revision += 1;
            }
        }
    }

    /// The reads under way for the sessions `stopped` names were stopped, and
    /// are asked for again. What was read stays. Returns whether there were any.
    pub fn drop_unanswered(&mut self, stopped: impl Fn(&SessionRef) -> bool) -> bool {
        let mut any = false;
        for (session, held) in &mut self.sessions {
            if !stopped(session) {
                continue;
            }
            let before = held.versions.len();
            held.versions
                .retain(|_, version| *version != Version::InFlight);
            if held.versions.len() != before {
                held.revision += 1;
                any = true;
            }
        }
        any
    }

    /// Reserve only versions returned by [`Self::due`], before starting IO.
    pub fn begin(&mut self, session: &SessionRef, versions: &[u64]) {
        let due = self.due(session, versions);
        if due.is_empty() {
            return;
        }
        let held = self.sessions.entry(session.clone()).or_default();
        for version in due {
            held.versions.insert(version, Version::InFlight);
        }
        trim(&mut held.versions);
        held.revision += 1;
    }

    /// Only the versions in this batch can change. An unreadable or omitted
    /// row is retryable, never silently treated as a final missing answer.
    pub fn landed(
        &mut self,
        session: &SessionRef,
        versions: &[u64],
        result: Result<memories::Reply<Ready>, Failure>,
    ) {
        self.landed_at(session, versions, result, Instant::now());
    }

    fn landed_at(
        &mut self,
        session: &SessionRef,
        versions: &[u64],
        result: Result<memories::Reply<Ready>, Failure>,
        now: Instant,
    ) {
        let Some(held) = self.sessions.get_mut(session) else {
            return;
        };
        if let Err(error) = &result
            && !error.session_moved()
        {
            // One log for the batch, not one for every requested version.
            crate::log_line!("magic-context cache reasons: {error:?}");
        }
        let mut changed = false;
        for version in versions {
            // An evicted version must not displace newer versions when an
            // older batch finally lands.
            if held.versions.get(version) != Some(&Version::InFlight) {
                continue;
            }
            let answer = match &result {
                Ok(reply) => {
                    if let Some(decision) = reply
                        .data
                        .decisions
                        .iter()
                        .find(|decision| decision.view_version == *version)
                    {
                        Version::Known(Box::new(decision.clone()))
                    } else if reply.data.missing.contains(version) {
                        Version::Missing
                    } else {
                        Version::Failed {
                            at: now,
                            failure: Failure::Unreadable("no answer for requested version".into()),
                        }
                    }
                }
                Err(failure) => Version::Failed {
                    at: now,
                    failure: failure.clone(),
                },
            };
            held.versions.insert(*version, answer);
            changed = true;
        }
        if changed {
            held.revision += 1;
        }
    }
}

#[derive(PartialEq, Eq)]
enum Availability {
    Due,
    RetryAt(Instant),
    Held,
}

fn available(version: Option<&Version>, now: Instant) -> Availability {
    match version {
        None => Availability::Due,
        Some(Version::Failed { at, .. }) if now < *at + RETRY_AFTER => {
            Availability::RetryAt(*at + RETRY_AFTER)
        }
        Some(Version::Failed { .. }) => Availability::Due,
        Some(Version::Known(_) | Version::Missing | Version::InFlight) => Availability::Held,
    }
}

/// A session's measured versions, with the next request kept until an answer,
/// a reservation or a failure's retry time can change it.
pub struct Batch {
    versions: Vec<u64>,
    start: usize,
    checked: Option<Checked>,
    #[cfg(any(test, feature = "test-support"))]
    visits: usize,
}

struct Checked {
    session: SessionRef,
    revision: u64,
    retry_at: Option<Instant>,
    due: Vec<u64>,
    next: usize,
}

impl Batch {
    pub fn new(mut versions: Vec<u64>) -> Self {
        versions.sort_unstable();
        versions.dedup();
        Self {
            versions,
            start: 0,
            checked: None,
            #[cfg(any(test, feature = "test-support"))]
            visits: 0,
        }
    }

    pub fn due(&mut self, cache: &CacheWhy, session: &SessionRef) -> &[u64] {
        self.due_at(cache, session, Instant::now())
    }

    fn due_at(&mut self, cache: &CacheWhy, session: &SessionRef, now: Instant) -> &[u64] {
        let held = cache.sessions.get(session);
        let revision = held.map_or(0, |held| held.revision);
        if !self.checked.as_ref().is_some_and(|checked| {
            &checked.session == session
                && checked.revision == revision
                && checked.retry_at.is_none_or(|retry| now < retry)
        }) {
            let mut checked = Checked {
                session: session.clone(),
                revision,
                retry_at: None,
                due: Vec::new(),
                next: self.start,
            };
            let versions = self.versions.iter().enumerate();
            for (at, version) in versions
                .clone()
                .skip(self.start)
                .chain(versions.take(self.start))
            {
                #[cfg(any(test, feature = "test-support"))]
                {
                    self.visits += 1;
                }
                match available(held.and_then(|held| held.versions.get(version)), now) {
                    Availability::Due => {
                        checked.due.push(*version);
                        if checked.due.len() == MAX_BATCH {
                            checked.next = (at + 1) % self.versions.len();
                            break;
                        }
                    }
                    Availability::RetryAt(at) => {
                        checked.retry_at = Some(checked.retry_at.map_or(at, |retry| at.min(retry)));
                    }
                    Availability::Held => {}
                }
            }
            self.checked = Some(checked);
        }
        &self.checked.as_ref().unwrap().due
    }

    /// Advance only once a read starts. Otherwise keep trying the same batch
    /// when the connection is unavailable, without scanning the views again.
    pub fn dispatched(&mut self) {
        if let Some(checked) = self.checked.take() {
            // Views the cache just evicted must not fill every batch ahead of
            // the views that have not yet been asked for.
            self.start = checked.next;
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn visits(&self) -> usize {
        self.visits
    }
}

fn trim(held: &mut BTreeMap<u64, Version>) {
    while held.len() > MAX_VERSIONS {
        held.pop_first();
    }
}

/// Why Magic Context built a view, as one line for a cache-chart bust:
/// "Magic Context rebuilt the view because the context was over its limit,
/// and dropped 12 items, 8,412 tokens". A cause this app doesn't know is said
/// to be one, never guessed at.
pub fn words(decision: &Decision) -> String {
    let because = match &decision.cause {
        Cause::OverLimit => Some("the context was over its limit"),
        Cause::CacheLost => Some("the provider’s cache was already lost"),
        Cause::HistoryChanged => Some("the chat history changed"),
        Cause::HistoryRefresh => Some("it refreshed its summary of the history"),
        Cause::Execute => Some("it carried out its queued reductions"),
        Cause::ExplicitFlush => Some("a flush was asked for"),
        Cause::Other(_) => None,
    };
    let mut text = match because {
        Some(because) => format!("Magic Context rebuilt the view because {because}"),
        None => "Magic Context rebuilt the view for a reason this app doesn\u{2019}t know".into(),
    };
    let mut did = Vec::new();
    if decision.dropped_count > 0 {
        let items = if decision.dropped_count == 1 {
            "item"
        } else {
            "items"
        };
        did.push(format!(
            "dropped {} {items}, {} tokens",
            crate::model::number(decision.dropped_count as f64),
            crate::model::number(decision.dropped_tokens as f64)
        ));
    }
    if decision.materialized {
        did.push("folded the history again".to_string());
    }
    if !did.is_empty() {
        text.push_str(", and ");
        text.push_str(&did.join(" and "));
    }
    if decision.emergency {
        text.push_str(", as an emergency");
    }
    // What else changed with the view. The prompt's and tools' changes have
    // no set shape yet, so only that they changed is said.
    let mut changed = Vec::new();
    if let Some(model) = &decision.changes.model {
        changed.push(match &model.prev {
            Some(prev) => format!("the model changed from {prev} to {}", model.new),
            None => format!("the model changed to {}", model.new),
        });
    }
    if decision.changes.system_prompt.is_some() {
        changed.push("its system prompt changed".to_string());
    }
    if decision.changes.tool_set.is_some() {
        changed.push("its tools changed".to_string());
    }
    if !changed.is_empty() {
        text.push_str("; ");
        text.push_str(&changed.join(", and "));
    }
    text
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn sample(name: &str) -> Value {
        let raw = match name {
            "views" => fixture!("mc-app-read-samples-v18/cache-why-views.json"),
            "missing" => fixture!("mc-app-read-samples-v18/cache-why-views-missing.json"),
            "too_many" => fixture!("mc-app-read-samples-v18/cache-why-views-too-many.json"),
            _ => panic!("unknown sample"),
        };
        serde_json::from_str(raw).unwrap()
    }

    fn session() -> SessionRef {
        SessionRef {
            harness: "opencode2".into(),
            runner: "thalamus-harness".into(),
            session: "s".into(),
        }
    }

    fn reply(name: &str) -> Result<memories::Reply<Ready>, Failure> {
        read(&session(), &[]).decode(&serde_json::to_vec(&sample(name)["response"]).unwrap())
    }

    /// Each cause reads as its own reason, what Magic Context did with the
    /// view follows, and an unknown cause is said to be unknown.
    #[test]
    fn cache_why_words_say_each_cause_and_what_it_did() {
        let decision = |cause: Cause| Decision {
            view_version: 1,
            at_ms: 0,
            cause,
            status: Status::Applied,
            dropped_count: 0,
            dropped_tokens: 0,
            emergency: false,
            materialized: false,
            input_tokens: None,
            changes: Changes {
                model: None,
                system_prompt: None,
                tool_set: None,
            },
            identity_delta: Vec::new(),
        };
        assert_eq!(
            words(&decision(Cause::OverLimit)),
            "Magic Context rebuilt the view because the context was over its limit"
        );
        assert_eq!(
            words(&decision(Cause::Other("some_future_cause".into()))),
            "Magic Context rebuilt the view for a reason this app doesn\u{2019}t know"
        );
        let mut full = decision(Cause::Execute);
        full.dropped_count = 12;
        full.dropped_tokens = 8412;
        full.materialized = true;
        full.emergency = true;
        full.changes.model = Some(ModelChange {
            prev: Some("a/one".into()),
            new: "a/two".into(),
        });
        full.changes.tool_set = Some(serde_json::json!({}));
        assert_eq!(
            words(&full),
            "Magic Context rebuilt the view because it carried out its queued reductions, \
             and dropped 12 items, 8,412 tokens and folded the history again, as an \
             emergency; the model changed from a/one to a/two, and its tools changed"
        );
        let mut one = decision(Cause::OverLimit);
        one.dropped_count = 1;
        one.dropped_tokens = 40;
        assert!(
            words(&one).ends_with("and dropped 1 item, 40 tokens"),
            "{}",
            words(&one)
        );
    }

    #[test]
    fn requests_match_all_view_samples_and_use_the_app_read_service() {
        for name in ["views", "missing", "too_many"] {
            let sample = sample(name);
            let versions: Vec<u64> =
                serde_json::from_value(sample["request"]["params"]["views"].clone()).unwrap();
            let read = read(&session(), &versions);
            assert_eq!(read.params(), &sample["request"]["params"]);
            assert_eq!(read.op().name(), sample["request"]["method"]);
            assert_eq!(read.op().module(), "magic-context");
            let (target, _, body) = crate::wire::request(read.op(), read.params());
            assert!(matches!(
                target,
                subc_protocol::RouteTarget::InternalService { module_id, service_id }
                    if module_id == "magic-context" && service_id == "mc-app-read"
            ));
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                sample["request"]
            );
        }
    }

    #[test]
    fn every_sample_decision_keeps_its_exact_cause_status_and_counts() {
        let reply = reply("views").unwrap();
        let expected = [
            (Cause::OverLimit, Status::Applied),
            (Cause::ExplicitFlush, Status::Applied),
            (Cause::CacheLost, Status::Accepted),
            (Cause::HistoryChanged, Status::Refused),
            (Cause::HistoryRefresh, Status::Undelivered),
            (Cause::Execute, Status::Offered),
            (Cause::Other("some_future_cause".into()), Status::Accepted),
        ];
        assert_eq!(reply.data.decisions.len(), expected.len());
        for (index, (decision, (cause, status))) in
            reply.data.decisions.iter().zip(expected).enumerate()
        {
            assert_eq!(decision.view_version, index as u64 + 1);
            assert_eq!(decision.at_ms, 1_699_999_580_000 + index as i64 * 60_000);
            assert_eq!(decision.cause, cause);
            assert_eq!(decision.status, status);
            assert_eq!(decision.dropped_count, 0);
            assert_eq!(decision.dropped_tokens, 0);
            assert!(!decision.emergency);
            assert!(!decision.materialized);
            assert_eq!(decision.input_tokens, None);
        }
        assert_eq!(reply.data.missing, [8]);
        assert_eq!(reply.data.retention.days, 30);
        assert_eq!(reply.data.retention.oldest_at_ms, Some(1_699_999_580_000));
        assert_eq!(reply.data.decisions[0].identity_delta, ["model"]);
    }

    #[test]
    fn unknown_cause_is_preserved() {
        let decisions = reply("views").unwrap().data.decisions;
        let unknown = decisions.iter().find(|row| row.view_version == 7).unwrap();
        assert_eq!(unknown.cause, Cause::Other("some_future_cause".into()));
    }

    #[test]
    fn change_members_and_unknown_status_survive_decoding() {
        let decoded = reply("views").unwrap();
        assert_eq!(
            decoded.data.decisions[0].changes,
            Changes {
                model: Some(ModelChange {
                    prev: None,
                    new: "provider/model".into()
                }),
                system_prompt: None,
                tool_set: None,
            }
        );
        assert!(decoded.data.decisions[1].changes.model.is_none());
        let mut sample = sample("views");
        let row = &mut sample["response"]["result"]["decisions"][0];
        row["status"] = json!("future_status");
        row["input_tokens"] = json!(1234);
        row["dropped_count"] = json!(2);
        row["dropped_tokens"] = json!(567);
        row["emergency"] = json!(true);
        row["materialized"] = json!(true);
        row["changes"] = json!({
            "model": {"prev": "provider/old", "new": "provider/new"},
            "system_prompt": {"future": ["old", "new"]},
            "tool_set": ["future", {"shape": true}]
        });
        let decoded = read(&session(), &[1])
            .decode(&serde_json::to_vec(&sample["response"]).unwrap())
            .unwrap();
        let row = &decoded.data.decisions[0];
        assert_eq!(row.status, Status::Other("future_status".into()));
        assert_eq!(row.input_tokens, Some(1234));
        assert_eq!((row.dropped_count, row.dropped_tokens), (2, 567));
        assert!(row.emergency && row.materialized);
        assert_eq!(
            row.changes.model,
            Some(ModelChange {
                prev: Some("provider/old".into()),
                new: "provider/new".into(),
            })
        );
        assert_eq!(
            row.changes.system_prompt,
            Some(json!({"future": ["old", "new"]}))
        );
        assert_eq!(
            row.changes.tool_set,
            Some(json!(["future", {"shape": true}]))
        );
    }

    #[test]
    fn bare_reply_is_refused() {
        let sample = sample("views");
        let read = read(&session(), &[1]);
        assert!(
            read.decode(&serde_json::to_vec(&sample["response"]).unwrap())
                .is_ok()
        );
        assert!(matches!(
            read.decode(&serde_json::to_vec(&sample["response"]["result"]).unwrap()),
            Err(Failure::Unreadable(_))
        ));
    }

    #[test]
    fn too_many_sample_is_an_invalid_params_refusal() {
        assert!(matches!(
            reply("too_many"),
            Err(Failure::Refused { kind: RefusalKind::InvalidParams, message })
                if message == "Invalid views."
        ));
    }

    #[test]
    fn due_skips_missing_versions() {
        let mut state = CacheWhy::default();
        state.begin(&session(), &[47]);
        state.landed(&session(), &[47], reply("missing"));
        assert_eq!(state.of(&session(), 47), Some(&Version::Missing));
        assert_eq!(state.due(&session(), &[47, 48]), [48]);
    }

    #[test]
    fn due_is_read_only_distinct_and_skips_known_inflight_and_recent_failures() {
        let now = Instant::now();
        let mut state = CacheWhy::default();
        state.begin(&session(), &[1, 8]);
        state.landed(&session(), &[1, 8], reply("views"));
        state.begin(&session(), &[2, 3]);
        state.landed_at(
            &session(),
            &[3],
            Err(Failure::Transport("offline".into())),
            now,
        );
        assert!(
            matches!(state.of(&session(), 1), Some(Version::Known(row)) if row.view_version == 1)
        );
        let versions = [1, 8, 2, 3, 9, 9];
        assert_eq!(state.due_at(&session(), &versions, now), [9]);
        assert_eq!(
            state.due_at(&session(), &versions, now + Duration::from_secs(29)),
            [9]
        );
        assert_eq!(
            state.due_at(&session(), &versions, now + RETRY_AFTER),
            [3, 9]
        );
        assert_eq!(
            state.of(&session(), 9),
            None,
            "due must not reserve versions"
        );
        let many: Vec<u64> = (1000..1300).collect();
        assert_eq!(
            state.due(&session(), &many),
            (1000..1100).collect::<Vec<_>>()
        );
    }

    #[test]
    fn unreadable_decision_does_not_erase_neighbors_or_become_missing() {
        let mut sample = sample("views");
        sample["response"]["result"]["decisions"][0]["emergency"] = json!("not a boolean");
        let read = read(&session(), &[1, 2, 8]);
        let decoded = read
            .decode(&serde_json::to_vec(&sample["response"]).unwrap())
            .unwrap();
        assert_eq!(decoded.data.decisions.len(), 6);
        assert_eq!(decoded.data.decisions[0].view_version, 2);
        let mut state = CacheWhy::default();
        state.begin(&session(), &[1, 2, 8]);
        state.landed(&session(), &[1, 2, 8], Ok(decoded));
        assert!(matches!(
            state.of(&session(), 1),
            Some(Version::Failed { .. })
        ));
        assert!(matches!(state.of(&session(), 2), Some(Version::Known(_))));
        assert_eq!(state.of(&session(), 8), Some(&Version::Missing));
    }

    #[test]
    fn refusal_fails_the_batch_and_allows_retry_after_thirty_seconds() {
        let now = Instant::now();
        let mut state = CacheWhy::default();
        state.begin(&session(), &[1, 2]);
        state.landed_at(&session(), &[1, 2], reply("too_many"), now);
        for version in [1, 2] {
            assert!(matches!(
                state.of(&session(), version),
                Some(Version::Failed {
                    failure: Failure::Refused {
                        kind: RefusalKind::InvalidParams,
                        ..
                    },
                    ..
                })
            ));
        }
        assert!(state.due_at(&session(), &[1, 2], now).is_empty());
        assert_eq!(state.due_at(&session(), &[1, 2], now + RETRY_AFTER), [1, 2]);
    }

    #[test]
    fn measured_batch_skips_held_views_until_its_own_reply_or_retry() {
        let now = Instant::now();
        let subject = session();
        let mut state = CacheWhy::default();
        let mut batch = Batch::new(vec![1, 1, 8]);
        assert_eq!(batch.due_at(&state, &subject, now), [1, 8]);
        state.begin(&subject, &[1, 8]);
        batch.dispatched();
        assert!(batch.due_at(&state, &subject, now).is_empty());
        let visits = batch.visits();
        let other = SessionRef {
            runner: "new".into(),
            ..subject.clone()
        };
        state.begin(&other, &[1]);
        assert!(batch.due_at(&state, &subject, now).is_empty());
        assert_eq!(batch.visits(), visits, "another session changed");

        state.landed_at(&subject, &[1], reply("views"), now);
        state.landed_at(&subject, &[8], reply("too_many"), now);
        assert!(batch.due_at(&state, &subject, now).is_empty());
        assert_eq!(batch.visits(), visits + 2, "the answer was not checked");
        assert!(
            batch
                .due_at(&state, &subject, now + Duration::from_secs(29))
                .is_empty()
        );
        assert_eq!(batch.visits(), visits + 2, "a failure is not ready yet");
        assert_eq!(batch.due_at(&state, &subject, now + RETRY_AFTER), [8]);
        assert_eq!(batch.due_at(&state, &other, now + RETRY_AFTER), [8]);
        let moved = SessionRef {
            runner: "moved".into(),
            ..subject
        };
        assert_eq!(batch.due_at(&state, &moved, now + RETRY_AFTER), [1, 8]);
    }

    #[test]
    fn measured_batch_reaches_every_view_despite_evictions() {
        let views = (1..=5_000).collect::<Vec<_>>();
        let subject = session();
        let mut state = CacheWhy::default();
        let mut batch = Batch::new(views.clone());
        let mut asked = HashSet::new();
        for _ in 0..50 {
            let due = batch.due(&state, &subject);
            assert_eq!(due.len(), MAX_BATCH);
            asked.extend(due.iter().copied());
            state.begin(&subject, due);
            batch.dispatched();
        }
        assert_eq!(asked.len(), views.len(), "evictions starved unasked views");
        assert!(views.into_iter().all(|version| asked.contains(&version)));
    }

    #[test]
    fn sessions_are_isolated_and_oldest_versions_are_evicted_first() {
        let mut state = CacheWhy::default();
        for start in [1, 101, 201] {
            state.begin(&session(), &(start..start + 100).collect::<Vec<_>>());
        }
        assert_eq!(state.sessions[&session()].versions.len(), 200);
        assert!(state.of(&session(), 100).is_none());
        assert_eq!(state.of(&session(), 101), Some(&Version::InFlight));
        assert_eq!(state.of(&session(), 300), Some(&Version::InFlight));
        state.landed(&session(), &[1, 8], reply("views"));
        assert_eq!(state.sessions[&session()].versions.len(), 200);
        assert!(
            state.of(&session(), 1).is_none(),
            "old landing cannot resurrect evicted versions"
        );
        for other in [
            SessionRef {
                harness: "pi".into(),
                ..session()
            },
            SessionRef {
                runner: "another-runner".into(),
                ..session()
            },
            SessionRef {
                session: "another-session".into(),
                ..session()
            },
        ] {
            assert_eq!(state.due(&other, &[101]), [101]);
            state.begin(&other, &[101]);
        }
        assert_eq!(state.sessions.len(), 4);
    }

    #[test]
    fn envelope_identity_and_ready_state_are_required() {
        let read = read(&session(), &[1]);
        for (field, value) in [
            ("schema", json!(2)),
            ("op", json!("context.head")),
            ("state", json!("waiting")),
        ] {
            let mut sample = sample("views");
            sample["response"]["result"][field] = value;
            assert!(matches!(
                read.decode(&serde_json::to_vec(&sample["response"]).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
        let mut sample = sample("missing");
        sample["response"]["result"]["retention"]["oldest_at_ms"] = Value::Null;
        assert_eq!(
            read.decode(&serde_json::to_vec(&sample["response"]).unwrap())
                .unwrap()
                .data
                .retention
                .oldest_at_ms,
            None
        );
    }
}
