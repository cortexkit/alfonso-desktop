//! What a person sees of what CortexKit service 0.25.37 says: the list of
//! what an earlier setup left undone, when it is read, and the
//! administrator's question with headings.

use alfonso_core::panes::settings::{FINISH_SETUP, UNFINISHED};
use alfonso_core::stack::Unfinished;

use super::*;
use crate::panes::settings::{SETUP_FINISH as FINISH, setup_button_key};

fn page(rows: Vec<Unfinished>) -> Runtime<App> {
    let mut rt = with(scenes::settings_setup);
    rt.update(move |s, _| *s.data.unfinished = rows);
    settle(&mut rt, 3);
    rt
}

/// The next setup start plays the first `lines` lines of `stdout`.
fn record(rt: &mut Runtime<App>, stdout: &'static str, lines: usize, exit: Option<i32>) {
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout,
            lines,
            exit,
        })
    });
}

#[test]
fn the_setup_page_names_what_is_unfinished_and_finishes_it_through_setup() {
    let mut rt = page(scenes::left_undone());
    for words in [
        UNFINISHED,
        "Verify it's you",
        "CortexKit can't ask whether it's you on this computer",
        "Saved keys",
        "Your Fonsos' commands can't use your saved keys.",
        FINISH_SETUP,
        "Run setup again",
    ] {
        assert!(shows(&rt, words), "missing {words:?}");
    }
    // One button for all of it, and it starts the same setup as the page's
    // own: a press the gate doesn't admit starts nothing.
    tap(&mut rt, FINISH);
    assert!(!sheet_open(&rt));
    admit(&mut rt);
    let _ = authorized();
    record(&mut rt, scenes::ALL_THREE, 3, None);
    tap(&mut rt, FINISH);
    wait_for(&mut rt, "Install CortexKit?");
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );
}

#[test]
fn only_the_missing_identity_check_opens_the_one_part_question() {
    use super::super::operator_prompt_scenes as cut;
    let mut rows = scenes::left_undone();
    rows.push(Unfinished {
        component: "recovery_key".into(),
        name: "Recovery key".into(),
        text: "Open Sign-ins & keys to make a recovery key.".into(),
        in_setup: false,
    });
    let mut rt = page(rows);
    let key = setup_button_key(Entry::OperatorPrompt);
    assert!(rect_of(&rt, key).is_none());
    rt.update(|s, _| scenes::service_setup_required(s));
    wait_for(&mut rt, "Set up “Verify it’s you”…");
    assert!(rect_of(&rt, FINISH).is_none());
    assert!(rect_of(&rt, setup_button_key(Entry::RunAgain)).is_some());
    assert!(shows(&rt, "Recovery key"));
    tap(&mut rt, key);
    assert!(!sheet_open(&rt));
    admit(&mut rt);
    let _ = authorized();
    record(&mut rt, cut::done(), cut::QUESTION_LINES, None);
    tap(&mut rt, key);
    assert!(sheet_open(&rt));
    assert_eq!(
        authorized(),
        [("setup.start", "operator_prompt".into(), String::new())]
    );
    assert_eq!(
        rt.state.setup_run.invoked,
        Some(alfonso_core::setup::inputs::Ck::Installed)
    );
    assert!(!shows(&rt, "Install CortexKit?"));
    assert!(shows(&rt, "One thing that only an administrator can allow"));
    assert!(inputs(&mut rt).is_empty());
}

#[test]
fn the_full_plan_stays_available_for_other_unfinished_components() {
    let mut rows = scenes::left_undone();
    rows.push(Unfinished {
        component: "synapse".into(),
        name: "Search".into(),
        text: "Missing model".into(),
        in_setup: true,
    });
    let mut rt = page(rows);
    rt.update(|s, _| scenes::service_setup_required(s));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, FINISH).is_some());
    assert!(rect_of(&rt, setup_button_key(Entry::OperatorPrompt)).is_none());
    assert!(rt.state.setup_run.invocation.is_none());
}

#[test]
fn only_what_setup_takes_up_offers_setup_and_an_empty_list_says_nothing() {
    let mut elsewhere = scenes::left_undone();
    for row in &mut elsewhere {
        row.in_setup = false;
    }
    let rt = page(elsewhere.clone());
    assert!(shows(&rt, UNFINISHED) && shows(&rt, "Saved keys"));
    assert!(rect_of(&rt, FINISH).is_none());
    elsewhere[1].in_setup = true;
    assert!(rect_of(&page(elsewhere), FINISH).is_some(), "one is enough");

    let rt = page(Vec::new());
    assert!(!shows(&rt, UNFINISHED));
    assert!(rect_of(&rt, FINISH).is_none());
    assert!(rect_of(&rt, setup_button_key(Entry::RunAgain)).is_some());
}

fn reads(rt: &Runtime<App>) -> usize {
    rt.state.unfinished.reads.unwrap()
}

/// `ck` starts programs to look for what is unfinished, so it is asked only
/// when the page opens, when a setup is through, and when Setup closes.
#[test]
fn what_is_unfinished_is_read_when_the_page_opens_and_after_setup() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| s.unfinished.reads = Some(0));
    settle(&mut rt, 3);
    assert_eq!(reads(&rt), 0, "no other page asks");
    rt.update(|s, _| scenes::settings_setup(s));
    settle(&mut rt, 5);
    assert_eq!(reads(&rt), 1, "once for a visit");
    rt.update(|s, _| s.unfinished.plays(Some(scenes::left_undone())));
    wait_for(&mut rt, "Saved keys");

    // While setup is at work, `ck` can't say. Its end asks, and the rows stand
    // on Setup's last page.
    admit(&mut rt);
    let question = scenes::NOT_NOW.lines().count() - 3;
    record(&mut rt, scenes::NOT_NOW, question, None);
    tap(&mut rt, setup_button_key(Entry::RunAgain));
    assert!(sheet_open(&rt));
    assert_eq!(reads(&rt), 1);
    advance(&mut rt, scenes::NOT_NOW, question, usize::MAX, Some(0));
    settle(&mut rt, 3);
    assert_eq!(reads(&rt), 2);
    assert!(shows(
        &rt,
        "Saved keys · Your Fonsos' commands can't use your saved keys."
    ));
    // An answer that says nothing leaves what was shown.
    rt.update(|s, _| s.unfinished.plays(None));
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.unfinished.len(), 2);

    press(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert!(!sheet_open(&rt));
    assert_eq!(reads(&rt), 3, "closing Setup asks again");
    rt.update(|s, _| s.unfinished.plays(Some(Vec::new())));
    settle(&mut rt, 3);
    assert!(!shows(&rt, UNFINISHED));
    assert_eq!(reads(&rt), 3);
}

/// Where the first text with `words` stands, in sight or not.
fn top(rt: &Runtime<App>, words: &str) -> f32 {
    rt.elements()
        .iter()
        .find(|el| el.text.as_ref().is_some_and(|text| text.contains(words)))
        .unwrap_or_else(|| panic!("{words:?} isn't on the page"))
        .rect[1]
}

#[test]
fn the_administrators_question_scrolls_and_its_part_says_what_goes_on() {
    let rt = open("setup-headings");
    let heading = top(&rt, "2. Let Alfonso work");
    assert!(top(&rt, "Before something important") < heading);
    assert!(heading < top(&rt, "One Linux setting keeps other programs"));

    let mut rt = window_of((900., 420.));
    rt.update(|s, _| scenes::show(s, "setup-headings"));
    settle(&mut rt, 4);
    let last = "Setup installs bubblewrap";
    assert!(!shows(&rt, last), "the page is longer than the window");
    for _ in 0..6 {
        press(&mut rt, Key::PageDown);
        settle(&mut rt, 10);
    }
    assert!(shows(&rt, last));

    // While setup works on the part, its row says the newest text alone.
    let mut rt = open("setup-headings");
    let count = scenes::ALL_THREE.lines().count();
    let waiting = "Waiting for the administrator's password.";
    let installing = "Installing bubblewrap. This can take a few minutes.";
    let mut said = Vec::new();
    for line in 14..count {
        advance(&mut rt, scenes::ALL_THREE, line, line + 1, None);
        settle(&mut rt, 2);
        assert!(!(shows(&rt, waiting) && shows(&rt, installing)));
        for text in [waiting, installing] {
            if shows(&rt, text) && said.last() != Some(&text) {
                said.push(text);
            }
        }
    }
    assert_eq!(said, [waiting, installing]);
}

/// The notice about an older part stands on the plan's page, and the parts
/// list follows the update.
#[test]
fn an_old_part_is_updated_on_the_plans_page() {
    let mut rt = open("setup-update-first");
    let count = scenes::UPDATE_FIRST.lines().count();
    let mut said = Vec::new();
    for line in 3..count {
        advance(&mut rt, scenes::UPDATE_FIRST, line, line + 1, None);
        settle(&mut rt, 2);
        for text in ["Checking that every part works", "Updated"] {
            if shows(&rt, text) && !said.contains(&text) {
                said.push(text);
            }
        }
    }
    assert_eq!(said, ["Checking that every part works", "Updated"]);
    assert!(shows(&rt, "CortexKit is set up"));
    let older = open("setup-full-install");
    assert!(
        !shows(&older, "Settings protection"),
        "an older service says nothing of it, so nothing is shown"
    );
}
