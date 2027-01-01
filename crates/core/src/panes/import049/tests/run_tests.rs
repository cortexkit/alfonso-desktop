//! The run's rows, from Prefrontal's recorded samples
//! (`fixtures/import-run-app-v1`). The samples import one chat into one
//! project; the pictures' runs with several projects and Alfonsos are made
//! from the recorded rows, each with its own id, project and name, so every
//! member, stop and step stays as Prefrontal sent it.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::super::run::{self, Button, Mark, RetryEdits, Supervisors};
use super::recorded;
use crate::wire::import_run::{Followed, Notice, RetryModel, RowState, Run, RunState, notice};

/// Row `at` of the run a recorded `import.status` reply holds.
fn status_row(file: &str, at: usize) -> Value {
    recorded(file)["replies"][0]["import"]["rows"][at].clone()
}

/// The row a recorded watch's frame `at` carries.
fn frame_row(at: usize) -> Value {
    let row = recorded("watch-row-changes.json")["replies"][at]["row"].clone();
    assert!(row.is_object(), "frame {at} carries a row");
    row
}

/// A recorded row as another row of the run: its own id and project, and
/// for a chat row its own name, tag, chat and role.
fn as_row(mut row: Value, id: &str, project: &str, chat: Option<(&str, &str)>) -> Value {
    row["rowId"] = json!(id);
    row["projectId"] = json!(project);
    if let Some((role, name)) = chat {
        row["role"] = json!(role);
        row["name"] = json!(name);
        row["tag"] = json!(name.to_uppercase());
        row["chat"]["session"] = json!(format!("ses-{name}"));
    }
    row
}

/// A recorded run with `rows` in place of its own.
fn run_of(file: &str, rows: Vec<Value>) -> Run {
    let mut run = recorded(file)["replies"][0]["import"].clone();
    run["rows"] = json!(rows);
    serde_json::from_value(run).unwrap()
}

/// The picture of the run going: rows listed by Prefrontal in another order
/// come out per project, knowledge first, then the head, then hires. Hook
/// stopped as the recorded `already_imported` row did, which Try again can't
/// help.
fn running() -> Run {
    let mut notes = as_row(
        status_row("status-running.json", 1),
        "r-notes",
        "pj-f",
        Some(("head", "Notes")),
    );
    notes["waitingOn"] = json!("r-kf");
    let mut sync = as_row(
        status_row("status-running.json", 1),
        "r-sync",
        "pj-f",
        Some(("hire", "Sync")),
    );
    sync["waitingOn"] = json!("r-notes");
    run_of(
        "status-running.json",
        vec![
            as_row(
                status_row("status-stopped.json", 1),
                "r-hook",
                "pj-b",
                Some(("hire", "Hook")),
            ),
            // The recorded frame of the head running its `history` step.
            as_row(frame_row(11), "r-ledger", "pj-b", Some(("head", "Ledger"))),
            as_row(status_row("status-done.json", 0), "r-kb", "pj-b", None),
            // The recorded frame of the head running its `install` step.
            as_row(frame_row(9), "r-load", "pj-b", Some(("hire", "Load"))),
            // The recorded frame of the knowledge running.
            as_row(frame_row(1), "r-kf", "pj-f", None),
            notes,
            sync,
        ],
    )
}

fn names() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("pj-b".into(), "billing-api".into()),
        ("pj-f".into(), "field-notes".into()),
    ])
}

static NOBODY: BTreeMap<String, String> = BTreeMap::new();

/// The rows of a recorded run, as the page shows them, after `change` to the
/// chat's row.
fn recorded_chat(sample: &str, change: impl FnOnce(&mut Value)) -> run::Line {
    let payload: Value = serde_json::from_str(sample).unwrap();
    let mut reply = payload["replies"][0].clone();
    change(&mut reply["import"]["rows"][1]);
    let reply = serde_json::to_vec(&json!({ "result": reply })).unwrap();
    let run = crate::wire::import_run::status_reply(Ok(reply)).unwrap();
    run::view(&run, &names(), nobody()).groups[0].lines[1].clone()
}

/// Converting a chat of OpenCode 1 can take minutes, so its row counts the
/// messages. Without counts, as while another chat is converted first, and for
/// counts of a form this app doesn't know, it says the step alone.
#[test]
fn a_chat_that_is_converted_counts_its_messages() {
    let counts = fixture!("import-run-app-v1/status-converting.json");
    let line = recorded_chat(counts, |_| {});
    assert_eq!(line.mark, Mark::Running);
    assert_eq!(
        line.says,
        "Preparing the chat \u{b7} 12,400 of 88,000 messages"
    );
    let waits = fixture!("import-run-app-v1/status-converting-waits.json");
    assert_eq!(recorded_chat(waits, |_| {}).says, "Preparing the chat");
    for (converting, says) in [
        (
            json!({"done_messages": 0, "all_messages": 1}),
            "Preparing the chat \u{b7} 0 of 1 message",
        ),
        (
            json!({"done_messages": 9, "all_messages": 8}),
            "Preparing the chat \u{b7} 8 of 8 messages",
        ),
        (
            json!({"done_messages": 0, "all_messages": 0}),
            "Preparing the chat",
        ),
        (json!({"done_messages": 7}), "Preparing the chat"),
        (json!("soon"), "Preparing the chat"),
    ] {
        let line = recorded_chat(counts, |row| row["converting"] = converting);
        assert_eq!(line.says, says);
    }
}

/// On a new computer the first chats wait until the persona's package is
/// installed. That is nothing the person has to answer, so the row runs on.
#[test]
fn a_chat_says_that_its_persona_is_installed_first() {
    let payload: Value =
        serde_json::from_str(fixture!("import-run-app-v1/status-installing-persona.json")).unwrap();
    let line = |installing: Option<Value>| {
        let mut reply = payload["replies"][0].clone();
        let row = reply["import"]["rows"][1].as_object_mut().unwrap();
        match installing {
            Some(value) => row.insert("installing".into(), value),
            None => row.remove("installing"),
        };
        let run = crate::wire::import_run::status_reply(Ok(serde_json::to_vec(
            &json!({ "result": reply }),
        )
        .unwrap()))
        .unwrap();
        let view = run::view(&run, &names(), nobody());
        let line = view.groups[0].lines[1].clone();
        assert_eq!((line.mark, line.button), (Mark::Running, None));
        line.says
    };
    let recorded = payload["replies"][0]["import"]["rows"][1]["installing"].clone();
    assert_eq!(recorded["package"], "@cortexkit/persona-swe-head");
    for installing in [recorded, json!({}), json!("@cortexkit/persona-swe-head")] {
        assert_eq!(line(Some(installing)), run::INSTALLING_PERSONA);
    }
    for over in [None, Some(Value::Null)] {
        assert_eq!(line(over), "Making the Fonso");
    }
}

#[test]
fn media_handoff_distinguishes_before_and_after_create() {
    let mut lines = Vec::new();
    for (record, again) in [
        (
            fixture!("import-run-app-v1/status-media-prepare-refused.json"),
            true,
        ),
        (
            fixture!("import-run-app-v1/status-media-install-refused.json"),
            false,
        ),
    ] {
        let payload: Value = serde_json::from_str(record).unwrap();
        let run = crate::wire::import_run::status_reply(Ok(serde_json::to_vec(
            &json!({"result":payload["replies"][0]}),
        )
        .unwrap()))
        .unwrap();
        assert_eq!(run.rows.len(), 2);
        let row = &run.rows[1];
        assert_eq!(row.agent_id.is_none(), again);
        assert_eq!(row.stopped.as_ref().unwrap().code, "unsupported");
        let view = run::view(&run, &names(), nobody());
        let line = &view.groups[0].lines[1];
        let failed = if again { 1 } else { 4 };
        let mut expected = [Mark::Pending; 9];
        expected[..failed].fill(Mark::Done);
        expected[failed] = Mark::Failed;
        assert_eq!(line.dots.as_deref(), Some(expected.as_slice()));
        assert_eq!(line.button, again.then_some(Button::TryAgain));
        assert_eq!(
            run::retry(&run.import_id, row, None, None, None, None).is_some(),
            again
        );
        lines.push(line.says.clone());
    }
    assert_eq!(
        lines,
        [
            "This chat has an attachment this version can’t import. No Fonso was created.",
            "This chat has an attachment this version can’t import. The Fonso was created and will stay.",
        ]
    );
}

#[test]
fn media_handoff_never_guesses_creation_or_retries_from_the_reason() {
    let mut sample: Value = serde_json::from_str(fixture!(
        "import-run-app-v1/status-media-install-refused.json"
    ))
    .unwrap();
    let row = &mut sample["replies"][0]["import"]["rows"][1];
    row.as_object_mut().unwrap().remove("agentId");
    row["stopped"]["retryable"] = json!(true);
    let view = |row: &Value| {
        let run =
            serde_json::from_value(json!({"importId":"trial","state":"stopped","rows":[row]}))
                .unwrap();
        run::view(&run, &names(), nobody())
    };
    let unknown = view(row);
    let line = &unknown.groups[0].lines[0];
    assert_eq!(
        line.says,
        "This chat has an attachment this version can’t import."
    );
    assert_eq!(line.button, Some(Button::TryAgain));
    for code in [json!("other"), json!({"unknown":1}), Value::Null] {
        row["stopped"]["detail"]["code"] = code;
        assert_eq!(view(row).groups[0].lines[0].says, "Couldn’t copy the chat.");
    }
}

/// A fleet that names no one.
fn no_one<'a>(_: &str) -> Option<&'a str> {
    None
}

/// No supervisor named by the fleet or seen before.
fn nobody<'a>() -> Supervisors<'a> {
    Supervisors {
        now: &no_one,
        seen: &NOBODY,
        installable: &|_| false,
        counts: false,
        model_name: &|_, model| model.model.clone(),
    }
}

#[test]
fn the_running_import_says_each_rows_step_in_words() {
    let view = run::view(&running(), &names(), nobody());
    assert_eq!(view.line, "Importing \u{b7} 1 of 7 done");
    assert!(!view.ended);
    let rows: Vec<Vec<(&str, &str)>> = view
        .groups
        .iter()
        .map(|group| {
            group
                .lines
                .iter()
                .map(|line| (line.name.as_str(), line.says.as_str()))
                .collect()
        })
        .collect();
    assert_eq!(view.groups[0].name, "billing-api");
    assert_eq!(
        rows,
        vec![
            vec![
                ("Knowledge", "Memories, notes, primers and commits are in"),
                ("Ledger", "Bringing its Legacy Magic Context history"),
                (
                    "Hook",
                    "Couldn’t check the chat: another Fonso already continues this chat."
                ),
                ("Load", "Copying the chat"),
            ],
            vec![
                ("Knowledge", "Bringing memories and notes"),
                ("Notes", "Waits for the project’s knowledge"),
                ("Sync", "Waits for Notes"),
            ],
        ]
    );
    let hook = &view.groups[0].lines[2];
    assert_eq!(hook.mark, Mark::Failed);
    assert_eq!(hook.dots.as_ref().unwrap().len(), 8);
    assert_eq!(hook.button, None, "Prefrontal says Try again can't help");
    assert_eq!(
        hook.dots.as_deref().unwrap()[..4],
        [Mark::Done, Mark::Done, Mark::Failed, Mark::Pending]
    );
    assert!(view.groups[0].lines[0].dots.is_none());
    assert_eq!(run::return_does(hook), None);
}

/// A name already in use asks for another in its row; a workspace that
/// can't be found says so with no Try again; a step this app doesn't know
/// shows its own name; a stop code it doesn't know names only the step.
#[test]
fn a_name_in_use_asks_for_another_and_unknown_words_show_as_they_are() {
    let taken = as_row(
        status_row("status-name-conflict.json", 1),
        "r-taken",
        "pj-ada",
        None,
    );
    let unresolved = as_row(
        status_row("status-unresolved-workspace.json", 1),
        "r-unresolved",
        "pj-ada",
        Some(("hire", "Bo")),
    );
    let mut odd = as_row(frame_row(4), "r-odd", "pj-ada", Some(("hire", "Odd")));
    odd["step"] = json!("warm_up");
    odd["steps"] = json!([]);
    let mut lost = as_row(
        status_row("status-stopped.json", 1),
        "r-lost",
        "pj-ada",
        Some(("hire", "Lost")),
    );
    lost["stopped"]["code"] = json!("runner_gone");
    lost["stopped"]["message"] = Value::Null;
    let run = run_of(
        "status-name-conflict.json",
        vec![taken, unresolved, odd, lost],
    );
    let view = run::view(&run, &BTreeMap::new(), nobody());
    assert_eq!(view.groups[0].name, "A project");
    let [taken, unresolved, odd, lost] = &view.groups[0].lines[..] else {
        panic!("four rows")
    };
    assert_eq!(taken.says, "Another Fonso is already called Taken.");
    assert_eq!(
        taken.retry_edits,
        RetryEdits {
            name: true,
            tag: true,
            model: false,
        }
    );
    assert_eq!(taken.button, Some(Button::TryAgain));
    assert_eq!(
        unresolved.says,
        "Couldn’t make the Fonso: its project’s workspace couldn’t be found."
    );
    assert_eq!(unresolved.retry_edits, RetryEdits::default());
    assert_eq!(
        unresolved.button, None,
        "Prefrontal says Try again can't help"
    );
    assert_eq!(odd.says, "warm_up");
    assert_eq!(lost.says, "Couldn’t check the chat.");
    assert_eq!(lost.why.as_deref(), Some(run::NO_REASON));
    assert_eq!(lost.button, None, "Prefrontal says Try again can't help");
}

#[test]
fn a_history_mismatch_keeps_the_fonso_and_follows_the_latest_retry_decision() {
    let file = "status-history-stopped.json";
    for again in [false, true] {
        let mut row = status_row(file, 1);
        row["stopped"] = json!({
            "code": "list_mismatch", "retryable": again,
            "message": "The import stopped (list_mismatch) after this chat's Fonso was created."
        });
        let run = run_of(file, vec![status_row(file, 0), row]);
        let view = run::view(&run, &names(), nobody());
        let lines = &view.groups[0].lines;
        assert!(lines[0].knowledge && lines[0].why.is_none());
        let line = lines.iter().find(|line| line.chat.is_some()).unwrap();
        assert_eq!(line.agent.as_deref(), Some("agent_imported"));
        let why = line.why.as_deref().expect("the stopped chat has a reason");
        assert!(why.contains("summaries don’t match"));
        assert!(why.contains("original chat is unchanged. The Fonso stays."));
        assert_eq!(why.contains("Try again"), again);
        assert_eq!(why.contains("can’t resume"), !again);
        assert_eq!(line.button == Some(run::Button::TryAgain), again);
        assert!(!why.contains("list_mismatch"));
    }
}

/// A stop that this app has no words for says Prefrontal's own under the row,
/// unless they only name the code.
#[test]
fn a_stop_without_words_of_the_app_says_the_services_own() {
    let line = |file: &str, code: Option<(&str, Value)>| {
        let mut row = status_row(file, 1);
        if let Some((code, message)) = code {
            row["stopped"]["code"] = json!(code);
            row["stopped"]["message"] = message;
            row["stopped"]["detail"] = Value::Null;
        }
        let run = run_of(file, vec![row]);
        run::view(&run, &names(), nobody()).groups[0].lines[0].clone()
    };
    let history = line("status-history-stopped.json", None);
    assert_eq!(
        (history.says.as_str(), history.why.as_deref()),
        (
            "Couldn’t bring its Legacy Magic Context history.",
            Some(
                "The import stopped while copying this chat's summaries. The Fonso stays, and Try again continues from this step without creating another Fonso. If it stops here once more, try again after the next update of CortexKit."
            )
        )
    );
    let persona = "This Fonso's persona isn't ready yet. Try again in a minute.";
    let fresh = "status-stopped.json";
    for (code, message, why) in [
        ("persona_not_ready", json!(persona), persona),
        (
            "brand_new",
            json!("The disk (A:) is full."),
            "The disk (A:) is full.",
        ),
        (
            "persona_not_ready",
            json!("This chat's import stopped (persona_not_ready)."),
            run::NO_REASON,
        ),
        (
            "unproven_version",
            json!("OpenCode 2 can't prove which version wrote this chat."),
            "OpenCode 2 can't prove which version wrote this chat.",
        ),
        ("gone", json!("It stopped (gone)."), run::NO_REASON),
        (
            "gone",
            json!("It stopped (some_other_code)."),
            run::NO_REASON,
        ),
        ("gone", json!(" "), run::NO_REASON),
        ("gone", Value::Null, run::NO_REASON),
    ] {
        let shown = line(fresh, Some((code, message)));
        assert_eq!(shown.says, "Couldn’t check the chat.");
        assert_eq!(shown.why.as_deref(), Some(why));
        assert!(!format!("{shown:?}").contains(code) || code == "gone");
    }
    assert_eq!(
        run::NO_REASON,
        "Alfonso couldn’t explain why the import stopped. See the Alfonso log for details."
    );
    // A chat whose folder is gone went into another one.
    let message = "This chat's import stopped (session_moving).";
    let shown = line(fresh, Some(("session_moving", json!(message))));
    assert_eq!(
        shown.says,
        "Couldn’t check the chat: the program it runs in still looks for its old folder."
    );
    assert_eq!(shown.why, None);
    // Those with the app's own words keep them, and only them.
    for file in [
        "status-stopped.json",
        "status-name-conflict.json",
        "status-invalid-name.json",
        "status-invalid-tag.json",
        "status-unresolved-workspace.json",
        "status-media-prepare-refused.json",
    ] {
        assert_eq!(line(file, None).why, None, "{file}");
    }
}

#[test]
fn a_retryable_chat_stop_without_a_usable_reason_says_to_try_again() {
    let file = "status-stopped.json";
    for (retryable, expected) in [
        (
            json!(true),
            "This chat was cut off on its way here. Try again.",
        ),
        (json!(false), run::NO_REASON),
        (Value::Null, run::NO_REASON),
    ] {
        let mut row = status_row(file, 1);
        row["stopped"] = json!({
            "code": "claim_unavailable",
            "message": "This chat's import stopped (claim_unavailable).",
            "retryable": retryable,
        });
        let run = run_of(file, vec![row]);
        let view = run::view(&run, &names(), nobody());
        assert_eq!(view.groups[0].lines[0].why.as_deref(), Some(expected));
    }
}

#[test]
fn retry_only_sends_replacements_allowed_by_the_current_stop() {
    for (sample, name, tag, says) in [
        (
            "status-name-conflict.json",
            true,
            true,
            "Another Fonso is already called Taken.",
        ),
        (
            "status-invalid-name.json",
            true,
            true,
            "This name isn’t allowed.",
        ),
        (
            "status-invalid-tag.json",
            false,
            true,
            "This tag isn’t allowed.",
        ),
        (
            "status-stopped.json",
            false,
            false,
            "Couldn’t check the chat: another Fonso already continues this chat.",
        ),
    ] {
        let run = run_of(sample, vec![status_row(sample, 1)]);
        let row = &run.rows[0];
        let view = run::view(&run, &names(), nobody());
        let line = &view.groups[0].lines[0];
        assert_eq!(line.says, says, "{sample}");
        let retry = run::retry(
            &run.import_id,
            row,
            Some(" New Name "),
            Some(" New Tag "),
            None,
            None,
        );
        if !tag {
            assert!(retry.is_none(), "{sample} is not retryable");
            assert_eq!(line.button, None, "{sample}");
        } else {
            let (operation, request) = retry.expect("the create stop can be retried");
            let mut params =
                json!({"importId": run.import_id, "rowId": row.row_id, "tag": "New Tag"});
            if name {
                params["name"] = json!("New Name");
            }
            assert_eq!(
                request.params(),
                &params,
                "{sample}: only permitted replacements go on the wire"
            );
            assert_eq!(operation, request.operation());
            assert_eq!(line.button, Some(Button::TryAgain), "{sample}");
        }
        assert_eq!(
            line.retry_edits,
            RetryEdits {
                name,
                tag,
                model: false
            },
            "{sample}"
        );
    }

    let mut row: crate::wire::import_run::Row =
        serde_json::from_value(status_row("status-stopped.json", 1)).unwrap();
    let stop = row.stopped.as_mut().unwrap();
    stop.code = "copy_failed".into();
    stop.retryable = Some(true);
    let ids = json!({"importId": "run", "rowId": row.row_id});
    let (_, request) =
        run::retry("run", &row, Some("New Name"), Some("New Tag"), None, None).unwrap();
    assert_eq!(
        request.params(),
        &ids,
        "an install stop accepts neither edit"
    );

    let row: crate::wire::import_run::Row =
        serde_json::from_value(status_row("status-name-conflict.json", 1)).unwrap();
    for (name, tag) in [
        (row.name.clone().unwrap(), row.tag.clone().unwrap()),
        (" ".into(), " ".into()),
        ("x".repeat(25), "é".repeat(129)),
    ] {
        let (_, request) = run::retry("run", &row, Some(&name), Some(&tag), None, None).unwrap();
        assert_eq!(
            request.params(),
            &ids,
            "unchanged or invalid edits are omitted"
        );
    }
}

/// At the end each ready Alfonso has Open, the rows say their chat goes on
/// here, and the line counts the Alfonsos ready, the rows to try again and
/// the rows Try again can't help.
#[test]
fn the_end_counts_what_is_ready_and_what_needs_try_again() {
    let mut going = running();
    // Load stopped as the recorded row whose name was taken, which Try
    // again with another name can help.
    let load = going
        .rows
        .iter_mut()
        .find(|row| row.row_id == "r-load")
        .unwrap();
    let taken: crate::wire::import_run::Row =
        serde_json::from_value(status_row("status-name-conflict.json", 1)).unwrap();
    load.state = RowState::Failed;
    load.steps = taken.steps;
    load.stopped = taken.stopped;
    assert_eq!(
        run::foot_return(&run::view(&going, &names(), nobody())),
        Some("Try again")
    );
    let mut ended = going.clone();
    ended.state = RunState::Stopped;
    for row in &mut ended.rows {
        if row.state != RowState::Failed {
            row.state = RowState::Done;
            row.agent_id = Some(format!("agent-{}", row.row_id));
        }
    }
    let view = run::view(&ended, &names(), nobody());
    assert!(view.ended);
    assert_eq!(view.progress, None);
    assert_eq!(run::foot_return(&view), Some("Open"));
    assert_eq!(
        view.line,
        "3 of 5 Fonsos are ready \u{b7} 1 needs Try again \u{b7} 1 couldn’t come"
    );
    let ledger = &view.groups[0].lines[1];
    assert_eq!(ledger.says, run::READY_ENDED);
    assert_eq!(ledger.button, Some(Button::Open("agent-r-ledger".into())));
    assert_eq!(run::return_does(ledger), Some("Open"));
    // With only a row Try again can't help, the line asks for no Try again.
    let mut lost = ended.clone();
    lost.rows.retain(|row| row.row_id != "r-load");
    assert_eq!(
        run::view(&lost, &names(), nobody()).line,
        "3 of 4 Fonsos are ready \u{b7} 1 couldn’t come"
    );
    for row in &mut ended.rows {
        row.state = RowState::Done;
    }
    ended.state = RunState::Done;
    assert_eq!(
        run::view(&ended, &names(), nobody()).line,
        "All 5 Fonsos are ready"
    );
    // While the run goes on, a ready row says only that.
    ended.state = RunState::Running;
    assert_eq!(
        run::view(&ended, &names(), nobody()).groups[0].lines[1].says,
        run::READY
    );
}

#[test]
fn every_step_has_its_words() {
    // The current service checks and prepares the chat before creating a Fonso.
    let recorded: Vec<String> = status_row("status-running.json", 1)["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        recorded,
        [
            "check",
            "prepare",
            "create",
            "scope",
            "install",
            "code_history",
            "history",
            "first_view",
            "adopt"
        ]
    );
    let words: Vec<_> = std::iter::once("knowledge")
        .chain(recorded.iter().map(String::as_str))
        .map(|step| run::step_words(step).0)
        .collect();
    assert_eq!(
        words,
        vec![
            "Bringing memories and notes",
            "Checking the chat",
            "Preparing the chat",
            "Making the Fonso",
            "Getting its folder ready",
            "Copying the chat",
            "Copying its undo history",
            "Bringing its Legacy Magic Context history",
            "Preparing its first view",
            "Starting it",
        ]
    );
}

/// A recorded `import.status` reply holding `rows`, read as the app reads
/// it live: wrapped in `{"result": …}`, through the wire's reader.
fn read_status(file: &str, rows: Vec<Value>) -> Run {
    let mut reply = recorded(file)["replies"][0].clone();
    reply["import"]["rows"] = json!(rows);
    let bytes = json!({"result": reply}).to_string().into_bytes();
    crate::wire::import_run::status_reply(Ok(bytes)).expect("a run")
}

/// The recorded watch frame `at`, carrying `row` in place of its own, read
/// through the wire's reader as the stream carries it.
fn frame_with(at: usize, row: Value) -> Notice {
    let mut frame = recorded("watch-row-changes.json")["replies"][at].clone();
    assert_eq!(frame["kind"], "row", "frame {at} carries a row");
    frame["row"] = row;
    notice(frame.to_string().as_bytes()).expect("a frame")
}

/// A recorded chat row as an Alfonso of the run: its own id, project, role
/// and name, the Alfonso it made, and the supervisor the run names, if any.
fn alfonso(
    row: Value,
    id: &str,
    project: &str,
    (role, name): (&str, &str),
    supervisor: Option<&str>,
) -> Value {
    let mut row = as_row(row, id, project, Some((role, name)));
    if !row["agentId"].is_null() {
        row["agentId"] = json!(format!("agent-{id}"));
    }
    if let Some(supervisor) = supervisor {
        row["supervisorAgentId"] = json!(supervisor);
    }
    row
}

/// Each line's name and role, project by project.
fn roles(view: &run::View) -> Vec<Vec<(String, Option<String>)>> {
    view.groups
        .iter()
        .map(|group| {
            group
                .lines
                .iter()
                .map(|line| (line.name.clone(), line.role.clone()))
                .collect()
        })
        .collect()
}

fn role(name: &str, role: Option<&str>) -> (String, Option<String>) {
    (name.to_owned(), role.map(str::to_owned))
}

/// billing-api already has a head, which Prefrontal names by id on each
/// hire; field-notes gets its head from this import. The Alfonsos come from
/// the recorded rows, read through the wire's reader.
fn under_a_head() -> Run {
    read_status(
        "status-running.json",
        vec![
            as_row(status_row("status-done.json", 0), "r-kb", "pj-b", None),
            alfonso(
                frame_row(11),
                "r-ledger",
                "pj-b",
                ("hire", "Ledger"),
                Some("agent_ada"),
            ),
            alfonso(
                status_row("status-done.json", 1),
                "r-hook",
                "pj-b",
                ("hire", "Hook"),
                Some("agent_ada"),
            ),
            alfonso(
                frame_row(9),
                "r-load",
                "pj-b",
                ("hire", "Load"),
                Some("agent_unknown"),
            ),
            as_row(frame_row(1), "r-kf", "pj-f", None),
            alfonso(
                status_row("status-running.json", 1),
                "r-notes",
                "pj-f",
                ("head", "Notes"),
                None,
            ),
            alfonso(
                status_row("status-running.json", 1),
                "r-sync",
                "pj-f",
                ("hire", "Sync"),
                None,
            ),
        ],
    )
}

/// Under each name stands the role the run reports: a supervisor named by
/// id is looked up by that id alone, and \"Hire\" stands where its name
/// can't be found; a hire the run names no supervisor for reports to its
/// project's head row. When the run names another supervisor, or turns a
/// planned head into a hire, the rows follow it.
#[test]
fn each_alfonso_shows_its_role_as_the_run_reports_it() {
    let fleet = BTreeMap::from([
        ("agent_ada".to_owned(), "Ada".to_owned()),
        ("agent_bea".to_owned(), "Bea".to_owned()),
    ]);
    let lookup = |id: &str| fleet.get(id).map(String::as_str);
    let by_id = Supervisors {
        now: &lookup,
        ..nobody()
    };
    let mut followed = Followed::default();
    followed.take(under_a_head());
    let view = |followed: &Followed, by_id: Supervisors| {
        run::view(followed.run.as_ref().unwrap(), &names(), by_id)
    };
    assert_eq!(
        roles(&view(&followed, by_id)),
        vec![
            vec![
                role("Knowledge", None),
                role("Ledger", Some("Reports to Ada")),
                role("Hook", Some("Reports to Ada")),
                role("Load", Some("Hire")),
            ],
            vec![
                role("Knowledge", None),
                role("Notes", Some("Head")),
                role("Sync", Some("Reports to Notes")),
            ],
        ]
    );
    assert_eq!(
        view(&followed, nobody()).groups[0].lines[1].role.as_deref(),
        Some("Hire"),
        "no name is guessed while the fleet doesn't hold the id"
    );

    // Another head took Ada's place, and the watch says so.
    let ledger = alfonso(
        frame_row(12),
        "r-ledger",
        "pj-b",
        ("hire", "Ledger"),
        Some("agent_bea"),
    );
    assert!(followed.apply(frame_with(12, ledger)));
    let changed = view(&followed, by_id);
    let lines = &changed.groups[0].lines;
    assert_eq!(lines[1].role.as_deref(), Some("Reports to Bea"));
    assert_eq!(lines[1].says, "Preparing its first view");

    // A head appeared before field-notes' planned head was made: Notes
    // becomes a hire under it, and Sync, which the run names no supervisor
    // for, has no head row left to report to.
    let notes = alfonso(
        frame_row(4),
        "r-notes",
        "pj-f",
        ("hire", "Notes"),
        Some("agent_cy"),
    );
    assert!(followed.apply(frame_with(4, notes)));
    let field = |by_id: Supervisors| roles(&view(&followed, by_id)).into_iter().nth(1).unwrap();
    assert_eq!(
        field(by_id),
        vec![
            role("Knowledge", None),
            role("Notes", Some("Hire")),
            role("Sync", Some("Hire")),
        ]
    );
    let with_cy = BTreeMap::from([("agent_cy".to_owned(), "Cy".to_owned())]);
    let cy = |id: &str| with_cy.get(id).map(String::as_str);
    assert_eq!(
        field(Supervisors {
            now: &cy,
            ..nobody()
        })[1],
        role("Notes", Some("Reports to Cy"))
    );
}

/// A hire whose supervisor was retired before it was made stops for good,
/// whatever its stop says of retrying: no Try again, and the end counts it
/// as one that couldn't come. It names the supervisor by the last name the
/// import saw for that id, or says only that the project head was retired.
#[test]
fn a_hire_whose_supervisor_was_retired_stops_for_good() {
    for retryable in [json!(true), json!(false), Value::Null] {
        let mut gone = alfonso(
            status_row("status-stopped.json", 1),
            "r-load",
            "pj-b",
            ("hire", "Load"),
            Some("agent_ada"),
        );
        gone["stopped"]["code"] = json!("import_supervisor_gone");
        gone["stopped"]["retryable"] = retryable.clone();
        let mut orphan = alfonso(
            status_row("status-stopped.json", 1),
            "r-sync",
            "pj-f",
            ("hire", "Sync"),
            None,
        );
        orphan["stopped"] = gone["stopped"].clone();
        let run = read_status(
            "status-stopped.json",
            vec![
                alfonso(
                    status_row("status-done.json", 1),
                    "r-ledger",
                    "pj-b",
                    ("hire", "Ledger"),
                    Some("agent_ada"),
                ),
                gone,
                alfonso(
                    status_row("status-done.json", 1),
                    "r-notes",
                    "pj-f",
                    ("head", "Notes"),
                    None,
                ),
                orphan,
            ],
        );
        let seen = BTreeMap::from([("agent_ada".to_owned(), "Ada".to_owned())]);
        let view = run::view(
            &run,
            &names(),
            Supervisors {
                seen: &seen,
                ..nobody()
            },
        );
        let [ledger, load] = &view.groups[0].lines[..] else {
            panic!("two rows")
        };
        assert_eq!(load.says, "Ada was retired. Import this chat again.");
        assert_eq!(load.role, None, "{retryable}");
        assert_eq!(load.mark, Mark::Failed);
        assert_eq!(load.button, None, "{retryable}: no Try again");
        assert_eq!(load.retry_edits, RetryEdits::default());
        assert_eq!(run::return_does(load), None);
        assert!(
            run::retry(
                &run.import_id,
                &run.rows[1],
                Some("Other"),
                Some("OTHER"),
                None,
                None
            )
            .is_none(),
            "{retryable}: no retry is sent"
        );
        assert_eq!(ledger.role.as_deref(), Some("Hire"));
        assert_eq!(
            view.groups[1].lines[1].says,
            "Notes was retired. Import this chat again."
        );
        assert_eq!(view.line, "2 of 4 Fonsos are ready \u{b7} 2 couldn’t come");
        assert_eq!(run::foot_return(&view), Some("Open"));

        let unknown = run::view(&run, &names(), nobody());
        assert_eq!(unknown.groups[0].lines[1].says, run::HEAD_GONE);
    }
}

#[test]
fn import_retry_model_row_explains_the_model_or_uses_the_service_sentence() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/import-run-app-v1/status-model-not-usable.json"
    ))
    .unwrap();
    let mut raw = sample["replies"][0]["import"].clone();
    let view = |raw: &Value, by: Supervisors| {
        let run: Run = serde_json::from_value(raw.clone()).unwrap();
        run::view(&run, &names(), by).groups[0].lines[1].clone()
    };
    let by = Supervisors {
        model_name: &|harness, model| {
            assert_eq!(harness, "pi");
            assert_eq!(model.model, "claude");
            "Claude (listed)".into()
        },
        ..nobody()
    };
    let line = view(&raw, by);
    assert_eq!(line.says, "Couldn’t start it.");
    assert_eq!(
        line.why.as_deref(),
        Some("Pi can’t use Claude (listed) with effort Fast.")
    );
    assert_eq!(
        view(&raw, nobody()).why.as_deref(),
        Some("Pi can’t use claude with effort Fast.")
    );
    assert!(line.retry_edits.model);
    let run: Run = serde_json::from_value(raw.clone()).unwrap();
    let row = &run.rows[1];
    let original = row
        .stopped
        .as_ref()
        .unwrap()
        .detail
        .as_ref()
        .unwrap()
        .model
        .as_ref()
        .unwrap();
    let (_, unchanged) = run::retry(
        &run.import_id,
        row,
        None,
        None,
        Some(original),
        Some(original),
    )
    .unwrap();
    assert_eq!(
        unchanged.params(),
        &json!({"importId":run.import_id,"rowId":row.row_id})
    );
    let accepted: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/import-run-app-v1/retry-model-accepted.json"
    ))
    .unwrap();
    let changed = serde_json::from_value(accepted["request"]["params"]["model"].clone()).unwrap();
    let (_, changed) = run::retry(
        &run.import_id,
        row,
        None,
        None,
        Some(original),
        Some(&changed),
    )
    .unwrap();
    let refused: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/import-run-app-v1/retry-model-not-allowed.json"
    ))
    .unwrap();
    let failure = crate::wire::import_run::retry_reply(Err(subc_client_rs::CallError::Module(
        serde_json::from_value(refused["replies"][0].clone()).unwrap(),
    )))
    .unwrap_err();
    assert_eq!(
        run::retry_words(&failure),
        "Another model can only be chosen when the chat’s program didn’t start."
    );
    assert_eq!(changed.params(), &accepted["request"]["params"]);
    raw["rows"][1]["stopped"]["detail"]
        .as_object_mut()
        .unwrap()
        .remove("model");
    let line = view(&raw, by);
    assert!(line.retry_edits.model);
    assert_eq!(
        line.why.as_deref(),
        Some("The chat’s program can’t use the chat’s model here.")
    );

    raw["rows"][1]["stopped"]
        .as_object_mut()
        .unwrap()
        .remove("retryWith");
    let older = view(&raw, nobody());
    assert_eq!(older.retry_edits, RetryEdits::default());
    assert_eq!(older.says, "Couldn’t start it.");
    assert_eq!(older.button, Some(Button::TryAgain));
    let run: Run = serde_json::from_value(raw).unwrap();
    let picked = RetryModel {
        provider: "openai".into(),
        model: "gpt-5".into(),
        variant: None,
    };
    let (_, request) = run::retry(
        &run.import_id,
        &run.rows[1],
        None,
        None,
        None,
        Some(&picked),
    )
    .unwrap();
    assert_eq!(
        request.params(),
        &json!({"importId":run.import_id,"rowId":run.rows[1].row_id})
    );
}

/// The last name seen for each supervisor a run names: the fleet's while
/// it holds the id, kept once it doesn't.
#[test]
fn the_import_keeps_the_last_name_seen_for_each_supervisor() {
    let run = under_a_head();
    let mut seen = BTreeMap::new();
    let ada = |id: &str| (id == "agent_ada").then_some("Ada");
    assert!(run::remember(&mut seen, &run, ada));
    assert_eq!(
        seen,
        BTreeMap::from([("agent_ada".to_owned(), "Ada".to_owned())])
    );
    assert!(!run::remember(&mut seen, &run, ada), "nothing new");
    assert!(
        !run::remember(&mut seen, &run, |_| None),
        "a name the fleet dropped is kept"
    );
    assert_eq!(seen["agent_ada"], "Ada");
    assert!(run::remember(&mut seen, &run, |_| Some("Ada Lovelace")));
    assert_eq!(seen["agent_ada"], "Ada Lovelace");
    assert_eq!(seen["agent_unknown"], "Ada Lovelace");
}

const PERSONA_PACKAGE: &str = "@cortexkit/persona-swe-head";
const PERSONA_MESSAGE: &str =
    "The publisher of this persona has to be trusted before it can be installed.";

/// A run of one project's finished knowledge and its failed chat, whose stop
/// is `stop`.
fn persona_run(stop: Value) -> Run {
    let mut chat = status_row("status-name-conflict.json", 1);
    chat["stopped"] = stop;
    run_of(
        "status-name-conflict.json",
        vec![status_row("status-name-conflict.json", 0), chat],
    )
}

fn persona_stop(reason: Value, package: Option<Value>, retryable: Option<bool>) -> Value {
    let mut detail = json!({"reason": reason});
    if let Some(package) = package {
        detail["package"] = package;
    }
    let mut stop = json!({
        "code": "persona_install_failed",
        "message": PERSONA_MESSAGE,
        "detail": detail,
    });
    if let Some(retryable) = retryable {
        stop["retryable"] = json!(retryable);
    }
    stop
}

/// A row whose persona's package couldn't install, for a reason the Catalog
/// resolves and with a package named, offers "Open the Catalog" beside Try
/// again, and Return still means Try again, as the footer says. A publisher
/// that isn't trusted has a sentence of the app's; the others keep the
/// service's own.
#[test]
fn a_persona_install_stop_offers_the_catalog_beside_try_again() {
    for reason in [
        "publisher_trust_required",
        "publisher_not_trusted",
        "hire_catalog_pick_required",
        "pick_invalid",
        "review_too_large",
    ] {
        for retryable in [None, Some(true)] {
            let run = persona_run(persona_stop(
                json!(reason),
                Some(json!(PERSONA_PACKAGE)),
                retryable,
            ));
            let view = run::view(&run, &names(), nobody());
            let line = &view.groups[0].lines[1];
            assert_eq!(line.mark, Mark::Failed, "{reason}");
            assert_eq!(
                line.catalog_package.as_deref(),
                Some(PERSONA_PACKAGE),
                "{reason}"
            );
            assert_eq!(line.button, Some(Button::TryAgain), "{reason}");
            assert_eq!(line.retry_edits, RetryEdits::default(), "{reason}");
            assert_eq!(line.says, "Couldn’t make the Fonso.", "{reason}");
            let why = if reason.starts_with("publisher_") {
                run::UNTRUSTED_PERSONA
            } else {
                PERSONA_MESSAGE
            };
            assert_eq!(line.why.as_deref(), Some(why), "{reason}");
            assert_eq!(run::return_does(line), Some("Try again"), "{reason}");
            assert_eq!(run::foot_return(&view), Some("Try again"), "{reason}");
        }
    }
}

/// A person knows a persona by its title. No sentence under a stopped row
/// names its package, whatever the service wrote.
#[test]
fn a_stopped_row_never_names_the_personas_package() {
    for (reason, says) in [
        ("publisher_trust_required", run::UNTRUSTED_PERSONA),
        ("pick_invalid", run::PERSONA_NOT_INSTALLED),
        ("pin_conflict", run::PERSONA_NOT_INSTALLED),
    ] {
        let mut stop = persona_stop(json!(reason), Some(json!(PERSONA_PACKAGE)), Some(true));
        stop["message"] = json!(format!(
            "Installing \u{201c}{PERSONA_PACKAGE}\u{201d} failed."
        ));
        let run = persona_run(stop);
        let view = run::view(&run, &names(), nobody());
        let line = &view.groups[0].lines[1];
        assert_eq!(line.why.as_deref(), Some(says), "{reason}");
        assert!(!line.says.contains('@'), "{reason}");
    }
}

/// Every other reason, `pin_conflict`, a missing or blank or unreadable
/// package, another stop code or a row that didn't fail leaves the row
/// without "Open the Catalog", just as it was.
#[test]
fn a_persona_install_stop_without_a_resolvable_package_has_no_catalog_button() {
    let check = |stop: Value, label: &str| {
        let run = persona_run(stop);
        let view = run::view(&run, &names(), nobody());
        let line = &view.groups[0].lines[1];
        assert_eq!(line.catalog_package, None, "{label}");
        line.button.clone()
    };

    assert_eq!(
        check(
            persona_stop(
                json!("pin_conflict"),
                Some(json!(PERSONA_PACKAGE)),
                Some(true)
            ),
            "pin_conflict, retryable"
        ),
        Some(Button::TryAgain)
    );
    assert_eq!(
        check(
            persona_stop(
                json!("pin_conflict"),
                Some(json!(PERSONA_PACKAGE)),
                Some(false)
            ),
            "pin_conflict, not retryable"
        ),
        None
    );

    for reason in [
        "publisher_trust_required",
        "publisher_not_trusted",
        "hire_catalog_pick_required",
        "pick_invalid",
        "review_too_large",
    ] {
        assert_eq!(
            check(persona_stop(json!(reason), None, Some(true)), reason),
            Some(Button::TryAgain),
            "{reason} without a package"
        );
        for blank in ["", "   "] {
            assert_eq!(
                check(
                    persona_stop(json!(reason), Some(json!(blank)), Some(true)),
                    reason
                ),
                Some(Button::TryAgain),
                "{reason} with a blank package"
            );
        }
    }

    // An unfamiliar shape of either detail member reads as absent (the wire
    // decoder's doing) and offers nothing new.
    assert_eq!(
        check(
            persona_stop(
                json!("pick_invalid"),
                Some(json!({"name": PERSONA_PACKAGE})),
                Some(true)
            ),
            "package of an odd shape"
        ),
        Some(Button::TryAgain)
    );
    assert_eq!(
        check(
            persona_stop(json!(7), Some(json!(PERSONA_PACKAGE)), Some(true)),
            "reason of an odd shape"
        ),
        Some(Button::TryAgain)
    );

    for code in ["pin_conflict", "name_conflict", "unsupported"] {
        let mut stop = persona_stop(
            json!("publisher_trust_required"),
            Some(json!(PERSONA_PACKAGE)),
            Some(true),
        );
        stop["code"] = json!(code);
        assert_eq!(
            check(stop, code),
            Some(Button::TryAgain),
            "code {code} keeps only Try again"
        );
    }

    // A row that is not failed never offers it, even with a matching stop.
    let mut run = persona_run(persona_stop(
        json!("publisher_trust_required"),
        Some(json!(PERSONA_PACKAGE)),
        Some(true),
    ));
    run.rows[1].state = RowState::Running;
    let line = &run::view(&run, &names(), nobody()).groups[0].lines[1];
    assert_eq!(line.catalog_package, None);
    assert_eq!(line.button, None);
}
