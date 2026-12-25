//! Where a turn Thalamus ran on its own opens: at its first call, in the
//! order the service made its calls, whose step names a message for the
//! run, else at the run's own earliest step; under the name of the
//! OpenCode store its Alfonso lives in on this computer; and the reader
//! staying with what it opened on. Every execution, call, step, chat and
//! id here is made up.

use alfonso_core::wire::analytics::computers::Computers;
use alfonso_core::wire::runs::Item;
use alfonso_core::wire::transcript::{Role, SentBy};

use super::*;

/// The turn's run, as the runner names it in its steps.
const TURN_RUN: &str = "run-turn";
/// The OpenCode session the turn ran in.
const TURN_SESSION: &str = "ses-turn";
/// The Alfonso the turn ran for.
const AGENT: &str = "alfonso-turn";

/// A detail reply for the turn, with its calls `calls` by step reference,
/// oldest first, and the place `locator` the service names for it.
fn turn_body_at(calls: &[&str], locator: Value, title: &str) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(PAID_FIRST).expect("a recorded detail");
    let result = &mut reply["result"];
    let call = result["items"][0].clone();
    result["items"] = calls
        .iter()
        .map(|step_ref| {
            let mut item = call.clone();
            item.as_object_mut().expect("a call").remove("segment_ref");
            item["step_ref"] = json!(step_ref);
            item
        })
        .collect();
    result.as_object_mut().expect("a reply").remove("next");
    let row = &mut result["row"];
    let computer = row["key"]["computer"].clone();
    row["key"] = json!({
        "computer": computer, "kind": "run",
        "id": {"runner": "thalamus", "turn_id": "turn-sample"},
    });
    row["transcript"] = locator;
    row["runners"] = json!([{"runner": "thalamus", "harness": "opencode"}]);
    row["alfonso"] = json!(AGENT);
    row["title"] = json!(title);
    serde_json::to_vec(&reply).expect("a detail reply")
}

fn turn_body(calls: &[&str]) -> Vec<u8> {
    turn_body_at(
        calls,
        thalamus(TURN_RUN, Some("opencode"), TURN_SESSION),
        "Sample turn",
    )
}

/// The turn as the detail reads it, with its calls.
fn turn(calls: &[&str]) -> (Execution, Vec<Item>) {
    let reply: Value = serde_json::from_slice(&turn_body(calls)).unwrap();
    let execution = serde_json::from_value(reply["result"]["row"].clone()).unwrap();
    let items = serde_json::from_value(reply["result"]["items"].clone()).unwrap();
    (execution, items)
}

/// A step of the turn's session, recorded under `program`.
fn turn_step(program: &str, step_ref: &str, run_id: Option<&str>, message: &str, at: u64) -> Value {
    let mut row = step(step_ref, (program, TURN_SESSION), run_id, Some(message), at);
    row["cursor"] = json!(format!("{program}-{step_ref}-{message}"));
    row
}

/// The turn's chat, read under `program`.
fn turn_chat(program: &str) -> Key {
    (program.to_owned(), TURN_SESSION.to_owned())
}

/// What a window holds for the turn: the feed `steps`, the calls `calls`
/// as current, and the turn's Alfonso living in `home`, read from another
/// computer when `away`.
fn turn_held<'a>(
    steps: &'a Steps,
    calls: &'a [Item],
    home: Option<(&str, &str, bool)>,
) -> offer::Held<'a, impl Fn(&Key) -> bool> {
    offer::Held {
        steps,
        calls,
        home: home.map(|(program, session, away)| ((program.into(), session.into()), away)),
        elsewhere: here,
    }
}

fn one(offer: Offer) -> Target {
    match offer {
        Offer::One(target) => target,
        other => panic!("one run to open, not {other:?}"),
    }
}

#[test]
fn a_turn_of_two_stored_calls_opens_at_the_first_in_its_alfonsos_store() {
    // OpenCode's stored rows name their message and no run.
    let steps = feed(&[
        turn_step("opencode", "call-b", None, "m7", AT),
        turn_step("opencode", "call-a", None, "m5", AT + 9),
    ]);
    let (execution, calls) = turn(&["call-a", "call-b"]);
    let held = turn_held(&steps, &calls, Some(("opencode2", TURN_SESSION, false)));
    let target = one(offer::offer(&execution, &held));
    assert_eq!(target.chat, turn_chat("opencode2"), "the store it lives in");
    assert_eq!(
        target.message, "m5",
        "the first call, not the earliest step"
    );
    assert_eq!(target.identity, RunIdentity::Billed(TURN_RUN.into()));
    assert_eq!(target.locator.host_harness.as_deref(), Some("opencode"));
    // Both calls and steps can come from billing; neither registers a chat.
    let held = turn_held(&steps, &calls, None);
    assert_eq!(
        offer::offer(&execution, &held),
        Offer::Nothing(offer::ELSEWHERE)
    );
    // Without the calls, no step names the run.
    let held = turn_held(&steps, &[], Some(("opencode2", TURN_SESSION, false)));
    assert_eq!(
        offer::offer(&execution, &held),
        Offer::Nothing(offer::NO_MESSAGE)
    );
}

#[test]
fn an_earlier_call_naming_only_its_message_comes_before_a_call_naming_the_run() {
    let (execution, calls) = turn(&["call-a", "call-b"]);
    let b = turn_step("opencode", "call-b", Some(TURN_RUN), "m7", AT);
    let a = turn_step("opencode", "call-a", None, "m5", AT + 9);
    let message = |rows: &[Value], calls: &[Item]| {
        let steps = feed(rows);
        one(offer::offer(
            &execution,
            &turn_held(&steps, calls, Some(("opencode", TURN_SESSION, false))),
        ))
        .message
    };
    assert_eq!(message(&[b.clone(), a.clone()], &calls), "m5");
    assert_eq!(message(&[a.clone(), b.clone()], &calls), "m5");
    assert_eq!(
        message(std::slice::from_ref(&b), &calls),
        "m7",
        "a not held yet"
    );
    assert_eq!(
        message(&[a, b], &[]),
        "m7",
        "no current calls: the run's own step"
    );
}

#[test]
fn a_step_whose_rows_disagree_opens_nothing_not_even_by_its_run() {
    let (execution, calls) = turn(&["call-b"]);
    for other in [
        turn_step("opencode2", "call-b", None, "m8", AT),
        turn_step("opencode2", "call-b", Some("run-other"), "m7", AT),
    ] {
        let steps = feed(&[
            turn_step("opencode", "call-b", Some(TURN_RUN), "m7", AT),
            other,
        ]);
        for calls in [&calls[..], &[][..]] {
            assert_eq!(
                offer::offer(
                    &execution,
                    &turn_held(&steps, calls, Some(("opencode", TURN_SESSION, false)))
                ),
                Offer::Nothing(offer::NO_MESSAGE)
            );
        }
    }
    // Rows that agree under both names are one step.
    let steps = feed(&[
        turn_step("opencode", "call-b", None, "m7", AT),
        turn_step("opencode2", "call-b", Some(TURN_RUN), "m7", AT),
    ]);
    let target = one(offer::offer(
        &execution,
        &turn_held(&steps, &calls, Some(("opencode", TURN_SESSION, false))),
    ));
    assert_eq!(target.message, "m7");
}

#[test]
fn only_an_exact_local_home_names_the_store_and_any_sign_of_another_computer_wins() {
    let steps = feed(&[turn_step("opencode", "call-a", Some(TURN_RUN), "m5", AT)]);
    let (execution, calls) = turn(&["call-a"]);
    let offer = |home| offer::offer(&execution, &turn_held(&steps, &calls, home));
    assert_eq!(
        one(offer(Some(("opencode", TURN_SESSION, false)))).chat,
        turn_chat("opencode")
    );
    // Neither a similar session nor a different program proves a binding.
    for home in [
        ("opencode2", "ses-turn-2", false),
        ("opencode2", "ses-tur", false),
        ("pi", TURN_SESSION, false),
        ("opencode-2", TURN_SESSION, false),
    ] {
        assert_eq!(
            offer(Some(home)),
            Offer::Nothing(offer::ELSEWHERE),
            "{home:?}"
        );
    }
    // The Alfonso lives in the very session on another computer.
    let away = turn_held(&steps, &calls, Some(("opencode2", TURN_SESSION, true)));
    assert_eq!(
        offer::offer(&execution, &away),
        Offer::Nothing(offer::ELSEWHERE),
        "the run's own step on this computer does not override it"
    );
    // A chat read from another computer under either name.
    for remote in ["opencode", "opencode2"] {
        let held = offer::Held {
            steps: &steps,
            calls: &calls,
            home: Some((turn_chat("opencode2"), false)),
            elsewhere: |chat: &Key| chat.0 == remote,
        };
        assert_eq!(
            offer::offer(&execution, &held),
            Offer::Nothing(offer::ELSEWHERE),
            "read elsewhere as {remote}"
        );
    }
}

#[test]
fn a_jobs_calls_belong_to_all_its_runs_and_never_name_where_one_starts() {
    let mut job: Value = serde_json::from_slice(PAID_FIRST).unwrap();
    let row = &mut job["result"]["row"];
    row["transcript"] = runs(&[thalamus(TURN_RUN, Some("opencode"), TURN_SESSION)]).unwrap();
    let job: Execution = serde_json::from_value(row.clone()).unwrap();
    let (_, calls) = turn(&["call-a"]);
    let steps = feed(&[turn_step("opencode", "call-a", None, "m5", AT)]);
    assert_eq!(
        offer::offer(
            &job,
            &turn_held(&steps, &calls, Some(("opencode", TURN_SESSION, false)))
        ),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    // Model Runner's runs are found by their run id alone, calls or not.
    let worker = execution(runs(&[model_runner(SECOND_RUN, SESSION)]));
    let steps = feed(&shared_session());
    let target = one(offer::offer(&worker, &turn_held(&steps, &calls, None)));
    assert_eq!(target.message, "m20");
    assert_eq!(target.chat, shared_chat());
}

#[test]
fn only_the_models_own_reply_is_where_a_run_starts() {
    let reply = offer::Opening::Reply;
    assert!(offer::opens_at(&message(5), reply));
    for role in [Role::User, Role::Tool, Role::Other("system".into())] {
        let mut wrong = message(5);
        wrong.role = role;
        assert!(!offer::opens_at(&wrong, reply));
    }
    let mut sent = message(5);
    sent.marks.sent_by = Some(SentBy {
        module: "a-module".into(),
    });
    assert!(!offer::opens_at(&sent, reply), "a module's message");
}

// The reader of the turn as a window shows it.

/// The Runs tab listing the turn with calls `calls`, its detail open and
/// answered, the step feed holding `rows`, and the turn's Alfonso living
/// in OpenCode 2's store of the turn's session.
fn turn_detail(rows: Vec<Value>, calls: &[&str]) -> Runtime<App> {
    let body = turn_body(calls);
    let mut rt = window_of(SIZE);
    let listed = body.clone();
    rt.update(move |s, _| {
        runs_scenes::recorded_runs(s, &[listed.as_slice()]);
        s.data.steps.apply(read(&rows));
        live_in(s, TURN_SESSION);
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    let key = detail_key(&body);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::edit(s, window, |runs| runs.select(key));
    });
    settle(&mut rt, 2);
    press(&mut rt, Pressed::Enter);
    answer_turn(&mut rt, &body);
    assert!(detail_open(&rt));
    rt
}

/// Answers the detail read due with `body`.
fn answer_turn(rt: &mut Runtime<App>, body: &[u8]) {
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    let (window, ticket, request) = taken.pop().expect("the detail is read");
    let reply = Detail::decode(body, &request.key, request.range);
    rt.update(move |s, _| runs_tab::answer_detail(s, window, ticket, reply));
    settle(rt, 3);
}

/// The turn's Alfonso lives in OpenCode 2's store of session `session` on
/// this computer.
fn live_in(s: &mut App, session: &str) {
    let home = json!({
        "agentId": AGENT, "activity": "idle",
        "residence": {"harness": "opencode2", "session": session, "state": "active"},
    });
    s.data
        .residences
        .rows
        .insert(AGENT.into(), serde_json::from_value(home).unwrap());
}

/// The feed records `rows` more.
fn record(rt: &mut Runtime<App>, rows: Vec<Value>) {
    rt.update(move |s, _| {
        s.data.steps.apply(read(&rows));
    });
    settle(rt, 3);
}

/// The turn's chat in OpenCode 2's store, held from its start: `m1` to
/// `m60`.
fn hold_turn_chat(rt: &mut Runtime<App>) {
    let held = page(1, 60, false);
    rt.update(move |s, _| {
        let key = turn_chat("opencode2");
        s.data.update_transcript(&key, |chat| {
            chat.apply_test(&key, Update::Readable(Readable::Ready));
            chat.apply_test(&key, Update::Page(held));
        });
    });
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
}

fn landed(rt: &Runtime<App>) -> Option<&str> {
    match &reader(rt)?.found {
        super::super::Found::At(row) => Some(row),
        _ => None,
    }
}

#[test]
fn a_press_drawn_for_a_previous_session_never_opens_the_replacement_chat() {
    let mut rt = turn_detail(
        vec![
            turn_step("opencode", "call-a", None, "m5", AT),
            step(
                "new-call",
                ("opencode", "other-session"),
                None,
                Some("m18"),
                AT + 1,
            ),
        ],
        &["call-a"],
    );
    let rect = rect_of(&rt, OPEN_KEY).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    let changed = turn_body_at(&["new-call"], replacement_chat(), "Corrected location");
    let list = runs_scenes::recorded_list(&[changed.as_slice()]);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
        let [(to, ticket, request)] = runs_tab::take_detail_reads(s).try_into().unwrap();
        let reply = Detail::decode(&changed, &request.key, request.range);
        runs_tab::answer_detail(s, to, ticket, reply);
    });
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        read_chats(&rt).is_empty(),
        "the old press read {:?}",
        read_chats(&rt)
    );
    assert!(detail_open(&rt));
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt)
        .expect("a fresh press opens the replacement")
        .target;
    assert_eq!(target.chat.1, "other-session");
    assert_eq!(target.message, "m18");
}

fn replacement_chat() -> Value {
    let mut next = thalamus(TURN_RUN, Some("opencode"), "other-session");
    next["chat"] = json!({"harness":"opencode", "session":"other-session"});
    next
}

/// Puts the pointer down on Open transcript and holds it there. Returns
/// where it is held.
fn hold_open(rt: &mut Runtime<App>) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, OPEN_KEY).expect("Open transcript is offered");
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    at
}

/// Another window chooses All computers and returns to This computer before
/// the first window can draw again. The execution and chat ids still match.
fn leave_and_return(s: &mut App) {
    let analytics = &mut s.data.analytics;
    let before = analytics.scope_visit();
    assert!(analytics.set_computers(Computers::All));
    assert!(analytics.set_computers(Computers::This));
    assert_eq!(analytics.scope_visit(), before + 2);
}

#[test]
fn transcript_visit_cannot_be_renewed_by_drawing_an_unrefreshed_detail() {
    let (mut rt, _) = worker_detail(shared_session());
    rt.update(|s, _| {
        let window = s.windows.first_id();
        let offer = |s: &App| {
            let execution = crate::dialog::run_detail::shown(s, window).unwrap();
            super::super::detail_offer(s, window, execution)
        };
        assert!(matches!(offer(s), Offer::Menu(_)));
        leave_and_return(s);
        assert_eq!(offer(s), Offer::Nothing(offer::ELSEWHERE));
    });
}

#[test]
fn transcript_visit_reconnect_retires_the_press_but_keeps_the_detail() {
    use crate::shown::{Change, ShownBy};

    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-a", None, "m5", AT)],
        &["call-a"],
    );
    let (x, y) = hold_open(&mut rt);
    rt.update(|s, _| {
        let window = s.windows.first_id();
        let analytics = &s.data.analytics;
        ShownBy::apply(&mut s.data.runs_tab, |held| {
            let listing = held.live.window(&window).unwrap().listing().unwrap();
            let range = listing.scope().query.range;
            let visit = listing.visit_number();
            let link = live::Link {
                connection: listing.scope().connection,
                epoch: 1,
            };
            held.live.sync_scoped(
                vec![(window, live::Sight::Shown(Ok(range)))],
                Some(link),
                analytics,
            );
            assert_eq!(
                held.live
                    .window(&window)
                    .unwrap()
                    .listing()
                    .unwrap()
                    .visit_number(),
                visit
            );
            Change::Keys(vec![window])
        });
    });
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "a held press survived a reconnect");
    assert!(read_chats(&rt).is_empty());
    assert!(detail_open(&rt));
    press_on(&mut rt, OPEN_KEY);
    assert_eq!(reader(&rt).unwrap().target.message, "m5");
    assert_eq!(read_chats(&rt), [turn_chat("opencode2")]);
}

#[test]
fn transcript_scope_change_during_a_press_cannot_open_a_previous_visit() {
    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-a", None, "m5", AT)],
        &["call-a"],
    );
    let (x, y) = hold_open(&mut rt);
    rt.update(|s, _| leave_and_return(s));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "the previous visit opened a reader");
    assert!(read_chats(&rt).is_empty());
}

#[test]
fn transcript_scope_change_retires_an_open_menu_choice() {
    let (mut rt, _) = worker_detail(shared_session());
    press_on(&mut rt, OPEN_KEY);
    let rect = labelled(&rt, "Run 2 · Model Runner").expect("a live menu choice");
    rt.update(|s, _| leave_and_return(s));
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "a stale menu choice opened a reader");
    assert!(read_chats(&rt).is_empty());
}

#[test]
fn transcript_scope_change_retires_read_demand_before_the_next_poll() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    assert_eq!(read_chats(&rt), [shared_chat()]);
    rt.update(|s, _| {
        assert!(s.data.analytics.set_computers(Computers::All));
        assert!(super::super::shown_chat(s, FIRST).is_none());
        assert!(s.data.analytics.set_computers(Computers::This));
        assert!(super::super::shown_chat(s, FIRST).is_none());
    });
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none());
    assert!(read_chats(&rt).is_empty());
}

/// The key of the element Open transcript is drawn in, which says what
/// the button stands for.
fn open_drawn_as(rt: &Runtime<App>) -> Option<String> {
    let prefix = format!("{OPEN_KEY}-for-");
    live_elements(rt)
        .into_iter()
        .filter_map(|element| element.key)
        .find(|key| key.starts_with(&prefix))
}

/// The detail open in the first window moves to `body`, before any frame:
/// the list holding `listed` says the row changed, and the detail's first
/// page, read again, answers with `body`.
fn change_detail(rt: &mut Runtime<App>, body: Vec<u8>, listed: Vec<Vec<u8>>) {
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        let rows: Vec<&[u8]> = listed.iter().map(Vec::as_slice).collect();
        runs_tab::notice_with_page(s, window, &runs_scenes::recorded_list(&rows));
        let [(to, ticket, request)] = runs_tab::take_detail_reads(s).try_into().unwrap();
        let reply = Detail::decode(&body, &request.key, request.range);
        runs_tab::answer_detail(s, to, ticket, reply);
    });
}

#[test]
fn a_pointer_held_through_a_redraw_for_the_moved_chat_opens_nothing() {
    let mut rt = turn_detail(
        vec![
            turn_step("opencode", "call-a", None, "m5", AT),
            step(
                "new-call",
                ("opencode", "other-session"),
                None,
                Some("m18"),
                AT + 1,
            ),
        ],
        &["call-a"],
    );
    let before = open_drawn_as(&rt).expect("the button's element");
    let at = hold_open(&mut rt);
    let moved = turn_body_at(&["new-call"], replacement_chat(), "Corrected location");
    change_detail(&mut rt, moved.clone(), vec![moved]);
    // The window draws the button again, for the moved run, under the
    // pointer still held.
    settle(&mut rt, 3);
    let after = open_drawn_as(&rt).expect("the button is drawn again");
    assert_eq!(
        rect_of(&rt, OPEN_KEY).map(|[x, y, w, h]| (x + w / 2., y + h / 2.)),
        Some(at),
        "the button is still under the pointer"
    );
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(
        reader(&rt).is_none(),
        "the held press opened the moved chat"
    );
    assert!(read_chats(&rt).is_empty(), "{:?}", read_chats(&rt));
    assert!(detail_open(&rt));
    assert_ne!(after, before, "the button stood for another chat");
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt).expect("a fresh press opens it").target;
    assert_eq!(
        target.chat,
        ("opencode".to_owned(), "other-session".to_owned())
    );
    assert_eq!(target.message, "m18");
}

#[test]
fn a_pointer_held_through_a_redraw_that_finds_an_earlier_first_call_opens_the_run_there() {
    // Only the second call's step is recorded when the pointer goes down.
    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-b", Some(TURN_RUN), "m7", AT)],
        &["call-a", "call-b"],
    );
    let before = open_drawn_as(&rt);
    let at = hold_open(&mut rt);
    record(
        &mut rt,
        vec![turn_step("opencode", "call-a", None, "m5", AT + 9)],
    );
    assert_eq!(open_drawn_as(&rt), before, "the same run in the same chat");
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    let opened = reader(&rt).expect("the held press opens the run");
    assert_eq!(opened.target.message, "m5", "at its first call now");
    assert_eq!(opened.target.chat, turn_chat("opencode2"));
}

/// The recorded worker's detail with `locators` as its runs, under `title`
/// so the list sees its row change.
fn worker_with(locators: &[Value], title: &str) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(PAID_FIRST).unwrap();
    reply["result"]["row"]["transcript"] = runs(locators).unwrap();
    reply["result"]["row"]["title"] = json!(title);
    serde_json::to_vec(&reply).unwrap()
}

#[test]
fn a_pointer_held_while_one_run_and_the_menu_trade_places_opens_neither() {
    for redraw in [false, true] {
        // The menu of the worker's two runs becomes its second run alone.
        let (mut rt, _) = worker_detail(shared_session());
        let at = hold_open(&mut rt);
        let one = worker_with(&[model_runner(SECOND_RUN, SESSION)], "One run");
        change_detail(&mut rt, one.clone(), vec![one, MASON_RANGE.to_vec()]);
        if redraw {
            settle(&mut rt, 3);
        }
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 3);
        assert!(reader(&rt).is_none(), "menu to one run, redrawn: {redraw}");
        assert!(rt.state.windows.get(FIRST).menu.is_none());
        assert!(read_chats(&rt).is_empty());

        // The one run becomes the menu of both again.
        let at = hold_open(&mut rt);
        let both = worker_with(
            &[
                model_runner(FIRST_RUN, SESSION),
                model_runner(SECOND_RUN, SESSION),
            ],
            "Both runs",
        );
        change_detail(&mut rt, both.clone(), vec![both, MASON_RANGE.to_vec()]);
        if redraw {
            settle(&mut rt, 3);
        }
        rt.pointer_up(at.0, at.1);
        settle(&mut rt, 3);
        assert!(reader(&rt).is_none(), "one run to menu, redrawn: {redraw}");
        assert!(rt.state.windows.get(FIRST).menu.is_none(), "nor the menu");
        assert!(read_chats(&rt).is_empty());

        // A fresh press opens the menu of both.
        press_on(&mut rt, OPEN_KEY);
        assert!(rt.state.windows.get(FIRST).menu.is_some());
    }
}

#[test]
fn a_turn_finds_its_first_call_anew_until_it_lands_and_stays_there() {
    // The detail holds both calls; the feed has only the second's step,
    // which names the run.
    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-b", Some(TURN_RUN), "m7", AT)],
        &["call-a", "call-b"],
    );
    // The first call's step arrives between press and release: the release
    // opens the run where it starts now.
    let rect = rect_of(&rt, OPEN_KEY).expect("Open transcript is offered");
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        s.data
            .steps
            .apply(read(&[turn_step("opencode", "call-a", None, "m5", AT + 9)]));
    });
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    let opened = reader(&rt).expect("the reader opened");
    assert_eq!(opened.target.message, "m5");
    assert_eq!(opened.target.chat, turn_chat("opencode2"));
    assert_eq!(read_chats(&rt), [turn_chat("opencode2")]);
    assert!(shows(&rt, offer::FINDING));

    // Before the chat answers, the first call's step turns out to disagree
    // with itself: the run starts at the second call now, and only it is
    // looked for.
    record(
        &mut rt,
        vec![turn_step("opencode2", "call-a", None, "m6", AT + 9)],
    );
    assert_eq!(reader(&rt).unwrap().target.message, "m7");
    assert!(shows(&rt, offer::FINDING), "nothing of the chat shows yet");
    hold_turn_chat(&mut rt);
    let row = landed(&rt).expect("the reader landed").to_owned();
    assert!(in_sight(&rt, &words(7)));

    // Once landed, a step that would name the first call again moves
    // nothing.
    record(
        &mut rt,
        vec![turn_step("opencode2", "call-a", None, "m5", AT + 9)],
    );
    assert_eq!(reader(&rt).unwrap().target.message, "m7");
    assert_eq!(landed(&rt), Some(row.as_str()));
    assert_eq!(read_chats(&rt), [turn_chat("opencode2")]);
}

#[test]
fn calls_read_again_name_nothing_so_the_runs_own_step_or_nothing_decides() {
    for (rows, words) in [
        (
            vec![
                turn_step("opencode", "call-a", None, "m5", AT + 9),
                turn_step("opencode", "call-b", Some(TURN_RUN), "m7", AT),
            ],
            offer::FINDING,
        ),
        (
            vec![turn_step("opencode", "call-a", None, "m5", AT + 9)],
            offer::NO_MESSAGE,
        ),
    ] {
        let mut rt = turn_detail(rows, &["call-a", "call-b"]);
        press_on(&mut rt, OPEN_KEY);
        assert_eq!(reader(&rt).expect("the reader").target.message, "m5");
        // The turn's row changes in the list: its calls are read again,
        // and until they answer they name nothing.
        let renamed = turn_body_at(
            &["call-a", "call-b"],
            thalamus(TURN_RUN, Some("opencode"), TURN_SESSION),
            "Sample turn, renamed",
        );
        let changed = runs_scenes::recorded_list(&[renamed.as_slice()]);
        rt.update(move |s, _| {
            let window = s.windows.first_id();
            runs_tab::notice_with_page(s, window, &changed);
        });
        settle(&mut rt, 3);
        let opened = reader(&rt).expect("the reader stays");
        assert!(shows(&rt, words), "{words}");
        if words == offer::FINDING {
            assert_eq!(opened.target.message, "m7", "the run's own step");
        } else {
            assert!(!in_sight(&rt, &super::words(5)));
        }
    }
}

#[test]
fn a_run_whose_message_the_person_or_the_system_wrote_says_its_message_isnt_available() {
    for role in ["user", "system"] {
        let mut rt = turn_detail(
            vec![turn_step("opencode", "call-a", None, "m5", AT)],
            &["call-a"],
        );
        // The chat is held before the reader opens, as a chat already read
        // for another reason is. A message the person wrote is shown only
        // once the app has read the record of what prompted the Alfonso's
        // turn, which nothing in this test reads, so it is put in place
        // directly.
        let mut held = page(1, 60, false);
        held.messages[4] = serde_json::from_value(json!({
            "messageId": "m5", "ordinal": 5, "role": role,
            "parts": [{"type": "text", "text": words(5)}],
        }))
        .expect("a message the model didn't write");
        rt.update(move |s, _| {
            let key = turn_chat("opencode2");
            s.data.transcripts.acquire(&key, false);
            s.data.transcripts.apply_update(&key, 0, Update::Page(held));
        });
        settle(&mut rt, 2);
        press_on(&mut rt, OPEN_KEY);
        settle(&mut rt, 4);
        assert!(
            rt.state
                .data
                .transcripts
                .of(&turn_chat("opencode2"))
                .is_some_and(|chat| chat.messages.iter().any(|m| m.message_id == "m5")),
            "the {role} message is held"
        );
        assert!(shows(&rt, offer::NO_MESSAGE), "{role}");
        assert!(landed(&rt).is_none());
        assert!(!in_sight(&rt, &words(6)), "no reply near it stands in");
    }
}

#[test]
fn a_changed_home_closes_the_landed_reader_also_under_a_step_and_reads_nothing_for_it() {
    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-a", None, "m5", AT)],
        &["call-a"],
    );
    press_on(&mut rt, OPEN_KEY);
    hold_turn_chat(&mut rt);
    assert!(landed(&rt).is_some());
    // A step of the chat opens over the reader.
    rt.update(|s, _| {
        let window = s.windows.first_id();
        crate::dialog::step::stage(
            s,
            window,
            super::super::PANE,
            turn_chat("opencode2"),
            "m5".into(),
            "OpenCode".into(),
        );
    });
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.get(FIRST).dialog,
        Some(Dialog::Step(_))
    ));
    // The step feed changes: the reader under the step stays.
    record(
        &mut rt,
        vec![turn_step(
            "opencode",
            "call-z",
            Some(TURN_RUN),
            "m1",
            AT - 9,
        )],
    );
    assert_eq!(rt.state.windows.get(FIRST).covered_dialogs.len(), 2);

    // The Alfonso moves to another session: the run's chat is no longer
    // read under OpenCode 2's name here.
    rt.update(|s, _| live_in(s, "ses-elsewhere"));
    settle(&mut rt, 3);
    assert!(detail_open(&rt), "the detail stays, on top");
    assert!(rt.state.windows.get(FIRST).covered_dialogs.is_empty());
    assert!(
        read_chats(&rt).is_empty(),
        "nothing is read for the old chat"
    );
    assert!(rect_of(&rt, OPEN_KEY).is_none());
    assert_eq!(
        focused(&rt).as_deref(),
        Some(crate::dialog::run_detail::TITLE_KEY)
    );
    assert!(
        !rt.state.can_go(FIRST, true),
        "history goes forward to no reader"
    );
}

#[test]
fn a_changed_place_of_the_run_closes_the_landed_reader_and_keeps_the_detail() {
    let mut rt = turn_detail(
        vec![turn_step("opencode", "call-a", None, "m5", AT)],
        &["call-a"],
    );
    press_on(&mut rt, OPEN_KEY);
    hold_turn_chat(&mut rt);
    assert!(landed(&rt).is_some());
    // The service names another session for the same execution's run.
    let moved = turn_body_at(
        &["call-a"],
        thalamus(TURN_RUN, Some("opencode"), "ses-turn-moved"),
        "Sample turn, moved",
    );
    let changed = runs_scenes::recorded_list(&[moved.as_slice()]);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &changed);
    });
    settle(&mut rt, 3);
    assert!(landed(&rt).is_some(), "until the detail reads the change");
    answer_turn(&mut rt, &moved);
    assert!(reader(&rt).is_none(), "the reader closed");
    assert!(detail_open(&rt));
    assert!(read_chats(&rt).is_empty());
}
