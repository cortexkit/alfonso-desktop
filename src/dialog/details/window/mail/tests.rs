use alfonso_core::gate::Gate;
use alfonso_core::panes::details_dialog::mail::{
    Answer, Availability, Change, Outcome, Refusal, Request, SignIn, Status,
};
use rune::{Key, Runtime};

use super::super::super::tests::{element, key, press, show, text, turn_to, window, window_sized};
use super::*;
use crate::screen_tests::{keyboard_at, let_pass, rect_of, settle};
use crate::source::mail::{self as service, Call, SignInAnswer, SignInIntent};
use crate::state::FIRST;

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !ready(rt) {
        assert!(std::time::Instant::now() < until, "didn't reach {what}");
        settle(rt, 1);
    }
}

fn appears(rt: &mut Runtime<App>, words: &str) {
    wait(rt, words, |rt| text(rt, words));
}

fn control(rt: &mut Runtime<App>, key: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
}

fn set_up(rt: &mut Runtime<App>, id: &str, picture: u8) {
    rt.update(|s, _| {
        s.agent(id).expect("the window has a Fonso");
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        agent.name = "Mira".into();
        s.model.now = scenes::NOW;
        s.data.mail.offer(true);
        scenes::fill(s, id, "cedar", picture);
    });
    show(rt, id);
    turn_to(rt, Part::Mail);
}

fn take(rt: &mut Runtime<App>) -> Vec<Call> {
    let mut calls = Vec::new();
    rt.update(|s, _| calls = s.data.mail.take_requests());
    calls
}

fn reply(rt: &mut Runtime<App>, call: &Call, answer: Answer) {
    rt.update(|s, tx| service::reply(s, call.ticket, answer, tx));
}

fn prepared_call(rt: &mut Runtime<App>, window: WindowId) -> Call {
    wait(rt, "a prepare for the displayed rules", |rt| {
        shown(&rt.state, window)
            .and_then(|held| held.window.mail.editor.as_ref())
            .is_some_and(|editor| editor.attempt.is_some())
    });
    take(rt)
        .into_iter()
        .find(|call| matches!(call.request, Request::Prepare(_)))
        .expect("one new prepare request")
}

fn prepare_as(rt: &mut Runtime<App>, window: WindowId, picture: u8) -> Call {
    let call = prepared_call(rt, window);
    let Request::Prepare(request) = &call.request else {
        unreachable!()
    };
    let editor = shown(&rt.state, window)
        .unwrap()
        .window
        .mail
        .editor
        .as_ref()
        .unwrap();
    let prepared = scenes::prepare(request.clone(), &editor.change.target, picture);
    reply(rt, &call, Answer::Prepared(Box::new(Ok(prepared))));
    wait(rt, "the prepared review", |rt| {
        shown(&rt.state, window)
            .and_then(|held| held.window.mail.editor.as_ref())
            .is_some_and(|editor| editor.review.is_some())
    });
    call
}

#[test]
fn mail_the_seventeen_cases_show_at_both_widths() {
    for (width, height) in [(1280., 860.), (820., 860.)] {
        let (mut rt, id, _) = window_sized((width, height));
        for (case, expected) in [
            (1, "No addresses assigned"),
            (2, "Connect a mail account…"),
            (3, "Connect a mail account…"),
            (
                4,
                "Mail on Birch has two accounts named “Office” with this address.",
            ),
            (
                5,
                "When Alfonso finds new mail to this address, Mira is told and can read it. Attachments aren’t included.",
            ),
            (
                6,
                "Alfonso looks only while Mail is open on Birch, so it can miss some.",
            ),
            (7, "Subject contains…"),
            (
                8,
                "When Alfonso finds new mail from ada@example.org or bo@example.org with “Invoice” in the subject, Mira is told and can read it. Other mail to this address isn’t passed on. Attachments aren’t included.",
            ),
            (9, "This address has to be in To or Cc."),
            (10, "Limit access and assign"),
            (
                11,
                "Oak is off. Until it confirms the limit, Mira could still read whole mailboxes there.",
            ),
            (
                12,
                "From ada@example.org or bo@example.org, “Invoice” in the subject · last checked 09:41",
            ),
            (
                13,
                "Last checked today at 09:41. Alfonso looks less often when this inbox gets a lot of mail.",
            ),
            (
                14,
                "The wider rule counts for mail that arrives after you save.",
            ),
            (15, "Move to Mira"),
            (16, "Unassign billing@example.com?"),
            (17, "Google wants you to sign in again."),
        ] {
            rt.update(|s, tx| {
                *s.windows.get_mut(tx.window_key()).picker = Default::default();
                *s.windows.get_mut(tx.window_key()).menu = None;
                s.close_dialog(tx.window_key());
            });
            set_up(&mut rt, &id, case);
            if matches!(case, 2 | 3) {
                control(&mut rt, ASSIGN);
                press(&mut rt, ASSIGN);
                if case == 3 {
                    key(&mut rt, Key::Text("bil".into()));
                }
                assert_eq!(rect_of(&rt, "picker-row-2").is_some(), case == 2);
            } else if matches!(case, 4..=10 | 13..=16) {
                rt.update(|s, tx| {
                    let editor = scenes::editor(s, &id, case);
                    if case == 7 {
                        *s.windows.get_mut(tx.window_key()).menu = Some(rule_box::menu(&editor));
                    }
                    opened_mut(s, tx.window_key()).unwrap().window.mail.editor = Some(editor);
                });
            }
            appears(&mut rt, expected);
            let copies = rt
                .elements()
                .into_iter()
                .filter(|el| !el.exiting && el.text.as_deref() == Some(expected))
                .count();
            assert_eq!(copies, 1, "picture {case} at {width}");
            if case == 11 {
                assert!(text(&rt, "Pending. Turn on Oak to finish."));
                assert!(text(&rt, "All new mail · last checked 09:38"));
            }
            assert!(!text(&rt, "Sending"));
        }
    }
}

#[test]
fn mail_legacy_window_stays_the_same_when_the_capability_is_absent() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    assert!(rect_of(&rt, &super::super::list_key(Part::Mail)).is_none());
    rt.update(|s, tx| super::super::show(s, Part::Mail, tx));
    assert_eq!(opened(&rt.state, FIRST).unwrap().window.part, Part::About);
    assert!(take(&mut rt).is_empty());
}

#[test]
fn mail_picker_speaks_both_names_when_the_same_address_can_be_picked_twice() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 1);
    rt.update(|s, _| {
        s.data.mail.source_answer(
            &id,
            rules::Source::AppleMail,
            Ok(scenes::renamed_accounts()),
        );
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Ok(rules::SourceRead::default()));
    });
    control(&mut rt, ASSIGN);
    press(&mut rt, ASSIGN);
    for words in ["Office · Birch", "Orders · Birch"] {
        appears(&mut rt, words);
        assert!(rt.elements().iter().any(|el| !el.exiting
            && el.label.as_deref().is_some_and(|label| {
                label.contains(words) && label.contains("orders@example.org")
            })));
    }
}

#[test]
fn mail_opens_from_the_command_list_at_its_own_page() {
    let (mut rt, id, _) = window();
    rt.update(|s, tx| {
        s.data.mail.offer(true);
        crate::dialog::details::open_at(s, &id, Part::Mail, tx);
    });
    wait(&mut rt, "the page Mail", |rt| {
        shown(&rt.state, FIRST).is_some()
    });
}

#[test]
fn mail_says_under_an_address_why_it_cant_be_picked() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 2);
    rt.update(|s, _| {
        s.data.mail.source_answer(
            &id,
            rules::Source::Gmail,
            Ok(scenes::unchecked(&id, "cedar")),
        );
    });
    control(&mut rt, ASSIGN);
    press(&mut rt, ASSIGN);
    let why = "Can’t check this address";
    appears(&mut rt, why);
    let elements = rt.elements();
    let top = |words: &str| {
        elements
            .iter()
            .find(|el| !el.exiting && el.text.as_deref() == Some(words))
            .map(|el| el.rect[1])
            .unwrap_or_else(|| panic!("{words} isn't drawn"))
    };
    assert!(top(why) > top(scenes::UNCHECKED));
    // The words are its description, so a screen reader says them once.
    assert!(elements.iter().any(|el| {
        !el.exiting
            && el.description.as_deref() == Some(why)
            && el
                .label
                .as_deref()
                .is_some_and(|label| label.contains(scenes::UNCHECKED) && !label.contains(why))
    }));
}

#[test]
fn mail_first_read_and_source_failure_do_not_look_empty_or_move_a_row() {
    let (mut rt, id, _) = window();
    rt.update(|s, _| s.data.mail.offer(true));
    show(&mut rt, &id);
    turn_to(&mut rt, Part::Mail);
    appears(&mut rt, "Reading mail…");
    assert!(!text(&rt, rules::EMPTY));
    let calls = take(&mut rt);
    let overview = calls
        .iter()
        .find(|call| matches!(call.request, Request::Overview { .. }))
        .unwrap();
    let (assignments, gmail, apple) = scenes::replies(&id, "cedar", 12);
    reply(&mut rt, overview, Answer::Overview(Ok(assignments.clone())));
    occurs_at(&mut rt, "mail-assignment-billing");
    rt.update(|s, _| {
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Ok(gmail));
        s.data
            .mail
            .source_answer(&id, rules::Source::AppleMail, Ok(apple));
    });
    let row = occurs_at(&mut rt, "mail-assignment-billing");
    rt.update(|s, _| {
        let mut reply = assignments;
        reply.rows.reverse();
        s.data.mail.assignment_answer(&id, Ok(reply));
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Err(Refusal::Other));
    });
    appears(&mut rt, rules::UNKNOWN);
    assert_eq!(rect_of(&rt, "mail-assignment-billing").unwrap()[1], row[1]);
    assert!(rect_of(&rt, "mail-assignment-repairs").is_some());
}

/// A computer that has lost its main one keeps what it knew in its place, and
/// says why nothing can be changed.
#[test]
fn mail_says_that_the_main_computer_is_out_of_reach_and_moves_nothing() {
    for empty in [false, true] {
        let (mut rt, id, _) = window();
        rt.update(|s, _| s.data.mail.offer(true));
        show(&mut rt, &id);
        turn_to(&mut rt, Part::Mail);
        appears(&mut rt, rules::READING);
        let (mut assignments, _, _) = scenes::replies(&id, "cedar", 12);
        if empty {
            assignments.rows.clear();
        }
        let answer = |rt: &mut Runtime<App>, answer| {
            rt.update(|s, _| s.data.mail.assignment_answer(&id, answer));
        };
        let held = if empty {
            super::ASSIGN
        } else {
            "mail-assignment-billing"
        };
        answer(&mut rt, Err(Refusal::Offline));
        appears(&mut rt, rules::OFFLINE);
        answer(&mut rt, Ok(assignments.clone()));
        let at = occurs_at(&mut rt, held);
        assert!(!text(&rt, rules::OFFLINE));
        answer(&mut rt, Err(Refusal::Offline));
        appears(&mut rt, rules::OFFLINE);
        assert_eq!(rect_of(&rt, held), Some(at), "empty: {empty}");
        answer(&mut rt, Ok(assignments));
        wait(&mut rt, "the line to go", |rt| !text(rt, rules::OFFLINE));
        assert_eq!(rect_of(&rt, held), Some(at), "empty: {empty}");
    }
}

fn occurs_at(rt: &mut Runtime<App>, key: &str) -> [f32; 4] {
    control(rt, key);
    rect_of(rt, key).unwrap()
}

#[test]
fn mail_keyboard_picks_only_an_available_address_and_escapes_one_step() {
    let (mut rt, id, _) = window_sized((820., 860.));
    set_up(&mut rt, &id, 2);
    key(&mut rt, Key::Right);
    wait(&mut rt, "keyboard on Assign an address", |rt| {
        keyboard_at(rt).as_deref() == Some(ASSIGN)
    });
    key(&mut rt, Key::Enter);
    control(&mut rt, picker::FIELD);
    key(&mut rt, Key::Text("bil".into()));
    let dim = occurs_at(&mut rt, "picker-row-1");
    crate::screen_tests::click(&mut rt, dim);
    assert!(rect_of(&rt, picker::FIELD).is_some());
    assert!(
        take(&mut rt)
            .into_iter()
            .all(|call| !matches!(call.request, Request::Prepare(_)))
    );
    key(&mut rt, Key::Enter);
    control(&mut rt, rule_box::ADD);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Mail list", |rt| {
        rect_of(rt, ASSIGN).is_some() && rect_of(rt, super::super::BACK).is_none()
    });
    assert!(rect_of(&rt, "mail-assignment-repairs").is_some());
}

#[test]
fn mail_types_chips_and_offers_to_keep_a_draft_before_leaving_or_closing() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 13);
    press(&mut rt, "mail-assignment-billing");
    press(&mut rt, "mail-rule-field-from");
    wait(&mut rt, "the From input to have the keyboard", |rt| {
        keyboard_at(rt).as_deref() == Some("mail-rule-field-from")
    });
    key(&mut rt, Key::Text("ADA@example.org,".into()));
    key(&mut rt, Key::Text("new@example.org".into()));
    key(&mut rt, Key::Enter);
    let editor = shown(&rt.state, FIRST)
        .unwrap()
        .window
        .mail
        .editor
        .as_ref()
        .unwrap();
    assert_eq!(
        editor.change.draft.from.as_deref().unwrap(),
        ["ada@example.org", "bo@example.org", "new@example.org"],
        "the remaining input was {:?}",
        editor.from.text
    );
    control(&mut rt, "mail-rule-address-new@example.org");
    press(&mut rt, COUNTS);
    appears(&mut rt, "This address has to be in To or Cc.");
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the help sheet to close", |rt| {
        rect_of(rt, COUNTS_SHEET).is_none()
    });
    assert!(rect_of(&rt, "mail-rule-address-new@example.org").is_some());
    key(&mut rt, Key::Escape);
    appears(&mut rt, detail::LEAVE_TITLE);
    key(&mut rt, Key::Escape);
    control(&mut rt, "mail-rule-address-new@example.org");
    turn_to(&mut rt, Part::About);
    appears(&mut rt, detail::LEAVE_TITLE);
    key(&mut rt, Key::Escape);
    control(&mut rt, "mail-rule-address-new@example.org");
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    control(&mut rt, super::super::closing::KEEP);
}

#[test]
fn waiting_controls_mail_review() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 2);
    press(&mut rt, ASSIGN);
    press(&mut rt, "picker-row-0");
    let window = rt.state.windows.first_id();
    prepare_as(&mut rt, window, 10);
    appears(&mut rt, "Limit access and assign");
    rt.update(|_, tx| crate::ui::focus(tx, FINAL));
    settle(&mut rt, 2);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        FINAL,
        |rt| {
            shown(&rt.state, window)
                .unwrap()
                .window
                .mail
                .editor
                .as_ref()
                .unwrap()
                .sent
                .is_some()
        },
        |rt| {
            let calls = take(rt);
            let [call] = calls.as_slice() else {
                panic!("expected one commit")
            };
            assert!(matches!(call.request, Request::Commit(_)));
            reply(rt, call, Answer::Commit(Outcome::Unknown));
        },
        |rt| text(rt, rules::UNCERTAIN),
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "Limit access and assign: {moved:#?}");
    assert_eq!(
        seen.focus_problem(),
        None,
        "Mail's action lost focus or didn't dim"
    );
}

#[test]
fn mail_prepared_assign_and_an_unknown_commit_are_sent_once_and_read_back() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 2);
    press(&mut rt, ASSIGN);
    press(&mut rt, "picker-row-0");
    control(&mut rt, FINAL);
    let opening_id = rt.state.windows.first_id();
    assert!(!text(&rt, rules::VERIFY));
    assert!(element(&rt, |el| el.key.as_deref() == Some(FINAL) && el.disabled).is_some());
    let prepare = prepare_as(&mut rt, opening_id, 10);
    assert!(matches!(
        prepare.request,
        Request::Prepare(rules::Prepare {
            change: Change::Assign { .. },
            ..
        })
    ));
    appears(&mut rt, "Limit access and assign");
    appears(&mut rt, rules::VERIFY);
    press(&mut rt, FINAL);
    let calls = take(&mut rt);
    assert_eq!(calls.len(), 1);
    let Request::Commit(commit) = &calls[0].request else {
        panic!("the final press didn't send a commit")
    };
    assert_eq!(commit.review.id, "review-10");
    assert_eq!(commit.review.digest, "digest-10");
    assert_eq!(
        crate::gate::take_authorized().last().unwrap().kind,
        "desktop.mail_review"
    );
    reply(&mut rt, &calls[0], Answer::Commit(Outcome::Unknown));
    appears(&mut rt, rules::UNCERTAIN);
    let calls = take(&mut rt);
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].request,
        Request::Result {
            request_id: commit.request_id.clone()
        }
    );
    reply(&mut rt, &calls[0], Answer::Result(Outcome::Unknown));
    press(&mut rt, "mail-cancel");
    appears(&mut rt, rules::UNCERTAIN);
    press(&mut rt, ASSIGN);
    assert!(take(&mut rt).is_empty());
}

fn send_unassign(rt: &mut Runtime<App>, id: &str) -> Call {
    set_up(rt, id, 12);
    press(rt, &draw::row_key("billing"));
    press(rt, "mail-ask-unassign");
    let window = rt.state.windows.first_id();
    prepare_as(rt, window, 16);
    press(rt, FINAL);
    let sent = take(rt);
    let [call] = sent.as_slice() else {
        panic!("expected one unassign commit")
    };
    assert!(matches!(call.request, Request::Commit(_)));
    call.clone()
}

fn lose_unassign_reply(rt: &mut Runtime<App>, id: &str) -> String {
    let call = send_unassign(rt, id);
    let Request::Commit(commit) = &call.request else {
        unreachable!()
    };
    reply(rt, &call, Answer::Commit(Outcome::Unknown));
    appears(rt, rules::UNCERTAIN);
    settle(rt, 1);
    commit.request_id.clone()
}

fn lookups(rt: &mut Runtime<App>, id: &str) -> Vec<Call> {
    take(rt)
        .into_iter()
        .filter(|call| match &call.request {
            Request::Result { request_id } => {
                assert_eq!(request_id, id);
                true
            }
            Request::Commit(_) => panic!("checking the result must never commit again"),
            _ => false,
        })
        .collect()
}

#[track_caller]
fn one_lookup(rt: &mut Runtime<App>, id: &str) -> Call {
    let mut calls = lookups(rt, id);
    assert_eq!(calls.len(), 1, "one result read for the original request");
    calls.pop().unwrap()
}

fn later(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(|s, _| crate::test_support::gate_later(s, seconds));
    let_pass(rt, seconds);
    settle(rt, 2);
}

#[test]
fn mail_unassign_accepts_a_late_stand_in_reply_while_the_window_is_inactive() {
    let (mut rt, agent, _) = window();
    rt.window_focus(true);
    wait(&mut rt, "the window to gain focus", |rt| {
        *rt.state.windows.first().window_active
    });
    rt.update(|s, _| crate::test_support::settle_gate(s, FIRST));
    let call = send_unassign(&mut rt, &agent);
    rt.window_focus(false);
    wait(&mut rt, "the window to lose focus", |rt| {
        !*rt.state.windows.first().window_active
    });
    later(&mut rt, 9.0);
    assert!(take(&mut rt).is_empty());
    reply(&mut rt, &call, Answer::Commit(Outcome::Done));
    rt.update(|s, _| {
        let (mut rows, _, _) = scenes::replies(&agent, "cedar", 12);
        rows.rows.retain(|row| row.key.assignment_id != "billing");
        s.data.mail.assignment_answer(&agent, Ok(rows));
    });
    wait(&mut rt, "the completed unassign while inactive", |rt| {
        !text(rt, scenes::BILLING) && !shown(&rt.state, FIRST).unwrap().window.mail.editing()
    });
    assert!(!*rt.state.windows.first().window_active);
    assert!(!text(&rt, rules::UNCERTAIN));
}

#[test]
fn mail_lost_unassign_checks_with_growing_pauses_only_on_the_visible_page() {
    let (mut rt, agent, _) = window();
    let id = lose_unassign_reply(&mut rt, &agent);
    let first = one_lookup(&mut rt, &id);
    reply(&mut rt, &first, Answer::Result(Outcome::Unknown));
    later(&mut rt, 0.5);
    assert!(lookups(&mut rt, &id).is_empty());
    later(&mut rt, 0.55);
    let second = one_lookup(&mut rt, &id);
    reply(&mut rt, &second, Answer::Result(Outcome::Unknown));
    later(&mut rt, 1.0);
    assert!(
        lookups(&mut rt, &id).is_empty(),
        "the pause grew to two seconds"
    );

    turn_to(&mut rt, Part::About);
    rt.update(|s, _| service::refresh(s, &agent));
    later(&mut rt, 0.25);
    assert!(
        lookups(&mut rt, &id).is_empty(),
        "watch notices don’t check a closed page"
    );
    turn_to(&mut rt, Part::Mail);
    let back = one_lookup(&mut rt, &id);
    reply(&mut rt, &back, Answer::Result(Outcome::Done));
    rt.update(|s, _| {
        let (mut rows, _, _) = scenes::replies(&agent, "cedar", 12);
        rows.rows.retain(|row| row.key.assignment_id != "billing");
        s.data.mail.assignment_answer(&agent, Ok(rows));
    });
    wait(
        &mut rt,
        "the removed address and checking notice to clear",
        |rt| !text(rt, scenes::BILLING) && !text(rt, rules::UNCERTAIN),
    );
    later(&mut rt, 30.0);
    assert!(lookups(&mut rt, &id).is_empty());
}

#[test]
fn mail_checking_ends_at_two_minutes_even_without_an_answer_and_check_again_only_reads() {
    let (mut rt, agent, _) = window();
    let id = lose_unassign_reply(&mut rt, &agent);
    let _first = one_lookup(&mut rt, &id);
    later(&mut rt, 119.0);
    assert!(text(&rt, rules::UNCERTAIN));
    assert!(
        lookups(&mut rt, &id).is_empty(),
        "don’t overlap a lookup in flight"
    );
    later(&mut rt, 1.05);
    appears(
        &mut rt,
        "Alfonso doesn’t know whether this change was made.",
    );
    assert!(!text(&rt, rules::UNCERTAIN));
    assert!(lookups(&mut rt, &id).is_empty());

    later(&mut rt, 60.0);
    assert!(lookups(&mut rt, &id).is_empty());
    press(&mut rt, "mail-check-result");
    let manual = one_lookup(&mut rt, &id);
    reply(&mut rt, &manual, Answer::Result(Outcome::Unknown));
    appears(&mut rt, rules::RESULT_UNKNOWN);
    later(&mut rt, 30.0);
    assert!(lookups(&mut rt, &id).is_empty(), "Check again reads once");

    press(&mut rt, "mail-check-result");
    let _manual = one_lookup(&mut rt, &id);
    later(&mut rt, 20.05);
    appears(&mut rt, rules::RESULT_UNKNOWN);
    assert!(!text(&rt, rules::UNCERTAIN));
}

/// As with a service whose answer to the change couldn't be read, also when
/// it was asked for again: the address was gone, and the page stayed locked.
#[test]
fn mail_a_change_without_an_answer_ends_once_the_list_shows_it() {
    let (mut rt, agent, _) = window();
    let id = lose_unassign_reply(&mut rt, &agent);
    let _first = one_lookup(&mut rt, &id);
    let list = |rt: &mut Runtime<App>, gone: bool| {
        rt.update(|s, _| {
            let (mut rows, _, _) = scenes::replies(&agent, "cedar", 12);
            rows.rows
                .retain(|row| !gone || row.key.assignment_id != "billing");
            s.data.mail.assignment_answer(&agent, Ok(rows));
        });
        settle(rt, 2);
    };
    list(&mut rt, false);
    assert!(text(&rt, rules::UNCERTAIN), "the address is still there");
    later(&mut rt, 120.05);
    appears(&mut rt, rules::RESULT_UNKNOWN);
    assert!(
        take(&mut rt)
            .iter()
            .any(|call| matches!(call.request, Request::Overview { .. })),
        "the list is read once more"
    );
    list(&mut rt, true);
    wait(&mut rt, "the change to end", |rt| {
        !text(rt, scenes::BILLING) && !text(rt, rules::RESULT_UNKNOWN)
    });
    assert!(element(&rt, |el| el.key.as_deref() == Some(ASSIGN) && !el.disabled).is_some());
}

/// A computer that starts before its network refuses the first read and sends
/// no notice once it could answer.
#[test]
fn mail_a_refused_read_goes_again_while_somebody_looks() {
    use crate::source::mail::live::{poll_ready, refuse};

    let (mut rt, agent, _) = window();
    set_up(&mut rt, &agent, 12);
    let asks = |rt: &mut Runtime<App>| {
        let mut asked = 0;
        rt.update(|s, tx| {
            poll_ready(s, tx);
            let calls = s.data.mail.take_requests();
            asked = calls
                .iter()
                .filter(|call| matches!(call.request, Request::Overview { .. }))
                .count();
        });
        asked
    };
    let refused = |rt: &mut Runtime<App>| rt.update(|s, _| refuse(s, &agent));
    asks(&mut rt);
    refused(&mut rt);
    assert_eq!(asks(&mut rt), 0, "the first pause");
    later(&mut rt, 5.05);
    assert_eq!(asks(&mut rt), 1);
    assert_eq!(asks(&mut rt), 0, "one read at a time");
    refused(&mut rt);
    later(&mut rt, 5.05);
    assert_eq!(asks(&mut rt), 0, "the pause grew");
    later(&mut rt, 5.05);
    assert_eq!(asks(&mut rt), 1);
    refused(&mut rt);

    turn_to(&mut rt, Part::About);
    later(&mut rt, 120.0);
    assert_eq!(asks(&mut rt), 0, "nobody looks");
    turn_to(&mut rt, Part::Mail);
    assert_eq!(asks(&mut rt), 1, "opening the page asks at once");
}

#[test]
fn mail_try_again_reads_one_fresh_review_and_never_resends_the_old_yes() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 2);
    press(&mut rt, ASSIGN);
    press(&mut rt, "picker-row-0");
    let window = rt.state.windows.first_id();
    prepare_as(&mut rt, window, 10);
    appears(&mut rt, "Limit access and assign");
    press(&mut rt, FINAL);
    let first = take(&mut rt);
    let [first] = first.as_slice() else {
        panic!("expected one commit")
    };
    let Request::Commit(old) = &first.request else {
        panic!("expected a commit")
    };
    reply(
        &mut rt,
        first,
        Answer::Commit(Outcome::NotDone(Some(Refusal::Other))),
    );
    appears(&mut rt, "The change couldn’t be made.");
    assert!(take(&mut rt).iter().all(|call| matches!(
        call.request,
        Request::Overview { .. } | Request::Addresses { .. }
    )));
    control(&mut rt, RETRY);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        RETRY,
        |rt| {
            shown(&rt.state, window)
                .unwrap()
                .window
                .mail
                .editor
                .as_ref()
                .unwrap()
                .attempt
                .is_some()
        },
        |rt| {
            key(rt, Key::Enter);
            let queued = take(rt);
            let [call] = queued.as_slice() else {
                panic!("expected exactly one fresh read")
            };
            let Request::Prepare(request) = &call.request else {
                panic!("retry must not commit")
            };
            let editor = shown(&rt.state, window)
                .unwrap()
                .window
                .mail
                .editor
                .as_ref()
                .unwrap();
            let mut answer = scenes::prepare(request.clone(), &editor.change.target, 10);
            answer.key.id = "another-review".into();
            answer.key.digest = "another-digest".into();
            reply(rt, call, Answer::Prepared(Box::new(Ok(answer))));
        },
        |rt| rect_of(rt, RETRY).is_none() && text(rt, rules::VERIFY),
    );
    assert!(seen.while_waiting().is_empty());
    assert_eq!(seen.focus_problem(), None);
    assert!(
        take(&mut rt).is_empty(),
        "the fresh review still needs a yes"
    );
    press(&mut rt, FINAL);
    let next = take(&mut rt);
    let [next] = next.as_slice() else {
        panic!("expected one new commit")
    };
    let Request::Commit(new) = &next.request else {
        panic!("expected a commit")
    };
    assert_ne!(new.request_id, old.request_id);
    assert_eq!(new.review.id, "another-review");
    assert_eq!(new.review.digest, "another-digest");
}

const CLOSED: &str = "Mail is closed on Birch. Open it there and let it fetch new mail.";

#[test]
fn mail_closed_address_shows_the_lists_words_and_only_offers_to_open_local_mail() {
    for here in [true, false] {
        let (mut rt, id, _) = window();
        set_up(&mut rt, &id, 28);
        if !here {
            rt.update(|s, tx| {
                let (mut rows, _, _) = scenes::replies(&id, "cedar", 28);
                rows.rows[0].mailbox.computer.here = false;
                s.data.mail.assignment_answer(&id, Ok(rows));
                tx.instant();
            });
        }
        wait(
            &mut rt,
            "the list’s closed Mail status and local action",
            |rt| text(rt, CLOSED) && text(rt, "Open Mail…") == here,
        );
        assert_eq!(text(&rt, "Open Mail…"), here);
        press(&mut rt, &draw::row_key("repairs"));
        wait(
            &mut rt,
            "the address’s closed Mail status and local action",
            |rt| {
                shown(&rt.state, FIRST).is_some_and(|shown| shown.window.mail.editing())
                    && text(rt, CLOSED)
                    && text(rt, "Open Mail…") == here
            },
        );
        assert_eq!(text(&rt, "Open Mail…"), here);
        assert!(text(&rt, "Last checked 09:38"));
        assert!(
            take(&mut rt).is_empty(),
            "opening an assigned row needs no read"
        );
    }
}

#[test]
fn mail_open_address_updates_in_place_when_the_provider_checks_change() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 12);
    press(&mut rt, &draw::row_key("repairs"));
    appears(&mut rt, "Last checked today at 09:38.");
    assert!(!text(&rt, CLOSED));
    for closed in [true, false] {
        rt.update(|s, _| {
            let (_, _, mut apple) = scenes::replies(&id, "cedar", 12);
            if closed {
                apple.checks[0].problems = vec![Status::MailClosed];
            }
            s.data
                .mail
                .source_answer(&id, rules::Source::AppleMail, Ok(apple));
        });
        wait(
            &mut rt,
            "the latest source check on the open address",
            |rt| text(rt, CLOSED) == closed && text(rt, "Last checked today at 09:38.") != closed,
        );
        assert!(shown(&rt.state, FIRST).unwrap().window.mail.editing());
        assert_eq!(text(&rt, "Open Mail…"), closed);
    }
}

#[test]
fn mail_two_windows_share_facts_but_never_each_others_review_or_typed_rule() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 13);
    let first = rt.state.windows.first_id();
    press(&mut rt, "mail-assignment-billing");
    press(&mut rt, "mail-rule-remove-Subject contains");
    prepare_as(&mut rt, first, 14);
    let drawn = shown(&rt.state, first)
        .unwrap()
        .window
        .mail
        .editor
        .as_ref()
        .unwrap()
        .review
        .clone()
        .unwrap();
    rt.update(|s, _| s.open_test_window("mail-second"));
    rt.set_window_key(Some("mail-second"));
    let second = rt.state.windows.id_of(Some("mail-second"));
    rt.update(|s, tx| {
        super::super::super::open(s, &id, tx);
        super::super::show(s, Part::Mail, tx);
        *s.windows.get_mut(second).gate = Gate::settled(crate::gate::now(s));
        review_press(s, &drawn, "Mira", tx);
    });
    assert_eq!(
        shown(&rt.state, second).map(Opened::agent),
        Some(id.as_str())
    );
    assert!(take(&mut rt).is_empty());
    rt.update(|s, tx| {
        open_assignment(s, "billing", tx);
        editor_mut(s, second).unwrap().subject = TextEdit::new("Invoice two");
        rule_box::changed(s, rules::Field::Subject, false, tx);
        poll(s, tx);
    });
    let second_request = prepare_as(&mut rt, second, 18);
    assert!(matches!(
        second_request.request,
        Request::Prepare(rules::Prepare {
            change: Change::Rules { .. },
            ..
        })
    ));
    rt.update(|s, tx| {
        assert!(
            !editor_mut(s, second)
                .unwrap()
                .review
                .as_ref()
                .unwrap()
                .prepared
                .verifies
        );
        review_press(s, &drawn, "Mira", tx);
    });
    assert!(take(&mut rt).is_empty());
    rt.update(|s, tx| {
        let (mut assignments, _, _) = scenes::replies(&id, "cedar", 13);
        assignments.rows[0].key.revision = "another window changed it".into();
        s.data.mail.assignment_answer(&id, Ok(assignments));
        review_press(s, &drawn, "Mira", tx);
    });
    let subject = &shown(&rt.state, second)
        .unwrap()
        .window
        .mail
        .editor
        .as_ref()
        .unwrap()
        .subject
        .text;
    assert!(subject.contains("two"));
    assert!(take(&mut rt).is_empty());
    rt.set_window_key(None);
    appears(&mut rt, rules::Conflict::AssignmentChanged.words());
    assert!(rect_of(&rt, "mail-rule-field-subject").is_none());
    assert!(element(&rt, |el| el.key.as_deref() == Some(FINAL) && el.disabled).is_some());
}

#[test]
fn mail_unassign_has_a_separate_review_and_cannot_commit_from_a_look_only_window() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 13);
    press(&mut rt, "mail-assignment-billing");
    press(&mut rt, "mail-ask-unassign");
    appears(&mut rt, "Unassign billing@example.com?");
    let window = rt.state.windows.first_id();
    let call = prepare_as(&mut rt, window, 16);
    assert!(matches!(
        call.request,
        Request::Prepare(rules::Prepare {
            change: Change::Unassign { .. },
            ..
        })
    ));
    assert!(!text(&rt, rules::VERIFY));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, FINAL);
    assert!(take(&mut rt).is_empty());
    appears(&mut rt, "Unassign billing@example.com?");
}

#[test]
fn mail_automation_one_gated_press_asks_once_and_each_answer_changes_the_line() {
    use alfonso_core::wire::permission_setup::mail::Answer as PermissionAnswer;

    for (answer, words, button) in [
        (
            PermissionAnswer::Granted,
            "Checks haven’t started yet.",
            None,
        ),
        (
            PermissionAnswer::Denied,
            "macOS doesn’t allow it. Turn on Mail under Browser and Computer Use in System Settings → Privacy & Security → Automation.",
            Some("Open System Settings…"),
        ),
        (
            PermissionAnswer::NotRequested,
            "macOS hasn’t allowed this computer’s mail to be read yet.",
            Some("Turn on…"),
        ),
        (
            PermissionAnswer::MailClosed,
            "Open Mail first, then turn it on.",
            Some("Open Mail"),
        ),
        (
            PermissionAnswer::Unsupported,
            "Update Browser and Computer Use to turn this on.",
            None,
        ),
        (
            PermissionAnswer::Failed,
            "macOS couldn’t be asked. Try again.",
            Some("Turn on…"),
        ),
    ] {
        let (mut rt, id, _) = window();
        set_up(&mut rt, &id, 21);
        appears(&mut rt, "Turn on…");
        assert!(take(&mut rt).is_empty());
        crate::gate::take_authorized();
        press(&mut rt, "mail-action-repairs");
        let calls = take(&mut rt);
        assert_eq!(calls.len(), 1);
        assert!(matches!(calls[0].request, Request::AskAutomation { .. }));
        let gated = crate::gate::take_authorized();
        assert_eq!(gated.len(), 1);
        assert_eq!(gated[0].kind, "permission.request");
        assert_eq!(gated[0].choice, "automation");

        reply(&mut rt, &calls[0], Answer::Automation(answer));
        appears(&mut rt, words);
        if let Some(button) = button {
            appears(&mut rt, button);
        } else {
            assert!(rect_of(&rt, "mail-action-repairs").is_none());
        }
        if matches!(
            answer,
            PermissionAnswer::MailClosed | PermissionAnswer::Granted
        ) {
            rt.update(|s, _| {
                let (_, _, mut read) = scenes::replies(&id, "cedar", 21);
                if answer == PermissionAnswer::Granted {
                    // Repeating the old state can’t establish that checking works.
                    s.data
                        .mail
                        .source_answer(&id, rules::Source::AppleMail, Ok(read.clone()));
                    assert_eq!(
                        s.data
                            .mail
                            .inbox(&id)
                            .unwrap()
                            .automation(
                                &s.data
                                    .mail
                                    .inbox(&id)
                                    .unwrap()
                                    .overview
                                    .as_ref()
                                    .unwrap()
                                    .assignments[0]
                            )
                            .unwrap()
                            .reply,
                        Some(PermissionAnswer::Granted)
                    );
                    read.checks[0].problems = vec![Status::Ok];
                }
                s.data
                    .mail
                    .source_answer(&id, rules::Source::AppleMail, Ok(read));
            });
            if answer == PermissionAnswer::Granted {
                appears(&mut rt, "All new mail");
            } else {
                appears(&mut rt, "Turn on…");
            }
        }
        assert!(take(&mut rt).is_empty(), "none of the answers asks again");
    }
}

#[test]
fn mail_first_address_offers_the_local_repair_and_keeps_other_failures() {
    use alfonso_core::wire::permission_setup::mail::Answer as Permission;

    for (state, row, detail) in [
        (
            Permission::NotRequested,
            Some("Turn on Apple Mail…"),
            "macOS asks whether its mail may be read.",
        ),
        (
            Permission::Failed,
            Some("Turn on Apple Mail…"),
            "macOS asks whether its mail may be read.",
        ),
        (
            Permission::Denied,
            Some("Open System Settings…"),
            "Turn on Mail under Browser and Computer Use, in Privacy & Security → Automation.",
        ),
        (
            Permission::MailClosed,
            Some("Open Mail…"),
            "Apple Mail can be read while it’s open.",
        ),
        (
            Permission::Unsupported,
            None,
            "Update Browser and Computer Use to use Apple Mail.",
        ),
    ] {
        let (mut rt, id, _) = window();
        set_up(&mut rt, &id, 1);
        press(&mut rt, ASSIGN);
        let calls = take(&mut rt);
        let apple = calls
            .iter()
            .find(|call| {
                matches!(
                    call.request,
                    Request::Addresses {
                        source: rules::Source::AppleMail,
                        ..
                    }
                )
            })
            .unwrap();
        let (read, computer) = scenes::missing_automation();
        reply(
            &mut rt,
            apple,
            Answer::AppleAddresses {
                read,
                computer,
                permission: state,
            },
        );
        appears(&mut rt, detail);
        assert!(!text(&rt, "Alfonso couldn’t check addresses on Birch."));
        let Some(row) = row else {
            assert!(!text(&rt, "Turn on Apple Mail…"));
            assert!(!text(&rt, "Open System Settings…"));
            assert!(!text(&rt, "Open Mail…"));
            continue;
        };
        let key = element(&rt, |el| {
            el.label
                .as_deref()
                .is_some_and(|label| label.ends_with(row))
                && el.description.as_deref() == Some(detail)
                && !el.disabled
        })
        .unwrap()
        .key
        .unwrap();
        let gmail = calls
            .iter()
            .find(|call| {
                matches!(
                    call.request,
                    Request::Addresses {
                        source: rules::Source::Gmail,
                        ..
                    }
                )
            })
            .unwrap();
        let mut read = rules::SourceRead::default();
        read.addresses
            .incomplete
            .push(scenes::computer("Birch", true));
        reply(&mut rt, gmail, Answer::Addresses(Ok(read)));
        appears(&mut rt, "Alfonso couldn’t check addresses on Birch.");
        assert!(take(&mut rt).is_empty());
        if matches!(state, Permission::Denied | Permission::MailClosed) {
            crate::gate::take_attempted();
            let key = element(&rt, |el| {
                el.label
                    .as_deref()
                    .is_some_and(|label| label.ends_with(row))
                    && !el.disabled
            })
            .unwrap()
            .key
            .unwrap();
            press(&mut rt, &key);
            assert!(!picker::open_from(&rt.state, FIRST, ASSIGN));
            assert!(crate::gate::take_attempted().is_empty());
            assert!(take(&mut rt).is_empty());
        } else {
            assert!(key.starts_with("picker-row-"));
        }
    }
}

#[test]
fn mail_first_address_press_asks_once_and_its_line_lasts_until_reopening_without_a_new_read() {
    use alfonso_core::wire::permission_setup::mail::Answer as Permission;

    for (answer, words) in [
        (
            Permission::NotRequested,
            Some("Choose Allow in macOS’s question, then assign the address."),
        ),
        (
            Permission::Denied,
            Some(
                "macOS doesn’t allow it. Turn on Mail under Browser and Computer Use in System Settings → Privacy & Security → Automation.",
            ),
        ),
        (
            Permission::MailClosed,
            Some("Open Mail first, then turn it on."),
        ),
        (
            Permission::Unsupported,
            Some("Update Browser and Computer Use to turn this on."),
        ),
        (
            Permission::Failed,
            Some("macOS couldn’t be asked. Try again."),
        ),
        (Permission::Granted, None),
    ] {
        let (mut rt, id, _) = window();
        set_up(&mut rt, &id, 1);
        rt.update(|s, _| {
            let (read, computer) = scenes::missing_automation();
            s.data.mail.source_answer_with_permission(
                &id,
                rules::Source::AppleMail,
                Ok(read),
                Some((computer, Permission::NotRequested)),
            );
        });
        press(&mut rt, ASSIGN);
        let initial = take(&mut rt);
        assert_eq!(initial.len(), 2);
        appears(&mut rt, "Turn on Apple Mail…");
        let key = element(&rt, |el| {
            el.label
                .as_deref()
                .is_some_and(|label| label.ends_with("Turn on Apple Mail…"))
                && !el.disabled
        })
        .unwrap()
        .key
        .unwrap();
        crate::gate::take_authorized();
        press(&mut rt, &key);
        assert!(!picker::open_from(&rt.state, FIRST, ASSIGN));
        let calls = take(&mut rt);
        assert_eq!(calls.len(), 1);
        assert!(matches!(calls[0].request, Request::AskAutomation { .. }));
        let gated = crate::gate::take_authorized();
        assert_eq!(gated.len(), 1);
        assert_eq!(gated[0].kind, "permission.request");
        assert_eq!(gated[0].choice, "automation");
        reply(&mut rt, &calls[0], Answer::Automation(answer));
        if let Some(words) = words {
            appears(&mut rt, words);
        }
        assert!(take(&mut rt).is_empty());

        press(&mut rt, ASSIGN);
        if let Some(words) = words {
            assert!(!text(&rt, words));
        }
        let fresh = take(&mut rt);
        assert_eq!(fresh.len(), 2);
        assert!(
            fresh
                .iter()
                .all(|call| matches!(call.request, Request::Addresses { .. }))
        );
        assert!(
            fresh
                .iter()
                .all(|call| initial.iter().all(|first| first.ticket != call.ticket))
        );
        let apple = fresh
            .iter()
            .find(|call| {
                matches!(
                    call.request,
                    Request::Addresses {
                        source: rules::Source::AppleMail,
                        ..
                    }
                )
            })
            .unwrap();
        reply(
            &mut rt,
            apple,
            Answer::Addresses(Ok(scenes::renamed_accounts())),
        );
        appears(&mut rt, "orders@example.org");
        assert!(!text(&rt, "Turn on Apple Mail…"));
    }
}

#[test]
fn mail_picker_permission_instruction_clears_on_the_sources_next_successful_read() {
    use alfonso_core::wire::permission_setup::mail::Answer as Permission;

    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 1);
    rt.update(|s, _| {
        let (read, computer) = scenes::missing_automation();
        s.data.mail.source_answer_with_permission(
            &id,
            rules::Source::AppleMail,
            Ok(read),
            Some((computer, Permission::NotRequested)),
        );
    });
    press(&mut rt, ASSIGN);
    let initial = take(&mut rt);
    let apple = |call: &&Call| {
        matches!(
            call.request,
            Request::Addresses {
                source: rules::Source::AppleMail,
                ..
            }
        )
    };
    let control = element(&rt, |el| {
        el.label
            .as_deref()
            .is_some_and(|label| label.ends_with("Turn on Apple Mail…"))
            && !el.disabled
    })
    .and_then(|el| el.key)
    .unwrap();
    press(&mut rt, &control);
    let permission = take(&mut rt);
    let [permission] = permission.as_slice() else {
        panic!("expected one permission request")
    };
    assert!(matches!(permission.request, Request::AskAutomation { .. }));
    reply(
        &mut rt,
        permission,
        Answer::Automation(Permission::NotRequested),
    );
    let words = "Choose Allow in macOS’s question, then assign the address.";
    appears(&mut rt, words);
    let (read, computer) = scenes::missing_automation();
    reply(
        &mut rt,
        initial.iter().find(apple).unwrap(),
        Answer::AppleAddresses {
            read,
            computer,
            permission: Permission::NotRequested,
        },
    );
    assert!(text(&rt, words));

    rt.update(|s, _| service::refresh(s, &id));
    let reads = take(&mut rt);
    reply(
        &mut rt,
        reads.iter().find(apple).unwrap(),
        Answer::Addresses(Ok(scenes::renamed_accounts())),
    );
    wait(
        &mut rt,
        "the instruction to clear without opening the picker",
        |rt| !text(rt, words),
    );
    assert!(!picker::open_from(&rt.state, FIRST, ASSIGN));
    assert!(take(&mut rt).is_empty());
    press(&mut rt, ASSIGN);
    appears(&mut rt, "orders@example.org");
    assert!(!text(&rt, "Turn on Apple Mail…"));
}

#[test]
fn mail_first_address_look_only_picker_does_not_ask() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 1);
    rt.update(|s, _| {
        let (read, computer) = scenes::missing_automation();
        let answer = alfonso_core::wire::permission_setup::mail::Answer::NotRequested;
        s.data.mail.source_answer_with_permission(
            &id,
            rules::Source::AppleMail,
            Ok(read),
            Some((computer, answer)),
        );
    });
    press(&mut rt, ASSIGN);
    take(&mut rt);
    appears(&mut rt, "Turn on Apple Mail…");
    let key = element(&rt, |el| {
        el.label
            .as_deref()
            .is_some_and(|label| label.ends_with("Turn on Apple Mail…"))
            && !el.disabled
    })
    .unwrap()
    .key
    .unwrap();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    crate::gate::take_attempted();
    press(&mut rt, &key);
    assert!(crate::gate::take_attempted().is_empty());
    assert!(take(&mut rt).is_empty());
}

#[test]
fn mail_automation_a_look_only_window_or_replaced_row_does_not_ask() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 21);
    appears(&mut rt, "Turn on…");
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, "mail-action-repairs");
    assert!(take(&mut rt).is_empty());
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let opened = shown(s, FIRST).unwrap();
        let row = s
            .data
            .mail
            .inbox(&id)
            .unwrap()
            .overview
            .as_ref()
            .unwrap()
            .assignments[0]
            .clone();
        let drawn = draw::DrawnAction {
            row,
            agent: id.clone(),
            opening: opened.opening.clone(),
            press: None,
            action: Action::AskAutomation,
            address_page: false,
        };
        let (mut assignments, _, _) = scenes::replies(&id, "cedar", 21);
        assignments.rows[0].key.revision = "replaced".into();
        s.data.mail.assignment_answer(&id, Ok(assignments));
        crate::gate::take_attempted();
        draw::row_action(s, &drawn, tx);
        assert!(
            crate::gate::take_attempted().is_empty(),
            "a stale row must not reach the gate"
        );
    });
    assert!(take(&mut rt).is_empty());
}

#[test]
fn mail_gap_dismissal_binds_the_revision_and_keeps_the_line_until_read_back() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 17);
    let words = "Checks may have missed mail from 27 Dec, 18:20 to 28 Dec, 09:05.";
    appears(&mut rt, words);
    take(&mut rt);
    press(&mut rt, "mail-dismiss-old");
    let calls = take(&mut rt);
    assert_eq!(calls.len(), 1);
    let Request::GapSeen(gap) = &calls[0].request else {
        panic!("the acknowledgement wasn't sent")
    };
    assert_eq!(gap.assignment.assignment_id, "old");
    assert_eq!(gap.assignment.revision, "first");
    assert_eq!(gap.gap_id, "gap-old");
    reply(&mut rt, &calls[0], Answer::GapSeen(Ok(())));
    assert!(text(&rt, words));
    rt.update(|s, _| {
        let (_, mut gmail, _) = scenes::replies(&id, "cedar", 17);
        gmail
            .checks
            .iter_mut()
            .find(|row| row.key.assignment_id == "old")
            .unwrap()
            .problems
            .clear();
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Ok(gmail));
    });
    wait(
        &mut rt,
        "an overview with the acknowledged gap gone",
        |rt| !text(rt, words) && rect_of(rt, "mail-dismiss-old").is_none(),
    );
}

#[test]
fn mail_wrong_sign_in_keeps_the_expected_mailbox_and_names_the_problem() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 17);
    take(&mut rt);
    press(&mut rt, "mail-action-billing");
    let mut intent = None;
    rt.update(|s, _| intent = s.data.mail.take_sign_in());
    let intent = intent.expect("the action opened the exact-mailbox sign-in");
    assert_eq!(intent.expected_address, scenes::BILLING);
    assert_eq!(intent.credential.as_deref(), Some("gmail-billing"));
    rt.update(|s, _| {
        s.data
            .mail
            .sign_in_answer(intent.clone(), SignInAnswer::Closed)
    });
    appears(&mut rt, "Google wants you to sign in again.");
    rt.update(|s, _| {
        s.data
            .mail
            .sign_in_answer(intent, SignInAnswer::AnotherMailbox)
    });
    appears(
        &mut rt,
        "That’s another mailbox. Sign in as billing@example.com.",
    );
    let inbox = rt.state.data.mail.inbox(&id).unwrap();
    assert_eq!(
        inbox
            .overview
            .as_ref()
            .unwrap()
            .assignment("billing")
            .unwrap()
            .mailbox
            .address,
        scenes::BILLING
    );
    assert!(take(&mut rt).is_empty());
}

#[test]
fn mail_copy_and_missing_sign_ins_and_an_address_on_another_computer_are_distinct() {
    let (mut rt, id, _) = window();
    set_up(&mut rt, &id, 17);
    rt.update(|s, _| {
        let (_, mut gmail, _) = scenes::replies(&id, "cedar", 17);
        gmail
            .checks
            .iter_mut()
            .find(|row| row.key.assignment_id == "billing")
            .unwrap()
            .problems = vec![Status::SignInNeeded(SignIn::Copy(scenes::computer(
            "Studio", false,
        )))];
        gmail.addresses.rows[0].availability = Availability::Elsewhere;
        gmail.addresses.rows[0].mailbox.computer = scenes::computer("Oak", false);
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Ok(gmail));
    });
    appears(&mut rt, "Google wants you to sign in again on Studio.");
    assert!(rect_of(&rt, "mail-action-billing").is_none());
    press(&mut rt, ASSIGN);
    key(&mut rt, Key::Text("bil".into()));
    let reason = "This mail is only in Gmail on Oak.";
    wait(&mut rt, "the reason the address is dimmed", |rt| {
        element(rt, |el| {
            el.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Mira works on ") && text.ends_with(reason))
        })
        .is_some()
    });
    assert!(
        element(&rt, |el| el.key.as_deref() == Some("picker-row-0")
            && el
                .label
                .as_deref()
                .is_some_and(|label| label.ends_with(reason)))
        .is_some()
    );
    key(&mut rt, Key::Enter);
    assert!(rect_of(&rt, picker::FIELD).is_some());
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);
    rt.update(|s, _| {
        let (_, mut gmail, _) = scenes::replies(&id, "cedar", 17);
        gmail
            .checks
            .iter_mut()
            .find(|row| row.key.assignment_id == "billing")
            .unwrap()
            .problems = vec![Status::SignInNeeded(SignIn::Removed)];
        s.data
            .mail
            .source_answer(&id, rules::Source::Gmail, Ok(gmail));
    });
    appears(&mut rt, "Gmail isn’t connected any more.");
    press(&mut rt, "mail-action-billing");
    let mut intent = None;
    rt.update(|s, _| intent = s.data.mail.take_sign_in());
    assert!(
        matches!(intent, Some(SignInIntent { credential: None, expected_address, .. }) if expected_address == scenes::BILLING)
    );
}

#[test]
fn mail_for_a_fonso_on_a_paired_computer_asks_nothing_and_offers_nothing() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    rt.update(|s, _| {
        let elsewhere = crate::dialog::details::scenes::elsewhere::away(s, "Studio", true).unwrap();
        assert_eq!(elsewhere, id);
        crate::dialog::details::scenes::elsewhere::rename(s, &id, "Mira");
        s.data.mail.offer(true);
    });
    control(&mut rt, &super::super::list_key(Part::Mail));
    turn_to(&mut rt, Part::Mail);
    appears(&mut rt, "Mail for Mira is set up in Alfonso on Studio.");
    assert!(rect_of(&rt, ASSIGN).is_none());
    assert!(!text(&rt, rules::EMPTY));
    assert!(take(&mut rt).iter().all(|call| call.agent != id));
}
