//! The pages over what setup says from CortexKit service 0.25.37 on.

use super::*;

const ALL_THREE: &str = fixture!("ck-setup-stream-v1/operator-prompt-all-three.jsonl");
const NOT_NOW: &str = fixture!("ck-setup-stream-v1/operator-prompt-saved-keys-not-now.jsonl");
const NOBODY_TO_ASK: &str = fixture!("ck-setup-stream-v1/protection-nobody-to-ask.jsonl");

/// The administrator's question of a recorded run.
fn asked(stdout: &str) -> Question {
    let mut questions =
        stdout
            .lines()
            .filter_map(|line| match decode_line(line.as_bytes()).unwrap().event {
                crate::setup::Event::Question(question) => Some(question),
                _ => None,
            });
    questions
        .find(|question| question.kind == QuestionKind::OperatorPrompt)
        .expect("the run asks for the administrator")
}

fn headings(question: &Question) -> Vec<Option<&str>> {
    passages(question)
        .iter()
        .map(|passage| passage.heading)
        .collect()
}

#[test]
fn the_administrators_question_keeps_each_text_under_its_heading() {
    let mut question = asked(ALL_THREE);
    let three = [
        None,
        Some("1. Ask whether it's you"),
        Some("2. Let Alfonso work"),
        Some("3. Keep commands within their limits"),
    ];
    // Whether `ck` marks them or not.
    for places in [None, Some(vec![1, 3, 5])] {
        question.headings = places;
        assert_eq!(headings(&question), three);
        assert!(passages(&question).iter().all(|one| one.lines.len() == 1));
    }
    // What `ck` marks counts, and nothing else.
    question.headings = Some(vec![3]);
    assert_eq!(headings(&question), [None, Some("2. Let Alfonso work")]);
    assert_eq!(passages(&question)[0].lines.len(), 3);
    question.headings = Some(Vec::new());
    assert_eq!(headings(&question), [None]);

    // One thing has a heading without a number.
    let one = asked(NOT_NOW);
    assert_eq!(
        headings(&one),
        [None, Some("Let commands use your saved keys")]
    );
    // The tagged `operator-prompt-done` marks its one heading now too.
    let done = asked(fixture!("ck-setup-stream-v1/operator-prompt-done.jsonl"));
    assert_eq!(headings(&done), [None, Some("Ask whether it's you")]);
    // A service that sends no `headings` and only sentence-ended lines has
    // none guessed, and another question kind is never guessed at.
    let mut older = done;
    older.headings = None;
    older.body = vec!["Intro.".into(), "Details.".into()];
    assert_eq!(headings(&older), [None]);
    older.kind = QuestionKind::Computer;
    assert_eq!(headings(&older), [None]);
}

fn row(component: &str, name: &str) -> Unfinished {
    Unfinished {
        component: component.into(),
        name: name.into(),
        text: format!("{name} is missing."),
        in_setup: true,
    }
}

fn names<'a>(rows: &[(&'a str, String)]) -> Vec<&'a str> {
    rows.iter().map(|(name, _)| *name).collect()
}

#[test]
fn the_last_page_names_each_missing_thing_once() {
    // A part left for later says nothing on the page, so `ck`'s list does.
    let state = replay(NOT_NOW, usize::MAX);
    let before = missing(&state, &[]).len();
    let list = [
        row("operator_prompt", "Verify it's you"),
        row("operator_prompt", "Saved keys"),
    ];
    let rows = missing(&state, &list);
    assert_eq!(names(&rows)[before..], ["Verify it's you", "Saved keys"]);
    assert_eq!(rows.last().unwrap().1, "Saved keys is missing.");

    // A part that is limited says so itself, and the recovery key stands
    // among the follow-ups.
    let state = replay(NOBODY_TO_ASK, usize::MAX);
    let list = [
        row("operator_prompt", "Saved keys"),
        row("recovery_key", "Recovery key"),
        row("synapse", "Search by meaning"),
    ];
    assert_eq!(
        names(&missing(&state, &list)),
        ["Verify it's you", "Search by meaning"]
    );
}

#[test]
fn the_last_page_says_how_settings_protection_stands() {
    let line = |stdout: &str| protection_line(&replay(stdout, usize::MAX));
    assert_eq!(
        line(fixture!("ck-setup-stream-v1/protection-on.jsonl")).as_deref(),
        Some("Settings protection is on: changes to important settings ask you first.")
    );
    assert_eq!(
        line(NOBODY_TO_ASK).as_deref(),
        Some("Settings protection is off. Nobody can be asked on this computer yet.")
    );
    assert_eq!(line(FULL), None, "an older service says nothing of it");
}

#[test]
fn an_old_part_is_updated_first_and_a_failed_update_says_why() {
    const FIRST: &str = fixture!("ck-setup-stream-v1/update-first.jsonl");
    let plan = replay(FIRST, 3);
    let Step::Plan { question, .. } = step(&plan, None) else {
        panic!("the plan comes first")
    };
    assert_eq!(
        passages(question)[0].lines,
        [
            "The Credential Vault on this computer has version 0.4.0. Setup updates it to 0.8.0 first, then goes on."
        ]
    );
    // The part's row follows the update's words, and setup goes on after it.
    let vault = |lines: usize| {
        let state = replay(FIRST, lines);
        let part = state.parts.iter().find(|p| p.plan.component == "claustrum");
        part_line(part.unwrap(), standing(&state))
    };
    assert_eq!(vault(3), "Would update 0.4.0 → 0.8.0");
    let said: Vec<String> = (4..FIRST.lines().count()).map(vault).collect();
    assert!(said.contains(&"Checking that every part works".to_owned()));
    assert!(said.contains(&"Updated".to_owned()));
    assert_eq!(step(&replay(FIRST, usize::MAX), None), Step::Done);

    let failed = replay(
        fixture!("ck-setup-stream-v1/update-first-failed.jsonl"),
        usize::MAX,
    );
    let shown = step(&failed, None);
    let Step::PartFailed(part) = &shown else {
        panic!("the update's part failed")
    };
    assert_eq!(
        failure_line(part, &failed),
        failed.error.as_ref().map(|error| error.sentence.as_str())
    );
    assert!(failure_line(part, &failed).unwrap().contains("try again"));
    assert_eq!(
        foot(&shown, false, true).buttons.last().unwrap().act,
        Act::TryAgain
    );
    // Without an error of its own, a failed part still says what it said.
    let older = replay(fixture!("ck-setup-stream-v1/failed-part.jsonl"), usize::MAX);
    let Step::PartFailed(part) = step(&older, None) else {
        panic!("a part failed")
    };
    assert_eq!(failure_line(part, &older), part.text.as_deref());
}
