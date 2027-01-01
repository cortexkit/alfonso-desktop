use super::agent_reads::{Read, due, named_due};
use super::*;
use alfonso_core::model::AskKind;
use alfonso_core::wire::{board, consent, decode, details, steps};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use serde_json::{Value, json};

mod compact_steps;
mod moves;

const SAM: &str = "agent_0000000000000003";
const UNRESIDENT: &str = "agent_0000000000000001";
const OTHER: &str = "agent_0000000000000004";

#[test]
fn take_reports_writes_not_arrivals() {
    let (live, link) = connection::testing::LinkControl::start();
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    live.stand_in_here(reach::fake::Recorder::new().conn("this-computer"));
    let mut data = pinned_fleet();
    let mut files = Shown::<crate::chat::files::Files>::default();
    assert!(live.take(&mut data, &mut files), "connection arrival");

    let read = || {
        let pin = include_str!("../../fixtures/supervisor-health-v1/health-failing-unknown.jsonl");
        let row: Value = serde_json::from_str(pin.lines().nth(1).unwrap()).unwrap();
        Ok(serde_json::from_value(row["modules"].clone()).unwrap())
    };
    live.queue_for_test(move |data| data.apply_health(read()));
    assert!(live.take(&mut data, &mut files), "changed health report");
    live.queue_for_test(move |data| data.apply_health(read()));
    assert!(!live.take(&mut data, &mut files), "equal health report");

    let (want_genomes, mut asked) = mpsc::unbounded_channel();
    Shown::quiet(&mut data.genomes).connect(want_genomes);
    let (due, wait) = tokio::sync::oneshot::channel();
    let out = live.out.clone();
    live.runtime
        .spawn(async move { out.wake_after(wait).await });
    // The next wake must be the delayed arrival, not either health report.
    link.drain_wakes();
    due.send(Some(Duration::ZERO)).unwrap();
    link.wait_for_wake();
    assert!(!live.take(&mut data, &mut files), "empty retry wake");
    assert!(
        !asked
            .try_recv()
            .expect("the wake still asks for genomes")
            .is_empty(),
        "the fleet has genomes to read"
    );

    assert!(!live.take(&mut data, &mut files), "no arrival");
}

#[test]
fn step_feed_publishes_at_the_end_of_the_window_drain() {
    let (live, _link) = connection::testing::LinkControl::start();
    let mut data = Data::new(Link::Connecting);
    let mut files = Shown::<crate::chat::files::Files>::default();
    let mut reply: Value = serde_json::from_str(include_str!(
        "../../fixtures/usage-steps-v1/reply-page.json"
    ))
    .unwrap();
    reply.as_object_mut().unwrap().remove("next");
    let empty = json!({"rows": [], "through": reply["through"]});
    let replay = |reply| steps::Event::Reply(serde_json::from_value(reply).unwrap());
    live.queue_for_test(move |data| data.receive_step(replay(reply)));
    live.queue_for_test(|data| {
        assert!(
            !data.steps.is_empty(),
            "the previous arrival applied its rows"
        );
        assert_eq!(data.steps.revision, 1);
        assert!(
            data.steps.summary.sessions.is_empty(),
            "not published mid-drain"
        );
    });
    assert!(live.take(&mut data, &mut files));
    assert!(
        !data.steps.summary.sessions.is_empty(),
        "published before returning"
    );
    live.queue_for_test(move |data| data.receive_step(replay(empty)));
    assert!(
        !live.take(&mut data, &mut files),
        "an unchanged reply must not dirty the window"
    );
}

fn pinned_fleet() -> Data {
    let mut data = Data::new(Link::Connecting);
    let identity: Value = serde_json::from_str(include_str!(
        "../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let reply: AgentFleetIdentityReply =
        decode(&serde_json::to_vec(&identity[0]["reply"]).unwrap())
            .expect("the full identity reply");
    let Presence::Present(agents) = reply.agents else {
        panic!("the full identity reply lists agents");
    };
    data.fleet.replace(agents);

    let fleet: Value = serde_json::from_str(include_str!(
        "../../fixtures/fleet-two-call-v3/core-served.json"
    ))
    .unwrap();
    for row in fleet["full"]["result"]["agents"].as_array().unwrap() {
        let row: residence::Residence = serde_json::from_value(row.clone()).unwrap();
        data.residences.rows.insert(row.agent_id.clone(), row);
    }
    data.residences.read = true;
    data
}

#[test]
fn a_genome_refusal_releases_the_pending_read_without_writing_the_window() {
    let (live, _link) = connection::testing::LinkControl::start();
    let mut data = pinned_fleet();
    let mut files = Shown::<crate::chat::files::Files>::default();
    live.take(&mut data, &mut files);
    let (sender, mut reads) = mpsc::unbounded_channel();
    live.queue_for_test(move |data| data.connect_genomes(sender));
    assert!(
        !live.take(&mut data, &mut files),
        "connecting reads is quiet"
    );
    let asked = reads.try_recv().expect("first genome batch");
    assert!(!asked.is_empty());
    live.queue_for_test({
        let asked = asked.clone();
        move |data| data.apply_genomes(asked, None)
    });
    assert!(
        !live.take(&mut data, &mut files),
        "a refusal keeps the held rows"
    );
    // The refusal is itself something that arrived, after which the app asks
    // for what is missing: asking again now would go on without a pause.
    assert!(reads.try_recv().is_err(), "the refusal brought a request");
    live.queue_for_test(|_| {});
    live.take(&mut data, &mut files);
    assert!(reads.try_recv().is_err(), "another change brought one");
    live.queue_for_test(|data| {
        let restored = subc_client_rs::ConnectionState::Restored { epoch: 2 };
        connection::connection_changed(data, restored);
    });
    live.take(&mut data, &mut files);
    assert_eq!(
        reads.try_recv().expect("the read is no longer pending"),
        asked
    );
}

#[test]
fn the_live_model_joins_board_details_and_approval_to_the_alfonso() {
    let mut data = pinned_fleet();
    let board: Value = serde_json::from_str(include_str!(
        "../../fixtures/board-versions-v2/state-rotten-wait.json"
    ))
    .unwrap();
    let board = board::board(&serde_json::to_vec(&json!({ "result": board })).unwrap()).unwrap();
    // The examples are from separate recordings. Use Sam's agent id as the
    // request key at which these replies arrived.
    assert_eq!(data.boards.apply(SAM.into(), Ok(board)), None);

    let details: Value = serde_json::from_str(include_str!(
        "../../fixtures/agent-details-v1/closed-asks-first.json"
    ))
    .unwrap();
    let details = details::details(&serde_json::to_vec(&details["reply"]).unwrap()).unwrap();
    // This recording names no model, so the details are read again for it.
    let again = Some(std::time::Duration::from_secs(2));
    assert_eq!(data.details.apply(SAM.into(), Ok(details)), again);

    let approval: Value = serde_json::from_str(include_str!(
        "../../fixtures/cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
    ))
    .unwrap();
    let mut card = consent::card(&approval["result"]).unwrap();
    card.agent = Some(SAM.into());
    data.approvals.apply(consent::Update::All(vec![card]));

    let model = model(&data, 100_000);
    assert_eq!(model.agent(SAM).unwrap().name, "Sam");
    let lane = &model.board(SAM)[0];
    assert_eq!(lane.title, "Terminal ref waits");
    assert_eq!(
        lane.items[0].text,
        "Wait on a terminal ref after an idle transition"
    );
    assert!(model.work[SAM].iter().any(|work| work.id == "wi_bg_broca"));
    assert_eq!(model.timeline[SAM][0].text, "Starting the next release");
    assert_eq!(
        model.closed_asks[SAM][0].answer.as_deref(),
        Some("Use the smaller design")
    );
    let asks = model.open_asks(Some(SAM));
    assert_eq!(asks.len(), 1);
    assert_eq!(
        (asks[0].id.as_str(), asks[0].kind),
        ("el_4", AskKind::Approval)
    );
}

fn expect_reads(data: &mut Data, shown: &HashSet<String>, agent: &str) {
    let reads = due(data, shown, Instant::now());
    let [
        Read::Board {
            agent: owner,
            change: board,
        },
        Read::Details {
            agent: head,
            change: details,
        },
    ] = reads.as_slice()
    else {
        panic!("expected a board and details for {agent}, got {reads:?}");
    };
    assert_eq!(owner, agent);
    assert_eq!(head, agent);
    assert!(data.boards.ask(owner, *board).is_some());
    assert!(data.details.ask(head, *details).is_some());
}

#[test]
fn a_new_chat_retires_the_runner_read_even_at_the_same_fleet_change() {
    use alfonso_core::wire::head_model::Selection;
    for (kind, change_harness) in [("changes", true), ("resync", false)] {
        let mut data = pinned_fleet();
        let shown = HashSet::from([SAM.into()]);
        let home = data.chat_of(SAM).unwrap();
        let old_model = Selection {
            provider: "anthropic".into(),
            model: "old".into(),
            variant: Some("high".into()),
            service_tier: None,
        };
        let stale = details::Details {
            purpose: Some("Keep this".into()),
            head: Some(("thalamus-harness".into(), old_model.clone())),
            runner_harness: Some(home.0.clone()),
            pending_plan_changes: Some(1),
            pending_plan_changes_since: Some(100),
            applied_head_model: Some(old_model),
            ..Default::default()
        };
        data.apply_agent_details(SAM.into(), Ok((stale.clone(), vec![])));
        let change = alfonso_core::live::details_change(data.residence(SAM));
        let (old, _) = data.details.ask(SAM, change).unwrap();
        let mut row = serde_json::from_str::<Value>(include_str!(
            "../../fixtures/fleet-two-call-v3/core-served.json"
        ))
        .unwrap()["full"]["result"]["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["agentId"] == SAM)
            .unwrap()
            .clone();
        if change_harness {
            row["residence"]["harness"] = json!("other-harness");
        } else {
            row["residence"]["session"] = json!("replacement-chat");
        }
        let update = json!({"kind":kind,"cursor":"moved:1","final":true,"agents":[row]});
        data.apply_residences(residence::Update::Notice(residence::notice_for_tests(
            update.to_string().as_bytes(),
        )));
        assert_ne!(data.chat_of(SAM).unwrap(), home);
        assert_eq!(
            change,
            alfonso_core::live::details_change(data.residence(SAM))
        );
        assert!(
            data.chat_model_inputs(SAM).0.is_none(),
            "old label survived {kind}"
        );
        let retained = data.details_of(SAM).unwrap();
        assert_eq!(retained.purpose.as_deref(), Some("Keep this"));
        assert!(retained.applied_head_model.is_none() && retained.pending_plan_changes.is_none());
        assert!(due(&data, &shown, Instant::now()).contains(&Read::Details {
            agent: SAM.into(),
            change
        }));
        let (new, _) = data.details.ask(SAM, change).unwrap();
        let mut replacement = stale.clone();
        replacement.runner_harness = Some(data.chat_of(SAM).unwrap().0);
        replacement.head.as_mut().unwrap().1.model = "new".into();
        data.finish_details(SAM.into(), new, Ok((replacement, vec![])));
        data.finish_details(SAM.into(), old, Ok((stale, vec![])));
        assert_eq!(data.chat_model_inputs(SAM).0.unwrap().model, "new");
        assert!(!data.details.wants(SAM, change));
    }
}

#[test]
fn reads_are_due_for_shown_alfonsos_once_per_fleet_change() {
    let mut data = pinned_fleet();
    let mut shown = HashSet::from([SAM.into()]);
    expect_reads(&mut data, &shown, SAM);
    assert!(
        due(&data, &shown, Instant::now()).is_empty(),
        "a redraw with the same fleet row must not schedule another read"
    );

    shown.insert(OTHER.into());
    expect_reads(&mut data, &shown, OTHER);
    assert!(due(&data, &shown, Instant::now()).is_empty());

    // The board and details must be refreshed when an item changes state,
    // even though neither timestamp changed.
    data.residences
        .rows
        .get_mut(SAM)
        .unwrap()
        .board
        .as_mut()
        .unwrap()
        .lanes
        .as_mut()
        .unwrap()[0]
        .blocked += 1;
    expect_reads(&mut data, &shown, SAM);
    assert!(due(&data, &shown, Instant::now()).is_empty());
}

/// A workspace's page names its heads with their personas, which only their
/// details say. A head the page names but no pane shows has its details
/// read, once for each fleet change, and never its board; one also shown is
/// read with its board instead.
#[test]
fn a_head_a_page_only_names_has_its_details_read_and_no_board() {
    let mut data = pinned_fleet();
    let named = HashSet::from([SAM.into()]);
    let nothing = HashSet::new();
    let reads = named_due(&data, &nothing, &named, Instant::now());
    let [Read::Details { agent, change }] = reads.as_slice() else {
        panic!("expected only Sam's details, got {reads:?}");
    };
    assert_eq!(agent, SAM);
    assert!(data.details.ask(agent, *change).is_some());
    assert!(
        named_due(&data, &nothing, &named, Instant::now()).is_empty(),
        "asked for once"
    );

    let data = pinned_fleet();
    assert!(named_due(&data, &named, &named, Instant::now()).is_empty());
    assert!(named_due(&data, &nothing, &nothing, Instant::now()).is_empty());
}

/// Prefrontal keeps a board with its Alfonso, not with a session. The app
/// asks by the Alfonso's id and holds the board by it, so a new session
/// neither drops the board nor reads it again.
#[test]
fn a_board_is_asked_for_by_agent_and_kept_when_the_session_changes() {
    let mut data = pinned_fleet();
    let shown = HashSet::from([SAM.into()]);
    let reads = due(&data, &shown, Instant::now());
    let Some(Read::Board { agent, change }) = reads.first() else {
        panic!("expected Sam's board read first, got {reads:?}");
    };
    assert_eq!(agent, SAM);
    assert_eq!(
        data.boards.ask(agent, *change).unwrap(),
        json!({ "agentId": SAM })
    );
    let board: Value = serde_json::from_str(include_str!(
        "../../fixtures/board-versions-v2.1/state-rotten-wait.json"
    ))
    .unwrap();
    let board = board::board(&serde_json::to_vec(&json!({ "result": board })).unwrap()).unwrap();
    assert_eq!(data.boards.apply(SAM.into(), Ok(board)), None);
    let lanes = model(&data, 100_000).board(SAM).len();
    assert!(lanes > 0, "the board read by agent shows");

    data.residences
        .rows
        .get_mut(SAM)
        .unwrap()
        .residence
        .as_mut()
        .unwrap()
        .session = Some("session-after-a-move".into());
    assert!(
        !due(&data, &shown, Instant::now())
            .iter()
            .any(|read| matches!(read, Read::Board { .. })),
        "a new session alone asks for no board"
    );
    assert_eq!(model(&data, 100_000).board(SAM).len(), lanes);
}

/// Entorhinal has listed a worker's chat with no role, newer than the head
/// and in the same harness. The app read that worker's chat as the
/// Alfonso's own; Prefrontal's fleet row names the home. The worker row is
/// running here, so only the fleet row can tell them apart.
#[test]
fn the_home_chat_is_the_fleet_rows_even_beside_a_newer_role_less_worker() {
    let mut data = pinned_fleet();
    let home = data.chat_of(SAM).expect("the pinned fleet names a session");
    let (harness, session) = home.clone();
    let notice = json!({"kind":"resync","sessions":[
        {"harness": harness, "session": session, "registered_at_ms": 10, "liveness": "active"},
        {"harness": harness, "session": "alfonso:bg_worker", "registered_at_ms": 20, "liveness": "active"},
    ]});
    let (notice, unreadable) =
        alfonso_core::wire::sessions::notice(&serde_json::to_vec(&notice).unwrap()).unwrap();
    data.sessions
        .agent(SAM)
        .apply(alfonso_core::wire::SnapshotEvent::Notice(
            notice, unreadable,
        ));
    assert_eq!(data.chat_of(SAM), Some(home));
}

#[tokio::test]
async fn an_alfonso_without_a_session_reads_its_board_by_agent_id() {
    let mut data = pinned_fleet();
    assert!(data.chat_of(UNRESIDENT).is_none());
    let reads = due(&data, &HashSet::from([UNRESIDENT.into()]), Instant::now());
    let [Read::Board { agent, change }] = reads.as_slice() else {
        panic!("a sessionless Fonso still needs a board read, got {reads:?}");
    };
    assert_eq!(agent, UNRESIDENT);
    assert_eq!(data.board_notice(agent), "Reading the board…");
    let params = data.boards.ask(agent, *change).unwrap();
    assert_eq!(params, json!({ "agentId": UNRESIDENT }));

    let peer = reach::fake::Recorder::new();
    let pinned: Value = serde_json::from_str(include_str!(
        "../../fixtures/board-versions-v3.1/state-no-session.json"
    ))
    .unwrap();
    peer.reply_when(
        "board.state",
        params.clone(),
        json!({ "result": pinned }).to_string(),
    );
    let read = board::read(&peer.conn("this-computer"), agent, params).await;
    assert_eq!(data.apply_board(agent.clone(), read), None);
    assert!(
        model(&data, 100_000).boards.contains_key(agent),
        "the sessionless board, although empty, must appear in the model"
    );
}

#[tokio::test]
async fn a_board_not_found_refusal_says_the_agent_has_no_board() {
    let mut data = pinned_fleet();
    let peer = reach::fake::Recorder::new();
    let agent = UNRESIDENT;
    let params = json!({ "agentId": agent });
    peer.refuse_when(
        "board.state",
        params.clone(),
        br#"{"code":"not_found","message":"board not found"}"#,
    );
    let read = board::read(&peer.conn("this-computer"), agent, params).await;
    data.apply_board(agent.into(), read);
    assert!(!model(&data, 100_000).boards.contains_key(agent));
    assert_eq!(data.board_notice(agent), "This Fonso has no board.");
}
