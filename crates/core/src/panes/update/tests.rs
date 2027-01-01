use serde_json::{Value, json};

use super::*;
use crate::setup::decode_line;
use crate::setup::upgrade::{read_last, read_plan};

const PLAN: &str = fixture!("ck-upgrade-draft/draft-dry-run.json");
const RUN: &str = fixture!("ck-upgrade-draft/draft-run.jsonl");
const DIGEST: &str = "7d1f0c5e9a3b48c2be6f1a0d94e75c3862fb1d0ea7c94b53d8e2f60a1b7c9d34";
const ID: &str = "20261222T160000Z-4f9a";

fn preview(change: impl FnOnce(&mut Value)) -> Preview {
    let mut answer: Value = serde_json::from_str(PLAN).unwrap();
    change(&mut answer);
    match read_plan(answer.to_string().as_bytes()) {
        Planned::Ready(preview) => *preview,
        other => panic!("{other:?}"),
    }
}

fn ready(preview: Preview) -> Plan {
    Plan::Read {
        planned: Planned::Ready(Box::new(preview)),
        note: None,
    }
}

#[test]
fn a_plan_with_only_automatic_leftovers_needs_no_press() {
    let plan = preview(|answer| {
        answer["plan"]["parts"] = json!([]);
        answer["plan"]["still_to_do"] = json!([
            {"code":"chrome_extension", "module_id":"cerebellum", "name":"Browser and Computer Use", "sentence":"The extension for your own Chrome isn’t up to date yet.", "fix":"upgrade"},
        ]);
    });
    let read = ready(plan);
    assert!(!read.may_start(DIGEST, false));
    assert!(!read.may_start(DIGEST, true));
    assert_eq!(page(&read, None), Page::UpToDate);
}

/// The draft run up to its line `through`.
fn run(through: usize) -> Run {
    let mut run = Run::started(DIGEST);
    for line in RUN.lines().take(through) {
        run.apply(decode_line(line.as_bytes()));
    }
    run
}

fn say(run: &mut Run, line: Value) {
    let mut line = line;
    line["schema"] = "ck.setup.event/v1".into();
    line["seq"] = (run.state.last_seq() + 1).into();
    assert!(
        run.apply(decode_line(line.to_string().as_bytes())),
        "{line}"
    );
}

fn last(id: &str, state: &str, error: Value) -> Option<Last> {
    let answer = json!({
        "schema": "ck.upgrade.last/v1",
        "run": {"run_id": id, "state": state, "plan_digest": DIGEST, "error": error},
        "app_placement": null,
    });
    read_last(answer.to_string().as_bytes())
}

fn shown(run: &Run) -> Page<'_> {
    page(&Plan::None, Some(run))
}

#[test]
fn the_first_page_says_what_the_plan_does() {
    let plan = preview(|_| ());
    let rows: Vec<_> = plan.parts.iter().map(versions).collect();
    assert_eq!(
        rows,
        [
            "0.25.12 → 0.26.0",
            "0.49.0 → 0.50.0",
            "0.6.0 → 0.6.1",
            "0.1.0 → 0.2.0 · restarts when you say so"
        ]
    );
    assert_eq!(
        review_lines(&plan),
        [
            "156 MB to download. Your Fonsos pause for about a minute while CortexKit restarts.",
            "Remote Builds stays off, as it is now.",
        ]
    );
    assert_eq!(
        backup_line(&plan),
        "Back up first (2.1 GB). Without a backup you can’t go back."
    );
}

/// `ck upgrade --undo` leaves Alfonso as it is.
#[test]
fn an_update_of_alfonso_alone_promises_no_way_back() {
    let alone = |possible: bool| {
        preview(|answer| {
            let parts = answer["plan"]["parts"].as_array_mut().unwrap();
            parts.retain(|part| part["component"] == "alfonso-desktop");
            assert_eq!(parts.len(), 1);
            answer["plan"]["backup"]["bytes"] = 5_000.into();
            answer["plan"]["backup"]["possible"] = possible.into();
        })
    };
    assert_eq!(backup_line(&alone(true)), "Back up first (5 KB).");
    assert_eq!(
        backup_line(&alone(false)),
        "A backup isn’t possible right now."
    );
}

#[test]
fn the_first_page_leaves_out_what_the_plan_doesnt_do() {
    let named = |count: usize| -> Value {
        (0..count)
            .map(|at| json!({"module_id": format!("m{at}"), "name": format!("Part {at}")}))
            .collect()
    };
    let plan = preview(|answer| {
        answer["plan"]["parts"].as_array_mut().unwrap().remove(0);
        answer["plan"]["stays_off"] = named(3);
        answer["plan"]["starts_again"] = named(1);
    });
    assert_eq!(
        review_lines(&plan),
        [
            "156 MB to download.",
            "3 parts stay off, as they are now.",
            "Part 0 is off now and starts again.",
        ]
    );
}

#[test]
fn without_room_for_a_backup_the_press_names_none() {
    let plan = preview(|answer| {
        answer["plan"]["backup"]["possible"] = false.into();
        answer["plan"]["backup"]["reason"] = "A backup needs 2.1 GB.".into();
    });
    assert_eq!(backup_line(&plan), "A backup needs 2.1 GB.");
    let page = Page::Review {
        plan: &plan,
        note: None,
    };
    assert_eq!(
        buttons(&page, None, true).last().unwrap().act,
        Act::Start {
            digest: DIGEST.into(),
            backup: false
        }
    );
}

#[test]
fn a_press_finds_only_the_very_plan_it_was_drawn_with() {
    let plan = ready(preview(|_| ()));
    assert!(plan.may_start(DIGEST, true) && plan.may_start(DIGEST, false));
    assert!(!plan.may_start(&"0".repeat(64), true));
    assert!(!Plan::None.may_start(DIGEST, true));
    let nothing = ready(preview(|answer| answer["plan"]["parts"] = json!([])));
    assert!(!nothing.may_start(DIGEST, true));
    assert_eq!(page(&nothing, None), Page::UpToDate);
}

#[test]
fn the_outside_line_says_how_far_the_run_is() {
    let lines: Vec<_> = [2, 3, 5, 10, 18, 19, 20, 21, 27]
        .map(|through| run(through).outside_line().unwrap())
        .into();
    assert_eq!(
        lines,
        [
            "Starting…",
            crate::computer_check::waiting_with("Waiting for you to verify it\u{2019}s you"),
            "Downloading, 0 B of 156 MB",
            "Downloading, 61 MB of 156 MB",
            "Backing up",
            "Installing 1 of 4",
            "Installing 1 of 4",
            "Restarting",
            "Checking",
        ]
    );
    assert_eq!(run(usize::MAX).outside_line(), None);
}

/// From CortexKit 0.25.69 on, a backup says how much of it is written.
#[test]
fn a_backup_counts_what_it_has_written_and_the_next_stage_doesnt() {
    let mut run = Run::started(DIGEST);
    let mut lines: Vec<String> = Vec::new();
    for line in recorded("updated.jsonl").lines() {
        run.apply(decode_line(line.as_bytes()));
        if let Some(said) = run.outside_line()
            && lines.last() != Some(&said)
        {
            lines.push(said);
        }
    }
    let at = lines
        .iter()
        .position(|line| line.starts_with("Backing up"))
        .unwrap();
    assert_eq!(
        lines[at..at + 3],
        [
            "Backing up, 0 B of 120 MB",
            "Backing up, 64 MB of 120 MB",
            "Backing up, 120 MB of 120 MB",
        ]
    );
    assert!(lines[at + 3].starts_with("Installing"), "{}", lines[at + 3]);
}

/// Parts report in turns while they download at the same time. Neither the
/// Updates page's line nor the list's place may jump between them.
#[test]
fn downloads_side_by_side_dont_make_the_line_or_the_list_jump() {
    use crate::panes::setup::part_in_progress;
    let mut run = run(5);
    let (mut lines, mut places) = (Vec::new(), Vec::new());
    for (component, done, total) in [
        ("core", 0_u64, 41_943_040_u64),
        ("alfonso-desktop", 0, 62_914_560),
        ("core", 10_485_760, 41_943_040),
        ("alfonso-desktop", 20_971_520, 62_914_560),
        ("mc", 0, 38_797_312),
        ("core", 41_943_040, 41_943_040),
        ("alfonso-desktop", 31_457_280, 62_914_560),
        ("mc", 38_797_312, 38_797_312),
        ("alfonso-desktop", 62_914_560, 62_914_560),
    ] {
        say(
            &mut run,
            json!({"type": "part", "component": component, "state": "working",
                   "text": "downloading", "done_bytes": done, "total_bytes": total,
                   "can_stop": true}),
        );
        lines.push(run.outside_line().unwrap());
        places.push(part_in_progress(&run.state).unwrap());
    }
    assert_eq!(places, [0, 0, 0, 0, 0, 1, 1, 3, 3]);
    let here = |line: &String| {
        let (_, far) = line.split_once(", ").unwrap();
        far.split_once(' ').unwrap().0.parse::<u64>().unwrap()
    };
    assert!(
        lines.windows(2).all(|two| here(&two[0]) <= here(&two[1])),
        "{lines:?}"
    );
    assert!(
        lines.iter().all(|line| line.ends_with(" of 156 MB")),
        "{lines:?}"
    );
}

#[test]
fn a_downloaded_part_waits_for_its_turn_again() {
    use crate::panes::setup::{Standing, part_line};
    let run = run(20);
    let said: Vec<_> = run
        .state
        .parts
        .iter()
        .map(|part| part_line(part, Standing::UnderWay))
        .collect();
    assert_eq!(
        said,
        [
            "Installing",
            "Waiting to update",
            "Waiting to update",
            "Waiting to update"
        ]
    );
}

#[test]
fn the_draft_run_ends_updated_with_alfonso_waiting() {
    let run = run(usize::MAX);
    assert_eq!(shown(&run), Page::Updated);
    let buttons = buttons(&shown(&run), Some(&run), true);
    assert_eq!(buttons.last().unwrap().act, Act::RestartAlfonso);
    assert_eq!(run.end_rows().len(), 4);
}

fn ending(upgrade: Value) -> Run {
    let mut run = run(27);
    say(
        &mut run,
        json!({"type": "part", "component": "claustrum", "state": "failed",
               "text": "couldn't be installed; the old version runs"}),
    );
    say(
        &mut run,
        json!({"type": "end", "exit_code": 1, "upgrade": upgrade}),
    );
    run
}

#[test]
fn only_a_known_success_is_a_success() {
    let partly = ending(json!({"result": "partly"}));
    assert_eq!(shown(&partly), Page::Partly);
    assert_eq!(
        partly.end_rows()[0].plan.component,
        "claustrum",
        "what failed comes first"
    );
    let why = "couldn't be installed; the old version runs";
    assert_eq!(
        shown(&ending(json!({"result": "failed"}))),
        Page::Failed(why)
    );
    assert_eq!(
        shown(&ending(json!({"result": "interrupted"}))),
        Page::Failed(why)
    );
    assert_eq!(shown(&ending(Value::Null)), Page::Failed(why));
    assert_eq!(shown(&ending(json!({"result": "polished"}))), Page::Unseen);
}

#[test]
fn an_end_that_wasnt_good_has_a_row_with_the_dialogs_words() {
    let row = |run: &Run| end_row(run).map(|row| (row.title.unwrap(), row.detail));
    let said = |title: &str, detail: &str| Some((title.to_owned(), detail.to_owned()));
    let why = "couldn't be installed; the old version runs";
    assert_eq!(row(&ending(json!({"result": "failed"}))), said(FAILED, why));
    assert_eq!(
        row(&ending(json!({"result": "partly"}))),
        said(
            PARTLY,
            "Credential Vault · Couldn't be installed; the old version runs"
        )
    );
    assert_eq!(
        row(&ending(json!({"result": "polished"}))),
        said(UNSEEN, LOOKS_AGAIN)
    );
    for well in [run(20), run(usize::MAX)] {
        assert_eq!(end_row(&well), None);
    }
}

#[test]
fn nothing_changed_says_why_only_when_all_is_current() {
    for (reason, up_to_date) in [
        ("up_to_date", true),
        ("not_approved", false),
        ("app_needs_newer_system", false),
    ] {
        let mut run = run(4);
        say(
            &mut run,
            json!({"type": "nothing_changed", "reason": reason}),
        );
        say(
            &mut run,
            json!({"type": "end", "exit_code": 0, "upgrade": {"result": "nothing_changed"}}),
        );
        assert_eq!(shown(&run), Page::NothingChanged { up_to_date });
    }
}

#[test]
fn a_run_found_running_is_followed_and_not_an_error() {
    let mut run = Run::started(DIGEST);
    say(
        &mut run,
        json!({"type": "error", "code": "upgrade_running", "retry": false, "run_id": ID,
               "sentence": "An update is running."}),
    );
    assert_eq!(shown(&run), Page::Running);
    for line in RUN.lines() {
        run.apply(decode_line(line.as_bytes()));
    }
    assert_eq!(shown(&run), Page::Updated);
    assert_eq!(run.id(), Some(ID));
}

#[test]
fn a_changed_list_or_a_full_disk_asks_for_a_new_plan() {
    let refused = |code: &str| {
        let mut run = run(1);
        say(
            &mut run,
            json!({"type": "error", "code": code, "sentence": "No.", "retry": true}),
        );
        assert_eq!(run.plan_again(), None, "the run hasn't ended");
        run.process_ended(Some(2));
        run.plan_again()
    };
    assert_eq!(refused("plan_stale").as_deref(), Some(PLAN_CHANGED));
    assert_eq!(refused("backup_not_possible").as_deref(), Some("No."));
    assert_eq!(refused("bad_args"), None);
}

#[test]
fn a_stream_that_stops_short_is_asked_about_once() {
    let lost = || {
        let mut run = run(20);
        assert_eq!(run.process_ended(Some(0)), Next::AskLast);
        assert_eq!(run.process_ended(Some(0)), Next::Nothing);
        assert!(!run.over());
        assert_eq!(shown(&run), Page::Running, "not known yet, so no result");
        run
    };
    let told = |answer: Option<Last>| {
        let mut run = lost();
        assert_eq!(run.last_answered(answer), Next::Nothing);
        run
    };
    let succeeded = told(last(ID, "succeeded", Value::Null));
    assert_eq!(shown(&succeeded), Page::Updated);
    assert!(succeeded.end_rows().is_empty());
    let failed = told(last(ID, "failed", json!({"message": "The disk is full."})));
    assert_eq!(shown(&failed), Page::Failed("The disk is full."));
    let interrupted = told(last(ID, "interrupted", Value::Null));
    assert_eq!(shown(&interrupted), Page::Failed(STOPPED_SHORT));
    for unseen in [
        None,
        last("another", "succeeded", Value::Null),
        last(ID, "polished", Value::Null),
    ] {
        let run = told(unseen);
        assert_eq!(shown(&run), Page::Unseen);
        assert_eq!(title(&shown(&run)), UNSEEN);
        assert!(run.over());
    }
}

#[test]
fn a_run_followed_again_passes_over_what_it_said_before() {
    let mut run = run(20);
    run.process_ended(None);
    assert_eq!(
        run.last_answered(last(ID, "running", Value::Null)),
        Next::Follow {
            id: ID.into(),
            can_stop: Some(false)
        }
    );
    let mut lines = RUN.lines();
    for line in lines.by_ref().take(20) {
        assert!(!run.apply(decode_line(line.as_bytes())), "{line}");
    }
    assert_eq!(run.state.restarts, 0);
    for line in lines.by_ref().take(2) {
        assert!(run.apply(decode_line(line.as_bytes())), "{line}");
    }
    // Lost a second time while it still runs.
    assert_eq!(run.process_ended(None), Next::AskLast);
    assert_eq!(
        run.last_answered(last(ID, "running", Value::Null)),
        Next::Nothing
    );
    assert_eq!(shown(&run), Page::OutOfSight);
    assert!(!run.over());
    assert_eq!(
        run.look_again(),
        Next::Follow {
            id: ID.into(),
            can_stop: Some(false)
        }
    );
    for line in RUN.lines() {
        run.apply(decode_line(line.as_bytes()));
    }
    assert_eq!(shown(&run), Page::Updated);
}

/// A file of Subconscious's recorded updates.
fn recorded(name: &str) -> String {
    let path = format!(
        "{}/../../fixtures/ck-upgrade-run-v1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn reviewed(name: &str) -> Plan {
    Plan::Read {
        planned: read_plan(recorded(name).as_bytes()),
        note: None,
    }
}

/// The recorded run `name`, whole, with the exit status its last line names.
fn ran(name: &str) -> Run {
    let mut run = Run::started(DIGEST);
    let mut exit = None;
    for line in recorded(name).lines() {
        let said: Value = serde_json::from_str(line).unwrap();
        exit = said["exit_code"].as_i64().or(exit);
        let line = decode_line(line.as_bytes()).unwrap();
        let known = !matches!(line.event, crate::setup::Event::Unknown { .. });
        assert!(known, "{name}: {said}");
        run.apply(Ok(line));
    }
    let exit = exit.unwrap_or_else(|| panic!("{name} has no last line"));
    assert_eq!(run.process_ended(i32::try_from(exit).ok()), Next::Nothing);
    run
}

#[test]
fn each_recorded_update_ends_on_the_page_that_is_true_of_it() {
    let titles = |names: &[&str], title: &str| {
        for name in names {
            let run = ran(name);
            assert_eq!(super::title(&shown(&run)), title, "{name}");
        }
    };
    titles(
        &[
            "updated.jsonl",
            "updated-app-placed.jsonl",
            "updated-app-needs-newer-system.jsonl",
            "updated-one-needs-approval.jsonl",
            "locked-two-prompts.jsonl",
            "recovered-and-updated.jsonl",
            "finished-last-and-updated.jsonl",
            "second-start.jsonl",
            "put-back-and-updated.jsonl",
            "updated-one-not-running.jsonl",
            "updated-one-protected.jsonl",
            "updated-protection-on.jsonl",
        ],
        UPDATED,
    );
    titles(
        &[
            "partly-app-download-failed.jsonl",
            "locked-second-no.jsonl",
            "part-put-back.jsonl",
            "part-kept-data-updated.jsonl",
            "part-kept-unproved.jsonl",
            "partly-service-only.jsonl",
        ],
        PARTLY,
    );
    titles(
        &[
            "up-to-date.jsonl",
            "not-approved.jsonl",
            "needs-approval.jsonl",
            "protected-module.jsonl",
        ],
        NOTHING_CHANGED,
    );
    titles(
        &[
            "download-failed.jsonl",
            "cannot-verify.jsonl",
            "recovery-failed.jsonl",
            "busy.jsonl",
            "no-list-offline.jsonl",
            "interrupted.jsonl",
            "refused-bad-args.jsonl",
            "refused-ckni.jsonl",
            "refused-not-installed.jsonl",
            "refused-not-started.jsonl",
            "refused-run-not-found.jsonl",
            "failed-service-replacement.jsonl",
            "service-not-installed-by-setup.jsonl",
        ],
        FAILED,
    );
    titles(&["refused-macos-too-old.jsonl"], REVIEW);
    titles(
        &["stopped-download.jsonl", "stopped-question.jsonl"],
        STOPPED,
    );
}

#[test]
fn recorded_stop_and_service_outcomes_say_what_happened() {
    use crate::setup::upgrade::read_stop;

    for name in ["stopped-download.jsonl", "stopped-question.jsonl"] {
        let run = ran(name);
        assert_eq!(shown(&run), Page::Stopped, "{name}");
        assert!(STOPPED_NOTE.starts_with("Nothing was changed."));
        assert_eq!(buttons(&shown(&run), Some(&run), false)[0].act, Act::Close);
    }
    let failed = ran("failed-service-replacement.jsonl");
    assert_eq!(
        shown(&failed),
        Page::Failed(
            "The update failed, and every part still has its old version. Try again later."
        )
    );
    let partial = ran("partly-service-only.jsonl");
    assert_eq!(shown(&partial), Page::Partly);
    assert!(
        end_line(partial.end_rows()[0])
            .unwrap()
            .contains("service is updated")
    );
    let refused = ran("service-not-installed-by-setup.jsonl");
    assert_eq!(
        shown(&refused),
        Page::Failed(
            "CortexKit Setup didn't install this service, so ck can't update it. Starting the update again won't help."
        )
    );
    assert!(
        buttons(&shown(&refused), Some(&refused), false)
            .iter()
            .all(|button| button.act != Act::ReadPlan)
    );

    let mut running = Run::started(DIGEST);
    for line in recorded("stopped-download.jsonl").lines().take(3) {
        running.apply(decode_line(line.as_bytes()));
    }
    assert!(running.request_stop(ID));
    let late = read_stop(recorded("too_late.json").as_bytes(), ID);
    assert_eq!(running.stop_answered(ID, late), (true, Next::Nothing));
    assert_eq!(shown(&running), Page::Running);
    assert_eq!(running.stop_note(), Some(STOP_TOO_LATE));
    assert!(GOES_ON.contains("update goes on"));
    assert!(!running.may_stop(ID));

    let last = read_last(recorded("last-stopped.json").as_bytes()).unwrap();
    assert_eq!(running.process_ended(None), Next::AskLast);
    assert_eq!(running.last_answered(Some(last)), Next::Nothing);
    assert_eq!(shown(&running), Page::Stopped);
}

#[test]
fn update_needs_approval_is_not_a_failure_and_shows_the_parts_sentence() {
    let review = reviewed("review-needs-approval.json");
    assert!(matches!(page(&review, None), Page::Review { .. }));
    for name in ["needs-approval.jsonl", "updated-one-needs-approval.jsonl"] {
        let run = ran(name);
        let line = recorded(name)
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|line| line["type"] == "part" && line["reason"] == "needs_approval")
            .unwrap();
        let part = run
            .state
            .parts
            .iter()
            .find(|part| part.plan.component == line["component"].as_str().unwrap())
            .unwrap();
        assert_eq!(part.state, Some(PartState::Skipped));
        assert_eq!(end_line(part).as_deref(), line["text"].as_str());
        assert_ne!(title(&shown(&run)), FAILED);
    }
    assert_eq!(
        ran("needs-approval.jsonl").state.no_change,
        Some(NoChange::NeedsApproval)
    );
}

/// The run that first dealt with a cut-off update says what became of it
/// above the new plan; every other stale plan gets the app's own line.
#[test]
fn a_stale_plan_is_read_again_under_what_became_of_the_last_update() {
    assert_eq!(
        ran("plan-stale.jsonl").plan_again().as_deref(),
        Some(PLAN_CHANGED)
    );
    for name in ["plan-stale-finished.jsonl", "plan-stale-put-back.jsonl"] {
        let note = ran(name).plan_again().unwrap();
        assert!(
            note != PLAN_CHANGED && note.contains("last update"),
            "{name}: {note}"
        );
    }
    assert!(ran("backup-not-possible.jsonl").plan_again().is_some());
}

#[test]
fn a_cut_off_update_is_finished_by_its_own_digest_and_only_with_a_backup() {
    let plan = reviewed("review-recovery-needed.json");
    let shown = page(&plan, None);
    let Page::CutOff(last) = &shown else {
        panic!("{shown:?}");
    };
    assert_eq!(title(&shown), FINISH_LAST);
    assert_eq!(
        cut_off_lines(last, None)[1],
        "1 of its 4 parts is installed, and they stay."
    );
    let digest = last.digest.clone().unwrap();
    let main = buttons(&shown, None, true).pop().unwrap();
    assert_eq!(main.label, FINISH);
    assert_eq!(
        main.act,
        Act::Start {
            digest: digest.clone(),
            backup: true
        }
    );
    assert!(plan.may_start(&digest, true) && !plan.may_start(&digest, false));
    assert!(!plan.may_start(&"0".repeat(64), true));

    let unread = reviewed("review-recovery-needed-no-progress.json");
    let Page::CutOff(last) = page(&unread, None) else {
        panic!("no page for a cut-off update");
    };
    assert_eq!(
        cut_off_lines(last, None),
        std::slice::from_ref(&last.sentence)
    );
    // What the app saw it leave says more.
    let left = Row {
        title: Some(PARTLY.into()),
        detail: "Automations still has the old version.".into(),
        action: None,
    };
    assert_eq!(
        cut_off_lines(last, Some(&left)),
        std::slice::from_ref(&left.detail)
    );
    // Nothing here can finish these, so the page only says what helps.
    for name in [
        "review-recovery-needed-unknown-plan.json",
        "review-recovery-needed-setup.json",
    ] {
        let plan = reviewed(name);
        let shown = page(&plan, None);
        assert_eq!(title(&shown), REVIEW, "{name}");
        assert_eq!(
            buttons(&shown, None, true).pop().unwrap().act,
            Act::ReadPlan,
            "{name}"
        );
    }
}

#[test]
fn a_review_says_when_it_asks_twice_and_what_it_finishes_first() {
    let read = |name: &str| match reviewed(name) {
        Plan::Read {
            planned: Planned::Ready(plan),
            ..
        } => plan,
        other => panic!("{name}: {other:?}"),
    };
    let once = read("review.json");
    assert!(!review_lines(&once).contains(&ASKS_AGAIN.to_owned()));
    assert_eq!(once.note, None);
    let twice = read("review-asks-again.json");
    assert_eq!(review_lines(&twice).last().unwrap(), ASKS_AGAIN);
    // The button promises the check only where one comes.
    let label = |name: &str| {
        let plan = reviewed(name);
        buttons(&page(&plan, None), None, true).pop().unwrap().label
    };
    assert_eq!(label("review.json"), UPDATE);
    assert_eq!(label("review-asks-again.json"), VERIFY);
    assert!(
        read("review-finishes-last.json")
            .note
            .is_some_and(|note| note.contains("last update"))
    );
    assert_eq!(
        page(&reviewed("review-up-to-date.json"), None),
        Page::UpToDate
    );
    for name in [
        "review-offline.json",
        "review-refused.json",
        "review-busy.json",
    ] {
        let plan = reviewed(name);
        assert!(matches!(page(&plan, None), Page::CantPlan(_)), "{name}");
    }
}

const NEEDS_NEWER_SYSTEM_SENTENCE: &str = "Alfonso 0.2.0 needs a newer Linux than this one (glibc 2.38 or newer, this computer has 2.35), so the Alfonso you have stays installed.";

fn no_retry_or_restart(run: &Run, page: &Page<'_>) {
    assert!(
        buttons(page, Some(run), true)
            .iter()
            .all(|button| { button.label != TRY_AGAIN && button.act != Act::RestartAlfonso })
    );
}

#[test]
fn an_app_needing_a_newer_system_shows_the_services_sentence_and_only_close() {
    // Other parts updated; Alfonso's row says why it stayed and no restart or
    // Try again is offered.
    let updated = ran("updated-app-needs-newer-system.jsonl");
    assert_eq!(shown(&updated), Page::Updated);
    assert_eq!(title(&shown(&updated)), UPDATED);
    assert!(!updated.app_waits());
    no_retry_or_restart(&updated, &shown(&updated));
    assert_eq!(
        buttons(&shown(&updated), Some(&updated), true),
        vec![Button {
            label: CLOSE,
            act: Act::Close,
            main: false,
        }]
    );
    let app_row = updated
        .end_rows()
        .into_iter()
        .find(|part| part.plan.component == "alfonso-desktop")
        .expect("Alfonso's row is on the ended page");
    assert_eq!(app_row.state, Some(PartState::Skipped));
    assert_eq!(
        end_line(app_row).as_deref(),
        Some(NEEDS_NEWER_SYSTEM_SENTENCE)
    );

    // Nothing else to do: the run ends `nothing_changed` with `app_needs_newer_system`,
    // either with a `part` line or with a `notice` carrying the sentence.
    for carrier in ["part", "notice"] {
        let mut run = run(2);
        let line = match carrier {
            "part" => json!({"type": "part", "component": "alfonso-desktop",
                "state": "skipped", "reason": "app_needs_newer_system",
                "text": NEEDS_NEWER_SYSTEM_SENTENCE}),
            _ => json!({"type": "notice", "text": NEEDS_NEWER_SYSTEM_SENTENCE}),
        };
        say(&mut run, line);
        say(
            &mut run,
            json!({"type": "nothing_changed", "reason": "app_needs_newer_system"}),
        );
        say(
            &mut run,
            json!({"type": "end", "exit_code": 0, "upgrade": {"result": "nothing_changed", "app": null}}),
        );
        assert_eq!(
            shown(&run),
            Page::NothingChanged { up_to_date: false },
            "{carrier}"
        );
        assert_eq!(title(&shown(&run)), NOTHING_CHANGED);
        assert_eq!(
            unchanged_lines(&run),
            [NEEDS_NEWER_SYSTEM_SENTENCE],
            "{carrier}"
        );
        no_retry_or_restart(&run, &shown(&run));
        assert_eq!(buttons(&shown(&run), Some(&run), true).len(), 1);
    }

    // Its lines were lost and `ck --json upgrade --last` answered: the service's
    // sentence comes from `app_placement.error.message`.
    let mut lost = run(2);
    lost.process_ended(None);
    let answer = json!({
        "schema": "ck.upgrade.last/v1",
        "run": {
            "run_id": ID, "state": "succeeded", "result": "nothing_changed",
            "reason": "app_needs_newer_system", "plan_digest": DIGEST,
            "started_at_ms": 1, "finished_at_ms": 2, "error": null,
        },
        "app_placement": {
            "version": "0.2.0", "sha256": "ab", "state": "failed", "reason": null,
            "at_ms": 2,
            "error": {"code": "app_needs_newer_system", "message": NEEDS_NEWER_SYSTEM_SENTENCE, "needs_glibc": "2.38"},
        },
    });
    assert_eq!(
        lost.last_answered(read_last(answer.to_string().as_bytes())),
        Next::Nothing
    );
    assert_eq!(shown(&lost), Page::NothingChanged { up_to_date: false });
    assert_eq!(unchanged_lines(&lost), [NEEDS_NEWER_SYSTEM_SENTENCE]);
    no_retry_or_restart(&lost, &shown(&lost));

    // A run the person said no to, read back from `--last`, is not a failure.
    let last_text = fixture!("ck-upgrade-run-v1/last-not-approved.json")
        .replace("20261222T160000Z-4f9a", ID)
        .replace(
            "7d1f0c5e9a3b48c2be6f1a0d94e75c3862fb1d0ea7c94b53d8e2f60a1b7c9d34",
            DIGEST,
        );
    let mut declined = run(2);
    declined.process_ended(None);
    assert_eq!(
        declined.last_answered(read_last(last_text.as_bytes())),
        Next::Nothing
    );
    assert_eq!(shown(&declined), Page::NothingChanged { up_to_date: false });
}

/// An Alfonso that opens says of the newest run only that it ended badly, and
/// only for a day: not a good end, not one where the person said no, not one
/// that was cut off, which the check for updates tells.
#[test]
fn a_bad_end_from_before_alfonso_opened_is_told_for_a_day() {
    const ENDED: i64 = 1_797_955_200_000;
    let told = |text: &str, later: i64| {
        read_last(text.as_bytes()).and_then(|last| Run::ended_before(last, ENDED + later))
    };
    let partly = fixture!("ck-upgrade-run-v1/last-partly.json");
    let run = told(partly, 60_000).expect("a run that left parts as they were");
    let sentence = "The new version of Context and Memory Manager didn't work here, so Context and Memory Manager has its old version again. CortexKit is updated. Credential Vault and Alfonso still have the old version. Start the update again to finish it.";
    assert_eq!(shown(&run), Page::PartlyTold(sentence));
    assert_eq!(title(&shown(&run)), PARTLY);
    assert!(run.over() && unfinished(&run));
    let row = end_row(&run).unwrap();
    assert_eq!(
        (row.title.as_deref(), row.detail.as_str()),
        (Some(PARTLY), sentence)
    );
    assert!(told(partly, 24 * 60 * 60 * 1000 + 1).is_none());

    let failed = partly.replace(r#""result":"partly""#, r#""result":"failed""#);
    let run = told(&failed, 0).expect("a run that failed");
    assert_eq!(shown(&run), Page::Failed(sentence));
    assert!(!unfinished(&run));

    for quiet in [
        fixture!("ck-upgrade-run-v1/last-updated.json"),
        fixture!("ck-upgrade-run-v1/last-not-approved.json"),
        fixture!("ck-upgrade-run-v1/last-interrupted.json"),
        fixture!("ck-upgrade-run-v1/last-running.json"),
        fixture!("ck-upgrade-run-v1/last-none.json"),
    ] {
        assert!(told(quiet, 0).is_none(), "{quiet}");
    }
}

#[test]
fn stop_permission_and_a_pending_press_name_only_the_shown_run() {
    let mut run = run(6);
    let acts = |run: &Run| {
        buttons(&shown(run), Some(run), false)
            .into_iter()
            .map(|button| button.act)
            .collect::<Vec<_>>()
    };
    assert_eq!(acts(&run), [Act::Close]);
    say(
        &mut run,
        json!({"type":"notice","text":"Downloading.","can_stop":true}),
    );
    assert_eq!(acts(&run), [Act::Stop(ID.into()), Act::Close]);
    assert!(!run.request_stop("a-different-run"));
    assert!(run.request_stop(ID));
    assert!(!run.request_stop(ID));
    assert_eq!(acts(&run), [Act::Stopping, Act::Close]);
    say(&mut run, json!({"type":"progress","can_stop":false}));
    assert_eq!(acts(&run), [Act::Close]);
    assert_eq!(run.stop_note(), None);
    assert_eq!(
        run.stop_answered("a-different-run", None),
        (false, Next::Nothing)
    );
    assert_eq!(
        run.stop_answered(ID, Some(StopReply::TooLate)),
        (true, Next::Nothing)
    );
    assert_eq!(run.stop_note(), Some(STOP_TOO_LATE));
    assert!(!run.may_stop(ID));
}

#[test]
fn a_stopped_result_is_not_a_bad_end_even_if_the_record_state_is_failed() {
    let last = br#"{"schema":"ck.upgrade.last/v1","app_placement":null,"run":{"state":"failed","run_id":"20261222T160000Z-4f9a","result":"stopped","finished_at_ms":1797955200000,"error":{"code":"stopped","sentence":"The update was stopped. Nothing was changed."}}}"#;
    let last = read_last(last).unwrap();
    assert!(Run::ended_before(last.clone(), 1797955200001).is_none());

    let mut run = run(6);
    assert_eq!(run.process_ended(None), Next::AskLast);
    assert_eq!(run.last_answered(Some(last)), Next::Nothing);
    assert_eq!(shown(&run), Page::Stopped);
    assert!(run.over());
    assert_eq!(end_row(&run), None);
    assert!(!unfinished(&run));
    assert_eq!(run.outside_line(), None);
    assert_eq!(
        buttons(&shown(&run), Some(&run), false),
        buttons(
            &Page::NothingChanged { up_to_date: false },
            Some(&run),
            false
        ),
    );
}

#[test]
fn a_running_record_can_offer_stop_before_following_but_replay_cannot_restore_it() {
    let mut unavailable = Run::followed(ID, Some(false));
    let mut available = Run::followed(ID, Some(true));
    assert!(!unavailable.may_stop(ID));
    assert!(available.may_stop(ID));
    for run in [&mut unavailable, &mut available] {
        run.apply(decode_line(RUN.lines().next().unwrap().as_bytes()));
        say(
            run,
            json!({"type":"notice","text":"Downloading.","can_stop":true}),
        );
    }
    assert!(!unavailable.may_stop(ID));
    assert!(available.may_stop(ID));
    say(&mut available, json!({"type":"progress","can_stop":false}));
    assert!(!available.may_stop(ID));
}

const REVIEW_WAITS: &str = fixture!("ck-upgrade-run-v1/review-needs-approval.json");
const ONE_WAITED: &str = fixture!("ck-upgrade-run-v1/updated-one-needs-approval.jsonl");
const ALL_WAITED: &str = fixture!("ck-upgrade-run-v1/needs-approval.jsonl");

fn played(lines: &str) -> Run {
    let mut run = Run::started(DIGEST);
    for line in lines.lines() {
        run.apply(decode_line(line.as_bytes()));
    }
    run.process_ended(Some(0));
    run
}

fn names(parts: &[&PlanPart]) -> Vec<String> {
    parts.iter().map(|part| part.name.clone()).collect()
}

#[test]
fn a_part_that_waits_for_approval_stands_apart_and_the_others_update() {
    let Planned::Ready(preview) = read_plan(REVIEW_WAITS.as_bytes()) else {
        panic!("the recorded plan reads");
    };
    assert_eq!(
        names(&updated_parts(&preview)),
        ["CortexKit", "Credential Vault", "Alfonso"]
    );
    let plan = ready(*preview);
    let page = page(&plan, None);
    let [waits] = stays(&page, None) else {
        panic!("one part stays");
    };
    assert_eq!(waits.module_id, "magic-context");
    assert_eq!(waits.name, "Context and Memory Manager");
    assert!(
        waits
            .sentence
            .starts_with("Context and Memory Manager won't be updated.")
    );
    assert!(plan.may_start(DIGEST, false));
    // Nothing in the plan asks for the person.
    assert_eq!(buttons(&page, None, false).last().unwrap().label, UPDATE);
}

#[test]
fn a_plan_in_which_every_part_waits_starts_nothing() {
    let mut answer: Value = serde_json::from_str(REVIEW_WAITS).unwrap();
    let waiting = answer["plan"]["parts"][1].take();
    answer["plan"]["parts"] = json!([waiting]);
    let Planned::Ready(preview) = read_plan(answer.to_string().as_bytes()) else {
        panic!("the plan reads");
    };
    let plan = ready(*preview);
    let page = page(&plan, None);
    assert_eq!(title(&page), NOTHING_NOW);
    assert_eq!(stays(&page, None).len(), 1);
    assert!(!plan.may_start(DIGEST, false));
    let labels: Vec<_> = buttons(&page, None, false)
        .iter()
        .map(|button| button.label)
        .collect();
    assert_eq!(labels, [CLOSE]);
}

#[test]
fn the_end_page_names_the_part_that_stayed_once_and_as_no_failure() {
    let run = played(ONE_WAITED);
    let page = shown(&run);
    assert_eq!(page, Page::Updated);
    let [waits] = stays(&page, Some(&run)) else {
        panic!("one part stayed");
    };
    assert!(
        waits
            .sentence
            .starts_with("Context and Memory Manager wasn't updated.")
    );
    let rows: Vec<_> = run
        .end_rows()
        .iter()
        .map(|part| part.plan.name.clone())
        .collect();
    assert_eq!(rows, ["CortexKit", "Credential Vault", "Alfonso"]);

    let run = played(ALL_WAITED);
    let page = shown(&run);
    assert_eq!(page, Page::NothingChanged { up_to_date: false });
    assert_eq!(stays(&page, Some(&run)).len(), 1);
    assert!(unchanged_lines(&run).is_empty(), "said once, in its group");
}

#[test]
fn a_plan_without_such_a_part_reads_as_before() {
    let preview = preview(|_| {});
    assert!(preview.needs_approval.is_empty());
    assert_eq!(updated_parts(&preview).len(), preview.parts.len());
}

#[test]
fn a_review_in_place_says_chats_go_on() {
    let read_plan_of = |name: &str| match reviewed(name) {
        Plan::Read {
            planned: Planned::Ready(plan),
            ..
        } => plan,
        other => panic!("{name}: expected a review, got {other:?}"),
    };

    let in_place = read_plan_of("review-in-place.json");
    assert!(in_place.in_place);
    assert_eq!(
        review_lines(&in_place),
        ["156 MB to download. Chats go on while CortexKit restarts."]
    );
    let ready = ready(*in_place);
    assert!(ready.may_start(DIGEST, true));
    assert_eq!(
        buttons(&page(&ready, None), None, true)
            .last()
            .unwrap()
            .label,
        UPDATE
    );

    let usual = read_plan_of("review.json");
    assert!(!usual.in_place);
    assert!(review_lines(&usual).iter().any(|line| {
        line.contains("Your Fonsos pause for about a minute while CortexKit restarts.")
    }));
    assert!(
        review_lines(&usual)
            .iter()
            .all(|line| !line.contains("Chats go on while CortexKit restarts."))
    );

    // Explicit false reads as a usual restart too.
    let mut value: Value = serde_json::from_str(&recorded("review-in-place.json")).unwrap();
    value["plan"]["in_place"] = json!(false);
    let Planned::Ready(false_in_place) = read_plan(value.to_string().as_bytes()) else {
        panic!("plan with in_place false still reads");
    };
    assert!(!false_in_place.in_place);
    assert!(review_lines(&false_in_place).iter().any(|line| {
        line.contains("Your Fonsos pause for about a minute while CortexKit restarts.")
    }));
}

/// A leftover has its own row and isn't repeated among the quiet notes.
#[test]
fn what_an_update_left_to_do_has_its_own_row_on_a_good_end() {
    const SENTENCE: &str = "The extension for your own Chrome couldn't be checked or was changed by hand; run ck setup cerebellum.";
    const WORDS: &str =
        "The extension for your own Chrome couldn’t be checked or was changed by hand.";
    let lines = recorded("updated.jsonl");
    let (before, end) = lines.trim_end().rsplit_once('\n').unwrap();
    let mut end: Value = serde_json::from_str(end).unwrap();
    end["upgrade"]["still_to_do"] = json!([
        {"code": "chrome_extension", "module_id": "cerebellum",
         "name": "Browser and Computer Use", "sentence": SENTENCE,
         "fix": "setup", "part": "cerebellum"},
    ]);
    let run = played(&format!("{before}\n{end}"));
    assert_eq!(shown(&run), Page::Updated);
    let rows = end_leftovers(&run);
    assert_eq!(rows.len(), 1);
    assert_eq!(leftover_words(&rows[0]), WORDS);
    let buttons = buttons(&shown(&run), Some(&run), false);
    let main = return_button(&Page::Updated, &buttons).unwrap();
    assert_eq!(main.label, OPEN_SETUP);
    assert_eq!(main.act, Act::OpenSetup);

    let mut noticed = run;
    noticed.state.notices.push(SENTENCE.into());
    assert!(
        !end_notes(&noticed)
            .iter()
            .any(|note| note.contains("ck setup"))
    );
    assert!(!end_notes(&noticed).iter().any(|note| note == WORDS));
}

#[test]
fn a_module_not_running_after_the_update_is_named_once_on_a_good_end() {
    let run = ran("updated-one-not-running.jsonl");
    let page = shown(&run);
    assert_eq!(page, Page::Updated);
    assert_eq!(title(&page), UPDATED);
    // Its notice, its `not_running` sentence and the part's row say the same
    // thing: the row alone keeps it.
    assert_eq!(end_notes(&run), Vec::<String>::new());
    assert!(
        end_row(&run).is_none(),
        "a good end leaves no row on Updates"
    );

    let mc = run
        .end_rows()
        .into_iter()
        .find(|part| part.plan.component == "mc")
        .expect("mc is listed among the ended parts");
    assert_eq!(mc.state, Some(PartState::Done));
    assert_eq!(
        end_line(mc).as_deref(),
        Some("Updated; it isn't running, as before the update")
    );

    // A row that doesn't say it leaves the sentence to the notes.
    let mut silent = ran("updated-one-not-running.jsonl");
    for part in &mut silent.state.parts {
        part.text = Some("updated".into());
    }
    assert_eq!(
        end_notes(&silent),
        ["Context and Memory Manager still isn’t running, as before the update."]
    );

    // Runs without the new members keep only their notices.
    let plain = ran("updated.jsonl");
    assert_eq!(end_notes(&plain), plain.state.notices);
}

#[test]
fn cut_off_notices_stay_on_the_end_page() {
    for (name, notice) in [
        (
            "put-back-and-updated.jsonl",
            "The last update was cut off. The part at which it stopped has its old version again. The update goes on now.",
        ),
        (
            "finished-last-and-updated.jsonl",
            "The last update stopped halfway. Finishing it now; its undo copy is kept.",
        ),
    ] {
        let recorded = recorded(name);
        let through = recorded
            .lines()
            .take_while(|line| !line.contains(r#""type":"summary""#))
            .count();
        let mut running = Run::started(DIGEST);
        for line in recorded.lines().take(through) {
            running.apply(decode_line(line.as_bytes()));
        }
        assert_eq!(shown(&running), Page::Running, "{name}");
        assert_eq!(running.state.notices, [notice.to_owned()], "{name}");

        let ended = ran(name);
        assert_eq!(shown(&ended), Page::Updated, "{name}");
        assert_eq!(
            end_notes(&ended)
                .iter()
                .filter(|line| line.as_str() == notice)
                .count(),
            1,
            "{name}: stays once on the end page"
        );
    }
}

#[test]
fn settings_protection_turned_on_by_an_update_uses_setups_words_once() {
    use crate::panes::setup::PROTECTION_ON;

    let run = ran("updated-protection-on.jsonl");
    assert_eq!(shown(&run), Page::Updated);
    let notes = end_notes(&run);
    assert_eq!(notes.last().map(String::as_str), Some(PROTECTION_ON));
    assert_eq!(
        notes
            .iter()
            .filter(|line| line.as_str() == PROTECTION_ON)
            .count(),
        1
    );

    // Setup's own last page and this page draw from one function.
    assert_eq!(
        crate::panes::setup::protection_words(&crate::setup::Protection::On),
        PROTECTION_ON
    );
    let plain = ran("updated.jsonl");
    assert!(!end_notes(&plain).iter().any(|line| line == PROTECTION_ON));
}

#[test]
fn macos_too_old_in_update_shows_its_sentence_and_only_close() {
    const SENTENCE: &str = "CortexKit needs macOS 15 or newer. This Mac has macOS 14.7. Update macOS in System Settings, General, Software Update, then update CortexKit again.";
    let only_close = vec![Button {
        label: CLOSE,
        act: Act::Close,
        main: false,
    }];

    let plan = reviewed("review-macos-too-old.json");
    let plan_page = page(&plan, None);
    assert_eq!(plan_page, Page::MacosTooOld(SENTENCE));
    assert_eq!(title(&plan_page), REVIEW);
    assert_eq!(buttons(&plan_page, None, true), only_close);

    let run = ran("refused-macos-too-old.jsonl");
    let run_page = shown(&run);
    assert_eq!(run_page, Page::MacosTooOld(SENTENCE));
    assert_eq!(title(&run_page), REVIEW);
    assert_eq!(buttons(&run_page, Some(&run), true), only_close);
    assert!(
        run.plan_again().is_none(),
        "doesn't silently read a new plan"
    );
    assert!(end_row(&run).is_none());
}

#[test]
fn needs_approval_with_new_and_older_words_still_reads() {
    let review = reviewed("review-protected-module.json");
    let review_page = page(&review, None);
    assert!(matches!(&review_page, Page::Review { .. }));
    let plan = match &review {
        Plan::Read {
            planned: Planned::Ready(plan),
            ..
        } => plan.as_ref(),
        other => panic!("expected ready review, got {other:?}"),
    };
    assert_eq!(
        names(&updated_parts(plan)),
        ["CortexKit", "Credential Vault", "Alfonso"]
    );
    let stays_in_review = stays(&review_page, None);
    assert_eq!(stays_in_review.len(), 1);
    assert!(
        stays_in_review[0]
            .sentence
            .contains("Settings protection is on, and the new file isn't")
    );

    let one = ran("updated-one-protected.jsonl");
    let one_page = shown(&one);
    assert_eq!(one_page, Page::Updated);
    assert_eq!(stays(&one_page, Some(&one)).len(), 1);
    assert!(
        stays(&one_page, Some(&one))[0]
            .sentence
            .contains("Settings protection is on, and the new file isn't")
    );
    assert_eq!(
        one.end_rows()
            .into_iter()
            .map(|part| part.plan.name.clone())
            .collect::<Vec<_>>(),
        ["CortexKit", "Credential Vault", "Alfonso"]
    );

    let all = ran("protected-module.jsonl");
    let all_page = shown(&all);
    assert_eq!(all_page, Page::NothingChanged { up_to_date: false });
    assert_eq!(stays(&all_page, Some(&all)).len(), 1);
    assert!(unchanged_lines(&all).is_empty(), "said once in its group");

    // Older recordings called protection "settings approval" and carry other
    // `code` words; both still decode and show the entry's own `sentence`.
    for code in [
        "needs_approval",
        "needs_service_update",
        "withdrawn_version",
    ] {
        let mut value: Value = serde_json::from_str(REVIEW_WAITS).unwrap();
        let row = &mut value["plan"]["needs_approval"][0];
        row["code"] = json!(code);
        row["sentence"] = json!(
            "Context and Memory Manager won't be updated. Settings approval is on, and the new file isn't a CortexKit release this computer can check."
        );
        let Planned::Ready(plan) = read_plan(value.to_string().as_bytes()) else {
            panic!("{code}: older words read as a plan");
        };
        assert!(
            plan.needs_approval[0]
                .sentence
                .contains("Settings approval is on, and the new file isn't")
        );
    }

    let older_end =
        played(&ONE_WAITED.replace("Settings protection is on", "Settings approval is on"));
    let older_page = shown(&older_end);
    assert_eq!(older_page, Page::Updated);
    assert!(
        stays(&older_page, Some(&older_end))[0]
            .sentence
            .contains("Settings approval is on, and the new file isn't")
    );
}
