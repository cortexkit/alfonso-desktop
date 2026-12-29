//! What the import does about the programs its chats run in, over the
//! recorded status replies and, for what they don't hold, the samples
//! written by hand in `fixtures/harness-install-made-up`.

use serde_json::json;

use super::super::programs::{
    Installs, Missing, Next, any_left, finished, kept_out, kept_out_words, missing_of, needs,
    nothing_came, off_words, program_of, without,
};
use super::super::run::{Button, Mark};
use super::*;
use crate::wire::harness_programs::{
    Answer, OPENCODE, PI as PI_PROGRAM, Program, Programs, State, Write, status,
};
use crate::wire::import_run::Run;

macro_rules! reply {
    ($path:literal) => {
        status(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path,
            ".reply.json"
        )))
        .unwrap()
    };
}

fn missing() -> Vec<Program> {
    reply!("harness-install-made-up/status-opencode-missing")
}

fn with_pi(mut rows: Vec<Program>) -> Programs {
    rows.iter_mut()
        .filter(|row| row.harness == PI_PROGRAM)
        .for_each(|row| row.state = State::Ready);
    Programs::shown(rows)
}

fn none() -> Missing {
    Missing::default()
}

#[test]
fn a_ready_program_thats_switched_off_keeps_only_its_own_chats_out() {
    let mut rows = missing();
    let row = rows.iter_mut().find(|row| row.harness == OPENCODE).unwrap();
    row.state = State::Ready;
    row.switched_off = true;
    let off = with_pi(rows.clone());
    assert_eq!(kept_out(&scan(), &off, &none()), [OPENCODE]);
    rows.iter_mut()
        .find(|row| row.harness == OPENCODE)
        .unwrap()
        .switched_off = false;
    assert!(kept_out(&scan(), &with_pi(rows), &none()).is_empty());
}

#[test]
fn only_chats_of_thalamus_need_a_program() {
    assert_eq!(program_of(OPENCODE2), Some(OPENCODE));
    assert_eq!(program_of(PI), Some(PI_PROGRAM));
    assert_eq!(program_of(OH_MY_PI), None, "it goes on in Model Runner");
    assert_eq!(program_of("someone-elses"), None);
}

/// A row's `can_install` decides, and without it the app's own list, which
/// names neither OpenCode 2 nor Pi.
#[test]
fn what_cortexkit_cant_install_keeps_its_chats_out() {
    let scan = scan();
    for (rows, out) in [
        (
            reply!("thalamus-harness-install-v1/status-not-installed"),
            vec![OPENCODE, PI_PROGRAM],
        ),
        (
            reply!("thalamus-harness-install-v1/status-ready"),
            vec![OPENCODE],
        ),
        (missing(), vec![PI_PROGRAM]),
        // The first service that installs OpenCode, before, during and after,
        // and with a list that names only a version it is too old for.
        (
            reply!("thalamus-harness-install-v1.5-pretag/opencode-before"),
            vec![PI_PROGRAM],
        ),
        (
            reply!("thalamus-harness-install-v1.5-pretag/opencode-in-progress"),
            vec![PI_PROGRAM],
        ),
        (
            reply!("thalamus-harness-install-v1.5-pretag/opencode-ready"),
            vec![PI_PROGRAM],
        ),
        (
            reply!("thalamus-harness-install-v1.5-pretag/opencode-too-new"),
            vec![OPENCODE, PI_PROGRAM],
        ),
        (
            reply!("thalamus-harness-install-v1.5-pretag/status-no-list"),
            vec![OPENCODE, PI_PROGRAM],
        ),
        (
            reply!("harness-install-made-up/status-opencode-not-offered"),
            vec![OPENCODE, PI_PROGRAM],
        ),
        (
            reply!("harness-install-made-up/status-opencode-broken"),
            vec![PI_PROGRAM],
        ),
    ] {
        let programs = Programs::shown(rows);
        assert_eq!(kept_out(&scan, &programs, &none()), out);
        let shown = without(&scan, &out);
        for chat in &shown.chats {
            if program_of(&chat.harness).is_some_and(|program| out.contains(&program)) {
                assert!(found::off(chat).is_some(), "{}", chat.title);
            }
        }
        assert_eq!(any_left(&shown), out.len() == 1);
    }
    assert!(
        kept_out(&scan, &Programs::default(), &none()).is_empty(),
        "nothing is known yet"
    );
    // A copy that is there and doesn't work keeps them out as well.
    let mut rows = missing();
    for row in &mut rows {
        row.installs = Some(false);
        row.state = State::NeedsUpdate;
    }
    assert_eq!(
        kept_out(&scan, &Programs::shown(rows), &none()),
        [OPENCODE, PI_PROGRAM]
    );
    assert_eq!(
        kept_out_words(PI_PROGRAM),
        "Your Pi chats can’t be brought over in this version yet. They stay as they are in Pi, \
         and Alfonso will offer the import once it can."
    );
}

#[test]
fn review_names_what_import_installs_first() {
    let (scan, known) = (scan(), known());
    let setup = set_up(&scan, &known);
    let line = |programs: &Programs| {
        needs(&setup, programs, &none())
            .into_iter()
            .map(|need| (need.words, need.why))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        line(&with_pi(missing())),
        [(
            "Install OpenCode 2 (231 MB)".to_owned(),
            Some("The chats you picked run in it, and it isn’t on this computer.")
        )]
    );
    let mut unknown_size = missing();
    unknown_size[2].download_bytes = None;
    assert_eq!(line(&with_pi(unknown_size))[0].0, "Install OpenCode 2");
    assert_eq!(
        line(&with_pi(reply!(
            "harness-install-made-up/status-opencode-broken"
        ))),
        [(
            "Install OpenCode 2 (231 MB)".to_owned(),
            Some(
                "The chats you picked run in it, and the one on this computer doesn’t work with \
                 CortexKit."
            )
        )]
    );
    assert_eq!(
        line(&with_pi(reply!(
            "harness-install-made-up/status-opencode-installing"
        ))),
        [("Installing OpenCode 2, 84 of 231 MB".to_owned(), None)]
    );
    let ready = with_pi(reply!("harness-install-made-up/status-opencode-ready"));
    assert!(line(&ready).is_empty());
    assert_eq!(Installs::for_import(&setup, &ready, &none()), None);
    assert_eq!(off_words(&setup, &ready, &none()), None);
    assert_eq!(
        off_words(&setup, &Programs::default(), &none()),
        Some("Checking…")
    );
    assert_eq!(
        off_words(&Setup::default(), &ready, &none()),
        Some(chats::NONE_PICKED)
    );
}

#[test]
fn disabling_a_program_during_setup_stops_the_import_even_when_it_installs() {
    let setup = set_up(&scan(), &known());
    let mut held = with_pi(missing());
    let mut installs = Installs::for_import(&setup, &held, &none()).unwrap();
    assert_eq!(installs.next(&held), Next::Send(OPENCODE));
    assert!(held.begin(Write::Install, OPENCODE));
    let mut row = held.row(OPENCODE).unwrap().clone();
    row.state = State::Ready;
    row.switched_off = true;
    held.answered(OPENCODE, Answer::Row(row));
    assert_eq!(installs.next(&held), Next::Stopped);
    let step = &installs.steps(&held)[0];
    assert!(step.says.contains("switched off"));
    assert!(step.button.is_none());
}

/// Two programs go one after the other, each asked for once, and the import
/// only after both.
#[test]
fn programs_are_installed_one_after_the_other() {
    let (scan, known) = (scan(), known());
    let setup = set_up(&scan, &known);
    let mut rows = missing();
    rows[3].installs = Some(true);
    let mut programs = Programs::shown(rows);
    let mut installs = Installs::for_import(&setup, &programs, &none()).unwrap();
    let order = installs.programs().to_vec();
    assert_eq!(order.len(), 2);
    let answer = |programs: &mut Programs, program: &str, state: State| {
        assert!(programs.begin(Write::Install, program));
        let mut row = programs.row(program).unwrap().clone();
        row.state = state;
        programs.answered(program, Answer::Row(row));
    };
    assert_eq!(installs.next(&programs), Next::Send(order[0]));
    assert!(programs.begin(Write::Install, order[0]));
    assert_eq!(installs.next(&programs), Next::Wait, "one press, one call");
    let marks = |installs: &Installs, programs: &Programs| {
        installs
            .steps(programs)
            .into_iter()
            .map(|line| (line.mark, line.says))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        marks(&installs, &programs),
        [
            (Mark::Running, "Starting…".to_owned()),
            (Mark::Pending, "Waits its turn".to_owned())
        ]
    );
    let mut row = programs.row(order[0]).unwrap().clone();
    row.state = State::Ready;
    programs.answered(order[0], Answer::Row(row));
    assert_eq!(installs.next(&programs), Next::Send(order[1]));
    assert_eq!(installs.left(&programs), [order[1]]);
    // The second one's answer says it isn't there: it isn't asked again.
    answer(&mut programs, order[1], State::NotInstalled);
    assert_eq!(installs.next(&programs), Next::Stopped);
    assert_eq!(installs.next(&programs), Next::Stopped);
    let steps = installs.steps(&programs);
    assert_eq!((steps[0].mark, &steps[0].says[..]), (Mark::Done, "Ready"));
    assert_eq!(
        (steps[1].mark, &steps[1].says[..], steps[1].button.clone()),
        (
            Mark::Failed,
            "Something went wrong on this computer. Try again.",
            Some(Button::TryAgain)
        )
    );
    assert_eq!(installs.after(&programs), "Nothing was imported.");
    // Try again starts with the one that is left.
    let mut again = installs.again().unwrap();
    assert_eq!(again.next(&programs), Next::Send(order[1]));
    answer(&mut programs, order[1], State::Ready);
    assert_eq!(again.next(&programs), Next::Import);
    assert_eq!(finished(&order).len(), 2);
}

#[test]
fn a_run_stopped_over_its_program_is_told_from_any_other_stop() {
    let recorded = recorded("status-media-prepare-refused.json");
    let mut value = recorded["replies"][0]["import"].clone();
    let run = |value: &serde_json::Value| -> Run { serde_json::from_value(value.clone()).unwrap() };
    assert_eq!(
        nothing_came(&run(&value)),
        None,
        "stopped over an attachment"
    );
    for stop in [
        json!({"code": "harness_not_installed", "detail": {"subject": {"harness": "opencode2"}}}),
        json!({"code": "unavailable", "detail": {"code": "harness_not_installed", "subject": 7}}),
        json!({"code": "harness_not_installed"}),
    ] {
        value["rows"][1]["stopped"] = stop;
        let stopped = run(&value);
        assert_eq!(missing_of(&stopped.rows[1]), Some(OPENCODE));
        assert_eq!(nothing_came(&stopped), Some(vec![OPENCODE]));
    }
    value["state"] = json!("running");
    assert_eq!(nothing_came(&run(&value)), None, "it goes on");

    // Found missing, it counts as missing until a look since says ready.
    let scan = scan();
    let mut programs = with_pi(reply!("harness-install-made-up/status-opencode-ready"));
    let mut noted = none();
    noted.note(OPENCODE, &programs);
    let setup = set_up(&scan, &known());
    assert_eq!(off_words(&setup, &programs, &noted), Some("Checking…"));
    programs.look_now();
    let now = std::time::Instant::now();
    let ticket = programs.next_read(true, now).unwrap();
    let rows = programs.rows().unwrap().to_vec();
    programs.read_answered(ticket, Ok(rows), now);
    assert_eq!(off_words(&setup, &programs, &noted), None);
}
