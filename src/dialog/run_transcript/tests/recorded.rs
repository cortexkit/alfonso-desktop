//! Where Spending Tracker's recorded runs with exact chat and message
//! references open: in the chat the service recorded, at the entry the run
//! opened with, else its first reply, else the first reply one of its
//! calls stored; each member of a job by its own references alone; older
//! runs by the step feed as before; and nothing at all where a reference
//! can't be read or contradicts the run's place. The recordings and every
//! step, chat and id added here are made up.

use alfonso_core::wire::runs::Item;
use alfonso_core::wire::transcript::Role;

use super::*;
use offer::Opening;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/usage-runs-v2.4/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

const OPENCODE2: &[u8] = recording!("detail-opencode2");
const SUMMARY_CHAT: &[u8] = recording!("detail-opencode2-summary-chat");
const PI: &[u8] = recording!("detail-pi");
const CLAUDE_CODE: &[u8] = recording!("detail-claude-code");
const HEAD: &[u8] = recording!("detail-model-runner-head");
const SUMMARY: &[u8] = recording!("detail-model-runner-summary");
const LONG_SESSION: &[u8] = recording!("detail-model-runner-long-session");
const RUNNER_OLD: &[u8] = recording!("detail-model-runner-old");
const OLD_FILE: &[u8] = recording!("detail-opencode2-old-file");
const PAYER_ONLY: &[u8] = recording!("detail-thalamus-payer-only");
const JOB: &[u8] = recording!("detail-job");

/// The OpenCode 2 recording's chat and its two messages.
const OC_SESSION: &str = "ses_000000000000000000000001";
const OC_START: &str = "msg_000000000000000000000001";
const OC_REPLY: &str = "msg_000000000000000000000002";

/// The recording `body` with `change` made to it.
fn edited(body: &[u8], change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(body).expect("a recorded detail");
    change(&mut reply);
    serde_json::to_vec(&reply).expect("a detail reply")
}

/// The run of a recording with one run, as `change` leaves it.
fn run_edited(body: &[u8], change: impl FnOnce(&mut Value)) -> Vec<u8> {
    edited(body, |reply| {
        change(&mut reply["result"]["row"]["transcript"])
    })
}

/// The execution and calls the detail `body` holds, as the detail reads
/// them for its own key.
fn detail_of(body: &[u8]) -> (Execution, Vec<Item>) {
    let detail = Detail::decode(body, &detail_key(body), None).expect("a readable detail");
    (detail.row, detail.items)
}

fn chat(program: &str, session: &str) -> Key {
    (program.to_owned(), session.to_owned())
}

/// What a window holds: the feed `steps`, the calls `calls` as current,
/// and the execution's Alfonso living in `home`, read from another
/// computer when `away`.
fn holding<'a>(
    steps: &'a Steps,
    calls: &'a [Item],
    home: Option<(&str, &str, bool)>,
) -> offer::Held<'a, impl Fn(&Key) -> bool> {
    offer::Held {
        steps,
        calls,
        home: home.map(|(program, session, away)| (chat(program, session), away)),
        elsewhere: here,
    }
}

/// What the detail of `body` offers with the feed `steps` and its own
/// calls, with no Alfonso known here.
fn offered(body: &[u8], steps: &Steps) -> Offer {
    let (execution, calls) = detail_of(body);
    offer::offer(&execution, &holding(steps, &calls, None))
}

fn one(offer: Offer) -> Target {
    match offer {
        Offer::One(target) => target,
        other => panic!("one run to open, not {other:?}"),
    }
}

fn opens(target: &Target) -> (Key, &str, Opening) {
    (target.chat.clone(), target.message.as_str(), target.opening)
}

#[test]
fn each_recorded_run_opens_in_its_stored_chat_at_its_start_with_no_steps_at_all() {
    let empty = feed(&[]);
    let long: Value = serde_json::from_slice(LONG_SESSION).unwrap();
    let long = long["result"]["row"]["transcript"]["chat"]["session"]
        .as_str()
        .expect("the recorded long session")
        .to_owned();
    for (body, in_chat, message, opening, name) in [
        (
            OPENCODE2,
            chat("opencode2", OC_SESSION),
            OC_START,
            Opening::Start,
            "OpenCode",
        ),
        (
            PI,
            chat("pi", "sample-pi-chat"),
            "fc101001",
            Opening::Start,
            "Pi",
        ),
        (
            CLAUDE_CODE,
            chat("claude-code", "dddddddd-dddd-4ddd-8ddd-dddddddddddd"),
            "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
            Opening::Start,
            "Claude Code",
        ),
        // Not the session the run's header names.
        (
            HEAD,
            chat("broca", "sample-head-chat"),
            "mid_000000000000000000000001",
            Opening::Start,
            "Model Runner",
        ),
        // The user's start entry, not the summary's system entry.
        (
            SUMMARY,
            chat("broca", "sample-summary-chat"),
            "mid_000000000000000000000011",
            Opening::Start,
            "Model Runner",
        ),
        (
            LONG_SESSION,
            chat("broca", &long),
            "mid_000000000000000000000021",
            Opening::Start,
            "Model Runner",
        ),
        (
            recording!("detail-model-runner-start-only"),
            chat("broca", "sample-start-only-chat"),
            "mid_000000000000000000000030",
            Opening::Start,
            "Model Runner",
        ),
        (
            recording!("detail-model-runner-first-row-no-reply"),
            chat("broca", "sample-retried-chat"),
            "mid_000000000000000000000040",
            Opening::Start,
            "Model Runner",
        ),
    ] {
        let target = one(offered(body, &empty));
        assert_eq!(opens(&target), (in_chat, message, opening), "{name}");
        assert_eq!(target.name, name);
        assert_eq!(target.execution, detail_key(body));
    }
    assert!(long.len() > 300, "the whole long session");
}

#[test]
fn summary_opens_only_the_named_chat_not_the_billing_session() {
    let expected = chat(
        "opencode2",
        "ses_000000000000000000000010:mc-summary:12-48:dec_sample:turn-one",
    );
    let mut rt = recorded_detail(SUMMARY_CHAT);
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt).expect("the summary opens").target;
    assert_eq!(
        target.locator.host_session.as_deref(),
        Some("ses_000000000000000000000011")
    );
    assert_eq!(
        opens(target),
        (
            expected.clone(),
            "msg_000000000000000000000010",
            Opening::Start
        )
    );
    assert_eq!(read_chats(&rt), std::slice::from_ref(&expected));

    let (execution, calls) = detail_of(SUMMARY_CHAT);
    let held = offer::Held {
        steps: &feed(&[]),
        calls: &calls,
        home: None,
        elsewhere: |key: &Key| key == &expected,
    };
    assert_eq!(
        offer::offer(&execution, &held),
        Offer::Nothing(offer::ELSEWHERE)
    );
}

#[test]
fn a_failed_turn_with_a_chat_needs_a_message_but_not_a_reply() {
    let empty = feed(&[]);
    assert_eq!(
        offered(recording!("detail-thalamus-failed-no-mids"), &empty),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    let start = one(offered(
        recording!("detail-thalamus-failed-start-only"),
        &empty,
    ));
    assert_eq!(
        opens(&start),
        (
            chat("opencode2", "ses_000000000000000000000021"),
            "msg_000000000000000000000021",
            Opening::Start
        )
    );
    let retried = run_edited(
        recording!("detail-model-runner-first-row-no-reply"),
        |run| {
            run.as_object_mut().unwrap().remove("start_mid");
        },
    );
    let reply = one(offered(&retried, &empty));
    assert_eq!(
        opens(&reply),
        (
            chat("broca", "sample-retried-chat"),
            "mid_000000000000000000000041",
            Opening::Reply
        )
    );
}

#[test]
fn unbilled_turns_in_a_job_use_their_own_message_and_never_a_billing_step() {
    let failed: Value =
        serde_json::from_slice(recording!("detail-thalamus-failed-start-only")).unwrap();
    let first = failed["result"]["row"]["transcript"].clone();
    let mut second = first.clone();
    second["start_mid"] = json!("other-start");
    let mut missing = first.clone();
    missing.as_object_mut().unwrap().remove("start_mid");
    let job = edited(JOB, |body| {
        body["result"]["row"]["transcript"]["runs"] = json!([first, second, missing]);
    });
    let menu = entries(offered(&job, &feed(&[])));
    assert_eq!(menu.len(), 3);
    let a = menu[0].run.as_ref().unwrap();
    let b = menu[1].run.as_ref().unwrap();
    assert_eq!(a.chat, b.chat);
    assert_eq!(
        a.identity,
        RunIdentity::Start("msg_000000000000000000000021".into())
    );
    assert_eq!(b.identity, RunIdentity::Start("other-start".into()));
    assert!(!a.same_run(b));
    assert_eq!(menu[2].run, Err(Unavailable::NoMessage));
    for bad in [Value::Null, json!(" "), json!(42)] {
        let body = run_edited(OPENCODE2, |run| run["run_id"] = bad);
        assert_eq!(offered(&body, &feed(&[])), Offer::Nothing(offer::ELSEWHERE));
    }
}

#[test]
fn the_billing_session_and_a_reply_alone_do_not_prove_an_old_chat_binding() {
    let empty = feed(&[]);
    let (execution, calls) = detail_of(OLD_FILE);
    assert_eq!(offered(OLD_FILE, &empty), Offer::Nothing(offer::ELSEWHERE));
    let home = holding(&empty, &calls, Some(("opencode", "ses_old_chat", false)));
    let target = one(offer::offer(&execution, &home));
    assert_eq!(
        opens(&target),
        (
            chat("opencode", "ses_old_chat"),
            "msg_000000000000000000000004",
            Opening::Reply
        )
    );
}

#[test]
fn a_first_reply_stands_in_only_where_no_start_is_recorded() {
    let empty = feed(&[]);
    // The retried step's calls come in another order than its steps: the
    // recorded first reply decides, not the earliest call's reply.
    let no_start = run_edited(HEAD, |run| {
        run.as_object_mut().unwrap().remove("start_mid");
    });
    let target = one(offered(&no_start, &empty));
    assert_eq!(
        opens(&target),
        (
            chat("broca", "sample-head-chat"),
            "mid_000000000000000000000002",
            Opening::Reply
        )
    );
    let no_start = run_edited(CLAUDE_CODE, |run| {
        run.as_object_mut().unwrap().remove("start_mid");
    });
    assert_eq!(
        one(offered(&no_start, &empty)).message,
        "msg_01SyntheticReply00000001"
    );
}

#[test]
fn a_model_runner_run_without_references_keeps_the_exact_step_join_or_stays_unavailable() {
    let head = chat("broca", "sample-head-chat");
    let bare = run_edited(HEAD, |run| {
        let run = run.as_object_mut().unwrap();
        run.remove("start_mid");
        run.remove("first_reply_mid");
    });
    // The calls' stored replies never say where a Model Runner run starts.
    assert_eq!(
        offered(&bare, &feed(&[])),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    let steps = feed(&[
        step(
            "s-1",
            (head.0.as_str(), head.1.as_str()),
            Some("run_000000000000000000000001"),
            Some("from-the-feed"),
            AT,
        ),
        // Another run's step in the same chat, and the run's step in the
        // header's session, never count.
        step(
            "s-0",
            (head.0.as_str(), head.1.as_str()),
            Some("run-other"),
            Some("other"),
            AT - 9,
        ),
        step(
            "s-h",
            ("broca", "sample-head-header"),
            Some("run_000000000000000000000001"),
            Some("header"),
            AT - 9,
        ),
    ]);
    let target = one(offered(&bare, &steps));
    assert_eq!(opens(&target), (head, "from-the-feed", Opening::Reply));
    // The oldest shape names no session at all.
    assert_eq!(
        offered(RUNNER_OLD, &steps),
        Offer::Nothing(offer::ELSEWHERE)
    );
    let with_session = run_edited(RUNNER_OLD, |run| run["session"] = json!("sample-old-chat"));
    assert_eq!(
        offered(&with_session, &feed(&[])),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    let steps = feed(&[step(
        "s-old",
        ("broca", "sample-old-chat"),
        Some("run_old"),
        Some("old-first"),
        AT,
    )]);
    assert_eq!(one(offered(&with_session, &steps)).message, "old-first");
}

#[test]
fn an_older_turns_stored_reply_or_its_step_decides_unless_the_feed_contradicts_it() {
    let file_chat = ("opencode", "ses_old_chat");
    let stored = "msg_000000000000000000000004";
    let bound = |body: &[u8], steps: &Steps, (program, session): (&str, &str)| {
        let (execution, calls) = detail_of(body);
        offer::offer(
            &execution,
            &holding(steps, &calls, Some((program, session, false))),
        )
    };
    for (rows, expected) in [
        // A row that agrees, or that names no message, leaves it be.
        (
            vec![step(stored, file_chat, None, Some(stored), AT)],
            Some(stored),
        ),
        (vec![step(stored, file_chat, None, None, AT)], Some(stored)),
        // A row of the same step naming another message, or another run.
        (
            vec![step(stored, file_chat, None, Some("msg-other"), AT)],
            None,
        ),
        (
            vec![step(stored, file_chat, Some("run-other"), Some(stored), AT)],
            None,
        ),
    ] {
        let steps = feed(&rows);
        assert_eq!(offered(OLD_FILE, &steps), Offer::Nothing(offer::ELSEWHERE));
        match (bound(OLD_FILE, &steps, file_chat), expected) {
            (Offer::One(target), Some(message)) => assert_eq!(target.message, message),
            (Offer::Nothing(words), None) => assert_eq!(words, offer::NO_MESSAGE),
            (other, _) => panic!("{other:?} for {rows:?}"),
        }
    }
    // A stored reply id this app can't read is no reply, whatever the feed
    // names for its step.
    let unreadable = edited(OLD_FILE, |reply| {
        reply["result"]["items"][0]["reply_mid"] = json!(4);
    });
    let rows = [step(stored, file_chat, None, Some(stored), AT)];
    assert_eq!(
        bound(&unreadable, &feed(&rows), file_chat),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    // In the Alfonso's own store of the same session on this computer.
    let (execution, calls) = detail_of(OLD_FILE);
    let empty = feed(&[]);
    let home = holding(&empty, &calls, Some(("opencode2", "ses_old_chat", false)));
    assert_eq!(
        one(offer::offer(&execution, &home)).chat,
        chat("opencode2", "ses_old_chat")
    );

    // A payer-only call stored no reply: only the exact step join names
    // the run's message, under the hosting program in its session.
    let payer = ("thalamus-harness", "sample-payer-session");
    assert_eq!(
        bound(PAYER_ONLY, &feed(&[]), payer),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    let steps = feed(&[
        step(
            "turn-payer-only:payer",
            payer,
            None,
            Some("payer-reply"),
            AT,
        ),
        step(
            "turn-payer-only:payer",
            ("pi", payer.1),
            None,
            Some("pi-reply"),
            AT,
        ),
    ]);
    assert_eq!(
        offered(PAYER_ONLY, &steps),
        Offer::Nothing(offer::ELSEWHERE)
    );
    let target = one(bound(PAYER_ONLY, &steps, payer));
    assert_eq!(
        opens(&target),
        (chat(payer.0, payer.1), "payer-reply", Opening::Reply)
    );
}

#[test]
fn a_stored_chat_is_read_as_named_but_never_from_another_computer() {
    let empty = feed(&[]);
    let (execution, calls) = detail_of(OPENCODE2);
    let open = |home| offer::offer(&execution, &holding(&empty, &calls, home));
    // OpenCode 2's chat though OpenCode paid, and though the Alfonso lives
    // in OpenCode's store of the same session here.
    for home in [None, Some(("opencode", OC_SESSION, false))] {
        assert_eq!(one(open(home)).chat, chat("opencode2", OC_SESSION));
    }
    for program in ["opencode", "opencode2"] {
        assert_eq!(
            open(Some((program, OC_SESSION, true))),
            Offer::Nothing(offer::ELSEWHERE),
            "the Fonso lives there on another computer"
        );
        let held = offer::Held {
            steps: &empty,
            calls: &calls,
            home: None,
            elsewhere: |read: &Key| read.0 == program,
        };
        assert_eq!(
            offer::offer(&execution, &held),
            Offer::Nothing(offer::ELSEWHERE),
            "read elsewhere as {program}"
        );
    }
}

#[test]
fn a_reference_that_cant_be_read_or_contradicts_the_runs_place_opens_nothing() {
    let empty = feed(&[]);
    for (change, words) in [
        // The recorded first reply never stands in for a start that can't
        // be read, nor the calls' replies for a first reply.
        (json!({"start_mid": 7}), offer::NO_MESSAGE),
        (
            json!({"start_mid": null, "first_reply_mid": ""}),
            offer::NO_MESSAGE,
        ),
        // A chat that can't be read is not left for the hosting program's.
        (json!({"chat": {"harness": "opencode2"}}), offer::ELSEWHERE),
        (json!({"chat": "opencode2"}), offer::ELSEWHERE),
        // A different session name is normal; a different billing program isn't.
        (
            json!({"chat": {"harness": "pi", "session": OC_SESSION}}),
            offer::ELSEWHERE,
        ),
        (
            json!({"chat": {"harness": "claude-code", "session": "ses-other"}}),
            offer::ELSEWHERE,
        ),
    ] {
        let body = run_edited(OPENCODE2, |run| {
            for (member, value) in change.as_object().unwrap() {
                run[member] = value.clone();
            }
        });
        assert_eq!(offered(&body, &empty), Offer::Nothing(words), "{change}");
    }
    let foreign = run_edited(HEAD, |run| run["chat"]["harness"] = json!("pi"));
    assert_eq!(offered(&foreign, &empty), Offer::Nothing(offer::ELSEWHERE));
}

/// The job's run labelled `label` in its menu.
fn member<'a>(menu: &'a [Entry], label: &str) -> &'a Result<Target, Unavailable> {
    &menu
        .iter()
        .find(|entry| entry.label == label)
        .unwrap_or_else(|| panic!("{label} is in the menu"))
        .run
}

const JOB_RUNNER: &str = "Run 1 \u{b7} Model Runner";
const JOB_PI: &str = "Run 2 \u{b7} Pi";

#[test]
fn each_member_of_a_job_opens_by_its_own_references_alone() {
    let empty = feed(&[]);
    let menu = entries(offered(JOB, &empty));
    assert_eq!(menu.len(), 2);
    let runner = member(&menu, JOB_RUNNER).as_ref().unwrap();
    assert_eq!(
        opens(runner),
        (
            chat("broca", "sample-head-chat"),
            "mid_000000000000000000000001",
            Opening::Start
        )
    );
    let pi = member(&menu, JOB_PI).as_ref().unwrap();
    assert_eq!(
        opens(pi),
        (chat("pi", "sample-pi-chat"), "fc101001", Opening::Start)
    );

    // Without its references, the Pi member is opened neither by the
    // job's calls, one of which stored its reply, nor by the other member.
    let bare = |at: usize| {
        edited(JOB, |reply| {
            let run = reply["result"]["row"]["transcript"]["runs"][at]
                .as_object_mut()
                .unwrap();
            run.remove("start_mid");
            run.remove("first_reply_mid");
        })
    };
    let steps = feed(&[step(
        "fc101002",
        ("pi", "sample-pi-chat"),
        None,
        Some("fc101002"),
        AT,
    )]);
    for steps in [&empty, &steps] {
        let menu = entries(offered(&bare(1), steps));
        assert_eq!(member(&menu, JOB_PI), &Err(Unavailable::NoMessage));
        assert_eq!(
            member(&menu, JOB_RUNNER).as_ref().unwrap().message,
            runner.message
        );
    }
    // Nor the Model Runner member by the calls' replies.
    let menu = entries(offered(&bare(0), &empty));
    assert_eq!(member(&menu, JOB_RUNNER), &Err(Unavailable::NoMessage));
    assert_eq!(member(&menu, JOB_PI).as_ref().unwrap().message, "fc101001");
    // A member's start that can't be read costs only that member.
    let unreadable = edited(JOB, |reply| {
        reply["result"]["row"]["transcript"]["runs"][1]["start_mid"] = json!(["fc101001"]);
    });
    let menu = entries(offered(&unreadable, &empty));
    assert_eq!(member(&menu, JOB_PI), &Err(Unavailable::NoMessage));
    assert!(member(&menu, JOB_RUNNER).is_ok());
}

#[test]
fn the_recorded_start_may_be_the_prompt_while_any_other_anchor_must_be_a_reply() {
    let mut prompt = message(5);
    prompt.role = Role::User;
    assert!(offer::opens_at(&prompt, Opening::Start));
    assert!(!offer::opens_at(&prompt, Opening::Reply));
    assert!(offer::opens_at(&message(5), Opening::Start));
}

// The reader of a recorded run as a window shows it.

/// The Runs tab listing the recorded execution `body`, its detail open
/// and answered with `body`, and the step feed empty.
fn recorded_detail(body: &[u8]) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    let listed = body.to_vec();
    rt.update(move |s, _| runs_scenes::recorded_runs(s, &[listed.as_slice()]));
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    let key = detail_key(body);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::edit(s, window, |runs| runs.select(key));
    });
    settle(&mut rt, 2);
    press(&mut rt, Pressed::Enter);
    answer(&mut rt, body);
    assert!(detail_open(&rt));
    assert!(rt.state.data.steps.is_empty(), "no step names anything");
    rt
}

/// Answers the detail read due with `body`.
fn answer(rt: &mut Runtime<App>, body: &[u8]) {
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    let (window, ticket, request) = taken.pop().expect("the detail is read");
    let reply = Detail::decode(body, &request.key, request.range);
    rt.update(move |s, _| runs_tab::answer_detail(s, window, ticket, reply));
    settle(rt, 3);
}

/// The list says the execution's row changed to `body`'s, and the
/// detail, read again, answers with `body`.
fn change_to(rt: &mut Runtime<App>, body: Vec<u8>) {
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &runs_scenes::recorded_list(&[body.as_slice()]));
        let [(to, ticket, request)] = runs_tab::take_detail_reads(s).try_into().unwrap();
        let reply = Detail::decode(&body, &request.key, request.range);
        runs_tab::answer_detail(s, to, ticket, reply);
    });
}

/// Chat `key` held from its start, `m1` to `m60`, with `m5` and `m6`
/// standing for `first` written by `role` and `second` the model's reply.
fn hold_chat(rt: &mut Runtime<App>, key: Key, (first, role): (&str, &str), second: &str) {
    let mut held = page(1, 60, false);
    held.messages[4] = serde_json::from_value(json!({
        "messageId": first, "ordinal": 5, "role": role,
        "parts": [{"type": "text", "text": words(5)}],
    }))
    .expect("the run's first message");
    held.messages[5].message_id = second.to_owned();
    rt.update(move |s, _| {
        s.data.update_transcript(&key, |chat| {
            chat.apply_test(&key, Update::Readable(Readable::Ready));
            chat.apply_test(&key, Update::Page(held));
            // A message the person wrote is shown once the app has read
            // whether it also has a record of what prompted it.
            let now = std::time::Instant::now();
            if let Some(asked) = chat.begin_wakes(&key, now) {
                chat.apply_wakes(&key, &asked, Ok(Default::default()), now);
            }
        });
    });
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if !matches!(
            reader(rt).map(|opened| &opened.found),
            Some(super::super::Found::Finding)
        ) {
            break;
        }
    }
}

#[test]
fn the_reader_lands_on_a_recorded_prompt_but_never_on_a_prompt_for_a_reply() {
    let opencode2 = chat("opencode2", OC_SESSION);
    let mut rt = recorded_detail(OPENCODE2);
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt).expect("the reader opened").target;
    assert_eq!(opens(target), (opencode2.clone(), OC_START, Opening::Start));
    assert_eq!(read_chats(&rt), std::slice::from_ref(&opencode2));
    assert!(shows(&rt, offer::FINDING));
    hold_chat(&mut rt, opencode2, (OC_START, "user"), OC_REPLY);
    assert!(
        matches!(reader(&rt).unwrap().found, super::super::Found::At(_)),
        "the reader landed on the prompt"
    );
    assert!(in_sight(&rt, &words(5)));
    assert!(!in_sight(&rt, &words(60)), "not the chat's newest message");

    // The recorded first reply turns out to be a message the person wrote:
    // nothing stands in for it.
    let reply_only = run_edited(OPENCODE2, |run| {
        run.as_object_mut().unwrap().remove("start_mid");
    });
    let mut rt = recorded_detail(&reply_only);
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt).expect("the reader opened").target;
    assert_eq!(target.opening, Opening::Reply);
    let opencode2 = chat("opencode2", OC_SESSION);
    hold_chat(&mut rt, opencode2, (OC_REPLY, "user"), "msg-later");
    assert!(shows(&rt, offer::NO_MESSAGE));
    assert!(!in_sight(&rt, &words(6)), "no reply near it stands in");
}

#[test]
fn a_pointer_held_while_the_stored_chat_moves_opens_nothing() {
    let mut rt = recorded_detail(OPENCODE2);
    let [x, y, w, h] = rect_of(&rt, OPEN_KEY).expect("Open transcript is offered");
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    let moved = edited(OPENCODE2, |reply| {
        let row = &mut reply["result"]["row"];
        row["transcript"]["chat"]["session"] = json!("ses-moved");
        row["transcript"]["host_session"] = json!("ses-moved");
        row["title"] = json!("Moved");
    });
    change_to(&mut rt, moved);
    settle(&mut rt, 3);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(
        reader(&rt).is_none(),
        "the held press opened the moved chat"
    );
    assert!(read_chats(&rt).is_empty());
    assert!(detail_open(&rt));
    press_on(&mut rt, OPEN_KEY);
    let target = &reader(&rt).expect("a fresh press opens it").target;
    assert_eq!(
        opens(target),
        (chat("opencode2", "ses-moved"), OC_START, Opening::Start)
    );
}

#[test]
fn a_changed_recorded_start_closes_the_reader_and_reads_nothing_for_it() {
    let mut rt = recorded_detail(OPENCODE2);
    press_on(&mut rt, OPEN_KEY);
    assert!(reader(&rt).is_some());
    let restarted = edited(OPENCODE2, |reply| {
        let row = &mut reply["result"]["row"];
        row["transcript"]["start_mid"] = json!("msg-restarted");
        row["title"] = json!("Restarted");
    });
    change_to(&mut rt, restarted);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "the reader closed");
    assert!(detail_open(&rt));
    assert!(read_chats(&rt).is_empty());
    press_on(&mut rt, OPEN_KEY);
    assert_eq!(
        reader(&rt).expect("a fresh press opens it").target.message,
        "msg-restarted"
    );
}
