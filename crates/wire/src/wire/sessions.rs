//! Entorhinal's open session bindings, shared by chat readers and context naming.

use std::{collections::HashMap, future::Future, sync::Arc};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::CallError;
use tokio::sync::{mpsc, watch};

#[cfg(test)]
use super::request;
use super::{Op, SnapshotEvent, SnapshotWatch, call_options, conn::Conn, transcript::Key};

/// The open session's identity, runner and fields for choosing the home session.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub harness: String,
    pub session: String,
    /// A binding can have no recorded runner (including older registrations).
    #[serde(default)]
    pub runner: Option<String>,
    /// Entorhinal omits this member for a head session and sends
    /// `"delegated"` for one opened for delegated work, such as a worker's.
    /// Only its presence is used, so a role this build has never seen is
    /// still not a head. Absent means head, and so does `null`: Entorhinal
    /// never sends `null`, and reading one as a role would leave an Alfonso
    /// with no home session.
    #[serde(default)]
    pub role: Option<Value>,
    /// Entorhinal always sends an epoch millisecond timestamp. If it is missing,
    /// the row can still supply a runner but ranks below rows with a time.
    #[serde(default)]
    pub registered_at_ms: Option<i64>,
    /// Whether the session still runs, such as `active`, or `gone` once its
    /// host has ended it. An open list can still hold a gone row. A row
    /// without it, as builds before liveness sent, counts as running.
    #[serde(default)]
    pub liveness: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Removed {
    harness: String,
    session: String,
}

#[derive(Clone, Debug)]
pub enum Notice {
    Resync {
        sessions: Option<Vec<Row>>,
    },
    Changes {
        sessions: Vec<Row>,
        removed: Vec<Removed>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum RawNotice {
    Resync {
        /// Only a truncated resync omits rows; absence is not an empty list.
        #[serde(default)]
        sessions: Option<Vec<Value>>,
        /// Entorhinal omits this flag when all matching rows fit in the notice.
        #[serde(default)]
        truncated: bool,
    },
    Changes {
        sessions: Vec<Value>,
        removed: Vec<Value>,
    },
}

fn rows<T: serde::de::DeserializeOwned>(
    values: Vec<Value>,
    unreadable: &mut Vec<String>,
) -> Vec<T> {
    values
        .into_iter()
        .filter_map(|value| match serde_json::from_value(value) {
            Ok(row) => Some(row),
            Err(error) => {
                unreadable.push(format!("a session binding could not be read: {error}"));
                None
            }
        })
        .collect()
}

pub fn notice(body: &[u8]) -> Result<(Notice, Vec<String>), String> {
    // StreamData bodies are bare notices, unlike the enveloped unary read.
    let raw: RawNotice = serde_json::from_slice(body).map_err(|error| error.to_string())?;
    let mut unreadable = Vec::new();
    let notice = match raw {
        RawNotice::Resync {
            truncated: true, ..
        } => Notice::Resync { sessions: None },
        RawNotice::Resync {
            sessions: Some(values),
            ..
        } => Notice::Resync {
            sessions: Some(rows(values, &mut unreadable)),
        },
        RawNotice::Resync { sessions: None, .. } => {
            return Err("a full session resync omitted its rows".into());
        }
        RawNotice::Changes { sessions, removed } => Notice::Changes {
            sessions: rows(sessions, &mut unreadable),
            removed: rows(removed, &mut unreadable),
        },
    };
    Ok((notice, unreadable))
}

#[derive(Deserialize)]
struct Page {
    sessions: Vec<Value>,
    // The last page has no cursor. Both an omitted member and null end paging.
    #[serde(default)]
    next_cursor: Option<String>,
}

pub fn params(agent: &str) -> Value {
    serde_json::json!({ "agent_id": agent, "open": true })
}

async fn read_with<F, Fut>(agent: &str, mut call: F) -> Result<(Notice, Vec<String>), String>
where
    F: FnMut(Value) -> Fut,
    Fut: Future<Output = Result<Vec<u8>, String>>,
{
    let mut params = params(agent);
    let mut sessions = Vec::new();
    let mut unreadable = Vec::new();
    let mut cursors = std::collections::HashSet::new();
    loop {
        let body = call(params.clone()).await?;
        let page: Page = super::decode(&body).map_err(|error| error.to_string())?;
        sessions.extend(rows::<Row>(page.sessions, &mut unreadable));
        let Some(cursor) = page.next_cursor else {
            break;
        };
        if !cursors.insert(cursor.clone()) {
            return Err("the session list repeated its page cursor".into());
        }
        params["cursor"] = cursor.into();
    }
    Ok((
        Notice::Resync {
            sessions: Some(sessions),
        },
        unreadable,
    ))
}

async fn read(conn: &Conn, agent: &str) -> Result<(Notice, Vec<String>), String> {
    read_with(agent, |params| async move {
        conn.call(Op::AgentSessions, &params, call_options())
            .await
            .map_err(|error| error.to_string())
    })
    .await
}

/// A complete watched list can answer even a missing key. Down or incomplete
/// lists cannot answer: those consumers must keep their timed lookup available.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    rows: HashMap<Key, KeptRow>,
    complete: bool,
    live: bool,
    /// The rows came from a complete list once, so they still name the home
    /// session while the watch is down or another list is on its way.
    known: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct KeptRow {
    runner: Option<String>,
    role: Option<Value>,
    registered_at_ms: Option<i64>,
    /// Only whether the row is gone is kept, so a change between the other
    /// liveness words doesn't read as a changed list.
    gone: bool,
}

/// A comparison of the open rows, without the watch's connection status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRows(HashMap<Key, KeptRow>);

impl Row {
    fn into_entry(self) -> (Key, KeptRow) {
        let Self {
            harness,
            session,
            runner,
            role,
            registered_at_ms,
            liveness,
        } = self;
        (
            (harness, session),
            KeptRow {
                runner,
                role,
                registered_at_ms,
                gone: liveness.as_deref() == Some("gone"),
            },
        )
    }
}

/// The head the Alfonso most likely lives in: a running head before a gone
/// one, then the newest. Entorhinal has listed a worker's ended session
/// with no role, newer than the head, so recency alone can pick a worker.
fn newest_head<'a>(rows: impl IntoIterator<Item = (&'a Key, &'a KeptRow)>) -> Option<&'a Key> {
    rows.into_iter()
        .filter(|(_, row)| row.role.is_none())
        .max_by_key(|(key, row)| (!row.gone, row.registered_at_ms, *key))
        .map(|(key, _)| key)
}

impl State {
    pub fn runner(&self, harness: &str, session: &str) -> Option<Option<&str>> {
        (self.complete && self.live).then(|| {
            self.rows
                .get(&(harness.into(), session.into()))
                .and_then(|row| row.runner.as_deref())
        })
    }

    /// The home session on the holder, once the watch has had a complete open
    /// list. It stays while the watch opens again: everything shown of the
    /// Alfonso hangs on it, and a watch that ended says nothing of a move.
    pub fn head_session(&self) -> Option<&Key> {
        self.known.then(|| newest_head(&self.rows)).flatten()
    }

    pub fn needs_read(notice: &Notice) -> bool {
        matches!(notice, Notice::Resync { sessions: None })
    }

    fn apply(&mut self, notice: Notice) -> bool {
        let was_live = self.live;
        let was_complete = self.complete;
        self.live = true;
        let changed = match notice {
            Notice::Resync { sessions: None } => {
                self.complete = false;
                false
            }
            Notice::Resync {
                sessions: Some(rows),
            } => {
                let rows = rows.into_iter().map(Row::into_entry).collect();
                let changed = self.rows != rows;
                if changed {
                    self.rows = rows;
                }
                self.complete = true;
                self.known = true;
                changed
            }
            Notice::Changes { sessions, removed } => {
                let mut rows: HashMap<_, _> = sessions.into_iter().map(Row::into_entry).collect();
                let mut changed = false;
                for row in removed {
                    let key = (row.harness, row.session);
                    rows.remove(&key);
                    changed |= self.rows.remove(&key).is_some();
                }
                for (key, row) in rows {
                    if self.rows.get(&key) != Some(&row) {
                        self.rows.insert(key, row);
                        changed = true;
                    }
                }
                changed
            }
        };
        changed || !was_live || was_complete != self.complete
    }
}

pub struct AgentSessions {
    pub watch: SnapshotWatch<Notice>,
    state: watch::Sender<State>,
}

impl Default for AgentSessions {
    fn default() -> Self {
        Self {
            watch: SnapshotWatch::default(),
            state: watch::channel(State::default()).0,
        }
    }
}

impl AgentSessions {
    pub fn subscribe(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }

    pub fn runner(&self, harness: &str, session: &str) -> Option<Option<String>> {
        self.state
            .borrow()
            .runner(harness, session)
            .map(|runner| runner.map(str::to_owned))
    }

    /// Returns whether the session state published to readers changed.
    /// Watch bookkeeping is updated even when there is nothing to publish.
    pub fn apply(&mut self, event: SnapshotEvent<Notice>) -> bool {
        self.watch.status(&event);
        self.state.send_if_modified(|state| match event {
            SnapshotEvent::Notice(notice, unreadable)
            | SnapshotEvent::Read(Ok((notice, unreadable))) => {
                for reason in unreadable {
                    log_line!("sessions: {reason}");
                }
                state.apply(notice)
            }
            SnapshotEvent::Down(reason) => {
                if let Some(reason) = reason {
                    log_line!("sessions watch: {reason}");
                }
                std::mem::take(&mut state.live)
            }
            SnapshotEvent::Stopped | SnapshotEvent::Read(Err(_)) => std::mem::take(&mut state.live),
            _ => false,
        })
    }
}

#[derive(Default)]
pub struct Sessions {
    by_agent: HashMap<String, AgentSessions>,
}

impl Sessions {
    pub fn observed(&self, agent: &str) -> Option<OpenRows> {
        let held = self.by_agent.get(agent)?.state.borrow();
        (!held.rows.is_empty()).then(|| OpenRows(held.rows.clone()))
    }

    pub fn agent(&mut self, agent: &str) -> &mut AgentSessions {
        self.by_agent.entry(agent.into()).or_default()
    }

    pub fn runner(&self, agent: &str, harness: &str, session: &str) -> Option<Option<String>> {
        self.by_agent.get(agent)?.runner(harness, session)
    }

    /// The keys of the agent's last watched open rows, head and delegated.
    /// A stopped or incomplete watch can still have rows the app read from.
    pub fn keys_of(&self, agent: &str) -> Vec<Key> {
        self.by_agent
            .get(agent)
            .map(|entry| entry.state.borrow().rows.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Whether this open binding was registered for delegated work.
    pub fn delegated(&self, agent: &str, key: &Key) -> bool {
        self.by_agent.get(agent).is_some_and(|entry| {
            entry
                .state
                .borrow()
                .rows
                .get(key)
                .is_some_and(|row| row.role.as_ref().and_then(Value::as_str) == Some("delegated"))
        })
    }

    /// Drops the open rows and watch bookkeeping for an agent that will
    /// now be read from another computer. The caller must stop the old
    /// watch task and discard any queued events from it.
    pub fn forget_agent(&mut self, agent: &str) {
        self.by_agent.remove(agent);
    }

    /// Starts the agent's watch over on another link to the same computer.
    /// The open rows stay until the new watch lists them again.
    pub fn read_over(&mut self, agent: &str) {
        if let Some(entry) = self.by_agent.get_mut(agent) {
            entry.watch = SnapshotWatch::default();
            entry
                .state
                .send_if_modified(|state| std::mem::take(&mut state.live));
        }
    }

    /// The agent's home session on the computer whose Entorhinal the watch
    /// reads, once the watch has held a complete open list (`State::head_session`).
    pub fn head_of(&self, agent: &str) -> Option<Key> {
        self.by_agent
            .get(agent)?
            .state
            .borrow()
            .head_session()
            .cloned()
    }

    /// Whether a watch or its rows are held for the agent.
    pub fn holds(&self, agent: &str) -> bool {
        self.by_agent.contains_key(agent)
    }
}

/// Delta notices need an asynchronous all-pages read on a truncated resync,
/// unlike snapshot lists. Demand, terminal results, retries and idle release
/// still use the shared list-watch rules.
pub async fn follow(
    conn: Conn,
    agent: String,
    wanted: Arc<std::sync::atomic::AtomicI64>,
    tx: mpsc::UnboundedSender<SnapshotEvent<Notice>>,
) {
    use super::{WatchFailure, send_snapshot_end, snapshot_end};

    const OP: Op = Op::AgentSessionsWatch;
    let mut retry = super::SnapshotRetry::default();
    while super::snapshot_wanted(&wanted) && !tx.is_closed() {
        let params = params(&agent);
        let options = subc_client_rs::SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let result = match conn.watch(OP, &params, options).await {
            Err(error) => Err(WatchFailure::of(OP.module(), &error, describe)),
            Ok(mut stream) => {
                let mut pending = std::collections::VecDeque::new();
                'stream: loop {
                    if !super::snapshot_wanted(&wanted) || tx.is_closed() {
                        break Ok(());
                    }
                    let decoded = if let Some(notice) = pending.pop_front() {
                        notice
                    } else {
                        match tokio::time::timeout(std::time::Duration::from_secs(5), stream.next())
                            .await
                        {
                            Err(_) => continue,
                            Ok(None) => {
                                break snapshot_end(stream.ended(), OP.module(), describe).await;
                            }
                            Ok(Some(bytes)) => match notice(&bytes) {
                                Ok(notice) => notice,
                                Err(reason) => break Err(WatchFailure::Failed(reason)),
                            },
                        }
                    };
                    retry.failures = 0;
                    let needs_read = State::needs_read(&decoded.0);
                    if tx
                        .send(SnapshotEvent::Notice(decoded.0, decoded.1))
                        .is_err()
                    {
                        return;
                    }
                    if needs_read {
                        let read = read(&conn, &agent);
                        tokio::pin!(read);
                        loop {
                            if !super::snapshot_wanted(&wanted) || tx.is_closed() {
                                break 'stream Ok(());
                            }
                            tokio::select! {
                                answer = &mut read => {
                                    match answer {
                                        Ok(answer) => {
                                            if tx.send(SnapshotEvent::Read(Ok(answer))).is_err() { return; }
                                        }
                                        Err(reason) => break 'stream Err(WatchFailure::Failed(reason)),
                                    }
                                    break;
                                }
                                event = tokio::time::timeout(std::time::Duration::from_secs(5), stream.next()) => {
                                    match event {
                                        Err(_) => {},
                                        Ok(None) => break 'stream snapshot_end(stream.ended(), OP.module(), describe).await,
                                        Ok(Some(bytes)) => match notice(&bytes) {
                                            // Preserve arrival order: the read replaces the list before
                                            // changes received during that read are applied to it.
                                            Ok(notice) => pending.push_back(notice),
                                            Err(reason) => break 'stream Err(WatchFailure::Failed(reason)),
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            }
        };
        let wait = retry.after(&result);
        if !send_snapshot_end(OP, false, result, &tx) {
            return;
        }
        let until = tokio::time::Instant::now() + wait;
        while super::snapshot_wanted(&wanted) && !tx.is_closed() {
            let left = until.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                break;
            }
            tokio::time::sleep(left.min(std::time::Duration::from_secs(5))).await;
        }
    }
    let _ = tx.send(SnapshotEvent::Stopped);
}

fn describe(error: &CallError) -> String {
    if error.route_open_refusal().is_some() {
        super::out_of_reach("entorhinal", error)
    } else {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_notices() -> Vec<Value> {
        let records: Vec<Value> =
            serde_json::from_str(fixture!("agent-sessions-v1/sessions-watch.json")).unwrap();
        records[0]["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|frame| frame["body"].clone())
            .collect()
    }

    fn apply(entry: &mut AgentSessions, value: Value) {
        let (notice, unreadable) = notice(&serde_json::to_vec(&value).unwrap()).unwrap();
        entry.apply(SnapshotEvent::Notice(notice, unreadable));
    }

    fn bound() -> AgentSessions {
        let mut entry = AgentSessions::default();
        apply(&mut entry, sample_notices()[0].clone());
        apply(&mut entry, sample_notices()[1].clone());
        entry
    }

    fn assert_head(entry: &AgentSessions, key: Option<(&str, &str)>) {
        assert_eq!(
            entry
                .state
                .borrow()
                .head_session()
                .map(|(harness, session)| (harness.as_str(), session.as_str())),
            key,
        );
    }

    #[test]
    fn forgetting_an_agent_leaves_its_next_sessions_watch_unstarted() {
        let mut all = Sessions::default();
        let mut receivers = Vec::new();
        for agent in ["a", "b"] {
            let entry = all.agent(agent);
            *entry = bound();
            receivers.push(entry.watch.receiver().unwrap());
            entry.watch.want();
            assert!(entry.watch.start().is_some());
        }
        let before = all.agent("b").subscribe().borrow().clone();
        all.forget_agent("a");

        assert!(!all.by_agent.contains_key("a"));
        assert_eq!(all.runner("a", "broca", "sessions-watch-session"), None);
        assert!(receivers[0].is_closed());
        assert!(!receivers[1].is_closed());
        let fresh = all.agent("a");
        assert_eq!(*fresh.subscribe().borrow(), State::default());
        assert!(!fresh.watch.live());
        assert!(fresh.watch.needs_receiver());
        assert!(fresh.watch.needs_start());

        let other = all.agent("b");
        assert_eq!(*other.subscribe().borrow(), before);
        assert!(other.watch.live());
        assert!(!other.watch.needs_receiver());
        assert!(!other.watch.needs_start());
    }

    #[test]
    fn a_watch_that_starts_over_on_another_link_keeps_the_head() {
        let mut all = Sessions::default();
        *all.agent("a") = bound();
        all.agent("a").watch.want();
        assert!(all.agent("a").watch.start().is_some());
        let head = all.head_of("a");
        assert!(head.is_some());
        all.read_over("a");
        assert_eq!(all.head_of("a"), head);
        assert_eq!(all.runner("a", "broca", "sessions-watch-session"), None);
        assert!(all.agent("a").watch.needs_start());
        assert!(all.agent("a").watch.needs_receiver());
    }

    #[test]
    fn sessions_watch_sample_has_one_head_between_registration_and_removal() {
        let frames = sample_notices();
        let mut entry = AgentSessions::default();
        apply(&mut entry, frames[0].clone());
        assert_head(&entry, None);
        apply(&mut entry, frames[1].clone());
        assert_head(&entry, Some(("broca", "sessions-watch-session")));
        assert_eq!(
            entry
                .state
                .borrow()
                .rows
                .values()
                .next()
                .unwrap()
                .registered_at_ms,
            Some(700)
        );
        apply(&mut entry, frames[2].clone());
        assert_head(&entry, None);
    }

    #[test]
    fn sessions_watch_head_prefers_a_newer_time_over_key_and_excludes_roles() {
        let mut entry = AgentSessions::default();
        apply(
            &mut entry,
            json!({"kind":"resync","sessions":[
                {"harness":"pi","session":"a-newer","registered_at_ms":20},
                {"harness":"pi","session":"b-older","registered_at_ms":10},
                {"harness":"pi","session":"no-time"},
                {"harness":"pi","session":"worker","registered_at_ms":30,"role":"delegated"},
                {"harness":"pi","session":"unknown-role","registered_at_ms":40,"role":"reader"},
            ]}),
        );
        assert_head(&entry, Some(("pi", "a-newer")));
        apply(
            &mut entry,
            json!({"kind":"changes","sessions":[],"removed":[
                {"harness":"pi","session":"a-newer"},
            ]}),
        );
        assert_head(&entry, Some(("pi", "b-older")));
        apply(
            &mut entry,
            json!({"kind":"changes","sessions":[],"removed":[
                {"harness":"pi","session":"b-older"},
            ]}),
        );
        assert_head(&entry, Some(("pi", "no-time")));
        apply(
            &mut entry,
            json!({"kind":"changes","sessions":[],"removed":[
                {"harness":"pi","session":"no-time"},
            ]}),
        );
        assert_head(&entry, None);
    }

    /// Entorhinal lists the newest row first, so a reader that took the
    /// first row would take the delegated session for the Alfonso's home.
    #[test]
    fn the_pinned_open_list_gives_the_head_row_and_not_the_newer_delegated_one() {
        let records: Vec<Value> =
            serde_json::from_str(fixture!("agent-sessions-v1/sessions-open-roles.json")).unwrap();
        let page: Page =
            crate::wire::decode(&serde_json::to_vec(&records[0]["reply"]).unwrap()).unwrap();
        let mut unreadable = Vec::new();
        let sessions = rows::<Row>(page.sessions, &mut unreadable);
        assert!(unreadable.is_empty());
        assert_eq!(sessions[0].session, "roles-delegated");
        assert_eq!(sessions[0].role, Some(json!("delegated")));
        assert_eq!(sessions[1].role, None);
        let mut entry = AgentSessions::default();
        entry.apply(SnapshotEvent::Read(Ok((
            Notice::Resync {
                sessions: Some(sessions),
            },
            unreadable,
        ))));
        assert_head(&entry, Some(("broca", "roles-head")));
    }

    #[test]
    fn the_pinned_watch_keeps_the_head_while_a_delegated_session_opens_and_ends() {
        let records: Vec<Value> =
            serde_json::from_str(fixture!("agent-sessions-v1/sessions-watch-roles.json")).unwrap();
        let frames = records[0]["frames"].as_array().unwrap();
        let mut entry = AgentSessions::default();
        apply(&mut entry, frames[0]["body"].clone());
        assert_head(&entry, Some(("broca", "roles-head")));
        assert_eq!(
            entry.runner("broca", "roles-delegated"),
            Some(Some("broca".into()))
        );
        apply(&mut entry, frames[1]["body"].clone());
        assert_head(&entry, Some(("broca", "roles-head")));
        // The list is complete, so it can say the ended session has no row.
        assert_eq!(entry.runner("broca", "roles-delegated"), Some(None));
    }

    /// Entorhinal has listed a worker's ended session with no role, newer than
    /// the Alfonso's head, so recency alone would take the worker's chat.
    #[test]
    fn a_running_head_ranks_above_a_newer_gone_one() {
        let mut entry = AgentSessions::default();
        apply(
            &mut entry,
            json!({"kind":"resync","sessions":[
                {"harness":"broca","session":"ses_head","registered_at_ms":10,"liveness":"active"},
                {"harness":"broca","session":"alfonso:bg_worker","registered_at_ms":20,"liveness":"gone"},
            ]}),
        );
        assert_head(&entry, Some(("broca", "ses_head")));
        // A gone head is still a home when it is the only one.
        apply(
            &mut entry,
            json!({"kind":"resync","sessions":[
                {"harness":"broca","session":"alfonso:bg_worker","registered_at_ms":20,"liveness":"gone"},
            ]}),
        );
        assert_head(&entry, Some(("broca", "alfonso:bg_worker")));
    }

    #[test]
    fn a_null_role_is_no_role() {
        let mut entry = AgentSessions::default();
        apply(
            &mut entry,
            json!({"kind":"resync","sessions":[
                {"harness":"pi","session":"home","registered_at_ms":5,"role":null},
            ]}),
        );
        assert_head(&entry, Some(("pi", "home")));
    }

    #[test]
    fn sessions_head_breaks_equal_times_by_harness_then_session() {
        let keys = [
            ("z".to_owned(), "z".to_owned()),
            ("z".to_owned(), "a".to_owned()),
            ("a".to_owned(), "zz".to_owned()),
        ];
        let row = KeptRow {
            runner: None,
            role: None,
            registered_at_ms: Some(20),
            gone: false,
        };
        assert_eq!(
            newest_head(keys.iter().map(|key| (key, &row))),
            Some(&keys[0]),
            "equal registration times must use the greatest (harness, session) key",
        );
    }

    #[test]
    fn sessions_watch_head_is_independent_of_arrival_order() {
        let rows = [
            json!({"harness":"pi","session":"z","registered_at_ms":20}),
            json!({"harness":"pi","session":"a","registered_at_ms":20}),
            json!({"harness":"broca","session":"z","registered_at_ms":20}),
        ];
        for order in [[0, 1, 2], [1, 2, 0], [2, 0, 1]] {
            let mut entry = AgentSessions::default();
            apply(&mut entry, json!({"kind":"resync","sessions":[]}));
            for index in order {
                apply(
                    &mut entry,
                    json!({"kind":"changes","sessions":[rows[index]],"removed":[]}),
                );
            }
            assert_head(&entry, Some(("pi", "z")));
        }
    }

    #[test]
    fn sessions_watch_reports_new_rows_and_liveness_but_not_replays() {
        let mut entry = AgentSessions::default();
        let full = |rows: Vec<Row>| {
            SnapshotEvent::Notice(
                Notice::Resync {
                    sessions: Some(rows),
                },
                vec![],
            )
        };
        let not_running = || SnapshotEvent::Down(Some("offline".into()));
        let row: Row = serde_json::from_value(
            serde_json::json!({"harness":"opencode","session":"home","runner":"thalamus-pi"}),
        )
        .unwrap();
        assert!(entry.apply(full(vec![row.clone()])));
        assert!(!entry.apply(full(vec![row.clone()])));
        assert!(entry.apply(not_running()));
        assert!(!entry.apply(not_running()));
        assert!(entry.apply(full(vec![row])));
        assert!(entry.apply(full(vec![])));
        assert!(!entry.apply(full(vec![])));
        assert!(AgentSessions::default().apply(full(vec![])));
    }

    #[test]
    fn sessions_watch_sample_resync_changes_decode_bare_and_refuse_wrapped_notices() {
        let frames = sample_notices();
        let mut entry = AgentSessions::default();
        assert_eq!(entry.runner("broca", "sessions-watch-session"), None);
        assert!(notice(&serde_json::to_vec(&json!({"result": frames[0]})).unwrap()).is_err());
        apply(&mut entry, frames[0].clone());
        assert_eq!(entry.runner("broca", "sessions-watch-session"), Some(None));
        apply(&mut entry, frames[1].clone());
        assert_eq!(
            entry.runner("broca", "sessions-watch-session"),
            Some(Some("broca".into()))
        );
        assert!(!State::needs_read(
            &notice(&serde_json::to_vec(&frames[0]).unwrap()).unwrap().0
        ));
    }

    #[test]
    fn sessions_watch_rebind_replaces_the_recorded_runner() {
        let mut entry = bound();
        let mut change = sample_notices()[1].clone();
        change["sessions"][0]["runner"] = json!("thalamus-harness");
        apply(&mut entry, change);
        assert_eq!(
            entry.runner("broca", "sessions-watch-session"),
            Some(Some("thalamus-harness".into()))
        );
    }

    #[test]
    fn sessions_watch_removed_drops_the_binding() {
        let mut entry = bound();
        apply(&mut entry, sample_notices()[2].clone());
        assert_eq!(entry.runner("broca", "sessions-watch-session"), Some(None));
    }

    #[tokio::test]
    async fn sessions_watch_truncated_requests_all_pages_and_keeps_fallback_until_complete() {
        let mut entry = bound();
        let truncated = notice(br#"{"kind":"resync","truncated":true}"#).unwrap().0;
        assert!(
            State::needs_read(&truncated),
            "a truncated resync did not request a read"
        );
        entry.apply(SnapshotEvent::Notice(truncated, vec![]));
        assert_eq!(entry.runner("broca", "sessions-watch-session"), None);
        assert_head(&entry, Some(("broca", "sessions-watch-session")));
        let mut calls = Vec::new();
        let answer = read_with("agent_0000000000000001", |params| {
            calls.push(params.clone());
            std::future::ready(Ok(if calls.len() == 1 {
                br#"{"result":{"sessions":[{"harness":"pi","session":"one","runner":null,"registered_at_ms":20}],"next_cursor":"page-2"}}"#.to_vec()
            } else {
                br#"{"result":{"sessions":[{"harness":"pi","session":"two","runner":"thalamus-pi","registered_at_ms":10}],"next_cursor":null}}"#.to_vec()
            }))
        }).await.unwrap();
        assert_eq!(
            calls,
            vec![
                params("agent_0000000000000001"),
                json!({"agent_id":"agent_0000000000000001","open":true,"cursor":"page-2"})
            ]
        );
        entry.apply(SnapshotEvent::Read(Ok(answer)));
        assert_eq!(entry.runner("pi", "two"), Some(Some("thalamus-pi".into())));
        assert_head(&entry, Some(("pi", "one")));
        // A change received during the read is queued by the stream driver,
        // then applied after the replacement, never overwritten by the read.
        apply(
            &mut entry,
            json!({"kind":"changes","sessions":[{"harness":"pi","session":"two","runner":"thalamus-harness","registered_at_ms":30}],"removed":[]}),
        );
        assert_eq!(
            entry.runner("pi", "two"),
            Some(Some("thalamus-harness".into()))
        );
        assert_head(&entry, Some(("pi", "two")));
        assert_eq!(entry.runner("broca", "sessions-watch-session"), Some(None));
    }

    /// The chat and everything beside it is drawn for the home session, so a
    /// watch that ends and opens again must not take it away in between.
    #[test]
    fn the_head_stays_while_the_watch_is_down_and_opens_again() {
        let head = Some(("broca", "sessions-watch-session"));
        let mut entry = bound();
        for down in [
            SnapshotEvent::Down(None),
            SnapshotEvent::Down(Some("offline".into())),
            SnapshotEvent::Stopped,
            SnapshotEvent::Read(Err("offline".into())),
        ] {
            entry.apply(down);
            assert_head(&entry, head);
            assert_eq!(entry.runner("broca", "sessions-watch-session"), None);
            apply(&mut entry, json!({"kind":"resync","truncated":true}));
            assert_head(&entry, head);
        }
        // Only a complete list can say that the session is gone.
        apply(&mut entry, json!({"kind":"resync","sessions":[]}));
        assert_head(&entry, None);

        // Changes alone never made a complete list.
        let mut entry = AgentSessions::default();
        apply(&mut entry, json!({"kind":"resync","truncated":true}));
        apply(&mut entry, sample_notices()[1].clone());
        assert_head(&entry, None);
    }

    #[test]
    fn sessions_watch_down_and_refusal_make_timed_lookups_available_again() {
        let mut entry = bound();
        let mut shared = Sessions::default();
        assert!(entry.runner("broca", "sessions-watch-session").is_some());
        entry.apply(SnapshotEvent::Down(Some("watch_capacity".into())));
        assert_eq!(entry.runner("broca", "sessions-watch-session"), None);
        apply(&mut entry, sample_notices()[0].clone());
        entry.apply(SnapshotEvent::Down(None));
        assert_eq!(entry.runner("broca", "sessions-watch-session"), None);
        shared.by_agent.insert("a".into(), bound());
        assert_eq!(
            shared.runner("a", "broca", "sessions-watch-session"),
            Some(Some("broca".into()))
        );
        assert_eq!(
            shared.runner("another", "broca", "sessions-watch-session"),
            None
        );
    }

    #[test]
    fn sessions_watch_unreadable_rows_are_dropped_individually_and_required_fields_stay_required() {
        let (decoded, unreadable) = notice(br#"{"kind":"resync","sessions":[{"harness":"pi","session":"ok"},{"harness":"pi","runner":"thalamus-pi"},{"harness":"pi","session":"bad-time","registered_at_ms":"yesterday"}]}"#).unwrap();
        assert_eq!(unreadable.len(), 2);
        let mut entry = AgentSessions::default();
        entry.apply(SnapshotEvent::Notice(decoded, unreadable));
        assert_eq!(entry.runner("pi", "ok"), Some(None));
        assert_eq!(entry.state.borrow().rows.len(), 1);
        assert_head(&entry, Some(("pi", "ok")));
        assert!(notice(br#"{"kind":"resync"}"#).is_err());
        assert!(notice(br#"{"kind":"changes","sessions":[]}"#).is_err());
        assert!(notice(br#"{"sessions":[]}"#).is_err());
    }

    #[test]
    fn sessions_watch_operations_use_entorhinal_management_and_exact_params() {
        for (op, method) in [
            (Op::AgentSessions, "agent.sessions"),
            (Op::AgentSessionsWatch, "agent.sessions_watch"),
        ] {
            let (target, _, bytes) = request(op, &params("agent_0000000000000001"));
            assert!(
                matches!(target, subc_protocol::RouteTarget::ManagementSurface { module_id } if module_id == "entorhinal")
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"method":method,"params":{"agent_id":"agent_0000000000000001","open":true}})
            );
        }
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(fixture!("agent-sessions-v1/sessions-watch.json").as_bytes())
            ),
            "980cd6b43063981601f7b7e325d9108f120aa8e075df67355a2d1b93efb0af1e"
        );
    }
}
