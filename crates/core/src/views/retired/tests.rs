use std::collections::BTreeMap;

use crate::placement::WindowRecord;
use crate::views::{self as layout, Component, Extent, Node, Pages, SavedViews};
use Extent::{Fr, Px};

/// The Fleet page as the earlier default saved it, unchanged by the person:
/// what needs them, a card for every Alfonso, and the stack's cache along
/// the bottom.
const OLD_FLEET: &str = r#"{
  "views": [
    {
      "name": "Fleet",
      "template": "Fleet",
      "root": {
        "type": "split",
        "axis": "column",
        "children": [
          {"node": {"type": "pane", "id": 1, "component": "needs"}, "size": {"px": 150.0}},
          {"node": {"type": "pane", "id": 2, "component": "fleet"}, "size": {"fr": 1.0}},
          {"node": {"type": "pane", "id": 3, "component": "stack_cache"}, "size": {"px": 52.0}}
        ]
      },
      "next_node_id": 4
    }
  ],
  "next_page_id": 1,
  "pages": true
}"#;

/// A page the person arranged, with the retired panes beside other panes
/// and among the tabs of others: the session's cache showing in a pane of
/// tabs, the stack's cache hidden behind the board, the stack's cache in a
/// pane of its own, and the session's cache shown as the last of two tabs.
const ARRANGED: &str = r#"{
  "pages": true,
  "views": [{
    "name": "page-2", "title": "Mine", "template": "Blank", "customized": true, "locked": true,
    "root": {"type": "split", "axis": "row", "children": [
      {"node": {"type": "group", "id": 1, "agent": "agent-a", "root":
        {"type": "split", "axis": "column", "children": [
          {"node": {"type": "pane", "id": 2, "component": "session_cache",
                    "tabs": ["cache", "session_cache", "breakdown"]}, "size": {"px": 240.0}},
          {"node": {"type": "pane", "id": 3, "component": "board",
                    "tabs": ["stack_cache", "board"]}, "size": {"fr": 1.0}}
        ]}}, "size": {"fr": 600.0}},
      {"node": {"type": "pane", "id": 4, "component": "stack_cache"}, "size": {"fr": 300.0}},
      {"node": {"type": "pane", "id": 5, "component": "session_cache",
                "tabs": ["runs", "session_cache"]}, "size": {"fr": 400.0}}
    ]}
  }]
}"#;

/// Pages whose retired panes were nested in a split, were the last pane of
/// a page or of a group, or held only retired tabs.
const NESTED: &str = r#"{
  "pages": true,
  "views": [
    {"name": "page-2", "template": "Blank", "customized": true,
     "root": {"type": "group", "id": 1, "agent": "", "root":
       {"type": "split", "axis": "column", "children": [
         {"node": {"type": "split", "axis": "row", "children": [
           {"node": {"type": "pane", "id": 2, "component": "chat"}, "size": {"fr": 1.0}},
           {"node": {"type": "pane", "id": 3, "component": "session_cache"}, "size": {"fr": 1.0}}
         ]}, "size": {"fr": 2.0}},
         {"node": {"type": "pane", "id": 4, "component": "board"}, "size": {"fr": 1.0}}
       ]}}},
    {"name": "page-3", "template": "Blank", "customized": true,
     "root": {"type": "group", "id": 1, "agent": "", "root":
       {"type": "pane", "id": 2, "component": "stack_cache"}}},
    {"name": "page-4", "template": "Blank", "customized": true,
     "root": {"type": "split", "axis": "row", "children": [
       {"node": {"type": "group", "id": 1, "agent": "", "root":
         {"type": "pane", "id": 2, "component": "stack_cache"}}, "size": {"fr": 500.0}},
       {"node": {"type": "group", "id": 3, "agent": "", "root":
         {"type": "pane", "id": 4, "component": "board"}}, "size": {"fr": 700.0}}
     ]}},
    {"name": "page-5", "template": "Blank", "customized": true,
     "root": {"type": "group", "id": 1, "agent": "", "root":
       {"type": "split", "axis": "column", "children": [
         {"node": {"type": "pane", "id": 2, "component": "stack_cache",
                   "tabs": ["stack_cache", "session_cache"]}, "size": {"fr": 1.0}},
         {"node": {"type": "pane", "id": 3, "component": "board"}, "size": {"fr": 1.0}}
       ]}}}
  ]
}"#;

fn opened(text: &str) -> Pages {
    let (read, retired) = Pages::read_text(text).unwrap();
    assert!(retired, "the file names a retired component");
    Pages::initial(Some(read))
}

fn pane(id: u64, component: Component, tabs: &[Component]) -> Node {
    Node::Pane {
        id,
        component,
        tabs: tabs.to_vec(),
        chat_detail: None,
    }
}

fn group(id: u64, agent: &str, root: Node) -> Node {
    Node::Group {
        id,
        agent: agent.into(),
        root: Box::new(root),
    }
}

#[test]
fn an_old_default_fleet_opens_as_the_new_default_without_the_stack_strip() {
    let pages = opened(OLD_FLEET);
    let fleet = pages.get("Fleet").unwrap();
    assert_eq!(fleet.root, layout::fleet());
    assert!(!fleet.customized);
    assert!(
        fleet.next_node_id() >= 4,
        "the removed pane's id is not given out again"
    );
}

#[test]
fn an_arranged_page_loses_only_its_retired_panes_and_tabs() {
    let pages = opened(ARRANGED);
    let page = pages.get("page-2").unwrap();
    let inside = layout::column(vec![
        // The tab after the shown one that went takes its place.
        (
            pane(
                2,
                Component::Breakdown,
                &[Component::Cache, Component::Breakdown],
            ),
            Px(240.),
        ),
        // One tab left is a pane of one component.
        (pane(3, Component::Board, &[]), Fr(1.)),
    ]);
    let expected = layout::row(vec![
        (group(1, "agent-a", inside), Fr(600.)),
        // The last tab shown went, so the one before it shows: the Runs
        // list, which Analytics shows now.
        (pane(5, Component::Analytics, &[]), Fr(400.)),
    ]);
    assert_eq!(page.root, expected);
    assert!(page.customized && page.locked);
    assert_eq!(page.title(), "Mine");
}

#[test]
fn nested_and_last_retired_panes_close_as_the_person_closing_them_would() {
    let pages = opened(NESTED);
    let root = |id: &str| pages.get(id).unwrap().root.clone();
    // The split left with the chat alone gives way to it, at its size.
    assert_eq!(
        root("page-2"),
        group(
            1,
            "",
            layout::column(vec![
                (pane(2, Component::Chat, &[]), Fr(2.)),
                (pane(4, Component::Board, &[]), Fr(1.)),
            ])
        )
    );
    // A page's last pane is left empty.
    assert_eq!(root("page-3"), group(1, "", pane(2, Component::Empty, &[])));
    // A group's last pane takes the group with it while another remains.
    assert_eq!(root("page-4"), group(3, "", pane(4, Component::Board, &[])));
    // A pane holding only retired tabs closes.
    assert_eq!(root("page-5"), group(1, "", pane(3, Component::Board, &[])));
}

#[test]
fn a_file_written_after_reading_names_no_retired_component_and_reads_back_the_same() {
    for old in [OLD_FLEET, ARRANGED, NESTED, RUNS_MIXED] {
        let text = opened(old).to_text().unwrap();
        for name in [
            "stack_cache",
            "session_cache",
            "\"runs\"",
            "run_detail",
            "run_transcript",
        ] {
            assert!(!text.contains(name), "{name} was written back");
        }
        let (again, retired) = Pages::read_text(&text).unwrap();
        assert!(!retired);
        assert_eq!(Pages::initial(Some(again)).to_text().unwrap(), text);
    }
}

/// Only the two retired names are removed: a name this build doesn't know
/// still loads as an empty pane in its place. A damaged file fails with the
/// error it gave before.
#[test]
fn only_retired_names_are_removed_and_a_damaged_file_fails_as_before() {
    let later = r#"{"pages": true, "views": [{"name": "page-2", "template": "Blank",
        "customized": true, "root": {"type": "group", "id": 1, "agent": "", "root":
        {"type": "split", "axis": "row", "children": [
            {"node": {"type": "pane", "id": 2, "component": "a_later_pane"}, "size": {"fr": 1.0}},
            {"node": {"type": "pane", "id": 3, "component": "board"}, "size": {"fr": 1.0}}
        ]}}}]}"#;
    let (pages, retired) = Pages::read_text(later).unwrap();
    assert!(!retired);
    assert_eq!(
        pages.get("page-2").unwrap().root.panes(),
        [(2, Component::Empty), (3, Component::Board)]
    );
    let damaged = [
        // Cut short.
        r#"{"views": [{"name": "Fleet", "root": {"type": "pane", "id": 1, "component": "stack_cache"}"#,
        // A pane id that isn't a number.
        r#"{"views": [{"name": "Fleet", "root": {"type": "pane", "id": "one", "component": "stack_cache"}}]}"#,
    ];
    for text in damaged {
        let plain = serde_json::from_str::<Pages>(text).unwrap_err().to_string();
        assert_eq!(Pages::from_text(text).unwrap_err().to_string(), plain);
        let plain = serde_json::from_str::<SavedViews>(text)
            .unwrap_err()
            .to_string();
        assert_eq!(SavedViews::from_text(text).unwrap_err().to_string(), plain);
    }
}

/// A window file keeps each window's choice of tab by pane, so it can name
/// a retired component too. That choice reads as none; the others stay.
#[test]
fn a_window_file_choice_of_a_retired_tab_reads_as_no_choice() {
    let read = |tabs: &str| {
        serde_json::from_str::<WindowRecord>(&format!(
            r#"{{"page": "Fleet", "choices": {{"Fleet": {{"tabs": {tabs}}}}}}}"#
        ))
    };
    let record =
        read(r#"{"3": "stack_cache", "4": "chat", "5": "session_cache", "6": "a_later_pane"}"#)
            .unwrap();
    assert_eq!(
        record.choices.get("Fleet").unwrap().tabs,
        BTreeMap::from([(4, Component::Chat), (6, Component::Empty)])
    );
    let text = serde_json::to_string(&record).unwrap();
    assert!(!text.contains("stack_cache") && !text.contains("session_cache"));
    assert!(
        read(r#"{"4": 7}"#).is_err(),
        "a damaged choice fails as before"
    );
}

/// A page the person arranged with the Runs place's panes among others: a
/// chat pane in a group whose old Transcript tab sits beside the Runs list,
/// a pane of tabs holding all three Runs components with Analytics among
/// them, a run transcript alone, and a step log whose retired cache tab
/// shows. The page's title and the group's Alfonso are the same word as
/// the Runs place, and are not components. A second page keeps a cache
/// pane with the highest id and no counter, and the old Runs place itself
/// was saved too.
const RUNS_MIXED: &str = r#"{
  "pages": true,
  "next_page_id": 7,
  "views": [
    {"name": "page-2", "title": "Runs", "template": "Blank", "customized": true, "locked": true,
     "next_node_id": 20,
     "root": {"type": "split", "axis": "row", "children": [
       {"node": {"type": "group", "id": 1, "agent": "Runs", "root":
         {"type": "split", "axis": "column", "children": [
           {"node": {"type": "pane", "id": 2, "component": "transcript",
                     "tabs": ["transcript", "runs", "chat"]}, "size": {"px": 300.0}},
           {"node": {"type": "pane", "id": 3, "component": "reader"}, "size": {"fr": 1.0}}
         ]}}, "size": {"fr": 500.0}},
       {"node": {"type": "pane", "id": 4, "component": "run_detail",
                 "tabs": ["runs", "analytics", "run_detail", "run_transcript", "board"]},
        "size": {"fr": 300.0}},
       {"node": {"type": "pane", "id": 5, "component": "run_transcript"}, "size": {"px": 240.0}},
       {"node": {"type": "pane", "id": 6, "component": "session_cache",
                 "tabs": ["step_log", "run_transcript", "session_cache"]}, "size": {"fr": 200.0}}
     ]}},
    {"name": "page-3", "title": "Mine", "template": "Blank", "customized": true,
     "root": {"type": "group", "id": 1, "agent": "", "root":
       {"type": "split", "axis": "row", "children": [
         {"node": {"type": "pane", "id": 2, "component": "work"}, "size": {"fr": 1.0}},
         {"node": {"type": "pane", "id": 9, "component": "stack_cache"}, "size": {"fr": 1.0}}
       ]}}},
    {"name": "Runs", "root": {"type": "split", "axis": "row", "children": [
      {"node": {"type": "pane", "id": 1, "component": "runs"}, "size": {"fr": 68.0}},
      {"node": {"type": "pane", "id": 2, "component": "run_detail",
                "tabs": ["run_detail", "run_transcript"]}, "size": {"fr": 32.0}}
    ]}},
    {"name": "Analytics", "root": {"type": "pane", "id": 1, "component": "analytics"}}
  ]
}"#;

/// Every Runs pane and tab shows Analytics in its place, a pane of tabs
/// holds Analytics once where its first such tab was and shows it if it
/// showed any of them, and everything else the person arranged stays:
/// the page's id, title, lock, splits, sizes and neighbours, the chat's
/// tabs and the retired cache tab's removal, and the ids still to give out.
#[test]
fn runs_panes_show_analytics_in_their_places_and_the_rest_of_the_page_stays() {
    let pages = opened(RUNS_MIXED);
    let page = pages.get("page-2").unwrap();
    let chat = |id, tabs: &[Component]| Node::Pane {
        id,
        component: Component::Chat,
        tabs: tabs.to_vec(),
        chat_detail: Some(crate::chat_levels::Detail {
            level: Some(crate::chat_levels::Level::Everything),
            ..Default::default()
        }),
    };
    let inside = layout::column(vec![
        (chat(2, &[Component::Chat, Component::Analytics]), Px(300.)),
        (pane(3, Component::Reader, &[]), Fr(1.)),
    ]);
    let expected = layout::row(vec![
        (group(1, "Runs", inside), Fr(500.)),
        (
            pane(
                4,
                Component::Analytics,
                &[Component::Analytics, Component::Board],
            ),
            Fr(300.),
        ),
        (pane(5, Component::Analytics, &[]), Px(240.)),
        // The cache tab that showed went, so the tab before it shows.
        (
            pane(
                6,
                Component::Analytics,
                &[Component::StepLog, Component::Analytics],
            ),
            Fr(200.),
        ),
    ]);
    assert_eq!(page.root, expected);
    assert_eq!(page.title(), "Runs", "a title is not a component");
    assert!(page.customized && page.locked);
    assert_eq!(page.next_node_id(), 20, "the saved counter holds");
    // Without a counter, the removed cache pane's id is not given out again.
    let mine = pages.get("page-3").unwrap();
    assert_eq!(mine.root, group(1, "", pane(2, Component::Work, &[])));
    assert_eq!(mine.title(), "Mine");
    assert_eq!(mine.next_node_id(), 10);
    assert_eq!(pages.next_page_id(), 7);
    // The pages keep their order; the Runs place is gone and Analytics
    // is the place it always was.
    let ids: Vec<&str> = pages.views().iter().map(|view| view.id.as_str()).collect();
    assert_eq!(&ids[..2], ["page-2", "page-3"]);
    assert!(!ids.contains(&"Runs"));
    assert_eq!(pages.get("Analytics").unwrap().root, layout::analytics());
}

/// A window saved on the Runs place opens Analytics; a window on a page
/// titled Runs stays on it. Its choice of a Runs tab is a choice of
/// Analytics, which a pane that holds Analytics among other tabs shows; its
/// other choices stay, and its choices for the Runs place itself go with
/// that place.
#[test]
fn a_window_on_the_runs_place_opens_analytics_and_keeps_its_choices_elsewhere() {
    let pages = opened(RUNS_MIXED);
    let mut record: WindowRecord = serde_json::from_str(
        r#"{"page": "Runs", "choices": {
            "page-2": {"tabs": {"2": "runs", "4": "run_transcript", "6": "step_log"}},
            "Runs": {"tabs": {"2": "run_transcript"}}
        }}"#,
    )
    .unwrap();
    assert!(layout::move_off_runs_place(&mut record.page));
    assert_eq!(record.page, "Analytics");
    assert!(!layout::move_off_runs_place(&mut record.page));
    let record = record.restore(&pages, &crate::wire::fleet::Fleet::default());
    assert_eq!(record.page, "Analytics");
    let choices = record.choices.get("page-2").unwrap();
    assert_eq!(
        choices.tabs,
        BTreeMap::from([
            (2, Component::Analytics),
            (4, Component::Analytics),
            (6, Component::StepLog)
        ])
    );
    let root = &pages.get("page-2").unwrap().root;
    assert_eq!(choices.shown_tab(root, 2), Some(Component::Analytics));
    assert_eq!(choices.shown_tab(root, 6), Some(Component::StepLog));
    assert!(record.choices.get("Runs").is_none());
    // A page's id is never the place's name, whatever its title.
    let mut titled = String::from("page-2");
    assert!(!layout::move_off_runs_place(&mut titled));
    assert_eq!(titled, "page-2");
}

/// Read again after it was written, the moved file reads as it was
/// written: the same pages, the same panes and the same counters.
#[test]
fn a_moved_file_reads_back_the_same_after_another_reload() {
    let first = opened(RUNS_MIXED);
    let text = first.to_text().unwrap();
    let (again, retired) = Pages::read_text(&text).unwrap();
    assert!(!retired, "nothing is left to move");
    let again = Pages::initial(Some(again));
    assert_eq!(again.views(), first.views());
    assert_eq!(again.next_page_id(), first.next_page_id());
    assert_eq!(again.get("page-2").unwrap().next_node_id(), 20);
    assert_eq!(again.get("page-3").unwrap().next_node_id(), 10);
}

/// Pages whose one pane holds the Runs place's tabs with others: one that
/// showed a retired cache tab, which leaves the run transcript beside it
/// shown; one showing the Analytics tab it held already beside the Runs
/// list; one showing the board with the Runs list hidden.
const RUNS_SHOWN: &str = r#"{
  "pages": true,
  "views": [
    {"name": "page-2", "template": "Blank", "customized": true,
     "root": {"type": "pane", "id": 3, "component": "session_cache",
              "tabs": ["analytics", "run_transcript", "session_cache"]}},
    {"name": "page-3", "template": "Blank", "customized": true,
     "root": {"type": "pane", "id": 3, "component": "analytics", "tabs": ["runs", "analytics"]}},
    {"name": "page-4", "template": "Blank", "customized": true,
     "root": {"type": "pane", "id": 3, "component": "board", "tabs": ["board", "runs"]}}
  ]
}"#;

/// A window can choose Analytics even when the page itself defaults to Runs.
/// The two tabs become a single pane, but the window's choice still wins.
#[test]
fn an_explicit_analytics_choice_beats_a_runs_default_when_the_tabs_merge() {
    let text = RUNS_SHOWN.replace(
        r#""component": "analytics", "tabs": ["runs", "analytics"]"#,
        r#""component": "runs", "tabs": ["runs", "analytics"]"#,
    );
    assert_ne!(text, RUNS_SHOWN);
    let pages = opened(&text);
    assert!(pages.starts_on_retired_runs("page-3", None));
    let record: WindowRecord = serde_json::from_str(
        r#"{"page": "page-3", "choices": {"page-3": {"tabs": {"3": "analytics"}}}}"#,
    )
    .unwrap();
    let restored = record.restore(&pages, &crate::wire::fleet::Fleet::default());
    assert!(!pages.starts_on_retired_runs("page-3", restored.choices.get("page-3")));
}

/// A window starts on what the Runs place showed only where the tab it
/// shows was one of that place's: by the pane's own tab, or by the tab the
/// window chose, never by a hidden tab, an Analytics tab the file named
/// itself or another page.
#[test]
fn a_window_starts_on_the_runs_place_only_where_its_shown_tab_was_one_of_its_tabs() {
    use crate::views::PageChoices;
    let pages = opened(RUNS_SHOWN);
    let chose = |tab: &str| -> PageChoices {
        serde_json::from_str(&format!(r#"{{"tabs": {{"3": "{tab}"}}}}"#)).unwrap()
    };
    // The last tab, a cache, went; the run transcript just before it shows,
    // as Analytics, one tab with the Analytics tab beside it. A blank page
    // saved without a group takes its panes into one.
    assert_eq!(
        pages.get("page-2").unwrap().root,
        group(4, "", pane(3, Component::Analytics, &[]))
    );
    assert!(pages.starts_on_retired_runs("page-2", None));
    assert!(!pages.starts_on_retired_runs("page-3", None));
    assert!(pages.starts_on_retired_runs("page-3", Some(&chose("runs"))));
    assert!(!pages.starts_on_retired_runs("page-3", Some(&chose("analytics"))));
    assert!(!pages.starts_on_retired_runs("page-4", None));
    assert!(pages.starts_on_retired_runs("page-4", Some(&chose("runs"))));
    assert!(!pages.starts_on_retired_runs("page-4", Some(&chose("board"))));
    assert!(!pages.starts_on_retired_runs("Runs", None));
    assert!(!pages.starts_on_retired_runs("Fleet", None));
    // A window file's choice of the Runs list on the page whose two tabs
    // became one still says where the window starts once restored.
    let record: WindowRecord = serde_json::from_str(
        r#"{"page": "page-3", "choices": {"page-3": {"tabs": {"3": "runs"}}}}"#,
    )
    .unwrap();
    let record = record.restore(&pages, &crate::wire::fleet::Fleet::default());
    assert!(pages.starts_on_retired_runs("page-3", record.choices.get("page-3")));
    let record: WindowRecord = serde_json::from_str(
        r#"{"page": "page-3", "choices": {"page-3": {"tabs": {"3": "analytics"}}}}"#,
    )
    .unwrap();
    let record = record.restore(&pages, &crate::wire::fleet::Fleet::default());
    assert!(!pages.starts_on_retired_runs("page-3", record.choices.get("page-3")));
}
