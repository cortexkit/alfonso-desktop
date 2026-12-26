use super::*;
use crate::dialog::call::page as rules;

const WITH_TASK: &str = include_str!(
    "../../../../../fixtures/occipital-template-rows-v25/template-shell-page-task.json"
);
const WITHOUT_TASK: &str = include_str!(
    "../../../../../fixtures/occipital-template-rows-v25/template-shell-page-no-task.json"
);
const SOURCE: &str = r#"
<ToolText font="mono" text={input.command} />
<ShellOutput task={view.completion.taskId ?? view.record.taskId}>
<ToolText text="Waiting for output…" />
</ShellOutput>
<ToolText size="small" text={input.description} />
"#;

fn evaluated(vector: &str) -> rules::Tree {
    use alfonso_core::wire::tool_display::{Template, evaluate};
    let document: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap();
    let mut template: Template =
        serde_json::from_value(document["result"]["template"].clone()).unwrap();
    template.profile = serde_json::from_str("\"tool_page\"").unwrap();
    template.source = SOURCE.trim().into();
    let vector: Value = serde_json::from_str(vector).unwrap();
    let context: Value =
        serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
    let tool = &context["context"]["tool"];
    evaluate(
        &template,
        tool["input"]["value"].clone(),
        tool["view"]["value"].clone(),
        Vec::new(),
        0,
        "UTC",
    )
    .unwrap()
}

#[test]
fn a_shell_output_page_draws_fallback_then_the_matching_shell_output() {
    for (vector, task, call_key) in [
        (WITHOUT_TASK, TASK, "call-bash-9123456789abcdef"),
        (WITHOUT_TASK, TASK, "dialog-step/call-bash-9123456789abcdef"),
        (WITH_TASK, "bg_7f3a", "another-call"),
    ] {
        let mut rt = window();
        hit(&mut rt, &first_row(&message()));
        rt.update(|s, tx| {
            // Bash normally keeps its built-in desktop view. Draw the provider
            // template here without changing that choice in the running app.
            active_mut(s, tx.window_key()).unwrap().test_page = Some(evaluated(vector));
        });
        reached(&mut rt, |rt| {
            has_text(rt, "Waiting for output…") && watch(rt).is_some()
        });
        let (_, watch) = watch(&rt).unwrap();
        let mut listing = running_watch()["reply"][0].clone();
        if task == TASK {
            listing["rows"][0]["call_id"] = json!("unrelated");
        }
        listing["rows"][0]["task_id"] = json!("unrelated-task");
        send_watch(&watch, &listing);
        reached(&mut rt, |rt| opened(rt).reads.page_shell_row().is_none());
        assert!(
            has_text(&rt, "Waiting for output…"),
            "an unrelated shell must leave the fallback"
        );
        assert!(
            !reads(&rt)
                .iter()
                .any(|read| matches!(read, Recorded::ShellOutput(..)))
        );

        let mut update = running_watch()["reply"][1].clone();
        update["row"]["task_id"] = json!(task);
        update["row"]["call_id"] = json!(call_key);
        send_watch(&watch, &update);
        let output = |rt: &Runtime<App>| {
            reads(rt).iter().find_map(|read| match read {
                Recorded::ShellOutput(id, _, send) if id == task => Some(send.clone()),
                _ => None,
            })
        };
        reached(&mut rt, |rt| output(rt).is_some());
        let output = output(&rt).unwrap();
        send_output(&output, &printed_output()[0]["reply"][1]);
        reached(&mut rt, |rt| {
            opened(rt)
                .reads
                .live_shell()
                .is_some_and(|shell| shell.text == "Starting… ")
        });
        assert!(
            has_text(&rt, "Starting… "),
            "the page must draw the matching shell's output instead of its fallback"
        );
        assert!(!has_text(&rt, "Waiting for output…"));
        assert!(has_text(&rt, "cargo test --workspace") && has_text(&rt, "Run the tests"));
        assert_eq!(watches(&rt).len(), 1);

        press(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
        assert!(watch.is_closed() && output.is_closed());
    }
}

/// What a running command prints reaches its page through the command's own watch.
/// The call's entry in the chat's list says nothing of it.
#[test]
fn an_open_page_grows_with_its_command_while_the_entry_stands_still() {
    let mut rt = window();
    hit(&mut rt, &first_row(&message()));
    rt.update(|s, tx| {
        active_mut(s, tx.window_key()).unwrap().test_page = Some(evaluated(WITH_TASK));
    });
    // The page follows the command it names, and no longer the call's own.
    reached(&mut rt, |rt| {
        has_text(rt, "Waiting for output…") && watch(rt).is_some()
    });
    settle(&mut rt, 2);
    let (_, watch) = watch(&rt).unwrap();
    let mut update = running_watch()["reply"][0].clone();
    update["rows"][0]["task_id"] = json!("bg_7f3a");
    send_watch(&watch, &update);
    let output = |rt: &Runtime<App>| {
        reads(rt).iter().rev().find_map(|read| match read {
            Recorded::ShellOutput(id, _, send) if id == "bg_7f3a" => Some(send.clone()),
            _ => None,
        })
    };
    reached(&mut rt, |rt| output(rt).is_some());
    let output = output(&rt).unwrap();
    let start = json!({"type": "start", "task_id": "bg_7f3a", "ansi": "strip"});
    send_output(&output, &start);

    let stands = |rt: &Runtime<App>| {
        let list = rt.state.data.chat_list(opened(rt).chat.as_ref().unwrap());
        (list.unwrap().held().changes(), reads(rt).len())
    };
    let before = stands(&rt);
    let mut at = 0;
    let mut printed = String::new();
    for line in ["count 1\n", "count 2\n", "count 3\n"] {
        let end = at + line.len();
        let chunk = json!({"type": "chunk", "stream": "stdout", "offset": at, "end_offset": end,
            "text": line});
        send_output(&output, &chunk);
        printed.push_str(line);
        reached(&mut rt, |rt| {
            let shell = opened(rt).reads.live_shell();
            shell.is_some_and(|shell| shell.text == printed) && has_text(rt, line.trim_end())
        });
        at = end;
    }
    settle(&mut rt, 4);
    assert_eq!(stands(&rt), before, "the growing output asked for a read");
    assert!(!has_text(&rt, "Waiting for output…"));
}
