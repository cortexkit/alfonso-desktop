//! A disconnected design sample large enough to exercise the lists in the window.

use alfonso_core::model::{AskKind, ItemState, Model, Source};
use alfonso_core::views::{
    Component,
    Extent::{Fr, Px},
    Node, column, grid, row,
};
use alfonso_core::wire::{artifacts, context, rooms, transcript};
use rune::Runtime;
use serde_json::{Value, json};

use super::window_of;
use crate::chat::{
    items::{Entry, Item, MessageFile},
    levels::Level,
    pane::Chat,
    sample,
};
use crate::state::App;

pub(super) const REARRANGED_FOCUS: &str = "Focus, rearranged";
pub(super) const EIGHT_CHATS: &str = "Eight chats";
pub(super) const FOUR_BOARDS: &str = "Four boards";
pub(super) const CUSTOM_PAGES: [&str; 3] = [REARRANGED_FOCUS, EIGHT_CHATS, FOUR_BOARDS];

const ALFONSOS: usize = 43;
const ASKS: usize = 120;
const ARTIFACTS: usize = 1_000;
const WORK: usize = 1_000;
const ROOMS: usize = 181;
const POSTS: u64 = 200;
const MESSAGES: usize = 400;

pub(super) fn window(page: &str) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, tx| {
        let focus = grow_model(&mut s.model, page);
        // The sample has no reads for rooms or artifacts. Fill the same
        // stores the panes use when a read has answered, without connecting.
        s.model.source = Source::Live;
        s.chats.clear();
        s.put_chat(
            &focus,
            chat(0, Level::Conversation, page == REARRANGED_FOCUS),
        );
        let agents: Vec<_> = s.model.agents.iter().map(|one| one.id.clone()).collect();
        let pages: Vec<_> = s.views().iter().map(|view| view.id.clone()).collect();
        for page in pages {
            s.edit_page(None, &page, false, |page| {
                page.edit_root(|root| {
                    for (n, (id, _)) in root.groups().into_iter().enumerate() {
                        root.set_agent(id, &agents[n]);
                    }
                });
                Some(())
            });
        }
        s.show_alfonso(&focus, tx);
        match page {
            REARRANGED_FOCUS => focus_readings(s, &focus),
            EIGHT_CHATS => {
                let agents: Vec<_> = s
                    .model
                    .agents
                    .iter()
                    .take(8)
                    .map(|one| one.id.clone())
                    .collect();
                for (n, agent) in agents.iter().enumerate() {
                    s.put_chat(agent, chat(n, Level::Everything, false));
                }
            }
            "Fleet" => crate::apply_cache_feed(s, crate::cache_feed_page()),
            "Rooms" => room_readings(s),
            "Artifacts" => artifact_readings(s),
            "Permissions" => permission_readings(s),
            _ => {}
        }
        if let Some(root) = custom_root(s, page) {
            let shown = s.view_of(tx.window_key()).id.clone();
            let made = s.pages.new_page(&shown, "Focus").expect("a Focus page");
            s.edit_page(None, &made, false, |made| {
                made.set_title(page.into());
                made.install_root(root, true);
                Some(())
            });
            s.show_view(&made);
        } else {
            s.show_view_keyed(page);
        }
        let scene = match page {
            "Flows" => "flows-live",
            "Computers" => "computers-live",
            "Usage" => "usage-live",
            "Analytics" => "analytics-live",
            "Settings" => "settings-fields",
            _ => return,
        };
        (crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == scene)
            .unwrap()
            .1)(s);
        match page {
            "Flows" => flow_readings(s),
            "Computers" => permission_readings(s),
            "Usage" => quota_readings(s),
            "Analytics" => analytics_readings(s),
            _ => {}
        }
    });
    rt
}

fn custom_root(s: &App, page: &str) -> Option<Node> {
    use Component::*;
    let group = |n: usize, root: Node| Node::Group {
        id: 100 + n as u64,
        agent: s.model.agents[n].id.clone(),
        root: Box::new(root),
    };
    let pane = Node::pane;
    Some(match page {
        REARRANGED_FOCUS => group(
            0,
            row(vec![
                (
                    column(vec![
                        (pane(1, Alfonso), Px(132.)),
                        (pane(2, Board), Fr(1.)),
                        (pane(3, Timeline), Fr(1.)),
                    ]),
                    Fr(23.),
                ),
                (
                    column(vec![
                        (pane(4, Cache), Px(174.5)),
                        (
                            Node::Pane {
                                id: 5,
                                component: Chat,
                                tabs: vec![Chat, Artifacts, ContextMap],
                                chat_detail: None,
                            },
                            Fr(1.),
                        ),
                    ]),
                    Fr(50.),
                ),
                (
                    column(vec![
                        (pane(6, Context), Px(40.)),
                        (pane(7, Breakdown), Px(202.)),
                        (pane(8, Asks), Fr(1.)),
                        (pane(9, StepLog), Fr(1.)),
                        (pane(10, Work), Fr(1.)),
                    ]),
                    Fr(27.),
                ),
            ]),
        ),
        EIGHT_CHATS => grid(
            (0..8)
                .map(|n| {
                    let id = 2 * n as u64 + 1;
                    group(
                        n,
                        column(vec![
                            (pane(id, Cache), Px(48.)),
                            (pane(id + 1, Chat), Fr(1.)),
                        ]),
                    )
                })
                .collect(),
        ),
        FOUR_BOARDS => grid(
            (0..4)
                .map(|n| {
                    let id = 2 * n as u64 + 1;
                    group(
                        n + 8,
                        column(vec![
                            (pane(id, Board), Fr(1.)),
                            (pane(id + 1, Asks), Px(120.)),
                        ]),
                    )
                })
                .collect(),
        ),
        _ => return None,
    })
}

fn grow_model(model: &mut Model, page: &str) -> String {
    let templates = std::mem::take(&mut model.agents);
    let boards = std::mem::take(&mut model.boards);
    let work = std::mem::take(&mut model.work);
    let cache = std::mem::take(&mut model.cache);
    let context = std::mem::take(&mut model.context);
    let timeline = std::mem::take(&mut model.timeline);
    model.transcripts.clear();
    let agents = if page == "Fleet" { 48 } else { ALFONSOS };
    for n in 0..agents {
        let mut agent = templates[n % templates.len()].clone();
        let old = std::mem::replace(&mut agent.id, format!("test-alfonso-{n:02}"));
        agent.name = format!("Fonso {n:02}");
        agent.project = format!("Project {:02}", n % 6);
        agent.status = format!("Preparing the rehearsal for group {n:02}.");
        if let Some(mut lanes) = boards.get(&old).cloned() {
            let copies = match (page, n) {
                (REARRANGED_FOCUS, 0) => 4,
                (FOUR_BOARDS, 8..=11) => [11, 10, 8, 4][n - 8],
                _ => 1,
            };
            // The sample already varies the item count and status by lane.
            // A finished lane keeps its items folded by default.
            let seed = boards.get(&templates[0].id).unwrap();
            if copies > 1 {
                lanes = seed
                    .iter()
                    .cycle()
                    .take(seed.len() * copies)
                    .cloned()
                    .collect();
            }
            for (i, lane) in lanes.iter_mut().enumerate() {
                lane.id = format!("lane-{n:02}-{i}");
                lane.title = format!("Rehearsal plan {}", i + 1);
                lane.status = "Preparing for the next rehearsal".into();
                for (j, item) in lane.items.iter_mut().enumerate() {
                    item.text = format!("Check the arrangement for section {}", j + 1);
                    item.wait = None;
                    item.follow_up = None;
                }
                if copies > 1 && i % 7 == 5 {
                    for item in &mut lane.items {
                        item.state = ItemState::Done;
                    }
                }
            }
            model.boards.insert(agent.id.clone(), lanes);
        }
        if let Some(mut entries) = work.get(&old).cloned() {
            if page == REARRANGED_FOCUS && n == 0 {
                entries = entries.iter().cycle().take(WORK).cloned().collect();
            }
            for (i, entry) in entries.iter_mut().enumerate() {
                entry.id = format!("test-work-{n:02}-{i}");
                entry.title = format!("Prepare handout {}", i + 1);
                entry.note = None;
            }
            model.work.insert(agent.id.clone(), entries);
        }
        if let Some(turns) = cache.get(&old) {
            let count = match (page, n) {
                (REARRANGED_FOCUS, 0) => 150,
                (EIGHT_CHATS, 0..=7) => [42, 28, 31, 23, 20, 18, 16, 14][n],
                _ => turns.len(),
            };
            let turns = if count == turns.len() {
                turns.clone()
            } else {
                turns
                    .iter()
                    .cycle()
                    .take(count)
                    .enumerate()
                    .map(|(i, turn)| {
                        let mut turn = turn.clone();
                        turn.turn = i as u64 + 1;
                        turn.t = model.now - (count - i) as i64 * 60_000;
                        turn
                    })
                    .collect()
            };
            model.cache.insert(agent.id.clone(), turns);
        }
        if let Some(mut entry) = context.get(&old).cloned() {
            for (i, part) in entry.parts.iter_mut().enumerate() {
                part.name = format!("Context section {}", i + 1);
            }
            model.context.insert(agent.id.clone(), entry);
        }
        if let Some(mut events) = timeline.get(&old).cloned() {
            if page == REARRANGED_FOCUS && n == 0 {
                events = events.iter().cycle().take(21).cloned().collect();
            }
            for (i, event) in events.iter_mut().enumerate() {
                event.text = format!("Reviewed rehearsal note {}", i + 1);
                if page == REARRANGED_FOCUS && n == 0 {
                    event.at = model.now - (i as i64 + 1) * 60_000;
                }
            }
            model.timeline.insert(agent.id.clone(), events);
        }
        model.agents.push(agent);
    }
    let template = model
        .asks
        .iter()
        .find(|ask| ask.kind == AskKind::Ask)
        .unwrap()
        .clone();
    model.asks = (0..ASKS)
        .map(|n| {
            let mut ask = template.clone();
            ask.id = format!("test-ask-{n:03}");
            let agent = if page == FOUR_BOARDS {
                match n {
                    0..=29 => 8,
                    30..=41 => 9,
                    42..=50 => 10,
                    51..=55 => 11,
                    _ => n % agents,
                }
            } else if page == REARRANGED_FOCUS {
                1 + n % (agents - 1)
            } else {
                n % agents
            };
            ask.agent.clone_from(&model.agents[agent].id);
            ask.q = format!("Is the rehearsal plan ready for group {n:03}?");
            ask.context = Some("The room is ready and the handouts have been checked.".into());
            ask.why = Some("The next group needs to know when to arrive.".into());
            ask.scope = Some("The next rehearsal".into());
            for (i, option) in ask.options.iter_mut().enumerate() {
                option.label = ["Ready", "Wait for the next rehearsal"][i].into();
            }
            ask
        })
        .collect();
    model.agents[0].id.clone()
}

fn focus_readings(s: &mut App, agent: &str) {
    let session = context::SessionRef {
        harness: "pi".into(),
        runner: "thalamus-pi".into(),
        session: "ses_rehearsal_focus".into(),
    };
    let key = (session.harness.clone(), session.session.clone());
    let row = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(agent.into(), row);
    s.data.residences.read = true;
    s.data.runners.answered(
        key.clone(),
        Ok(Some(session.runner.clone())),
        None,
        std::time::Instant::now(),
    );

    let mut breakdown = fixture(include_str!(
        "../../fixtures/mc-app-read-samples-v18/token-breakdown.json"
    ));
    let parts = breakdown["response"]["result"]["row"]["parts"]
        .as_array_mut()
        .unwrap();
    for part in parts.iter_mut() {
        match part["part"].as_str().unwrap() {
            "tool_definitions" => part["tokens"] = 2_400.into(),
            "user_profile" => part["tokens"] = 110.into(),
            "last_user_message" => part["tokens"] = 48.into(),
            "memory" => {
                part["count"] = 3.into();
                part["tokens"] = 150.into();
            }
            _ => {}
        }
    }
    // Both unfamiliar kinds need their own legend rows. Only the remaining
    // 80 tokens belong to Other.
    for (name, tokens) in [("input_files", 820), ("tool_media", 450)] {
        parts.push(json!({"part":name, "tokens":tokens, "estimate":true}));
    }
    let known: u64 = parts
        .iter()
        .map(|part| part["tokens"].as_u64().unwrap())
        .sum();
    let row = &mut breakdown["response"]["result"]["row"];
    row["unattributed"] = 80.into();
    row["total"]["tokens"] = (known + 80).into();
    let meta = fixture(include_str!(
        "../../fixtures/mc-app-read-samples-v18/meta.json"
    ));
    let response =
        |sample: Value| context::result_of(sample["response"].to_string().as_bytes()).unwrap();
    s.data.breakdowns.set_asked(&session);
    s.data.breakdowns.apply(
        &session,
        Ok(context::breakdown(&response(breakdown)).unwrap()),
    );
    s.data.metas.set_asked(&session);
    s.data
        .metas
        .apply(&session, Ok(context::meta(&response(meta)).unwrap()));

    let raw = fixture(include_str!(
        "../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json"
    ));
    let mut seed = transcript::page_messages(raw.to_string().as_bytes());
    let host = include_bytes!("../../fixtures/phone-reader-host-frames-v2/01-newest-page.json");
    seed.extend(
        transcript::page_messages(host)
            .into_iter()
            .filter(|step| step.role == transcript::Role::Assistant),
    );
    let mut model_steps = seed
        .iter()
        .filter(|step| step.role == transcript::Role::Assistant)
        .cycle();
    let mut other_steps = seed
        .iter()
        .filter(|step| step.role != transcript::Role::Assistant)
        .cycle();
    // The log catches the middle of a long turn: several calls and their
    // usage rows between one handout request and the next.
    let messages: Vec<_> = (0..100)
        .map(|n| {
            let step = if n % 9 == 0 {
                other_steps.next()
            } else {
                model_steps.next()
            }
            .unwrap();
            let mut step = step.clone();
            step.message_id = format!("test-step-{n:03}");
            step.ordinal = Some(n as u64 + 1);
            step.created_at_ms = Some(s.model.now - (100 - n) as i64 * 30_000);
            if step.role == transcript::Role::Assistant
                && n % 2 == 0
                && !step
                    .parts
                    .iter()
                    .any(|part| matches!(part, transcript::Part::Reasoning { .. }))
            {
                step.parts.insert(
                    0,
                    transcript::Part::Reasoning {
                        text: "The cue numbers need checking against the rehearsal score.".into(),
                        part_key: Some("rehearsal-reasoning".into()),
                    },
                );
            }
            step
        })
        .collect();
    let mut page = raw["result"].clone();
    page["messages"] = crate::chat::served::rows::rows(&messages).into();
    s.data.hold_chat_page(&key, &page);
    step_usage(s, &key);
}

fn step_usage(s: &mut App, key: &transcript::Key) {
    use alfonso_core::wire::{decode, steps::Event};
    let sample = fixture(include_str!(
        "../../fixtures/usage-steps-v1/reply-page.json"
    ));
    let seed = sample["rows"].as_array().unwrap();
    let messages = s.data.told_messages(key);
    let rows: Vec<_> = messages
        .iter()
        .filter(|step| step.role == transcript::Role::Assistant)
        .zip(seed.iter().cycle())
        .enumerate()
        .map(|(i, (step, usage))| {
            let mut usage = usage.clone();
            usage["cursor"] = format!("c{i:07}").into();
            usage["step_ref"] = format!("test-step-usage-{i:03}").into();
            usage["harness"] = key.0.clone().into();
            usage["session"] = key.1.clone().into();
            usage["message_id"] = step.message_id.clone().into();
            usage["occurred_at_ms"] = step.created_at_ms.unwrap().into();
            usage
        })
        .collect();
    let through = rows.last().unwrap()["cursor"].clone();
    let reply = json!({"result": {"rows": rows, "through": through}}).to_string();
    s.data
        .steps
        .apply(Event::Reply(decode(reply.as_bytes()).unwrap()));
}

fn fixture(bytes: &str) -> Value {
    serde_json::from_str(bytes).expect("pinned test reading")
}

fn room_readings(s: &mut App) {
    let mut reply = crate::pinned_reply(include_str!(
        "../../fixtures/room-verified-words-v1/rooms-read-for-user.json"
    ));
    let body = &mut reply["result"];
    let snapshot = &mut body["snapshot"];
    snapshot["room"]["roomId"] = "test-room-00".into();
    snapshot["room"]["title"] = "Rehearsal room 00".into();
    snapshot["headSeq"] = POSTS.into();
    let room = snapshot["room"].clone();
    body["servedSeq"] = POSTS.into();
    let template = body["events"][2].clone();
    body["events"] = (1..=POSTS)
        .map(|seq| {
            let mut post = template.clone();
            post["seq"] = seq.into();
            post["roomId"] = "test-room-00".into();
            post["body"]["sendId"] = format!("test-post-{seq:03}").into();
            post["body"]["text"] = format!("The rehearsal team checked entry {seq:03}.").into();
            post
        })
        .collect();
    let rows: Vec<_> = (0..ROOMS).map(|n| {
        let mut room = room.clone();
        room["roomId"] = format!("test-room-{n:02}").into();
        room["title"] = format!("Rehearsal room {n:02}").into();
        json!({"room": room, "headSeq": if n == 0 { POSTS } else { 0 }, "canPost": true, "memberCount": 2})
    }).collect();
    let bytes = serde_json::to_vec(&json!({"result": {"rooms": rows}})).unwrap();
    s.data.apply_rooms((rooms::source().full)(&bytes).unwrap());
    let room = s.data.rooms.rows["test-room-00"].clone();
    let (feed, writes) = s.data.sample_room_feed(&room.id);
    feed.begin_follow(writes, &room);
    let read = rooms::decode_read(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(read.0.events.len() as u64, POSTS);
    assert!(read.1.is_empty());
    feed.apply_follow(writes, &room.id, Ok(read), None);
    s.windows.first_mut().panes.room_list.pick(room.id.clone());
}

fn artifact_readings(s: &mut App) {
    let reply = crate::pinned_reply(include_str!(
        "../../fixtures/content-list-for-user-v1/artifact-first-page.json"
    ));
    let template = &reply["result"]["items"][0];
    let mut items: Vec<_> = (0..ARTIFACTS)
        .map(|n| {
            let agent = &s.model.agents[n % s.model.agents.len()];
            let mut item = template.clone();
            item["artifact_id"] = format!("art_{n:016x}").into();
            // Some titles take a second line.
            let whose = " for everybody who takes the second part in the next performance";
            let whose = if n % 3 == 1 { whose } else { "" };
            item["title"] = format!("Rehearsal notes {n:02}{whose}").into();
            item["agentId"] = agent.id.clone().into();
            item["owner_agent_id"] = agent.id.clone().into();
            item["agentName"] = agent.name.clone().into();
            item["projectId"] = "test-project".into();
            item["project_id"] = "test-project".into();
            item["projectRoot"] = "/test/rehearsal".into();
            item["projectRoots"] = json!(["/test/rehearsal"]);
            item["url"] = "https://rehearsal.invalid/notes".into();
            item
        })
        .collect();
    let mut rehearsal =
        String::from("# Rehearsal book\n\nNotes and cue sheets for the next performance.\n\n");
    for (i, section) in ["Woodwinds", "Brass"].into_iter().enumerate() {
        use std::fmt::Write as _;
        writeln!(rehearsal, "## {section}\n\nWork through the entrances before the full run.\n\n| Cue | Lead | Count |\n| --- | --- | --: |").unwrap();
        for cue in 1..=6 {
            writeln!(
                rehearsal,
                "| {} | Desk {} | {} |",
                6 * i + cue,
                1 + cue % 4,
                2 + cue % 3
            )
            .unwrap();
        }
        rehearsal.push_str("\n- Put spare parts on the first stand.\n- Leave the aisle by the doors clear.\n- Compare the final two bars with the conductor.\n\n");
    }
    items[0]["kind"] = "file".into();
    items[0]["title"] = "Rehearsal book.md".into();
    items[0]["mime"] = "text/markdown".into();
    items[0]["byte_count"] = rehearsal.len().into();
    items[0]["sealed"] = true.into();
    let key = crate::panes::artifacts::place_key(s, crate::state::FIRST);
    let bytes = serde_json::to_vec(&json!({"result": {"items": items}})).unwrap();
    let files = artifacts::decode_artifact_list(&bytes).unwrap();
    let reviews = artifacts::decode_review_list(br#"{"result":{"reviews":[]}}"#).unwrap();
    for (page, unreadable) in [files, reviews] {
        assert!(
            unreadable.is_empty(),
            "unreadable test rows: {unreadable:?}"
        );
        s.data.artifacts.apply_page(&key, true, Ok(page), &[]);
    }
    assert_eq!(s.data.artifacts.by_agent[&key].rows.len(), ARTIFACTS);
    let id = "art_0000000000000000";
    s.windows.first_mut().panes.artifacts.pick(&key, id);
    s.data.artifacts.set_content(
        artifacts::Address::Artifact(id.into()).key(),
        artifacts::Content::Bytes {
            mime: "text/markdown".into(),
            bytes: std::sync::Arc::new(rehearsal.into_bytes()),
            sealed: true,
            at: std::time::Instant::now(),
        },
    );
}

fn flow_readings(s: &mut App) {
    use alfonso_core::wire::flows;
    let mut replay = fixture(include_str!("../../fixtures/flows-phone-v1/overview.json"));
    let rows = replay["flows"].as_array_mut().unwrap();
    let seed = rows.clone();
    rows.extend(seed.iter().cycle().take(135).enumerate().map(|(i, flow)| {
        let mut flow = flow.clone();
        flow["flow_id"] = format!("flow-rehearsal-{i:02}").into();
        let action = [
            "Collect cue sheets",
            "Check the room",
            "File handouts",
            "Send the plan",
        ][i % 4];
        flow["title"] = format!("{action} for group {:02}", i / 4).into();
        flow["purpose"] = "Keep the next rehearsal ready for the players.".into();
        let owner = &s.model.agents[i % ALFONSOS].id;
        if flow["owner"].is_string() {
            flow["owner"] = owner.clone().into();
        }
        if flow["audience"]["id"].is_string() {
            flow["audience"]["id"] = owner.clone().into();
        }
        flow
    }));
    s.data.flows.apply_list(None, flows::overview(&replay));
}

fn permission_readings(s: &mut App) {
    use alfonso_core::wire::permissions;
    let mut replay = fixture(include_str!(
        "../../fixtures/permissions-v1/list-all-unreachable.json"
    ));
    let grants = &mut replay["reply"]["modules"][0]["grants"];
    let seed = grants.as_array().unwrap();
    *grants = (0..ALFONSOS)
        .flat_map(|i| {
            seed.iter()
                .chain(seed.first().filter(|_| i % 3 == 0))
                .enumerate()
                .map(move |(j, grant)| (i, j, grant))
        })
        .map(|(i, j, grant)| {
            let mut grant = grant.clone();
            let agent = &s.model.agents[i].id;
            grant["agent_id"] = agent.clone().into();
            grant["holder"]["agent_id"] = agent.clone().into();
            grant["id"] = format!("grt_rehearsal_{i:02}_{j}").into();
            grant["card_ref"] = format!("el_rehearsal_{i:02}_{j}").into();
            if grant["holder"]["kind"] == "worker" {
                grant["holder"]["scope_ref"] = format!("scope:cue-worker-{i:02}").into();
            }
            let subject = match grant["scope"].as_str() {
                Some("app") => Some(format!(
                    "{} {i:02}",
                    if j == seed.len() {
                        "Practice clock"
                    } else {
                        "Cue sheets"
                    }
                )),
                Some("site") => Some(format!("group-{i:02}.rehearsal.invalid")),
                _ => None,
            };
            if let Some(subject) = subject {
                grant["scope_label"] =
                    format!("{} {subject}", grant["scope"].as_str().unwrap()).into();
                grant["subject_label"] = subject.into();
            }
            grant
        })
        .collect();
    s.data
        .permissions
        .apply_read(permissions::inventory(&replay["reply"]));
}

fn quota_readings(s: &mut App) {
    use alfonso_core::wire::quota::{Event, reply};
    let mut replay = fixture(include_str!("../../fixtures/quota-wire-v1/usage-get.json"));
    let rows = &mut replay["result"];
    let seed = rows.as_array().unwrap();
    *rows = seed
        .iter()
        .cycle()
        .take(24)
        .enumerate()
        .map(|(i, value)| {
            let mut value = value.clone();
            let account = format!("quota-{i:02}@rehearsal.invalid");
            value["account"] = account.clone().into();
            if value["accountInfo"]["email"].is_string() {
                value["accountInfo"]["email"] = account.into();
            }
            value
        })
        .collect();
    s.data
        .quotas
        .apply(Event::Read(reply(replay.to_string().as_bytes()).unwrap()));
}

fn analytics_readings(s: &mut App) {
    use alfonso_core::analytics::{Span, spend::RowUse};
    use alfonso_core::wire::analytics::report::{Grouping, report};

    let at = s.panes.analytics.replay_at.unwrap();
    let held = &mut s.data.analytics;
    held.set_span(Span::Month);
    let (start, _) = held.span.bounds(at);
    for (groups, bytes) in [
        (
            vec![Grouping::Model, Grouping::Alfonso],
            include_str!("../../fixtures/analytics-reads-v4/attribution-alfonso-model.json"),
        ),
        (
            vec![Grouping::Model],
            include_str!("../../fixtures/analytics-reads-v4/attribution-alfonso-model.json"),
        ),
        (
            vec![Grouping::Alfonso],
            include_str!("../../fixtures/analytics-reads-v4/attribution-alfonso.json"),
        ),
        (
            vec![Grouping::Workload],
            include_str!("../../fixtures/analytics-reads-v4/attribution-workload.json"),
        ),
        (
            vec![Grouping::ProjectId],
            include_str!("../../fixtures/analytics-reads-v4/attribution-project-id.json"),
        ),
    ] {
        let mut answer = report(bytes.as_bytes()).unwrap();
        let series = std::mem::take(&mut answer.rows);
        let series_count = if groups.contains(&Grouping::Model) {
            6
        } else {
            series.len()
        };
        for day in 0..29 {
            for (i, row) in series.iter().cycle().take(series_count).enumerate() {
                let mut row = row.clone();
                row.bucket_start_ms = start + day * 86_400_000;
                row.bucket_end_ms = row.bucket_start_ms + 86_400_000;
                if groups.contains(&Grouping::Model) {
                    row.groups
                        .insert(Grouping::Model, Some(format!("Rehearsal model {}", i + 1)));
                }
                if let Some(Some(agent)) = row.groups.get_mut(&Grouping::Alfonso) {
                    agent.clone_from(&s.model.agents[i].id);
                }
                if let Some(amount) = &mut row.amounts.deduced {
                    amount.nanos *= 1 + (day + i as i64) % 5;
                }
                answer.rows.push(row);
            }
        }
        for row_use in [RowUse::Buckets, RowUse::Totals] {
            let key = held.key(groups.clone(), false, row_use);
            let ask = held.reports.begin(&key, at, "UTC").unwrap();
            held.reports.apply(&ask, Ok(answer.clone()));
        }
    }
}

fn chat(agent: usize, level: Level, focus: bool) -> Chat {
    let transcript = level == Level::Everything;
    let design = sample::named("whole").unwrap();
    let user = design
        .items
        .iter()
        .find_map(|item| match item {
            Item::User(user) => Some(user),
            _ => None,
        })
        .unwrap();
    let said = design
        .items
        .iter()
        .find_map(|item| match item {
            Item::Said(said) => Some(said),
            _ => None,
        })
        .unwrap();
    let work: Vec<_> = design
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Work { entries, .. } => Some(entries),
            _ => None,
        })
        .collect();
    let items = (0..MESSAGES)
        .map(|n| {
            let id = format!("test-message-{agent:02}-{n:03}");
            if transcript && (n + agent) % (3 + agent % 5) == 1 {
                let count = [3, 3, 2, 2, 2, 2, 1, 1][agent];
                let entries = work[(n + agent) % work.len()].iter().take(count).enumerate().map(|(i, entry)| {
                    let mut entry = entry.clone();
                    let key = format!("{id}-{i}");
                    match &mut entry {
                        Entry::Call(call) => {
                            call.id = key;
                            call.title = format!("handout-{agent:02}-{n:03}-{i}.txt");
                            call.subtitle = "Rehearsal notes".into();
                            call.body = None;
                            call.preview = None;
                            call.doing = None;
                        }
                        Entry::Reasoning(reasoning) => {
                            reasoning.id = key;
                            reasoning.text = "The brass section should rehearse before the strings.".into();
                        }
                        Entry::Notice(notice) => {
                            notice.id = key;
                            notice.text = "The rehearsal room is ready.".into();
                        }
                    }
                    entry
                }).collect();
                Item::Work { id, entries }
            } else if n % 2 == 0 {
                let mut user = user.clone();
                user.id = id;
                user.text = format!("Please check handout {} for rehearsal group {agent:02}.", n / 2 + 1);
                user.quote = None;
                user.about = None;
                user.files.clear();
                user.photos = 0;
                if focus && n % 4 == 0 {
                    for extension in ["pdf", "txt", "csv", "md"] {
                        let mime = match extension {
                            "pdf" => "application/pdf",
                            "csv" => "text/csv",
                            "md" => "text/markdown",
                            _ => "text/plain",
                        };
                        user.files.push(MessageFile {
                            name: format!("cue-sheet-{n:03}.{extension}"),
                            mime: Some(mime.into()),
                            bytes: Some(1_020 + n as u64),
                            picture: None, width: None, height: None, stored_chat: None, sha256: None,
                        });
                    }
                }
                Item::User(user)
            } else {
                let mut said = said.clone();
                said.id = id;
                said.markdown = format!(
                    "I checked handout {} for rehearsal group {agent:02}. The group has enough copies.",
                    n / 2 + 1
                );
                said.rich = None;
                said.quote = (focus && n % 5 == 0).then(|| "Please check the cue sheet before the next rehearsal.".into());
                said.about = None;
                Item::Said(said)
            }
        })
        .collect();
    Chat::new(items, false, String::new(), level)
}
