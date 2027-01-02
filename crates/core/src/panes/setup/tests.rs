use super::*;
use crate::setup::decode_line;
use crate::setup::state::SetupState;

fn replay(stdout: &str, lines: usize) -> SetupState {
    let mut state = SetupState::default();
    for line in stdout.lines().take(lines) {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

const FULL: &str = fixture!("ck-setup-stream-v1/full-install.jsonl");
const FIRST_DOWNLOAD: &str = fixture!("first-download-v1-pretag/bootstrap-download-progress.jsonl");

#[test]
fn first_download_restarts_at_zero_and_leaves_the_new_setup_at_sequence_one() {
    let mut state = SetupState::default();
    let mut lines = FIRST_DOWNLOAD.lines();
    for (bytes, percent) in [
        (0, 0),
        (4194304, 24),
        (0, 0),
        (9437184, 54),
        (17461376, 100),
    ] {
        let line = lines.next().unwrap();
        assert!(state.apply(decode_line(line.as_bytes())));
        assert_eq!(state.last_seq(), 0);
        assert_eq!(step(&state, None), Step::Starting);
        let (words, fraction) = first_download(&state).unwrap();
        assert_eq!(
            words,
            format!(
                "Downloading CortexKit: {percent}% ({} of {})",
                size(bytes),
                size(17461376)
            )
        );
        assert_eq!(fraction, bytes as f32 / 17461376.);
        assert!(!state.apply(decode_line(line.as_bytes())));
    }
    assert!(state.apply(decode_line(lines.next().unwrap().as_bytes())));
    assert!(lines.next().is_none());
    assert_eq!(state.last_seq(), 1);
    assert_eq!(state.run.health.sequence_mismatches, 0);
    assert!(state.start.is_some());
    assert!(first_download(&state).is_none());
}

#[test]
fn first_download_never_replaces_a_question_or_claims_a_failed_install_finished() {
    let record = FIRST_DOWNLOAD.lines().nth(1).unwrap();
    let mut asking = replay(FULL, 3);
    let open = asking.open().unwrap().clone();
    assert!(!asking.apply(decode_line(record.as_bytes())));
    assert_eq!(asking.open(), Some(&open));
    assert!(!asking.confirmed());
    let mut dropped = replay(FIRST_DOWNLOAD, 5);
    dropped.process_ended(Some(1));
    assert_eq!(step(&dropped, None), Step::NoResult);
    assert!(first_download(&dropped).is_none());
    assert!(!dropped.apply(decode_line(record.as_bytes())));
    let mut state = replay(FIRST_DOWNLOAD, 2);
    assert!(state.apply(decode_line(br#"{"schema":"ck.setup.event/v1","type":"download","seq":0,"done_bytes":1,"total_bytes":0}"#)));
    assert!(first_download(&state).is_none());
    assert!(!state.apply(decode_line(br#"{"schema":"ck.setup.event/v1","type":"download","seq":0,"done_bytes":4,"total_bytes":3}"#)));
    assert!(first_download(&state).is_none());
}

/// Alfonso Setup fetches `ck` itself before `ck` can say anything. Its lines
/// read as `ck`'s own, and the stream that follows begins as ever.
#[test]
fn setup_fetching_its_ck_reads_like_cks_own_first_download() {
    use crate::setup::program::fetching;
    let say = |state: &mut SetupState, line: &str| state.apply(decode_line(line.as_bytes()));
    let fetched_half = || {
        let mut state = SetupState::default();
        for done in [0, 50] {
            let line = format!(
                r#"{{"schema":"ck.setup.event/v1","seq":0,"type":"download","done_bytes":{done},"total_bytes":200}}"#
            );
            assert!(say(&mut state, &line));
        }
        assert_eq!(first_download(&state).unwrap().1, 0.25);
        assert_eq!(step(&state, None), Step::Starting);
        state
    };

    let mut goes_on = fetched_half();
    for line in FULL.lines().take(3) {
        say(&mut goes_on, line);
    }
    assert!(matches!(step(&goes_on, None), Step::Plan { .. }));
    assert_eq!(goes_on.run.health.sequence_mismatches, 0);

    let mut stopped = fetched_half();
    for line in fetching::stopped() {
        say(&mut stopped, &line);
    }
    stopped.process_ended(Some(fetching::STOPPED));
    assert_eq!(step(&stopped, None), Step::Stopped);
    assert_eq!(stopped.run.health.sequence_mismatches, 0);

    // The library's line for an error is the one that `ck` writes.
    let recorded = fixture!("ck-setup-stream-v1/bootstrap-download-failed.jsonl");
    let mut refused = fetched_half();
    say(&mut refused, &fetching::started());
    say(&mut refused, recorded.lines().nth(1).unwrap());
    say(&mut refused, &fetching::refused());
    refused.process_ended(Some(fetching::REFUSED));
    assert_eq!(refused.run.health.sequence_mismatches, 0);
    let Step::Refused(error) = step(&refused, None) else {
        panic!("expected the error's own sentence");
    };
    assert_eq!(error.retry, Some(true));
}

const SEARCH_UNAVAILABLE: &str = fixture!("ck-setup-stream-v1/search-unavailable.jsonl");

#[test]
fn a_setup_notice_directly_before_the_recovery_retry_stays_with_that_question() {
    let stream = fixture!("ck-setup-stream-v1.1/recovery-words.jsonl");
    let mut state = replay(stream, 6);
    let mismatch =
        "That recovery key does not match the key your other computer keeps. Nothing was imported.";
    assert!(matches!(step(&state, None), Step::Words(_)));
    assert_eq!(
        notices(&step(&state, None), &state).collect::<Vec<_>>(),
        [mismatch]
    );
    let id = state.open().unwrap().id().clone();
    assert!(state.answered(&id));
    assert!(notices(&step(&state, None), &state).next().is_none());
    assert_eq!(
        notices(&Step::Done, &replay(stream, usize::MAX)).collect::<Vec<_>>(),
        [mismatch]
    );
}

#[test]
fn a_setup_graphics_notice_without_a_search_question_stays_with_the_parts_and_summary() {
    let mut state = replay(FULL, 3);
    let notice = "This computer has no graphics card that the Local AI Engine can use.";
    let apply = |state: &mut SetupState, mut event: serde_json::Value| {
        event["seq"] = (state.last_seq() + 1).into();
        event["schema"] = "ck.setup.event/v1".into();
        state.apply(decode_line(event.to_string().as_bytes()));
    };
    apply(
        &mut state,
        serde_json::json!({"type":"notice", "text":notice}),
    );
    let part = FULL.lines().nth(4).unwrap();
    apply(&mut state, serde_json::from_str(part).unwrap());
    assert_eq!(step(&state, None), Step::Working);
    assert_eq!(
        notices(&Step::Working, &state).collect::<Vec<_>>(),
        [notice]
    );
    let admin = fixture!("ck-setup-stream-v1/operator-prompt-alone-done.jsonl")
        .lines()
        .nth(2)
        .unwrap();
    apply(&mut state, serde_json::from_str(admin).unwrap());
    assert!(matches!(step(&state, None), Step::Question(_)));
    assert!(notices(&step(&state, None), &state).next().is_none());
    apply(&mut state, serde_json::json!({"type":"end", "exit_code":0}));
    assert_eq!(
        notices(&step(&state, None), &state).collect::<Vec<_>>(),
        [notice]
    );
}

#[test]
fn a_setup_graphics_notice_followed_by_the_search_question_leaves_with_it() {
    let mut state = replay(SEARCH_UNAVAILABLE, 40);
    let notice = "This computer has no graphics card that the Local AI Engine can use.";
    state.apply(decode_line(
        format!(r#"{{"schema":"ck.setup.event/v1","seq":41,"type":"notice","text":"{notice}"}}"#)
            .as_bytes(),
    ));
    let (question, summary) = {
        let mut lines = SEARCH_UNAVAILABLE.lines().skip(40);
        (lines.next().unwrap(), lines.next().unwrap())
    };
    let append = |state: &mut SetupState, line: &str| {
        let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
        event["seq"] = (state.last_seq() + 1).into();
        state.apply(decode_line(event.to_string().as_bytes()));
    };
    append(&mut state, question);
    assert!(matches!(step(&state, None), Step::Question(q) if q.title == "Search by meaning"));
    assert_eq!(
        notices(&step(&state, None), &state).collect::<Vec<_>>(),
        [notice]
    );
    append(&mut state, summary);
    assert_eq!(step(&state, None), Step::Working);
    assert!(notices(&Step::Working, &state).next().is_none());
}

#[test]
fn setup_sheet_steps_follow_the_stream() {
    let starting = replay(FULL, 1);
    assert_eq!(step(&starting, None), Step::Starting);
    let plan = replay(FULL, 3);
    assert!(
        matches!(step(&plan, None), Step::Plan { question, .. } if question.title == "Install CortexKit?")
    );
    let computer = replay(FULL, 4);
    assert!(matches!(step(&computer, None), Step::Question(q) if q.title == "Your computers"));
    let working = replay(FULL, 10);
    assert_eq!(step(&working, None), Step::Working);
    assert_eq!(step(&replay(FULL, usize::MAX), None), Step::Done);
    let mut prompt = replay(FULL, 10);
    prompt.apply(decode_line(
        br#"{"schema":"ck.setup.event/v1","seq":11,"type":"prompt","sentence":"This computer asks for your password."}"#,
    ));
    assert_eq!(
        step(&prompt, None),
        Step::Prompt("This computer asks for your password.")
    );
    prompt.apply(decode_line(
        br#"{"schema":"ck.setup.event/v1","seq":12,"type":"prompt_end"}"#,
    ));
    assert_eq!(step(&prompt, None), Step::Working);

    let failed = replay(fixture!("ck-setup-stream-v1/failed-part.jsonl"), usize::MAX);
    assert!(matches!(step(&failed, None), Step::PartFailed(part) if part.plan.component == "mc"));
    assert_eq!(
        title(&step(&failed, None)).as_deref(),
        Some("Context and Memory Manager wasn’t set up")
    );
    let stopped = replay(fixture!("ck-setup-stream-v1/stopped.jsonl"), 6);
    assert_eq!(step(&stopped, None), Step::Stopping);
    let stopped = replay(fixture!("ck-setup-stream-v1/stopped.jsonl"), usize::MAX);
    assert_eq!(step(&stopped, None), Step::Stopped);
    let words = replay(fixture!("ck-setup-stream-v1/recovery-words.jsonl"), 4);
    assert!(matches!(step(&words, None), Step::Words(r) if r.word_count == 24));
    let declined = replay(fixture!("ck-setup-stream-v1/declined.jsonl"), usize::MAX);
    assert_eq!(step(&declined, None), Step::NothingChanged);
    let refused = replay(
        fixture!("ck-setup-stream-v1/plan-changed.jsonl"),
        usize::MAX,
    );
    assert!(matches!(step(&refused, None), Step::Refused(e) if e.retry == Some(true)));
    let mut cut = replay(FULL, 20);
    cut.process_ended(None);
    assert_eq!(step(&cut, None), Step::NoResult);
    let mut old = SetupState::default();
    old.process_ended(Some(2));
    assert_eq!(step(&old, None), Step::TooOld);
    let paths = ["/home/ada/.local/share/cortexkit/cmd/ck".to_owned()];
    assert!(matches!(
        step(&old, Some(StartFailure::NotFound(&paths))),
        Step::CantRun(_)
    ));
}

/// A first install downloads CortexKit before setup itself can run. Whatever
/// stops it there reads as setup's own sentence, never as an old CortexKit,
/// and Try again stands only where trying again can help.
#[test]
fn setup_first_download_errors_read_in_words_and_offer_try_again_only_when_it_helps() {
    let mut kept_from_trying = Vec::new();
    for stream in [
        fixture!("ck-setup-stream-v1/bootstrap-cannot-write.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-download-damaged.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-download-failed.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-list-unusable.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-no-space.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-other-app.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-other-ck.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-setup-running.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-setup-too-new.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-setup-unavailable.jsonl"),
        fixture!("ck-setup-stream-v1/bootstrap-unsupported-computer.jsonl"),
    ] {
        let mut state = replay(stream, usize::MAX);
        state.process_ended(Some(2));
        let shown = step(&state, None);
        let Step::Refused(error) = &shown else {
            panic!("{shown:?}");
        };
        assert!(error.sentence.ends_with('.'), "{}", error.sentence);
        let offered = foot(&shown, false, true)
            .buttons
            .iter()
            .any(|button| button.act == Act::TryAgain);
        assert_eq!(Some(offered), error.retry, "{:?}", error.code);
        if !offered {
            kept_from_trying.push(error.code.clone().unwrap_or_default());
        }
    }
    assert_eq!(
        kept_from_trying,
        ["setup_unavailable", "unsupported_computer"]
    );
    // A `ck` of somebody else in the way can be moved aside, then tried again.
    let other_ck = replay(
        fixture!("ck-setup-stream-v1/bootstrap-other-ck.jsonl"),
        usize::MAX,
    );
    let Step::Refused(error) = step(&other_ck, None) else {
        panic!("expected a refusal");
    };
    assert_eq!(
        error.sentence,
        "A program named ck that CortexKit didn't install is in the way. Move it aside, then try again. Setup changed nothing."
    );
}

#[test]
fn setup_restart_waits_for_exit_and_only_ends_the_child_once_at_ten_seconds() {
    assert!(!RestartWait::can_wait(&replay(FULL, 3)));
    assert!(RestartWait::can_wait(&replay(FULL, usize::MAX)));

    let mut wait = RestartWait::new(4.);
    assert_eq!(wait.poll(13.999, true), RestartAction::WaitUntil(14.));
    assert_eq!(wait.poll(14., true), RestartAction::EndPrevious);
    assert_eq!(wait.poll(15., true), RestartAction::WaitForExit);
    assert_eq!(wait.poll(16., false), RestartAction::Start);

    let mut quick_exit = RestartWait::new(4.);
    assert_eq!(quick_exit.poll(5., false), RestartAction::Start);
    // An exit observed at the deadline also needs no termination request.
    assert_eq!(quick_exit.poll(14., false), RestartAction::Start);
}

#[test]
fn setup_waiting_foot_keeps_try_again_visible_but_disables_its_shortcut() {
    let waiting = foot(&Step::Unfinished, false, true).waiting_for_restart();
    assert_eq!(
        waiting.buttons,
        [
            button(OPEN_LOG, Act::OpenLog, Weight::Plain),
            button(TRY_AGAIN, Act::TryAgain, Weight::Waiting),
        ]
    );
    assert!(waiting.hints.is_empty());
    assert_eq!(waiting.escape.1, Act::Close);
}

#[test]
fn setup_sheet_plan_buttons_put_setups_recommended_choice_last() {
    let state = replay(FULL, 3);
    let foot = foot(&step(&state, None), false, true);
    assert_eq!(
        foot.buttons,
        [
            Button {
                label: "Cancel".into(),
                act: Act::Answer(Some(1)),
                weight: Weight::Plain
            },
            Button {
                label: "Install".into(),
                act: Act::Answer(Some(0)),
                weight: Weight::Primary
            },
        ]
    );
    assert_eq!(foot.escape, ("Cancel setup".into(), Act::Answer(None)));
    assert_eq!(foot.hints, [(&["Return"][..], "Install".to_owned())]);
    let Some(plan) = &state.plan else { panic!() };
    assert_eq!(
        plan_line(plan, Some("0.17.10")),
        "CortexKit 0.17.10, 4 parts. About 545 MB to download."
    );
    assert_eq!(
        plan_note("Install"),
        "Nothing changes on this computer until you choose Install. You can stop setup at any point."
    );
}

#[test]
fn setup_search_unavailable_has_only_a_primary_continue() {
    let state = replay(SEARCH_UNAVAILABLE, 41);
    let step = step(&state, None);
    let Step::Question(question) = step else {
        panic!()
    };
    assert_eq!(question.kind, QuestionKind::SearchUnavailable);
    assert_eq!(question.leave.as_deref(), Some("Continue"));
    assert!(radio_choices(question).is_empty());

    let foot = foot(&step, false, false);
    assert_eq!(
        foot.buttons,
        [button("Continue", Act::AnswerPicked, Weight::Primary)]
    );
    assert_eq!(foot.hints, [(&["Return"][..], "Continue".to_owned())]);
    assert_eq!(foot.escape_hint(&step), None);
    assert_eq!(foot.escape, ("Continue".into(), Act::Answer(None)));
}

#[test]
fn setup_one_choice_names_only_the_actions_it_offers() {
    let state = replay(SEARCH_UNAVAILABLE, 41);
    let Step::Question(question) = step(&state, None) else {
        panic!()
    };
    let mut question = question.clone();
    question.choices[0].label = "Use exact words".into();
    let main = button("Use exact words", Act::AnswerPicked, Weight::Primary);
    for leave in [None, Some("Skip")] {
        question.leave = leave.map(str::to_owned);
        let step = Step::Question(&question);
        let foot = foot(&step, false, false);
        let mut buttons = Vec::new();
        if let Some(label) = leave {
            buttons.push(button(label, Act::Answer(None), Weight::Plain));
        }
        buttons.push(main.clone());
        assert_eq!(foot.buttons, buttons);
        assert_eq!(
            foot.hints,
            [(&["Return"][..], "Use exact words".to_owned())]
        );
        assert_eq!(foot.escape_hint(&step), leave);
        assert_eq!(
            foot.escape,
            match leave {
                Some(label) => (label.into(), Act::Answer(None)),
                None => ("Close".into(), Act::Close),
            }
        );
    }
}

#[test]
fn setup_two_choices_keep_the_cards_and_choice_hint() {
    let state = replay(FULL, 4);
    let step = step(&state, None);
    let Step::Question(question) = step else {
        panic!()
    };
    assert_eq!(radio_choices(question).len(), 2);
    let foot = foot(&step, false, false);
    assert_eq!(
        foot.buttons,
        [
            button("Skip", Act::Answer(None), Weight::Plain),
            button("Continue", Act::AnswerPicked, Weight::Primary),
        ]
    );
    assert_eq!(
        foot.hints,
        [
            (&["↑", "↓"][..], "Choose".to_owned()),
            (&["Return"][..], "Continue".to_owned())
        ]
    );
    assert_eq!(foot.escape_hint(&step), Some("Skip"));
}

#[test]
fn setup_sheet_words_wait_until_every_word_is_typed() {
    let state = replay(fixture!("ck-setup-stream-v1/recovery-words.jsonl"), 4);
    let waiting = foot(&step(&state, None), false, true);
    assert_eq!(waiting.buttons[1].weight, Weight::Waiting);
    assert_eq!(waiting.escape, (SKIP_WORDS.into(), Act::SkipWords));
    let ready = foot(&step(&state, None), true, true);
    assert_eq!(ready.buttons[1].weight, Weight::Primary);
}

/// Setup asks one more question after its parts. A kind this app doesn't
/// know is drawn from its own words, and a "no" to it leaves no part open.
#[test]
fn a_part_the_person_puts_off_is_through() {
    let asked = |lines: &str| {
        lines
            .replace(r#""kind":"computer""#, r#""kind":"operator_prompt""#)
            .replace(r#""state":"skipped""#, r#""state":"not_now""#)
            .replace(r#""state":"limited""#, r#""state":"not_now""#)
    };
    let stream = asked(FULL);
    assert_ne!(stream, FULL);
    assert!(
        matches!(step(&replay(&stream, 4), None), Step::Question(q) if q.title == "Your computers")
    );
    let end = replay(&stream, usize::MAX);
    assert!(
        end.parts
            .iter()
            .any(|part| part.state == Some(PartState::NotNow))
    );
    assert_eq!(done_line(&end), done_line(&replay(FULL, usize::MAX)));
    assert_eq!(step(&end, None), Step::Done);
}

#[test]
fn setup_sheet_lines_say_what_each_part_is_doing() {
    let plan = replay(FULL, 3);
    assert!(!under_way(&plan));
    assert_eq!(part_line(&plan.parts[0], standing(&plan)), "Would install");
    let moving = replay(FULL, 18);
    assert_eq!(
        part_line(&moving.parts[0], standing(&moving)),
        "Downloading, 0 B of 182 MB"
    );
    assert_eq!(part_progress(&moving.parts[0], standing(&moving)), Some(0.));
    let mut here = moving.parts[0].clone();
    here.done_bytes = here.total_bytes;
    assert_eq!(part_line(&here, Standing::UnderWay), "Downloaded");
    let done = replay(FULL, 20);
    assert_eq!(
        part_line(&done.parts[0], standing(&done)),
        "Installed, running"
    );
    assert_eq!(part_progress(&done.parts[0], standing(&done)), None);
    assert_eq!(done_line(&done), "1 of 4 parts done.");
    assert_eq!(parts_heading(1), "1 PART");
    assert_eq!(parts_heading(21), "21 PARTS");
    assert_eq!(size(1_203_010_848), "1.2 GB");
    assert_eq!(size(252), "252 B");
    assert_eq!(
        subtitle(&done).as_deref(),
        Some("CortexKit 0.17.10 · on this computer")
    );
}

const STOPPED: &str = fixture!("ck-setup-stream-v1/stopped.jsonl");

/// Replays `stdout` through `lines`, then `more`, lines written for the test.
fn replay_then(stdout: &str, lines: usize, more: &[&str]) -> SetupState {
    let mut state = replay(stdout, lines);
    for line in more {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

fn lines(state: &SetupState) -> Vec<String> {
    state
        .parts
        .iter()
        .map(|part| part_line(part, standing(state)))
        .collect()
}

#[test]
fn setup_parts_not_reached_yet_wait_their_turn_once_the_plan_is_agreed() {
    // Setup goes on from the plan to its next question: the person agreed.
    let agreed = replay(FULL, 4);
    assert!(under_way(&agreed));
    assert_eq!(lines(&agreed), ["Waiting to install"; 4]);
    let moving = replay(FULL, 18);
    assert_eq!(
        lines(&moving),
        [
            "Downloading, 0 B of 182 MB",
            "Waiting to install",
            "Waiting to install",
            "Waiting to install"
        ]
    );
    // Each action waits in its own words; a part setup keeps as it is
    // keeps the plan's phrase.
    let stopping = replay(STOPPED, 5);
    assert_eq!(
        lines(&stopping),
        [
            "Waiting to set up",
            "Downloading, 0 B of 252 B",
            "Already current"
        ]
    );
    let mut part = moving.parts[1].clone();
    part.plan.action = Action::Update;
    assert_eq!(part_line(&part, Standing::UnderWay), "Waiting to update");
    part.plan.action = Action::Remove;
    assert_eq!(part_line(&part, Standing::UnderWay), "Waiting to remove");
    part.plan.action = Action::Other("rebuild".into());
    part.plan.planned = "would rebuild".into();
    assert_eq!(part_line(&part, Standing::UnderWay), "Would rebuild");

    // Once setup ends, a part it never reached is waiting for nothing: it
    // says what the plan would have done. The one it was at didn't come about.
    let stopped = replay(STOPPED, usize::MAX);
    assert_eq!(
        lines(&stopped),
        ["Would configure", "Not installed", "Already current"]
    );
    // A plan shown and never agreed to: a dry run, a declined plan, and a
    // plan refused because the installation changed under it.
    for (sample, stdout, through) in [
        ("dry-run", fixture!("ck-setup-stream-v1/dry-run.jsonl"), 2),
        ("declined", fixture!("ck-setup-stream-v1/declined.jsonl"), 4),
        (
            "plan-changed",
            fixture!("ck-setup-stream-v1/plan-changed.jsonl"),
            4,
        ),
    ] {
        let state = replay(stdout, through);
        assert!(state.running(), "{sample} ended before line {through}");
        assert!(!under_way(&state), "{sample} is under way");
        assert_eq!(lines(&state)[0], "Would configure", "{sample}");
    }
    // The plan's question asked again after an error is the plan again.
    let again = replay_then(
        FULL,
        3,
        &[
            r#"{"code":"busy","retry":true,"schema":"ck.setup.event/v1","sentence":"Setup is busy.","seq":4,"type":"error"}"#,
            &FULL
                .lines()
                .nth(2)
                .unwrap()
                .replace("\"seq\":3", "\"seq\":5"),
        ],
    );
    assert!(matches!(step(&again, None), Step::Plan { .. }));
    assert!(!under_way(&again));
    assert_eq!(lines(&again)[0], "Would install");
}

/// Marks and the count come from one rule, so that they agree at every
/// line of a run: a part that is already current is done from the moment
/// setup begins, and no part is at work once setup has ended.
#[test]
fn setup_marks_agree_with_the_count_and_nothing_loads_after_the_end() {
    let marks = |state: &SetupState| -> Vec<PartMark> {
        let run = standing(state);
        let parts = state.parts.iter();
        parts.map(|part| part_mark(part, run)).collect()
    };
    use PartMark::{Done, Waiting, Working};
    // The plan, before the person agreed to it.
    let plan = replay(STOPPED, 3);
    assert_eq!(marks(&plan), [Waiting; 3]);
    assert_eq!(done_line(&plan), "0 of 3 parts done.");
    for (lines, running) in [(5, true), (6, true), (usize::MAX, false)] {
        let state = replay(STOPPED, lines);
        assert_eq!(state.running(), running, "{lines}");
        let loads = if running { Working } else { Waiting };
        assert_eq!(marks(&state), [Waiting, loads, Done], "{lines}");
        assert_eq!(done_line(&state), "1 of 3 parts done.", "{lines}");
        assert_eq!(
            part_progress(&state.parts[1], standing(&state)),
            running.then_some(0.),
            "{lines}"
        );
    }

    let mut part = replay(STOPPED, usize::MAX).parts[1].clone();
    for (action, words) in [
        (Action::Install, "Not installed"),
        (Action::Update, "Not updated"),
        (Action::Configure, "Not set up"),
        (Action::Remove, "Not removed"),
        (Action::Other("rebuild".into()), "Would install"),
    ] {
        part.plan.action = action;
        assert_eq!(part_line(&part, Standing::Ended), words);
    }
    // Nobody said how this one ended, so the row claims nothing of the part.
    let mut lost = replay(STOPPED, 5);
    lost.process_ended(Some(1));
    assert_eq!(standing(&lost), Standing::Lost);
    assert_eq!(marks(&lost), [Waiting, Waiting, Done]);
    assert_eq!(lines(&lost)[1], "Would install");
}

#[test]
fn setup_part_in_progress_is_the_one_at_work_or_else_the_next_not_through() {
    let at = |stdout: &str, lines: usize| part_in_progress(&replay(stdout, lines));
    // The plan: nothing is in progress until the person agrees to it.
    assert_eq!(at(FULL, 3), None);
    // Agreed, with a question before any part: the first part is next.
    assert_eq!(at(FULL, 4), Some(0));
    assert_eq!(at(FULL, 18), Some(0));
    // The CortexKit part and the vault done, the third part not started yet.
    assert_eq!(at(FULL, 27), Some(2));
    assert_eq!(at(FULL, 28), Some(2));
    // Setup goes back to the CortexKit part to set up its message hub.
    assert_eq!(at(FULL, 40), Some(0));
    // Every part through while setup asks about search models.
    assert_eq!(at(FULL, 42), None);
    assert_eq!(at(FULL, 43), Some(3), "a model download is work too");
    assert_eq!(at(FULL, usize::MAX), None, "setup ended");
    // A part setup keeps as it is gets no report, and never holds the list.
    let mc_done = r#"{"component":"mc","schema":"ck.setup.event/v1","seq":6,"state":"done","text":"installed","type":"part"}"#;
    let core_done = r#"{"component":"core","schema":"ck.setup.event/v1","seq":7,"state":"done","text":"configured","type":"part"}"#;
    assert_eq!(part_in_progress(&replay(STOPPED, 5)), Some(1));
    assert_eq!(
        part_in_progress(&replay_then(STOPPED, 5, &[mc_done])),
        Some(0)
    );
    assert_eq!(
        part_in_progress(&replay_then(STOPPED, 5, &[mc_done, core_done])),
        None
    );
}

/// A live run on a clean Mac: a first run that failed on the network, then
/// Try again, each with 21 parts.
const LIVE: &str = fixture!("ck-setup-stream-live-v1/clean-mac-21-parts.jsonl");
/// The lines of [`LIVE`]'s first run; Try again starts on the next.
const LIVE_FIRST: usize = 37;

/// [`LIVE`]'s second run, through line `through` of the file.
fn live_again(through: usize) -> SetupState {
    let again: String = LIVE
        .lines()
        .take(through)
        .skip(LIVE_FIRST)
        .map(|line| format!("{line}\n"))
        .collect();
    replay(&again, usize::MAX)
}

#[test]
fn setup_part_in_progress_follows_a_live_run_that_comes_back_to_parts() {
    let first = |through: usize| part_in_progress(&replay(LIVE, through));
    assert_eq!(first(33), Some(4), "the vault downloads");
    assert_eq!(first(35), Some(4), "the vault failed: its row stays");
    assert_eq!(first(LIVE_FIRST), None, "setup ended");

    let at = |through: usize| part_in_progress(&live_again(through));
    assert_eq!(at(40), None, "the plan's question");
    // Agreed. The first four parts are already there and are only
    // configured or kept, which setup does at the end.
    assert_eq!(at(41), Some(0));
    let again = live_again(42);
    assert_eq!(again.parts[4].plan.name, "Credential Vault");
    assert_eq!(
        lines(&again)[..6],
        [
            "Waiting to set up",
            "Waiting to set up",
            "Waiting to set up",
            "Already current",
            "Downloading",
            "Waiting to install"
        ]
    );
    assert_eq!(at(42), Some(4));
    // Between the vault's end and the next part's start, the next part in
    // the plan, never the parts at the top that wait for the end.
    assert_eq!(at(47), Some(5));
    assert_eq!(at(49), Some(5));
    assert_eq!(at(125), Some(20));
    // The last part done, setup comes back to the top.
    assert_eq!(at(126), Some(0));
    assert_eq!(at(128), Some(1), "the part setup reported on last");
    assert_eq!(at(131), Some(1), "the Daemon done: a part still at work");
    assert_eq!(at(134), None, "every part through");
    assert_eq!(at(135), Some(0));
    assert_eq!(at(139), Some(5), "the search models download");
    assert_eq!(at(LIVE.lines().count()), None, "setup ended");
}

#[test]
fn setup_parts_list_keeps_the_part_in_progress_in_sight_unless_the_person_scrolled() {
    let mut follow = Follow::default();
    assert_eq!(follow.next(None, 0.), None);
    assert_eq!(follow.next(Some(0), 1.), Some(0));
    assert_eq!(
        follow.next(Some(0), 2.),
        Some(0),
        "the row stays in sight as it grows"
    );
    assert_eq!(follow.next(Some(1), 3.), Some(1));
    // The person scrolls: news of the same part leaves the list where they
    // put it, and so does a part that starts soon after, with the rest of
    // its work.
    follow.scrolled_by_hand(10.);
    assert_eq!(follow.next(Some(1), 11.), None);
    assert_eq!(follow.next(Some(2), 10. + HAND_PAUSE - 0.5), None);
    assert_eq!(follow.next(Some(2), 60.), None);
    // The part after is followed again.
    assert_eq!(follow.next(Some(3), 61.), Some(3));
    assert_eq!(follow.next(Some(3), 62.), Some(3));
    // A part that starts once the pause is over is followed at once.
    follow.scrolled_by_hand(70.);
    assert_eq!(follow.next(Some(4), 70. + HAND_PAUSE), Some(4));
    // Setup done: nothing to follow, and nothing moves.
    assert_eq!(follow.next(None, 80.), None);
}

fn checklist() -> crate::setup::Question {
    use crate::setup::samples::{CHOOSE_REFUSED, checklist_line};
    let crate::setup::Event::Question(question) =
        decode_line(checklist_line(CHOOSE_REFUSED).as_bytes())
            .unwrap()
            .event
    else {
        panic!()
    };
    question
}

#[test]
fn setup_checklist_stays_closed_under_what_each_part_needs() {
    let question = checklist();
    let mut ticks = Checklist::new(&question);
    assert_eq!(
        ticks.ticked(),
        [0, 1, 2, 3, 4],
        "the rows setup ticks start ticked"
    );
    // Ticking Service Connections ticks Fonsos and Projects, which it needs.
    assert!(ticks.toggle(&question, 6));
    assert_eq!(ticks.ticked(), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(
        ticks.needed_by(&question, 5).as_deref(),
        Some("Needed by Service Connections")
    );
    assert_eq!(ticks.needed_by(&question, 6), None);
    assert_eq!(
        ticks.needed_by(&question, 0),
        None,
        "a locked row says nothing"
    );
    // Unticking Fonsos and Projects takes Service Connections with it.
    assert!(ticks.toggle(&question, 5));
    assert_eq!(ticks.ticked(), [0, 1, 2, 3, 4]);
    // CortexKit is locked, and every part that needs it would go with it.
    assert!(ticks.toggle(&question, 6));
    assert!(!ticks.toggle(&question, 0));
    assert_eq!(ticks.ticked(), [0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn setup_checklist_names_its_parts_without_the_ids_setup_writes_after_them() {
    let question = checklist();
    let names: Vec<&str> = question
        .choices
        .iter()
        .map(|choice| part_name(&choice.label))
        .collect();
    assert!(names.contains(&"CortexKit"), "{names:?}");
    assert!(names.contains(&"Agent Foundational Toolkit"), "{names:?}");
    assert!(
        names.iter().all(|name| !name.contains('(')),
        "an id is left: {names:?}"
    );
    // Words in brackets that are no module's id belong to the name.
    for whole in ["Harbour Map (beta)", "my-module (my-module)", "Usage)"] {
        assert_eq!(part_name(whole), whole);
    }
}

#[test]
fn setup_checklist_starts_from_setups_ticks_not_from_what_is_installed() {
    use crate::setup::samples::{CHOOSE_NEEDS_MISSING, checklist_line};
    let crate::setup::Event::Question(question) =
        decode_line(checklist_line(CHOOSE_NEEDS_MISSING).as_bytes())
            .unwrap()
            .event
    else {
        panic!()
    };
    let ticks = Checklist::new(&question);
    // Service Connections is installed and needs Fonsos and Projects, which
    // is missing. Starting it ticked offers to install the missing part.
    assert_eq!(ticks.ticked(), [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(
        ticks.needed_by(&question, 5).as_deref(),
        Some("Needed by Service Connections")
    );
}

#[test]
fn setup_checklist_step_and_foot() {
    use crate::setup::samples::{CHOOSE_REFUSED, checklist_line};
    let mut state = SetupState::default();
    state.apply(decode_line(
        CHOOSE_REFUSED.lines().next().unwrap().as_bytes(),
    ));
    let question = checklist_line(CHOOSE_REFUSED);
    state.apply(decode_line(question.as_bytes()));
    assert!(matches!(step(&state, None), Step::Checklist(_)));
    let foot = foot(&step(&state, None), false, false);
    assert_eq!(foot.buttons.last().unwrap().act, Act::SendTicked);
    // A question whose selection the app doesn't know is only left.
    let unknown = question
        .replace("\"many\"", "\"ranked\"")
        .replace("\"seq\":2", "\"seq\":3");
    state.apply(decode_line(unknown.as_bytes()));
    assert!(matches!(step(&state, None), Step::Unanswerable(_)));
    let foot = super::foot(&step(&state, None), false, false);
    assert!(foot.buttons.iter().all(|b| b.act == Act::Answer(None)));
}

#[test]
fn setup_operations_never_carry_the_words() {
    use crate::setup::Id;
    let id = Id::Number(3);
    assert_eq!(
        operation::words(4, &id, true),
        Operation {
            kind: "setup.words",
            target: "4:3".into(),
            choice: "send".into()
        }
    );
    assert_eq!(
        operation::start(Entry::Choose),
        Operation {
            kind: "setup.start",
            target: "choose".into(),
            choice: String::new()
        }
    );
    assert_eq!(operation::answer(1, &id, "Install").choice, "Install");
}

/// A note line made up for this test: no recorded stream has `lines` yet.
fn note(kind: &str, lines: serde_json::Value) -> SummaryNote {
    let line = serde_json::json!({
        "schema": "ck.setup.event/v1",
        "seq": 1,
        "type": "summary_note",
        "kind": kind,
        "text": "Safety level: Balanced",
        "lines": lines,
    });
    match decode_line(line.to_string().as_bytes()).unwrap().event {
        crate::setup::Event::SummaryNote(note) => note,
        event => panic!("read as {event:?}"),
    }
}

#[test]
fn the_recovery_key_note_reads_in_the_pages_words_and_every_other_note_in_its_own() {
    let recovery = note("recovery_key", serde_json::json!(["Run a command."]));
    assert_eq!(
        note_words(&recovery),
        NoteWords {
            name: Some("Recovery key"),
            text: "Not set up yet. In Alfonso, open Sign-ins & keys to make one, or to use the \
                   one from your other computer.",
            lines: &[],
        }
    );
    for kind in ["safety_level", "text", "something_new"] {
        let kept = note(kind, serde_json::json!(["Asks before it sends."]));
        assert_eq!(
            note_words(&kept),
            NoteWords {
                name: None,
                text: "Safety level: Balanced",
                lines: &["Asks before it sends.".to_owned()],
            },
            "{kind}"
        );
    }
    // Lines the app can't read leave the sentence as it is.
    let malformed = note("safety_level", serde_json::json!("Asks before it sends."));
    assert_eq!(note_words(&malformed).text, "Safety level: Balanced");
    assert!(note_words(&malformed).lines.is_empty());
}

/// Alfonso isn't installed yet then, so a recovery key made there is no way
/// on, while going on with setup is.
#[test]
fn a_stopped_setup_says_how_far_it_came_and_offers_to_go_on() {
    let mut stopped = replay(STOPPED, usize::MAX);
    stopped.notes = vec![
        note("recovery_key", serde_json::json!([])),
        note("text", serde_json::json!([])),
    ];
    let page = step(&stopped, None);
    assert_eq!(page, Step::Stopped);
    assert_eq!(
        stopped_line(&stopped).unwrap(),
        "1 of 3 parts done. Setup can go on from here at any time."
    );
    let kinds = |page: &Step<'_>| -> Vec<NoteKind> {
        let kept = follow_ups(page, &stopped);
        kept.map(|note| note.kind.clone()).collect()
    };
    assert_eq!(kinds(&page), [stopped.notes[1].kind.clone()]);
    assert_eq!(kinds(&Step::Done).len(), 2);
    let foot = foot(&page, false, false);
    assert_eq!(
        foot.buttons.last(),
        Some(&button("Continue setup", Act::TryAgain, Weight::Primary))
    );
    // Before its plan it has no parts to count.
    assert_eq!(stopped_line(&SetupState::default()), None);
}

#[test]
fn alfonso_setup_names_no_program_or_terminal_when_a_ck_cant_run() {
    use crate::setup::program::{HELD_BACK, NOT_COMPLETE};
    let paths = [String::from("/nowhere/ck")];
    let steps = [
        Step::TooOld,
        Step::CantRun(StartFailure::NotFound(&paths)),
        Step::CantRun(StartFailure::CantStart("/nowhere/ck")),
    ];
    for step in &steps {
        let installed = program::lacking(true, Entry::Alfonso, step).unwrap();
        assert_eq!(installed.sentence(), NOT_COMPLETE);
        let foot = installed.foot();
        assert_eq!(foot.hints, [(&["Return"][..], "Set up CortexKit".into())]);
        let acts: Vec<_> = foot.buttons.into_iter().map(|button| button.act).collect();
        assert_eq!(acts, [Act::Close, Act::Start(Entry::RunAgain)]);

        let fetched = program::lacking(true, Entry::RunAgain, step).unwrap();
        assert_eq!(fetched.sentence(), HELD_BACK);
        let acts: Vec<_> = fetched
            .foot()
            .buttons
            .into_iter()
            .map(|button| button.act)
            .collect();
        assert_eq!(acts, [Act::Close, Act::TryAgain]);

        // The regular app keeps its own words.
        assert_eq!(program::lacking(false, Entry::RunAgain, step), None);
    }
    assert_eq!(program::lacking(true, Entry::Alfonso, &Step::Done), None);
}

/// Linux's last part lets CortexKit ask "Verify it's you". Its question uses
/// its own title, body and choices, and leaving it leaves the part `not_now`
/// without failing setup.
#[test]
fn operator_prompt_question_and_not_now_part_read_from_the_recordings() {
    let not_now = fixture!("ck-setup-stream-v1/operator-prompt-not-now.jsonl");
    let asked = replay(not_now, 14);
    let Step::Question(question) = step(&asked, None) else {
        panic!("expected the operator_prompt question");
    };
    assert_eq!(question.kind, QuestionKind::OperatorPrompt);
    assert_eq!(
        question.title,
        "One thing that only an administrator can allow"
    );
    assert_eq!(question.body.len(), 3);
    assert_eq!(question.choices.len(), 1);
    assert_eq!(question.choices[0].label, "Do it now");
    let foot = foot(&step(&asked, None), false, false);
    assert_eq!(
        foot.buttons,
        [
            button("Not now", Act::Answer(None), Weight::Plain),
            button("Do it now", Act::AnswerPicked, Weight::Primary),
        ]
    );
    assert_eq!(foot.escape, ("Not now".into(), Act::Answer(None)));
    assert_eq!(foot.escape_hint(&step(&asked, None)), Some("Not now"));

    let state = replay(not_now, usize::MAX);
    assert_eq!(state.outcome(), Some(Outcome::Finished));
    assert_eq!(step(&state, None), Step::Done);
    assert_eq!(done_line(&state), "5 of 5 parts done.");
    assert!(state.parts.iter().any(|part| {
        part.plan.component == "operator_prompt" && part.state == Some(PartState::NotNow)
    }));

    for name in [
        fixture!("ck-setup-stream-v1/operator-prompt-done.jsonl"),
        fixture!("ck-setup-stream-v1/operator-prompt-closed-window.jsonl"),
        fixture!("ck-setup-stream-v1/operator-prompt-refused.jsonl"),
        fixture!("ck-setup-stream-v1/operator-prompt-no-password.jsonl"),
    ] {
        let state = replay(name, usize::MAX);
        assert_eq!(state.outcome(), Some(Outcome::Finished), "{name}");
        assert_eq!(step(&state, None), Step::Done, "{name}");
    }
}

#[test]
fn the_last_page_names_the_parts_that_are_not_ready_and_what_is_missing() {
    let state = replay(FULL, usize::MAX);
    assert_eq!(
        not_ready(&state),
        [(
            "CortexKit",
            "Installed; the message hub isn't ready yet: hub approval was declined or unavailable. Try setting up the message hub again later.".to_owned()
        )]
    );
    assert!(not_ready(&replay(FULL, 10)).is_empty());
}

mod service_0_25_37;

#[test]
fn macos_too_old_in_setup_shows_the_sentence_and_offers_no_try_again() {
    let state = replay(
        fixture!("ck-setup-stream-v1/macos-too-old.jsonl"),
        usize::MAX,
    );
    let shown = step(&state, None);
    assert_eq!(title(&shown).as_deref(), Some(DIDNT_RUN));
    let Step::Refused(error) = &shown else {
        panic!("expected a refusal, got {shown:?}");
    };
    assert_eq!(error.code.as_deref(), Some(crate::setup::MACOS_TOO_OLD));
    assert_eq!(error.retry, Some(false));
    assert!(
        error
            .sentence
            .starts_with("CortexKit needs macOS 15 or newer.")
    );

    let feet = [
        foot(&shown, false, false),
        crate::panes::welcome::full_foot(&shown, false, false),
        operator_prompt::foot_for(Entry::OperatorPrompt, &shown, false, false),
    ];
    for foot in feet {
        assert_eq!(foot.buttons.len(), 1, "{foot:?}");
        assert_eq!(foot.buttons[0].act, Act::Close, "{foot:?}");
    }
}
