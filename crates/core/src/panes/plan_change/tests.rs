use serde_json::{Value, json};

use super::*;
use crate::panes::settings::module_own_name;
use crate::wire::plan_change as wire;

fn reply(text: &str) -> Value {
    let sample: Value = serde_json::from_str(text).unwrap();
    sample
        .get("reply")
        .or_else(|| sample["replies"].get(0))
        .unwrap()
        .clone()
}

fn pending_of(reply: &Value) -> Pending {
    wire::pending(&serde_json::to_vec(&json!({ "result": reply })).unwrap()).unwrap()
}

fn read(text: &str) -> Pending {
    pending_of(&reply(text))
}

fn shown_of(pending: &Pending) -> Shown {
    shown(pending, &ModuleNames::default(), &Names::new())
}

/// The text of each line, with its kind, so a test reads what is drawn.
fn texts(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            Line::Diff(DiffLine::Same { text, .. }) => format!("  {text}"),
            Line::Diff(DiffLine::Removed { text, .. }) => format!("- {text}"),
            Line::Diff(DiffLine::Added { text, .. }) => format!("+ {text}"),
            Line::Folded(words) => format!("\u{2026} {words}"),
            Line::Note(words) => format!("! {words}"),
        })
        .collect()
}

#[test]
fn the_mark_never_calls_the_gap_between_versions_a_change_count() {
    assert_eq!(changes(1), "1 change");
    assert_eq!(changes(3), "3 changes");
    let plan = |pending, internal_only| Waiting {
        pending,
        pending_generation: None,
        apply_mode: None,
        since_ms: None,
        applies: None,
        model_change: None,
        internal_only,
    };
    assert_eq!(mark_label(&plan(3, None)), "A newer plan waits. Open it.");
    assert_eq!(pane_line(&plan(1, Some(false))), "A newer plan waits");
    assert_eq!(title("Clio"), "Clio\u{2019}s next plan");
}

/// Prefrontal's recorded fleet row whose waiting plan changes only internal
/// details: both lines say so instead of a count, since nothing in it
/// reaches the model.
#[test]
fn a_plan_of_internal_details_only_says_so_on_both_lines() {
    let status: Value = serde_json::from_str(fixture!(
        "plan-change-view-v1/fleet-status-internal-only.json"
    ))
    .unwrap();
    let plan: Waiting =
        serde_json::from_value(status["replies"][0]["agents"][0]["plan"].clone()).unwrap();
    assert_eq!(plan.internal_only, Some(true));
    assert_eq!(summary(&plan), Some("internal details only"));
    assert_eq!(
        mark_label(&plan),
        "A newer plan waits: internal details only. Open it."
    );
    assert_eq!(
        pane_line(&plan),
        "A newer plan waits \u{b7} internal details only"
    );
}

/// Tools added and removed, with the module offering them, and each
/// module's instructions as a diff.
#[test]
fn a_recorded_reply_shows_its_tools_and_its_instructions() {
    let shown = shown_of(&read(fixture!(
        "runner-head-flush-v1/pending-tools-and-text.json"
    )));
    let provider = module_own_name("tools-provider");
    assert_eq!(
        shown
            .tools
            .iter()
            .map(|tool| (tool.kind, tool.name.as_str(), tool.sub.clone()))
            .collect::<Vec<_>>(),
        [
            (
                ToolKind::Added,
                "new_tool",
                format!("Added \u{b7} from {provider}")
            ),
            (
                ToolKind::Removed,
                "old_tool",
                format!("Removed \u{b7} from {provider}")
            ),
        ]
    );
    assert_eq!(shown.model, None);
    let [group] = shown.texts.as_slice() else {
        panic!("one module's instructions: {:?}", shown.texts)
    };
    assert_eq!(group.module, module_own_name("prefrontal"));
    assert_eq!(group.sub, "1 line changed");
    assert_eq!(
        texts(&group.lines),
        [
            "  Keep this line.",
            "- Old instruction.",
            "+ New instruction."
        ]
    );
    assert!(group.opens());
    assert_eq!(Rows::new(&shown).open, [true]);
}

/// A changed tool says in plain words what changed in its input, from the
/// schemas Prefrontal sent.
#[test]
fn a_changed_tool_says_what_changed_in_its_input() {
    let shown = shown_of(&read(fixture!(
        "plan-change-view-v1/pending-tool-schema.json"
    )));
    let [tool] = shown.tools.as_slice() else {
        panic!("one changed tool")
    };
    assert_eq!(tool.kind, ToolKind::Changed);
    assert_eq!(
        tool.sub,
        format!("Changed \u{b7} from {}", module_own_name("example-tools"))
    );
    assert_eq!(
        tool.note.as_deref(),
        Some("Its input\u{2019}s limit changes.")
    );

    let change = |before: Value, after: Value| {
        input_change(&ToolChange {
            name: "bash".into(),
            module: None,
            before_schema: Some(before),
            after_schema: Some(after),
        })
    };
    let fields = |names: &[&str]| {
        json!({"type": "object", "properties": names
            .iter()
            .map(|name| (name.to_string(), json!({"type": "string"})))
            .collect::<serde_json::Map<_, _>>()})
    };
    assert_eq!(
        change(fields(&["command"]), fields(&["command", "timeout_ms"])).as_deref(),
        Some("Its input gains timeout_ms.")
    );
    assert_eq!(
        change(fields(&["a", "b", "c"]), fields(&["a"])).as_deref(),
        Some("Its input loses b and c.")
    );
    let mut wider = fields(&["a", "b"]);
    wider["properties"]["a"]["maxLength"] = json!(9);
    wider["properties"]["b"]["maxLength"] = json!(9);
    wider["properties"]["d"] = json!({"type": "string"});
    assert_eq!(
        change(fields(&["a", "b"]), wider).as_deref(),
        Some("Its input gains d; its input\u{2019}s a and b change.")
    );
    let mut required = fields(&["a"]);
    required["required"] = json!(["a"]);
    assert_eq!(
        change(fields(&["a"]), required).as_deref(),
        Some("Its input changes.")
    );
    assert_eq!(change(fields(&["a"]), fields(&["a"])), None);
    let missing = ToolChange {
        name: "bash".into(),
        module: None,
        before_schema: None,
        after_schema: Some(fields(&["a"])),
    };
    assert_eq!(input_change(&missing), None);
}

/// The unchanged lines between two parts of a diff fold into one line that
/// says how many there are.
#[test]
fn unchanged_lines_between_parts_of_a_diff_fold_into_one_line() {
    let diff = "--- applied\n+++ pending\n\
        @@ -1,3 +1,4 @@\n ## Talking to customers\n-old note\n+new note\n+one more\n kept\n\
        @@ -16,2 +17,2 @@\n-old end\n+new end\n same end\n";
    let hunks: Vec<Hunk> = unified_diff::parse(diff)
        .files
        .into_iter()
        .flat_map(|file| file.hunks)
        .collect();
    assert_eq!(
        texts(&diff_lines(&hunks)),
        [
            "  ## Talking to customers",
            "- old note",
            "+ new note",
            "+ one more",
            "  kept",
            "\u{2026} 12 unchanged lines",
            "- old end",
            "+ new end",
            "  same end",
        ]
    );
    let one = "--- applied\n+++ pending\n@@ -1,1 +1,1 @@\n-a\n+b\n@@ -3,1 +3,1 @@\n-c\n+d\n";
    let hunks: Vec<Hunk> = unified_diff::parse(one)
        .files
        .into_iter()
        .flat_map(|file| file.hunks)
        .collect();
    assert!(texts(&diff_lines(&hunks)).contains(&"\u{2026} 1 unchanged line".to_owned()));
    // Two parts that meet have nothing between them to fold.
    let meeting = "--- applied\n+++ pending\n@@ -1,1 +1,1 @@\n-a\n+b\n@@ -2,1 +2,1 @@\n-c\n+d\n";
    let hunks: Vec<Hunk> = unified_diff::parse(meeting)
        .files
        .into_iter()
        .flat_map(|file| file.hunks)
        .collect();
    assert!(
        !diff_lines(&hunks)
            .iter()
            .any(|line| matches!(line, Line::Folded(_)))
    );
}

/// One module's items fold together; the lines changed count the larger of
/// what it removes and adds. An item over Prefrontal's size cap only says
/// it changed, and a cut diff says the rest is too long.
#[test]
fn instructions_group_by_module_and_say_what_cannot_be_shown() {
    let hash = shown_of(&read(fixture!(
        "runner-head-flush-v1/pending-hash-only.json"
    )));
    assert_eq!(hash.texts[0].sub, TOO_LONG);
    assert!(!hash.texts[0].opens());
    assert_eq!(Rows::new(&hash).open, [false]);

    let mut reply = reply(fixture!("runner-head-flush-v1/pending-tools-and-text.json"));
    let first = reply["system_text"][0].clone();
    let mut second = first.clone();
    second["diff"] = json!("--- applied\n+++ pending\n@@ -1,1 +1,3 @@\n-x\n+y\n+z\n+w\n");
    second["truncated"] = json!(true);
    let mut other = first.clone();
    other["module"] = json!("magic-context");
    reply["system_text"] = json!([first, other, second]);
    let shown = shown_of(&pending_of(&reply));
    assert_eq!(shown.texts.len(), 2);
    assert_eq!(shown.texts[0].module, module_own_name("prefrontal"));
    // Removes 2 lines, adds 4.
    assert_eq!(shown.texts[0].sub, "4 lines changed");
    assert_eq!(
        texts(&shown.texts[0].lines).last().map(String::as_str),
        Some("! The rest is too long to show.")
    );
    assert_eq!(shown.texts[1].module, module_own_name("magic-context"));
    assert_eq!(Rows::new(&shown).open, [true, false]);
}

#[test]
fn a_model_only_change_has_no_plan_rows() {
    let pending = read(fixture!("plan-change-view-v1/pending-model.json"));
    assert!(!pending.pending);
    assert_eq!(shown_of(&pending).rows(), 0);
}

#[test]
fn a_plan_that_also_changes_the_model_names_both_models() {
    let mut changed = reply(fixture!("plan-change-view-v1/pending-tool-schema.json"));
    changed["model_after"]["model"] = json!("claude-opus-5-5");
    let shown = shown_of(&pending_of(&changed));
    assert_eq!(
        shown.model,
        Some(("Claude Sonnet 4.6".into(), "Claude Opus 5.5".into()))
    );
    assert_eq!(shown.tools.len(), 1);
    assert!(shown.texts.is_empty());
    let templates = shown_of(&read(fixture!(
        "plan-change-view-v1/pending-templates-only.json"
    )));
    assert_eq!(templates.model, None);
    assert_eq!(templates.rows(), 0);
}

#[test]
fn the_head_says_since_when_and_what_waits() {
    let zone = Zone::Utc;
    let since = 1_700_000_000_000; // 22:13 UTC
    let now = since + 60_000;
    let mut shown = shown_of(&read(fixture!(
        "runner-head-flush-v1/pending-tools-and-text.json"
    )));
    assert_eq!(
        waiting_line(Some(since), &shown, now, zone),
        "Waiting since 22:13 \u{b7} 2 changes to tools, 1 to its instructions"
    );
    shown.model = Some(("A".into(), "B".into()));
    shown.tools.truncate(1);
    assert_eq!(
        waiting_line(Some(since), &shown, now, zone),
        "Waiting since 22:13 \u{b7} a new model, 1 change to tools, 1 to its instructions"
    );
    shown.model = None;
    shown.tools.clear();
    assert_eq!(
        waiting_line(Some(since), &shown, now, zone),
        "Waiting since 22:13 \u{b7} 1 change to its instructions"
    );
    shown.texts.clear();
    assert_eq!(
        waiting_line(Some(since), &shown, now, zone),
        "Waiting since 22:13"
    );
    assert_eq!(waiting_line(None, &shown, now, zone), "Waiting");
}

/// A plan whose only change Prefrontal puts in no known category says that
/// nothing the model sees changes; one that changes only the notices'
/// wording says that, since the model reads those notices.
#[test]
fn internal_details_and_notice_wording_are_named_in_the_view_and_summary() {
    let zone = Zone::Utc;
    let since = 1_700_000_000_000; // 22:13 UTC
    let facts = shown_of(&read(fixture!(
        "plan-change-view-v1/pending-facts-only.json"
    )));
    assert_eq!(
        facts.empty_line("Clio").as_deref(),
        Some("Only internal details change; nothing the model sees.")
    );
    assert_eq!(
        waiting_line(Some(since), &facts, since, zone),
        "Waiting since 22:13 \u{b7} internal details only"
    );
    let templates = shown_of(&read(fixture!(
        "plan-change-view-v1/pending-templates-only.json"
    )));
    assert_eq!(
        templates.empty_line("Clio").as_deref(),
        Some("Only the wording of the notices Clio is sent changes.")
    );
    assert_eq!(
        waiting_line(Some(since), &templates, since, zone),
        "Waiting since 22:13 \u{b7} the wording of its notices"
    );
    // Both together: the notices' wording is something the model reads, so
    // the plan isn't described as internal only.
    let mut both = read(fixture!("plan-change-view-v1/pending-templates-only.json"));
    both.other_plan_details_changed = true;
    let both = shown_of(&both);
    assert_eq!(both.empty_line("Clio"), templates.empty_line("Clio"));
    assert_eq!(
        waiting_line(Some(since), &both, since, zone),
        "Waiting since 22:13 \u{b7} the wording of its notices"
    );
}

#[test]
fn plan_changes_the_model_sees_are_listed_without_internal_details() {
    let only_internal = read(fixture!("plan-change-view-v1/pending-facts-only.json"));
    let visible = read(fixture!("runner-head-flush-v1/pending-tools-and-text.json"));
    let mut model_after = only_internal.model_after.clone();
    model_after.as_mut().unwrap().model = "claude-opus-5-5".into();
    for pending in [
        Pending {
            system_text: visible.system_text,
            ..only_internal.clone()
        },
        Pending {
            tools_added: visible.tools_added,
            ..only_internal.clone()
        },
        Pending {
            model_after,
            ..only_internal
        },
    ] {
        let shown = shown_of(&pending);
        assert_eq!(shown.empty_line("Clio"), None);
        let mut without_internal = pending;
        without_internal.other_plan_details_changed = false;
        assert_eq!(shown, shown_of(&without_internal));
    }
}

#[test]
fn the_foot_says_when_it_applies_by_itself() {
    assert_eq!(
        when_line("Clio", Some(&Applies::Rebuild), false).as_deref(),
        Some("It applies by itself at Clio\u{2019}s next cache rebuild.")
    );
    assert_eq!(
        when_line("Clio", Some(&Applies::NextRun), false).as_deref(),
        Some("It applies by itself with Clio\u{2019}s next message.")
    );
    assert_eq!(when_line("Clio", None, false), None);
    for applies in [Some(&Applies::Rebuild), None] {
        assert_eq!(
            when_line("Clio", applies, true).as_deref(),
            Some("Clio is working. Apply now takes effect with its next message, after this turn.")
        );
    }
}

#[test]
fn the_cost_names_lost_thinking_only_when_tools_change_on_anthropic() {
    let thinking = "Apply now writes Clio\u{2019}s prompt cache again once. Because its tools change, the model also loses its earlier thinking; the conversation stays.";
    let plain = "Apply now writes Clio\u{2019}s prompt cache again once; the conversation stays.";
    assert_eq!(cost_line("Clio", true, Some("anthropic")), thinking);
    assert_eq!(cost_line("Clio", true, Some("openai")), plain);
    assert_eq!(cost_line("Clio", false, Some("anthropic")), plain);
    assert_eq!(cost_line("Clio", true, None), plain);
    let pending = read(fixture!("runner-head-flush-v1/pending-tools-only.json"));
    assert_eq!(provider(&pending), Some("anthropic"));
    assert!(pending.tools_change());
}

fn flushed(text: &str) -> wire::Flushed {
    wire::flushed(&serde_json::to_vec(&json!({ "result": reply(text) })).unwrap()).unwrap()
}

#[test]
fn a_replaced_plan_or_one_already_scheduled_does_not_offer_another_press() {
    let mut state = Apply::Sending;
    state.finish(Err(NotApplied::Changed));
    assert_eq!(state.button(), CLOSE);
    assert!(!state.takes_press());
    assert!(state.answer("OC").unwrap().0.contains("Reopen"));
    let mut result = flushed(fixture!("plan-change-view-v1/flush-idle.json"));
    result.outcome = Outcome::AlreadyPending;
    state.finish(Ok(result));
    assert_eq!(state.button(), CLOSE);
    assert!(!state.takes_press());
    assert_eq!(
        state.answer("OC").unwrap().0,
        "Applies with OC’s next message."
    );
}

/// Apply now takes one press at a time: while sent it takes none, an answer
/// says what happened, and only a failure lets it be pressed again.
#[test]
fn apply_now_answers_with_the_line_its_reply_calls_for() {
    let mut apply = Apply::default();
    assert!(apply.takes_press());
    assert_eq!(apply.button(), APPLY);
    assert_eq!(apply.answer("Clio"), None);
    apply.start();
    assert!(!apply.takes_press());
    assert_eq!(apply.button(), APPLYING);

    apply.finish(Ok(flushed(fixture!("plan-change-view-v1/flush-idle.json"))));
    assert_eq!(apply, Apply::Queued { after_turn: false });
    assert!(!apply.takes_press());
    assert_eq!(apply.button(), CLOSE);
    assert_eq!(
        apply.answer("Clio"),
        Some(("Applies with Clio’s next message.".into(), true))
    );

    apply.finish(Ok(flushed(fixture!(
        "plan-change-view-v1/flush-running.json"
    ))));
    assert_eq!(
        apply.answer("Clio"),
        Some((
            "Applies with Clio’s next message, after this turn.".into(),
            true
        ))
    );

    apply.finish(Ok(flushed(fixture!(
        "plan-change-view-v1/flush-unchanged.json"
    ))));
    assert_eq!(apply, Apply::NothingWaited);
    assert_eq!(
        apply.answer("Clio").unwrap().0,
        "Nothing was waiting: Clio already works with its newest plan."
    );

    apply.finish(Err(NotApplied::Unknown(
        "Agent Coordination didn\u{2019}t answer in time.".into(),
    )));
    assert!(apply.takes_press());
    assert_eq!(apply.button(), APPLY);
    assert_eq!(
        apply.answer("Clio"),
        Some((
            "Agent Coordination didn\u{2019}t answer in time. It may have been applied; press Apply now again to make sure."
                .into(),
            false
        ))
    );

    let mut odd = flushed(fixture!("plan-change-view-v1/flush-idle.json"));
    odd.outcome = Outcome::Other("deferred".into());
    apply.finish(Ok(odd));
    assert!(matches!(apply, Apply::Failed(NotApplied::Unknown(_))));
}

#[test]
fn a_plan_not_applied_says_why_in_plain_words() {
    assert_eq!(
        not_applied("Clio", &NotApplied::NotOnRunner),
        "Clio doesn\u{2019}t run on a runner, so there is no plan to apply."
    );
    assert_eq!(
        not_applied("Clio", &NotApplied::Refused { busy: false }),
        "Clio\u{2019}s plan wasn\u{2019}t applied: this computer refused."
    );
    assert_eq!(
        not_applied("Clio", &NotApplied::Refused { busy: true }),
        crate::wire::BUSY_WRITE
    );
    assert_eq!(
        not_applied("Clio", &NotApplied::Unreached("No link.".into())),
        "No link."
    );
}

#[test]
fn the_arrows_move_through_tools_then_instructions_and_return_folds_a_module() {
    let mut reply = reply(fixture!("runner-head-flush-v1/pending-tools-and-text.json"));
    let mut other = reply["system_text"][0].clone();
    other["module"] = json!("magic-context");
    reply["system_text"].as_array_mut().unwrap().push(other);
    let shown = shown_of(&pending_of(&reply));
    assert_eq!(shown.rows(), 4);
    let mut rows = Rows::new(&shown);
    assert_eq!(rows.open, [true, false]);
    assert_eq!(rows.step(-1, shown.rows()), Some(3));
    rows.picked = None;
    assert_eq!(rows.step(1, shown.rows()), Some(0));
    // A tool's row has nothing to open.
    assert!(!rows.open_picked(&shown));
    assert_eq!(rows.step(-1, shown.rows()), None);
    assert_eq!(rows.step(1, shown.rows()), Some(1));
    assert_eq!(rows.step(1, shown.rows()), Some(2));
    assert!(rows.open_picked(&shown));
    assert!(!rows.is_open(0));
    assert_eq!(rows.step(1, shown.rows()), Some(3));
    assert!(rows.open_picked(&shown));
    assert!(rows.is_open(1));
    assert_eq!(rows.step(1, shown.rows()), None);
    assert_eq!(Rows::default().step(1, 0), None);
}

mod next_view;
