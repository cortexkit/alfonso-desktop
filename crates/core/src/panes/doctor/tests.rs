use serde_json::{Value, json};

use super::*;
use crate::doctor::{Mode, decode_line};

macro_rules! sample {
    ($name:literal) => {
        sample!("ck-doctor-stream-v1", $name)
    };
    ($set:literal, $name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../../fixtures/",
                $set,
                "/check/",
                $name,
                ".stdout.jsonl"
            )),
        )
    };
}

const SAMPLES: [(&str, &str); 8] = [
    sample!("healthy"),
    sample!("findings"),
    sample!("no-checks"),
    sample!("daemon-down"),
    sample!("explains-from"),
    sample!("repeated-key"),
    sample!("refusal"),
    sample!("reader"),
];

macro_rules! pretag {
    ($($name:literal),+ $(,)?) => {
        [$(sample!("ck-doctor-stream-v1-0.25.69", $name)),+]
    };
}

const PRETAG: [(&str, &str); 9] = pretag![
    "healthy",
    "findings",
    "no-checks",
    "daemon-down",
    "explains-from",
    "repeated-key",
    "refusal",
    "reader",
    "module-advice",
];

fn sample(name: &str) -> &'static str {
    SAMPLES.iter().find(|(n, _)| *n == name).unwrap().1
}

fn replay(lines: impl IntoIterator<Item = &'static str>) -> CheckState {
    let mut state = CheckState::default();
    for line in lines {
        state.apply(decode_line(Mode::Check, line.as_bytes()));
    }
    state
}

/// A time of day as the window words a moment of today.
fn at(hour: u32, minute: u32) -> String {
    format!("{hour:02}:{minute:02}")
}

fn draw(state: &CheckState) -> View {
    view(state, None, &CalledFrom::CommandList, Some(at(10, 24)))
}

fn cards(results: &Results) -> Vec<&Card> {
    results
        .rows
        .iter()
        .filter_map(|r| match r {
            Row::Card(card) => Some(card),
            Row::Fold(_) => None,
        })
        .collect()
}

fn folds(results: &Results) -> Vec<&FoldRow> {
    results
        .rows
        .iter()
        .filter_map(|r| match r {
            Row::Fold(fold) => Some(fold),
            Row::Card(_) => None,
        })
        .collect()
}

#[test]
fn each_pinned_check_draws_its_words_and_rows() {
    let cases: [(_, _, &[_], &[_]); 8] = [
        ("healthy", "Nothing needs attention", &[], &[Fold::Fine]),
        (
            "findings",
            "3 things need attention",
            &["ck/disk.low_space", "vault/cache.bad", "vault/index.stale"],
            &[Fold::Fine, Fold::NotChecked],
        ),
        (
            "no-checks",
            "Nothing needs attention",
            &[],
            &[Fold::Fine, Fold::NoChecks],
        ),
        (
            "daemon-down",
            "1 thing needs attention",
            &["ck/daemon.unreachable"],
            &[Fold::Fine],
        ),
        (
            "explains-from",
            "1 thing needs attention",
            &["vault/cache.bad"],
            &[Fold::Fine],
        ),
        (
            "repeated-key",
            "2 things need attention",
            &["vault/cache.bad", "vault/cache.bad~2"],
            &[Fold::Fine],
        ),
        ("reader", "Nothing needs attention", &[], &[]),
        (
            "module-advice",
            "1 thing needs attention",
            &["vault/store.damaged"],
            &[Fold::Fine],
        ),
    ];
    for ((name, stdout), pretag) in SAMPLES
        .into_iter()
        .map(|case| (case, false))
        .chain(PRETAG.into_iter().map(|case| (case, true)))
    {
        let state = replay(stdout.lines());
        if name == "refusal" {
            assert!(matches!(
                draw(&state).body,
                Body::CantRun { kept: None, .. }
            ));
            continue;
        }
        let (_, count, keys, sections) = cases.iter().copied().find(|case| case.0 == name).unwrap();
        let from = match name {
            "daemon-down" => CalledFrom::CantReach,
            "explains-from" => CalledFrom::RefusedMessage {
                alfonso: "vault".into(),
                at: Some(at(10, 12)),
            },
            _ => CalledFrom::CommandList,
        };
        let rendered = view(&state, None, &from, Some(at(10, 24)));
        assert_eq!(
            rendered.quiet.as_deref(),
            Some(if name == "reader" {
                "checked at 10:24"
            } else {
                "Example computer · checked at 10:24"
            }),
            "{name}"
        );
        assert_eq!(rendered.body.heading(), Some("WHAT THE DOCTOR FOUND"));
        let results = rendered.body.results().unwrap();
        assert_eq!(results.count, count, "{name}");
        let cards = cards(results);
        let folds = folds(results);
        assert_eq!(
            cards
                .iter()
                .map(|card| card.key.as_str())
                .collect::<Vec<_>>(),
            keys,
            "{name}"
        );
        assert_eq!(
            folds.iter().map(|fold| fold.kind).collect::<Vec<_>>(),
            sections,
            "{name}"
        );
        match name {
            "healthy" => assert_eq!(
                folds[0].quiet,
                "CortexKit service running \u{b7} 1 module running \u{b7} 0 notes"
            ),
            "findings" => {
                assert_eq!(cards[0].mark, Mark::Warning);
                assert_eq!(
                    cards[1].mark.label(&cards[1].sentence),
                    "Needs attention: vault: The cache could not be read."
                );
                assert_eq!(cards[1].fix_class, Some(FixClass::Risky));
                assert_eq!(cards[2].fix_class, Some(FixClass::Safe));
                assert_eq!(
                    cards[1].fix_note.as_deref(),
                    Some("Reset the fixture state.")
                );
                assert_eq!(cards[2].fix_note, cards[1].fix_note);
                assert_eq!(cards[1].commands[0].label, "Run");
                assert_eq!(cards[1].commands[0].command, "ck doctor --fix");
                let mut fine = vec![
                    "CortexKit service running",
                    "4 modules running",
                    if pretag { "3 notes" } else { "1 note" },
                    "vault checked: 1 note",
                    "You have ck 1.0.0 installed.",
                ];
                if pretag {
                    fine.extend(["This computer can't ask \"Verify it's you\" yet, so it can't approve changes."; 2]);
                }
                fine.push("vault: The last backup is ready.");
                assert_eq!(folds[0].lines, fine);
                assert_eq!(
                    folds[1].lines,
                    [
                        "crashed: The check exited without a report.",
                        "interrupted: The check was interrupted.",
                        "timeout: The check exceeded its deadline."
                    ]
                );
                assert_eq!(folds[1].quiet, "3 parts couldn’t be checked.");
            }
            "no-checks" => {
                assert_eq!(
                    folds[1].quiet,
                    "1 part of CortexKit has no checks of its own yet."
                );
                assert_eq!(folds[1].lines, ["example"]);
            }
            "daemon-down" => {
                assert_eq!(
                    rendered.called_from.as_deref(),
                    Some(
                        "Called from the notice that Alfonso can’t reach CortexKit on this computer."
                    )
                );
                assert_eq!(cards[0].sentence, "The CortexKit service didn't answer.");
                assert_eq!(cards[0].explanation, None);
                assert_eq!(folds[0].lines, ["1 note", "The local backup is ready."]);
            }
            "explains-from" => {
                assert_eq!(
                    rendered.called_from.as_deref(),
                    Some(
                        "Called from your message to vault, which this computer refused at 10:12."
                    )
                );
                assert_eq!(
                    cards[0].explanation.as_deref(),
                    Some("This is why your message to vault was refused.")
                );
                let unreachable = view(&state, None, &CalledFrom::CantReach, None);
                let Row::Card(card) = &unreachable.body.results().unwrap().rows[0] else {
                    panic!("expected a card")
                };
                assert_eq!(
                    card.explanation.as_deref(),
                    Some("This is why Alfonso shows nothing.")
                );
            }
            "repeated-key" => {
                assert_eq!(
                    cards[1].sentence,
                    "vault: The second cache could not be read."
                );
                assert!(
                    cards
                        .iter()
                        .all(|c| c.fix_class.is_none() && c.fix_note.is_none())
                );
            }
            "module-advice" => {
                assert_eq!(
                    cards[0].detail.as_deref(),
                    Some(
                        "The store can't be read, so nothing in it can be used.\nIf you have no backup, move it aside. The vault then starts with an empty one."
                    )
                );
                assert_eq!(
                    cards[0].terminal_instruction(),
                    Some("Run these in a terminal, one after the other:")
                );
                assert_eq!(cards[0].steps[0], "ck module stop vault");
                assert_eq!(cards[0].steps[2], "ck module start vault");
                assert!(cards[0].commands.is_empty());
            }
            _ => {}
        }
    }
}

fn checking_ids(view: &View) -> Vec<&str> {
    let Body::Checking(groups) = &view.body else {
        return Vec::new();
    };
    groups
        .iter()
        .flat_map(|g| std::iter::once(g).chain(&g.failures))
        .map(|g| g.id.as_str())
        .collect()
}

#[test]
fn every_sample_prefix_preserves_the_relative_order_of_drawn_groups() {
    for (name, stdout) in SAMPLES.into_iter().chain(PRETAG) {
        let mut state = CheckState::default();
        let mut previous = draw(&state);
        for (i, line) in stdout.lines().enumerate() {
            state.apply(decode_line(Mode::Check, line.as_bytes()));
            let current = draw(&state);
            let before = checking_ids(&previous);
            let after = checking_ids(&current);
            assert_eq!(
                before
                    .iter()
                    .filter(|id| after.contains(id))
                    .collect::<Vec<_>>(),
                after
                    .iter()
                    .filter(|id| before.contains(id))
                    .collect::<Vec<_>>(),
                "{name} after line {}",
                i + 1
            );
            let mut ended = state.clone();
            ended.process_ended(Some(1));
            let _ = draw(&ended);
            previous = current;
        }
    }
}

#[test]
fn checking_groups_follow_start_not_arrivals() {
    let lines = sample("findings").lines().collect::<Vec<_>>();
    let state = replay([lines[0], lines[6], lines[4], lines[3], lines[1]]);
    let rendered = draw(&state);
    assert_eq!(
        checking_ids(&rendered),
        ["install", "service", "daemon", "disk", "update", "modules"],
        "checking rows follow start order, not arrival order"
    );
    let state = replay(lines.iter().take(23).copied());
    let Body::Checking(rows) = draw(&state).body else {
        panic!("expected checking")
    };
    assert_eq!(rows[2].quiet.as_deref(), Some("CortexKit service running"));
    assert_eq!(rows[5].progress.as_deref(), Some("3 of 4"));
    assert_eq!(
        rows[5]
            .failures
            .iter()
            .map(|g| (g.id.as_str(), g.mark))
            .collect::<Vec<_>>(),
        [
            ("module:crashed", Mark::Warning),
            ("module:timeout", Mark::Warning)
        ]
    );
}

#[test]
fn a_stopped_check_never_counts_a_summary_as_a_finding() {
    let mut state = replay(sample("findings").lines().take(20));
    state.process_ended(Some(1));
    let rendered = draw(&state);
    let results = rendered.body.results().unwrap();
    assert_eq!(
        results.count, "1 thing needs attention",
        "summary sentences are not findings in partial results"
    );
    assert_eq!(cards(results).len(), 1);
}

#[test]
fn failed_check_forms_keep_only_what_the_check_actually_found() {
    let mut state = CheckState::default();
    assert_eq!(draw(&state).quiet.as_deref(), Some("checking…"));
    let paths = vec!["test/cmd/ck".to_owned(), "test/bin/ck".to_owned()];
    let missing = view(
        &state,
        Some(StartFailure::NotFound(&paths)),
        &CalledFrom::CommandList,
        None,
    );
    assert!(missing.quiet.is_none());
    let Body::CantRun { notice, kept: None } = missing.body else {
        panic!("expected no program")
    };
    assert_eq!(
        notice.sentence,
        "CortexKit’s ck program isn’t on this computer where Alfonso looks for it."
    );
    assert_eq!(notice.paths, paths);
    let cant_start = view(
        &state,
        Some(StartFailure::CantStart(&paths[0])),
        &CalledFrom::CommandList,
        None,
    );
    assert!(cant_start.quiet.is_none());
    let Body::CantRun { notice, kept: None } = cant_start.body else {
        panic!("expected failed start")
    };
    assert_eq!(
        notice.sentence,
        "CortexKit’s ck program is on this computer but couldn’t be started."
    );
    assert_eq!(notice.paths, [paths[0].as_str()]);
    state.process_ended(Some(2));
    let older = draw(&state);
    assert!(older.quiet.is_none());
    let Body::CantRun { notice, kept: None } = older.body else {
        panic!("expected older ck")
    };
    assert_eq!(notice.sentence, "The doctor needs a newer CortexKit.");
    assert_eq!(notice.command.unwrap().command, "ck upgrade");

    let refused = draw(&replay(sample("refusal").lines()));
    assert!(refused.quiet.is_none());
    let Body::CantRun { notice, kept: None } = refused.body else {
        panic!("expected refusal")
    };
    assert_eq!(
        notice.sentence,
        "The --from file is not a valid ck.doctor.from/v1 object."
    );

    let mut state = replay(sample("findings").lines().take(20));
    state.process_ended(Some(1));
    let stopped = draw(&state);
    assert_eq!(stopped.quiet.as_deref(), Some("Example computer"));
    let Body::CantRun {
        notice,
        kept: Some(kept),
    } = stopped.body
    else {
        panic!("expected interrupted results")
    };
    assert_eq!(notice.sentence, "The doctor stopped before it finished.");
    assert_eq!(cards(&kept)[0].key, "ck/disk.low_space");

    let mut state = replay(sample("reader").lines().take(1));
    state.apply(decode_line(Mode::Check, b"not a doctor event"));
    assert_eq!(
        draw(&state).body.heading(),
        Some("THE DOCTOR IS CHECKING THIS COMPUTER")
    );
    state.apply(decode_line(
        Mode::Check,
        sample("reader").lines().last().unwrap().as_bytes(),
    ));
    assert_eq!(
        draw(&state).body.results().unwrap().count,
        "Nothing needs attention"
    );
}

fn apply(state: &mut CheckState, value: Value) {
    state.apply(decode_line(Mode::Check, value.to_string().as_bytes()));
}

#[test]
fn unknown_groups_append_and_an_unlisted_modules_parent_does_not_move_them() {
    let lines = sample("findings").lines().collect::<Vec<_>>();
    let mut start: Value = serde_json::from_str(lines[0]).unwrap();
    start["groups"]
        .as_array_mut()
        .unwrap()
        .retain(|g| g["id"] != "modules");
    let mut state = CheckState::default();
    apply(&mut state, start);
    apply(
        &mut state,
        json!({"schema":"ck.doctor.event/v1","seq":2,"type":"group_start","group":"new"}),
    );
    let before = draw(&state);
    state.apply(decode_line(Mode::Check, lines[6].as_bytes()));
    assert_eq!(
        checking_ids(&before),
        [
            "install", "service", "daemon", "disk", "update", "modules", "new"
        ]
    );
    assert_eq!(checking_ids(&draw(&state)), checking_ids(&before));
    let Body::Checking(rows) = before.body else {
        panic!("expected checking")
    };
    assert_eq!(rows[5].title, "Other parts");
    assert_eq!(rows[5].mark.label(&rows[5].title), "Waiting: Other parts");
}

#[test]
fn a_long_plain_sentence_and_an_unknown_section_are_not_changed_or_dropped() {
    let lines = sample("findings").lines().collect::<Vec<_>>();
    let mut state = replay(lines.iter().take(16).copied());
    let sentence = "*plain*--!".repeat(50);
    let mut finding: Value = serde_json::from_str(lines[16]).unwrap();
    finding["finding"]["sentence"] = json!(sentence);
    apply(&mut state, finding.clone());
    finding["seq"] = json!(18);
    finding["finding"]["key"] = json!("ck/other");
    finding["finding"]["section"] = json!("another");
    finding["finding"]["sentence"] = json!("I belong in Fine.");
    apply(&mut state, finding);
    state.process_ended(Some(1));
    let rendered = draw(&state);
    let results = rendered.body.results().unwrap();
    assert_eq!(cards(results)[0].sentence, sentence);
    assert_eq!(cards(results)[0].sentence.chars().count(), 500);
    assert!(
        folds(results)[0]
            .lines
            .contains(&"I belong in Fine.".to_owned())
    );
}
