//! The Dreamer settings drawn from Magic Context's pinned
//! `mc-settings-tasks-v2` reply. The nested task rows keep the schema's ten
//! tasks in its order, each by its title or, for a task whose group holds
//! only its schedule, by that schedule's title, as the task's row is that
//! setting's row; and the three kinds the bundled packs no longer run
//! never reach the window.

use alfonso_core::gate::Gate;
use rune::Runtime;

use super::*;

const TASKS: &str = "/dreamer/tasks";
const EXPECTED: [(&str, &str); 10] = [
    ("classify-memories", "Memory classification schedule"),
    ("compress-cues", "Memory cue compression schedule"),
    ("curate", "Memory curation schedule"),
    ("curate-workspace", "Workspace memory curation schedule"),
    ("keeper", "Memory keeper"),
    ("lift-workspace", "Workspace memory promotion schedule"),
    ("maintain-docs", "Documentation maintenance schedule"),
    ("reflect-events", "Recurring mistake review schedule"),
    ("refresh-primers", "Primer refresh schedule"),
    ("review-user-memories", "User memory review schedule"),
];

fn live() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        scenes::mc_tasks_v2(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt
}

#[test]
fn settings_mc_tasks_v2_dreamer_rows_are_the_ten_titles_in_schema_order() {
    let rt = live();
    let pane = pane_id(&rt.state);
    let prefix = format!("settings-field-{pane}-{TASKS}/");
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter(|element| {
            element.key.as_deref().is_some_and(|key| {
                key.strip_prefix(&prefix)
                    .is_some_and(|tail| !tail.is_empty() && !tail.contains('/'))
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        a.rect[1]
            .total_cmp(&b.rect[1])
            .then_with(|| a.rect[0].total_cmp(&b.rect[0]))
    });
    let actual: Vec<(String, String)> = rows
        .into_iter()
        .map(|row| {
            let key = row.key.as_deref().unwrap();
            // A task drawn as its schedule's row keeps the task's key
            // around that row, which carries the label.
            let label = row.label.clone().or_else(|| {
                let schedule = format!("{key}/schedule");
                rt.elements()
                    .into_iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(schedule.as_str()))
                    .and_then(|e| e.label)
            });
            (
                key.strip_prefix(&prefix).unwrap().to_owned(),
                label.unwrap(),
            )
        })
        .collect();
    let expected: Vec<(String, String)> = EXPECTED
        .into_iter()
        .map(|(kind, title)| (kind.to_owned(), title.to_owned()))
        .collect();
    assert_eq!(actual, expected);

    let words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .flat_map(|element| [element.text, element.label])
        .flatten()
        .collect();
    for retired in [
        "map-memories",
        "verify",
        "verify-broad",
        "Memory file mapping",
        "Memory verification",
        "Full memory verification",
    ] {
        assert!(
            words.iter().all(|text| !text.contains(retired)),
            "retired task {retired:?} is drawn"
        );
    }
    eprintln!("Dreamer task rows: {actual:?}");
}
