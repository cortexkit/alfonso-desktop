//! The six filter groups, their encoding and their choices.

use serde_json::json;

use super::*;
use crate::analytics::runs::filters::{
    self, COMPLETED, Check, Choice, GROUPS, Group, Pick, Seen, Sources, UNASSIGNED,
};
use crate::analytics::runs::words::{Labels, Registry};
use crate::analytics::spend::Names;
use crate::wire::runs::v2::{ListRequest, PAGE, RunnerChoice, RunnerKind, Status, Work};

fn work(workload: &str, task: Option<&str>) -> Work {
    Work {
        workload: workload.into(),
        task: task.map(Into::into),
    }
}

fn runner(runner: RunnerKind, harness: Option<&str>) -> RunnerChoice {
    RunnerChoice {
        runner,
        harness: harness.map(Into::into),
    }
}

/// The `where` a list read sends for `filter`.
fn sent_where(filter: &Filter) -> Option<serde_json::Value> {
    let request = ListRequest {
        query: Query {
            range: Range {
                from_ms: 0,
                to_ms: 250,
            },
            filter: filter.clone(),
            include_unmanaged: false,
        },
        limit: PAGE,
        after: None,
    };
    request.params().unwrap().get("where").cloned()
}

#[test]
fn chosen_filters_become_the_reads_where_group_by_group() {
    let mut filter = Filter::default();
    assert_eq!(sent_where(&filter), None);
    for pick in [
        Pick::Workspace(Some("ck".into())),
        Pick::Workspace(None),
        Pick::Project(Some("desk".into())),
        Pick::Alfonso(None),
        Pick::Work(work("mason", None)),
        Pick::Work(work("sidekick", Some("prefrontal.sidekick.gather"))),
        Pick::Runner(runner(RunnerKind::Broca, None)),
        Pick::Runner(runner(RunnerKind::Thalamus, Some("pi"))),
        Pick::Completed,
        Pick::Status(Status::Unknown),
    ] {
        filters::toggle(&mut filter, &pick);
    }
    assert_eq!(
        sent_where(&filter),
        Some(json!({
            "workspace": ["ck", null],
            "project_id": ["desk"],
            "alfonso": [null],
            "work": [
                {"workload": "mason"},
                {"workload": "sidekick", "task": "prefrontal.sidekick.gather"}
            ],
            "runner": [{"runner": "broca"}, {"runner": "thalamus", "harness": "pi"}],
            "status": ["succeeded", "failed", "stopped", "completed_unclassified", "unknown"]
        }))
    );

    // Choosing again unchooses; Completed drops its four together.
    filters::toggle(&mut filter, &Pick::Completed);
    filters::toggle(&mut filter, &Pick::Workspace(None));
    assert_eq!(filter.status, [Status::Unknown]);
    assert_eq!(filter.workspace, [Some("ck".to_string())]);
}

#[test]
fn a_parent_is_partly_chosen_through_its_children() {
    let mut filter = Filter::default();
    filters::toggle(&mut filter, &Pick::Status(Status::Failed));
    assert_eq!(filters::check(&filter, &Pick::Completed), Check::Partial);
    // Completed with some of its four chosen takes in the rest.
    filters::toggle(&mut filter, &Pick::Completed);
    assert_eq!(filters::check(&filter, &Pick::Completed), Check::On);
    assert_eq!(filter.status, COMPLETED);

    let gather = Pick::Work(work("sidekick", Some("prefrontal.sidekick.gather")));
    let sidekick = Pick::Work(work("sidekick", None));
    filters::toggle(&mut filter, &gather);
    assert_eq!(filters::check(&filter, &gather), Check::On);
    assert_eq!(filters::check(&filter, &sidekick), Check::Partial);
    assert_eq!(
        filters::check(&filter, &Pick::Work(work("mason", None))),
        Check::Off
    );
    let pi = Pick::Runner(runner(RunnerKind::Thalamus, Some("pi")));
    filters::toggle(&mut filter, &pi);
    assert_eq!(
        filters::check(&filter, &Pick::Runner(runner(RunnerKind::Thalamus, None))),
        Check::Partial
    );
    assert_eq!(
        filters::check(&filter, &Pick::Runner(runner(RunnerKind::Broca, None))),
        Check::Off
    );
}

fn labels(choices: &[Choice]) -> Vec<&str> {
    choices.iter().map(|choice| choice.label.as_str()).collect()
}

#[test]
fn status_offers_completed_with_its_kinds_in_order_and_status_unknown_apart() {
    let choices = filters::status_choices();
    assert_eq!(labels(&choices), ["Running", "Completed", "Status unknown"]);
    assert_eq!(choices[1].pick, Pick::Completed);
    assert_eq!(
        labels(&choices[1].children),
        ["Succeeded", "Failed", "Stopped", "Other completed runs"]
    );
    let picks: Vec<Pick> = choices[1].children.iter().map(|c| c.pick.clone()).collect();
    assert_eq!(picks, COMPLETED.map(Pick::Status));
    assert_eq!(
        GROUPS.map(Group::label),
        [
            "Workspace",
            "Project",
            "Fonso",
            "Work type",
            "Runner",
            "Status"
        ]
    );
}

struct Held {
    names: Names,
    registry: Registry,
    declared: Vec<Work>,
    observed: Seen,
    applied: Filter,
}

impl Held {
    fn sources(&self) -> Sources<'_> {
        Sources {
            labels: Labels {
                names: &self.names,
                registry: &self.registry,
            },
            declared: &self.declared,
            observed: &self.observed,
            applied: &self.applied,
        }
    }
}

/// The fleet's names, the registry, two declared kinds of work, the
/// recorded rows and an applied filter naming values none of them hold.
fn held() -> Held {
    let mut names = Names::default();
    for (id, name) in [("a1", "Ada"), ("a2", "Ada"), ("a3", "Bea")] {
        names.alfonsos.insert(id.into(), name.into());
    }
    names
        .projects
        .insert("desk".into(), "Alfonso Desktop".into());
    let mut registry = Registry::default();
    registry
        .projects
        .insert("desk".into(), "Old desk name".into());
    registry
        .projects
        .insert("phone".into(), "Alfonso for phone".into());
    registry.workspaces.insert("ck".into(), "Bakehouse".into());
    let mut observed = list(sample!("list-with-unmanaged")).rows;
    observed[0].attribution.workspace = Some("seen-workspace".into());
    Held {
        names,
        registry,
        declared: vec![work("mason", None), work("athena", None)],
        observed: Seen::of(&observed),
        applied: Filter {
            alfonso: vec![Some("gone".into())],
            project_id: vec![None],
            work: vec![work("custom_flow", Some("flow.step"))],
            runner: vec![runner(RunnerKind::Thalamus, Some("opencode"))],
            ..Filter::default()
        },
    }
}

#[test]
fn a_real_project_named_unassigned_has_a_distinct_choice_from_no_project() {
    let mut held = held();
    held.names.projects.insert("p1".into(), UNASSIGNED.into());
    let projects = filters::choices(Group::Project, &held.sources());
    let real = projects
        .iter()
        .find(|row| row.pick == Pick::Project(Some("p1".into())))
        .unwrap();
    assert_eq!(projects.last().unwrap().pick, Pick::Project(None));
    assert_eq!(real.label, "Unassigned (p1)");
    assert_eq!(projects.last().unwrap().label, UNASSIGNED);
}

#[test]
fn an_explicit_program_from_explore_is_still_selectable_after_the_rows_change() {
    let mut held = held();
    held.observed = Seen::default();
    let picked = runner(RunnerKind::Broca, Some("broca"));
    held.applied.runner = vec![picked.clone()];
    let runners = filters::choices(Group::Runner, &held.sources());
    let child = Pick::Runner(picked);
    assert_eq!(filters::check(&held.applied, &child), Check::On);
    assert!(
        runners
            .iter()
            .flat_map(|parent| &parent.children)
            .any(|row| row.pick == child)
    );
}

#[test]
fn an_alfonso_or_workspace_named_unassigned_says_its_id_too() {
    let mut held = held();
    held.names.alfonsos.insert("a9".into(), UNASSIGNED.into());
    held.registry
        .workspaces
        .insert("w9".into(), UNASSIGNED.into());
    for (group, pick, label) in [
        (
            Group::Alfonso,
            Pick::Alfonso(Some("a9".into())),
            "Unassigned (a9)",
        ),
        (
            Group::Workspace,
            Pick::Workspace(Some("w9".into())),
            "Unassigned (w9)",
        ),
    ] {
        let choices = filters::choices(group, &held.sources());
        let named = choices.iter().find(|choice| choice.pick == pick).unwrap();
        assert_eq!(named.label, label);
        assert_eq!(choices.last().unwrap().label, UNASSIGNED);
        assert_eq!(choices.iter().filter(|c| c.label == UNASSIGNED).count(), 1);
    }
}

#[test]
fn a_program_named_like_its_runner_is_offered_only_once_chosen_and_says_its_id() {
    let mut held = held();
    // The recorded Mason row names Model Runner as its own program.
    assert!(list(sample!("list-with-unmanaged")).rows.iter().any(|row| {
        row.runners
            .iter()
            .any(|r| r.runner == Some(RunnerKind::Broca) && r.harness.as_deref() == Some("broca"))
    }));
    let runners = filters::choices(Group::Runner, &held.sources());
    assert!(runners[0].children.is_empty());

    held.applied.runner = vec![runner(RunnerKind::Broca, Some("broca"))];
    let runners = filters::choices(Group::Runner, &held.sources());
    assert_eq!(labels(&runners[0].children), ["Model Runner (broca)"]);
    // Pi is still offered under Thalamus from the rows, unchosen.
    assert_eq!(labels(&runners[1].children), ["Pi"]);
}

#[test]
fn named_choices_come_from_every_source_by_exact_id_with_unassigned_last() {
    let held = held();
    let sources = held.sources();

    let alfonsos = filters::choices(Group::Alfonso, &sources);
    // Two Alfonsos with one name say their ids; an observed id with no name
    // and an applied one show as themselves.
    assert_eq!(
        labels(&alfonsos),
        [
            "Ada (a1)",
            "Ada (a2)",
            "Bea",
            "gone",
            "sample-head",
            UNASSIGNED
        ]
    );
    assert_eq!(alfonsos.last().unwrap().pick, Pick::Alfonso(None));
    assert_eq!(alfonsos[0].pick, Pick::Alfonso(Some("a1".into())));

    let projects = filters::choices(Group::Project, &sources);
    // The fleet's name comes before the registry's for the same id.
    assert_eq!(
        labels(&projects),
        ["Alfonso Desktop", "Alfonso for phone", UNASSIGNED]
    );
    assert_eq!(projects[1].pick, Pick::Project(Some("phone".into())));

    let workspaces = filters::choices(Group::Workspace, &sources);
    assert_eq!(
        labels(&workspaces),
        ["Bakehouse", "seen-workspace", UNASSIGNED]
    );
}

#[test]
fn work_choices_hold_each_task_under_its_own_kind_of_work() {
    let held = held();
    let work_choices = filters::choices(Group::Work, &held.sources());
    assert_eq!(
        labels(&work_choices),
        ["Athena", "Chat", "Custom flow", "Mason", "Sidekick"]
    );
    let children = |label: &str| {
        let parent = work_choices.iter().find(|c| c.label == label).unwrap();
        parent
            .children
            .iter()
            .map(|child| (child.label.clone(), child.pick.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        children("Sidekick"),
        [(
            "Gather".to_string(),
            Pick::Work(work("sidekick", Some("prefrontal.sidekick.gather")))
        )]
    );
    // An unknown task keeps its id.
    assert_eq!(
        children("Mason"),
        [(
            "prefrontal.mason".to_string(),
            Pick::Work(work("mason", Some("prefrontal.mason")))
        )]
    );
    assert_eq!(children("Custom flow")[0].0, "flow.step");
    assert!(children("Chat").is_empty());
}

#[test]
fn runner_choices_are_both_runners_with_the_programs_seen_under_each() {
    let held = held();
    let runners = filters::choices(Group::Runner, &held.sources());
    assert_eq!(labels(&runners), ["Model Runner", "Third-Party Harnesses"]);
    // Model Runner's runs name Model Runner itself: no narrower choice.
    assert!(runners[0].children.is_empty());
    assert_eq!(labels(&runners[1].children), ["OpenCode", "Pi"]);
    assert_eq!(
        runners[1].children[1].pick,
        Pick::Runner(runner(RunnerKind::Thalamus, Some("pi")))
    );
}

#[test]
fn a_chosen_child_names_its_parent_away_from_the_picker() {
    let held = held();
    let labels = held.sources().labels;
    let label = |pick: Pick| filters::pick_label(&pick, labels);
    assert_eq!(
        label(Pick::Work(work(
            "sidekick",
            Some("prefrontal.sidekick.gather")
        ))),
        "Sidekick \u{203a} Gather"
    );
    assert_eq!(
        label(Pick::Runner(runner(RunnerKind::Thalamus, Some("pi")))),
        "Third-Party Harnesses \u{203a} Pi"
    );
    assert_eq!(
        label(Pick::Runner(runner(RunnerKind::Broca, None))),
        "Model Runner"
    );
    assert_eq!(label(Pick::Alfonso(None)), UNASSIGNED);
    assert_eq!(label(Pick::Project(Some("desk".into()))), "Alfonso Desktop");
    assert_eq!(label(Pick::Completed), "Completed");
    assert_eq!(
        label(Pick::Status(Status::CompletedUnclassified)),
        "Other completed runs"
    );
}
