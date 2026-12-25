//! What Add shows after a sign-in that works through a program of its own:
//! the question whether to install it as its last page, and nothing at all
//! where nothing is needed. Google's recorded Antigravity sign-in is the one
//! played back.

use alfonso_core::wire::harness_programs::{ANTIGRAVITY as PROGRAM, State, Write, status};

use super::google::{ANTIGRAVITY, find_and_pick, google_window, sample, watch};
use super::*;
use crate::dialog::harness_program::{CLOSE, MAIN, scenes as replies};
use crate::shown::Shown;
use crate::source::harness_programs::{Sent, read_answered};

/// Add's window with the programs as `body` says they stand, or not read
/// yet, and its calls written down.
fn window_where(body: Option<&'static [u8]>) -> Runtime<App> {
    let mut rt = google_window(place_rows());
    rt.update(move |s, _| {
        if let Some(body) = body {
            replies::programs(s, body);
        }
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
    });
    rt
}

/// Signs in to Antigravity through Add, up to the vault's report that it is
/// done.
fn sign_in(rt: &mut Runtime<App>) {
    open(rt);
    find_and_pick(rt, "ant", ANTIGRAVITY);
    press(rt, add::CONTINUE);
    let first = &sample()["antigravity"]["first_sign_in"];
    reply(rt, last_start(), first["start"]["body"].clone());
    wait(rt, "the browser step", |rt| {
        rect_of(rt, session::PAGE).is_some()
    });
    watch(rt, &first["watch"]);
}

fn asks(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::HarnessProgram(_))
    )
}

fn closed(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_none()
}

fn sent(rt: &Runtime<App>) -> Vec<Sent> {
    Shown::peek(&rt.state.data.harness_programs)
        .sent
        .clone()
        .unwrap()
}

fn answer(rt: &mut Runtime<App>, body: &'static [u8]) {
    wait(rt, "a status read went", |rt| {
        sent(rt).iter().any(|sent| matches!(sent, Sent::Status(_)))
    });
    let ticket = sent(rt)
        .into_iter()
        .rev()
        .find_map(|sent| match sent {
            Sent::Status(ticket) => Some(ticket),
            Sent::Write(..) => None,
        })
        .expect("a status read went");
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        read_answered(&mut s.data, ticket, Ok(status(body).unwrap()), now);
    });
    rt.frame(0.);
}

#[test]
fn the_question_is_adds_last_page_when_the_program_is_missing() {
    let mut rt = window_where(Some(replies::MISSING));
    sign_in(&mut rt);
    wait(&mut rt, "Add asks to install", asks);
    assert!(shows(&rt, "Install Antigravity?"));
    assert!(
        rt.elements().iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Signed in"))
        }),
        "nothing says that the sign-in worked"
    );
    // By keyboard alone, from where the sign-in left it.
    key(&mut rt, Key::Enter);
    assert!(
        asks(&rt),
        "a Return meant for the sign-in pressed something"
    );
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(CLOSE));
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(MAIN));
    key(&mut rt, Key::Enter);
    let installs: Vec<_> = sent(&rt)
        .into_iter()
        .filter(|sent| matches!(sent, Sent::Write(..)))
        .collect();
    assert_eq!(installs, [Sent::Write(Write::Install, PROGRAM.into())]);
    assert_eq!(writes(), [WriteKind::Start], "the vault was asked again");
}

#[test]
fn a_program_that_turns_out_ready_closes_add_as_before() {
    for body in [replies::READY_FOR_GOOGLE, replies::NAMES_NOTHING] {
        let mut rt = window_where(Some(body));
        sign_in(&mut rt);
        if body == replies::NAMES_NOTHING {
            answer(&mut rt, body);
        }
        wait(&mut rt, "Add closed", closed);
        assert_eq!(writes(), [WriteKind::Start]);
    }
    // It was missing when the page came into sight, and is there now.
    let mut rt = window_where(Some(replies::MISSING));
    sign_in(&mut rt);
    wait(&mut rt, "Add asks to install", asks);
    answer(&mut rt, replies::READY_FOR_GOOGLE);
    wait(&mut rt, "the question closed", closed);
}

#[test]
fn a_status_that_doesnt_answer_holds_add_for_three_seconds_and_no_longer() {
    let mut rt = window_where(None);
    sign_in(&mut rt);
    rt.frame(0.1);
    assert!(shown(&rt), "Add closed before the programs were known");
    assert!(shows(&rt, "Signed in as ") || rect_of(&rt, "sign-ins-add-done").is_some());
    rt.frame(1.5);
    rt.update(|_, _| {});
    assert!(shown(&rt));
    rt.frame(1.6);
    rt.update(|_, _| {});
    wait(&mut rt, "Add closed after three seconds", closed);
    // The answer comes late: nothing opens over what the person does now.
    answer(&mut rt, replies::MISSING);
    wait(&mut rt, "the late answer was taken", |rt| {
        rt.state
            .data
            .harness_programs
            .programs
            .row(PROGRAM)
            .is_some_and(|row| row.state == State::NotInstalled)
    });
    assert!(closed(&rt));
}

#[test]
fn a_status_that_answers_in_time_asks() {
    let mut rt = window_where(None);
    sign_in(&mut rt);
    rt.frame(0.1);
    answer(&mut rt, replies::MISSING);
    wait(&mut rt, "Add asks to install", asks);
    press(&mut rt, CLOSE);
    wait(&mut rt, "Not now closed it", closed);
}

/// The row's line and its button, by pointer and by the keyboard.
#[test]
fn a_signed_in_row_says_what_it_needs_and_opens_the_question() {
    use alfonso_core::sign_ins::uses::Section;
    let rows = vec![scenes::connector(
        ANTIGRAVITY,
        "Antigravity",
        "ai_models",
        "ok",
        Some("google"),
        false,
    )];
    let mut rt = google_window(rows);
    rt.update(|s, _| {
        replies::programs(s, replies::MISSING);
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
    });
    let button = format!("{}-program", row_key(1, Section::AiModels, ANTIGRAVITY));
    wait(&mut rt, "the row says what it needs", |rt| {
        shows(rt, "Needs Antigravity, which isn’t on this computer.")
    });
    for _ in 0..40 {
        if focused(&rt).as_deref() == Some(button.as_str()) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the question opened", asks);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed it", closed);
    assert_eq!(focused(&rt).as_deref(), Some(button.as_str()));
}
