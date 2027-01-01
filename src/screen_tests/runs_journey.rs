//! Runs from end to end with the controls a person uses: Show runs from
//! Explore, the filters, a run's detail and its transcript, then Back to
//! where the visit began, with the keyboard where it was after each layer
//! closes. Then a window that only looks, and a daemon out of reach.

use alfonso_core::analytics::Tab;
use alfonso_core::analytics::runs::filters::{Group, Pick};
use alfonso_core::analytics::runs::live;
use alfonso_core::wire::analytics::report::{Grouping, report};
use alfonso_core::wire::runs::v2::{
    Detail, ExecutionKey, Filter, ListPage, Query, Range, Read, Work,
};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{click, go_in_history, labelled, rect_of, settle, window_of};
use crate::dialog::{run_detail, run_transcript};
use crate::holder::pane_key;
use crate::panes::analytics::explore::show_runs_key;
use crate::panes::analytics::runs::{about_key, try_again_key};
use crate::panes::analytics::runs_filters::{self as bar, APPLY_KEY};
use crate::panes::analytics::runs_scenes::{
    self, MASON_RANGE, PAID_FIRST, RECORDED, detail_key, recorded_list,
};
use crate::shown::{Change, ShownBy};
use crate::source::runs_tab;
use crate::state::{App, FIRST, WindowId};
use crate::views::Component;

const SIZE: (f32, f32) = (1280., 800.);

/// The search field of an open filter picker.
const FIND: &str = "analytics-runs-filter-find";

#[test]
fn an_empty_filtered_result_explains_how_to_get_the_runs_back() {
    for size in super::runs_frames::SIZES {
        let mut rt = super::nothing_touches::scene("runs-state-none", size, None);
        let pane = pane_of(&rt);
        assert!(in_sight(&rt, "No runs match these filters"), "{size:?}");
        assert!(in_sight(&rt, "Try another work type or runner."));
        let before = runs_tab::window(&rt.state, rt.state.windows.first_id()).unwrap();
        assert_eq!(before.filter().runner.len(), 1);
        assert_eq!(before.filter().work.len(), 1);
        let key = crate::panes::analytics::runs::clear_filters_key(pane);
        press_on(&mut rt, &key);
        let after = runs_tab::window(&rt.state, rt.state.windows.first_id()).unwrap();
        assert_eq!(
            after.filter(),
            &alfonso_core::wire::runs::v2::Filter::default()
        );
        // The page stands as it was until the runs have been read.
        assert!(in_sight(&rt, "No runs match these filters"));
        let first = rt.state.windows.first_id();
        let day = runs_scenes::day_page(&rt.state);
        rt.update(move |s, _| runs_tab::notice_with_page(s, first, &day));
        settle(&mut rt, 3);
        assert!(!in_sight(&rt, "No runs match these filters"));
        assert!(rect_of(&rt, &key).is_none());
    }
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

/// Holds Explore's recorded table of models by Alfonso under the key
/// Explore asks for over the dates shown, as a read would answer it.
fn hold_explore(s: &mut App) {
    let at = crate::panes::analytics::at(s);
    let held = &mut s.data.analytics;
    held.explore = Some((Grouping::Model, Grouping::Alfonso));
    let shown = held.tab;
    held.tab = Tab::Explore;
    let key = held.wanted().pop().expect("Explore's table");
    held.tab = shown;
    if held.reports.get(&key).is_some() {
        return;
    }
    let table = report(include_bytes!(
        "../../fixtures/analytics-reads-v4/attribution-alfonso-model.json"
    ))
    .expect("the recorded table");
    let ask = held.reports.begin(&key, at, "UTC").expect("a new read");
    held.reports.apply(&ask, Ok(table));
}

/// Runs listing Spending Tracker's recorded worker and Mason job over the
/// two days their replies were read over, this computer's step feed
/// naming their runs, and Explore's table held for the same days, with the
/// keyboard on the pane.
fn recorded(rt: &mut Runtime<App>) -> u64 {
    rt.update(|s, _| {
        runs_scenes::recorded_runs(s, &[PAID_FIRST, MASON_RANGE]);
        runs_scenes::recorded_steps(s);
        hold_explore(s);
    });
    settle(rt, 4);
    let pane = pane_of(rt);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
    pane
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn typed(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Text(words.into()));
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether `words` are drawn where the window shows them.
fn in_sight(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words) && e.visible[3] > 0.)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.focused)
        .and_then(|e| e.key)
}

fn runs(rt: &Runtime<App>) -> &live::Window {
    let s = &rt.state;
    runs_tab::window(s, s.windows.first_id()).expect("the window's Runs")
}

fn selected(rt: &Runtime<App>) -> Option<ExecutionKey> {
    runs(rt).listing()?.selected().cloned()
}

/// What Analytics shares with every tab, which no step inside Runs moves:
/// the tab, the dates, Explore's steps down and its pick.
fn shared(rt: &Runtime<App>) -> String {
    let held = &rt.state.data.analytics;
    format!("{:?}", (held.tab, held.span, held.filters(), &held.picked))
}

/// Brings every window's Runs up to what it shows, as the live poll does,
/// and answers each first page due with `body`. Returns what each page
/// asked, and how many reads of rows were due beside them.
fn read(rt: &mut Runtime<App>, body: &[u8]) -> (Vec<(WindowId, Query)>, usize) {
    let mut asked = Vec::new();
    let mut rows = 0;
    rt.update(|s, _| {
        let sights: Vec<_> = s
            .windows
            .ids()
            .into_iter()
            .map(|id| (id, runs_tab::sight(s, id)))
            .collect();
        ShownBy::apply(&mut s.data.runs_tab, |held| {
            let mut changed = held.live.sync(sights, Some(0));
            for (window, read) in held.live.reads() {
                match read {
                    Read::Page(ticket, request) => {
                        asked.push((window, request.query.clone()));
                        let page = ListPage::decode(body, &request.query);
                        held.live.apply_page(&window, ticket, page);
                        changed.push(window);
                    }
                    Read::Rows(..) => rows += 1,
                }
            }
            Change::Keys(changed)
        });
    });
    settle(rt, 3);
    (asked, rows)
}

/// Answers the detail read due now with the recorded reply `body`, and
/// returns the execution it asked about over which dates.
fn answer_detail(rt: &mut Runtime<App>, body: &'static [u8]) -> (ExecutionKey, Option<Range>) {
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    assert_eq!(taken.len(), 1, "one read of the detail");
    let (window, ticket, request) = taken.pop().expect("the detail read");
    let asked = (request.key.clone(), request.range);
    let reply = Detail::decode(body, &request.key, request.range);
    rt.update(move |s, _| runs_tab::answer_detail(s, window, ticket, reply));
    settle(rt, 3);
    asked
}

fn detail_open(rt: &Runtime<App>) -> bool {
    run_detail::opened(&rt.state, FIRST).is_some()
}

fn reader_open(rt: &Runtime<App>) -> bool {
    run_transcript::opened(&rt.state, FIRST).is_some()
}

/// Opens the menu from Open transcript and picks the run labelled `label`.
fn pick_run(rt: &mut Runtime<App>, label: &str) {
    press_on(rt, run_transcript::OPEN_KEY);
    let rect = labelled(rt, label).unwrap_or_else(|| panic!("{label} is in the menu"));
    click(rt, rect);
    settle(rt, 3);
}

/// The worker's chat, read as the reader reads it, brought to where the
/// worker's second run begins.
fn hold_chat(rt: &mut Runtime<App>) {
    rt.update(|s, _| runs_scenes::hold_worker_session(s));
    settle(rt, 30);
}

/// Where the worker's second run begins: the reply the step feed names.
const SECOND_RUN_BEGINS: &str = "Part 7 of the calendar layout is checked: it fits at every width.";

/// The key bar's hints, in their order: each key and what it does.
fn hints(rt: &Runtime<App>) -> Vec<(String, String)> {
    let elements = rt.elements();
    (0..)
        .map_while(|at| {
            let [x, y, w, h] = rect_of(rt, &format!("status-hint-{at}"))?;
            let mut words: Vec<_> = elements
                .iter()
                .filter(|e| !e.exiting && e.text.is_some())
                .filter(|e| {
                    let [ex, ey, ew, eh] = e.rect;
                    ex >= x - 0.5
                        && ey >= y - 0.5
                        && ex + ew <= x + w + 0.5
                        && ey + eh <= y + h + 0.5
                })
                .map(|e| (e.rect[0], e.text.clone().unwrap_or_default()))
                .collect();
            words.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut words = words.into_iter().map(|(_, words)| words);
            Some((words.next()?, words.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

/// The six tabs read in their order across the pane, each with its digit inside it,
/// and the key bar names the Runs keys, in their order, ending with the six tabs'
/// digits.
fn assert_tabs_and_hints(rt: &Runtime<App>, pane: u64) {
    let tabs = [
        ("Overview", "1"),
        ("Explore", "2"),
        ("Runs", "3"),
        ("Plans and quota", "4"),
        ("Scores", "5"),
        ("Budgets", "6"),
    ];
    let mut left = f32::MIN;
    for (at, (label, digit)) in tabs.into_iter().enumerate() {
        let key = format!("analytics-{pane}-tab-{at}");
        let tab = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
            .unwrap_or_else(|| panic!("tab {at}"));
        assert_eq!(tab.label.as_deref(), Some(label));
        let [x, y, w, h] = tab.rect;
        assert!(x > left, "{label} stands after the tab before it");
        left = x;
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.text.as_deref() == Some(digit)
                && e.rect[0] >= x
                && e.rect[0] + e.rect[2] <= x + w + 0.5
                && e.rect[1] >= y
                && e.rect[1] + e.rect[3] <= y + h + 0.5),
            "{label} shows {digit}"
        );
    }
    let shown = hints(rt);
    let pictured = [
        ("\u{2191}\u{2193}", "Run"),
        (alfonso_core::input::RETURN, "Open details"),
        ("f", "Filters"),
        ("1 2 3 4 5 6", "Tab"),
    ];
    let found: Vec<usize> = pictured
        .iter()
        .map(|(key, what)| {
            shown
                .iter()
                .position(|(held_key, held)| held_key == key && held == what)
                .unwrap_or_else(|| panic!("the key bar names {key} {what}: {shown:?}"))
        })
        .collect();
    assert!(
        found.is_sorted() && found.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "the Runs keys stand together in their order: {shown:?}"
    );
}

#[test]
fn explore_show_runs_filters_detail_transcript_and_back_with_the_controls_a_person_uses() {
    let mut rt = window_of(SIZE);
    let pane = recorded(&mut rt);
    let paid = detail_key(PAID_FIRST);
    let both = recorded_list(&[PAID_FIRST, MASON_RANGE]);
    assert_tabs_and_hints(&rt, pane);
    crate::gate::take_attempted();

    // Show runs carries over Explore's dates and its default scope: usage
    // inside CortexKit, even when the whole table is selected.
    typed(&mut rt, "2");
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    let origin = shared(&rt);
    press_on(&mut rt, &show_runs_key(pane));
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    let (asked, _) = read(&mut rt, &both);
    assert_eq!(asked.len(), 1, "one read of the list");
    let query = &asked[0].1;
    assert_eq!(query.filter, Filter::default());
    assert!(!query.include_unmanaged);
    assert_eq!(query.range, RECORDED, "the dates Explore showed");
    assert!(shows(&rt, "2 runs"));
    let unfiltered = shared(&rt);

    // f opens the first filter's picker with the keyboard in its search;
    // typing there and Esc move nothing, and the keyboard goes back to
    // the filter's button.
    typed(&mut rt, "f");
    assert_eq!(
        rt.state.windows.get(FIRST).runs_filter.group(pane),
        Some(Group::Workspace)
    );
    assert_eq!(focused(&rt).as_deref(), Some(FIND));
    typed(&mut rt, "c");
    press(&mut rt, Key::Escape);
    assert!(!bar::is_open(&rt.state, FIRST));
    assert_eq!(
        focused(&rt),
        Some(bar::button_key(pane, Group::Workspace)),
        "Esc gives the keyboard back to the filter's button"
    );
    assert_eq!(runs(&rt).filter(), &Filter::default());
    assert_eq!(shared(&rt), unfiltered);

    // The Work type picker by its button: Mason, then Apply.
    let mason = Pick::Work(Work {
        workload: "mason".into(),
        task: None,
    });
    press_on(&mut rt, &bar::button_key(pane, Group::Work));
    press_on(&mut rt, &bar::choice_key(&mason));
    press_on(&mut rt, APPLY_KEY);
    assert!(!bar::is_open(&rt.state, FIRST));
    assert_eq!(focused(&rt), Some(bar::button_key(pane, Group::Work)));
    let (asked, _) = read(&mut rt, &both);
    assert_eq!(asked.len(), 1, "one read for the new filters");
    assert_eq!(asked[0].1.filter.work.len(), 1);
    assert_eq!(asked[0].1.filter.work[0].workload, "mason");
    assert!(rect_of(&rt, &bar::chip_key(pane, &mason)).is_some());
    assert_eq!(shared(&rt), unfiltered, "filters never touch Explore");

    // The figures popover opens from its control and Esc closes it.
    let before = focused(&rt);
    press_on(&mut rt, &about_key(pane));
    assert!(crate::panes::analytics::runs::about_open(&rt.state, FIRST));
    press(&mut rt, Key::Escape);
    assert!(!crate::panes::analytics::runs::about_open(&rt.state, FIRST));
    assert!(
        focused(&rt) == before || focused(&rt) == Some(about_key(pane)),
        "the keyboard goes back: {:?}",
        focused(&rt)
    );

    // ↑ and ↓ pick a run; Return opens its detail, read over the list's
    // dates.
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(paid.clone()));
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(detail_key(MASON_RANGE)));
    press(&mut rt, Key::Up);
    assert_eq!(selected(&rt), Some(paid.clone()));
    press(&mut rt, Key::Enter);
    assert!(detail_open(&rt));
    assert_eq!(
        answer_detail(&mut rt, PAID_FIRST),
        (paid.clone(), Some(RECORDED))
    );

    // Open transcript offers the worker's two runs; Esc closes the menu
    // and gives the keyboard back to Open transcript.
    press_on(&mut rt, run_transcript::OPEN_KEY);
    assert!(rt.state.windows.get(FIRST).menu.is_some());
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.get(FIRST).menu.is_none());
    assert!(detail_open(&rt), "Esc closed only the menu");
    assert_eq!(focused(&rt).as_deref(), Some(run_transcript::OPEN_KEY));

    // The second run's transcript, read only, at its own first message.
    pick_run(&mut rt, "Run 2 \u{b7} Model Runner");
    assert!(reader_open(&rt));
    hold_chat(&mut rt);
    let (subject, chat) =
        run_transcript::shown_chat(&rt.state, FIRST).expect("the reader shows a chat");
    assert!(
        subject.read_only(),
        "a run's transcript can't be written to"
    );
    assert_eq!(chat, ("broca".to_owned(), "sample-job-session".to_owned()));
    assert!(in_sight(&rt, SECOND_RUN_BEGINS));

    // Back retraces the visit: the transcript returns to the detail, the
    // detail to the list, and the list, by the filters before Apply, to
    // Explore as it was left.
    go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(!reader_open(&rt) && detail_open(&rt), "Back to the detail");
    assert_eq!(focused(&rt).as_deref(), Some(run_transcript::OPEN_KEY));
    go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(
        rt.state.windows.get(FIRST).dialog.is_none(),
        "Back to the list"
    );
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(selected(&rt), Some(paid.clone()));
    assert_eq!(focused(&rt), Some(pane_key(pane)));
    let mut steps = 0;
    while rt.state.data.analytics.tab == Tab::Runs && steps < 4 {
        go_in_history(&mut rt, false);
        settle(&mut rt, 3);
        steps += 1;
        assert!(
            rt.state.windows.get(FIRST).dialog.is_none(),
            "Back from the list reopens no layer"
        );
    }
    assert_eq!(shared(&rt), origin, "Back returns to Explore as it was");

    // Forward to Runs again, then Esc backs out one layer at a time, and
    // the keyboard goes back to what opened each.
    go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    read(&mut rt, &both);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    if selected(&rt).is_none() {
        press(&mut rt, Key::Down);
    }
    assert_eq!(selected(&rt), Some(paid.clone()));
    press(&mut rt, Key::Enter);
    answer_detail(&mut rt, PAID_FIRST);
    let returned = shared(&rt);
    pick_run(&mut rt, "Run 2 \u{b7} Model Runner");
    hold_chat(&mut rt);
    assert!(reader_open(&rt));
    press(&mut rt, Key::Escape);
    assert!(!reader_open(&rt) && detail_open(&rt));
    assert_eq!(focused(&rt).as_deref(), Some(run_transcript::OPEN_KEY));
    press(&mut rt, Key::Escape);
    assert!(!detail_open(&rt));
    assert_eq!(focused(&rt), Some(pane_key(pane)));
    assert_eq!(selected(&rt), Some(paid), "the run stays picked");
    assert_eq!(shared(&rt), returned, "closing moved nothing shared");

    // Nothing in all of it was a write.
    assert!(
        crate::gate::take_attempted().is_empty(),
        "nothing went to the gate"
    );
}

/// A window a script drives only looks: it reads Runs and every key and
/// press there works, its reads are the only requests, its transcript is
/// read only, and its choices are never saved.
#[test]
fn a_window_that_only_looks_reads_and_moves_through_runs_but_saves_nothing() {
    use alfonso_core::analytics::CHOICES_FILE;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::state::Options;

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "alfonso-runs-looks-only-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let _ = crate::state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let config = folder.clone();
    let mut rt = crate::app()
        .init(move || {
            let options = Options {
                sample: true,
                ..Options::default()
            };
            let mut s = App::with_config(options, Some(&config), true);
            s.windows.first_mut().gate.look_only();
            s
        })
        .headless_runtime(SIZE, rune::Env::new(false, 1.));
    rt.frame(0.);
    assert!(rt.state.windows.first().gate.looks_only());
    let pane = recorded(&mut rt);
    crate::gate::take_attempted();
    let both = recorded_list(&[PAID_FIRST, MASON_RANGE]);

    // It reads, as any window showing Runs does.
    let first = rt.state.windows.first_id();
    assert!(matches!(
        runs_tab::sights(&rt.state).as_slice(),
        [(window, live::Sight::Shown(Ok(_)))] if *window == first
    ));

    // The tabs, the filters and their Apply.
    typed(&mut rt, "1");
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    typed(&mut rt, "3");
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    read(&mut rt, &both);
    typed(&mut rt, "f");
    assert!(bar::is_open(&rt.state, FIRST));
    press(&mut rt, Key::Escape);
    let running = Pick::Status(alfonso_core::wire::runs::v2::Status::Running);
    press_on(&mut rt, &bar::button_key(pane, Group::Status));
    press_on(&mut rt, &bar::choice_key(&running));
    press_on(&mut rt, APPLY_KEY);
    let (asked, _) = read(&mut rt, &both);
    assert_eq!(asked.len(), 1, "Apply reads the list once");
    assert_eq!(asked[0].1.filter.status.len(), 1);
    press_on(&mut rt, &bar::chip_key(pane, &running));
    let (asked, _) = read(&mut rt, &both);
    assert_eq!(asked.len(), 1);

    // A run's detail, read when Return opens it, and its transcript.
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(answer_detail(&mut rt, PAID_FIRST).0, detail_key(PAID_FIRST));
    pick_run(&mut rt, "Run 2 \u{b7} Model Runner");
    hold_chat(&mut rt);
    let (subject, _) = run_transcript::shown_chat(&rt.state, FIRST).expect("the reader");
    assert!(subject.read_only());
    assert!(in_sight(&rt, SECOND_RUN_BEGINS));
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.get(FIRST).dialog.is_none());

    // Nothing went to the gate, and a tab it changed by its digit was not
    // saved, where a window a person uses saves it.
    assert!(crate::gate::take_attempted().is_empty());
    let saved = folder.join(CHOICES_FILE);
    let change_tab = |rt: &mut Runtime<App>| {
        rt.update(|s, _| crate::panes::analytics::keep_changed(s, FIRST));
        typed(rt, "1");
        rt.update(|s, _| crate::panes::analytics::keep_changed(s, FIRST));
    };
    change_tab(&mut rt);
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    assert!(
        !saved.exists(),
        "a window that only looks saved its choices"
    );
    let config = folder.clone();
    let mut used = crate::app()
        .init(move || {
            let options = Options {
                sample: true,
                ..Options::default()
            };
            App::with_config(options, Some(&config), false)
        })
        .headless_runtime(SIZE, rune::Env::new(false, 1.));
    used.frame(0.);
    recorded(&mut used);
    change_tab(&mut used);
    assert!(saved.exists(), "a window a person uses saves the tab");
    std::fs::remove_dir_all(&folder).ok();
}

/// Whether a read of the list's first page is due in any window, as the
/// live poll would send it now. Reads of rows already shown are left due.
fn page_due(rt: &mut Runtime<App>) -> bool {
    let mut due = false;
    rt.update(|s, _| {
        let sights: Vec<_> = s
            .windows
            .ids()
            .into_iter()
            .map(|id| (id, runs_tab::sight(s, id)))
            .collect();
        let held = ShownBy::quiet(&mut s.data.runs_tab);
        held.live.sync(sights, Some(0));
        due = held
            .live
            .reads()
            .into_iter()
            .any(|(_, read)| matches!(read, Read::Page(..)));
    });
    due
}

/// With the daemon out of reach, a first read that failed says so and
/// offers Try again, and a refresh that failed keeps the list it had and
/// says so apart. Neither is sent again on its own. Try again, a notice
/// from the watch once it is back, and new filters each read afresh, and
/// rows read for other filters are never shown as the new filters' rows.
#[test]
fn an_unreachable_daemon_keeps_what_was_read_and_reads_again_only_when_asked() {
    let both = recorded_list(&[PAID_FIRST, MASON_RANGE]);

    // The first read failed: no list, its own words, and Try again.
    let mut rt = window_of(SIZE);
    rt.update(|s, _| runs_scenes::failed(s));
    settle(&mut rt, 4);
    let pane = pane_of(&rt);
    assert!(shows(&rt, live::READ_FAILED));
    assert!(!shows(&rt, live::UPDATE_FAILED));
    assert!(!page_due(&mut rt), "the failed read is not sent again");
    // Navigation still works: the tabs and the filters.
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    typed(&mut rt, "1");
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    typed(&mut rt, "3");
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    typed(&mut rt, "f");
    assert!(bar::is_open(&rt.state, FIRST));
    press(&mut rt, Key::Escape);
    press_on(&mut rt, &try_again_key(pane));
    let (asked, _) = read(&mut rt, &both);
    assert_eq!(asked.len(), 1, "Try again reads once");
    assert!(!shows(&rt, live::READ_FAILED));

    // A refresh failed: the list read before stays, with its own words.
    let mut rt = window_of(SIZE);
    rt.update(|s, _| runs_scenes::update_failed(s));
    settle(&mut rt, 4);
    let pane = pane_of(&rt);
    assert!(shows(&rt, live::UPDATE_FAILED));
    assert!(!shows(&rt, live::READ_FAILED));
    assert!(shows(&rt, "12 runs"), "the list read before stays");
    assert!(rect_of(&rt, &try_again_key(pane)).is_some());
    assert!(!page_due(&mut rt), "the failed refresh is not sent again");

    // A held run's detail still opens; that is a read of its own.
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(detail_open(&rt));
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    assert_eq!(taken.len(), 1, "the detail is read when opened");
    press(&mut rt, Key::Escape);
    assert!(!detail_open(&rt));
    assert!(shows(&rt, live::UPDATE_FAILED), "still said");

    // Once the watch is back, its notice reads the list afresh.
    let first = rt.state.windows.first_id();
    let day = runs_scenes::day_page(&rt.state);
    rt.update(move |s, _| runs_tab::notice_with_page(s, first, &day));
    settle(&mut rt, 3);
    assert!(!shows(&rt, live::UPDATE_FAILED), "the fresh page answered");
    assert!(shows(&rt, "12 runs"));

    // New filters are a new query. The rows read for the old one stay where
    // they are until its answer replaces them.
    let running = Filter {
        status: vec![alfonso_core::wire::runs::v2::Status::Running],
        ..Filter::default()
    };
    rt.update(move |s, _| runs_tab::edit(s, first, |runs| runs.apply(running)));
    settle(&mut rt, 2);
    assert!(shows(&rt, "12 runs"), "the page was emptied for the read");
    assert!(page_due(&mut rt), "the new filters are read");
}
