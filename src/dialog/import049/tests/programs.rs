//! The import while the programs its chats run in are missing: what the
//! sheet says, and what a press on Import installs and imports, each once.

use alfonso_core::wire::harness_programs::{
    self as wire, Answer, OPENCODE, Program, Refusal, Ticket, Unread, Write,
};

use super::super::programs::{kept_out_key, need_key};
use super::super::scenes::{
    OPENCODE_FAILED, OPENCODE_INSTALLING, OPENCODE_MISSING, OPENCODE_NOT_OFFERED, OPENCODE_READY,
    beside_pi,
};
use super::*;
use crate::source::harness_programs::{self as programs_source, read_answered};

const STEP: &str = "program-opencode";

/// The sheet at `stage`, with what goes to Third-Party Harnesses written
/// down and its first status read answered with `rows`.
fn sheet(stage: Stage, rows: Vec<Program>) -> (Runtime<App>, Sent) {
    let (mut rt, sent) = window(Stage::Found, None, Watch::Run(name_conflict_run()));
    rt.update(move |s, _| {
        let held = Shown::quiet(&mut s.data.harness_programs);
        *held = programs_source::Held::default();
        held.sent = Some(Vec::new());
        opened_mut(s, crate::state::FIRST).unwrap().stage = stage;
    });
    settle(&mut rt, 4);
    status(&mut rt, Ok(rows));
    (rt, sent)
}

fn harness_calls(rt: &Runtime<App>) -> Vec<programs_source::Sent> {
    Shown::peek(&rt.state.data.harness_programs)
        .sent
        .clone()
        .unwrap()
}

/// The installations sent so far.
pub(super) fn installs(rt: &Runtime<App>) -> Vec<(Write, String)> {
    harness_calls(rt)
        .into_iter()
        .filter_map(|call| match call {
            programs_source::Sent::Write(write, program) => Some((write, program)),
            programs_source::Sent::Status(_) => None,
        })
        .collect()
}

fn reads(rt: &Runtime<App>) -> Vec<Ticket> {
    harness_calls(rt)
        .into_iter()
        .filter_map(|call| match call {
            programs_source::Sent::Status(ticket) => Some(ticket),
            programs_source::Sent::Write(..) => None,
        })
        .collect()
}

/// Answers the last status read.
pub(super) fn status(rt: &mut Runtime<App>, rows: Result<Vec<Program>, Unread>) {
    let ticket = *reads(rt).last().expect("a status read went");
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        read_answered(&mut s.data, ticket, rows, now);
    });
    settle(rt, 4);
}

pub(super) fn answered(rt: &mut Runtime<App>, answer: Answer) {
    rt.update(move |s, _| {
        s.data.harness_programs.programs.answered(OPENCODE, answer);
    });
    settle(rt, 4);
}

pub(super) fn opencode(body: &[u8]) -> Answer {
    Answer::Row(
        beside_pi(body)
            .into_iter()
            .find(|row| row.harness == OPENCODE)
            .unwrap(),
    )
}

pub(super) fn install() -> Vec<(Write, String)> {
    vec![(Write::Install, OPENCODE.to_owned())]
}

pub(super) fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .disabled
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn enter(rt: &mut Runtime<App>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
    rt.key(KeyEvent::from(Key::Enter));
    settle(rt, 4);
}

fn imports(sent: &Sent) -> usize {
    sent_of(sent, Op::CoreImportStart).len()
}

const KEPT_OUT: &str = "Your OpenCode chats can’t be brought over in this version yet. They stay as they are in OpenCode, and Alfonso will offer the import once it can.";

#[test]
fn one_press_installs_once_and_then_imports_once() {
    let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
    assert_eq!(drawn(&rt, "Install OpenCode 2 (231 MB)"), 1);
    assert_eq!(
        drawn(
            &rt,
            "The chats you picked run in it, and it isn’t on this computer."
        ),
        1
    );
    assert_eq!(drawn(&rt, "Import 5 chats"), 1, "the button's words stay");
    let above = rect_of(&rt, &need_key(OPENCODE)).unwrap();
    let about = rect_of(&rt, "import049-review-about").unwrap();
    assert!(above[1] < about[1], "the line comes first");

    enter(&mut rt, IMPORT);
    assert_eq!(installs(&rt), install());
    assert_eq!(imports(&sent), 0, "the import waits for the program");
    assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
    let allowed = crate::gate::take_authorized();
    assert_eq!(allowed.len(), 1, "one press, one operation");
    let named: Vec<Value> = allowed[0]
        .choice
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        named[0],
        json!({"method": "harness.install", "params": {"harness": "opencode"}})
    );
    assert_eq!(named.last().unwrap()["method"], "import.start");
    says(&mut rt, STEP, "Installing OpenCode 2, Starting…");

    answered(&mut rt, opencode(OPENCODE_INSTALLING));
    says(&mut rt, STEP, "Installing OpenCode 2, 84 of 231 MB");
    assert_eq!(imports(&sent), 0);
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
    settle(&mut rt, 4);
    status(&mut rt, Ok(beside_pi(OPENCODE_READY)));
    until(&mut rt, "the run", |s| {
        opened(s, crate::state::FIRST).is_some_and(|sheet| sheet.run.is_some())
    });
    settle(&mut rt, 6);
    assert_eq!(imports(&sent), 1);
    says(&mut rt, STEP, "Installing OpenCode 2, Ready");
    let step = rect_of(&rt, &row_key(STEP)).unwrap();
    let first = rect_of(&rt, &row_key("r-kb")).unwrap();
    assert!(step[1] < first[1], "the finished step stands above the run");
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!((installs(&rt), imports(&sent)), (install(), 1));
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_failed_installation_imports_nothing_and_try_again_is_its_own_press() {
    for (failure, says_why) in [
        (
            opencode(OPENCODE_FAILED),
            "The download didn’t finish. Check the internet connection, then try again.",
        ),
        (
            Answer::Refused(Refusal::of("busy", "in use", None)),
            "OpenCode 2 is in use right now. Try again in a moment.",
        ),
        (
            Answer::Refused(Refusal::of("brand_new", "Its own words.", None)),
            "OpenCode 2 couldn’t be installed. Its own words.",
        ),
    ] {
        let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
        press(&mut rt, IMPORT);
        answered(&mut rt, failure);
        says(&mut rt, STEP, &format!("Installing OpenCode 2, {says_why}"));
        assert_eq!(
            words_of(&rt, "import049-after-install").as_deref(),
            Some("Nothing was imported.")
        );
        for _ in 0..40 {
            rt.frame(0.05);
        }
        assert_eq!((installs(&rt), imports(&sent)), (install(), 0));
        assert!(sent_of(&sent, Op::ProjectRegister).is_empty());
        assert_eq!(crate::gate::take_authorized().len(), 1);

        // By keyboard: Return on the step is its Try again.
        enter(&mut rt, &row_key(STEP));
        assert_eq!(installs(&rt).len(), 2, "{says_why}");
        assert_eq!(imports(&sent), 0);
        assert_eq!(
            crate::gate::take_authorized().len(),
            1,
            "a press of its own"
        );
        answered(&mut rt, opencode(OPENCODE_READY));
        settle(&mut rt, 6);
        assert_eq!((installs(&rt).len(), imports(&sent)), (2, 1));
    }
}

#[test]
fn setup_offer_for_an_import_installation_returns_to_the_review_without_writing() {
    let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
    rt.update(|s, _| crate::dialog::setup::operator_prompt_scenes::service_setup_required(s));
    press(&mut rt, IMPORT);
    answered(
        &mut rt,
        Answer::Refused(Refusal::of(
            "operator_presence_unavailable",
            "could not ask",
            Some(&json!({"reason": "setup_required"})),
        )),
    );
    let setup = format!("import049-retry-{STEP}-setup-operator-prompt");
    super::setup_offer::finish_setup(&mut rt, &setup);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert!(rect_of(&rt, IMPORT).is_some());
    assert_eq!((installs(&rt), imports(&sent)), (install(), 0));
}

#[test]
fn try_again_goes_straight_to_the_import_once_the_program_is_ready() {
    let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
    press(&mut rt, IMPORT);
    answered(&mut rt, opencode(OPENCODE_FAILED));
    status(&mut rt, Ok(beside_pi(OPENCODE_READY)));
    assert_eq!(imports(&sent), 0, "it waits for the press");
    press(&mut rt, &row_button_key(STEP));
    settle(&mut rt, 4);
    assert_eq!((installs(&rt), imports(&sent)), (install(), 1));
}

#[test]
fn a_lost_answer_reads_once_and_installs_nothing_again() {
    for (read, ends) in [
        (Ok(beside_pi(OPENCODE_INSTALLING)), "84 of 231 MB"),
        (
            Ok(beside_pi(OPENCODE_MISSING)),
            "CortexKit didn’t answer, and nothing was installed.",
        ),
        (
            Err(Unread),
            "CortexKit didn’t answer, so OpenCode 2 may be installing already. Trying again \
             doesn’t start it twice.",
        ),
    ] {
        let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
        press(&mut rt, IMPORT);
        let before = reads(&rt).len();
        answered(&mut rt, Answer::Lost);
        assert_eq!(reads(&rt).len(), before + 1);
        status(&mut rt, read);
        says(&mut rt, STEP, &format!("Installing OpenCode 2, {ends}"));
        assert_eq!((installs(&rt), imports(&sent)), (install(), 0));
    }
}

#[test]
fn closing_while_it_installs_leaves_the_import_to_another_press() {
    let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_MISSING));
    press(&mut rt, IMPORT);
    answered(&mut rt, opencode(OPENCODE_INSTALLING));
    press(&mut rt, CLOSE);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    // It becomes ready while the sheet is closed.
    rt.update(|s, _| {
        s.data.harness_programs.programs = wire::Programs::shown(beside_pi(OPENCODE_READY));
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(imports(&sent), 0, "no import without the sheet");
    rt.update(open);
    settle(&mut rt, 6);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert!(rect_of(&rt, &need_key(OPENCODE)).is_none(), "the line went");
    assert_eq!(imports(&sent), 0, "opening it starts nothing");
    press(&mut rt, IMPORT);
    assert_eq!((installs(&rt), imports(&sent)), (install(), 1));
}

#[test]
fn chats_whose_program_cant_be_installed_cant_be_picked_and_the_rest_can() {
    let (mut rt, sent) = sheet(Stage::Chats, beside_pi(OPENCODE_NOT_OFFERED));
    assert_eq!(
        drawn(&rt, KEPT_OUT),
        1,
        "the line stands where the chats are picked"
    );
    assert_eq!(
        words_of(&rt, "import049-about").as_deref(),
        Some("2 chats picked in 2 projects")
    );
    assert!(rect_of(&rt, "import049-remembered").is_none());
    // Select all doesn't reach them either.
    press(&mut rt, SELECT_ALL);
    assert_eq!(
        words_of(&rt, "import049-about").as_deref(),
        Some("3 chats picked in 2 projects")
    );
    press(&mut rt, DESELECT_ALL);
    enter(&mut rt, SELECT_ALL);
    press(&mut rt, NEXT);
    until(&mut rt, "the first project", |s| {
        stage(s) == Some(Stage::Project(0))
    });
    let chats: Vec<String> = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .setup
        .projects
        .iter()
        .flat_map(|project| &project.alfonsos)
        .map(|one| one.chat.harness.clone())
        .collect();
    assert_eq!(chats, ["pi", "pi", "pi"]);
    rt.update(|s, _| opened_mut(s, crate::state::FIRST).unwrap().stage = Stage::Review);
    settle(&mut rt, 4);
    assert!(
        rect_of(&rt, &kept_out_key(OPENCODE)).is_none(),
        "nothing was taken away on Review"
    );
    assert!(!disabled(&rt, IMPORT));
    assert_eq!((installs(&rt).len(), imports(&sent)), (0, 0));
}

#[test]
fn with_no_chat_left_the_lines_say_why_and_nothing_can_be_picked() {
    let rows = wire::status(OPENCODE_NOT_OFFERED).unwrap();
    let (mut rt, _) = sheet(Stage::Found, rows);
    assert!(!disabled(&rt, NEXT), "the next page says why");
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Chats));
    assert_eq!(drawn(&rt, KEPT_OUT), 1);
    assert_eq!(drawn(&rt, &KEPT_OUT.replace("OpenCode", "Pi")), 1);
    assert_eq!(
        drawn(
            &rt,
            "What your agents remembered stays in Legacy Magic Context until then."
        ),
        1
    );
    assert_eq!(
        words_of(&rt, "import049-about").as_deref(),
        Some(chats::NONE_PICKED)
    );
    assert!(disabled(&rt, NEXT));
    assert_eq!(focused(&rt).as_deref(), Some(BACK));
}

/// The status said nothing until Review: the chats leave it there, with the
/// line, and the others still go.
#[test]
fn review_says_what_it_took_away_and_imports_the_rest() {
    let (mut rt, sent) = sheet(Stage::Review, beside_pi(OPENCODE_NOT_OFFERED));
    assert_eq!(drawn(&rt, KEPT_OUT), 1);
    assert_eq!(drawn(&rt, "Import 2 chats"), 1);
    press(&mut rt, IMPORT);
    let starts = sent_of(&sent, Op::CoreImportStart);
    assert_eq!(starts.len(), 1);
    assert!(!starts[0].to_string().contains("opencode2"));
    assert!(installs(&rt).is_empty());
}

#[test]
fn with_nothing_left_review_keeps_import_off() {
    let rows = wire::status(OPENCODE_NOT_OFFERED).unwrap();
    let (mut rt, sent) = sheet(Stage::Review, rows);
    assert!(disabled(&rt, IMPORT));
    assert_eq!(
        words_of(&rt, "import049-foot-note").as_deref(),
        Some(chats::NONE_PICKED)
    );
    rt.update(|s, tx| {
        let shown = review_models(s, opened(s, tx.window_key()).unwrap());
        import(s, tx, &shown);
    });
    settle(&mut rt, 3);
    enter(&mut rt, BACK);
    assert_eq!(stage(&rt.state), Some(Stage::Chats));
    assert_eq!((installs(&rt).len(), imports(&sent)), (0, 0));
}

/// Review reads the status as it comes into sight and again on the way back
/// to it, and Import waits for the first answer.
#[test]
fn review_looks_again_each_time_and_waits_for_the_first_answer() {
    let (mut rt, sent) = window(Stage::Project(1), None, Watch::Run(name_conflict_run()));
    rt.update(|s, _| {
        let held = Shown::quiet(&mut s.data.harness_programs);
        *held = programs_source::Held::default();
        held.sent = Some(Vec::new());
    });
    settle(&mut rt, 4);
    assert!(reads(&rt).is_empty());
    press(&mut rt, NEXT);
    assert_eq!(stage(&rt.state), Some(Stage::Review));
    assert_eq!(reads(&rt).len(), 1);
    assert!(disabled(&rt, IMPORT));
    assert_eq!(
        words_of(&rt, "import049-foot-note").as_deref(),
        Some("Checking…")
    );
    enter(&mut rt, IMPORT);
    assert_eq!(imports(&sent), 0);
    // A service that can't say leaves the import as it always was.
    status(&mut rt, Err(Unread));
    assert!(!disabled(&rt, IMPORT));
    assert_eq!(focused(&rt).as_deref(), Some(IMPORT), "the keyboard stayed");
    press(&mut rt, BACK);
    press(&mut rt, NEXT);
    assert_eq!(reads(&rt).len(), 2);
    status(&mut rt, Ok(beside_pi(OPENCODE_MISSING)));
    assert!(rect_of(&rt, &need_key(OPENCODE)).is_some());
}

/// A run in which every chat stopped at `prepare` because its program isn't
/// there, made from the scenes' run.
fn stopped_for(state: &str, all: bool) -> Value {
    let mut run = name_conflict_run();
    run["state"] = json!(state);
    for (at, row) in run["rows"].as_array_mut().unwrap().iter_mut().enumerate() {
        if row["kind"] == "project" || (!all && at == 1) {
            continue;
        }
        row["state"] = json!("failed");
        row["agentId"] = Value::Null;
        row["step"] = json!("prepare");
        row["stopped"] = json!({
            "code": "harness_not_installed", "message": "not worded for people",
            "retryable": true,
            "detail": {"subject": {"harness": row["chat"]["harness"]}},
        });
    }
    run
}

#[test]
fn an_import_that_found_no_program_goes_back_to_review_with_the_line() {
    let watch = Arc::new(Mutex::new(Watch::Run(stopped_for("stopped", true))));
    let (mut rt, sent) = window_following(Stage::Review, None, watch.clone());
    press(&mut rt, IMPORT);
    until(&mut rt, "Review again", |s| stage(s) == Some(Stage::Review));
    settle(&mut rt, 4);
    assert_eq!(imports(&sent), 1);
    assert_eq!(drawn(&rt, KEPT_OUT), 1);
    assert!(disabled(&rt, IMPORT));

    // With one chat ready the run stays, and the row says it.
    *watch.lock().unwrap() = Watch::Run(stopped_for("stopped", false));
    let (mut rt, _) = window_following(Stage::Review, None, watch);
    press(&mut rt, IMPORT);
    until(&mut rt, "the run", |s| {
        opened(s, crate::state::FIRST).is_some_and(|sheet| sheet.run.is_some())
    });
    settle(&mut rt, 6);
    assert_eq!(stage(&rt.state), Some(Stage::Import));
    let hook = label_of(&rt, &row_key("r-hook")).unwrap();
    assert!(hook.ends_with(KEPT_OUT), "{hook}");
    assert!(rect_of(&rt, &row_button_key("r-hook")).is_none());
    assert!(rect_of(&rt, &row_button_key("r-ledger")).is_some());
}

/// A window drawn for a picture installs and imports nothing.
#[test]
fn a_picture_installs_nothing() {
    for (name, show) in super::super::scenes::SCENES {
        if !name.starts_with("import049-program-") {
            continue;
        }
        let mut rt = window_of((1100., 760.));
        let sent = Sent::default();
        let recorded = sent.clone();
        rt.update(move |s, _| {
            Shown::quiet(&mut s.data.harness_programs).sent = Some(Vec::new());
            let recorded = recorded.clone();
            show(s);
            Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
                recorded.lock().unwrap().push((op, params.clone()));
                answer(op, params, &Watch::Unknown)
            }));
        });
        settle(&mut rt, 4);
        if let Some(button) = [IMPORT.to_owned(), row_button_key(STEP)]
            .iter()
            .find_map(|key| rect_of(&rt, key))
        {
            click(&mut rt, button);
        }
        settle(&mut rt, 6);
        assert!(installs(&rt).is_empty(), "{name}");
        assert_eq!(imports(&sent), 0, "{name}");
        assert!(sent_of(&sent, Op::ProjectRegister).is_empty(), "{name}");
    }
}
