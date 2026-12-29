//! An Alfonso that moves between computers: nothing read through the
//! computer it left stays on screen or in any store.

use std::time::Duration;

use alfonso_chat::list::shared::View;

use super::*;

/// What the window holds of `agent` that only the paired computer whose
/// home session is `home` gave. The chat's list isn't among it: it stays held
/// beside the chats shown lately, so that a chat whose session goes on elsewhere
/// is there at once, and is neither drawn nor followed. With `by_agent`, also what is kept by the
/// Alfonso's id, which a second paired computer gives as well.
fn held_from_paired(
    rt: &Runtime<App>,
    agent: &str,
    home: &Key,
    by_agent: bool,
) -> Vec<&'static str> {
    let data = &rt.state.data;
    [
        (
            "board",
            by_agent && data.boards.by_agent.contains_key(agent),
        ),
        (
            "details",
            by_agent && data.details.by_agent.contains_key(agent),
        ),
        (
            "breakdown",
            data.breakdowns
                .sessions()
                .any(|session| session.session == home.1),
        ),
        (
            "meta",
            data.metas
                .sessions()
                .any(|session| session.session == home.1),
        ),
        ("runner", data.runners.holds(home)),
        ("sessions", data.sessions_of_agent(agent).contains(home)),
    ]
    .into_iter()
    .filter_map(|(store, held)| held.then_some(store))
    .collect()
}

/// The lists a paired computer is read for whoever it holds: the asks and
/// approval cards waiting on the person there, and its artifacts and
/// reviews. They stay with the computer while it is paired, so a refused one
/// may open again at any time and says nothing about an Alfonso that moved
/// away.
const COMPUTER_LISTS: [&str; 8] = [
    "ask.list_pending_for_user",
    "ask.watch_pending_for_user",
    "consent.list_pending",
    "consent.watch_pending",
    "artifact.list_for_user",
    "artifact.list_for_user_watch",
    "review.list_for_user",
    "review.list_for_user_watch",
];

/// How many calls `computer` was asked that aren't its own lists.
fn asked_of_alfonsos(computer: &Recorder) -> usize {
    computer
        .asked()
        .iter()
        .filter(|asked| !COMPUTER_LISTS.contains(&asked.method.as_str()))
        .count()
}

#[test]
fn moving_here_then_to_another_computer_leaves_nothing_of_the_first() {
    let mut w = window();
    let agent = w.agent.clone();
    let workshop = computer(&[&agent]);
    let shed = super::computer_with_home(&[&agent], "shed");
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (WORKSHOP_BOX, "Workshop"));
    w.until("the workshop's reads", |rt| read_from_paired(rt, &agent));
    assert!(workshop.watching() > 0);
    let home = remote_home(&agent);

    // Back on this computer, which answers nothing.
    w.hold_here(&agent);
    w.until("the Fonso read from this computer", |rt| {
        rt.state.data.away(&agent).is_none()
    });
    w.idle();
    assert_eq!(
        held_from_paired(&w.rt, &agent, &home, true),
        Vec::<&str>::new()
    );
    assert!(
        !drawn(&w.rt, REMOTE_WORDS),
        "the workshop's chat is still drawn"
    );
    assert_eq!(
        workshop.watching(),
        0,
        "a watch on the workshop stayed open"
    );
    let asked_of_workshop = asked_of_alfonsos(&workshop);

    // Then on a second paired computer.
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    let shed_home = super::home_on(&agent, "shed");
    w.until("the shed's reads", |rt| {
        rt.state
            .data
            .held_chat_list(&shed_home)
            .is_some_and(|list| !list.held().runs(View::Full).is_empty())
    });
    w.idle();
    assert_eq!(
        held_from_paired(&w.rt, &agent, &home, false),
        Vec::<&str>::new()
    );
    assert_eq!(asked_of_alfonsos(&workshop), asked_of_workshop);
    assert_eq!(workshop.watching(), 0);
}

#[test]
fn an_answer_that_lands_after_the_rebinding_is_dropped() {
    let mut w = window();
    let agent = w.agent.clone();
    let workshop = computer(&[&agent]);
    workshop.hold();
    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the board asked of the workshop", |_| {
        workshop
            .asked()
            .iter()
            .any(|asked| asked.method == "board.state")
    });
    // The workshop answers; the answers wait for the window, which takes
    // them at its next frame.
    workshop.answer();
    let deadline = Instant::now() + Duration::from_secs(10);
    while workshop.answered("board.state") == 0 {
        assert!(Instant::now() < deadline, "the board was never answered");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(200));
    // Before the window takes them, the Alfonso moves here: the same order
    // as an answer queued while the window decides again.
    w.rt.update({
        let agent = agent.clone();
        move |s, _| {
            s.data.places.by_agent.remove(&agent);
            crate::shown::Shown::quiet(&mut s.live)
                .as_mut()
                .unwrap()
                .rebind(&mut s.data);
        }
    });
    w.idle();
    assert_eq!(w.rt.state.data.away(&agent), None);
    assert!(
        !w.rt.state.data.boards.by_agent.contains_key(&agent),
        "the workshop's board was kept after the Fonso moved"
    );
    assert!(!w.rt.state.data.details.by_agent.contains_key(&agent));
}

/// How many reads of one whole message `computer` was asked for.
fn asked_whole(computer: &Recorder) -> usize {
    computer
        .asked()
        .iter()
        .filter(|asked| {
            asked.method == "session.transcript_page" && !asked.params["messageOrdinal"].is_null()
        })
        .count()
}

/// A step stays open while the link to its computer is replaced under the
/// read of its whole call: the read goes again, once, over the new link.
#[test]
fn an_open_step_is_read_again_over_the_link_that_replaced_its_own() {
    let mut w = window();
    let agent = w.agent.clone();
    let first = computer(&[&agent]);
    let on = (WORKSHOP_BOX, "Workshop");
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&first))], on);
    w.until("the workshop's reads", |rt| read_from_paired(rt, &agent));
    let home = remote_home(&agent);
    first.hold_replies("session.transcript_page");
    let key = home.clone();
    w.rt.update(move |s, tx| {
        crate::dialog::step::open(s, 1, key, "m1".into(), "Step".into(), tx);
    });
    w.until("the whole call asked for", |_| asked_whole(&first) == 1);
    let reading = |rt: &Runtime<App>| {
        matches!(
            rt.state.data.exact_steps.of(&home, "m1"),
            Some(alfonso_core::step_log::ExactRead::Reading)
        )
    };
    assert!(reading(&w.rt));

    let asked_for_chats = |w: &Paired| -> usize {
        let here = w.asked_here_about(&agent);
        let chats = ["session.transcript_page", "session.chat_watch"];
        here.iter()
            .filter(|read| chats.contains(&read.as_str()))
            .count()
    };
    let before = asked_for_chats(&w);
    let second = computer(&[&agent]);
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&second))], on);
    w.until("the whole call over the new link", |rt| {
        rt.state.data.exact_steps.of(&home, "m1").is_some() && !reading(rt)
    });
    w.idle();
    assert_eq!((asked_whole(&first), asked_whole(&second)), (1, 1));
    // This computer doesn't have the chat. Asked for it, it would say that there
    // is none.
    assert_eq!(asked_for_chats(&w), before, "the chat was read here");
}

/// The dialog of a closed ask, open while the link to its computer is
/// replaced under the read of the rest of it.
#[test]
fn an_open_closed_ask_is_read_again_over_the_link_that_replaced_its_own() {
    let mut w = window();
    let agent = w.agent.clone();
    let reply = json_of(include_str!(
        "../../../fixtures/ask-closed-v1/dismissed-with-note.json"
    ))["reply"]
        .clone();
    let id = reply["result"]["requestID"]
        .as_str()
        .expect("the ask's id")
        .to_owned();
    let (first, second) = (computer(&[&agent]), computer(&[&agent]));
    for computer in [&first, &second] {
        computer.reply("ask.get", bytes(&reply));
    }
    first.hold_replies("ask.get");
    let on = (WORKSHOP_BOX, "Workshop");
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&first))], on);
    w.until("the workshop's reads", |rt| read_from_paired(rt, &agent));
    let row = alfonso_core::model::ClosedAsk {
        id: id.clone(),
        question: "Which one?".into(),
        outcome: "dismissed".into(),
        answer: None,
        closed_at: w.rt.state.model.now,
        ..alfonso_core::model::ClosedAsk::default()
    };
    let owner = agent.clone();
    w.rt.update(move |s, _| {
        let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
        crate::panes::ask_dialog::open_closed(s, by, &owner, &row);
    });
    let asked = |computer: &Recorder| {
        let asked = computer.asked();
        asked
            .iter()
            .filter(|asked| asked.method == "ask.get")
            .count()
    };
    w.until("the ask asked for", |_| asked(&first) == 1);
    w.idle();
    let landed = |s: &App| crate::panes::ask_dialog::landed_read(s, crate::state::FIRST).is_some();
    assert!(!landed(&w.rt.state));

    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&second))], on);
    w.until("the ask read over the new link", |rt| {
        crate::panes::ask_dialog::landed_read(&rt.state, crate::state::FIRST)
            .is_some_and(|answer| answer.is_ok())
    });
    w.idle();
    assert_eq!((asked(&first), asked(&second)), (1, 1));
}
