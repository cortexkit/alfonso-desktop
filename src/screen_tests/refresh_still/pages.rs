//! The pages of the busy sample fleet, taken through what each source's
//! answers write, one source after the other.

use alfonso_core::wire::{
    board, consent, fleet::IdentityUpdate, permissions, residence, reviews::Unread, snapshot, steps,
};

use super::super::arrivals::inputs::{
    self, Change, agent_case, case_change, chat_key, queue, residence_update, row,
};
use super::super::busy_fleet;
use super::*;

/// The answers that fill a page before it rests. The rereads then bring the
/// same ones again.
const ANSWERS: &[&str] = &[
    "link answer",
    "ask opens",
    "notice",
    "approval card",
    "quota read",
    "module health read",
    "board read",
    "delegated work and timeline",
    "model step",
    "context sessions read",
    "Magic Context breakdown",
    "Magic Context meta",
    "genome read",
    "permission inventory read",
    "place artifact list read",
    "reader content",
    "review reading",
    "review file list",
    "account computers read",
    "computer inventory read",
];

fn refused() -> String {
    "It didn\u{2019}t answer in time.".into()
}

/// Whether the page has a pane that reads a chat's context. Without one the
/// app keeps no answer about it.
fn shows_context(rt: &Runtime<App>) -> bool {
    use alfonso_core::views::Component;
    rt.state
        .shown_panes(crate::state::FIRST)
        .iter()
        .any(|(_, kind)| matches!(kind, Component::Context | Component::Breakdown))
}

/// What a source writes, one answer after the other. None of it changes
/// what the page is about.
fn rereads(rt: &Runtime<App>) -> Vec<(&'static str, Vec<Change>)> {
    let agent = agent_case(rt);
    let data = &rt.state.data;
    let again = |case: &str| case_change(rt, case, false);
    let key = chat_key(&agent);
    let session = data.runners.context_ref(key.clone());
    let session = session.filter(|_| shows_context(rt));
    let mut all: Vec<(&'static str, Vec<Change>)> = Vec::new();

    all.push((
        "the asks",
        vec![
            Box::new(|data| data.apply_asks(snapshot::Update::Failed(refused()))),
            again("same asks list"),
        ],
    ));
    all.push((
        "the notices",
        vec![
            Box::new(|data| data.apply_notices(snapshot::Update::Failed(refused()))),
            again("same notices list"),
        ],
    ));
    all.push((
        "the approvals",
        vec![
            Box::new(|data| data.apply_approval(consent::Update::Failed(refused()))),
            again("same approval card"),
        ],
    ));
    let rows = data.residences.rows.keys();
    let rows = rows.map(|agent| row(agent, "idle", 0)).collect();
    let resync = residence_update("resync", rows);
    all.push((
        "the fleet's rows",
        vec![
            Box::new(|data| data.apply_residences(residence::Update::Reopened)),
            Box::new(|data| data.apply_residences(residence::Update::Ended)),
            Box::new(move |data| data.apply_residences(resync)),
        ],
    ));
    let agents: Vec<_> = data.fleet.agents.values().cloned().collect();
    all.push((
        "the fleet's identities",
        vec![
            Box::new(|data| data.apply_fleet_identity(IdentityUpdate::Failed(refused()))),
            Box::new(|data| data.apply_fleet_identity(IdentityUpdate::Unchanged)),
            Box::new(move |data| data.apply_fleet_identity(IdentityUpdate::Listed(agents))),
        ],
    ));
    let asked = data.places.by_agent.keys();
    let asked: Vec<_> = asked.map(|id| (id.clone(), String::new())).collect();
    all.push((
        "where they are held",
        vec![Box::new(move |data| {
            data.apply_places(asked, None);
        })],
    ));
    all.push((
        "the modules' health",
        vec![
            Box::new(|data| data.apply_health(Err(refused()))),
            again("same module health read"),
        ],
    ));
    all.push((
        "the link",
        vec![
            again("link try started"),
            again("same link answer"),
            again("transport dropped"),
            again("transport restored"),
        ],
    ));
    let state =
        |state| -> Change { Box::new(move |data| data.receive_step(steps::Event::State(state))) };
    let restart: Change = Box::new(|data| data.receive_step(steps::Event::Restart));
    all.push((
        "the model steps",
        vec![
            state(steps::FeedState::Retrying(refused())),
            restart,
            again("model step"),
            state(steps::FeedState::Live),
        ],
    ));
    let id = agent.clone();
    let failed: Change = Box::new(move |data| {
        data.apply_board(id, Err(refused()));
    });
    let id = agent.clone();
    let unchanged: Change = Box::new(move |data| {
        data.apply_board(id, Ok(board::Board::Unchanged));
    });
    all.push(("the board", vec![failed, unchanged, again("board read")]));
    let id = agent.clone();
    let failed: Change = Box::new(move |data| {
        data.apply_agent_details(id, Err((refused(), false)));
    });
    all.push((
        "the details",
        vec![failed, again("delegated work and timeline")],
    ));
    // The three sections of the context, each failing once.
    if let Some(of) = session {
        let failed: Change = Box::new(move |data| {
            use crate::shown::ShownBy;
            data.read_context_again(vec![of.clone()]);
            ShownBy::apply_key(&mut data.breakdowns, &of, |held| {
                held.apply(&of, Err(refused()))
            });
            ShownBy::apply_key(&mut data.metas, &of, |held| held.apply(&of, Err(refused())));
            ShownBy::apply_key(&mut data.summarizers, &of, |held| {
                held.apply(&of, Err(refused()))
            });
        });
        all.push((
            "the context",
            vec![
                failed,
                again("Magic Context breakdown"),
                again("Magic Context meta"),
            ],
        ));
    }
    let (runner_key, id) = (key.clone(), agent.clone());
    let down: Change = Box::new(move |data| {
        data.apply_context_sessions(&id, alfonso_core::wire::SnapshotEvent::Down(None));
    });
    let unknown: Change = Box::new(move |data| {
        data.apply_context_runner(runner_key, Err(()), None, Instant::now());
    });
    all.push((
        "the sessions",
        vec![down, unknown, again("same context sessions read")],
    ));
    // The chat's watch ends, and opens again with what is there already.
    if data.held_chat_list(&key).is_some() {
        let key = key.clone();
        let again: Change = Box::new(move |data| data.reconnect_chat_list(&key));
        all.push(("the chat", vec![again]));
    }
    all.push((
        "the permissions",
        vec![
            Box::new(|data| data.apply_permission_inventory(Err(refused()))),
            again("same permission inventory read"),
        ],
    ));
    if data.permissions.inventory.is_some() {
        all.push((
            "the permissions, unchanged",
            vec![Box::new(|data| {
                let held = crate::shown::Shown::quiet(&mut data.permissions).begin_read();
                data.apply_permission_inventory(Ok((
                    permissions::InventoryRead::Unchanged {
                        version: held.expect("a version held"),
                        catalog_incomplete: false,
                    },
                    Vec::new(),
                )));
            })],
        ));
    }
    all.push((
        "the artifacts",
        vec![
            again("artifact watch ended"),
            again("same artifact list read"),
            again("same reader content"),
            Box::new(|data| data.apply_review("rv_rehearsal".into(), Err(refused()))),
            again("same review reading"),
            Box::new(|data| {
                let failed = Err(Unread::Failed(refused()));
                data.apply_review_changes("rv_rehearsal".into(), failed, false)
            }),
            again("same review file list"),
        ],
    ));
    let asked = vec![(agent.clone(), "another".to_owned())];
    all.push((
        "the creatures",
        vec![
            Box::new(move |data| data.apply_genomes(asked, None)),
            again("same genome read"),
        ],
    ));
    all.push((
        "the computers",
        vec![
            again("computer inventory watch ended"),
            again("same account computers read"),
            again("same computer inventory read"),
        ],
    ));
    all
}

/// Where a page says by itself that a read failed, and stops saying it once
/// one answers: the permissions add a line under their last row, which moves
/// nothing.
const SAYS_WHY: &[(&str, &str)] = &[("Computers", "the permissions")];

/// Plays every source on `page`, after `setup` picked, opened and scrolled
/// what a person would.
fn play(page: &'static str, setup: impl FnOnce(&mut Runtime<App>)) -> Vec<String> {
    let (mut rt, _link) = inputs::live_page(page);
    let now = rt.state.model.now;
    rt.update(|s, _| {
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(now)));
    });
    for case in ANSWERS {
        if case.starts_with("Magic Context") && !shows_context(&rt) {
            continue;
        }
        let change = case_change(&rt, case, false);
        queue(&mut rt, change);
    }
    let live: Change =
        Box::new(|data| data.receive_step(steps::Event::State(steps::FeedState::Live)));
    queue(&mut rt, live);
    setup(&mut rt);
    let within = panes(&rt);
    let mut still = Still::of(&mut rt, page, &within);
    for (source, changes) in rereads(&rt) {
        for (step, change) in changes.into_iter().enumerate() {
            let what = format!("{source}, step {}", step + 1);
            if SAYS_WHY.contains(&(page, source)) {
                queue(&mut rt, change);
                still.rest_anew(&mut rt);
                continue;
            }
            still.during(&mut rt, &what, |rt| queue(rt, change));
        }
    }
    still.faults()
}

/// Puts the pointer and the keyboard in the first pane and scrolls every list
/// a little, so that a page that starts over is seen to.
fn touched(rt: &mut Runtime<App>) {
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| e.scroll_axes[1] && e.visible[3] > 0.)
        .filter_map(|e| e.key)
        .collect();
    for key in keys {
        rt.update(move |_, tx| tx.scroll_to_instant(key, 0., 60.));
        rt.frame(FRAME);
    }
    super::super::settle(rt, 4);
}

#[test]
fn a_busy_page_stays_still_while_its_data_is_read_again() {
    let mut faults = Vec::new();
    for page in [
        "Focus",
        busy_fleet::REARRANGED_FOCUS,
        "Transcripts",
        busy_fleet::EIGHT_CHATS,
        busy_fleet::FOUR_BOARDS,
        "Asks",
        "Artifacts",
        "Computers",
    ] {
        faults.extend(play(page, |_| {}));
        faults.extend(play(page, touched));
    }
    assert_still(faults);
}

/// A pane with nothing to list goes on saying so after one failed read, and
/// gives the reason once a second one in a row fails or none has answered for
/// half a minute.
#[test]
fn an_empty_pane_waits_out_one_failed_read() {
    type Fails = fn() -> Change;
    let cases: [(&str, &str, Fails); 2] = [
        (busy_fleet::FOUR_BOARDS, "the asks", || {
            Box::new(|data| data.apply_asks(snapshot::Update::Failed(refused())))
        }),
        ("Transcripts", "the model steps", || {
            let state = steps::FeedState::Retrying(refused());
            Box::new(move |data| data.receive_step(steps::Event::State(state)))
        }),
    ];
    let says_why = |rt: &Runtime<App>| {
        let reason = refused();
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(reason.as_str()))
    };
    for (page, source, fails) in cases {
        for again in [true, false] {
            let (mut rt, _link) = inputs::live_page(page);
            let asks = case_change(&rt, "same asks list", false);
            queue(&mut rt, asks);
            let live: Change =
                Box::new(|data| data.receive_step(steps::Event::State(steps::FeedState::Live)));
            queue(&mut rt, live);
            let within = panes(&rt);
            let mut still = Still::of(&mut rt, page, &within);
            still.during(&mut rt, source, |rt| queue(rt, fails()));
            assert_still(still.faults());
            assert!(!says_why(&rt), "{source} failed once");
            if again {
                queue(&mut rt, fails());
            } else {
                rt.frame(29.);
                super::super::settle(&mut rt, 2);
                assert!(!says_why(&rt), "{source}: half a minute isn't over");
                rt.frame(2.);
            }
            super::super::settle(&mut rt, 2);
            assert!(says_why(&rt), "{source} still fails, again: {again}");
        }
    }
}
