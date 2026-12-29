//! An Alfonso's board, from Prefrontal's `board.state`: its lanes, each
//! lane's items, and what a blocked item waits on.
//!
//! A board is asked for by its agent's id. The request and the replies are
//! as prefrontal recorded them in its sample sets `board-versions-v2.1` and
//! the older `board-versions-v2`, which the tests here read from
//! `fixtures/`.
//! Lanes and items are decoded one at a time, so one this app cannot read is
//! reported and skipped rather than losing the board. Whether a wait has gone
//! stale (`rotten`) is Prefrontal's verdict, never worked out here.

use std::{collections::HashMap, time::Duration};

use serde::Deserialize;
use serde_json::Value;

use super::conn::Conn;
use super::{Op, describe_core, full_read_options, retry_wait};
use crate::model::{Item, ItemState, Lane, Shared, Wait, WaitEnd, WaitRoot};

/// Boards read so far, by the agent they belong to.
#[derive(Default)]
pub struct Boards {
    pub by_agent: HashMap<String, Shared<Vec<Lane>>>,
    /// Why an agent's board could not be read.
    pub failed: HashMap<String, String>,
    /// The version of each board held, for a re-check that costs no lanes
    /// when nothing changed.
    versions: HashMap<String, String>,
    /// The change of Prefrontal's fleet row each board was last asked for at,
    /// so a board is read again only after it changed.
    asked: HashMap<String, i64>,
    /// How many reads of each board failed in a row.
    failures: HashMap<String, u32>,
}

impl Boards {
    /// Whether `agent`'s board, whose row in Prefrontal's fleet view is at
    /// `change`, has not been asked for at that change yet.
    pub fn wants(&self, agent: &str, change: i64) -> bool {
        self.asked.get(agent) != Some(&change)
    }

    /// The params of a read of `agent`'s board, whose row in Prefrontal's
    /// fleet view is at `change`, or `None` when it was already asked for at
    /// that change. Records the ask, so each change is read once.
    pub fn ask(&mut self, agent: &str, change: i64) -> Option<Value> {
        if !self.wants(agent, change) {
            return None;
        }
        self.asked.insert(agent.to_string(), change);
        let mut params = serde_json::json!({ "agentId": agent });
        if let Some(version) = self.versions.get(agent) {
            params["ifVersion"] = Value::from(version.clone());
        }
        Some(params)
    }

    /// Applies a read of `agent`'s board. After a failure it returns how
    /// long to wait before letting the board be asked for again
    /// ([`Self::forget`]): asking at once would ask in a loop while Prefrontal
    /// refuses, and each failure in a row waits longer. What was read before
    /// stays.
    pub fn apply(&mut self, agent: String, result: Result<Board, String>) -> Option<Duration> {
        match result {
            // Nothing changed: the lanes held stand.
            Ok(Board::Unchanged) => {
                self.failed.remove(&agent);
                self.failures.remove(&agent);
                None
            }
            Ok(Board::Ready {
                version,
                lanes,
                unreadable,
            }) => {
                for line in unreadable {
                    crate::log_line!("board: {agent}: skipped {line}");
                }
                self.failed.remove(&agent);
                self.failures.remove(&agent);
                self.versions.insert(agent.clone(), version);
                self.by_agent.insert(agent, lanes.into());
                None
            }
            Err(reason) => {
                crate::log_line!("board: {agent}: {reason}");
                let failures = self.failures.entry(agent.clone()).or_insert(0);
                *failures += 1;
                self.failed.insert(agent, reason);
                Some(retry_wait(*failures))
            }
        }
    }

    /// Lets `agent`'s board be asked for again at the change it was last
    /// asked for at.
    pub fn forget(&mut self, agent: &str) {
        self.asked.remove(agent);
    }

    /// Drops the lanes, version, failure, retry count and last ask for an
    /// agent that will now be read from another computer.
    pub fn forget_agent(&mut self, agent: &str) {
        self.by_agent.remove(agent);
        self.versions.remove(agent);
        self.failed.remove(agent);
        self.failures.remove(agent);
        self.asked.remove(agent);
    }
}

/// Reads `agent`'s board from Prefrontal, with `params` from [`Boards::ask`].
pub async fn read(conn: &Conn, agent: &str, params: Value) -> Result<Board, String> {
    let sent = std::time::Instant::now();

    let result = conn
        .call(Op::CoreBoardState, &params, full_read_options())
        .await;
    crate::log_line!(
        "board: {agent}: prefrontal answered in {} ms",
        sent.elapsed().as_millis()
    );
    match result {
        Ok(bytes) => board(&bytes),
        Err(subc_client_rs::CallError::Module(refusal)) if refusal.code == "not_found" => {
            Err("This Fonso has no board.".into())
        }
        Err(error) => Err(describe_core(&error, "the board", true)),
    }
}

/// A `board.state` reply.
#[derive(Debug)]
pub enum Board {
    /// Nothing changed since the version the request named.
    Unchanged,
    Ready {
        version: String,
        lanes: Vec<Lane>,
        /// Lines about lanes or items this app could not read and skipped.
        unreadable: Vec<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBoard {
    version: String,
    #[serde(default)]
    unchanged: bool,
    /// Absent on an unchanged reply.
    lane_blocks: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct RawLane {
    id: String,
    title: String,
    /// Absent when the lane has no status line.
    status: Option<String>,
    items: Vec<Value>,
}

#[derive(Deserialize)]
struct RawItem {
    text: String,
    state: String,
    wait: Option<RawWait>,
    eta_ms: Option<i64>,
    /// Prefrontal names the source when it derives the deadline from a wait.
    /// Older boards and dates the agent set can omit the source.
    eta_source: Option<String>,
    follow_up: Option<String>,
}

#[derive(Deserialize)]
struct RawWait {
    /// One word for who must act: "user", a seat's name, "ci" or "external".
    on: String,
    since_ms: Option<i64>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    /// "pending", "terminal" or "unknown". Absent says nothing, so it is
    /// never read as ended.
    ref_state: Option<String>,
    ref_terminal_at_ms: Option<i64>,
    /// Sent only when true.
    rotten: Option<bool>,
    agent_id: Option<String>,
    display_name: Option<String>,
    /// "removed" when what the wait named was removed rather than finished;
    /// absent on a wait that hasn't ended, and from older Prefrontals. A
    /// word this app doesn't know says nothing.
    ref_end: Option<String>,
    /// Where the chain of waits ends, when the item waits on an Alfonso that
    /// itself waits on something; absent on a direct wait, and from older
    /// Prefrontals. Read on its own ([`root`]), so one this app can't read
    /// leaves the wait as it is.
    root: Option<Value>,
}

/// The end of a chain of waits, as Prefrontal's `root` gives it.
#[derive(Deserialize)]
struct RawRoot {
    /// "ask" for a question to the person, "peer" for an Alfonso.
    kind: String,
    /// The Alfonso that asked, for a question; the Alfonso waited on, for a
    /// peer.
    agent_id: Option<String>,
    /// The question, for a chain that ends at one.
    ask: Option<RawRootAsk>,
    /// When the last wait of the chain began; absent says nothing.
    since_ms: Option<i64>,
}

#[derive(Deserialize)]
struct RawRootAsk {
    id: String,
}

/// The board in a `board.state` success body.
pub fn board(body: &[u8]) -> Result<Board, String> {
    let raw: RawBoard =
        super::decode(body).map_err(|error| format!("a board this app cannot read: {error}"))?;
    if raw.unchanged {
        return Ok(Board::Unchanged);
    }
    let mut lanes = Vec::new();
    let mut unreadable = Vec::new();
    for value in raw.lane_blocks.unwrap_or_default() {
        match serde_json::from_value::<RawLane>(value.clone()) {
            Ok(lane) => lanes.push(Lane {
                items: lane
                    .items
                    .into_iter()
                    .filter_map(|item| self::item(item, &lane.id, &mut unreadable))
                    .collect(),
                id: lane.id,
                title: lane.title,
                status: lane.status.unwrap_or_default(),
            }),
            Err(error) => {
                let id = value.get("id").and_then(Value::as_str).unwrap_or("?");
                unreadable.push(format!("lane {id}: {error}"));
            }
        }
    }
    Ok(Board::Ready {
        version: raw.version,
        lanes,
        unreadable,
    })
}

/// Where item `id`'s chain of waits ends, from Prefrontal's `root`, or
/// `None`, logged, when this app can't read it or doesn't know its kind: the
/// item still shows the wait's first step.
fn root(value: Value, lane: &str, id: &str) -> Option<WaitRoot> {
    let raw: RawRoot = match serde_json::from_value(value) {
        Ok(raw) => raw,
        Err(error) => {
            crate::log_line!("board: item {lane}/{id}: passed over its chain's end: {error}");
            return None;
        }
    };
    let agent = raw.agent_id.filter(|agent| !agent.is_empty());
    let end = match (raw.kind.as_str(), raw.ask, agent) {
        ("ask", Some(ask), asker) if !ask.id.is_empty() => WaitEnd::Ask {
            id: ask.id,
            asker,
            kept: false,
        },
        ("peer", _, Some(agent)) => WaitEnd::Peer { agent },
        // Nobody has to answer these, so the first step says enough. A board
        // has many of them, and each is read again at every change.
        ("work" | "flow" | "consult" | "external", ..) => return None,
        (kind, ..) => {
            crate::log_line!("board: item {lane}/{id}: passed over a chain's end of kind {kind}");
            return None;
        }
    };
    Some(WaitRoot {
        end,
        at: raw.since_ms,
    })
}

/// One item, or `None` with a line in `unreadable` when this app cannot read
/// it or its state.
fn item(value: Value, lane: &str, unreadable: &mut Vec<String>) -> Option<Item> {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    let raw: RawItem = match serde_json::from_value(value) {
        Ok(raw) => raw,
        Err(error) => {
            unreadable.push(format!("item {lane}/{id}: {error}"));
            return None;
        }
    };
    let state = match raw.state.as_str() {
        "pending" => ItemState::Pending,
        "active" => ItemState::Active,
        "blocked" => ItemState::Blocked,
        "done" => ItemState::Done,
        other => {
            unreadable.push(format!(
                "item {lane}/{id}: a state this app does not know, {other}"
            ));
            return None;
        }
    };
    // The board says "user" for the person; the panes call the person "you".
    let wait = raw.wait.map(|wait| Wait {
        on: if wait.on == "user" {
            "you".into()
        } else {
            wait.on
        },
        at: wait.since_ms.unwrap_or(0),
        // Ended when what it waits on has finished, or Prefrontal judged the
        // wait stale, as Prefrontal's own surfaces count it.
        ended: wait.ref_state.as_deref() == Some("terminal") || wait.rotten == Some(true),
        ended_at: wait.ref_terminal_at_ms,
        reference: wait.reference,
        agent: wait.agent_id.filter(|id| !id.is_empty()),
        name: wait.display_name.filter(|name| !name.is_empty()),
        removed: wait.ref_end.as_deref() == Some("removed"),
        root: wait.root.and_then(|value| root(value, lane, &id)),
        // Whether the person kept the question for later is the asks' to
        // say (`Model::mark_kept_waits`), not the board's.
        kept: false,
    });
    let follow_up = raw.follow_up.filter(|text| !text.trim().is_empty());
    Some(Item {
        id: (id != "?" && !id.is_empty()).then_some(id),
        text: raw.text,
        state,
        wait,
        eta: raw.eta_ms,
        eta_from_wait: matches!(raw.eta_source.as_deref(), Some("wait" | "wait_unresolved")),
        follow_up,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bare reply as the success body the daemon delivers.
    fn served(bare: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(bare).unwrap();
        serde_json::to_vec(&serde_json::json!({ "result": value })).unwrap()
    }

    #[test]
    fn a_board_reads_its_lanes_items_and_waits() {
        let Board::Ready {
            lanes, unreadable, ..
        } = board(&served(fixture!(
            "board-versions-v2/state-rotten-wait.json"
        )))
        .unwrap()
        else {
            panic!("ready")
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let lane = &lanes[0];
        assert_eq!(
            (lane.id.as_str(), lane.title.as_str(), lane.status.as_str()),
            ("ln_rotten_wait_vector", "Terminal ref waits", "waiting")
        );
        let item = &lane.items[0];
        assert_eq!(item.state, ItemState::Blocked);
        let wait = item.wait.as_ref().unwrap();
        assert_eq!((wait.on.as_str(), wait.at), ("you", 1700000000000));
        assert_eq!(wait.ask(), Some("ask_vector_rotten"));
        // Both asks were answered: the items still name the waits, but no
        // longer need the person.
        assert!(wait.ended && lane.items[1].wait.as_ref().unwrap().ended);
        assert!(
            !item.on_you(),
            "an answered ask no longer waits on the person"
        );
        let mut pending = item.clone();
        pending.wait.as_mut().unwrap().ended = false;
        assert!(
            pending.on_you(),
            "a wait on the user is a wait on the person using the app"
        );
    }

    #[test]
    fn an_unchanged_board_has_no_lanes_and_an_empty_board_has_none() {
        let unchanged = board(&served(fixture!("board-versions-v2/unchanged.json"))).unwrap();
        assert!(matches!(unchanged, Board::Unchanged));
        let Board::Ready { lanes, .. } =
            board(&served(fixture!("board-versions-v2/state.json"))).unwrap()
        else {
            panic!("ready")
        };
        assert!(lanes.is_empty());
    }

    #[test]
    fn board_requests_use_only_agent_id_and_the_held_version() {
        let mut boards = Boards::default();
        assert_eq!(
            boards.ask("agent_a", 7).unwrap(),
            serde_json::json!({ "agentId": "agent_a" })
        );
        let ready = board(&served(fixture!("board-versions-v2/state.json")));
        assert_eq!(boards.apply("agent_a".into(), ready), None);
        assert_eq!(
            boards.ask("agent_a", 8).unwrap(),
            serde_json::json!({
                "agentId": "agent_a", "ifVersion": "bv2-0053c7d3cf63b7d080d248aaf9bda107"
            })
        );
    }

    /// Prefrontal's replies once it keeps one board per agent, not per room:
    /// with a live session and without one. Both read as a board, here an
    /// empty one, with nothing set aside.
    #[test]
    fn a_board_kept_per_agent_reads_with_and_without_a_live_session() {
        for sample in [
            fixture!("board-versions-v3.1/state.json"),
            fixture!("board-versions-v3.1/state-no-session.json"),
        ] {
            let Board::Ready {
                version,
                lanes,
                unreadable,
            } = board(&served(sample)).unwrap()
            else {
                panic!("ready")
            };
            assert!(version.starts_with("bv2-"), "{version}");
            assert!(lanes.is_empty());
            assert!(unreadable.is_empty(), "{unreadable:?}");
        }
    }

    /// Prefrontal's replies in their plain per-agent form (`board-versions-v3`),
    /// which has no `sessionId`, `roomId` or `lanes` beside `laneBlocks`. The
    /// 3.1 set above carries those three for older readers; this app reads
    /// neither set's extras, so both forms read alike.
    #[test]
    fn a_board_reads_without_the_session_room_and_lanes_members() {
        for sample in [
            fixture!("board-versions-v3/state.json"),
            fixture!("board-versions-v3/state-runner.json"),
            fixture!("board-versions-v3/state-rotten-wait.json"),
        ] {
            let value: Value = serde_json::from_str(sample).unwrap();
            for absent in ["sessionId", "roomId", "lanes"] {
                assert!(value.get(absent).is_none(), "the sample carries {absent}");
            }
            let Board::Ready {
                version,
                unreadable,
                ..
            } = board(&served(sample)).unwrap()
            else {
                panic!("ready")
            };
            assert!(version.starts_with("bv2-"), "{version}");
            assert!(unreadable.is_empty(), "{unreadable:?}");
        }
        let Board::Ready { lanes, .. } = board(&served(fixture!(
            "board-versions-v3/state-rotten-wait.json"
        )))
        .unwrap() else {
            panic!("ready")
        };
        assert_eq!(lanes.len(), 1);
        assert_eq!(lanes[0].title, "Terminal ref waits");
        assert_eq!(lanes[0].items.len(), 2);
        assert!(matches!(
            board(&served(fixture!("board-versions-v3/unchanged.json"))),
            Ok(Board::Unchanged)
        ));
    }

    /// Prefrontal's own recorded request and replies for a board selected by
    /// its agent: the request this app builds is that request, and the reply
    /// reads as the same board a session-selected read returns.
    #[test]
    fn a_board_is_asked_for_and_read_as_prefrontal_records_it_by_agent() {
        let recorded: Value =
            serde_json::from_str(fixture!("board-versions-v2.1/state-agent.request.json")).unwrap();
        assert_eq!(recorded["method"], Op::CoreBoardState.name());
        let mut boards = Boards::default();
        assert_eq!(
            boards.ask("agent_vector_head", 1).unwrap(),
            recorded["params"]
        );

        let read = |sample: &str| match board(&served(sample)).unwrap() {
            Board::Ready {
                version,
                lanes,
                unreadable,
            } => {
                assert!(unreadable.is_empty(), "{unreadable:?}");
                (version, lanes)
            }
            Board::Unchanged => panic!("ready"),
        };
        let by_agent = read(fixture!("board-versions-v2.1/state-agent.reply.json"));
        assert_eq!(
            by_agent,
            read(fixture!("board-versions-v2.1/state.json")),
            "the same board, however it was selected"
        );
        // An Alfonso that is running before Prefrontal has made its board
        // answers with an empty board, which reads (the `state-runner`
        // sample).
        read(fixture!("board-versions-v2.1/state-runner.json"));

        // The version that reply carried, sent back, gets the short answer,
        // which now names its agent and still reads as unchanged.
        assert_eq!(
            boards.apply(
                "agent_vector_head".into(),
                board(&served(fixture!(
                    "board-versions-v2.1/state-agent.reply.json"
                )))
            ),
            None
        );
        assert_eq!(
            boards.ask("agent_vector_head", 2).unwrap()["ifVersion"],
            by_agent.0.as_str()
        );
        assert!(matches!(
            board(&served(fixture!("board-versions-v2.1/unchanged.json"))),
            Ok(Board::Unchanged)
        ));
    }

    #[test]
    fn boards_hold_separate_lanes_and_versions_for_each_agent() {
        let mut boards = Boards::default();
        let waits = board(&served(fixture!(
            "board-versions-v2/state-rotten-wait.json"
        )));
        let dated = board(&served(fixture!(
            "board-wire-v3-dated-waits-v1/board-wire-v3-timer-waits.json"
        )));
        assert_eq!(boards.apply("agent_a".into(), waits), None);
        assert_eq!(boards.apply("agent_b".into(), dated), None);
        assert_eq!(boards.by_agent["agent_a"][0].title, "Terminal ref waits");
        assert_eq!(boards.by_agent["agent_b"][0].title, "Dated events");
        assert_eq!(
            boards.ask("agent_a", 7).unwrap()["ifVersion"],
            "bv2-ee86cd1c2a5f921863165ef274823598"
        );
        assert_eq!(boards.ask("agent_b", 7).unwrap()["ifVersion"], "3.0");
    }

    #[test]
    fn an_unchanged_board_keeps_the_agents_lanes_and_version() {
        let mut boards = Boards::default();
        let ready = board(&served(fixture!(
            "board-versions-v2/state-rotten-wait.json"
        )));
        assert_eq!(boards.apply("agent_a".into(), ready), None);
        let lanes = boards.by_agent["agent_a"].clone();
        let before = boards.ask("agent_a", 7).unwrap();
        let unchanged = board(&served(fixture!("board-versions-v2/unchanged.json")));
        assert_eq!(boards.apply("agent_a".into(), unchanged), None);
        assert_eq!(boards.by_agent["agent_a"], lanes);
        assert_eq!(boards.ask("agent_a", 8).unwrap(), before);
    }

    #[test]
    fn forgetting_an_agent_reads_the_board_without_its_old_version() {
        let mut boards = Boards::default();
        for agent in ["agent_a", "agent_b"] {
            assert!(boards.ask(agent, 7).is_some());
            let ready = board(&served(fixture!(
                "board-versions-v2/state-rotten-wait.json"
            )));
            assert_eq!(boards.apply(agent.into(), ready), None);
            boards.apply(agent.into(), Err("refused".into()));
        }
        let other_lanes = boards.by_agent["agent_b"].clone();
        assert!(!other_lanes.is_empty());
        let other_version = boards.versions["agent_b"].clone();
        boards.forget_agent("agent_a");

        assert!(!boards.by_agent.contains_key("agent_a"));
        assert!(!boards.failed.contains_key("agent_a"));
        assert!(boards.wants("agent_a", 7));
        assert_eq!(
            boards.ask("agent_a", 7),
            Boards::default().ask("agent_a", 7),
            "a board read from another computer must not use the old version"
        );
        assert_eq!(
            boards.apply("agent_a".into(), Err("refused".into())),
            Some(Duration::from_secs(30))
        );
        assert_eq!(boards.by_agent["agent_b"], other_lanes);
        assert_eq!(boards.versions["agent_b"], other_version);
        assert_eq!(boards.failed["agent_b"], "refused");
        assert_eq!(boards.failures["agent_b"], 1);
        assert!(!boards.wants("agent_b", 7));
    }

    #[test]
    fn a_failed_board_keeps_its_lanes_and_retries_by_agent_after_backoff() {
        let mut boards = Boards::default();
        assert!(boards.ask("agent_a", 6).is_some());
        let ready = board(&served(fixture!(
            "board-versions-v2/state-rotten-wait.json"
        )));
        assert_eq!(boards.apply("agent_a".into(), ready), None);
        let lanes = boards.by_agent["agent_a"].clone();
        let params = boards.ask("agent_a", 7).unwrap();
        assert!(
            boards.ask("agent_a", 7).is_none(),
            "asked twice at one change"
        );
        assert!(boards.ask("agent_b", 7).is_some());
        let first = boards.apply("agent_a".into(), Err("refused".into()));
        assert_eq!(first, Some(Duration::from_secs(30)));
        assert_eq!(boards.by_agent["agent_a"], lanes);
        assert_eq!(boards.failed["agent_a"], "refused");
        assert!(!boards.failed.contains_key("agent_b"));
        assert!(
            boards.ask("agent_a", 7).is_none(),
            "asked again before the wait"
        );

        // After the delay expires, the retry task forgets the last ask.
        boards.forget("agent_a");
        assert_eq!(boards.ask("agent_a", 7).unwrap(), params);
        assert!(boards.ask("agent_b", 7).is_none());
        let second = boards.apply("agent_a".into(), Err("refused again".into()));
        assert_eq!(second, Some(Duration::from_secs(60)));
        assert_eq!(boards.by_agent["agent_a"], lanes);
        let ready = board(&served(fixture!("board-versions-v2/state.json")));
        assert_eq!(boards.apply("agent_a".into(), ready), None);
        assert!(boards.failed.is_empty());
    }

    /// Prefrontal's dated waits: a lane whose open items all wait on timers
    /// more than a day out folds into the board's Later group at its earliest
    /// date, while a nearer timer or a date the agent set keeps a lane in
    /// view. A wait through the owner's own item reads like any other.
    #[test]
    fn timer_waits_more_than_a_day_out_fold_their_lane() {
        let Board::Ready {
            lanes, unreadable, ..
        } = board(&served(fixture!(
            "board-wire-v3-dated-waits-v1/board-wire-v3-timer-waits.json"
        )))
        .unwrap()
        else {
            panic!("a board")
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        // The time the sample's items changed.
        let now = 1_700_000_000_000;
        assert!(lanes[0].items[0].eta_from_wait);
        assert!(!lanes[1].items[1].eta_from_wait, "a date the Fonso set");
        assert_eq!(lanes[0].later(now), Some(1_700_172_800_000));
        assert_eq!(lanes[1].later(now), None);
        let Board::Ready { unreadable, .. } = board(&served(fixture!(
            "board-wire-v3-dated-waits-v1/board-wire-v3-own-item-chain.json"
        )))
        .unwrap() else {
            panic!("a board")
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
    }

    #[test]
    fn an_item_in_an_unknown_state_is_skipped_without_losing_the_lane() {
        let mut bare: Value =
            serde_json::from_str(fixture!("board-versions-v2/state-rotten-wait.json")).unwrap();
        bare["laneBlocks"][0]["items"][0]["state"] = Value::from("paused");
        let Board::Ready {
            lanes, unreadable, ..
        } = board(&serde_json::to_vec(&serde_json::json!({ "result": bare })).unwrap()).unwrap()
        else {
            panic!("ready")
        };
        assert_eq!(lanes[0].items.len(), 1);
        assert_eq!(unreadable.len(), 1);
    }

    /// Prefrontal's waits that say where their chain ends, in lane order: a
    /// chain ending at a question to the person, one ending at an Alfonso,
    /// a first step whose target was removed, a first step Prefrontal
    /// doesn't know, and a direct wait on something outside, which names no
    /// chain. `board.state` and Basal's `board.read` give the same board.
    #[test]
    fn a_wait_says_where_its_chain_ends_and_whether_its_target_was_removed() {
        let read = |sample: &str| {
            let Board::Ready {
                lanes, unreadable, ..
            } = board(&served(sample)).unwrap()
            else {
                panic!("ready")
            };
            assert!(unreadable.is_empty(), "{unreadable:?}");
            lanes
        };
        let lanes = read(fixture!("board-wait-root-v1/state.json"));
        assert_eq!(lanes, read(fixture!("board-wait-root-v1/read.json")));
        let unresolved = &lanes[0].items[3];
        assert!(unresolved.eta_from_wait);
        assert_eq!(
            unresolved.eta.unwrap() - unresolved.wait.as_ref().unwrap().at,
            6 * 60 * 60 * 1000
        );
        assert!(!lanes[0].items[4].eta_from_wait);
        let waits: Vec<&Wait> = lanes[0]
            .items
            .iter()
            .map(|item| item.wait.as_ref().expect("every item waits"))
            .collect();
        let [ask, peer, removed, unknown, outside] = waits[..] else {
            panic!("five waits")
        };
        assert_eq!(
            (ask.on.as_str(), ask.agent.as_deref()),
            ("ag_root_bridge", Some("ag_root_bridge"))
        );
        assert_eq!(
            ask.root,
            Some(WaitRoot {
                end: WaitEnd::Ask {
                    id: "ask_board_root_sample".into(),
                    asker: Some("ag_root_leaf".into()),
                    kept: false,
                },
                at: Some(1699999997000),
            })
        );
        assert!(!ask.ended && !ask.removed);
        assert_eq!(
            peer.root,
            Some(WaitRoot {
                end: WaitEnd::Peer {
                    agent: "ag_root_leaf".into()
                },
                at: Some(1699999998000),
            })
        );
        assert!(removed.ended && removed.removed, "{removed:?}");
        assert_eq!(removed.ended_at, Some(1700000000025));
        assert_eq!(removed.root, None);
        assert!(!unknown.ended && unknown.root.is_none() && !unknown.removed);
        assert_eq!(outside.outside(), Some("Public status page"));
        assert!(outside.root.is_none());
    }

    /// A chain's end this app can't read, or of a kind it doesn't know,
    /// leaves the wait's first step as it was; so does an end word it
    /// doesn't know.
    #[test]
    fn an_unknown_chain_end_is_passed_over_without_losing_the_wait() {
        let mut bare: Value =
            serde_json::from_str(fixture!("board-wait-root-v1/state.json")).unwrap();
        let items = &mut bare["laneBlocks"][0]["items"];
        items[0]["wait"]["root"]["kind"] = Value::from("timer");
        items[1]["wait"]["root"] = Value::from("peer");
        items[2]["wait"]["ref_end"] = Value::from("archived");
        let Board::Ready {
            lanes, unreadable, ..
        } = board(&serde_json::to_vec(&serde_json::json!({ "result": bare })).unwrap()).unwrap()
        else {
            panic!("ready")
        };
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let wait = |at: usize| lanes[0].items[at].wait.as_ref().unwrap();
        assert_eq!(
            (wait(0).root.as_ref(), wait(0).on.as_str()),
            (None, "ag_root_bridge")
        );
        assert_eq!(wait(1).root, None);
        assert!(wait(2).ended && !wait(2).removed);
    }
}
