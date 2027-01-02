use super::inputs::{Ck, Entry, Input, RecoveryWords, args, command, stdin_line};
use super::samples::{CHOOSE_NEEDS_MISSING, CHOOSE_REFUSED, checklist_line};
use super::state::{Open, Outcome, SetupState};
use super::*;
use crate::doctor::Completion;

mod first_install;
mod later_members;
mod service_0_25_37;

const SAMPLES: [(&str, &str); 27] = [
    ("bad-args", fixture!("ck-setup-stream-v1/bad-args.jsonl")),
    (
        "bad-command",
        fixture!("ck-setup-stream-v1/bad-command.jsonl"),
    ),
    (
        "choose-add",
        fixture!("ck-setup-stream-v1/choose-add.jsonl"),
    ),
    (
        "choose-bad-answer",
        fixture!("ck-setup-stream-v1/choose-bad-answer.jsonl"),
    ),
    (
        "choose-leave-choice-null",
        fixture!("ck-setup-stream-v1/choose-leave-choice-null.jsonl"),
    ),
    (
        "choose-leave",
        fixture!("ck-setup-stream-v1/choose-leave.jsonl"),
    ),
    (
        "choose-mixed",
        fixture!("ck-setup-stream-v1/choose-mixed.jsonl"),
    ),
    ("choose-needs-missing", CHOOSE_NEEDS_MISSING),
    (
        "choose-needs-repair",
        fixture!("ck-setup-stream-v1/choose-needs-repair.jsonl"),
    ),
    (
        "choose-not-installed",
        fixture!("ck-setup-stream-v1/choose-not-installed.jsonl"),
    ),
    ("choose-refused", CHOOSE_REFUSED),
    (
        "choose-remove-all",
        fixture!("ck-setup-stream-v1/choose-remove-all.jsonl"),
    ),
    (
        "choose-remove",
        fixture!("ck-setup-stream-v1/choose-remove.jsonl"),
    ),
    (
        "choose-stop-during-add",
        fixture!("ck-setup-stream-v1/choose-stop-during-add.jsonl"),
    ),
    (
        "choose-stop-during-remove",
        fixture!("ck-setup-stream-v1/choose-stop-during-remove.jsonl"),
    ),
    (
        "choose-unchanged",
        fixture!("ck-setup-stream-v1/choose-unchanged.jsonl"),
    ),
    (
        "could-not-continue",
        fixture!("ck-setup-stream-v1/could-not-continue.jsonl"),
    ),
    ("declined", fixture!("ck-setup-stream-v1/declined.jsonl")),
    ("dry-run", fixture!("ck-setup-stream-v1/dry-run.jsonl")),
    (
        "failed-part",
        fixture!("ck-setup-stream-v1/failed-part.jsonl"),
    ),
    (
        "full-install",
        fixture!("ck-setup-stream-v1/full-install.jsonl"),
    ),
    (
        "leave-question",
        fixture!("ck-setup-stream-v1/leave-question.jsonl"),
    ),
    (
        "plan-changed",
        fixture!("ck-setup-stream-v1/plan-changed.jsonl"),
    ),
    (
        "recovery-words",
        fixture!("ck-setup-stream-v1/recovery-words.jsonl"),
    ),
    (
        "search-unavailable",
        fixture!("ck-setup-stream-v1/search-unavailable.jsonl"),
    ),
    ("stopped", fixture!("ck-setup-stream-v1/stopped.jsonl")),
    (
        "stopped-recovery",
        fixture!("ck-setup-stream-v1/stopped-recovery.jsonl"),
    ),
];

fn replay(stdout: &str) -> SetupState {
    let mut state = SetupState::default();
    for line in stdout.lines() {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

fn sample(name: &str) -> &'static str {
    SAMPLES.iter().find(|(n, _)| *n == name).unwrap().1
}

fn assert_whole_folder_reads(folder: &str, expected: usize) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/").to_owned() + folder;
    let mut read = 0;
    for file in std::fs::read_dir(&folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|kind| kind != "jsonl") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut state = SetupState::default();
        for (i, line) in text.lines().enumerate() {
            let decoded = decode_line(line.as_bytes())
                .unwrap_or_else(|error| panic!("{path:?} line {}: {error:?}", i + 1));
            assert_eq!(decoded.seq, i as u64 + 1, "{path:?} line {}", i + 1);
            assert!(
                !matches!(decoded.event, Event::Unknown { .. }),
                "{path:?} line {} has an event type the reader doesn't know",
                i + 1
            );
            assert!(
                decoded.unreadable_fields.is_empty(),
                "{path:?} line {} has unreadable fields",
                i + 1
            );
            state.apply(Ok(decoded));
        }
        assert_eq!(state.run.health.sequence_mismatches, 0, "{path:?}");
        assert!(state.run.health.unreadable.is_empty(), "{path:?}");
        assert!(
            matches!(state.run.completion, Completion::Ended { .. }),
            "{path:?}"
        );
        read += 1;
    }
    assert_eq!(read, expected, "{folder}");
}

/// Every recording of the current `ck` reads whole: every line a known event
/// with its members read, in sequence, and an `end`.
#[test]
fn setup_reads_every_line_of_the_v1_13_samples() {
    assert_whole_folder_reads("ck-setup-stream-v1", 68);
}

/// An older `ck` stays installed on a computer until it is updated, and the app
/// can run that installed `ck` for setup. Its v1.1 streams still read whole.
#[test]
fn setup_reads_every_line_of_an_older_installed_ck() {
    assert_whole_folder_reads("ck-setup-stream-v1.1", 27);
}

#[test]
fn setup_stream_decodes_every_line_of_every_sample() {
    for (name, stdout) in SAMPLES {
        let mut lines = 0;
        for (i, line) in stdout.lines().enumerate() {
            let decoded = decode_line(line.as_bytes())
                .unwrap_or_else(|error| panic!("{name} line {}: {error:?}", i + 1));
            assert_eq!(decoded.seq, i as u64 + 1, "{name} line {}", i + 1);
            assert!(
                !matches!(decoded.event, Event::Unknown { .. }),
                "{name} line {} has a type the reader doesn't know",
                i + 1
            );
            assert!(
                decoded.unreadable_fields.is_empty(),
                "{name} line {}",
                i + 1
            );
            lines += 1;
        }
        let state = replay(stdout);
        assert_eq!(state.run.health.lines, lines, "{name}");
        assert_eq!(state.run.health.sequence_mismatches, 0, "{name}");
        assert!(state.run.health.unreadable.is_empty(), "{name}");
        assert!(
            matches!(state.run.completion, Completion::Ended { .. }),
            "{name} has no end"
        );
    }
}

#[test]
fn setup_stream_reads_each_event_as_the_contract_defines_it() {
    let lines: Vec<Event> = sample("full-install")
        .lines()
        .map(|line| decode_line(line.as_bytes()).unwrap().event)
        .collect();
    assert_eq!(
        lines[0],
        Event::Start(Start {
            mode: Mode::Install,
            dry_run: false,
            log_path: Some("/example/state/cortexkit/setup/setup.log".into()),
            version: Some("0.17.10".into()),
            run_id: None,
        })
    );
    let Event::Plan(plan) = &lines[1] else {
        panic!("the second line is the plan")
    };
    assert_eq!(plan.total_download_bytes, 544_624_081);
    assert_eq!(
        plan.parts[1],
        PlanPart {
            component: "claustrum".into(),
            name: "Credential Vault".into(),
            module_id: Some("claustrum".into()),
            action: Action::Install,
            version: Some("0.8.0".into()),
            from_version: None,
            planned: "would install".into(),
            download_bytes: 363_080_906,
            limit: None,
            finish: None,
        }
    );
    let Event::Question(question) = &lines[3] else {
        panic!("the fourth line asks which computer this is")
    };
    assert_eq!(question.id, Id::Number(2));
    assert_eq!(question.kind, QuestionKind::Computer);
    assert_eq!(question.selected, Some(0));
    assert_eq!(question.leave.as_deref(), Some("Skip"));
    assert_eq!(question.select, None);
    assert_eq!(
        question.choices[1].label,
        "Add this computer to my other computers"
    );
    assert_eq!(
        lines[4],
        Event::Part(PartUpdate {
            component: "core".into(),
            state: PartState::Working,
            text: "downloading".into(),
            done_bytes: None,
            total_bytes: None,
            reason: None,
            command: None,
        })
    );
    // A finished part carries no byte counts at all.
    assert_eq!(
        lines[19],
        Event::Part(PartUpdate {
            component: "core".into(),
            state: PartState::Done,
            text: "installed, running".into(),
            done_bytes: None,
            total_bytes: None,
            reason: None,
            command: None,
        })
    );
    assert_eq!(
        lines[26],
        Event::SummaryNote(SummaryNote {
            kind: NoteKind::RecoveryKey,
            text: "Recovery key: not set up yet. In Alfonso, open Sign-ins & keys to make one, or to use the one from your other computer.".into(),
            lines: Vec::new(),
        })
    );
    assert!(matches!(
        &lines[40],
        Event::Part(part) if part.text == "installed; the message hub isn't ready yet: hub approval was declined or unavailable. Try setting up the message hub again later."
    ));
    assert!(matches!(
        &lines[42],
        Event::Part(PartUpdate {
            state: PartState::ModelDownload,
            done_bytes: Some(600_000_000),
            total_bytes: Some(1_203_010_848),
            ..
        })
    ));
    assert_eq!(
        lines[48],
        Event::End {
            exit_code: 0,
            installed_app: None,
            upgrade: None,
        }
    );

    let secret = sample("recovery-words")
        .lines()
        .nth(3)
        .map(|line| decode_line(line.as_bytes()).unwrap().event)
        .unwrap();
    assert_eq!(
        secret,
        Event::SecretNeeded(SecretRequest {
            id: Id::Number(2),
            kind: SecretKind::RecoveryWords,
            title: "Recovery words".into(),
            body: vec!["Enter the 24 recovery words from your other computer.".into()],
            word_count: 24,
        })
    );
    let error = sample("plan-changed")
        .lines()
        .nth(3)
        .map(|line| decode_line(line.as_bytes()).unwrap().event)
        .unwrap();
    assert_eq!(
        error,
        Event::Error(ErrorEvent {
            code: Some("plan_changed".into()),
            sentence: "The installation changed while the question was open. Run setup again to review the new plan.".into(),
            retry: Some(true),
            recovered: false,
        })
    );
}

#[test]
fn the_apps_log_keeps_why_setup_failed_and_where_its_own_log_is() {
    let note = |line: &str| {
        let event = decode_line(line.as_bytes()).unwrap().event;
        log_note(&event, line.as_bytes())
    };
    let refused = sample("bad-args").lines().nth(1).unwrap().to_owned();
    assert_eq!(
        note(&refused).unwrap(),
        "error bad_args: \"Those arguments aren't supported by the setup stream.\""
    );
    let detailed = refused.replacen('{', r#"{"detail":{"exit":1,"text":"two\nlines"},"#, 1);
    assert_eq!(
        note(&detailed).unwrap(),
        "error bad_args: \"Those arguments aren't supported by the setup stream.\", \
         detail {\"exit\":1,\"text\":\"two\\nlines\"}"
    );
    let part = |state: &str| {
        note(&format!(
            r#"{{"schema":"ck.setup.event/v1","seq":3,"type":"part","component":"broca","state":"{state}","text":"It didn't start."}}"#
        ))
    };
    assert_eq!(
        part("failed").unwrap(),
        "broca failed: \"It didn't start.\""
    );
    assert_eq!(part("done"), None);
    assert_eq!(
        note(r#"{"schema":"ck.setup.event/v1","seq":1,"type":"start","mode":"install","dry_run":false,"log_path":"/state/setup.log","version":null}"#)
            .unwrap(),
        "its log is \"/state/setup.log\""
    );
}

/// A plan line read on its own.
fn plan_of(line: &str) -> Plan {
    let Event::Plan(plan) = decode_line(line.as_bytes()).unwrap().event else {
        panic!("not a plan line: {line}")
    };
    plan
}

#[test]
fn setup_plan_rows_carry_the_module_id_apart_from_the_name() {
    let line = sample("full-install").lines().nth(1).unwrap();
    let rows = |plan: &Plan| -> Vec<(String, Option<String>)> {
        plan.parts
            .iter()
            .map(|part| (part.name.clone(), part.module_id.clone()))
            .collect()
    };
    let row = |name: &str, id: Option<&str>| (name.to_owned(), id.map(str::to_owned));
    // The name is the plain name a person reads; the module's id comes
    // apart from it, and the daemon's is `subconscious`.
    assert_eq!(
        rows(&plan_of(line)),
        [
            row("CortexKit", Some("subconscious")),
            row("Credential Vault", Some("claustrum")),
            row("CortexKit account", None),
            row("Local AI Engine", Some("synapse")),
        ]
    );
    // A part that is no module sends null, and a `ck` from before the
    // member existed leaves it out: both read as no id, and the plan still
    // reads. These two lines are the sample changed in memory only.
    let none = line
        .replace(r#""module_id":"synapse","#, r#""module_id":null,"#)
        .replace(r#""module_id":"claustrum","#, "");
    assert_eq!(
        rows(&plan_of(&none)),
        [
            row("CortexKit", Some("subconscious")),
            row("Credential Vault", None),
            row("CortexKit account", None),
            row("Local AI Engine", None),
        ]
    );
}

#[test]
fn setup_stream_ignores_unknown_types_and_fields() {
    let line = br#"{"schema":"ck.setup.event/v1","seq":1,"type":"weather","sky":"blue"}"#;
    let decoded = decode_line(line).unwrap();
    assert!(matches!(decoded.event, Event::Unknown { ref kind, .. } if kind == "weather"));
    let line =
        br#"{"schema":"ck.setup.event/v1","seq":2,"type":"notice","text":"Hello.","mood":"calm"}"#;
    assert_eq!(
        decode_line(line).unwrap().event,
        Event::Notice {
            text: "Hello.".into()
        }
    );
    // A question kind and a state the reader doesn't know still read.
    let line = br#"{"schema":"ck.setup.event/v1","seq":3,"type":"question","id":"q","kind":"colour","title":"Colour?","body":[],"choices":[{"label":"Red","detail":[],"tone":null}],"selected":0,"leave":null}"#;
    let Event::Question(question) = decode_line(line).unwrap().event else {
        panic!("a question of an unknown kind is still a question")
    };
    assert_eq!(question.kind, QuestionKind::Other("colour".into()));
    assert_eq!(question.id, Id::Text("q".into()));
    let mut state = SetupState::default();
    state.apply(decode_line(br#"{"schema":"ck.setup.event/v1","seq":1,"type":"start","mode":"install","dry_run":false,"log_path":null,"version":null}"#));
    assert!(!state.apply(decode_line(
        br#"{"schema":"ck.setup.event/v1","seq":2,"type":"weather"}"#
    )));
    assert_eq!(state.run.health.lines, 2);
    // Another stream's line is not a setup line.
    assert!(decode_line(br#"{"schema":"ck.doctor.event/v1","seq":1,"type":"start"}"#).is_err());
}

#[test]
fn setup_run_keeps_the_question_open_through_refused_input_lines() {
    let mut state = SetupState::default();
    for (i, line) in sample("bad-command").lines().enumerate() {
        state.apply(decode_line(line.as_bytes()));
        if (2..9).contains(&i) {
            assert!(
                matches!(state.open(), Some(Open::Question(q)) if q.id == Id::Number(1)),
                "line {} closed the question",
                i + 1
            );
        }
    }
    assert_eq!(state.refused_lines, 6);
    assert!(state.error.is_none(), "a refused input line is no failure");
    assert_eq!(state.outcome(), Some(Outcome::NothingChanged));
}

#[test]
fn setup_run_reads_each_samples_ending() {
    let cases = [
        ("bad-args", Outcome::Refused),
        ("choose-add", Outcome::Finished),
        ("choose-remove", Outcome::Finished),
        ("choose-remove-all", Outcome::Finished),
        ("choose-mixed", Outcome::Finished),
        ("could-not-continue", Outcome::Failed),
        ("declined", Outcome::NothingChanged),
        ("leave-question", Outcome::NothingChanged),
        ("dry-run", Outcome::Finished),
        ("failed-part", Outcome::Failed),
        ("full-install", Outcome::Finished),
        ("plan-changed", Outcome::Refused),
        ("recovery-words", Outcome::Finished),
        ("search-unavailable", Outcome::Finished),
        ("stopped", Outcome::Stopped),
        ("stopped-recovery", Outcome::Stopped),
    ];
    for (name, outcome) in cases {
        assert_eq!(replay(sample(name)).outcome(), Some(outcome), "{name}");
    }
    let failed = replay(sample("failed-part"));
    let part = failed.failed_part().unwrap();
    assert_eq!(part.plan.name, "Context and Memory Manager");
    assert_eq!(
        part.text.as_deref(),
        Some("This part could not be installed. See the log, then try again.")
    );
    assert_eq!(
        failed.log_path(),
        Some("/example/state/cortexkit/setup/setup.log")
    );
    let refused = replay(sample("bad-args"));
    assert_eq!(
        refused.error.as_ref().unwrap().code.as_deref(),
        Some("bad_args")
    );
    assert_eq!(refused.log_path(), None);
    let full = replay(sample("full-install"));
    assert_eq!(full.notes.len(), 3);
    assert!(full.open().is_none());
}

#[test]
fn setup_run_without_end_has_no_outcome_and_an_old_ck_is_recognised() {
    let mut cut = SetupState::default();
    for line in sample("full-install").lines().take(20) {
        cut.apply(decode_line(line.as_bytes()));
    }
    assert!(cut.process_ended(Some(1)));
    assert_eq!(
        cut.run.completion,
        Completion::Unknown {
            process_exit_code: Some(1)
        }
    );
    let mut old = SetupState::default();
    assert!(old.process_ended(Some(2)));
    assert_eq!(old.run.completion, Completion::TooOld);
    let mut ended = replay(sample("declined"));
    assert!(
        !ended.process_ended(Some(0)),
        "end already said how it went"
    );
}

#[test]
fn setup_run_takes_one_answer_for_the_open_request() {
    let mut state = SetupState::default();
    for line in sample("recovery-words").lines().take(4) {
        state.apply(decode_line(line.as_bytes()));
    }
    assert!(matches!(state.open(), Some(Open::Secret(r)) if r.id == Id::Number(2)));
    assert!(!state.answered(&Id::Number(1)), "an old question's id");
    assert!(state.answered(&Id::Number(2)));
    assert!(state.open().is_none());
    assert!(!state.answered(&Id::Number(2)), "a second answer");
    // A wrong entry: setup says so and asks again under a new id.
    for line in sample("recovery-words").lines().skip(4).take(2) {
        state.apply(decode_line(line.as_bytes()));
    }
    assert!(matches!(state.open(), Some(Open::Secret(r)) if r.id == Id::Number(3)));
    assert_eq!(state.notices.len(), 1);
}

#[test]
fn settings_entries_send_the_contract_arguments() {
    assert_eq!(args(Entry::RunAgain, None), ["setup", "--stream"]);
    assert_eq!(args(Entry::Choose, None), ["setup", "--stream", "--choose"]);
    assert_eq!(
        args(Entry::RunAgain, Some(4242)),
        ["setup", "--stream", "--parent-window", "4242"]
    );
    assert_eq!(
        args(Entry::Choose, Some(7)),
        ["setup", "--stream", "--choose", "--parent-window", "7"]
    );
}

#[test]
fn only_a_first_install_runs_the_fetched_ck_and_no_other_setup_bootstraps() {
    let argv = |words: &[&str]| {
        words
            .iter()
            .map(|word| word.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        command(true, Entry::RunAgain, Some(7)),
        (
            Ck::Fetched,
            argv(&[
                "setup",
                "--stream",
                "--bootstrap-desktop",
                "--parent-window",
                "7"
            ])
        )
    );
    // Adding or repairing Alfonso is for the CortexKit already there.
    for setup_program in [true, false] {
        assert_eq!(
            command(setup_program, Entry::Alfonso, None),
            (
                Ck::Installed,
                argv(&["setup", "alfonso-desktop", "--stream"])
            )
        );
    }
    assert_eq!(
        command(true, Entry::Alfonso, Some(7)).1,
        [
            "setup",
            "alfonso-desktop",
            "--stream",
            "--parent-window",
            "7"
        ]
    );
    assert_eq!(
        command(false, Entry::RunAgain, None),
        (Ck::Installed, argv(&["setup", "--stream"]))
    );
}

#[test]
fn operator_prompt_entry_runs_only_that_part_with_the_installed_ck() {
    let argv = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        args(Entry::OperatorPrompt, None),
        argv(&["setup", "operator-prompt", "--stream"])
    );
    assert_eq!(Entry::OperatorPrompt.name(), "operator_prompt");
    // Even inside Alfonso Setup this part belongs to the CortexKit already
    // installed, never to the fetched `ck`.
    for setup_program in [true, false] {
        assert_eq!(
            command(setup_program, Entry::OperatorPrompt, None),
            (
                Ck::Installed,
                argv(&["setup", "operator-prompt", "--stream"])
            )
        );
    }
}

// All five standalone `ck setup operator-prompt --stream` recordings from
// the tagged `ck-setup-stream-v1` set (`fixtures/ck-setup-stream-v1/`),
// read through the app's own line reader (`decode_line`) and `SetupState`.
const ALONE_CASES: &[(&str, &str, PartState, &str, bool)] = &[
    (
        "operator-prompt-alone-done",
        "done",
        PartState::Done,
        "CortexKit can ask whether it's you.",
        true,
    ),
    (
        "operator-prompt-alone-limited",
        "limited",
        PartState::Limited,
        "Linux didn't allow it, so nobody can confirm anything on this computer yet. CortexKit itself works.",
        true,
    ),
    (
        "operator-prompt-alone-needs-administrator",
        "needs-administrator",
        PartState::Limited,
        "Only an administrator of this computer can allow this. Ask one to do it.",
        true,
    ),
    (
        "operator-prompt-alone-not-now",
        "not_now",
        PartState::NotNow,
        "Not set up yet.",
        true,
    ),
    (
        "operator-prompt-alone-nothing-missing",
        "nothing-missing",
        PartState::Done,
        "Everything is set up here already.",
        false,
    ),
];

fn alone_lines(name: &str) -> Vec<String> {
    let text = match name {
        "operator-prompt-alone-done" => {
            fixture!("ck-setup-stream-v1/operator-prompt-alone-done.jsonl")
        }
        "operator-prompt-alone-limited" => {
            fixture!("ck-setup-stream-v1/operator-prompt-alone-limited.jsonl")
        }
        "operator-prompt-alone-needs-administrator" => {
            fixture!("ck-setup-stream-v1/operator-prompt-alone-needs-administrator.jsonl")
        }
        "operator-prompt-alone-not-now" => {
            fixture!("ck-setup-stream-v1/operator-prompt-alone-not-now.jsonl")
        }
        "operator-prompt-alone-nothing-missing" => {
            fixture!("ck-setup-stream-v1/operator-prompt-alone-nothing-missing.jsonl")
        }
        _ => unreachable!("unknown standalone sample {name}"),
    };
    text.lines().map(str::to_owned).collect()
}

fn replay_alone(lines: &[String]) -> SetupState {
    let mut state = SetupState::default();
    for (i, line) in lines.iter().enumerate() {
        let decoded = decode_line(line.as_bytes()).unwrap();
        assert!(!matches!(decoded.event, Event::Unknown { .. }));
        assert!(
            decoded.unreadable_fields.is_empty(),
            "line {i}: unread fields {:?}",
            decoded.unreadable_fields
        );
        state.apply(Ok(decoded));
    }
    state
}

#[test]
fn all_five_standalone_0_25_39_samples_read_through_the_reader() {
    for (name, label, part_state, text, asks) in ALONE_CASES {
        let lines = alone_lines(name);
        let mut state = SetupState::default();
        for (i, line) in lines.iter().enumerate() {
            let decoded = decode_line(line.as_bytes()).unwrap();
            assert!(
                !matches!(decoded.event, Event::Unknown { .. }),
                "{label}: unknown event"
            );
            assert!(
                decoded.unreadable_fields.is_empty(),
                "{label}: unread fields {:?}",
                decoded.unreadable_fields
            );
            state.apply(Ok(decoded));
            if i == 2 {
                assert_eq!(
                    matches!(state.open(), Some(Open::Question(q)) if q.kind == QuestionKind::OperatorPrompt),
                    *asks,
                    "{label}: question open after plan"
                );
            }
        }
        assert_eq!(state.parts.len(), 1, "{label}");
        assert_eq!(
            state.plan.as_ref().map(|p| p.parts.len()),
            Some(1),
            "{label}"
        );
        assert_eq!(state.parts[0].plan.component, "operator_prompt", "{label}");
        assert_eq!(state.parts[0].state, Some(part_state.clone()), "{label}");
        assert_eq!(state.parts[0].text.as_deref(), Some(*text), "{label}");
        assert_eq!(state.outcome(), Some(Outcome::Finished), "{label}");
        assert!(
            matches!(state.run.completion, Completion::Ended { exit_code: 0, .. }),
            "{label}: every part ending exits 0"
        );
        assert!(state.failed_part().is_none(), "{label}");
        assert!(state.open().is_none() && state.prompt.is_none(), "{label}");
        assert_eq!(state.last_seq(), lines.len() as u64, "{label}");
        assert_eq!(
            state.start.as_ref().map(|s| &s.mode),
            Some(&Mode::OperatorPrompt),
            "{label}"
        );
        assert_eq!(
            state.parts[0].reason.as_deref(),
            if *part_state == PartState::Limited && *label == "needs-administrator" {
                Some("needs_administrator")
            } else {
                None
            },
            "{label}: only needs-administrator carries reason"
        );
        assert_eq!(
            state.parts[0].command.is_some(),
            *label == "needs-administrator",
            "{label}: only needs-administrator carries command"
        );
    }
}

#[test]
fn needs_administrator_command_keeps_its_exact_lines_and_absent_command_is_none() {
    let raw = fixture!("ck-setup-stream-v1/operator-prompt-alone-needs-administrator.jsonl");
    let lines: Vec<String> = raw.lines().map(str::to_owned).collect();
    let state = replay_alone(&lines);
    let part = &state.parts[0];
    let command = part.command.as_deref().expect("command on part");
    let line_count = command.split('\n').count();
    assert!(
        (10..=40).contains(&line_count),
        "command has {line_count} lines, expected 10..=40"
    );
    assert_eq!(command.split('\n').next(), Some("sudo /bin/sh -c '"));
    assert!(command.contains("\nEND_OF_RULE\nmv -f \"$rule.new.$$\" \"$rule\"\n"));
    assert!(command.ends_with("\n'"));
    assert_eq!(
        part.text.as_deref(),
        Some("Only an administrator of this computer can allow this. Ask one to do it.")
    );
    // Reader's string equals the producer JSON member verbatim, escapes resolved.
    let raw_part: serde_json::Value = lines
        .iter()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find(|v| v["type"] == "part" && v["state"] == "limited")
        .unwrap();
    assert_eq!(Some(command), raw_part["command"].as_str());
    assert_eq!(raw_part["reason"].as_str(), Some("needs_administrator"));

    // Missing `command` (and explicit null) still read as a clean `limited` part.
    for variant in ["absent", "null"] {
        let modified: Vec<String> = lines
            .iter()
            .map(|line| {
                let mut v: serde_json::Value = serde_json::from_str(line).unwrap();
                if v["type"] == "part" && v["state"] == "limited" {
                    if variant == "absent" {
                        v.as_object_mut().unwrap().remove("command");
                    } else {
                        v["command"] = serde_json::Value::Null;
                    }
                }
                v.to_string()
            })
            .collect();
        let state = replay_alone(&modified);
        let part = &state.parts[0];
        assert_eq!(part.state, Some(PartState::Limited), "{variant}");
        assert_eq!(
            part.reason.as_deref(),
            Some("needs_administrator"),
            "{variant}"
        );
        assert_eq!(part.command, None, "{variant}");
        assert_eq!(
            part.text.as_deref(),
            Some("Only an administrator of this computer can allow this. Ask one to do it."),
            "{variant}"
        );
        assert_eq!(state.outcome(), Some(Outcome::Finished), "{variant}");
    }
}

/// Old `ck` refusing `--stream`: exit 2 with nothing on stdout is TooOld;
/// a process ending with no `end` and not an old `ck` is `Unknown`.
#[test]
fn an_operator_prompt_alone_refusal_and_old_ck_follow_the_stream_rules() {
    let lines = alone_lines("operator-prompt-alone-done");
    let mut state = SetupState::default();
    for line in &lines[..3] {
        state.apply(decode_line(line.as_bytes()));
    }
    let id = match state.open() {
        Some(Open::Question(q)) => q.id.clone(),
        other => panic!("expected question, got {other:?}"),
    };
    assert!(state.answered(&id));
    assert!(state.open().is_none());

    let mut old = SetupState::default();
    old.process_ended(Some(2));
    assert_eq!(old.run.completion, Completion::TooOld);

    let mut silent = SetupState::default();
    silent.process_ended(Some(1));
    assert!(matches!(silent.run.completion, Completion::Unknown { .. }));
}

fn line_json(input: &Input<'_>) -> serde_json::Value {
    serde_json::from_slice(stdin_line(input).unwrap().as_bytes()).unwrap()
}

#[test]
fn setup_input_lines_are_the_contract_objects() {
    use serde_json::json;
    let one = Id::Number(1);
    assert_eq!(
        line_json(&Input::Answer {
            id: &one,
            choice: Some(0)
        }),
        json!({"type": "answer", "id": 1, "choice": 0})
    );
    assert_eq!(
        line_json(&Input::Answer {
            id: &one,
            choice: None
        }),
        json!({"type": "answer", "id": 1, "choice": null})
    );
    let text = Id::Text("parts".into());
    assert_eq!(
        line_json(&Input::Choices {
            id: &text,
            choices: Some(&[0, 2, 5])
        }),
        json!({"type": "answer", "id": "parts", "choices": [0, 2, 5]})
    );
    assert_eq!(
        line_json(&Input::Choices {
            id: &text,
            choices: None
        }),
        json!({"type": "answer", "id": "parts", "choices": null})
    );
    let words = RecoveryWords::from_fields(["  alpha", "bravo charlie ", "", "delta"]);
    assert_eq!(words.count(), 4);
    assert_eq!(format!("{words:?}"), "RecoveryWords(<4 redacted>)");
    let two = Id::Number(2);
    let line = stdin_line(&Input::Words {
        id: &two,
        words: Some(words),
    })
    .unwrap();
    assert_eq!(format!("{line:?}"), "StdinLine(<redacted>)");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(line.as_bytes()).unwrap(),
        json!({"type": "secret", "id": 2, "words": "alpha bravo charlie delta"})
    );
    assert!(line.as_bytes().ends_with(b"}\n"));
    assert_eq!(
        line_json(&Input::Words {
            id: &two,
            words: None
        }),
        json!({"type": "secret", "id": 2, "words": null})
    );
    assert_eq!(line_json(&Input::Stop), json!({"type": "stop"}));
}

#[test]
fn setup_reads_the_components_checklist() {
    let Event::Question(question) = decode_line(checklist_line(CHOOSE_REFUSED).as_bytes())
        .unwrap()
        .event
    else {
        panic!("the checklist is a question")
    };
    assert_eq!(question.kind, QuestionKind::Components);
    assert_eq!(question.select, Some(Select::Many));
    assert_eq!(question.selected, Some(1));
    let connections = &question.choices[6];
    assert_eq!(connections.component.as_deref(), Some("plexus"));
    assert_eq!(connections.requires, [3, 5]);
    assert_eq!(connections.download_bytes, Some(200));
    assert!(!connections.installed && !connections.ticked && !connections.locked);
    let daemon = &question.choices[0];
    assert!(daemon.locked && daemon.installed && daemon.ticked);
    let Event::Question(missing) = decode_line(checklist_line(CHOOSE_NEEDS_MISSING).as_bytes())
        .unwrap()
        .event
    else {
        panic!("the checklist is a question")
    };
    let missing_part = &missing.choices[5];
    assert!(
        !missing_part.installed && missing_part.ticked,
        "a missing need starts ticked"
    );
}

#[test]
fn setup_choose_can_finish_without_a_plan_or_confirmation() {
    for name in [
        "choose-leave",
        "choose-leave-choice-null",
        "choose-unchanged",
        "choose-needs-missing",
        "choose-refused",
        "choose-bad-answer",
    ] {
        let state = replay(sample(name));
        assert_eq!(state.outcome(), Some(Outcome::NothingChanged), "{name}");
        assert!(state.plan.is_none() && !state.confirmed(), "{name}");
        assert!(state.open().is_none(), "{name}");
    }
}

#[test]
fn setup_bad_checklist_answer_reopens_the_same_question_for_a_correction() {
    let stdout = sample("choose-bad-answer");
    let mut lines = stdout.lines();
    let mut state = SetupState::default();
    for line in lines.by_ref().take(2) {
        state.apply(decode_line(line.as_bytes()));
    }
    let request = state.open().unwrap().clone();
    assert!(state.answered(request.id()));
    assert!(!state.answered(request.id()), "wait for setup's reply");

    assert!(state.apply(decode_line(lines.next().unwrap().as_bytes())));
    assert_eq!(state.open(), Some(&request));
    assert_eq!(state.refused_lines, 1);
    assert_eq!(
        state.error.as_ref().unwrap().sentence,
        "That command is not valid for the current setup step."
    );
    assert!(state.answered(request.id()));
    assert!(state.open().is_none() && state.error.is_none());
}

#[test]
fn setup_choose_stops_at_exit_130_without_inventing_a_rollback_result() {
    let during_remove = replay(sample("choose-stop-during-remove"));
    let during_add = replay(sample("choose-stop-during-add"));
    for state in [&during_remove, &during_add] {
        assert!(state.stopping);
        assert!(matches!(
            state.run.completion,
            Completion::Ended {
                exit_code: 130,
                outcome: Outcome::Stopped,
            }
        ));
        assert!(state.notes.is_empty());
    }
    assert_eq!(during_remove.parts[0].plan.component, "aft");
    assert_eq!(during_remove.parts[0].state, Some(PartState::Working));
    assert_eq!(during_add.parts[1].plan.component, "aft");
    assert_eq!(during_add.parts[1].state, Some(PartState::Done));
    assert_eq!(during_add.parts[1].text.as_deref(), Some("removed"));
}

#[test]
fn setup_choose_preflight_errors_end_without_asking_or_planning() {
    for (name, code, sentence) in [
        (
            "choose-not-installed",
            "not_installed",
            "CortexKit isn't set up yet. Finish setup, then choose modules again.",
        ),
        (
            "choose-needs-repair",
            "needs_repair",
            "CortexKit needs repair. Use Repair with setup, then try again.",
        ),
    ] {
        let state = replay(sample(name));
        assert_eq!(state.outcome(), Some(Outcome::Failed));
        assert!(state.plan.is_none() && state.open().is_none());
        let error = state.error.unwrap();
        assert_eq!(error.code.as_deref(), Some(code));
        assert_eq!(error.sentence, sentence);
        assert_eq!(error.retry, Some(false));
    }
}

#[test]
fn macos_too_old_stream_reads_its_code_sentence_and_retry() {
    let stdout = fixture!("ck-setup-stream-v1/macos-too-old.jsonl");
    let state = replay(stdout);
    assert_eq!(state.outcome(), Some(Outcome::Refused));
    assert!(state.parts.is_empty());
    assert!(state.log_path().is_none());
    let error = state.error.as_ref().unwrap();
    assert_eq!(error.code.as_deref(), Some(MACOS_TOO_OLD));
    assert_eq!(error.retry, Some(false));
    assert_eq!(
        error.sentence,
        "CortexKit needs macOS 15 or newer. This Mac has macOS 14.7. Update macOS in System Settings, General, Software Update, then run setup again."
    );
}
