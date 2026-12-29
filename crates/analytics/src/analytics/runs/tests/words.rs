//! Status, runners, models, names, times and token words.

use super::*;
use crate::analytics::runs::words::{self, DASH, Labels, Models, Registry, Runners, Tone};
use crate::analytics::spend::Names;
use crate::clock::Zone;
use crate::wire::model_names::{self, ModelName};
use crate::wire::runs::v2::{EarlierReason, ModelFigures, Runner, RunnerKind, StartSource, Status};

/// The recorded Mason job: started at 100 ms, ended at 120 ms.
fn mason() -> Execution {
    list(sample!("list-with-unmanaged")).rows[1].clone()
}

fn runner(runner: Option<RunnerKind>, harness: Option<&str>) -> Runner {
    Runner {
        runner,
        harness: harness.map(Into::into),
    }
}

#[test]
fn each_status_has_its_word_and_colour_and_an_unknown_one_stays_unknown() {
    assert_eq!(words::status(Status::Running), ("Running", Tone::Info));
    assert_eq!(words::status(Status::Succeeded), ("Succeeded", Tone::Ok));
    assert_eq!(
        words::status(Status::CompletedUnclassified),
        ("Completed", Tone::Ok)
    );
    assert_eq!(words::status(Status::Failed), ("Failed", Tone::Danger));
    assert_eq!(words::status(Status::Stopped), ("Stopped", Tone::Warn));
    assert_eq!(
        words::status(Status::Unknown),
        ("Status unknown", Tone::Ink3)
    );
    // A word the service adds later reads as unknown. The recorded
    // `succeeded` reads Succeeded, not Completed.
    let read: Status = serde_json::from_value(serde_json::json!("paused_for_review")).unwrap();
    assert_eq!(words::status(read).0, "Status unknown");
    let full = detail(sample!("detail-whole"), &mason());
    assert_eq!(words::status(full.row.status).0, "Succeeded");
}

#[test]
fn a_runner_reads_by_its_program_with_the_runner_beneath_or_alone() {
    let mut row = mason();
    let cell = |row: &Execution| Runners::of(row).cell();

    row.runners = vec![runner(Some(RunnerKind::Broca), Some("broca"))];
    assert_eq!(cell(&row), ("Model Runner".into(), None));
    row.runners = vec![runner(Some(RunnerKind::Thalamus), Some("pi"))];
    assert_eq!(
        cell(&row),
        ("Pi".into(), Some("Third-Party Harnesses".into()))
    );
    row.runners = vec![runner(Some(RunnerKind::Thalamus), None)];
    assert_eq!(cell(&row), ("Third-Party Harnesses".into(), None));
    row.runners = vec![runner(Some(RunnerKind::Thalamus), Some("thalamus"))];
    assert_eq!(cell(&row), ("Third-Party Harnesses".into(), None));
    // A runner this app doesn't know is never taken for one it knows.
    row.runners = vec![runner(None, Some("codex"))];
    assert_eq!(cell(&row), ("Codex".into(), Some("Unknown runner".into())));
    row.runners = Vec::new();
    assert_eq!(cell(&row), ("Unknown runner".into(), None));
    assert_eq!(Runners::of(&row).all(), ["Unknown runner"]);
}

#[test]
fn several_runners_keep_their_order_and_say_how_many_more() {
    let mut row = mason();
    row.runners = vec![
        runner(Some(RunnerKind::Thalamus), Some("pi")),
        runner(Some(RunnerKind::Broca), Some("broca")),
        runner(Some(RunnerKind::Thalamus), Some("pi")),
        runner(Some(RunnerKind::Thalamus), Some("claude-code")),
    ];
    let runners = Runners::of(&row);
    assert_eq!(runners.cell(), ("Pi".into(), Some("+2 more".into())));
    assert_eq!(runners.compact(), "Pi +2 more");
    assert_eq!(
        runners.all(),
        [
            "Pi \u{b7} Third-Party Harnesses",
            "Model Runner",
            "Claude Code \u{b7} Third-Party Harnesses"
        ]
    );
}

fn model(provider: &str, model: Option<&str>) -> ModelFigures {
    ModelFigures {
        provider: Some(provider.into()),
        model: model.map(Into::into),
        range: None,
        whole: figures(1, 0, Vec::new()),
    }
}

#[test]
fn models_read_by_name_first_with_how_many_more_and_a_dash_for_none() {
    let mut names = model_names::Names::new();
    names.insert(
        model_names::id("claude-opus", Some("anthropic")),
        Some(ModelName {
            name: "Claude Opus".into(),
            provider: None,
            variant: None,
        }),
    );
    let none = Models::of(&[], &names);
    assert_eq!(none.cell(), (DASH.into(), None));
    let one = Models::of(&[model("anthropic", Some("claude-opus"))], &names);
    assert_eq!(
        (one.cell(), one.inline()),
        (("Claude Opus".into(), None), "Claude Opus".into())
    );
    let three = Models::of(
        &[
            model("anthropic", Some("claude-opus")),
            model("openai", Some("openai/gpt-5")),
            model("openai", None),
        ],
        &names,
    );
    assert_eq!(three.names, ["Claude Opus", "GPT-5", "Not known"]);
    // The exact ids stand in the tip, where the service gave any.
    assert_eq!(three.tip().as_deref(), Some("claude-opus, openai/gpt-5"));
    assert_eq!(none.tip(), None);
    // A model the catalog doesn't name reads as words, never as its id.
    let unnamed = Models::of(&[model("anthropic", Some("claude-opus-4-5"))], &names);
    assert_eq!(unnamed.inline(), "Claude Opus 4.5");
    assert_eq!(three.cell(), ("Claude Opus".into(), Some("+2 more".into())));
    assert_eq!(three.inline(), "Claude Opus +2 more");
}

fn names() -> Names {
    let mut names = Names::default();
    names.alfonsos.insert("clio".into(), "Clio".into());
    names
        .projects
        .insert("desk".into(), "Alfonso Desktop".into());
    names
}

#[test]
fn the_alfonso_and_subtitle_use_known_names_by_exact_id_and_leave_out_the_unknown() {
    let names = names();
    let mut registry = Registry::default();
    registry.workspaces.insert("ck".into(), "Bakehouse".into());
    let labels = Labels {
        names: &names,
        registry: &registry,
    };
    let mut row = mason();
    assert_eq!(row.attribution.alfonso, None);
    assert_eq!(words::alfonso(&row, labels), "No Fonso named");
    assert_eq!(
        words::subtitle(&row, "Write the settings page", labels),
        "No Fonso named \u{b7} Mason"
    );
    // A run without a title of its own is titled by its kind, which the line
    // under the title then doesn't repeat.
    assert_eq!(words::subtitle(&row, "Mason", labels), "No Fonso named");
    row.attribution.alfonso = Some("clio".into());
    row.attribution.project_id = Some("desk".into());
    row.attribution.workspace = Some("ck".into());
    assert_eq!(words::alfonso(&row, labels), "Clio");
    assert_eq!(
        words::subtitle(&row, "Write the settings page", labels),
        "Clio \u{b7} Mason \u{b7} Alfonso Desktop \u{b7} Bakehouse"
    );
    // An id no one names shows as itself.
    row.attribution.alfonso = Some("retired-head".into());
    assert_eq!(words::alfonso(&row, labels), "retired-head");
}

#[test]
fn kinds_of_work_use_their_known_names_and_tasks_keep_their_ids() {
    assert_eq!(words::workload_name("interactive"), "Chat");
    assert_eq!(words::workload_name("mason"), "Mason");
    assert_eq!(words::workload_name("sidekick"), "Sidekick");
    // As Analytics' reports name every other kind of work.
    assert_eq!(words::workload_name("broca_session"), "Broca session");
    assert_eq!(
        words::task_name("sidekick", "prefrontal.sidekick.gather"),
        "Gather"
    );
    assert_eq!(
        words::task_name("sidekick", "prefrontal.sidekick.map"),
        "prefrontal.sidekick.map"
    );
    // Gather belongs to Sidekick alone.
    assert_eq!(
        words::task_name("mason", "prefrontal.sidekick.gather"),
        "prefrontal.sidekick.gather"
    );
}

/// 14 Nov 2023, 22:13:20 UTC.
const START: i64 = 1_700_000_000_000;

#[test]
fn a_start_says_first_call_only_when_it_is_one_and_a_missing_start_is_a_dash() {
    let mut row = mason();
    row.started_at_ms = Some(START);
    row.start_source = StartSource::FirstCall;
    let cell = words::start_cell(&row, Zone::Utc);
    assert_eq!(cell.time, "22:13");
    assert_eq!(cell.date.as_deref(), Some("First call 14 Nov"));
    assert_eq!(words::start_heading(&row, "UTC"), "First call \u{b7} UTC");
    assert_eq!(words::start_value(&row, Zone::Utc), "14 Nov, 22:13:20");

    // A start source this app doesn't know shows its time, unlabelled.
    for source in [StartSource::Unknown, StartSource::Job, StartSource::Runner] {
        row.start_source = source;
        let cell = words::start_cell(&row, Zone::Utc);
        assert_eq!(cell.date.as_deref(), Some("14 Nov"));
        assert_eq!(words::start_heading(&row, "UTC"), "Started \u{b7} UTC");
    }

    row.started_at_ms = None;
    row.start_source = StartSource::FirstCall;
    let cell = words::start_cell(&row, Zone::Utc);
    assert_eq!((cell.time.as_str(), cell.date), (DASH, None));
    assert_eq!(words::start_value(&row, Zone::Utc), DASH);
}

#[test]
fn a_duration_never_underflows_and_a_running_one_counts_to_the_clock() {
    let mut row = mason();
    row.started_at_ms = Some(START);
    row.ended_at_ms = Some(START + 276_000);
    assert_eq!(words::duration(&row, 0), "4 min 36 s");
    // An end before the start is no duration.
    row.ended_at_ms = Some(START - 1);
    assert_eq!(words::duration(&row, 0), DASH);
    row.started_at_ms = Some(i64::MIN);
    row.ended_at_ms = Some(i64::MAX);
    assert_eq!(words::duration(&row, 0), DASH);
    row.started_at_ms = Some(0);
    assert_eq!(words::duration(&row, 0), DASH);
    // A missing start, and a missing end on a run that has stopped.
    row.started_at_ms = None;
    row.ended_at_ms = Some(START);
    assert_eq!(words::duration(&row, 0), DASH);
    row.started_at_ms = Some(START);
    row.ended_at_ms = None;
    row.status = Status::Succeeded;
    assert_eq!(words::duration(&row, START + 60_000), DASH);
    assert_eq!(words::finished_value(&row, Zone::Utc), DASH);
    // A running one to the model's clock, never before its start.
    row.status = Status::Running;
    assert_eq!(words::duration(&row, START + 60_000), "1 min");
    assert_eq!(words::duration(&row, START - 60_000), DASH);
    assert_eq!(words::finished_value(&row, Zone::Utc), "Running");
    row.status = Status::Failed;
    row.ended_at_ms = Some(START + 1_000);
    assert_eq!(words::finished_value(&row, Zone::Utc), "14 Nov, 22:13:21");
}

fn tokens(input: Option<u64>, read: Option<u64>, write: Option<u64>) -> Tokens {
    Tokens {
        input,
        cache_read: read,
        cache_write: write,
        ..no_tokens()
    }
}

#[test]
fn the_cache_share_needs_all_three_prompt_counts_and_a_prompt() {
    assert_eq!(
        words::cache_share(&tokens(Some(1), Some(0), Some(0))),
        Some(0.)
    );
    assert_eq!(words::cache(&tokens(Some(1), Some(0), Some(0))), "0%");
    assert_eq!(
        words::cache_share(&tokens(Some(0), Some(1), Some(0))),
        Some(1.)
    );
    assert_eq!(words::cache(&tokens(Some(0), Some(1), Some(0))), "100%");
    assert_eq!(words::cache_share(&tokens(Some(0), Some(0), Some(0))), None);
    assert_eq!(words::cache(&tokens(Some(0), Some(0), Some(0))), DASH);
    for missing in [
        tokens(None, Some(5), Some(5)),
        tokens(Some(5), None, Some(5)),
        tokens(Some(5), Some(5), None),
    ] {
        assert_eq!(words::cache_share(&missing), None, "{missing:?}");
        assert_eq!(words::cache_read(&missing), DASH);
    }
    let share = tokens(Some(2_000), Some(88_000), Some(10_000));
    assert_eq!(words::cache(&share), "88%");
    assert_eq!(words::cache_read(&share), "88,000 of 100,000 prompt tokens");
    // Cache writes come from their total alone; the lifetimes are parts of it.
    let split = Tokens {
        cache_write_5m: Some(30_000),
        cache_write_1h: Some(70_000),
        ..tokens(Some(100), Some(100), None)
    };
    assert_eq!(words::cache_share(&split), None);
    let counted = Tokens {
        cache_write: Some(100_000),
        ..split
    };
    assert_eq!(words::cache_read(&counted), "100 of 100,200 prompt tokens");
}

#[test]
fn output_already_counts_reasoning() {
    let both = Tokens {
        output: Some(6_120),
        reasoning: Some(2_000),
        ..no_tokens()
    };
    assert_eq!(words::output(&both), "6,120 tokens");
    let reasoning_only = Tokens {
        reasoning: Some(2_000),
        ..no_tokens()
    };
    assert_eq!(words::output(&reasoning_only), DASH);
}

#[test]
fn calls_outside_runs_are_named_by_reason_and_program() {
    assert_eq!(words::calls(1), "1 call");
    assert_eq!(words::calls(2_071), "2,071 calls");
    assert_eq!(
        words::earlier_reason(EarlierReason::NotARun),
        "Calls outside a run"
    );
    assert_eq!(
        words::earlier_reason(EarlierReason::RecordedBeforeRunData),
        "Calls recorded before run tracking"
    );
    assert_eq!(
        words::earlier_reason(EarlierReason::Other),
        "Other earlier calls"
    );
    assert_eq!(words::program(Some("codex")), "Codex");
    assert_eq!(words::program(Some("opencode")), "OpenCode");
    assert_eq!(words::program(Some("new-program")), "new-program");
    assert_eq!(words::program(None), "Other program");
    assert_eq!(words::program(Some("")), "Other program");
}
