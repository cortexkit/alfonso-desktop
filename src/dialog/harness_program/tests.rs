//! Installing a program driven through a window over the service's replies:
//! what each press sends, once, and what is never sent.

use alfonso_core::gate::Gate;
use alfonso_core::panes::harness_install::Opens;
use alfonso_core::wire::harness_programs::{
    self as wire, ANTIGRAVITY, Answer, CLAUDE_CODE, Program, Unread,
};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::scenes::{self, INSTALLING, MISSING, READY};
use super::*;
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;
use crate::source::harness_programs::{Sent, read_answered};

/// The scene `name` in a settled window, its calls written down instead of
/// sent.
fn window(name: &str) -> Runtime<App> {
    let mut rt = window_of((1100., 760.));
    let show = scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap()
        .1;
    rt.update(|s, _| {
        show(s);
        Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt);
    crate::gate::take_authorized();
    rt
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

fn press(rt: &mut Runtime<App>, key: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
    let rect = rect_of(rt, key).unwrap();
    click(rt, rect);
    settle(rt);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .is_some_and(|e| e.disabled)
}

fn is_open(rt: &Runtime<App>) -> bool {
    opened(&rt.state, crate::state::FIRST).is_some()
}

/// The installations and removals sent so far.
fn writes(rt: &Runtime<App>) -> Vec<(Write, String)> {
    sent(rt)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Write(write, harness) => Some((write, harness)),
            Sent::Status(_) => None,
        })
        .collect()
}

fn sent(rt: &Runtime<App>) -> Vec<Sent> {
    Shown::peek(&rt.state.data.harness_programs)
        .sent
        .clone()
        .unwrap()
}

fn answer(rt: &mut Runtime<App>, answer: Answer) {
    rt.update(move |s, _| {
        s.data
            .harness_programs
            .programs
            .answered(CLAUDE_CODE, answer);
    });
    settle(rt);
}

/// Answers the status read that is out.
fn status(rt: &mut Runtime<App>, answer: Result<&[u8], Unread>) {
    let ticket = sent(rt)
        .into_iter()
        .rev()
        .find_map(|sent| match sent {
            Sent::Status(ticket) => Some(ticket),
            Sent::Write(..) => None,
        })
        .expect("a status read went");
    let rows = answer.map(scenes::rows);
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        read_answered(&mut s.data, ticket, rows, now);
    });
    settle(rt);
}

fn row(body: &[u8]) -> Program {
    scenes::rows(body).remove(0)
}

fn install() -> (Write, String) {
    (Write::Install, CLAUDE_CODE.to_owned())
}

#[test]
fn one_press_installs_once_and_the_pages_follow() {
    let mut rt = window("harness-install-asks");
    status(&mut rt, Ok(MISSING));
    press(&mut rt, MAIN);
    assert_eq!(writes(&rt), [install()]);
    assert_eq!(
        crate::gate::take_authorized(),
        [Write::Install.operation(CLAUDE_CODE)]
    );
    assert!(shows(&rt, "Starting…"));
    assert!(
        rect_of(&rt, MAIN).is_none(),
        "nothing is left to press twice"
    );
    // A press drawn before the page changed finds nothing to do either.
    rt.update(|s, tx| super::press(s, CLAUDE_CODE, Act::Install, tx));
    rt.update(|s, tx| super::write(s, CLAUDE_CODE, Write::Install, tx));
    // Nor does one the input gate let through in another window meanwhile.
    rt.update(|s, _| {
        source::send(s, Write::Install, CLAUDE_CODE);
    });
    settle(&mut rt);
    assert_eq!(writes(&rt), [install()], "a second installation went");

    answer(&mut rt, Answer::Row(row(INSTALLING)));
    assert!(shows(&rt, "84 of 231 MB"));
    status(&mut rt, Ok(READY));
    assert!(shows(&rt, "Claude Code is ready"));
    assert_eq!(writes(&rt), [install()]);
}

#[test]
fn a_lost_answer_sends_nothing_again_and_reads_once() {
    for (read, says) in [
        (Ok(INSTALLING), "84 of 231 MB"),
        (
            Ok(MISSING),
            "CortexKit didn’t answer, and nothing was installed.",
        ),
        (
            Err(Unread),
            "CortexKit didn’t answer, so Claude Code may be installing already. Trying again \
             doesn’t start it twice.",
        ),
    ] {
        let mut rt = window("harness-install-asks");
        status(&mut rt, Ok(MISSING));
        let reads = sent(&rt).len();
        press(&mut rt, MAIN);
        answer(&mut rt, Answer::Lost);
        assert!(
            shows(&rt, "Starting…"),
            "nothing is said before it is known"
        );
        assert_eq!(sent(&rt).len(), reads + 2, "the press, then one read");
        assert_eq!(writes(&rt), [install()]);
        status(&mut rt, read);
        wait(&mut rt, says, |rt| shows(rt, says));
        settle(&mut rt);
        assert_eq!(writes(&rt), [install()], "it was sent again by itself");
    }
}

#[test]
fn the_question_works_by_keys_alone_and_return_installs_nothing_by_itself() {
    let mut rt = window("harness-install-asks");
    key(&mut rt, Key::Enter);
    assert!(
        is_open(&rt) && writes(&rt).is_empty(),
        "Return pressed something"
    );
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(CLOSE), "Not now comes first");
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(MAIN));
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&rt), [install()]);
    answer(&mut rt, Answer::Row(row(READY)));
    assert!(shows(&rt, "Claude Code is ready"));
    key(&mut rt, Key::Enter);
    assert!(!is_open(&rt), "Return is Done");
}

#[test]
fn closing_ends_nothing_and_opening_again_shows_how_far_it_is() {
    let mut rt = window("harness-install-running");
    press(&mut rt, CLOSE);
    assert!(!is_open(&rt));
    assert!(writes(&rt).is_empty());
    assert!(shows(&rt, "Installing Claude Code, 84 of 231 MB"));
    rt.update(|s, tx| open(s, CLAUDE_CODE, Write::Install, true, "none", tx));
    settle(&mut rt);
    assert!(shows(&rt, "84 of 231 MB"));
    assert!(writes(&rt).is_empty());
}

#[test]
fn an_installation_is_read_once_a_second_while_it_is_in_sight() {
    let mut rt = window("harness-install-running");
    status(&mut rt, Ok(INSTALLING));
    let reads = sent(&rt).len();
    settle(&mut rt);
    assert_eq!(sent(&rt).len(), reads, "a second hasn't passed");
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
    settle(&mut rt);
    assert_eq!(sent(&rt).len(), reads + 1);
    status(&mut rt, Ok(READY));
    rt.frame(5.);
    settle(&mut rt);
    assert_eq!(sent(&rt).len(), reads + 1, "nothing is left to follow");
}

#[test]
fn a_refusal_says_what_helps_and_leads_there() {
    let mut rt = window("harness-install-settings-copy");
    assert!(shows(
        &rt,
        "The Claude Code named in the settings doesn’t work with CortexKit: Stalls before the \
         first reply."
    ));
    press(&mut rt, MAIN);
    assert!(!is_open(&rt));
    assert!(matches!(
        crate::panes::settings::shown_page(&rt.state, crate::state::FIRST),
        alfonso_core::panes::settings::Page::Module(id) if id == MODULE_ID
    ));
    assert!(writes(&rt).is_empty());
}

#[test]
fn a_switched_off_program_opens_everywhere_even_from_project_settings() {
    let mut rt = window("harness-settings");
    rt.update(|s, tx| {
        crate::panes::settings::opening_level(
            s,
            tx.window_key(),
            Some(("pj-garden".into(), "Garden".into())),
        );
    });
    settle(&mut rt);
    assert!(!crate::panes::settings::programs::shown_in(
        &rt.state,
        crate::state::FIRST
    ));
    rt.update(open_settings);
    wait(&mut rt, "the computer’s program controls appear", |rt| {
        crate::panes::settings::programs::shown_in(&rt.state, crate::state::FIRST)
            && shows(rt, alfonso_core::panes::harness_install::PROGRAMS)
    });
    assert!(writes(&rt).is_empty());
}

#[test]
fn waiting_controls_remove_the_settings_program() {
    let mut rt = window("harness-settings");
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, part)| *part == alfonso_core::views::Component::Settings)
        .unwrap()
        .0;
    let remove = crate::panes::settings::programs::button_key(pane, CLAUDE_CODE, Opens::Remove);
    press(&mut rt, &remove);
    assert!(shows(&rt, "Remove CortexKit’s Claude Code?"));
    rt.update(|_, tx| crate::ui::focus(tx, MAIN));
    settle(&mut rt);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        MAIN,
        |rt| !writes(rt).is_empty(),
        |rt| {
            press(rt, MAIN);
            assert_eq!(writes(rt), [(Write::Remove, CLAUDE_CODE.to_owned())]);
            answer(rt, Answer::Row(row(MISSING)));
        },
        |rt| !is_open(rt) && shows(rt, "Not on this computer"),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(writes(&rt), [(Write::Remove, CLAUDE_CODE.to_owned())]);
}

#[test]
fn the_settings_list_the_programs_and_remove_only_cortexkits_copy() {
    let mut rt = window("harness-settings");
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, part)| *part == alfonso_core::views::Component::Settings)
        .unwrap()
        .0;
    let button =
        |harness: &str, opens| crate::panes::settings::programs::button_key(pane, harness, opens);
    assert!(shows(&rt, "2.1.8 · Not tested yet · CortexKit’s"));
    assert!(rect_of(&rt, &button(ANTIGRAVITY, Opens::Remove)).is_none());
    assert!(rect_of(&rt, &button(wire::PI, Opens::Install)).is_none());

    // By keyboard: Tab reaches the button, Return opens the question.
    for _ in 0..40 {
        if focused(&rt) == Some(button(CLAUDE_CODE, Opens::Remove)) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt), Some(button(CLAUDE_CODE, Opens::Remove)));
    key(&mut rt, Key::Enter);
    assert!(shows(&rt, "Remove CortexKit’s Claude Code?"));
    assert!(writes(&rt).is_empty());
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&rt), [(Write::Remove, CLAUDE_CODE.to_owned())]);
    answer(&mut rt, Answer::Row(row(MISSING)));
    wait(&mut rt, "the question closed", |rt| !is_open(rt));
    assert!(shows(&rt, "Not on this computer"));
}

#[test]
fn a_hire_waits_for_its_program_and_keeps_what_was_typed() {
    let mut rt = window("harness-hire-missing");
    let line = "Runs in Claude Code, which isn’t on this computer.";
    assert!(shows(&rt, line));
    assert!(shows(&rt, "Claude Code isn’t ready on this computer yet."));
    assert!(disabled(&rt, crate::dialog::hire::HIRE));
    press(&mut rt, crate::dialog::hire::PROGRAM);
    assert!(is_open(&rt), "the question stands over the form");
    press(&mut rt, MAIN);
    assert_eq!(writes(&rt), [install()]);
    answer(&mut rt, Answer::Row(row(READY)));
    press(&mut rt, CLOSE);
    let form = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Hire(opened)) => Some(opened.purpose_text().to_owned()),
        _ => None,
    };
    assert!(form(&rt).is_some_and(|purpose| !purpose.is_empty()));
    assert!(!shows(&rt, line));
    assert!(!disabled(&rt, crate::dialog::hire::HIRE));
}

#[test]
fn a_refused_message_offers_to_install_and_sends_nothing_by_itself() {
    let mut rt = window("harness-chat-missing");
    let line = "Claude Code isn’t on this computer, so this chat can’t go on.";
    wait(&mut rt, "the message says why", |rt| shows(rt, line));
    let before = rt.state.data.outbox.sent.clone();
    press(&mut rt, "sent-install-program-scene-program");
    assert!(shows(&rt, "Install Claude Code?"));
    press(&mut rt, MAIN);
    answer(&mut rt, Answer::Row(row(READY)));
    press(&mut rt, CLOSE);
    status(&mut rt, Ok(READY));
    wait(&mut rt, "the line says it is ready", |rt| {
        shows(rt, "Claude Code is ready.")
    });
    assert!(shows(&rt, "Send again"));
    assert_eq!(
        rt.state.data.outbox.sent, before,
        "the message moved by itself"
    );
}

/// Every page of the dialog fits a small window, and no scene is empty.
#[test]
fn every_scene_draws_its_words() {
    for (name, words) in [
        ("harness-install-signed-in", "Signed in as ada@example.com."),
        ("harness-install-asks-google", "Install Antigravity?"),
        (
            "harness-install-failed",
            "Claude Code couldn’t be installed",
        ),
        (
            "harness-row-missing",
            "Needs Claude Code, which isn’t on this computer.",
        ),
        (
            "harness-row-running",
            "Installing Claude Code, 84 of 231 MB",
        ),
        ("harness-row-failed", "Claude Code couldn’t be installed."),
        (
            "harness-chat-elsewhere",
            "Claude Code isn’t on Studio. Install it there in Alfonso, or in a terminal there: ck harness install claude-code",
        ),
        (
            "harness-hire-by-hand",
            "Runs in OpenCode 2, which isn’t on this computer. CortexKit can’t install it in this version yet.",
        ),
    ] {
        let mut rt = window(name);
        wait(&mut rt, name, |rt| shows(rt, words));
        if let Some([x, y, w, h]) = rect_of(&rt, SURFACE) {
            assert!(
                x >= 0. && y >= 0. && x + w <= 1100. && y + h <= 760.,
                "{name}"
            );
        }
    }
}

/// Where this computer can't ask the person, the page says so and offers to
/// set that up. Once it can ask, the question stands as before, and nothing
/// was installed by itself.
#[test]
fn a_computer_that_cannot_ask_offers_to_set_that_up() {
    use crate::dialog::setup::operator_prompt_scenes as cut;
    let mut rt = window("harness-install-cannot-ask");
    assert!(shows(&rt, rules::CANNOT_ASK));
    assert!(!shows(&rt, "operator confirmation refused"));
    assert!(rect_of(&rt, SET_UP).is_some());
    assert!(rect_of(&rt, MAIN).is_some(), "Try again stays");
    rt.update(|s, _| cut::complete_on_open(s));
    press(&mut rt, SET_UP);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Setup(_))
    ));
    crate::gate::take_authorized();
    wait(&mut rt, "setup can close", |rt| {
        rect_of(rt, "setup-close").is_some()
    });
    press(&mut rt, "setup-close");
    wait(&mut rt, "the page under the sheet", is_open);
    assert!(rect_of(&rt, SET_UP).is_some());
    rt.update(|s, _| cut::service_ready(s));
    wait(&mut rt, "the question", |rt| {
        rect_of(rt, SET_UP).is_none() && !shows(rt, rules::CANNOT_ASK)
    });
    assert!(rect_of(&rt, MAIN).is_some());
    assert!(writes(&rt).is_empty(), "nobody pressed Install");
}
