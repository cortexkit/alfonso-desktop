use std::collections::BTreeSet;

use alfonso_core::wire::{
    Link, asks, avatars::StoredGenome, board, consent, context, decode, details,
    fleet::IdentityUpdate, quota, residence, rooms, snapshot, steps, transcript, user_notices,
};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use rune::Runtime;
use serde_json::{Value, json};

use crate::{source::connection::testing::LinkControl, state::App, views::NodeView as _};

use super::{Frames, busy_fleet, settle, trace};

mod measurements;
mod rebinding;

fn row(agent: &str, activity: &str, needs: u64) -> Value {
    json!({
        "agentId": agent,
        "activity": activity,
        "pendingAskCount": needs,
        "residence": {"harness": "broca", "session": agent, "state": "active"}
    })
}

fn residence_update(kind: &str, rows: Vec<Value>) -> residence::Update {
    let reply = json!({"kind": kind, "cursor": "test:1", "final": true, "agents": rows});
    residence::Update::Notice(residence::notice_for_tests(reply.to_string().as_bytes()))
}

pub(super) fn live_page(page: &'static str) -> (Runtime<App>, LinkControl) {
    trace();
    let mut rt = busy_fleet::window(page);
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| {
        // Every page that says how old something is follows the model's clock.
        // A minute that ends between two arrivals would build those pages too.
        let now = s.app_clock_ms();
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(now)));
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
        ))
        .unwrap();
        let agents: Vec<_> = s
            .model
            .agents
            .iter()
            .map(|agent| {
                let mut reply = fixture[0]["reply"]["result"].clone();
                let mut entry = reply["agents"][2].clone();
                entry["agentId"] = json!(agent.id);
                entry["displayName"] = json!(agent.name);
                reply["agents"] = json!([entry]);
                let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
                let Presence::Present(mut agents) = reply.agents else {
                    panic!("fixture has no Fonsos")
                };
                agents.pop().unwrap()
            })
            .collect();
        let homes = s
            .model
            .agents
            .iter()
            .map(|agent| row(&agent.id, "idle", 0))
            .collect();
        s.data.fleet.replace(agents);
        // The asks were read and none waited, as in a window that has been
        // open a while: the first answer changes what every page says.
        s.data.apply_asks(snapshot::Update::All {
            rows: Vec::new(),
            at: None,
        });
        s.data.apply_residences(residence_update("resync", homes));
        s.data.boards.by_agent.clone_from(&s.model.boards);
        for agent in s.data.residences.rows.keys() {
            let key = chat_key(agent);
            s.data
                .runners
                .answered(key.clone(), Ok(None), None, std::time::Instant::now());
            let session = s.data.runners.context_ref(key).unwrap();
            s.data.breakdowns.set_asked(&session);
            s.data.metas.set_asked(&session);
        }
        for agent in s.chats.keys() {
            let key = chat_key(agent);
            let len = if page == busy_fleet::EIGHT_CHATS || page == busy_fleet::REARRANGED_FOCUS {
                400
            } else {
                12
            };
            let messages = (1..=len)
                .map(|n| message(n, &format!("Rehearsal transcript entry {n}")))
                .collect();
            s.data.transcripts.apply_test(
                &key,
                transcript::Update::Readable(transcript::Readable::Ready),
            );
            s.data
                .transcripts
                .apply_test(&key, transcript::Update::Turns(messages));
        }
        if page == "Focus" || page == "Fleet" {
            crate::room_readings(s);
            let rows = s
                .data
                .rooms
                .rows
                .values()
                .cloned()
                .map(|mut room| {
                    room.unread = Some(0);
                    room
                })
                .collect();
            s.data.apply_rooms(snapshot::Update::All { rows, at: None });
        }
        *s.live = Some(live);
    });
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    // The wake belongs to the fake dial result; the frame must consume the result.
    rt.frame(0.);
    assert!(rt.state.data.link.is_connected());
    assert!(!rt.state.model.agents.is_empty());
    // A page made for the test has a new page's id and the test's name as its title.
    let shown = rt.state.view_of(crate::state::FIRST);
    assert!(shown.id == crate::views::place_key(page) || shown.title() == page);
    settle(&mut rt, 4);
    (rt, link)
}

pub(super) fn queue(
    rt: &mut Runtime<App>,
    change: impl FnOnce(&mut crate::source::Data) + Send + 'static,
) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
    rt.frame(0.);
}

type Case = (&'static str, fn(&Runtime<App>, &str) -> Change);
type Change = Box<dyn FnOnce(&mut crate::source::Data) + Send>;

fn chat_key(agent: &str) -> transcript::Key {
    ("broca".into(), agent.into())
}

fn message(ordinal: u64, text: &str) -> transcript::Message {
    serde_json::from_value(json!({
        "messageId": format!("rehearsal-{ordinal}"),
        "ordinal": ordinal,
        "role": "assistant",
        "replyMethod": "text",
        "parts": [{"type": "text", "text": text}],
    }))
    .unwrap()
}

fn agent_case(rt: &Runtime<App>) -> String {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .group_subjects()
        .first()
        .map(|(_, agent)| *agent)
        .or_else(|| rt.state.current_agent(crate::state::FIRST))
        .or_else(|| rt.state.model.agents.first().map(|agent| agent.id.as_str()))
        .unwrap()
        .to_owned()
}

/// A Fonso the page shows nothing of, the same one in every run: the model
/// lists them in an order of its own each time. Analytics is about no Fonso
/// and still draws the faces of those it names.
fn other_agent(rt: &Runtime<App>) -> String {
    let shown = rt.state.shown_agents(crate::state::FIRST);
    let named = faces_in_analytics(rt);
    rt.state
        .model
        .agents
        .iter()
        .filter(|agent| !shown.contains(&agent.id.as_str()) && !named.contains(&agent.id))
        .min_by_key(|agent| &agent.id)
        .expect("the fixture has Fonsos outside every page")
        .id
        .clone()
}

/// The Fonsos whose faces an Analytics pane draws beside their names, by id.
pub(super) fn faces_in_analytics(rt: &Runtime<App>) -> BTreeSet<String> {
    let elements = rt.elements();
    let drawn = |id: &str| {
        elements.iter().any(|element| {
            element.key.as_deref().is_some_and(|key| {
                key.starts_with("analytics-")
                    && key.contains("-avatar-")
                    && key.ends_with(&format!("-{id}"))
            })
        })
    };
    let agents = rt.state.model.agents.iter();
    agents
        .map(|agent| agent.id.clone())
        .filter(|id| drawn(id))
        .collect()
}

fn placement(agent: &str) -> Change {
    let place = alfonso_core::model::Place {
        agent_id: agent.to_owned(),
        status: "held_here".into(),
        holder_name: Some("Rehearsal computer".into()),
        holder_box: None,
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    };
    let asked = vec![(agent.to_owned(), "broca/home/active".into())];
    Box::new(move |data| {
        data.apply_places(asked, Some(vec![place]));
    })
}

fn approval_read(rt: &Runtime<App>, agent: &str) -> Change {
    let pin: Value = serde_json::from_str(include_str!(
        "../../../fixtures/consent-watch-pending-v1/live-02-created.json"
    ))
    .unwrap();
    let mut card = consent::card(&pin["card"]).unwrap();
    card.agent = Some(agent.into());
    card.expires_at = Some(rt.state.model.now + 180_000);
    Box::new(move |data| data.apply_approval(consent::Update::All(vec![card])))
}

fn approval_failed(_: &Runtime<App>, _: &str) -> Change {
    Box::new(|data| {
        data.apply_approval(consent::Update::Failed(
            "The approval read timed out.".into(),
        ))
    })
}

fn quota_read(_: &Runtime<App>, _: &str) -> Change {
    let read = quota::reply(include_bytes!(
        "../../../fixtures/quota-wire-v1/usage-get.json"
    ))
    .unwrap();
    Box::new(move |data| data.apply_quota(quota::Event::Read(read)))
}

fn quota_failed(_: &Runtime<App>, _: &str) -> Change {
    Box::new(|data| data.apply_quota(quota::Event::Failed("The quota read timed out.".into())))
}

fn creature_subject(rt: &Runtime<App>) -> &str {
    // The Alfonso the first group shows. The identity tests rename an
    // Alfonso and then send the same identity again; taking the subject
    // from the view, not from the rail's first row, keeps both sends on
    // one Alfonso when the new name reorders the rail.
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .group_subjects()
        .first()
        .map(|(_, agent)| *agent)
        .unwrap_or_else(|| rt.state.data.fleet.agents.keys().min().unwrap())
}

fn identity_read(rt: &Runtime<App>, _: &str) -> Change {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let mut reply = fixture[0]["reply"]["result"].clone();
    reply["agents"] = json!([reply["agents"][0].clone()]);
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(mut fixture_rows) = reply.agents else {
        panic!("fixture has no identity row");
    };
    let mut agents: Vec<_> = rt.state.data.fleet.agents.values().cloned().collect();
    let row = agents
        .iter_mut()
        .find(|row| row.agent_id == creature_subject(rt))
        .unwrap();
    row.display_name = "Rehearsal Fonso".into();
    row.avatar = fixture_rows.pop().unwrap().avatar;
    Box::new(move |data| data.apply_fleet_identity(IdentityUpdate::Listed(agents)))
}

fn genome_read(rt: &Runtime<App>, _: &str) -> Change {
    let agent = creature_subject(rt);
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-identity-reads-v1/avatar-read.json"
    ))
    .unwrap();
    let row = &fixture[0]["reply"]["result"]["avatars"][0];
    let mut genome: StoredGenome = serde_json::from_value(row.clone()).unwrap();
    genome.agent_id = agent.into();
    let asked = vec![(agent.into(), row["fingerprint"].as_str().unwrap().into())];
    Box::new(move |data| data.apply_genomes(asked, Some(vec![genome])))
}

const GLOBAL: &[Case] = &[
    ("queued retry wake", |_, _| Box::new(|_| {})),
    ("fleet activity", |_, agent| {
        let read = residence_update(
            "changes",
            vec![json!({"agentId": agent, "activity": "busy"})],
        );
        Box::new(move |data| data.apply_residences(read))
    }),
    ("fleet need count", |_, agent| {
        let read = residence_update(
            "changes",
            vec![json!({"agentId": agent, "pendingAskCount": 3})],
        );
        Box::new(move |data| data.apply_residences(read))
    }),
    ("ask opens", |_, agent| {
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/ask-head-agent-v1/records.json"
        ))
        .unwrap();
        let (mut pending, _) = asks::pending(
            json!({"result": pin["list_pending_for_user"]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        pending.truncate(1);
        pending[0].head_agent = Some(agent.into());
        Box::new(move |data| {
            data.apply_asks(snapshot::Update::All {
                rows: pending,
                at: None,
            })
        })
    }),
    ("same asks list", |rt, _| {
        let rows = rt.state.data.asks.pending.rows.values().cloned().collect();
        Box::new(move |data| data.apply_asks(snapshot::Update::All { rows, at: None }))
    }),
    ("notice", |rt, agent| {
        let body = json!({"result": {"notices": [{"id": 94, "senderKind": "agent",
            "senderId": agent, "senderName": "Alfonso", "title": "Rehearsal notice",
            "severity": "info", "state": "unread", "createdAt": rt.state.model.now}]}});
        let update = (user_notices::source().full)(body.to_string().as_bytes()).unwrap();
        Box::new(move |data| data.apply_notices(update))
    }),
    ("same notices list", |rt, _| {
        let rows = rt.state.data.notices.first.rows.values().cloned().collect();
        Box::new(move |data| data.apply_notices(snapshot::Update::All { rows, at: None }))
    }),
    ("approval card", approval_read),
    ("same approval card", approval_read),
    ("approval read refused", approval_failed),
    ("same approval refusal", approval_failed),
    ("approval read recovered", approval_read),
    ("approval list emptied", |_, _| {
        Box::new(|data| data.apply_approval(consent::Update::All(vec![])))
    }),
    ("quota read", quota_read),
    ("same quota read", quota_read),
    ("quota read refused", quota_failed),
    ("same quota refusal", quota_failed),
    ("quota read recovered", quota_read),
    ("quota list emptied", |_, _| {
        let read = quota::reply(
            br#"{"completeProviders":["codex","claude","deepseek","antigravity"],"result":[]}"#,
        )
        .unwrap();
        Box::new(move |data| data.apply_quota(quota::Event::Read(read)))
    }),
    ("module health read", health_read),
    ("same module health read", health_read),
    ("health read refused", |_, _| {
        Box::new(|data| data.apply_health(Err("Recorded health refusal".into())))
    }),
    ("transport dropped", |_, _| {
        Box::new(|data| {
            crate::source::connection::connection_changed(
                data,
                subc_client_rs::ConnectionState::Dropped,
            )
        })
    }),
    ("transport restored", |_, _| {
        Box::new(|data| {
            crate::source::connection::connection_changed(
                data,
                subc_client_rs::ConnectionState::Restored { epoch: 2 },
            )
        })
    }),
];

fn link_answer(_: &Runtime<App>, _: &str) -> Change {
    Box::new(|data| {
        data.apply_link_answer(Link::Connected {
            modules: 9,
            ready: 8,
        })
    })
}

fn link_try_started(_: &Runtime<App>, _: &str) -> Change {
    Box::new(|data| data.set_trying_link(true))
}

const LINK: &[Case] = &[
    ("link answer", link_answer),
    ("same link answer", link_answer),
    ("link try started", link_try_started),
    ("same link try started", link_try_started),
    ("link try completed", link_answer),
];

fn health_read(_: &Runtime<App>, _: &str) -> Change {
    let pin = include_str!("../../../fixtures/supervisor-health-v1/health-failing-unknown.jsonl");
    let row: Value = serde_json::from_str(pin.lines().nth(1).unwrap()).unwrap();
    let entries = serde_json::from_value(row["modules"].clone()).unwrap();
    Box::new(move |data| data.apply_health(Ok(entries)))
}

const HOME: &[Case] = &[
    ("board read", |_, agent| {
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/board-versions-v2/state-rotten-wait.json"
        ))
        .unwrap();
        let board = board::board(json!({ "result": pin }).to_string().as_bytes()).unwrap();
        let agent = agent.to_owned();
        Box::new(move |data| {
            data.apply_board(agent, Ok(board));
        })
    }),
    ("delegated work and timeline", |_, agent| {
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-details-v1/closed-asks-first.json"
        ))
        .unwrap();
        let read = details::details(pin["reply"].to_string().as_bytes()).unwrap();
        let agent = agent.to_owned();
        Box::new(move |data| {
            data.apply_agent_details(agent, Ok(read));
        })
    }),
    ("model step", |_, agent| {
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/usage-steps-v1/reply-page.json"
        ))
        .unwrap();
        let mut row = pin["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["session"] == "ses_ex_a")
            .unwrap()
            .clone();
        row["session"] = json!(agent);
        let read = decode(
            json!({"result": {"rows": [row], "through": pin["through"]}})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        Box::new(move |data| {
            data.steps.apply(steps::Event::Reply(read));
        })
    }),
    ("Magic Context breakdown", |_, agent| {
        let session = context::SessionRef {
            harness: "broca".into(),
            runner: "broca".into(),
            session: agent.into(),
        };
        let read = context::breakdown(br#"{"row":{"managed":{"value":true},"total":{"tokens":14000,"source":"provider"},"context_window":{"tokens":120000},"parts":[{"part":"system_prompt","tokens":3000,"estimate":false}]}}"#).unwrap();
        Box::new(move |data| {
            data.apply_breakdown(&session, read);
            assert!(data.breakdowns.of(&session).unwrap().is_ok());
        })
    }),
    ("Magic Context meta", |rt, agent| {
        let session = rt.state.data.runners.context_ref(chat_key(agent)).unwrap();
        let at = rt.state.model.now - 30_000;
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/mc-app-read/session_data.read/meta.json"
        ))
        .unwrap();
        let mut reply = pin["response"].clone();
        reply["row"]["newest_compartment_at_ms"] = json!(at);
        reply["row"]["last_response_time_ms"] = json!(at);
        reply["row"]["cache_ttl"] = json!("5m");
        let meta = context::meta(reply.to_string().as_bytes()).unwrap();
        Box::new(move |data| {
            data.apply_meta(&session, meta);
            assert!(data.metas.of(&session).unwrap().is_ok());
        })
    }),
    ("stored transcript message", |_, agent| {
        let key = chat_key(agent);
        let row = message(401, "A new stored message for this rehearsal.");
        Box::new(move |data| {
            data.update_transcript(&key, |held| {
                held.apply_test(&key, transcript::Update::Turns(vec![row]))
            })
        })
    }),
];

#[test]
fn poll_log_distinguishes_equal_health_from_a_stored_transcript() {
    use crate::poll_log::{self, Producer};
    use crate::screen_tests::chat_marks::frame_until;

    let (mut rt, _link) = live_page("Focus");
    let agent = other_agent(&rt);
    let key = chat_key(&agent);
    let (_, stored) = HOME
        .iter()
        .find(|(name, _)| *name == "stored transcript message")
        .unwrap();
    let health = health_read(&rt, &agent);
    queue(&mut rt, health);

    let new_message_is_held = |rt: &Runtime<App>| {
        rt.state.data.transcript(&key).is_some_and(|chat| {
            chat.messages
                .iter()
                .any(|row| row.message_id == "rehearsal-401")
        })
    };
    // Reading the off-page key installs its token even if its chat is not held yet.
    assert!(!new_message_is_held(&rt));
    let mut sites = None;
    let table = poll_log::capture(|| {
        let health = health_read(&rt, &agent);
        let live = rt.state.live.as_ref().unwrap();
        let health_site = (file!(), line!() + 1);
        live.queue_for_test(health);
        frame_until(
            &mut rt,
            |_| {
                let mut arrived = false;
                poll_log::record(|log| arrived = log.producers.contains_key(&health_site));
                arrived
            },
            "the equal health reply was not counted",
        );

        let stored = stored(&rt, &agent);
        let live = rt.state.live.as_ref().unwrap();
        let transcript_site = (file!(), line!() + 1);
        live.queue_for_test(stored);
        frame_until(
            &mut rt,
            new_message_is_held,
            "the new transcript message was not stored",
        );
        sites = Some((health_site, transcript_site));
    });
    let (health_site, transcript_site) = sites.unwrap();
    eprintln!("{}", table.render());
    assert_eq!(table.producers.len(), 2);
    assert_eq!(
        table.producers[&health_site],
        Producer {
            arrivals: 1,
            wrote: 0
        }
    );
    assert_eq!(
        table.producers[&transcript_site],
        Producer {
            arrivals: 1,
            wrote: 1
        }
    );
    assert_eq!(table.window.terms["changed = Live::take"], 1);
    assert_eq!(table.window.changed, 1);
    assert_eq!(table.app.changed, 1);
    assert_eq!(table.app.terms["poll_window"], 1);
    let (&(path, _), &writes) = table.writes.first_key_value().unwrap();
    assert_eq!(table.writes.len(), 1);
    // The compiler names the file with `\` on Windows.
    assert_eq!(path.replace('\\', "/"), "src/source/subjects.rs");
    assert_eq!(writes, 2, "the key and all-entries tokens both changed");
}

fn run_cases(probe: &mut impl Frames, rt: &mut Runtime<App>, page: &str, cases: &[Case]) {
    for &(label, make) in cases {
        let change = make(rt, &agent_case(rt));
        probe.one_frame(rt, label, page, |rt| queue(rt, change));
    }
}

fn room_list(rt: &Runtime<App>, rename: bool) -> Change {
    let mut rows: Vec<_> = rt.state.data.rooms.rows.values().cloned().collect();
    if rename {
        let row = rows.iter_mut().min_by(|a, b| a.id.cmp(&b.id)).unwrap();
        row.title = "Rehearsal room".into();
        row.unread = Some(8);
    }
    let hub = rt.state.data.room_list_hub.as_ref().cloned();
    Box::new(move |data| {
        data.apply_room_list(rooms::ListUpdate {
            rooms: snapshot::Update::All { rows, at: None },
            pending: Some(vec![]),
            hub,
        })
    })
}

fn room_counts(rt: &Runtime<App>, _: &str) -> Change {
    let id = rt.state.data.rooms.rows.keys().min().unwrap().clone();
    Box::new(move |data| data.apply_room_counts(&id, 5, 1))
}

const ROOM_LIST: &[Case] = &[
    ("room list read", |rt, _| room_list(rt, true)),
    ("same room list", |rt, _| room_list(rt, false)),
    ("room counts read", room_counts),
    ("same room counts", room_counts),
];

fn context_sessions(_: &Runtime<App>, agent: &str) -> Change {
    let agent = agent.to_owned();
    let home = chat_key(&agent);
    Box::new(move |data| data.scene_head(&agent, &home))
}

fn context_runner(_: &Runtime<App>, agent: &str) -> Change {
    let key = chat_key(agent);
    Box::new(move |data| {
        data.apply_context_runner(
            key,
            Ok(Some("thalamus-harness".into())),
            None,
            std::time::Instant::now(),
        );
    })
}

const CONTEXT_WATCH: &[Case] = &[
    ("context watch refresh", |rt, agent| {
        let session = rt.state.data.runners.context_ref(chat_key(agent)).unwrap();
        Box::new(move |data| data.read_context_again(vec![session]))
    }),
    ("context sessions read", context_sessions),
    ("same context sessions read", context_sessions),
    ("context runner read", context_runner),
    ("same context runner read", context_runner),
];

fn reader_content(_: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::artifacts::{Address, Content};
    Box::new(|data| {
        data.apply_reader_content(
            Address::Artifact("art_0000000000000000".into()).key(),
            Content::Bytes {
                mime: "text/markdown".into(),
                bytes: std::sync::Arc::new(
                    b"# New rehearsal notes\n\nCheck the second movement.".to_vec(),
                ),
                sealed: true,
                at: std::time::Instant::now(),
            },
        )
    })
}

fn artifact_list(rt: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::artifacts;
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    let (read, unreadable) =
        artifacts::decode_artifact_list(br#"{"result":{"items":[]}}"#).unwrap();
    assert!(unreadable.is_empty());
    Box::new(move |data| data.apply_artifact_page(&key, true, Ok(read), &[]))
}

fn artifact_watch(rt: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::{Op, SnapshotEvent};
    let key = crate::panes::artifacts::place_key(&rt.state, crate::state::FIRST);
    Box::new(move |data| {
        data.apply_artifact_event(
            &key,
            SnapshotEvent::WatchDown(Op::CoreArtifactListForUserWatch, None),
            &[],
        );
    })
}

fn review_read(_: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::reviews;
    let saved: Value = serde_json::from_str(include_str!(
        "../../../fixtures/reviews-v1/diff-review.json"
    ))
    .unwrap();
    let detail = reviews::decode_detail(
        json!({"result": saved["create"]["reply"]["review"]})
            .to_string()
            .as_bytes(),
    );
    Box::new(move |data| data.apply_review("rv_rehearsal".into(), detail))
}

fn review_files(_: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::reviews;
    let saved: Value = serde_json::from_str(include_str!(
        "../../../fixtures/reviews-v1/diff-review.json"
    ))
    .unwrap();
    let files = reviews::decode_changes(
        json!({"result": saved["firstPage"]["reply"]})
            .to_string()
            .as_bytes(),
    );
    Box::new(move |data| data.apply_review_changes("rv_rehearsal".into(), files, false))
}

const ARTIFACT_READS: &[Case] = &[
    ("artifact watch ended", artifact_watch),
    ("reader content", reader_content),
    ("same reader content", reader_content),
    ("review reading", review_read),
    ("same review reading", review_read),
    ("review file list", review_files),
    ("same review file list", review_files),
    ("place artifact list read", artifact_list),
    ("same artifact list read", artifact_list),
];

fn computer_candidates(_: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::{SnapshotEvent, computers};
    let list = computers::Candidates {
        registry: "synced".into(),
        automatic_shares: None,
        devices: vec![],
    };
    Box::new(move |data| data.apply_computer_candidates(SnapshotEvent::Read(Ok((list, vec![])))))
}

fn computer_devices(_: &Runtime<App>, _: &str) -> Change {
    use alfonso_core::wire::computers::{DeviceEvent, Inventory};
    let local = Inventory {
        fingerprint: None,
        name: Some("Rehearsal computer".into()),
        devices: vec![],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    };
    Box::new(move |data| data.apply_computer_devices(DeviceEvent::Snapshot(local)))
}

fn permission_inventory(version: &str) -> Change {
    use alfonso_core::wire::permissions::{Inventory, InventoryRead};
    let inventory = Inventory {
        version: version.into(),
        ..Default::default()
    };
    Box::new(move |data| {
        data.apply_permission_inventory(Ok((InventoryRead::Full(inventory), vec![])))
    })
}

const COMPUTER_READS: &[Case] = &[
    ("account computers read", computer_candidates),
    ("same account computers read", computer_candidates),
    ("computer inventory read", computer_devices),
    ("same computer inventory read", computer_devices),
    ("computer inventory watch ended", |_, _| {
        Box::new(|data| {
            data.apply_computer_devices(alfonso_core::wire::computers::DeviceEvent::Ended(None))
        })
    }),
    ("permission inventory read", |_, _| {
        permission_inventory("first")
    }),
    ("same permission inventory read", |_, _| {
        permission_inventory("next")
    }),
];

const IDENTITIES: &[Case] = &[
    ("fleet identity read", identity_read),
    ("same fleet identity read", identity_read),
    ("genome read", genome_read),
    ("same genome read", genome_read),
];

pub(super) fn one_case(rt: &mut Runtime<App>, case: &str, another: bool) {
    let change = case_change(rt, case, another);
    queue(rt, change);
}

pub(super) fn case_change(rt: &Runtime<App>, case: &str, another: bool) -> Change {
    let agent = if another {
        other_agent(rt)
    } else {
        agent_case(rt)
    };
    let (_, make) = GLOBAL
        .iter()
        .chain(HOME)
        .chain(IDENTITIES)
        .chain(LINK)
        .chain(ROOM_LIST)
        .chain(CONTEXT_WATCH)
        .chain(ARTIFACT_READS)
        .chain(COMPUTER_READS)
        .find(|(label, _)| *label == case)
        .unwrap();
    make(rt, &agent)
}

/// The change `case` makes about the Fonso `agent`.
pub(super) fn case_about(rt: &Runtime<App>, case: &str, agent: &str) -> Change {
    let (_, make) = GLOBAL
        .iter()
        .chain(LINK)
        .chain(HOME)
        .chain(ROOM_LIST)
        .chain(CONTEXT_WATCH)
        .chain(ARTIFACT_READS)
        .chain(COMPUTER_READS)
        .chain(IDENTITIES)
        .find(|(label, _)| *label == case)
        .unwrap();
    make(rt, agent)
}

pub(super) fn matrix(probe: &mut impl Frames) {
    for &page in super::PAGES {
        let (mut rt, _link) = live_page(page);
        probe.one_frame(&mut rt, "forced quiet commit", page, |rt| {
            rt.invalidate();
            rt.frame(0.);
        });
        run_cases(probe, &mut rt, page, LINK);
        run_cases(probe, &mut rt, page, GLOBAL);
        let agent = agent_case(&rt);
        let same = residence_update(
            "changes",
            vec![json!({"agentId": agent, "pendingAskCount": 3})],
        );
        probe.one_frame(&mut rt, "same fleet row", page, |rt| {
            queue(rt, move |data| data.apply_residences(same));
        });
        if page == "Focus" {
            for label in ["placement read", "same placement read"] {
                let change = placement(&agent);
                probe.one_frame(&mut rt, label, page, |rt| queue(rt, change));
            }
        }
        if matches!(
            page,
            "Focus"
                | "Transcripts"
                | "Fleet"
                | busy_fleet::EIGHT_CHATS
                | busy_fleet::FOUR_BOARDS
                | busy_fleet::REARRANGED_FOCUS
        ) {
            run_cases(probe, &mut rt, page, HOME);
            for (label, read) in [
                ("same context breakdown", "Magic Context breakdown"),
                ("same context meta", "Magic Context meta"),
            ] {
                probe.one_frame(&mut rt, label, page, |rt| one_case(rt, read, false));
            }
        }
        run_place(probe, &mut rt, page);
        run_cases(probe, &mut rt, page, ROOM_LIST);
        run_cases(probe, &mut rt, page, CONTEXT_WATCH);
        run_cases(probe, &mut rt, page, ARTIFACT_READS);
        run_cases(probe, &mut rt, page, COMPUTER_READS);
        run_cases(probe, &mut rt, page, IDENTITIES);
        settle(&mut rt, 4);
        let at = rt.state.model.now + 60_000;
        rt.update(|s, _| s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(at))));
        rt.frame(0.);
        probe.one_frame(&mut rt, "minute clock", page, |rt| {
            rt.frame(60.);
        });
        assert_eq!(rt.state.model.now, at);
        if rt
            .state
            .shown_panes(crate::state::FIRST)
            .iter()
            .any(|(_, kind)| kind.is_chat())
        {
            stream(probe, &mut rt, page);
        }
        // Last: what was kept of the Alfonso is gone after it.
        let agent = agent_case(&rt);
        probe.one_frame(&mut rt, "Fonso forgotten", page, |rt| {
            queue(rt, forget(agent))
        });
    }
}

/// What a replaced binding does to the Alfonso's stores.
fn forget(agent: String) -> Change {
    Box::new(move |data| {
        data.forget_alfonso(&agent);
    })
}

pub(super) fn other_matrix(probe: &mut impl Frames) {
    for &page in super::PAGES {
        let (mut rt, _link) = live_page(page);
        let other = other_agent(&rt);
        // These replies name an Alfonso or a session; module health, quotas,
        // connection and page-wide replies have no other Alfonso to name.
        for &(label, make) in GLOBAL.iter().chain(HOME).filter(|(label, _)| {
            matches!(
                *label,
                "fleet activity"
                    | "fleet need count"
                    | "ask opens"
                    | "notice"
                    | "approval card"
                    | "board read"
                    | "delegated work and timeline"
                    | "model step"
                    | "Magic Context breakdown"
                    | "Magic Context meta"
                    | "stored transcript message"
            )
        }) {
            let change = make(&rt, &other);
            probe.another_frame(&mut rt, label, page, |rt| queue(rt, change));
        }
        probe.another_frame(&mut rt, "placement read", page, |rt| {
            queue(rt, placement(&other))
        });
        probe.off_page_frame(&mut rt, "same placement read", page, |rt| {
            queue(rt, placement(&other))
        });
        let key = chat_key(&other);
        probe.another_frame(&mut rt, "streamed word", page, |rt| {
            queue(rt, move |data| {
                use transcript::Update;
                let baseline = text_baseline("off-page-stream", "Another session's live words");
                data.update_transcript(&key, |held| {
                    held.apply_test(&key, Update::Activity(residence::Activity::Busy));
                    held.apply_test(&key, baseline);
                });
            });
        });
        let session = rt.state.data.runners.context_ref(chat_key(&other)).unwrap();
        probe.another_frame(&mut rt, "map states read", page, |rt| {
            queue(rt, move |data| {
                use crate::shown::ShownBy;
                let now = std::time::Instant::now();
                ShownBy::quiet(&mut data.map_states).acquire(&session);
                let request = data
                    .map_request_at(&session, now)
                    .expect("the off-page session has a message to read");
                ShownBy::quiet(&mut data.map_states).begin(&request, now);
                data.apply_map_states(&session, &request, Err("Recorded map read refusal".into()));
            });
        });
        probe.another_frame(&mut rt, "Fonso forgotten", page, |rt| {
            queue(rt, forget(other))
        });
    }
}

#[test]
fn future_fleet_activity_uses_the_minute_clock() {
    let page = "Focus";
    let (mut rt, _link) = live_page(page);
    let agent = agent_case(&rt);
    // The narrow Focus card omits the age from its status chip.
    rt.update(|s, _| {
        s.show_pane_alone(agent.clone(), alfonso_core::views::Component::Alfonso);
    });
    settle(&mut rt, 4);
    let now = rt.state.model.now;
    let update = residence_update(
        "changes",
        vec![json!({"agentId": agent, "activity": "busy", "activityAtMs": now + 50_000})],
    );
    let has_words = |rt: &Runtime<App>, expected: &str| {
        assert!(
            rt.elements().iter().any(|node| {
                node.text.as_deref() == Some(expected) || node.label.as_deref() == Some(expected)
            }),
            "Focus: missing {expected:?}"
        );
    };
    queue(&mut rt, move |data| data.apply_residences(update));
    assert_eq!(rt.state.model.now, now);
    assert_eq!(rt.state.model.agent(&agent).unwrap().since, now + 50_000);
    has_words(&rt, "Working · now");
    super::quiet::kept_equals_fresh(&mut rt, page).unwrap();

    let clock = std::rc::Rc::new(std::cell::Cell::new(now + 60_000));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    rt.frame(60.);
    assert_eq!(rt.state.model.now, now + 60_000);
    has_words(&rt, "Working · now");
    clock.set(now + 120_000);
    rt.frame(60.);
    assert_eq!(rt.state.model.now, now + 120_000);
    has_words(&rt, "Working · 1m");
    super::quiet::kept_equals_fresh(&mut rt, page).unwrap();
}

/// The baseline of a watch opened on a reply whose one text block, at
/// order 0, holds `text`. Both the opening and subsequent words identify
/// text mode. Without a reply method the chat waits for the turn report
/// before showing these words as an answer.
fn text_baseline(message: &str, text: &str) -> transcript::Update {
    let body = json!({"seq": 1, "frame": {"kind": "display_gap"}, "blocks": [
        {"messageID": message, "order": 0, "blockKind": "text", "text": text, "replyMethod": "text"}
    ]});
    transcript::Update::Display(transcript::display(body.to_string().as_bytes()).unwrap())
}

/// More words of the text block at order 0 of `message`, with the block's
/// announcement, which leaves a block already announced where it is.
fn text_words(message: &str, chunk: &str) -> transcript::Update {
    use transcript::{Announced, BlockKind, Display, Frame};
    transcript::Update::Display(Display::frames(vec![
        Frame::Block(Box::new(Announced {
            message_id: message.into(),
            order: 0,
            kind: BlockKind::Text,
            call_id: None,
            tool: None,
        })),
        Frame::Text {
            message_id: message.into(),
            order: Some(0),
            reasoning: false,
            chunk: chunk.into(),
            rich_ui: None,
            reply_method: transcript::ReplyMethod::Text,
        },
    ]))
}

/// The words of the reply being written in `key`'s chat.
fn live_words<'a>(rt: &'a Runtime<App>, key: &transcript::Key) -> &'a str {
    let reply = rt
        .state
        .data
        .transcripts
        .of(key)
        .unwrap()
        .live
        .as_ref()
        .unwrap();
    &reply.blocks[0].text
}

fn stream(probe: &mut impl Frames, rt: &mut Runtime<App>, page: &str) {
    use transcript::Update;
    let agent = agent_case(rt);
    let key = chat_key(&agent);
    let baseline = text_baseline("rehearsal-stream", "The rehearsal went ");
    let run = key.clone();
    queue(rt, move |data| {
        data.transcripts.apply_test(
            &run,
            Update::Activity(alfonso_core::wire::residence::Activity::Busy),
        );
        data.transcripts.apply_test(&run, baseline);
    });
    assert_eq!(live_words(rt, &key), "The rehearsal went ");
    for _ in 0..8 {
        if revealed(rt, &agent, &key, "The rehearsal went ") {
            break;
        }
        let delay = reveal_delay(rt, &agent, &key);
        std::thread::sleep(delay);
        rt.frame(delay.as_secs_f64());
    }
    assert!(
        revealed(rt, &agent, &key, "The rehearsal went "),
        "{page}: incomplete baseline"
    );
    let word = text_words("rehearsal-stream", "well ");
    probe.one_frame(rt, "streamed word", page, |rt| {
        let key = key.clone();
        queue(rt, move |data| {
            data.update_transcript(&key, |held| held.apply_test(&key, word))
        });
    });
    assert_eq!(live_words(rt, &key), "The rehearsal went well ");
    // A display notice can precede the pacing deadline. Capture the later
    // frame too, when the appended word is due to be shown.
    if !revealed(rt, &agent, &key, "The rehearsal went well ") {
        let delay = reveal_delay(rt, &agent, &key);
        std::thread::sleep(delay);
        probe.one_frame(rt, "paced word reveal", page, |rt| {
            rt.frame(delay.as_secs_f64());
        });
        assert!(
            revealed(rt, &agent, &key, "The rehearsal went well "),
            "{page}: the word did not reach the chat pane"
        );
    }
}

#[test]
fn first_paced_word_mounts_its_chat_row() {
    use transcript::Update;

    let page = "Focus";
    let (mut rt, _link) = live_page(page);
    let agent = agent_case(&rt);
    let key = chat_key(&agent);
    let run = key.clone();
    let word = "Unfolding ";
    queue(&mut rt, move |data| {
        data.transcripts
            .apply_test(&run, Update::Activity(residence::Activity::Busy));
        data.transcripts
            .apply_test(&run, text_words("first-paced-word", word));
    });
    assert!(revealed(&rt, &agent, &key, ""));
    for _ in 0..8 {
        if revealed(&rt, &agent, &key, word) {
            break;
        }
        let delay = reveal_delay(&rt, &agent, &key);
        std::thread::sleep(delay);
        rt.frame(delay.as_secs_f64());
    }
    assert!(revealed(&rt, &agent, &key, word));
    super::quiet::kept_equals_fresh(&mut rt, page)
        .unwrap_or_else(|error| panic!("App::chats first paced row: kept equals fresh: {error}"));
    assert!(rt.elements().iter().any(|node| {
        node.text.as_deref() == Some(word.trim()) || node.label.as_deref() == Some(word.trim())
    }));
}

#[test]
fn focused_chat_fresh_layout_does_not_advance_a_due_word() {
    use transcript::Update;

    let page = "Focus";
    let (mut rt, _link) = live_page(page);
    let agent = super::super::focus_message_box(&mut rt);
    settle(&mut rt, 4);
    let key = chat_key(&agent);
    let at = std::time::Instant::now();
    rt.state.test_reveal_at = Some(at);
    let baseline = text_baseline("focused-rehearsal", "Still writing ");
    let run = key.clone();
    queue(&mut rt, move |data| {
        data.transcripts
            .apply_test(&run, Update::Activity(residence::Activity::Busy));
        data.transcripts.apply_test(&run, baseline);
    });
    let word = text_words("focused-rehearsal", "now ");
    let run = key.clone();
    queue(&mut rt, move |data| data.transcripts.apply_test(&run, word));
    assert!(revealed(&rt, &agent, &key, "Still writing "));
    assert!(visible_text(&rt, "Still writing"));

    let delay = reveal_delay(&rt, &agent, &key);
    // Make the word due before asking for a fresh layout. Only a real poll
    // may advance the reply; taking the same state's second layout may not.
    rt.state.test_reveal_at = Some(at + delay);
    super::quiet::kept_equals_fresh(&mut rt, page)
        .unwrap_or_else(|error| panic!("focused chat: kept equals fresh: {error}"));
    assert!(revealed(&rt, &agent, &key, "Still writing "));

    rt.invalidate();
    rt.frame(delay.as_secs_f64());
    assert!(revealed(&rt, &agent, &key, "Still writing now "));
    assert!(visible_text(&rt, "Still writing now"));
    assert!(
        rt.elements()
            .iter()
            .any(|node| node.focused && node.caret.is_some())
    );
    super::quiet::kept_equals_fresh(&mut rt, page).unwrap();
}

fn visible_text(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|node| {
        node.visible[2] > 0. && node.visible[3] > 0. && node.text.as_deref() == Some(text)
    })
}

fn revealed(rt: &Runtime<App>, agent: &str, key: &transcript::Key, expected: &str) -> bool {
    let reply = rt
        .state
        .data
        .transcripts
        .of(key)
        .unwrap()
        .live
        .as_ref()
        .unwrap();
    let reveal = rt.state.chats[agent].reveal().0.unwrap();
    let block = &reply.blocks[0];
    block.text[..reveal.shown(block)] == *expected
}

fn reveal_delay(rt: &Runtime<App>, agent: &str, key: &transcript::Key) -> std::time::Duration {
    let reply = rt
        .state
        .data
        .transcripts
        .of(key)
        .unwrap()
        .live
        .as_ref()
        .unwrap();
    let reveal = rt.state.chats[agent].reveal().0.unwrap();
    reveal.due_in(reply).unwrap() + std::time::Duration::from_millis(20)
}

fn run_place(probe: &mut impl Frames, rt: &mut Runtime<App>, page: &str) {
    use alfonso_core::wire::{device_approvals, flows};

    {
        let mut pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/flows-phone-v1/overview.json"
        ))
        .unwrap();
        pin["flows"].as_array_mut().unwrap().clear();
        let list = flows::overview(&pin).unwrap();
        let run =
            |rt: &mut Runtime<App>| queue(rt, move |data| data.flows.apply_list(None, Ok(list)));
        if page == "Flows" {
            probe.one_frame(rt, "flows overview read", page, run);
        } else {
            probe.off_page_frame(rt, "flows overview read", page, run);
        }
    }
    {
        let pin: Value = serde_json::from_str(include_str!(
            "../../../fixtures/device-approval-ops-v1/cases.json"
        ))
        .unwrap();
        let sample = pin["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "read_each_answerable_kind")
            .unwrap();
        let mut read = device_approvals::cards(&sample["reply"]).unwrap();
        // Computers can already show the same recorded page. Add a waiting
        // request so this arrival always changes the title-bar count.
        let mut another = read.0[0].clone();
        another.id = "another-device-approval".into();
        read.0.push(another);
        let run =
            |rt: &mut Runtime<App>| queue(rt, move |data| data.device_approvals.landed(Ok(read)));
        if matches!(page, "Computers" | "Asks" | "Fleet") {
            probe.one_frame(rt, "device approvals read", page, run);
        } else {
            probe.off_page_frame(rt, "device approvals read", page, run);
        }
    }
    if page == "Focus" || page == "Fleet" {
        let mut rows: Vec<_> = rt.state.data.rooms.rows.values().cloned().collect();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows[0].head_seq += 1;
        rows[0].unread = Some(1);
        probe.one_frame(rt, "room event off the Rooms page", page, |rt| {
            queue(rt, move |data| {
                data.apply_rooms(snapshot::Update::All { rows, at: None });
            })
        });
    } else if page != "Rooms" {
        probe.off_page_frame(rt, "room event off the Rooms page", page, |rt| {
            let input: Value = serde_json::from_str(include_str!(
                "../../../fixtures/rooms-operator-read-v1/rooms-list-unread.json"
            ))
            .unwrap();
            let body = json!({"result": {"rooms": [input]}});
            let update = (rooms::source().full)(body.to_string().as_bytes()).unwrap();
            queue(rt, move |data| data.apply_rooms(update));
        });
    }
    {
        let run = |rt: &mut Runtime<App>| {
            queue(rt, |data| {
                crate::source::settings_reads::take_schema(
                    data,
                    "sample-reader".into(),
                    Err("Recorded schema refusal".into()),
                );
            });
        };
        if page == "Settings" {
            probe.one_frame(rt, "settings page read refused", page, run);
        } else {
            probe.off_page_frame(rt, "settings page read refused", page, run);
        }
    }
    {
        let mut reply = crate::pinned_reply(include_str!(
            "../../../fixtures/room-verified-words-v1/rooms-read-for-user.json"
        ));
        let body = &mut reply["result"];
        body["snapshot"]["room"]["roomId"] = "test-room-00".into();
        body["snapshot"]["headSeq"] = 201.into();
        body["servedSeq"] = 201.into();
        let mut post = body["events"][2].clone();
        post["roomId"] = "test-room-00".into();
        post["seq"] = 201.into();
        post["body"]["sendId"] = "rehearsal-new-post".into();
        let words = "A new post in the room on screen.";
        post["body"]["text"] = words.into();
        body["events"] = json!([post]);
        let read = rooms::decode_read(reply.to_string().as_bytes()).unwrap();
        let run = |rt: &mut Runtime<App>| {
            queue(rt, move |data| {
                *data.room_rows_version += 1;
                data.update_room_feed("test-room-00", |feed, writes| {
                    feed.apply_follow(writes, "test-room-00", Ok(read), Some(200));
                });
            });
        };
        if page == "Rooms" {
            probe.one_frame(rt, "shown room feed read", page, |rt| {
                assert!(!visible_text(rt, words), "post was already on screen");
                run(rt);
                assert!(
                    visible_text(rt, words),
                    "post did not reach the mounted room list"
                );
            });
        } else {
            probe.off_page_frame(rt, "off-page room feed read", page, run);
        }
    }
    if page == "Rooms" {
        for (id, label) in [
            ("test-room-00", "shown room list event"),
            ("test-room-01", "unshown room list event"),
        ] {
            let mut rows: Vec<_> = rt.state.data.rooms.rows.values().cloned().collect();
            let room = rows.iter_mut().find(|room| room.id == id).unwrap();
            room.unread = Some(3);
            room.head_seq = 201;
            probe.one_frame(rt, label, page, |rt| {
                queue(rt, move |data| {
                    data.apply_rooms(snapshot::Update::All { rows, at: None });
                })
            });
        }
    }
}

#[test]
fn a_message_a_paced_word_and_a_letter_rebuild_only_their_alfonsos_chat() {
    use crate::chat::levels::Detail;
    use crate::screen_tests::{pane_cells, press_text};
    use alfonso_core::views::{Component, Extent, Node, row};
    use transcript::Update;

    let (mut rt, _link) = live_page("Focus");
    // The two Alfonsos are chosen by what they hold, never by the fleet's
    // order, which changes from run to run. Both chats have content, as two
    // chats side by side do in use: a pane with content reads its own chat's
    // messages, which is the read a neighbour's arrival must not disturb.
    // The fleet's one Alfonso with a chat takes the arrivals; the neighbour
    // is the first of the others by name, and gets a chat below.
    let mut names: Vec<String> = rt
        .state
        .model
        .agents
        .iter()
        .map(|one| one.id.clone())
        .collect();
    names.sort();
    let (holders, others): (Vec<String>, Vec<String>) = names
        .into_iter()
        .partition(|agent| rt.state.chats.contains_key(agent.as_str()));
    let agents = [holders[0].clone(), others[0].clone()];
    let pane = |id| {
        let mut pane = Node::pane(id, Component::Chat);
        pane.set_chat_detail(id, Detail::default());
        pane
    };
    rt.update(|s, tx| {
        let one = Node::Group {
            id: 12,
            agent: agents[0].clone(),
            root: Box::new(pane(2)),
        };
        let two = Node::Group {
            id: 13,
            agent: agents[1].clone(),
            root: Box::new(pane(3)),
        };
        s.set_shown_root(row(vec![(one, Extent::Fr(1.)), (two, Extent::Fr(1.))]));
        tx.focus(crate::holder::pane_key(2), false);
    });
    // Every arrival below is written the way the app writes one: to a single
    // chat, named by its key, so only that chat is marked changed. Writing
    // the chats' store as a whole marks every chat changed, and every pane
    // that shows one is then rightly built again.
    let neighbour = chat_key(&agents[1]);
    queue(&mut rt, move |data| {
        data.update_transcript(&neighbour, |held| {
            held.apply_test(&neighbour, Update::Readable(transcript::Readable::Ready));
            let messages = (1..=12)
                .map(|n| message(n, &format!("Neighbour transcript entry {n}")))
                .collect();
            held.apply_test(&neighbour, Update::Turns(messages));
        });
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !(visible_text(&rt, "Rehearsal transcript entry 12")
        && visible_text(&rt, "Neighbour transcript entry 12"))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "both chats did not show their newest message"
        );
        rt.frame(1. / 60.);
    }
    settle(&mut rt, 8);
    let key = chat_key(&agents[0]);
    let landed = key.clone();
    let built = pane_cells::panes_built(&mut rt, |rt| {
        queue(rt, move |data| {
            data.update_transcript(&landed, |held| {
                held.apply_test(
                    &landed,
                    Update::Turns(vec![message(20, "First pane received this message")]),
                );
            });
        })
    })
    .0;
    assert!(visible_text(&rt, "First pane received this message"));
    if !cfg!(debug_assertions) {
        assert!(
            built.contains(&2) && !built.contains(&3),
            "message built {built:?}"
        );
    }
    super::quiet::kept_equals_fresh(&mut rt, "Focus").unwrap();

    let at = std::time::Instant::now();
    rt.state.test_reveal_at = Some(at);
    let baseline = text_baseline("rehearsal-two-pane-live", "Still writing ");
    let for_first = key.clone();
    queue(&mut rt, move |data| {
        data.update_transcript(&for_first, |held| {
            held.apply_test(&for_first, Update::Activity(residence::Activity::Busy));
            held.apply_test(&for_first, baseline);
        });
    });
    let word = text_words("rehearsal-two-pane-live", "now ");
    let for_first = key.clone();
    queue(&mut rt, move |data| {
        data.update_transcript(&for_first, |held| held.apply_test(&for_first, word));
    });
    let delay = reveal_delay(&rt, &agents[0], &key);
    rt.state.test_reveal_at = Some(at + delay);
    let built = pane_cells::panes_built(&mut rt, |rt| {
        rt.invalidate();
        rt.frame(delay.as_secs_f64());
    })
    .0;
    assert!(visible_text(&rt, "Still writing now"));
    if !cfg!(debug_assertions) {
        assert!(
            built.contains(&2) && !built.contains(&3),
            "paced word built {built:?}"
        );
    }
    super::quiet::kept_equals_fresh(&mut rt, "Focus").unwrap();

    rt.update(|_, tx| tx.focus(crate::chat::composer::words_key(2, &agents[0]), false));
    settle(&mut rt, 4);
    let built = pane_cells::panes_built(&mut rt, |rt| press_text(rt, "x")).0;
    assert!(
        rt.state
            .composer(&agents[0])
            .unwrap()
            .draft
            .text
            .ends_with('x')
    );
    if !cfg!(debug_assertions) {
        assert!(
            built.contains(&2) && !built.contains(&3),
            "typing built {built:?}"
        );
    }
    super::quiet::kept_equals_fresh(&mut rt, "Focus").unwrap();
}
