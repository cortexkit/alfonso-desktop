//! Core rules for Magic Context.

pub mod cards;
pub mod dispatch;
pub mod dreamer;
pub mod memories;
pub mod panes;
pub mod place;
pub mod sessions;
pub mod simulator;
pub mod watch;
pub use crate::wire::commands::magic_context as commands;

pub const CHOOSE_CATEGORY: &str = "Choose a category";
pub const KEEP_WITHOUT_CATEGORY: &str = "Keep, choose a category first";
pub const ABOUT_YOU: &str = "What every Fonso reads about you";
pub const READ_FAILED: &str = "Could not read the latest information.";

pub fn count_words(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SceneFocus<'a> {
    You,
    Project(&'a str),
    Workspace(&'a str),
    Memory(u64),
}

pub fn tab_key(tab: place::Tab) -> String {
    format!("mc-tab-{}", tab.words())
}

pub fn run_key(id: u64) -> String {
    format!("mc-run-{id}")
}

/// A scene starts on the control that produced the state, not in the detail
/// or the pick bar that appeared as a result.
pub fn scene_focus<'a>(
    destination: &'a place::Destination,
    view: &memories::MemoryView,
) -> SceneFocus<'a> {
    if let Some((dispatch::OpenItem::Memory { id, .. }, _)) = view.detail_read() {
        return SceneFocus::Memory(*id);
    }
    if let Some(id) = view.picked().last() {
        return SceneFocus::Memory(*id);
    }
    match destination {
        place::Destination::You => SceneFocus::You,
        place::Destination::Project(id) => SceneFocus::Project(id),
        place::Destination::Workspace(id) => SceneFocus::Workspace(id),
    }
}

/// A category's readable name, without changing the key used in a request.
pub fn category_words(key: &str) -> String {
    let tail = key.split_once(':').map_or(key, |(_, tail)| tail);
    let words = tail.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => words,
    }
}

pub fn totals(stats: &crate::wire::memories::Stats) -> String {
    use memories::StatusFilter::{Archived, Live};
    format!(
        "{} live · {} archived",
        Live.owner_count(stats),
        Archived.owner_count(stats)
    )
}

pub fn more_in_category(count: u64) -> String {
    format!("Loading more as you scroll · {count} in this category")
}

pub fn writer_words(writer: Option<&crate::wire::memories::Writer>) -> &'static str {
    use crate::wire::memories::Writer;
    match writer {
        Some(Writer::Person) => "You",
        Some(Writer::Agent) => "Fonso",
        Some(Writer::Summary) => "Summary",
        Some(Writer::Dreamer) => "Dreamer",
        _ => "—",
    }
}

#[cfg(test)]
mod scene_tests {
    use super::{memories as rules, place::*, test_support::response, *};
    use crate::wire::memories::{self, Paging};

    fn project() -> Destination {
        Destination::Project("pj-sample".into())
    }

    fn project_list() -> (rules::MemoryView, memories::MemoryPage) {
        let subject = project();
        let key = rules::PageKey::new(subject.owner());
        let read = key.read(Paging::default());
        let body = response(fixture!("mc-app-read-samples-v26/memories-page.json"));
        (
            rules::MemoryView::new(key),
            read.decode(&body).unwrap().data,
        )
    }

    #[test]
    fn magic_context_dreamer_story_keeps_the_warning_above_tasks_and_runs() {
        use dreamer::{TaskState, task_rows};
        let captured = response(fixture!("mc-app-read-samples-v27/dreamer-status.json"));
        let status = memories::dreamer_status("pj-sample")
            .decode(&captured)
            .unwrap()
            .data;
        let rows: Vec<_> = task_rows(&status).collect();
        assert_eq!(
            [
                dreamer::notice_title(&status).as_deref().unwrap(),
                dreamer::TASKS,
                dreamer::RUNS
            ],
            ["One task is failing", "Tasks", "Runs"]
        );
        assert_eq!(
            dreamer::TASK_COLUMNS,
            ["Task", "When", "Next", "Last run", ""]
        );
        assert_eq!(
            dreamer::SETTINGS_NOTE,
            "Schedules and switching a task off are in Settings."
        );
        assert_eq!(dreamer::RUN_NOW, "Run now");
        assert_eq!(rows[0].task.name, "Classify memories");
        assert_eq!(rows[1].task.name, "Shorten memory cues");
        assert_eq!(
            rows[1].description,
            Some("Writes the short cue of each memory that the memory mural shows.")
        );
        assert!(matches!(rows[0].task.state, TaskState::Running { .. }));
        assert!(matches!(rows[1].task.state, TaskState::Failed { .. }));
        assert_eq!(tab_key(Tab::Dreamer), "mc-tab-Dreamer");
    }

    #[test]
    fn magic_context_run_story_orders_outcomes_and_exposes_only_reported_changes() {
        use dreamer::RunRow;
        let mut page = dreamer::runs_read("pj-sample", Paging::default())
            .decode(&response(fixture!(
                "mc-app-read-samples-v27/dreamer-runs.json"
            )))
            .unwrap()
            .data;
        page.runs.reverse();
        dreamer::newest_first(&mut page.runs);
        let rows = page.runs.iter().map(RunRow::from).collect::<Vec<_>>();
        assert_eq!(
            rows.iter()
                .map(|row| row.outcome.words())
                .collect::<Vec<_>>(),
            ["Running", "Done"]
        );
        assert_eq!(
            dreamer::RUN_COLUMNS,
            [
                "Started",
                "Task",
                "Outcome",
                "Took",
                "Tokens",
                "Applied",
                "Written · merged · archived",
                ""
            ]
        );
        assert_eq!(
            [dreamer::CHANGED, dreamer::NOT_APPLIED, dreamer::UNDO_RUN],
            ["Changed", "Not applied", "Undo run"]
        );
        assert_eq!(rows[0].applied_words(), None);
        assert_eq!(rows[1].applied_words().as_deref(), Some("1 of 3"));
        assert_eq!(rows[1].change_words().as_deref(), Some("1 · 0 · 0"));
        let detail = memories::dreamer_run(2)
            .decode(&response(fixture!(
                "mc-app-read-samples-v27/dreamer-run.json"
            )))
            .unwrap()
            .data
            .run;
        assert_eq!(detail.changed_memory_ids, [3]);
        assert_eq!(
            detail.dropped[0].reason,
            "memory 4 changed after the batch read it (revision 1, now 2)"
        );
        assert_eq!(run_key(2), "mc-run-2");
    }

    #[test]
    fn magic_context_panes_story_keeps_words_and_importance_and_follows_the_group() {
        use crate::views::Component;
        let (pane, page) = project_list();
        let mut store = rules::PageStore::default();
        let category = &page.memories[0].category;
        let key = pane
            .begin_page(&mut store, Some(category), rules::PageStep::Start)
            .unwrap();
        let owner = page.owner.clone();
        let level = page.level.clone();
        let memories = page
            .memories
            .iter()
            .filter(|row| row.category == *category)
            .cloned()
            .collect();
        store.apply_page(
            &key,
            Ok(memories::MemoryPage {
                owner,
                level,
                memories,
                next: None,
            }),
        );
        let row = pane
            .page(&store, Some(category))
            .unwrap()
            .near(
                &Sight {
                    visible: 0..1,
                    padding: 0,
                },
                panes::NARROW_MEMORY,
            )
            .unwrap()
            .next()
            .unwrap()
            .1;
        assert_eq!(
            [Component::Memories.title(), Component::Dreamer.title()],
            ["Memories", "Dreamer"]
        );
        assert_eq!(
            (row.max_lines, row.mark, row.importance),
            (2, None, Some(50))
        );
        let unbound = panes::Pane::new(panes::Kind::Memories);
        assert_eq!(
            unbound.placement_words(),
            Some("Place this pane in a Fonso’s group to see its project’s memories.")
        );
        assert!(unbound.first_read().is_none());
        assert_eq!(
            Component::Memories.pane_keys(),
            [("↑↓", "Memory"), ("Enter", "Open")]
        );
    }

    #[test]
    fn memory_counts_and_importance_have_their_words() {
        assert_eq!(rules::seen_used_times(1, 0), "1 time · 0 times");
        assert_eq!(rules::seen_used_times(2, 1), "2 times · 1 time");
        assert_eq!(count_words(1, "memory", "memories"), "1 memory");
        assert_eq!(count_words(2, "memory", "memories"), "2 memories");
        assert_eq!(count_words(1, "Fonso", "Fonsos"), "1 Fonso");
        assert!(!rules::emphasized_importance(None));
        assert!(!rules::emphasized_importance(Some(79)));
        assert!(rules::emphasized_importance(Some(80)));
        assert!(rules::emphasized_importance(Some(95)));
    }

    #[test]
    fn memories_scene_has_the_project_tabs_filter_order_and_both_mark_rules() {
        let (view, mut recorded) = project_list();
        let mut store = rules::PageStore::default();
        assert_eq!(TITLE, "Memories");
        assert_eq!(
            project()
                .tabs()
                .iter()
                .map(|tab| tab.words())
                .collect::<Vec<_>>(),
            ["Memories", "Simulator", "Dreamer"]
        );
        assert_eq!(
            [
                rules::SEARCH,
                rules::StatusFilter::Live.words(),
                rules::StatusFilter::Archived.words(),
                rules::StatusFilter::All.words(),
                rules::ANY_CATEGORY
            ],
            ["Search memories", "Live", "Archived", "All", "Any category"]
        );
        assert_eq!(project().tabs()[0], Tab::Memories);
        assert!(view.detail_read().is_none());
        assert!(view.picked().is_empty());
        assert_eq!(
            scene_focus(&project(), &view),
            SceneFocus::Project("pj-sample"),
            "the selected project keeps the keyboard"
        );
        // The recording's permanent memory is also safety-critical. Check
        // each memory mark separately so one cannot hide the other.
        recorded.memories[0].status = "permanent".into();
        recorded.memories[1].safety_critical = Some(true);
        let pending = view
            .begin_page(&mut store, None, rules::PageStep::Start)
            .unwrap();
        store.apply_page(&pending, Ok(recorded));
        let sight = Sight {
            visible: 0..3,
            padding: 0,
        };
        let page = view.page(&store, None).unwrap();
        let marks: Vec<_> = page
            .near(&sight, rules::ListLayout::Place)
            .unwrap()
            .map(|(_, row)| row.mark.map(rules::Mark::words))
            .collect();
        assert_eq!(marks, [Some("Permanent"), Some("Safety"), None]);
    }

    #[test]
    fn opened_scene_keeps_focus_on_the_list_and_the_detail_follows_story_order() {
        let (mut view, rows) = project_list();
        let mut store = rules::PageStore::default();
        let chosen = rows.memories[0].id;
        let page = view
            .begin_page(&mut store, None, rules::PageStep::Start)
            .unwrap();
        store.apply_page(&page, Ok(rows));
        assert_eq!(
            rules::row_step(
                rules::Platform::Linux,
                rules::Input::Return,
                rules::Modifiers::default()
            ),
            Some(rules::RowStep::Open)
        );
        assert!(view.open(chosen));
        assert_eq!(view.column_count(), 3);
        assert_eq!(scene_focus(&project(), &view), SceneFocus::Memory(2));
        let (item, read) = view.detail_read().unwrap();
        assert!(matches!(item, dispatch::OpenItem::Memory { id: 2, .. }));
        let detail = read
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/memories-get-summary.json"
            )))
            .unwrap()
            .data
            .memory;
        assert_eq!(
            detail.memory.id, chosen,
            "the focused list row supplies the open memory"
        );
        assert_eq!(rules::DETAIL_FIELDS, ["Says", "Category", "Importance"]);
        assert_eq!(
            rules::WORDS_NOTE,
            "A change reaches each Fonso at its next turn."
        );
        assert_eq!(
            rules::DETAIL_FACTS,
            ["Status", "From", "Seen · used", "First · last seen"]
        );
        assert_eq!([rules::HISTORY, Action::Undo.words()], ["History", "Undo"]);
        assert_eq!(
            rules::detail_actions(&detail.memory)
                .iter()
                .map(|action| action.words())
                .collect::<Vec<_>>(),
            ["Archive", "Hold to delete"]
        );
        assert_eq!(
            rules::ACTIONS_NOTE,
            "Archive takes it out of what Fonsos read, and can be undone. Delete is permanent."
        );
    }

    #[test]
    fn selected_scene_uses_the_pick_bar_and_keeps_the_last_row() {
        let (mut view, rows) = project_list();
        let mut store = rules::PageStore::default();
        let order: Vec<_> = rows.memories.iter().map(|row| row.id).collect();
        let page = view
            .begin_page(&mut store, None, rules::PageStep::Start)
            .unwrap();
        store.apply_page(&page, Ok(rows));
        assert_eq!(
            rules::row_step(
                rules::Platform::Linux,
                rules::Input::Space,
                rules::Modifiers::default()
            ),
            Some(rules::RowStep::Toggle)
        );
        view.toggle_pick(order[0], &mut store);
        view.extend_pick(&order, order[0], order[2], &mut store);
        let bar = view.bulk_bar(&store).unwrap();
        assert_eq!(bar.count_words(), "3 picked");
        assert_eq!(rules::PICK_LIMIT_HINT, "Up to 200 at once");
        assert_eq!(
            bar.actions
                .iter()
                .map(|action| action.words())
                .collect::<Vec<_>>(),
            ["Archive", "Hold to delete", "Clear"]
        );
        assert_eq!(
            scene_focus(&project(), &view),
            SceneFocus::Memory(3),
            "the last picked row keeps the keyboard"
        );
        assert!(view.detail_read().is_none());
    }

    #[test]
    fn you_scene_puts_review_before_memories_and_keeps_you_focused() {
        let owner = Destination::You;
        assert!(owner.tabs().is_empty());
        assert_eq!(
            [YOU, ABOUT_YOU, NOTICED, YOUR_MEMORIES],
            [
                "You",
                "What every Fonso reads about you",
                "Noticed, not yet reviewed",
                "Your memories"
            ]
        );
        assert_eq!(Action::OBSERVATION.map(Action::words), ["Keep", "Dismiss"]);
        let mut noticed = owner.observations().unwrap();
        noticed
            .accept(&response(fixture!(
                "mc-app-read-samples-v26/observations-page.json"
            )))
            .unwrap();
        let rows = noticed.rows.unwrap();
        assert_eq!(rows[0].proposed_category, None);
        assert_eq!(
            [CHOOSE_CATEGORY, KEEP_WITHOUT_CATEGORY],
            ["Choose a category", "Keep, choose a category first"]
        );
        assert_eq!(
            category_words(rows[1].proposed_category.as_deref().unwrap()),
            "Engineering practice"
        );
        let stats = owner
            .stats_read()
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/memories-stats-global.json"
            )))
            .unwrap()
            .data;
        assert_eq!(
            pending_observations(Some(&stats)).map(to_review).as_deref(),
            Some("3 to review")
        );
        assert_eq!(
            scene_focus(
                &owner,
                &rules::MemoryView::new(rules::PageKey::new(owner.owner()))
            ),
            SceneFocus::You,
            "the selected You row keeps the keyboard"
        );
    }
}

#[cfg(test)]
mod test_support {
    use crate::wire::commands::ListReply;
    use serde_json::{Value, json};

    pub fn response(sample: &str) -> Vec<u8> {
        let sample: Value = serde_json::from_str(sample).unwrap();
        serde_json::to_vec(&sample["response"]).unwrap()
    }

    pub fn listed(ids: &[&str]) -> ListReply {
        let described: Value =
            serde_json::from_str(fixture!("mc-user-commands-samples-v4/describe.json")).unwrap();
        let commands: Vec<Value> = ids
            .iter()
            .map(|id| {
                let command = described["commands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|cmd| cmd["id"] == *id)
                    .unwrap();
                json!({"module":"magic-context","command":command})
            })
            .collect();
        serde_json::from_value(json!({"commands":commands})).unwrap()
    }

    pub fn only<T>(items: Vec<T>) -> T {
        assert_eq!(items.len(), 1);
        items.into_iter().next().unwrap()
    }
}
