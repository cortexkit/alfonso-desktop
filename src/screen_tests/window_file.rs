//! Saved windows as a start restores them. A two-record snapshot goes
//! through the registration the real start uses, after the window file has
//! chosen it: both windows share the one app state and its pages, and the
//! second outlives the first and opens a third. A picture run opens one
//! window and writes neither file, and the first record's Alfonso is in
//! place before any group is filled.

use alfonso_core::menus::PaneAction;
use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::placement::{WindowRecord, WindowRecords};
use alfonso_core::views::Pages;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};

use crate::placement::{Opening, Save, WindowFile};
use crate::state::{App, OPTIONS, Options};

/// The second saved window's key, as the start names it.
const SECOND: &str = "window-2";

/// Two windows as a window file saves them: the first on Focus with
/// nothing of its own, the second on Transcripts with a narrow rail on
/// every workspace.
const FIXTURE: &str = r#"{"windows": [
    {"page": "Focus"},
    {"page": "Transcripts", "rail_open": false, "scope": null}
]}"#;

fn fixture() -> Vec<WindowRecord> {
    serde_json::from_str::<WindowRecords>(FIXTURE)
        .unwrap()
        .windows
}

fn sample() -> Options {
    let options = Options {
        sample: true,
        ..Options::default()
    };
    // Every window test asks for the sample, and the first to run sets it.
    let _ = OPTIONS.set(options.clone());
    options
}

/// A run whose window file chose `records`, started as the real start
/// starts one, saving to `folder`.
fn started(folder: &Folder, records: Vec<WindowRecord>) -> Runtime<App> {
    sample();
    let file = WindowFile::chosen(Some(&folder.0), records);
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = app.headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt
}

/// Runs `act` as a handler of the open window `key`.
fn in_window<R>(rt: &mut Runtime<App>, key: &str, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
    rt.with_window(key, |window| {
        let mut out = None;
        window.update(|s, tx| {
            assert_eq!(tx.window_key(), Some(key), "the handler ran in its window");
            out = Some(act(s, tx));
        });
        out.expect("the handler ran")
    })
    .unwrap_or_else(|| panic!("no window {key:?} is open"))
}

/// Each open window's number and the page it shows, in registration order.
fn shown(s: &App) -> Vec<(u64, String)> {
    s.windows
        .numbered()
        .map(|(number, window)| (number, window.pages.shown.clone()))
        .collect()
}

fn split_first_pane(s: &mut App, tx: &mut Tx) {
    let pane = s.page_of(tx.window_key()).root.panes()[0].0;
    crate::layout_mode::pane_action(s, pane, PaneAction::SplitRight, tx);
}

/// The page of each record the window file holds, in order.
fn saved_pages(folder: &Folder) -> Vec<String> {
    WindowRecords::read(Some(&folder.0), |line| panic!("{line}"))
        .windows
        .into_iter()
        .map(|record| record.page)
        .collect()
}

#[test]
fn a_two_record_snapshot_opens_two_windows_over_one_app_and_the_second_outlives_the_first() {
    let folder = Folder::new("fixture");
    let mut rt = started(&folder, fixture());
    assert_eq!(rt.shared_window_keys(), [SECOND]);
    assert_eq!(
        shown(&rt.state),
        [(1, "Focus".to_owned()), (2, "Transcripts".to_owned())],
        "the windows are registered in record order"
    );
    let second = rt.state.windows.get(Some(SECOND));
    assert!(!*second.rail_open);
    assert_eq!(
        *second.rail_list,
        RailList::default(),
        "the second shows every workspace"
    );
    assert_eq!(
        rt.state.window_place.last_used(),
        Some(1),
        "the first window holds the keyboard"
    );

    // Handlers in both windows reach the one Data.
    let mut first_data = 0;
    rt.update(|s, _| first_data = std::ptr::addr_of!(s.data) as usize);
    let second_data = in_window(&mut rt, SECOND, |s, _| std::ptr::addr_of!(s.data) as usize);
    assert_eq!(first_data, second_data);

    // A layout edit in either window shows in the other.
    let panes = rt.state.view_of(None).root.panes().len();
    in_window(&mut rt, SECOND, |s, tx| {
        s.open_view("Focus", tx);
        split_first_pane(s, tx);
    });
    assert_eq!(rt.state.view_of(None).root.panes().len(), panes + 1);
    rt.update(split_first_pane);
    assert_eq!(rt.state.view_of(Some(SECOND)).root.panes().len(), panes + 2);

    // The first window closes by itself: its state and record go, and the
    // second is the first window from then on. The second's change of page
    // is saved by its next frame.
    rt.update(crate::placement::close_or_quit);
    assert_eq!(shown(&rt.state), [(2, "Focus".to_owned())]);
    assert_eq!(saved_pages(&folder), ["Transcripts"]);
    rt.with_window(SECOND, |window| window.frame(1.));
    rt.update(|s, _| s.window_place.finish_writes());
    assert_eq!(saved_pages(&folder), ["Focus"]);

    // The second changes page and opens a third, which saves its own.
    in_window(&mut rt, SECOND, |s, tx| s.open_view("Transcripts", tx));
    let third = in_window(&mut rt, SECOND, |s, tx| {
        let record = WindowRecord {
            page: "Transcripts".into(),
            ..WindowRecord::default()
        };
        crate::windows::open(s, tx, record, Opening::anywhere())
    });
    assert_eq!(rt.shared_window_keys(), [SECOND, third.as_str()]);
    assert_eq!(
        shown(&rt.state),
        [(2, "Transcripts".to_owned()), (3, "Transcripts".to_owned())]
    );
    in_window(&mut rt, &third, |s, tx| s.open_view("Focus", tx));
    rt.with_window(&third, |window| window.frame(2.));
    rt.update(|s, _| s.window_place.finish_writes());
    assert_eq!(saved_pages(&folder), ["Transcripts", "Focus"]);
}

/// Frames both windows of a started run until each has laid out its rail,
/// so each knows the room its line shares.
fn rails_measured(rt: &mut Runtime<App>) {
    for _ in 0..120 {
        let both = rt.state.windows.first().rail_split.measured()
            && rt.state.windows.get(Some(SECOND)).rail_split.measured();
        if both {
            return;
        }
        rt.frame(1. / 60.);
        rt.with_window(SECOND, |window| window.frame(1. / 60.));
    }
    panic!("a window never laid out its rail");
}

/// The rail's line is window chrome, as the rail's width is: ⌥↓ in one
/// window gives that window's Alfonsos a row and leaves the other window's
/// line where it was, and a start puts each window's line back where that
/// window left it.
#[test]
fn each_window_keeps_its_own_rail_line_across_a_start() {
    let folder = Folder::new("rail-line");
    let mut rt = started(&folder, fixture());
    rails_measured(&mut rt);
    assert_eq!(rt.state.windows.first().rail_split.rows, None);
    assert_eq!(rt.state.windows.get(Some(SECOND)).rail_split.rows, None);

    let down = KeyEvent {
        key: Key::Down,
        mods: Mods {
            alt: true,
            ..Mods::default()
        },
    };
    in_window(&mut rt, SECOND, |s, tx| {
        crate::rail::split::key(s, &down, tx)
    });
    let moved = rt.state.windows.get(Some(SECOND)).rail_split.rows;
    assert!(moved.is_some(), "⌥↓ moved the second window's line");
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        None,
        "the first window's line stayed where it was"
    );

    // Each window's next frame saves its record with its line.
    rt.frame(3.);
    rt.with_window(SECOND, |window| window.frame(3.));
    rt.update(|s, _| s.window_place.finish_writes());
    let records = WindowRecords::read(Some(&folder.0), |line| panic!("{line}")).windows;
    assert_eq!(records[0].rail_place_rows, Some(None));
    assert_eq!(records[1].rail_place_rows, Some(moved));
    drop(rt);

    let again = started(&folder, records);
    assert_eq!(
        again.state.windows.first().rail_split.rows,
        None,
        "the first window's line came back where it was"
    );
    assert_eq!(
        again.state.windows.get(Some(SECOND)).rail_split.rows,
        moved,
        "the second window's line came back where it was left"
    );
}

/// A settings folder for one test, removed after it.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("alfonso-window-file-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.0.join(name)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_look_only_window_with_a_saved_settings_page_writes_no_window_file() {
    let folder = Folder::new("look-only-settings-page");
    let mut records = fixture();
    records[0] = serde_json::from_value(serde_json::json!({
        "page": "Settings",
        "settings_page": "updates",
        "focus": "kept"
    }))
    .unwrap();
    WindowRecords { windows: records }.write(&folder.0).unwrap();
    let before = folder.read(alfonso_core::placement::FILE_NAME);

    let run = crate::instance::Run::classify(true, true, false, true, false);
    assert!(run.looks_only());
    let options = sample();
    let config = folder.0.clone();
    let mut rt = crate::app()
        .init(move || {
            let file = WindowFile::open(Some(&config), run.looks_only(), false, |line| {
                panic!("{line}")
            });
            App::with_windows(options, Some(&config), run, run.clock(true), file)
        })
        .headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.frame(0.);
    assert!(rt.state.windows.first().gate.looks_only());
    rt.update(|s, tx| {
        s.open_view(crate::views::SETTINGS_PLACE, tx);
        crate::panes::settings::open(s, alfonso_core::panes::settings::Page::Safety, tx);
        s.save_window_place(Save::Minute);
        let _ = crate::placement::close_requested(s, tx);
        crate::placement::close_or_quit(s, tx);
    });
    assert_eq!(
        folder.read(alfonso_core::placement::FILE_NAME),
        before,
        "a run that may only look never writes the window file"
    );
}

#[test]
fn an_alone_run_with_two_saved_windows_opens_one_and_changes_neither_file() {
    let folder = Folder::new("alone");
    WindowRecords { windows: fixture() }
        .write(&folder.0)
        .unwrap();
    std::fs::write(
        folder.0.join("views.json"),
        Pages::initial(None).to_text().unwrap(),
    )
    .unwrap();
    let (windows, views) = (
        folder.read(alfonso_core::placement::FILE_NAME),
        folder.read("views.json"),
    );
    let run = crate::instance::Run::classify(true, false, false, true, false).with_pictures(true);
    let options = sample();
    let config = folder.0.clone();
    let mut rt = crate::app()
        .init(move || {
            let file = WindowFile::open(Some(&config), run.looks_only(), true, |line| {
                panic!("{line}")
            });
            App::with_windows(options, Some(&config), run, run.clock(true), file)
        })
        .headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.frame(0.);
    assert_eq!(shown(&rt.state), [(1, "Focus".to_owned())]);
    rt.update(|s, tx| {
        // What `--alone` does once the fleet has the Alfonso, then edits
        // that save the pages and the window in an ordinary run.
        let agent = s.model.agents[0].id.clone();
        s.show_alone(agent);
        split_first_pane(s, tx);
        *s.windows.first_mut().rail_open = true;
        *s.windows.first_mut().rail_list = RailList {
            sort: Sort::Project,
            choices: vec![Choice::NoWorkspace],
        };
        crate::pages::save(s);
        s.open_view("Transcripts", tx);
        s.save_window_place(Save::Minute);
        let _ = crate::placement::close_requested(s, tx);
        crate::placement::close_or_quit(s, tx);
    });
    assert!(
        folder.read(alfonso_core::placement::FILE_NAME) == windows,
        "the picture run wrote the window file"
    );
    assert!(
        folder.read("views.json") == views,
        "the picture run wrote the views file"
    );
}

#[test]
fn the_first_records_alfonso_fills_an_empty_group_before_the_views_files() {
    let options = sample();
    let agents: Vec<String> = App::with_config(options.clone(), None, false)
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    let (from_views, from_record) = (agents[0].clone(), agents[1].clone());
    let folder = Folder::new("first-focus");
    let mut pages = Pages::initial(None);
    pages.focus = Some(from_views.clone());
    let focus = pages.get_mut("Focus").unwrap();
    let group = focus.root.groups()[0].0;
    focus.edit_root(|root| root.set_agent(group, ""));
    std::fs::write(folder.0.join("views.json"), pages.to_text().unwrap()).unwrap();
    let filled = |file: WindowFile| {
        let run = crate::instance::Run::classify(true, false, false, true, false);
        let s = App::with_windows(options.clone(), Some(&folder.0), run, run.clock(true), file);
        let (_, agent) = s.pages.get("Focus").unwrap().root.groups()[0].clone();
        (agent, String::clone(&s.windows.first().focus))
    };
    assert_eq!(
        filled(WindowFile::default()),
        (from_views.clone(), from_views),
        "without a record the views file's Fonso fills the group"
    );
    let record = WindowRecord {
        page: "Focus".into(),
        focus: Some(from_record.clone()),
        ..WindowRecord::default()
    };
    assert_eq!(
        filled(WindowFile::chosen(None, vec![record])),
        (from_record.clone(), from_record),
        "the first record's Fonso fills the group"
    );
}

/// The views an earlier build saved: a page titled Runs whose last pane
/// holds the Runs place's list and details beside the board, and the Runs
/// place itself.
const RUNS_PLACE_VIEWS: &str = r#"{
  "pages": true,
  "views": [
    {"name": "page-2", "title": "Runs", "template": "Blank", "customized": true,
     "next_node_id": 9,
     "root": {"type": "split", "axis": "row", "children": [
       {"node": {"type": "group", "id": 1, "agent": "", "root":
         {"type": "pane", "id": 2, "component": "board"}}, "size": {"fr": 600.0}},
       {"node": {"type": "pane", "id": 3, "component": "board",
                 "tabs": ["board", "runs", "run_detail"]}, "size": {"fr": 400.0}}
     ]}},
    {"name": "Runs", "root": {"type": "split", "axis": "row", "children": [
      {"node": {"type": "pane", "id": 1, "component": "runs"}, "size": {"fr": 68.0}},
      {"node": {"type": "pane", "id": 2, "component": "run_detail",
                "tabs": ["run_detail", "run_transcript"]}, "size": {"fr": 32.0}}
    ]}}
  ]
}"#;

/// An earlier build's window on its Runs place, which had chosen the run
/// details for the page's last pane.
const RUNS_PLACE_WINDOW: &str = r#"{"windows": [
    {"page": "Runs", "choices": {"page-2": {"tabs": {"3": "run_detail"}}}}
]}"#;

/// A start as the real one starts, from `folder`'s files, with a window
/// that writes them.
fn started_from(folder: &Folder) -> Runtime<App> {
    let run = crate::instance::Run::classify(true, false, false, true, false);
    let options = sample();
    let config = folder.0.clone();
    let mut rt = crate::app()
        .init(move || {
            let file = WindowFile::open(Some(&config), run.looks_only(), false, |line| {
                panic!("{line}")
            });
            App::with_windows(options, Some(&config), run, run.clock(true), file)
        })
        .headless_runtime((1440., 900.), Env::new(false, 1.));
    rt.frame(0.);
    crate::screen_tests::settle(&mut rt, 4);
    rt
}

/// A custom page can be the only window at startup. It has no Runs place
/// to select the destination on its behalf.
fn mixed_runs_start(name: &str, views: &str, choice: &str, expected: alfonso_core::analytics::Tab) {
    let folder = Folder::new(name);
    std::fs::write(folder.0.join("views.json"), views).unwrap();
    let window = RUNS_PLACE_WINDOW
        .replace("\"page\": \"Runs\"", "\"page\": \"page-2\"")
        .replace("run_detail", choice);
    std::fs::write(folder.0.join(alfonso_core::placement::FILE_NAME), window).unwrap();
    for pass in ["first", "reopened"] {
        let mut rt = started_from(&folder);
        let s = &rt.state;
        assert_eq!(shown(s), [(1, "page-2".into())]);
        assert_eq!(s.pages.get("page-2").unwrap().title(), "Runs");
        let expected_pane = if choice == "board" {
            crate::views::Component::Board
        } else {
            crate::views::Component::Analytics
        };
        assert!(
            s.windows
                .first()
                .view
                .root
                .panes()
                .iter()
                .any(|(id, component)| *id == 3 && *component == expected_pane),
            "{pass}: {:?}",
            s.windows.first().view.root.panes()
        );
        assert_eq!(s.data.analytics.tab, expected, "{pass} start on {choice}");
        rt.update(|s, _| s.save_window_place(Save::Minute));
    }
}

#[test]
fn a_mixed_layout_starting_on_a_run_tab_opens_the_runs_not_the_overview() {
    mixed_runs_start(
        "run-tab",
        RUNS_PLACE_VIEWS,
        "run_detail",
        alfonso_core::analytics::Tab::Runs,
    );
}

#[test]
fn a_mixed_layout_starting_on_a_standalone_transcript_opens_the_runs() {
    let mut file: serde_json::Value = serde_json::from_str(RUNS_PLACE_VIEWS).unwrap();
    let pane = &mut file["views"][0]["root"]["children"][1]["node"];
    assert_eq!(pane["id"], 3);
    pane["component"] = "run_transcript".into();
    pane.as_object_mut().unwrap().remove("tabs");
    mixed_runs_start(
        "run-standalone",
        &file.to_string(),
        "run_transcript",
        alfonso_core::analytics::Tab::Runs,
    );
}

#[test]
fn a_hidden_runs_tab_and_the_custom_title_do_not_switch_analytics() {
    mixed_runs_start(
        "run-hidden",
        RUNS_PLACE_VIEWS,
        "board",
        alfonso_core::analytics::Tab::default(),
    );
}

/// A window an earlier build saved on its Runs place opens Analytics on
/// its Runs tab, with no step back to the place this build doesn't have;
/// the page holding the Runs place's tabs shows Analytics in their place,
/// keeps its title, and the window's choice of the run details is a choice
/// of Analytics. The files are written without that place's names, and a
/// second start opens the same way.
#[test]
fn a_window_on_the_runs_place_opens_analytics_on_runs_and_again_after_another_start() {
    use crate::views::Component;
    use alfonso_core::analytics::Tab;

    let folder = Folder::new("runs-place");
    std::fs::write(folder.0.join("views.json"), RUNS_PLACE_VIEWS).unwrap();
    std::fs::write(
        folder.0.join(alfonso_core::placement::FILE_NAME),
        RUNS_PLACE_WINDOW,
    )
    .unwrap();
    for start in ["first", "second"] {
        let mut rt = started_from(&folder);
        let s = &rt.state;
        assert_eq!(shown(s), [(1, "Analytics".to_owned())], "{start} start");
        assert_eq!(s.data.analytics.tab, Tab::Runs, "{start} start");
        assert!(s.pages.get("Runs").is_none(), "{start} start");
        assert!(!s.can_go(crate::state::FIRST, false), "{start} start");
        let page = s.pages.get("page-2").expect("the page stays");
        assert_eq!(
            page.title(),
            "Runs",
            "{start} start: a title is no component"
        );
        assert_eq!(
            page.root.tabs_of(3),
            [Component::Board, Component::Analytics],
            "{start} start"
        );
        assert_eq!(page.next_node_id(), 9, "{start} start");
        let choices = s.windows.first().pages.choices.get("page-2");
        assert_eq!(
            choices.and_then(|choices| choices.shown_tab(&page.root, 3)),
            Some(Component::Analytics),
            "{start} start: the window's own tab"
        );
        // The page and back again: Back returns to Analytics on Runs.
        rt.update(|s, tx| s.press_view("page-2", tx));
        crate::screen_tests::settle(&mut rt, 2);
        assert!(rt.state.can_go(crate::state::FIRST, false), "{start} start");
        rt.update(|s, tx| s.go(false, tx));
        crate::screen_tests::settle(&mut rt, 2);
        assert_eq!(shown(&rt.state), [(1, "Analytics".to_owned())]);
        assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
        rt.update(|s, _| s.save_window_place(Save::Minute));
        rt.update(|s, _| s.window_place.finish_writes());
        for file in ["views.json", alfonso_core::placement::FILE_NAME] {
            let text = String::from_utf8(folder.read(file)).unwrap();
            for name in ["\"runs\"", "run_detail", "run_transcript", "\"Runs\":"] {
                assert!(!text.contains(name), "{start} start: {file} names {name}");
            }
        }
        let windows = String::from_utf8(folder.read(alfonso_core::placement::FILE_NAME)).unwrap();
        assert!(!windows.contains("\"page\": \"Runs\""), "{windows}");
        let choices =
            String::from_utf8(folder.read(alfonso_core::analytics::CHOICES_FILE)).unwrap();
        assert!(choices.contains("\"later_tab\": \"runs\""), "{choices}");
    }
}

/// Both tabs become a single pane. The window explicitly chose Analytics,
/// so the default of Runs must not replace the person's saved Scores tab.
#[test]
fn a_window_that_chose_analytics_over_runs_keeps_scores_after_the_tabs_merge() {
    use alfonso_core::analytics::{CHOICES_FILE, Tab};
    let folder = Folder::new("analytics-over-runs");
    let mut views: serde_json::Value = serde_json::from_str(RUNS_PLACE_VIEWS).unwrap();
    let pane = &mut views["views"][0]["root"]["children"][1]["node"];
    assert_eq!(pane["id"], 3);
    pane["component"] = "runs".into();
    pane["tabs"] = serde_json::json!(["runs", "analytics"]);
    std::fs::write(folder.0.join("views.json"), views.to_string()).unwrap();
    std::fs::write(
        folder.0.join(alfonso_core::placement::FILE_NAME),
        r#"{"windows":[{"page":"page-2","choices":{"page-2":{"tabs":{"3":"analytics"}}}}]}"#,
    )
    .unwrap();
    std::fs::write(folder.0.join(CHOICES_FILE), r#"{"tab":"scores"}"#).unwrap();
    for pass in ["first", "second"] {
        let mut rt = started_from(&folder);
        let s = &rt.state;
        assert_eq!(shown(s), [(1, "page-2".into())]);
        let root = &s.windows.first().view.root;
        assert!(
            root.panes()
                .contains(&(3, crate::views::Component::Analytics))
        );
        assert_eq!(s.data.analytics.tab, Tab::Scores, "{pass} launch");
        rt.update(|s, _| s.save_window_place(Save::Minute));
    }
}

/// A window that chose the Analytics tab its page held beside the Runs
/// place's list keeps the Analytics tab it saved, Scores, at both starts:
/// what it shows was never the Runs place's. With a second window on the
/// same page that chose the list, a window does start on Runs, and the tab
/// every window shares opens there at both starts.
#[test]
fn an_analytics_tab_beside_the_runs_list_keeps_its_saved_tab_unless_a_window_starts_on_runs() {
    use alfonso_core::analytics::{CHOICES_FILE, Tab};
    use alfonso_core::placement::FILE_NAME;

    use crate::views::Component;

    let views = RUNS_PLACE_VIEWS.replace(
        r#""tabs": ["board", "runs", "run_detail"]"#,
        r#""tabs": ["board", "analytics", "runs"]"#,
    );
    assert_ne!(views, RUNS_PLACE_VIEWS);
    let chose = |tab: &str| {
        format!(r#"{{"page": "page-2", "choices": {{"page-2": {{"tabs": {{"3": "{tab}"}}}}}}}}"#)
    };
    for (name, windows, expected) in [
        ("analytics-kept", vec![chose("analytics")], Tab::Scores),
        (
            "analytics-and-runs",
            vec![chose("analytics"), chose("runs")],
            Tab::Runs,
        ),
    ] {
        let folder = Folder::new(name);
        std::fs::write(folder.0.join("views.json"), &views).unwrap();
        let file = format!(r#"{{"windows": [{}]}}"#, windows.join(","));
        std::fs::write(folder.0.join(FILE_NAME), file).unwrap();
        std::fs::write(folder.0.join(CHOICES_FILE), r#"{"tab": "scores"}"#).unwrap();
        for start in ["first", "second"] {
            let mut rt = started_from(&folder);
            let s = &rt.state;
            let pages = shown(s);
            assert_eq!(pages.len(), windows.len(), "{name}, {start} start");
            assert!(
                pages.iter().all(|(_, page)| page == "page-2"),
                "{name}, {start} start: {pages:?}"
            );
            for (number, _) in pages {
                let window = s.windows.numbered().find(|(n, _)| *n == number).unwrap().1;
                assert!(
                    window
                        .view
                        .root
                        .panes()
                        .contains(&(3, Component::Analytics)),
                    "{name}, {start} start: window {number} shows Analytics"
                );
            }
            assert_eq!(s.data.analytics.tab, expected, "{name}, {start} start");
            rt.update(|s, _| s.save_window_place(Save::Minute));
        }
    }
}

/// A window file an earlier build wrote, which kept each window's one
/// workspace under `scope`: the first record names a workspace no Alfonso
/// is in, the second every workspace by explicit null, and the third saved
/// neither key. The views file, written by this build, lists one project by
/// project.
const LEGACY_RECORDS: &str = r#"{"windows": [
    {"page": "Focus", "scope": "gone-workspace", "rail_open": true},
    {"page": "Transcripts", "scope": null},
    {"page": "Fleet"}
]}"#;

/// The views file's list for [`LEGACY_RECORDS`]: nothing like the default.
fn views_list() -> RailList {
    RailList {
        sort: Sort::Project,
        choices: vec![Choice::Project("p-views".into())],
    }
}

/// The app an ordinary start makes from the window file and the views file
/// in `folder`, with no window on screen yet and the fleet's identities not
/// read: a save then is as early as one can be.
fn opened_from(folder: &Folder) -> App {
    let options = sample();
    let run = crate::instance::Run::classify(true, false, false, true, false);
    let file = WindowFile::open(Some(&folder.0), run.looks_only(), false, |line| {
        panic!("{line}")
    });
    App::with_windows(options, Some(&folder.0), run, run.clock(true), file)
}

fn lists(s: &App) -> Vec<RailList> {
    s.windows
        .iter()
        .map(|window| RailList::clone(&window.rail_list))
        .collect()
}

#[test]
fn an_earlier_builds_window_file_opens_each_list_and_is_written_back_with_rail_list() {
    let folder = Folder::new("legacy-lists");
    let mut pages = Pages::initial(None);
    pages.set_rail_list(views_list());
    std::fs::write(folder.0.join("views.json"), pages.to_text().unwrap()).unwrap();
    let file = folder.0.join(alfonso_core::placement::FILE_NAME);
    std::fs::write(&file, LEGACY_RECORDS).unwrap();

    let mut s = opened_from(&folder);
    let gone = RailList {
        sort: Sort::Asks,
        choices: vec![Choice::Workspace("gone-workspace".into())],
    };
    let expected = [gone, RailList::default(), views_list()];
    assert_eq!(
        lists(&s),
        expected,
        "a workspace no Fonso is in stays chosen, null is every workspace, \
         and a record with neither key takes the views file's list"
    );
    assert!(!s.data.fleet.read, "no identity list has arrived");

    // The minute tick saves every window: each record now holds its list
    // under `rail_list`, and none writes `scope`.
    crate::windows::save(&mut s, Save::Minute);
    s.window_place.finish_writes();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("\"scope\""), "a record wrote scope: {text}");
    let saved: Vec<_> = WindowRecords::read(Some(&folder.0), |line| panic!("{line}"))
        .windows
        .into_iter()
        .map(|record| (record.page, record.rail_list))
        .collect();
    assert_eq!(
        saved,
        [
            ("Focus".to_owned(), Some(expected[0].clone())),
            ("Transcripts".to_owned(), Some(expected[1].clone())),
            ("Fleet".to_owned(), Some(expected[2].clone())),
        ]
    );
    drop(s);

    // The next start opens the same lists from the rewritten file.
    assert_eq!(lists(&opened_from(&folder)), expected);

    // With no record at all, the first window takes the views file's list.
    std::fs::remove_file(&file).unwrap();
    assert_eq!(lists(&opened_from(&folder)), [views_list()]);
}

/// Alfonso closes to be opened again after CortexKit restarted, and the next
/// copy starts from what it left in `folder`.
fn opens_again(folder: &Folder, mut rt: Runtime<App>) -> Runtime<App> {
    use crate::module_health::recovery::restarted::tests::{quits, restart, rests, state};
    let asked = restart(&mut rt);
    rests(&mut rt);
    asked.answer(Some(&state("nothing")));
    // No time passes, so no frame comes after the one that quits.
    for _ in 0..4 {
        rt.frame(0.);
    }
    assert!(quits(&rt));
    rt.update(crate::placement::quit);
    drop(rt);
    let mut rt = started_from(folder);
    rt.window_focus(true);
    crate::screen_tests::settle(&mut rt, 4);
    rt
}

/// The person is in the window, as the system says once it is in front.
fn in_front(folder: &Folder) -> Runtime<App> {
    let mut rt = started_from(folder);
    rt.window_focus(true);
    crate::screen_tests::settle(&mut rt, 2);
    rt
}

fn draft(rt: &Runtime<App>, agent: &str) -> String {
    rt.state.composer(agent).unwrap().draft.text.clone()
}

/// Whoever writes on after a pause doesn't see that the window is a new one.
#[test]
fn the_message_box_has_the_keyboard_again_with_its_caret_after_alfonso_reopened_itself() {
    use crate::screen_tests::{focus_message_box, press_key, press_text};
    let folder = Folder::new("keyboard-back");
    let mut rt = in_front(&folder);
    let agent = focus_message_box(&mut rt);
    press_text(&mut rt, "Dear Ada, our club");
    for _ in 0..4 {
        press_key(&mut rt, Key::Left);
    }
    let mut rt = opens_again(&folder, rt);
    press_text(&mut rt, "garden ");
    assert_eq!(draft(&rt, &agent), "Dear Ada, our garden club");
    assert!(rt.state.windows.first().reopened.is_none());

    // Only that one start does so.
    rt.update(|s, _| s.save_window_place(Save::Minute));
    rt.update(|s, _| s.window_place.finish_writes());
    let text = String::from_utf8(folder.read(alfonso_core::placement::FILE_NAME)).unwrap();
    assert!(!text.contains("keyboard"), "{text}");
}

/// With no box to go back to, nothing has the keyboard. Letters typed on
/// blindly do nothing, though they are the window's commands once the person
/// has turned to it.
#[test]
fn letters_typed_into_the_window_that_just_opened_run_no_command() {
    use crate::screen_tests::{click, focus_message_box, keyboard_at, press_key, press_text};
    let letters_shown = |rt: &Runtime<App>| *rt.state.windows.first().pane_letters;
    // The box is gone, or its window wasn't the one the person was in.
    for gone in [true, false] {
        for way in ["a key that moves the keyboard", "a press"] {
            let folder = Folder::new(&format!("blind-{gone}-{}", way.len()));
            let mut rt = in_front(&folder);
            focus_message_box(&mut rt);
            if gone {
                rt.update(|s, tx| s.open_view("Fleet", tx));
            } else {
                rt.window_focus(false);
            }
            let mut rt = opens_again(&folder, rt);
            assert_eq!(keyboard_at(&rt), None, "{way}");
            let page = rt.state.windows.first().pages.shown.clone();
            for letter in ["]", "s", "?", " ", "k"] {
                press_text(&mut rt, letter);
                press_key(&mut rt, Key::Enter);
                crate::screen_tests::settle(&mut rt, 1);
                let window = rt.state.windows.first();
                assert_eq!(window.pages.shown, page, "{letter:?} left the page");
                assert!(window.dialog.is_none(), "{letter:?} opened a dialog");
                assert!(!letters_shown(&rt), "{letter:?} showed the panes' letters");
                assert_eq!(keyboard_at(&rt), None, "{letter:?} moved the keyboard");
            }
            if way == "a press" {
                // On bare ground, where it does nothing else.
                let bar = crate::screen_tests::rect_of(&rt, "status").unwrap();
                click(&mut rt, bar);
            } else {
                press_key(&mut rt, Key::Tab);
            }
            crate::screen_tests::settle(&mut rt, 1);
            assert!(rt.state.windows.first().reopened.is_none(), "{way}");
            press_text(&mut rt, "]");
            crate::screen_tests::settle(&mut rt, 1);
            let now = &rt.state.windows.first().pages.shown;
            assert_ne!(*now, page, "after {way} letters mean something again");
        }
    }
}

/// A new version opens after a press on Restart in a dialog, so the keyboard
/// goes back to where it was before that dialog.
#[test]
fn a_restart_the_person_pressed_gives_the_keyboard_back_past_its_dialog() {
    use crate::module_health::recovery::restarted::tests::{Asked, quits, state};
    use crate::screen_tests::{click, focus_message_box, press_text, rect_of, settle};
    let folder = Folder::new("restart-pressed");
    let mut rt = in_front(&folder);
    let mut asked = None;
    rt.update(|s, tx| {
        crate::panes::settings::restart_page(s);
        s.open_view("Focus", tx);
        asked = Some(Asked::stand_in(s));
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    let asked = asked.unwrap();
    settle(&mut rt, 3);
    let agent = focus_message_box(&mut rt);
    press_text(&mut rt, "Half a sen");
    settle(&mut rt, 2);
    rt.update(crate::dialog::restart::open);
    settle(&mut rt, 3);
    let restart = rect_of(&rt, crate::dialog::restart::RESTART).expect("the question");
    click(&mut rt, restart);
    settle(&mut rt, 3);
    let mut started = state("started");
    started["version"] = "0.1.1".into();
    asked.answer(Some(&started));
    settle(&mut rt, 3);
    assert!(quits(&rt));
    rt.update(crate::placement::quit);
    drop(rt);
    let mut rt = in_front(&folder);
    settle(&mut rt, 2);
    press_text(&mut rt, "tence");
    assert_eq!(draft(&rt, &agent), "Half a sentence");
}

/// The system gives the keyboard to the window the person was in, also where
/// another one opens first.
#[test]
fn the_window_the_person_was_in_is_the_one_used_last_after_alfonso_reopened() {
    let folder = Folder::new("window-back");
    let mut records = fixture();
    records[1].keyboard = Some(alfonso_core::placement::KeyboardLeft {
        active: true,
        field: None,
    });
    let rt = started(&folder, records);
    assert_eq!(rt.state.window_place.last_used(), Some(2));
    assert!(rt.state.windows.get(Some(SECOND)).reopened.is_some());
    assert!(rt.state.windows.first().reopened.is_none());
}

/// Rune opens no window minimized, so one that was is minimized as soon as it
/// is there, and only where Alfonso opens behind the person's program.
#[test]
fn a_window_that_was_minimized_is_again_where_alfonso_opens_behind() {
    sample();
    for active in [false, true] {
        let note = serde_json::json!({"at_ms": 0, "active": active, "minimized": [1]});
        let left = serde_json::from_value(note).unwrap();
        let file = WindowFile::chosen(None, fixture()).follows(Some(left));
        let app = crate::placement::start(crate::app(), file, &[], false);
        let mut rt = app.headless_runtime((1440., 900.), Env::new(false, 1.));
        rt.frame(0.);
        let waits = |rt: &Runtime<App>, number| rt.state.window_place.is_to_minimize(number);
        assert!(!waits(&rt, 1));
        assert_eq!(waits(&rt, 2), !active);
        rt.with_window(SECOND, |window| {
            window.frame(0.);
        })
        .expect("the second window is open");
        assert!(!waits(&rt, 2), "it is asked for once");
    }
}
