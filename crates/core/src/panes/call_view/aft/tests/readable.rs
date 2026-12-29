use super::*;
use crate::panes::call_view::{CompletionMark, tests::readable::rows};

#[test]
fn adapters_do_not_print_unknown_parameters_or_repeat_their_description() {
    for (tool, mut input, _) in cases() {
        input["description"] = json!("Look at the sample station");
        input["unrecognizedOption"] = json!("A field not meant for the table");
        let view = built(&call(
            tool,
            input,
            Some("Station report is ready."),
            "completed",
        ));
        assert_eq!(
            view.head.as_ref().unwrap().title,
            "Look at the sample station",
            "{tool}"
        );
        assert!(
            !view
                .copy_text()
                .unwrap()
                .contains("A field not meant for the table"),
            "{tool}"
        );
    }
    let view = built(&call(
        "aft_move",
        json!({"description":"weather/station.rs","path":"station.rs","destination":"weather/station.rs"}),
        None,
        "running",
    ));
    assert_eq!(
        rows(&view).map(|row| row.name.as_str()).collect::<Vec<_>>(),
        ["From"]
    );
}

#[test]
fn zoom_names_a_single_lookup_in_the_header_and_lists_multiple_in_words() {
    let single = json!({"batch":[{"target":"src/daily.rs","symbols":"rain"}]});
    let answer = "src/daily.rs:6-6 [function rain]\n\n6: fn rain() {}";
    let view = built(&call("aft_zoom", single, Some(answer), "completed"));
    let head = view.head.as_ref().unwrap();
    assert_eq!(head.title, "rain");
    assert_eq!(head.beside.as_deref(), Some("src/daily.rs"));
    assert!(matches!(view.parts.as_slice(), [Part::LinesAt { .. }]));

    let mixed = json!({"batch":[
        {"target":"src/daily.rs","symbols":["rain",{"name":"Unknown"},"wind"]},
        {"target":"src/report.rs","symbols":"write_report"},
        {"target":7,"symbols":"Broken"},
        {"target":"not-a-lookup.rs","other":"Bad"}
    ]});
    let view = built(&call("aft_zoom", mixed, None, "running"));
    let found = rows(&view)
        .map(|row| (row.name.as_str(), row.text.as_str(), row.code.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            ("Symbol", "rain", Some("src/daily.rs")),
            ("Symbol", "wind", Some("src/daily.rs")),
            ("Symbol", "write_report", Some("src/report.rs")),
        ]
    );

    let view = built(&call(
        "aft_zoom",
        json!({"batch":{"unreadable":true}}),
        Some("No source read."),
        "completed",
    ));
    assert!(rows(&view).next().is_none());
    assert_eq!(output(&view), Some("No source read."));
}

#[test]
fn shell_tables_distinguish_the_task_id_from_the_command_and_spell_keys() {
    let killed = format!("Task {TASK}: killed");
    let part = call(
        "bash_kill",
        json!({"taskId":TASK}),
        Some(&killed),
        "completed",
    );
    let raw = raw(
        &CallId {
            message: "sample".into(),
            part: 0,
        },
        &part,
        None,
    )
    .unwrap();
    let detail = json!({"command":"weather --quit", "runDurationMs":7100});
    let view = super::super::kill(&Call {
        zone: crate::clock::Zone::Local,
        part: &part,
        author: None,
        raw: &raw,
        record: None,
        detail: Some(&detail),
        now: 6000,
        reading_whole: false,
        runs: !crate::panes::call_dialog::has_ended(&part),
        counted: false,
        page_reading: false,
        name_of: &|_| None,
    })
    .unwrap();
    super::super::super::tests::readable::check(&part, &view);
    assert_eq!(
        view.head.as_ref().unwrap().beside.as_deref(),
        Some("weather --quit")
    );
    assert_eq!(
        rows(&view)
            .map(|row| (row.name.as_str(), row.text.as_str()))
            .collect::<Vec<_>>(),
        [("Task", TASK), ("Had run", "7.1 s"), ("Ended", "Killed"),]
    );
    let view = built(&call(
        "bash_write",
        json!({"taskId":TASK,"input":["rain gauge",{"key":"enter"},{"key":"ctrl-c"}]}),
        Some("Rain gauge selected."),
        "completed",
    ));
    assert_eq!(
        rows(&view)
            .map(|row| (row.name.as_str(), row.text.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Task", TASK),
            ("Input", "rain gauge · Press Enter · Press Ctrl+C"),
        ]
    );
}

#[test]
fn a_returned_wait_uses_the_ended_mark_and_explains_why_it_ended() {
    let input = json!({"taskId":TASK,"timeoutMs":12000});
    let sentence = "Waited 5432ms (limit 12000ms); task exited (completed, exit 0).";
    let reply =
        format!("Task {TASK}: completed (exit 0) 2465s\n{sentence}\nThe station report is ready.");
    let view = built(&call("bash_watch", input.clone(), Some(&reply), "running"));
    assert!(
        view.parts
            .iter()
            .filter_map(|part| match part {
                Part::State { kind, words, .. } => Some((*kind, words.as_str())),
                _ => None,
            })
            .eq([(
                StateKind::Ended(CompletionMark::Check),
                "The command ended after 41 m 05 s."
            )])
    );
    assert!(
        view.copy_text()
            .unwrap()
            .contains("Command ran for: 41 m 05 s")
    );
    assert_eq!(
        view.head.as_ref().unwrap().outcome.as_ref().unwrap().label,
        "Exit 0"
    );

    for (reason, shown) in [
        (
            "timeout reached without match. The command is still running; this is not a failure. Watch again, do other work, or end your turn: the completion reminder wakes you.",
            "The wait ended after 12 s. The command is still running.",
        ),
        (
            "matched \"station\" in stdout at offset 0.",
            "Found the words after 12 s. The command is still running.",
        ),
        (
            "interrupted by a user message.",
            "A message ended the wait after 12 s. The command is still running.",
        ),
    ] {
        let reply = format!("Task {TASK}: running\nWaited 12000ms (limit 12000ms); {reason}");
        let view = built(&call(
            "bash_watch",
            input.clone(),
            Some(&reply),
            "completed",
        ));
        assert!(
            view.head
                .as_ref()
                .unwrap()
                .outcome
                .as_ref()
                .unwrap()
                .running
        );
        assert!(view.parts.iter().any(
            |part| matches!(part, Part::State { kind: StateKind::Ended(CompletionMark::Check), words, .. } if words == shown)
        ));
    }
    let reply =
        format!("Task {TASK}: running\nWaited 12000ms (limit 12000ms); a new kind of result.");
    let view = built(&call("bash_watch", input, Some(&reply), "completed"));
    assert!(view.copy_text().unwrap().contains(&reply));
}
