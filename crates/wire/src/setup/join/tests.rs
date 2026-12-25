use super::samples::{ALL, recording};
use super::*;
use crate::setup::inputs::{Input, stdin_line};
use crate::setup::{Event as Shared, Id, QuestionKind};

/// The state after the first `lines` lines of a recording.
fn after(name: &str, lines: usize) -> JoinState {
    let mut state = JoinState::default();
    for line in recording(name).lines().take(lines) {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

fn whole(name: &str) -> JoinState {
    after(name, usize::MAX)
}

/// The line, counted from one, at which `name` first has a line of `kind`.
fn line_of(name: &str, kind: &str) -> usize {
    let kind = format!("\"type\":\"{kind}\"");
    1 + recording(name)
        .lines()
        .position(|line| line.contains(&kind))
        .unwrap_or_else(|| panic!("{name} has no {kind}"))
}

/// Every file of the set is read, every line of it as an event the app knows
/// with members it can read, in sequence and up to its `end`.
#[test]
fn join_stream_reads_every_line_of_every_recording() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ck-hub-join-stream-v1-pretag"
    );
    let mut files: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(|file| {
            let name = file.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".jsonl").map(str::to_owned)
        })
        .collect();
    files.sort();
    let named: Vec<&str> = ALL.iter().map(|(name, _)| *name).collect();
    assert_eq!(files, named);
    assert_eq!(named.len(), 28);
    for (name, stdout) in ALL {
        let mut state = JoinState::default();
        for (at, line) in stdout.lines().enumerate() {
            let decoded = decode_line(line.as_bytes())
                .unwrap_or_else(|error| panic!("{name} line {}: {error:?}", at + 1));
            assert_eq!(decoded.seq, at as u64 + 1, "{name}");
            assert!(
                !matches!(decoded.event, Event::Shared(Shared::Unknown { .. })),
                "{name} line {} has a type the reader doesn't know",
                at + 1
            );
            if let Event::Phase { phase, .. } = &decoded.event {
                assert!(!matches!(phase, Phase::Other(_)), "{name}: {phase:?}");
            }
            if let Event::Before(before) = &decoded.event {
                assert!(
                    before
                        .items
                        .iter()
                        .all(|item| !matches!(item.kind, ItemKind::Other(_))),
                    "{name}"
                );
            }
            state.apply(Ok(decoded));
        }
        assert_eq!(state.run.health.sequence_mismatches, 0, "{name}");
        assert!(state.outcome().is_some(), "{name} has no end");
        assert_eq!(state.question(), None, "{name}");
        assert_eq!(state.prompt, None, "{name}");
    }
}

/// How each recording ends, as the line before its `end` says.
#[test]
fn join_stream_ends_as_its_last_word_says() {
    let ends = |name| match whole(name).outcome().unwrap().clone() {
        Outcome::Done(done) => format!("{:?}", done.result),
        Outcome::NotNow { changed } => format!("not now {changed}"),
        Outcome::Failed(failed) => format!("{} {}", failed.code, failed.changed),
        Outcome::AlreadyJoined(_) => "already".into(),
        other => format!("{other:?}"),
    };
    for (name, end) in [
        ("already-joined", "already"),
        ("bad-answer", "not now false"),
        ("both-empty-crossed", "Stays"),
        ("both-empty-crossed-asked", "Stays"),
        ("both-empty-joins", "Arrived"),
        ("both-empty-stays", "Stays"),
        ("computer-not-there", "computer_unavailable false"),
        ("contents-unread", "contents_unread false"),
        ("continues", "Continues"),
        ("declined", "declined false"),
        ("declined-join", "declined true"),
        ("empty", "Arrived"),
        ("empty-yes", "Arrived"),
        ("no-report-in-time", "report_timeout true"),
        ("not-now", "not now false"),
        ("not-now-after-report", "not now true"),
        ("not-now-null", "not now false"),
        ("nothing-to-join", "NothingToJoin"),
        ("one-stays-one-merges", "Joined"),
        ("other-computer-names-its-hub", "not now false"),
        ("other-computer-silent", "hub_not_named false"),
        ("pending-changes", "pending_writes true"),
        ("renamed", "Joined"),
        ("report-changed", "Joined"),
        ("resume-applying", "Joined"),
        ("resume-waiting", "Joined"),
        ("second-start", "Joined"),
        ("stdin-closed", "not now false"),
    ] {
        assert_eq!(ends(name), end, "{name}");
    }
    let renamed = whole("renamed");
    let Some(Outcome::Done(done)) = renamed.outcome() else {
        panic!("renamed isn't done");
    };
    assert_eq!(
        done.renamed().collect::<Vec<_>>(),
        [("Robin", "Robin-Workshop-2")]
    );
}

/// What this computer has, the two questions and the report, each as the
/// contract names it.
#[test]
fn join_stream_reads_what_there_is_and_what_is_asked() {
    let name = "one-stays-one-merges";
    let first = after(name, line_of(name, "question"));
    let before = first.before.as_ref().unwrap();
    assert!(!before.empty);
    let count = |kind| before.item(&kind).unwrap().count;
    assert_eq!(count(ItemKind::Fonsos), Some(3));
    assert_eq!(count(ItemKind::Projects), Some(2));
    assert_eq!(count(ItemKind::Workspaces), Some(1));
    assert_eq!(count(ItemKind::Permissions), Some(1));
    assert_eq!(
        before.item(&ItemKind::WorkspaceMemories).unwrap().names,
        ["Work"]
    );
    let question = first.question().unwrap();
    assert_eq!(question.kind, QuestionKind::ConfirmJoin);
    assert_eq!(question.leave.as_deref(), Some("Not now"));
    assert!(!first.may_have_changed());

    let second = after(name, line_of(name, "report") + 1);
    let report = second.report.as_ref().unwrap();
    assert_eq!(report.staying[0].name, "Wren");
    assert!(report.fonsos[0].merged);
    assert_eq!(report.report.report_digest.len(), 64);
    let question = second.question().unwrap();
    assert_eq!(question.kind, QuestionKind::ConfirmReport);
    assert_eq!(
        question.body[0],
        "Wren stays behind, because it runs on another computer."
    );
    assert!(second.may_have_changed());
}

/// An uncounted kind of thing is unknown, never none of it.
#[test]
fn join_stream_reads_a_null_count_as_unknown() {
    let line = br#"{"empty":false,"items":[{"kind":"permissions","count":null},{"kind":"rooms_of_next_year","count":2}],"schema":"ck.hub.join.event/v1","seq":2,"type":"before"}"#;
    let Event::Before(before) = decode_line(line).unwrap().event else {
        panic!("not a before line");
    };
    assert_eq!(before.item(&ItemKind::Permissions).unwrap().count, None);
    assert!(matches!(before.items[1].kind, ItemKind::Other(_)));
}

/// A step that comes again with new words replaces itself, and one the run
/// goes back to is the last again.
#[test]
fn join_stream_keeps_each_step_once() {
    let phases = |state: &JoinState| -> Vec<Phase> {
        state
            .steps()
            .iter()
            .map(|step| step.phase.clone())
            .collect()
    };
    let asked = whole("both-empty-crossed-asked");
    assert_eq!(
        phases(&asked),
        [
            Phase::WaitingToBeJoined,
            Phase::ChoosingHub,
            Phase::Connecting,
            Phase::SteppingBack
        ]
    );
    assert!(asked.steps()[1].text.ends_with("\"Verify it's you\"."));
    let name = "report-changed";
    let again = after(name, 13);
    assert_eq!(again.phase(), Some(&Phase::ReadingReport));
    assert_eq!(
        phases(&again),
        [Phase::ChoosingHub, Phase::Connecting, Phase::ReadingReport]
    );
}

/// A question takes one answer. A line the program refused opens it again.
#[test]
fn join_stream_a_question_takes_one_answer_until_one_is_refused() {
    let mut state = after("bad-answer", 3);
    let id = state.question().unwrap().id.clone();
    assert!(!state.answered(&Id::Number(7)));
    assert!(state.answered(&id));
    assert_eq!(state.question(), None);
    assert!(!state.answered(&id));
    let refused = recording("bad-answer").lines().nth(3).unwrap();
    assert!(state.apply(decode_line(refused.as_bytes())));
    assert!(state.question().is_some());
}

/// An older `ck` prints nothing and exits with 2. Any other silence says
/// nothing about how the join stands.
#[test]
fn join_stream_tells_an_older_program_from_a_lost_one() {
    let mut old = JoinState::default();
    old.process_ended(Some(2));
    assert_eq!(old.outcome(), Some(&Outcome::TooOld));
    let mut lost = after("renamed", 5);
    lost.process_ended(None);
    assert_eq!(lost.outcome(), Some(&Outcome::Lost));
    // The word before `end` counts though the end itself was lost.
    let mut said = after("renamed", line_of("renamed", "done"));
    assert_eq!(said.outcome(), None);
    said.process_ended(Some(0));
    assert!(matches!(said.outcome(), Some(Outcome::Done(_))));
}

#[test]
fn join_stream_starts_and_answers_as_the_contract_says() {
    assert_eq!(
        start_args("51c3", true).join(" "),
        "hub join 51c3 --stream --yes-if-empty"
    );
    assert_eq!(
        start_args("51c3", false).join(" "),
        "hub join 51c3 --stream"
    );
    assert_eq!(resume_args().join(" "), "hub join --stream --resume");
    let line = stdin_line(&Input::Answer {
        id: &Id::Number(1),
        choice: Some(0),
    })
    .unwrap();
    assert_eq!(
        std::str::from_utf8(line.as_bytes()).unwrap(),
        "{\"type\":\"answer\",\"id\":1,\"choice\":0}\n"
    );
}
