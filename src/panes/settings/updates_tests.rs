//! Settings' Updates page and the title bar's Updates entry, drawn from
//! sample facts whose presses are only written down: where the page is
//! listed and how keys and presses reach it, what each state shows, the
//! one action each button hands on, and how the title bar and the page fit
//! the reference window sizes.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::settings::updates::{
    self as facts, Action, Computer, PackageUpdate, Ready, Section, Skipped, Updates,
};

use super::edits::{enter, focus, wait_for};
use super::*;
use crate::panes::settings::scenes::updates::{self as sample_updates, install};
use crate::panes::settings::updates_page::{
    Part, divider_key, foot_key, piece_key, refresh_key, row_key,
};
use crate::shell::UPDATES_TRIGGER;
use crate::ui::scale::{S2, S8, UPDATES_REFRESH};

/// The reference window sizes.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn ctrl() -> Mods {
    Mods {
        ctrl: true,
        ..Mods::default()
    }
}

fn shown_page(rt: &Runtime<App>) -> Page {
    rt.state.windows.first().panes.settings.page.clone()
}

/// Gives the window `updates` as its source of updates, and the list its
/// presses are written to.
fn give(rt: &mut Runtime<App>, updates: Updates) -> Rc<RefCell<Vec<Action>>> {
    let mut pressed = None;
    rt.update(|s, _| pressed = Some(install(s, updates)));
    settle(rt, 3);
    pressed.unwrap()
}

/// A window on Settings' Updates page with `updates`, checked just now.
fn on_updates(
    size: (f32, f32),
    updates: fn(Option<i64>) -> Updates,
) -> (Runtime<App>, Rc<RefCell<Vec<Action>>>) {
    let mut rt = window_of(size);
    let now = rt.state.model.now;
    let pressed = give(&mut rt, updates(Some(now)));
    rt.update(shell_open);
    wait_for(&mut rt, |rt| has(rt, facts::THIS_COMPUTER));
    (rt, pressed)
}

fn shell_open(s: &mut App, tx: &mut Tx) {
    crate::shell::open_updates(s, tx);
}

/// The facts the window's source of updates holds.
fn now_facts(rt: &Runtime<App>) -> Updates {
    rt.state.data.updates.as_ref().unwrap().facts.clone()
}

/// The key of the button at the end of row `i` of section `part`.
fn button(rt: &Runtime<App>, part: Part, i: usize) -> String {
    row_key(
        pane_id(&rt.state),
        part,
        &part.shown(&now_facts(rt)).rows[i],
    )
}

/// The key of the button under This computer's updates.
fn foot(rt: &Runtime<App>) -> String {
    let facts = now_facts(rt);
    foot_key(
        pane_id(&rt.state),
        &Part::Computer.shown(&facts).rows,
        &Part::Skipped.shown(&facts).rows,
    )
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

#[path = "updates_tests/automatic.rs"]
mod automatic;
#[path = "updates_tests/update_all.rs"]
mod update_all;

#[test]
fn only_the_live_desktop_starts_a_shared_updates_report() {
    use crate::instance::Run;
    let desktop = Run::classify(false, false, false, false, false);
    for run in [
        Run::classify(true, false, false, false, false),
        Run::classify(false, true, false, false, false),
        Run::classify(false, false, true, false, false),
        Run::classify(false, false, false, true, false),
        Run::classify(false, false, false, false, true),
        desktop.with_pictures(true),
    ] {
        assert!(UpdatesSource::desktop(run).is_none());
    }
    let source = UpdatesSource::desktop(desktop).unwrap();
    assert!(matches!(source.facts.computer, Section::Checking));
    assert!(matches!(source.facts.catalog, Section::Checking));
    assert!(source.facts.checked_at.is_none());
    assert!(!source.facts.title_entry());
    assert!(source.record.is_none());
}

#[test]
fn a_desktop_report_has_notes_package_review_upgrade_and_restart() {
    use crate::instance::Run;
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| {
            *s.data.updates =
                UpdatesSource::desktop(Run::classify(false, false, false, false, false));
        });
        settle(&mut rt, 3);
        assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
        rt.update(shell_open);
        wait_for(&mut rt, |rt| has(rt, facts::CHECKING));
        let pane = pane_id(&rt.state);
        assert!(rect_of(&rt, &refresh_key(pane)).is_some());
        change(&mut rt, sample_updates::together(None));
        wait_for(&mut rt, |rt| rect_of(rt, UPDATES_TRIGGER).is_some());
        assert!(has(&rt, "Alfonso 0.1.1 is ready"));
        assert!(has(&rt, facts::RELEASE_NOTES));
        assert!(has(&rt, facts::REVIEW_UPDATE));
        assert!(has(&rt, facts::RESTART));
        assert!(has(&rt, facts::RESTART_LATER));
        assert!(has(&rt, facts::UPDATE_THIS_COMPUTER));
        assert!(rect_of(&rt, &foot(&rt)).is_some());
        assert!(rect_of(&rt, &button(&rt, Part::Computer, 0)).is_some());
        assert!(rect_of(&rt, &button(&rt, Part::Computer, 1)).is_some());
        change(&mut rt, sample_updates::current(None));
        wait_for(&mut rt, |rt| has(rt, facts::UP_TO_DATE));
        assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
        assert!(!has(&rt, facts::RELEASE_NOTES));
    }
}

#[test]
fn automatic_updates_need_a_fresh_press_after_the_fleet_changes_at_position_zero() {
    use crate::source::catalog_reads::stand_in_offers;
    use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
    use alfonso_core::wire::{Op, projects::update_check};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let log = calls.clone();
    let inventory = |fleet: &str, number| {
        let body = json!({"result":{"packages":[],"auto_updates":{
            "fleet":fleet.repeat(32),"on":false,"log_position":0
        }}});
        Projection::from_read(
            update_check::installed_reply(&serde_json::to_vec(&body).unwrap()).unwrap(),
            DiscoveryStamp {
                generation: 1,
                target: "local:1".into(),
                accepted_read: number,
            },
            Freshness::Current,
        )
    };
    let (mut rt, _) = on_updates((980., 640.), |_| Updates {
        checked_at: None,
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(Vec::new()),
    });
    let pane = pane_id(&rt.state);
    // Each read of another fleet's switch is shown under a new token, whose
    // serial names the box the control stands in.
    let switch = |serial: u64| format!("automatic-{pane}-{serial}");
    let read = |s: &mut App, fleet: &str, number| {
        let offers = inventory(fleet, number);
        let body = json!({"result":{"packages":[],"auto_updates":{
            "fleet":fleet.repeat(32),"on":false,"log_position":0
        }}});
        let setting = update_check::installed_reply(&serde_json::to_vec(&body).unwrap())
            .unwrap()
            .automatic;
        stand_in_offers(s, |held| *held = Some(offers));
        crate::source::catalog_reads::stand_in_switch(s, setting);
    };
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.data.cloud_catalog.calls = Some(Arc::new(move |request| {
            assert_eq!(request.op(), Op::CatalogAutoUpdatesSet);
            log.lock().unwrap().push(request.params().clone());
            Err(subc_client_rs::CallError::Module(
                subc_protocol::ErrorBody::new("setting_changed", ""),
            ))
        }));
        read(s, "a", 1);
    });
    settle(&mut rt, 3);
    assert!(has(&rt, "Automatic package updates"));
    let before = rect_of(&rt, &switch(0)).unwrap();
    let [x, y, w, h] = before;
    assert!(x >= 0. && y >= 0. && x + w <= 980. && y + h <= 640.);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| read(s, "b", 2));
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, &switch(1)), Some(before));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(calls.lock().unwrap().is_empty());
    hit(&mut rt, &switch(1));
    let sent = calls.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["expect_fleet"], "b".repeat(32));
    assert_eq!(sent[0]["expect_log_position"], 0);
    assert_eq!(sent[0]["on"], true);
    assert!(!sent[0]["request_key"].as_str().unwrap().is_empty());
    drop(sent);
    wait_for(&mut rt, |rt| {
        has(rt, alfonso_core::panes::catalog::update::automatic::CHANGED)
    });
    // Nothing stands in the switch's place until the read sent after the
    // answer comes back; that read shows the same value under the same key.
    assert!(rect_of(&rt, &switch(1)).is_none());
    rt.update(|s, _| read(s, "b", 3));
    settle(&mut rt, 3);
    assert!(has(
        &rt,
        alfonso_core::panes::catalog::update::automatic::CHANGED
    ));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    enter(&mut rt, &format!("automatic-{pane}"));
    assert_eq!(calls.lock().unwrap().len(), 1);
}

/// A new check can return the same offer. Releasing the mouse after the
/// refresh must not open the new review, even if the label hasn't changed.
#[test]
fn settings_reviews_the_exact_offer_only_after_a_fresh_press() {
    use crate::source::catalog_reads::stand_in_offers;
    use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
    use alfonso_core::wire::{
        Op,
        projects::{kinds, update_check},
    };
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    const FLOW: &str = "@example/flow-board-tidy";
    let (mut rt, recorded) = on_updates((980., 640.), |_| Updates {
        checked_at: None,
        computer: Section::Known(Computer::default()),
        catalog: Section::Incomplete(vec![PackageUpdate {
            name: "Board tidy".into(),
            package: FLOW.into(),
            from: "1.0.0".into(),
            to: "1.0.1".into(),
        }]),
    });
    let inventory = serde_json::to_vec(&json!({"result": {
        "packages":[{"kind":"flow","name":FLOW,"version":"1.0.0","pinned":true,"selected":true,
            "here":"active","publisher":{"scope":"@example"},"used_by":{"agents":[],"projects":[]},"update":{"version":"1.0.1"}}],
        "updates":{"checked_at_ms":700,"complete":false}
    }})).unwrap();
    let reading = |number| {
        Projection::from_read(
            update_check::installed_reply(&inventory).unwrap(),
            DiscoveryStamp {
                generation: 1,
                target: "local:1".into(),
                accepted_read: number,
            },
            Freshness::Current,
        )
    };
    let calls = Arc::new(Mutex::new(Vec::<(Op, Value)>::new()));
    let log = calls.clone();
    let body = inventory.clone();
    rt.update(|s, _| {
        let held = &mut *s.data.cloud_catalog;
        held.installed = Some(kinds::Answer::Read(
            kinds::installed_reply(&inventory).unwrap(),
        ));
        held.fetch = Some(Arc::new(|_| Err("offline".into())));
        held.calls = Some(Arc::new(move |request| {
            log.lock()
                .unwrap()
                .push((request.op(), request.params().clone()));
            match request.op() {
                Op::CatalogInstalled => Ok(body.clone()),
                Op::CatalogReviewPrepare => Err(subc_client_rs::CallError::NotSent("test".into())),
                op => panic!("unexpected call {op:?}"),
            }
        }));
        stand_in_offers(s, |held| *held = Some(reading(1)));
    });
    settle(&mut rt, 3);
    let key = button(&rt, Part::Catalog, 0);
    let before = rect_of(&rt, &key).unwrap();
    let [x, y, w, h] = before;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| stand_in_offers(s, |held| *held = Some(reading(2))));
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, &key), Some(before));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(calls.lock().unwrap().is_empty());
    assert!(recorded.borrow().is_empty());
    hit(&mut rt, &key);
    wait_for(&mut rt, |_| {
        calls
            .lock()
            .unwrap()
            .iter()
            .any(|(op, _)| *op == Op::CatalogReviewPrepare)
    });
    let sent = calls.lock().unwrap();
    let prepares: Vec<_> = sent
        .iter()
        .filter(|(op, _)| *op == Op::CatalogReviewPrepare)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        prepares,
        [json!({"change":{"update":{"name":FLOW,"version":"1.0.1"}},"review":"v2"})]
    );
    assert!(recorded.borrow().is_empty());
}

/// A review from Settings needs its own live installed list. No other
/// window or Catalog pane is open to keep that list current here.
#[test]
fn the_update_review_reads_its_installed_version_with_only_settings_open() {
    use crate::panes::catalog::{review, review_scenes::IN_USE};
    use crate::source::catalog_reads::review_facts;
    use alfonso_core::panes::catalog::review::Operation;
    use alfonso_core::wire::{Op, cloud_catalog::browse::Package};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    const FLOW: &str = "@example/flow-board-tidy";
    let (mut rt, _) = on_updates((1280., 800.), |_| Updates {
        checked_at: None,
        computer: Section::Known(Computer::default()),
        catalog: Section::Known(vec![PackageUpdate {
            name: "Board tidy".into(),
            package: FLOW.into(),
            from: "1.0.0".into(),
            to: "2.0.0".into(),
        }]),
    });
    let pane = pane_id(&rt.state);
    let key = button(&rt, Part::Catalog, 0);
    let control = key.clone();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let calls = sent.clone();
    rt.update(move |s, _| {
        let package: Package = serde_json::from_value(json!({
            "name":FLOW, "kind":"flow", "latest_version":"2.0.0", "summary":"Board tidy",
            "published_at":"2026-12-01T10:00:00Z", "first_party":false
        })).unwrap();
        let records: Vec<Value> = serde_json::from_str(IN_USE).unwrap();
        let record = records.into_iter().find(|r| r["case"] == "app-prepare-two-users").unwrap();
        let expected: Value = serde_json::from_str(record["request_bytes"].as_str().unwrap()).unwrap();
        let held = crate::shown::Shown::quiet(&mut s.data.cloud_catalog);
        held.fetch = Some(Arc::new(|_| Err("offline".into())));
        held.calls = Some(Arc::new(move |request| {
            let op = request.op();
            calls.lock().unwrap().push(op);
            match op {
                Op::CatalogReviewPrepare => {
                    let body: Value = serde_json::from_slice(&request.body()).unwrap();
                    assert_eq!(body["params"], expected["params"]);
                    Ok(crate::panes::catalog::review_scenes::compared_update(IN_USE,"app-prepare-two-users"))
                }
                Op::CatalogInstalled => Ok(serde_json::to_vec(&json!({"result":{"packages":[{
                    "kind":"flow", "name": FLOW,"version":"1.0.0", "selected":true, "pinned":true,
                    "here":"active", "publisher":{"scope":"@example"}, "used_by":{"agents":[],"projects":[]}
                }]}})).unwrap()),
                _ => panic!("unexpected request {op:?}"),
            }
        }));
        s.data.updates.as_mut().unwrap().record = Some(Rc::new(move |s, action, tx| {
            assert_eq!(action, Action::ReviewUpdate {package: FLOW.into(), from:"1.0.0".into(), to:"2.0.0".into()});
            review::open(s, pane, control.clone(), &package, Operation::Update, tx);
        }));
    });
    settle(&mut rt, 3);
    assert!(sent.lock().unwrap().is_empty());
    hit(&mut rt, &key);
    // The disabled button is already drawn while the review is loading.
    // The review and installed list may arrive in different frames.
    wait_for(&mut rt, |rt| {
        review_facts(&rt.state.data.cloud_catalog).1
            && review::opened(&rt.state, rt.state.windows.first_id()).is_some_and(|opened| {
                opened.dialog.reviewed().is_some() || opened.dialog.ending().is_some()
            })
    });
    assert_eq!(
        *sent.lock().unwrap(),
        [Op::CatalogReviewPrepare, Op::CatalogInstalled]
    );
    assert!(review_facts(&rt.state.data.cloud_catalog).1);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some(review::INSTALL) && !e.disabled),
        "Review on {:?}, inventory {:?}, visible text: {:?}",
        review_facts(&rt.state.data.cloud_catalog),
        rt.state.data.cloud_catalog.installed,
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
    );
    push(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    assert_eq!(shown_page(&rt), Page::Updates);
    assert!(!review_facts(&rt.state.data.cloud_catalog).1);
    assert_eq!(sent.lock().unwrap().len(), 2);
}

/// How many drawn words read `words`.
fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(words) && !e.exiting)
        .count()
}

/// The page lists Updates right after Setup only while the app has a
/// source of updates, and the list, Ctrl+Tab, the search and the window's
/// history all reach it as they reach Setup.
#[test]
fn updates_is_listed_after_setup_only_with_a_source_and_every_way_reaches_it() {
    let mut rt = window();
    modules(&mut rt);
    let pane = pane_id(&rt.state);
    let entry = nav_key(pane, &Page::Updates);
    assert!(rect_of(&rt, &entry).is_none());
    // With no source, a press left over opens nothing.
    rt.update(|s, tx| go(s, pane, Page::Updates, tx));
    settle(&mut rt, 2);
    assert_eq!(shown_page(&rt), Page::Appearance);

    let pressed = give(&mut rt, sample_updates::current(None));
    let setup = rect_of(&rt, &nav_key(pane, &Page::Setup)).expect("Setup is listed");
    let listed = rect_of(&rt, &entry).expect("Updates is listed");
    assert!(
        (listed[1] - (setup[1] + setup[3])).abs() <= S2 + 0.5,
        "Updates follows Setup: {setup:?} then {listed:?}"
    );
    assert!(has(&rt, rules::MODULES_HEADING));
    assert!(top_of(&rt, rules::MODULES_HEADING).unwrap() > listed[1]);

    // Ctrl+Tab steps from Setup onto Updates and back.
    rt.update(|s, tx| go(s, pane, Page::Setup, tx));
    settle(&mut rt, 3);
    press(&mut rt, Key::Tab, ctrl());
    assert_eq!(shown_page(&rt), Page::Updates);
    press(
        &mut rt,
        Key::Tab,
        Mods {
            shift: true,
            ..ctrl()
        },
    );
    assert_eq!(shown_page(&rt), Page::Setup);

    // A press on the entry opens the page, a step in the window's history.
    hit(&mut rt, &entry);
    assert_eq!(shown_page(&rt), Page::Updates);
    assert!(has(&rt, facts::THIS_COMPUTER));
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 4);
    assert_eq!(shown_page(&rt), Page::Setup);
    rt.update(|s, tx| s.go(true, tx));
    settle(&mut rt, 4);
    assert_eq!(shown_page(&rt), Page::Updates);

    // The search finds it by its name, and Return opens it.
    rt.update(|s, tx| go(s, pane, Page::Appearance, tx));
    settle(&mut rt, 3);
    focus(&mut rt, &search_key(pane));
    for letter in "updates".chars() {
        push(&mut rt, Key::Text(letter.to_string()));
    }
    wait_for(&mut rt, |rt| {
        rect_of(
            rt,
            &crate::panes::settings::pages::list_key(pane_id(&rt.state), "search"),
        )
        .is_some()
    });
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        shown_page(rt) == Page::Updates && has(rt, facts::THIS_COMPUTER)
    });
    assert!(
        pressed.borrow().is_empty(),
        "opening the page presses nothing"
    );
}

/// The folded list of pages, as a narrow pane shows it, lists Updates
/// after Setup and opens it.
#[test]
fn the_folded_list_of_pages_lists_updates_after_setup() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        install(s, sample_updates::current(None));
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        s.windows.first_mut().panes.settings.page = Page::Appearance;
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    assert!(
        rect_of(&rt, &nav_key(pane, &Page::Setup)).is_none(),
        "a 980 point window folds the list"
    );
    enter(&mut rt, &toolbar::pages_key(pane));
    wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
    let panel = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "option" && e.visible[3] > 0.)
        .filter(|e| e.rect[0] >= panel[0] && e.rect[0] + e.rect[2] <= panel[0] + panel[2])
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let pair = rows
        .windows(2)
        .find(|two| two[0].label.as_deref() == Some(rules::SETUP_TITLE))
        .unwrap_or_else(|| panic!("{:?}", rows.iter().map(|e| &e.label).collect::<Vec<_>>()));
    assert_eq!(
        pair[1].label.as_deref(),
        Some(facts::TITLE),
        "right after Setup"
    );
    let key = pair[1].key.as_deref().unwrap();
    assert!(rt.accessibility_action(key, rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(shown_page(&rt), Page::Updates);
}

/// Each state the page draws, in the words it shows then, with one button
/// for each action and nothing pressable where nothing can be done.
#[test]
fn the_page_says_each_state_in_its_words_and_offers_only_its_actions() {
    let (rt, _) = on_updates((1280., 800.), sample_updates::ready);
    for words in [
        facts::TITLE,
        "Last checked just now",
        facts::THIS_COMPUTER,
        "Alfonso",
        "0.1.0 \u{2192} 0.1.1  \u{b7}  Restart Alfonso to finish the update.",
        "Voice & Media",
        "1.2.0 \u{2192} 1.2.1  \u{b7}  This module will restart.",
        facts::CATALOG,
        facts::CATALOG_CAPTION,
        "CTO persona",
        "1.0.0 \u{2192} 1.0.1  \u{b7}  @cortexkit/persona-cto",
    ] {
        assert!(has(&rt, words), "the page says {words:?}");
    }
    assert_eq!(count(&rt, facts::RELEASE_NOTES), 2);
    assert!(rect_of(&rt, &foot(&rt)).is_some());
    assert!(rect_of(&rt, &button(&rt, Part::Catalog, 0)).is_some());
    // The order on the page.
    let order = [
        facts::TITLE,
        "Last checked just now",
        facts::THIS_COMPUTER,
        "Alfonso",
        "Voice & Media",
        facts::CATALOG,
        "CTO persona",
    ]
    .map(|words| top_of(&rt, words).unwrap());
    assert!(order.is_sorted(), "{order:?}");

    let (rt, _) = on_updates((1280., 800.), sample_updates::restart);
    assert!(has(&rt, "Alfonso 0.1.1 is ready"));
    assert!(has(&rt, facts::RESTART_LATER));
    assert!(has(&rt, facts::RESTART));
    assert!(!has(&rt, facts::UPDATE_THIS_COMPUTER));
    assert!(!has(&rt, facts::RELEASE_NOTES));

    let (rt, _) = on_updates((1280., 800.), sample_updates::catalog);
    assert!(has(&rt, facts::UP_TO_DATE));
    assert!(has(&rt, facts::COMPUTER_CURRENT));
    assert!(has(&rt, "CTO persona"));
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());

    // Nothing to update: both sections say so, nothing but the refresh
    // button can be pressed, and the title bar has no entry.
    let (rt, _) = on_updates((1280., 800.), sample_updates::current);
    let pane = pane_id(&rt.state);
    assert_eq!(count(&rt, facts::UP_TO_DATE), 2);
    assert!(has(&rt, facts::COMPUTER_CURRENT));
    assert!(has(&rt, facts::CATALOG_CURRENT));
    assert!(!has(&rt, facts::CATALOG_CAPTION));
    assert!(rect_of(&rt, &button(&rt, Part::Computer, 0)).is_none());
    assert!(rect_of(&rt, &button(&rt, Part::Catalog, 0)).is_none());
    assert!(rect_of(&rt, &foot(&rt)).is_none());
    assert!(rect_of(&rt, &refresh_key(pane)).is_some());
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());

    // Unread facts never read as up to date, or as checked.
    let (rt, _) = on_updates((1280., 800.), sample_updates::unavailable);
    assert_eq!(count(&rt, facts::UNAVAILABLE), 2);
    assert!(!has(&rt, facts::UP_TO_DATE));
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.starts_with("Last checked"))
    }));
    assert!(rect_of(&rt, &button(&rt, Part::Computer, 0)).is_none());
    assert!(rect_of(&rt, &foot(&rt)).is_none());
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
}

/// Every button hands on exactly the action its row names, once, by a
/// press and by the keyboard, and the refresh button is a labelled square.
#[test]
fn each_press_hands_on_exactly_its_action_once() {
    let (mut rt, pressed) = on_updates((1728., 1080.), sample_updates::ready);
    let pane = pane_id(&rt.state);
    let refresh = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(refresh_key(pane).as_str()))
        .expect("the refresh button");
    assert_eq!(refresh.role, "button");
    assert_eq!(refresh.label.as_deref(), Some(facts::CHECK_AGAIN));
    assert_eq!(refresh.help.as_deref(), Some(facts::CHECK_AGAIN));
    assert!(refresh.focusable);
    assert_eq!(
        [refresh.rect[2], refresh.rect[3]],
        [UPDATES_REFRESH, UPDATES_REFRESH]
    );
    // It ends the title's line, level with the button under the first
    // card, which ends the page's column.
    let under = rect_of(&rt, &foot(&rt)).unwrap();
    assert!((refresh.rect[0] + refresh.rect[2] - (under[0] + under[2])).abs() <= 0.5);

    for key in [
        refresh_key(pane),
        button(&rt, Part::Computer, 0),
        button(&rt, Part::Computer, 1),
        foot(&rt),
        button(&rt, Part::Catalog, 0),
    ] {
        hit(&mut rt, &key);
    }
    let release = |id: &str, from: &str, to: &str| Action::ReleaseNotes {
        id: id.into(),
        from: Some(from.into()),
        to: to.into(),
        notes: facts::Notes::from_url(&format!(
            "https://github.com/cortexkit/example/releases/tag/{id}-example"
        ))
        .unwrap(),
    };
    assert_eq!(
        *pressed.borrow(),
        [
            Action::Check,
            release("alfonso-desktop", "0.1.0", "0.1.1"),
            release("voice-media", "1.2.0", "1.2.1"),
            Action::UpdateThisComputer,
            Action::ReviewUpdate {
                package: "@cortexkit/persona-cto".into(),
                from: "1.0.0".into(),
                to: "1.0.1".into(),
            },
        ]
    );
    assert_eq!(shown_page(&rt), Page::Updates, "no press leaves the page");

    // The keyboard reaches the same buttons: Tab, then Return, each once.
    pressed.borrow_mut().clear();
    tab_to(&mut rt, &refresh_key(pane));
    push(&mut rt, Key::Enter);
    assert_eq!(*pressed.borrow(), [Action::Check], "Return on Check again");
    let review = button(&rt, Part::Catalog, 0);
    tab_to(&mut rt, &review);
    push(&mut rt, Key::Enter);
    assert_eq!(pressed.borrow().len(), 2, "Return on Review update");
    assert!(matches!(pressed.borrow()[1], Action::ReviewUpdate { .. }));

    let (mut rt, pressed) = on_updates((1728., 1080.), sample_updates::restart);
    let restart = button(&rt, Part::Computer, 0);
    hit(&mut rt, &restart);
    assert_eq!(*pressed.borrow(), [Action::RestartAlfonso]);
}

/// The title bar's entry shows only while an update can be installed or
/// waits for a restart, and a press or Return on it opens the Updates page
/// in that window alone.
#[test]
fn the_title_entry_opens_updates_in_its_own_window_only() {
    let mut rt = window_of((1440., 900.));
    assert!(
        rect_of(&rt, UPDATES_TRIGGER).is_none(),
        "no source, no entry"
    );
    give(&mut rt, sample_updates::current(None));
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
    give(&mut rt, sample_updates::unavailable(None));
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
    let pressed = give(&mut rt, sample_updates::ready(None));
    let entry = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(UPDATES_TRIGGER))
        .expect("the entry");
    assert_eq!(entry.role, "button");
    assert_eq!(entry.label.as_deref(), Some(facts::TITLE));
    // Immediately before the field that opens the command list.
    let search = rect_of(&rt, "search").unwrap();
    assert!(entry.rect[0] + entry.rect[2] <= search[0]);
    assert!(search[0] - (entry.rect[0] + entry.rect[2]) <= S8 + 0.5);

    let before = rt.state.view_of(crate::state::FIRST).id.clone();
    assert_ne!(before, crate::views::SETTINGS_PLACE);
    hit(&mut rt, UPDATES_TRIGGER);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(shown_page(&rt), Page::Updates);

    // The keyboard: while the entry holds it, Return opens the page.
    rt.update(|s, tx| s.open_view_keyed(&before, tx));
    settle(&mut rt, 3);
    focus(&mut rt, UPDATES_TRIGGER);
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(shown_page(&rt), Page::Updates);

    // A second window: its press opens Updates there, and the first window
    // stays where it is.
    rt.update(|s, tx| s.open_view_keyed(&before, tx));
    settle(&mut rt, 3);
    rt.update(|s, _| s.open_test_window("b"));
    rt.set_window_key(Some("b"));
    rt.update(shell_open);
    rt.set_window_key(None);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, before);
    assert_eq!(rt.state.view_of(Some("b")).id, crate::views::SETTINGS_PLACE);
    assert_eq!(
        rt.state.windows.get(Some("b")).panes.settings.page,
        Page::Updates
    );
    assert!(
        pressed.borrow().is_empty(),
        "opening the page presses nothing"
    );
}

/// The tabs drawn in the title bar, by key, left to right.
fn tab_keys(rt: &Runtime<App>) -> Vec<String> {
    let mut tabs: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "tab")
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("view-")))
        .collect();
    tabs.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    tabs.into_iter().filter_map(|e| e.key).collect()
}

/// At every reference size, with every other title bar control showing,
/// and with no window buttons in the bar, macOS's at its left and
/// Windows' at its right, the Updates entry leaves the arrows, every tab,
/// the new page button, the command field, Notices, Approvals and Asks
/// whole and in order. The smallest size shows the entry and the command
/// field by their marks alone; the larger ones show them in full.
#[test]
fn the_title_bar_keeps_every_control_whole_at_each_reference_size() {
    /// The room Windows' minimise, maximise and close buttons take.
    const CAPTION_BUTTONS: f32 = 138.;
    for size in SIZES {
        for (leading, trailing) in [
            (0., 0.),
            (crate::shell::WINDOW_BUTTONS_END, 0.),
            (0., CAPTION_BUTTONS),
        ] {
            let mut rt = window_of(size);
            let mut insets = rune::ChromeInsets::default();
            insets.leading = leading;
            insets.trailing = trailing;
            rt.set_chrome_insets(insets);
            rt.update(|s, _| {
                crate::notices_panel::scene(s, crate::notices_panel::Scene::Rest);
                crate::notices_panel::dismiss(s, s.windows.first_id());
            });
            give(&mut rt, sample_updates::ready(None));
            let at =
                format!("{size:?} with window buttons {leading} pt left and {trailing} pt right");
            let mut keys = vec!["go-back".to_owned(), "go-forward".to_owned()];
            keys.extend(tab_keys(&rt));
            keys.push("new-page".into());
            let strip = rect_of(&rt, "views").unwrap();
            keys.extend(
                [
                    UPDATES_TRIGGER,
                    "search",
                    crate::notices_panel::TRIGGER,
                    crate::approvals_panel::TRIGGER,
                    "asks",
                ]
                .map(str::to_owned),
            );
            let mut right = leading;
            for key in &keys {
                let [x, y, w, h] =
                    rect_of(&rt, key).unwrap_or_else(|| panic!("{key} shows at {at}"));
                let in_strip = key.starts_with("view-") || key == "new-page";
                assert!(
                    x >= right - 0.5
                        && x + w <= size.0 - trailing + 0.5
                        && y >= 0.
                        && y + h <= crate::shell::TITLE_BAR
                        && (!in_strip || x + w <= strip[0] + strip[2] + 0.5),
                    "{key} at {:?} stands whole, after the control before it ({right}), in {strip:?}, at {at}",
                    [x, y, w, h]
                );
                right = x + w;
            }
            let entry = rect_of(&rt, UPDATES_TRIGGER).unwrap();
            let search = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("search"))
                .unwrap();
            assert_eq!(search.label.as_deref(), Some("Commands, Fonsos and views"));
            if size.0 < 1000. {
                assert_eq!([entry[2], entry[3]], [30., 30.], "compact at {at}");
                assert!(search.rect[2] < 290., "compact at {at}");
                assert_eq!(search.help.as_deref(), Some("Commands, Fonsos, views"));
                assert!(!has(&rt, "Commands, Fonsos, views"));
                let entry = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some(UPDATES_TRIGGER))
                    .unwrap();
                assert_eq!(entry.label.as_deref(), Some(facts::TITLE));
                assert_eq!(entry.help.as_deref(), Some(facts::TITLE));
            } else {
                assert!(entry[2] > 30., "in full at {at}");
                assert_eq!(search.rect[2], 290., "in full at {at}");
                assert!(top_of(&rt, facts::TITLE).is_some_and(|y| y < 44.));
            }
        }
    }
    // Without the entry the bar stays as it always was, however narrow.
    let rt = window_of(SIZES[0]);
    assert_eq!(rect_of(&rt, "search").unwrap()[2], 290.);
}

/// At every reference size the page's rows and buttons stay inside its
/// column, long names wrap rather than push a button out, and a button
/// below the fold scrolls into sight when the keyboard reaches it.
#[test]
fn the_page_stays_inside_its_column_and_scrolls_to_the_keyboard() {
    for size in SIZES {
        for updates in [sample_updates::ready, sample_updates::long] {
            let (mut rt, _) = on_updates(size, updates);
            let pane = pane_id(&rt.state);
            let [px, py, pw, ph] = rect_of(&rt, &scroll(pane, "page")).unwrap();
            let refresh = rect_of(&rt, &refresh_key(pane)).unwrap();
            assert!(refresh[0] >= px && refresh[0] + refresh[2] <= px + pw + 0.5);
            for key in [
                button(&rt, Part::Computer, 0),
                button(&rt, Part::Computer, 1),
                foot(&rt),
                button(&rt, Part::Catalog, 0),
            ] {
                let [x, _, w, _] = rect_of(&rt, &key).unwrap();
                assert!(
                    x >= px && x + w <= px + pw + 0.5,
                    "{key} stays inside the page at {size:?}"
                );
            }
            let review = button(&rt, Part::Catalog, 0);
            tab_to(&mut rt, &review);
            settle(&mut rt, 3);
            let [_, y, _, h] = rect_of(&rt, &review).unwrap();
            assert!(
                y >= py - 0.5 && y + h <= py + ph + 0.5,
                "the keyboard's button is in sight at {size:?}"
            );
        }
    }
}

/// Replaces the facts the source holds, keeping its recorder, as a new
/// answer from wherever updates are read would.
fn change(rt: &mut Runtime<App>, to: Updates) {
    rt.update(|s, _| {
        if let Some(source) = s.data.updates.as_mut() {
            source.facts = to;
        }
    });
    settle(rt, 3);
}

/// A pointer goes down on the control `key`, the facts become `then` while
/// it is held, and it comes up where it went down.
fn held_across(rt: &mut Runtime<App>, key: &str, then: Updates) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    change(rt, then);
    rt.pointer_up(x, y);
    rt.frame(0.);
    settle(rt, 2);
}

#[test]
fn release_notes_are_bound_to_the_exact_report_link() {
    use crate::panes::document::outside::Action::Web;
    use alfonso_core::{gate::Gate, wire::updates::Reading};
    use std::sync::Arc;
    let (mut rt, _) = on_updates((1280., 800.), sample_updates::ready);
    let status = |link: &str| {
        let mut report: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/updates-v1/ck-held.json"))
                .unwrap();
        report["updates"][0]["notes_url"] = serde_json::json!(link);
        Arc::new(subc_client_rs::UpdatesStatus::new(
            Some(serde_json::from_value(report).unwrap()),
            false,
        ))
    };
    let original = status("https://github.com/cortexkit/claustrum/releases/tag/v2.0.0");
    let current = "https://github.com/cortexkit/claustrum/releases/tag/rebuild-1+vault";
    let revised = status(current);
    let page = |reading: Reading| Updates {
        checked_at: None,
        computer: Section::from(reading),
        catalog: Section::Unavailable,
    };
    // The test window has no daemon. Supply its latest report to the
    // action handler separately from the visible row.
    let presses = Rc::new(RefCell::new(Vec::new()));
    let pressed = presses.clone();
    let reported = revised.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        s.data.updates.as_mut().unwrap().record = Some(Rc::new(move |s, action, tx| {
            super::updates_page::open_notes(s, &action, &reported, tx);
            pressed.borrow_mut().push(action);
        }));
    });
    change(&mut rt, page(Reading::from(original.as_ref())));
    let old = button(&rt, Part::Computer, 0);
    hit(&mut rt, &old);
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    assert_eq!(presses.borrow().len(), 1);
    held_across(&mut rt, &old, page(Reading::from(revised.as_ref())));
    assert_eq!(presses.borrow().len(), 1);
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    let fresh = button(&rt, Part::Computer, 0);
    assert_ne!(old, fresh);
    hit(&mut rt, &fresh);
    assert_eq!(
        rt.state.documents.outside.as_ref().unwrap(),
        &[Web(current.into())]
    );
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hit(&mut rt, &fresh);
    assert_eq!(
        rt.state.documents.outside.as_ref().unwrap(),
        &[Web(current.into())]
    );
    assert_eq!(presses.borrow().len(), 3);
}

/// A pointer held on a button while what it acts on changes (the version,
/// the package, the action, or the updates Update this computer would
/// install) never hands on the action that replaced it. A fresh press on
/// the new button does.
#[test]
fn a_press_held_across_a_change_never_reaches_the_replacement() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::ready);
    let catalog = |rt: &Runtime<App>, package: PackageUpdate| Updates {
        catalog: Section::Known(vec![package]),
        ..now_facts(rt)
    };

    // Another version of the same package.
    let newer = PackageUpdate {
        to: "1.0.2".into(),
        ..sample_updates::persona()
    };
    let review = button(&rt, Part::Catalog, 0);
    let then = catalog(&rt, newer.clone());
    held_across(&mut rt, &review, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new version"
    );
    let fresh = button(&rt, Part::Catalog, 0);
    assert_ne!(fresh, review);
    hit(&mut rt, &fresh);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [Action::ReviewUpdate {
            package: newer.package.clone(),
            from: newer.from.clone(),
            to: "1.0.2".into(),
        }]
    );

    // Another package in the same place.
    let other = PackageUpdate {
        name: "Designer persona".into(),
        package: "@cortexkit/persona-designer".into(),
        from: "2.0.0".into(),
        to: "2.0.1".into(),
    };
    let then = catalog(&rt, other.clone());
    held_across(&mut rt, &fresh, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new package"
    );
    let fresh = button(&rt, Part::Catalog, 0);
    hit(&mut rt, &fresh);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [Action::ReviewUpdate {
            package: other.package,
            from: other.from,
            to: other.to,
        }]
    );

    // Release notes becoming Restart Alfonso… in the same place.
    let notes = button(&rt, Part::Computer, 0);
    let then = Updates {
        computer: Section::Known(Computer {
            restart: Some(Ready {
                name: "Alfonso".into(),
                version: "0.1.1".into(),
            }),
            ..Computer::default()
        }),
        ..now_facts(&rt)
    };
    held_across(&mut rt, &notes, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new action"
    );
    let fresh = button(&rt, Part::Computer, 0);
    hit(&mut rt, &fresh);
    assert_eq!(*pressed.borrow(), [Action::RestartAlfonso]);
}

/// Update this computer… held while the updates it would install change
/// hands nothing on; a fresh press installs the list now shown.
#[test]
fn update_this_computer_held_across_a_new_list_hands_nothing_on() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::ready);
    let under = foot(&rt);
    let mut then = now_facts(&rt);
    if let Section::Known(found) = &mut then.computer {
        found.pending[1].to = "1.2.2".into();
    }
    held_across(&mut rt, &under, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new list"
    );
    let fresh = foot(&rt);
    assert_ne!(fresh, under);
    hit(&mut rt, &fresh);
    assert_eq!(*pressed.borrow(), [Action::UpdateThisComputer]);
}

/// Expected positions at 1280 by 800 for each state of the Updates page:
/// the top of This computer's card, the first baselines of the two section
/// headings, the top of the Catalog's card, and the middle of Update this
/// computer… when it shows.
struct Drawing {
    computer_top: f32,
    computer_heading: f32,
    catalog_heading: f32,
    catalog_top: f32,
    foot_middle: Option<f32>,
}

/// The first baseline of a line of `size` point type drawn in `rect`, from
/// the middle of its line box: what the reference baselines are measured
/// against.
fn baseline([_, y, _, h]: [f32; 4], size: f32) -> f32 {
    y + h / 2. + 0.36 * size
}

fn text_rect(rt: &Runtime<App>, words: &str, inside: [f32; 4]) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .map(|e| e.rect)
        .find(|r| {
            r[0] >= inside[0] - 0.5
                && r[0] < inside[0] + inside[2]
                && r[1] >= inside[1] - 0.5
                && r[1] < inside[1] + inside[3]
        })
        .unwrap_or_else(|| panic!("{words:?} in {inside:?}"))
}

/// Every card row is at least as tall as its reference height (74 for This
/// computer alone, 77 each for several, 82 for the Catalog), exactly that
/// when its words fit, with its words 18 points in, its button 19 points
/// from the card's right edge, and the line between rows 18 points short of
/// either edge, at every reference size. At 1280 by 800 the cards, the
/// section headings and Update this computer… stand at their reference
/// positions, within a point; the Catalog's card within a point and a half.
#[test]
fn the_cards_keep_their_layout_at_each_reference_size() {
    type Facts = fn(Option<i64>) -> Updates;
    let states: [(&str, Facts, Option<Drawing>); 6] = [
        (
            "ready",
            sample_updates::ready,
            Some(Drawing {
                computer_top: 232.,
                computer_heading: 215.,
                catalog_heading: 477.,
                catalog_top: 520.,
                foot_middle: Some(414.),
            }),
        ),
        (
            "restart",
            sample_updates::restart,
            Some(Drawing {
                computer_top: 232.,
                computer_heading: 215.,
                catalog_heading: 360.,
                catalog_top: 403.,
                foot_middle: None,
            }),
        ),
        (
            "catalog",
            sample_updates::catalog,
            Some(Drawing {
                computer_top: 232.,
                computer_heading: 215.,
                catalog_heading: 360.,
                catalog_top: 403.,
                foot_middle: None,
            }),
        ),
        ("long", sample_updates::long, None),
        (
            "catalog incomplete",
            sample_updates::catalog_incomplete,
            None,
        ),
        (
            "catalog incomplete, none confirmed",
            sample_updates::catalog_incomplete_none,
            None,
        ),
    ];
    for size in SIZES {
        for (name, updates, drawing) in &states {
            let (rt, _) = on_updates(size, *updates);
            let pane = pane_id(&rt.state);
            let at = format!("{name} at {size:?}");
            let facts = now_facts(&rt);
            for part in [Part::Computer, Part::Catalog] {
                let shown = part.shown(&facts);
                let least = part.least(shown.rows.len());
                for (i, line) in shown.rows.iter().enumerate() {
                    let piece = rect_of(&rt, &piece_key(pane, part, i)).unwrap();
                    assert!(piece[3] >= least - 0.5, "row {i} at least {least}: {at}");
                    if *name != "long" {
                        assert!((piece[3] - least).abs() <= 0.5, "row {i} is {least}: {at}");
                    }
                    let words = line.title.as_deref().unwrap_or(&line.detail);
                    let text = text_rect(&rt, words, piece);
                    assert!(
                        (text[0] - piece[0] - 18.).abs() <= 0.5,
                        "{words:?} 18 in: {text:?} in {piece:?} at {at}"
                    );
                    if line.action.is_some() {
                        let control = rect_of(&rt, &row_key(pane, part, line)).unwrap();
                        let right = piece[0] + piece[2] - (control[0] + control[2]);
                        assert!((right - 19.).abs() <= 0.5, "button 19 from the edge: {at}");
                    }
                    if i + 1 < shown.rows.len() {
                        let rule = rect_of(&rt, &divider_key(pane, part, i)).unwrap();
                        let ends = [rule[0] - piece[0], piece[0] + piece[2] - rule[0] - rule[2]];
                        assert!(
                            ends.iter().all(|end| (end - 18.).abs() <= 0.5),
                            "the line between rows stops 18 short of each edge: {ends:?} at {at}"
                        );
                    }
                }
            }
            let Some(drawing) = drawing.as_ref().filter(|_| size == (1280., 800.)) else {
                continue;
            };
            let computer = rect_of(&rt, &piece_key(pane, Part::Computer, 0)).unwrap();
            let catalog = rect_of(&rt, &piece_key(pane, Part::Catalog, 0)).unwrap();
            let page = rect_of(&rt, &scroll(pane, "page")).unwrap();
            let heading = |words: &str| baseline(text_rect(&rt, words, page), 16.);
            for (what, now, drawn, within) in [
                (
                    "This computer's card",
                    computer[1],
                    drawing.computer_top,
                    1.,
                ),
                (
                    "This computer",
                    heading(facts::THIS_COMPUTER),
                    drawing.computer_heading,
                    1.,
                ),
                (
                    "Catalog",
                    heading(facts::CATALOG),
                    drawing.catalog_heading,
                    1.,
                ),
                ("the Catalog's card", catalog[1], drawing.catalog_top, 1.5),
            ] {
                assert!(
                    (now - drawn).abs() <= within,
                    "{what} at {now}, drawn at {drawn}: {at}"
                );
            }
            if let Some(middle) = drawing.foot_middle {
                let under = rect_of(&rt, &foot(&rt)).unwrap();
                assert!((under[1] + under[3] / 2. - middle).abs() <= 1., "{at}");
                assert!((under[0] + under[2] - 1245.).abs() <= 1., "{at}");
            }
        }
    }
}

// ---- Reports where the check also left software as it is, or found an
// update waiting for a restart beside updates to install.

type Facts = fn(Option<i64>) -> Updates;

/// The facts of the four reports with reference pictures, by the name of
/// each report.
const REPORTS: [(&str, Facts); 4] = [
    ("mixed", sample_updates::mixed),
    ("partial", sample_updates::partial),
    ("skipped", sample_updates::skipped),
    ("together", sample_updates::together),
];

/// Every place inside the page's column where `words` are drawn, top to
/// bottom.
fn all_in_page(rt: &Runtime<App>, words: &str) -> Vec<[f32; 4]> {
    let page = rect_of(rt, &scroll(pane_id(&rt.state), "page")).unwrap();
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .map(|e| e.rect)
        .filter(|r| r[0] >= page[0] - 0.5 && r[0] < page[0] + page[2])
        .collect();
    found.sort_by(|a, b| a[1].total_cmp(&b[1]));
    found
}

/// The top of the first place inside the page's column where `words` are
/// drawn.
fn page_top(rt: &Runtime<App>, words: &str) -> f32 {
    all_in_page(rt, words)
        .first()
        .unwrap_or_else(|| panic!("the page says {words:?}"))[1]
}

/// The spoken names of the page's buttons (other than Check again), top to
/// bottom, each with the role a screen reader is given. A row's button names the
/// row after its words.
fn page_buttons(rt: &Runtime<App>) -> Vec<(String, String)> {
    let refresh = refresh_key(pane_id(&rt.state));
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable)
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("settings-updates-") && k != refresh)
        })
        .collect();
    found.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    found
        .into_iter()
        .map(|e| (e.label.unwrap_or_default(), e.role.to_string()))
        .collect()
}

/// Each report says what its reference picture says, in its order: the
/// update waiting for a restart over the updates to install, Update this
/// computer… under them, the skipped software under its own heading with
/// nothing to press, then Catalog. Only an update with release notes offers
/// them, nothing reads as up to date, and This computer draws no empty card
/// over a skipped list alone.
#[test]
fn each_report_lists_its_parts_in_the_drawn_order_with_only_its_actions() {
    let button = |words: &str| (words.to_owned(), "button".to_owned());

    let (rt, _) = on_updates((1280., 800.), sample_updates::mixed);
    let order = [
        facts::THIS_COMPUTER,
        "Agent Foundational Toolkit",
        "1.0.0 \u{2192} 2.0.0  \u{b7}  This module will restart.",
        "CortexKit",
        "1.0.0 \u{2192} 2.0.0  \u{b7}  The service will restart.",
        facts::UPDATE_THIS_COMPUTER,
        "Not included in this update",
        "Model Catalog",
        "CortexKit setup does not manage this copy.",
        facts::CATALOG,
        "CTO persona",
    ]
    .map(|words| page_top(&rt, words));
    assert!(order.is_sorted(), "mixed: {order:?}");
    assert_eq!(
        page_buttons(&rt),
        [
            button(facts::UPDATE_THIS_COMPUTER),
            button("Review update: CTO persona")
        ]
    );
    assert!(all_in_page(&rt, facts::SKIPPED).is_empty());
    assert!(all_in_page(&rt, facts::UP_TO_DATE).is_empty());
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());

    // A program partly left out shows among the updates and, with its
    // reason, among what they leave out.
    let (rt, _) = on_updates((1280., 800.), sample_updates::partial);
    let vault = all_in_page(&rt, "Credential Vault");
    assert_eq!(vault.len(), 2, "{vault:?}");
    let order = [
        facts::THIS_COMPUTER,
        "1.0.0 \u{2192} 2.0.0  \u{b7}  This module will restart.",
        facts::UPDATE_THIS_COMPUTER,
        "Not included in this update",
        "Automations",
        "The installed version is unknown.",
        "Some parts will stay as they are because their versions are unknown.",
        facts::CATALOG,
    ]
    .map(|words| page_top(&rt, words));
    assert!(order.is_sorted(), "partial: {order:?}");
    assert!(
        vault[0][1] < order[2] && vault[1][1] > order[4],
        "{vault:?} {order:?}"
    );
    assert_eq!(
        page_buttons(&rt),
        [
            button(facts::UPDATE_THIS_COMPUTER),
            button("Review update: CTO persona")
        ]
    );

    // Nothing to install: no card, no Up to date and no Update this
    // computer… under This computer, only the skipped list.
    let (rt, _) = on_updates((1280., 800.), sample_updates::skipped);
    let pane = pane_id(&rt.state);
    let order = [
        facts::THIS_COMPUTER,
        facts::SKIPPED,
        "Automations",
        "No release is available for this computer.",
        "Model Catalog",
        facts::CATALOG,
    ]
    .map(|words| page_top(&rt, words));
    assert!(order.is_sorted(), "skipped: {order:?}");
    assert!(rect_of(&rt, &piece_key(pane, Part::Computer, 0)).is_none());
    assert!(all_in_page(&rt, facts::UP_TO_DATE).is_empty());
    assert!(all_in_page(&rt, facts::COMPUTER_CURRENT).is_empty());
    assert!(all_in_page(&rt, "Not included in this update").is_empty());
    assert_eq!(page_buttons(&rt), [button("Review update: CTO persona")]);

    // A restart and an update together: the restart first, and both the
    // restart and Update this computer….
    let (rt, _) = on_updates((1280., 800.), sample_updates::together);
    let order = [
        facts::THIS_COMPUTER,
        "Alfonso 0.1.1 is ready",
        "Voice and Media",
        facts::UPDATE_THIS_COMPUTER,
        facts::CATALOG,
    ]
    .map(|words| page_top(&rt, words));
    assert!(order.is_sorted(), "together: {order:?}");
    assert_eq!(
        page_buttons(&rt),
        [
            button("Restart Alfonso: Alfonso 0.1.1 is ready"),
            button("Release notes: Voice and Media"),
            button(facts::UPDATE_THIS_COMPUTER),
            button("Review update: CTO persona"),
        ]
    );
    assert!(all_in_page(&rt, facts::SKIPPED).is_empty());
    assert!(all_in_page(&rt, "Not included in this update").is_empty());
}

/// The skipped list's heading is a heading to a screen reader, named by
/// its words, and its rows are words only: nothing in them takes the
/// keyboard.
#[test]
fn the_skipped_heading_is_named_and_its_rows_take_no_keyboard() {
    for (name, updates, heading) in [
        ("mixed", sample_updates::mixed as Facts, facts::NOT_INCLUDED),
        ("skipped", sample_updates::skipped, facts::SKIPPED),
    ] {
        let (rt, _) = on_updates((1280., 800.), updates);
        let pane = pane_id(&rt.state);
        let elements = rt.elements();
        let shown = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(heading))
            .unwrap_or_else(|| panic!("{name} draws {heading:?}"));
        assert_eq!(shown.role, "heading", "{name}");
        assert_eq!(shown.label.as_deref(), Some(heading), "{name}");
        let rows = Part::Skipped.shown(&now_facts(&rt)).rows.len();
        for i in 0..rows {
            let piece = rect_of(&rt, &piece_key(pane, Part::Skipped, i)).unwrap();
            let inside = |r: [f32; 4]| {
                r[0] >= piece[0] - 0.5
                    && r[1] >= piece[1] - 0.5
                    && r[0] + r[2] <= piece[0] + piece[2] + 0.5
                    && r[1] + r[3] <= piece[1] + piece[3] + 0.5
            };
            assert!(
                !elements
                    .iter()
                    .any(|e| !e.exiting && e.focusable && inside(e.rect)),
                "nothing on skipped row {i} takes the keyboard: {name}"
            );
        }
    }
}

/// The keyboard reaches every button of each report in the order they
/// stand, and Return on each hands on its one action, once.
#[test]
fn the_keyboard_reaches_each_report_button_in_order_and_return_acts_once() {
    fn focused_key(rt: &Runtime<App>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused && !e.exiting)
            .and_then(|e| e.key)
    }
    for (name, updates) in REPORTS {
        let (mut rt, pressed) = on_updates((1280., 800.), updates);
        let pane = pane_id(&rt.state);
        let facts = now_facts(&rt);
        let mut expected = Vec::new();
        let mut actions = Vec::new();
        let computer = Part::Computer.shown(&facts);
        for line in &computer.rows {
            if let Some((_, action)) = &line.action {
                expected.push(row_key(pane, Part::Computer, line));
                actions.push(action.clone());
            }
        }
        if let Some((_, action)) = &computer.foot {
            expected.push(foot(&rt));
            actions.push(action.clone());
        }
        expected.push(button(&rt, Part::Catalog, 0));
        actions.push(
            Part::Catalog.shown(&facts).rows[0]
                .action
                .clone()
                .unwrap()
                .1,
        );

        tab_to(&mut rt, &refresh_key(pane));
        let mut reached = Vec::new();
        for _ in 0..expected.len() {
            push(&mut rt, Key::Tab);
            reached.extend(focused_key(&rt));
            push(&mut rt, Key::Enter);
        }
        assert_eq!(reached, expected, "Tab's order: {name}");
        assert_eq!(*pressed.borrow(), actions, "Return on each: {name}");
    }
}

/// A press anywhere on a row with nothing to press (a skipped program,
/// an update with no release notes) hands nothing on, and a press refused
/// because what it was drawn for is gone hands nothing on either; every
/// press that is handed on is handed on once.
#[test]
fn rows_without_a_button_and_refused_presses_hand_nothing_on() {
    for (name, updates) in [
        ("mixed", sample_updates::mixed as Facts),
        ("partial", sample_updates::partial),
        ("skipped", sample_updates::skipped),
    ] {
        let (mut rt, pressed) = on_updates((1280., 800.), updates);
        let pane = pane_id(&rt.state);
        let facts = now_facts(&rt);
        for part in [Part::Computer, Part::Skipped] {
            for (i, line) in part.shown(&facts).rows.iter().enumerate() {
                assert!(line.action.is_none(), "{name}: {line:?}");
                let [x, y, w, h] = rect_of(&rt, &piece_key(pane, part, i)).unwrap();
                // Its words, its middle, and where a button would stand.
                for at in [x + 30., x + w / 2., x + w - 50.] {
                    click(&mut rt, [at, y + h / 2., 0., 0.]);
                    settle(&mut rt, 2);
                }
            }
        }
        assert!(
            pressed.borrow().is_empty(),
            "{name}: {:?}",
            pressed.borrow()
        );
    }

    // Held on Update this computer… while the report becomes one with
    // nothing to install: the button is gone, and nothing is handed on.
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::partial);
    let under = foot(&rt);
    held_across(&mut rt, &under, sample_updates::skipped(None));
    assert!(pressed.borrow().is_empty());
    assert!(rect_of(&rt, &foot(&rt)).is_none());

    // Held on the restart and on Release notes while the report becomes
    // only skipped software.
    for i in 0..2 {
        let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::together);
        let held = button(&rt, Part::Computer, i);
        held_across(&mut rt, &held, sample_updates::skipped(None));
        assert!(pressed.borrow().is_empty(), "row {i}");
        assert!(rect_of(&rt, &held).is_none());
    }
}

/// Update this computer… is bound to the whole report it was drawn
/// beside: a pointer held on it while only the list of skipped software
/// changes hands nothing on, nor does Return once the list has changed
/// under the keyboard; a fresh press and a fresh Return each install the
/// report now shown, once.
#[test]
fn update_this_computer_held_across_a_new_skipped_list_hands_nothing_on() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::mixed);
    let skip = |name: &str, reason: &str| Skipped {
        name: name.into(),
        reason: reason.into(),
    };
    let with_skipped = |rt: &Runtime<App>, skipped: Vec<Skipped>| {
        let mut then = now_facts(rt);
        if let Section::Known(found) = &mut then.computer {
            found.skipped = skipped;
        }
        then
    };

    // Another program left out.
    let under = foot(&rt);
    let rows = Part::Computer.shown(&now_facts(&rt)).rows;
    let then = with_skipped(
        &rt,
        vec![
            skip(
                "Model Catalog",
                "CortexKit setup does not manage this copy.",
            ),
            skip("Automations", "The installed version is unknown."),
        ],
    );
    held_across(&mut rt, &under, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new list"
    );
    assert_eq!(
        Part::Computer.shown(&now_facts(&rt)).rows,
        rows,
        "the updates themselves are as they were"
    );
    let fresh = foot(&rt);
    assert_ne!(fresh, under);

    // The same program, left out for another reason.
    let then = with_skipped(
        &rt,
        vec![
            skip("Model Catalog", "The installed version is unknown."),
            skip("Automations", "The installed version is unknown."),
        ],
    );
    held_across(&mut rt, &fresh, then);
    assert!(
        pressed.borrow().is_empty(),
        "a held press across a new reason"
    );
    let fresh = foot(&rt);
    hit(&mut rt, &fresh);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [Action::UpdateThisComputer]
    );

    // Return while the keyboard holds it: one press acts once, and the same
    // key held while the list changes sends nothing more.
    focus(&mut rt, &fresh);
    push(&mut rt, Key::Enter);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [Action::UpdateThisComputer]
    );
    let then = with_skipped(&rt, Vec::new());
    change(&mut rt, then);
    rt.repeat_key(rune::KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert!(
        pressed.borrow().is_empty(),
        "a held Return across a new list"
    );
    // A fresh Return on the button now shown installs the list now shown.
    let fresh = foot(&rt);
    focus(&mut rt, &fresh);
    push(&mut rt, Key::Enter);
    assert_eq!(*pressed.borrow(), [Action::UpdateThisComputer]);
}

/// This computer's facts that were never read, or are being read for the
/// first time, list nothing as skipped and never read as up to date, while
/// the Catalog stands on its own facts; and skipped software alone never
/// shows the title bar's entry.
#[test]
fn unread_facts_list_nothing_as_skipped_and_skipped_alone_has_no_entry() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::skipped);
    assert!(
        rect_of(&rt, UPDATES_TRIGGER).is_some(),
        "the catalog's update"
    );
    let then = Updates {
        catalog: Section::Known(Vec::new()),
        ..now_facts(&rt)
    };
    change(&mut rt, then);
    assert!(!all_in_page(&rt, facts::SKIPPED).is_empty());
    assert!(
        rect_of(&rt, UPDATES_TRIGGER).is_none(),
        "skipped software alone shows no entry"
    );
    for (computer, words) in [
        (Section::Unavailable, facts::UNAVAILABLE),
        (Section::Checking, facts::CHECKING),
    ] {
        let then = Updates {
            checked_at: None,
            computer,
            catalog: Section::Known(vec![sample_updates::persona()]),
        };
        change(&mut rt, then);
        assert_eq!(all_in_page(&rt, words).len(), 1, "{words}");
        for gone in [
            facts::SKIPPED,
            facts::NOT_INCLUDED,
            "Automations",
            "Model Catalog",
            facts::UP_TO_DATE,
            facts::UPDATE_THIS_COMPUTER,
        ] {
            assert!(all_in_page(&rt, gone).is_empty(), "{gone} under {words}");
        }
        assert!(has(&rt, "CTO persona"));
        assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());
    }
    assert!(pressed.borrow().is_empty());
}

/// An update cut off by a power cut is named with what helps, and its button
/// opens the window that finishes it.
#[test]
fn a_cut_off_update_is_named_and_finished_from_the_page() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::cut_off);
    assert!(has(&rt, facts::CUT_OFF));
    let helps = "The last update was cut off before it was finished. Start it again to finish it.";
    assert!(has(&rt, helps));
    assert!(all_in_page(&rt, facts::UNAVAILABLE).is_empty());
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());
    let button = (facts::FINISH_UPDATE.to_owned(), "button".to_owned());
    assert_eq!(page_buttons(&rt), [button]);
    let finish = foot(&rt);
    hit(&mut rt, &finish);
    assert_eq!(*pressed.borrow(), [Action::UpdateThisComputer]);
}

/// Expected positions in each reference report at 1280 by 800: the top of
/// This computer's card and the middle of Update this computer… when they
/// show, the first baseline of the skipped list's heading and the top of
/// its card when it shows, and the Catalog's heading and card.
struct ReportDrawing {
    computer_top: Option<f32>,
    foot_middle: Option<f32>,
    skipped: Option<(f32, f32)>,
    catalog_heading: f32,
    catalog_top: f32,
}

fn report_drawing(name: &str) -> ReportDrawing {
    match name {
        "mixed" => ReportDrawing {
            computer_top: Some(232.),
            foot_middle: Some(409.),
            skipped: Some((452., 466.)),
            catalog_heading: 585.,
            catalog_top: 628.,
        },
        "partial" => ReportDrawing {
            computer_top: Some(232.),
            foot_middle: Some(335.),
            skipped: Some((378., 392.)),
            catalog_heading: 585.,
            catalog_top: 628.,
        },
        "skipped" => ReportDrawing {
            computer_top: None,
            foot_middle: None,
            skipped: Some((252., 266.)),
            catalog_heading: 459.,
            catalog_top: 502.,
        },
        "together" => ReportDrawing {
            computer_top: Some(232.),
            foot_middle: Some(409.),
            skipped: None,
            catalog_heading: 477.,
            catalog_top: 520.,
        },
        _ => unreachable!("{name} has no drawing"),
    }
}

/// Checks every card row of `parts` as set here: at least as tall as the
/// page gives it (exactly that when `fits`), its words 18 points in and
/// kept clear of its button, its button inside the card and 19 points from
/// its right edge (or under the words on a narrow page), and the line
/// between rows 18 points short of either edge.
fn check_rows(rt: &Runtime<App>, parts: &[Part], fits: bool, at: &str) {
    let pane = pane_id(&rt.state);
    let facts = now_facts(rt);
    for &part in parts {
        let shown = part.shown(&facts);
        let least = part.row_least(&facts);
        for (i, line) in shown.rows.iter().enumerate() {
            let piece = rect_of(rt, &piece_key(pane, part, i)).unwrap();
            assert!(piece[3] >= least - 0.5, "row {i} at least {least}: {at}");
            if fits {
                assert!(
                    (piece[3] - least).abs() <= 0.5,
                    "row {i} is {least}, not {}: {at}",
                    piece[3]
                );
            }
            let words: Vec<_> = line
                .title
                .iter()
                .map(String::as_str)
                .chain([line.detail.as_str()])
                .map(|words| text_rect(rt, words, piece))
                .collect();
            let right = piece[0] + piece[2];
            for text in &words {
                assert!(
                    (text[0] - piece[0] - 18.).abs() <= 0.5 && text[0] + text[2] <= right + 0.5,
                    "{text:?} 18 in and inside {piece:?}: {at}"
                );
                assert!(text[1] + text[3] <= piece[1] + piece[3] + 0.5, "{at}");
            }
            if line.action.is_some() {
                let control = rect_of(rt, &row_key(pane, part, line)).unwrap();
                assert!(
                    control[0] >= piece[0] && control[0] + control[2] <= right + 0.5,
                    "the button inside its card: {at}"
                );
                let words_end = words.iter().map(|r| r[0] + r[2]).fold(0., f32::max);
                let words_foot = words.iter().map(|r| r[1] + r[3]).fold(0., f32::max);
                assert!(
                    words_end <= control[0] + 0.5 || words_foot <= control[1] + 0.5,
                    "the words clear of the button, beside it or over it: {at}"
                );
                if words_end <= control[0] + 0.5 {
                    assert!(
                        (right - (control[0] + control[2]) - 19.).abs() <= 0.5,
                        "the button 19 from the edge: {at}"
                    );
                }
            }
            if i + 1 < shown.rows.len() {
                let rule = rect_of(rt, &divider_key(pane, part, i)).unwrap();
                let ends = [rule[0] - piece[0], right - rule[0] - rule[2]];
                assert!(
                    ends.iter().all(|end| (end - 18.).abs() <= 0.5),
                    "the line between rows stops 18 short of each edge: {ends:?} at {at}"
                );
                let next = rect_of(rt, &piece_key(pane, part, i + 1)).unwrap();
                assert!(next[1] >= piece[1] + piece[3] - 0.5, "rows apart: {at}");
            }
        }
    }
}

/// The parts of the page from top to bottom, as rectangles: This
/// computer's heading, its card and its button when they show, the skipped
/// list's heading and card when it shows, and the Catalog's heading and
/// card.
fn blocks(rt: &Runtime<App>) -> Vec<(&'static str, [f32; 4])> {
    let pane = pane_id(&rt.state);
    let facts = now_facts(rt);
    let card = |part: Part| {
        let count = part.shown(&facts).rows.len();
        (count > 0).then(|| {
            let first = rect_of(rt, &piece_key(pane, part, 0)).unwrap();
            let last = rect_of(rt, &piece_key(pane, part, count - 1)).unwrap();
            [first[0], first[1], first[2], last[1] + last[3] - first[1]]
        })
    };
    let mut found = vec![("This computer", all_in_page(rt, facts::THIS_COMPUTER)[0])];
    found.extend(card(Part::Computer).map(|r| ("This computer's card", r)));
    if Part::Computer.shown(&facts).foot.is_some() {
        found.push((
            "Update this computer\u{2026}",
            rect_of(rt, &foot(rt)).unwrap(),
        ));
    }
    let skipped = Part::Skipped.shown(&facts);
    if !skipped.rows.is_empty() {
        found.push(("the skipped heading", all_in_page(rt, skipped.heading)[0]));
        found.extend(card(Part::Skipped).map(|r| ("the skipped card", r)));
    }
    let catalog = all_in_page(rt, facts::CATALOG);
    found.push(("Catalog", catalog[0]));
    found.extend(card(Part::Catalog).map(|r| ("the Catalog's card", r)));
    found
}

/// At every reference size each report's parts stand one under the other
/// without overlapping, inside the page's column, with every card row at
/// its reference height. At 1280 by 800 the headings, cards and Update this
/// computer… stand at their reference positions, within a point; the
/// Catalog's card within a point and a half, as for the earlier states.
#[test]
fn the_reports_keep_their_layout_at_each_reference_size() {
    for size in SIZES {
        for (name, updates) in REPORTS {
            let (rt, _) = on_updates(size, updates);
            let pane = pane_id(&rt.state);
            let at = format!("{name} at {size:?}");
            let page = rect_of(&rt, &scroll(pane, "page")).unwrap();
            check_rows(
                &rt,
                &[Part::Computer, Part::Skipped, Part::Catalog],
                true,
                &at,
            );
            let found = blocks(&rt);
            for pair in found.windows(2) {
                let ((above, a), (below, b)) = (pair[0], pair[1]);
                assert!(
                    b[1] >= a[1] + a[3] - 0.5,
                    "{below} {b:?} under {above} {a:?}: {at}"
                );
            }
            for (what, r) in &found {
                assert!(
                    r[0] >= page[0] - 0.5 && r[0] + r[2] <= page[0] + page[2] + 0.5,
                    "{what} {r:?} inside the page {page:?}: {at}"
                );
            }
            if size != (1280., 800.) {
                continue;
            }
            let drawing = report_drawing(name);
            let rect = |what: &str| {
                found
                    .iter()
                    .find(|(name, _)| *name == what)
                    .map(|(_, r)| *r)
            };
            let mut checks = vec![(
                "This computer",
                baseline(rect("This computer").unwrap(), 16.),
                215.,
                1.,
            )];
            assert_eq!(
                rect("This computer's card").is_some(),
                drawing.computer_top.is_some(),
                "{at}"
            );
            if let Some(top) = drawing.computer_top {
                checks.push((
                    "This computer's card",
                    rect("This computer's card").unwrap()[1],
                    top,
                    1.,
                ));
            }
            if let Some(middle) = drawing.foot_middle {
                let under = rect("Update this computer\u{2026}").unwrap();
                checks.push((
                    "Update this computer\u{2026}",
                    under[1] + under[3] / 2.,
                    middle,
                    1.,
                ));
                assert!((under[0] + under[2] - 1245.).abs() <= 1., "{at}");
            }
            assert_eq!(
                rect("the skipped card").is_some(),
                drawing.skipped.is_some(),
                "{at}"
            );
            if let Some((heading, top)) = drawing.skipped {
                checks.push((
                    "the skipped heading",
                    baseline(rect("the skipped heading").unwrap(), 13.),
                    heading,
                    1.,
                ));
                checks.push((
                    "the skipped card",
                    rect("the skipped card").unwrap()[1],
                    top,
                    1.,
                ));
            }
            checks.push((
                "Catalog",
                baseline(rect("Catalog").unwrap(), 16.),
                drawing.catalog_heading,
                1.,
            ));
            checks.push((
                "the Catalog's card",
                rect("the Catalog's card").unwrap()[1],
                drawing.catalog_top,
                1.5,
            ));
            let missed: Vec<_> = checks
                .iter()
                .filter(|(_, now, drawn, within)| (now - drawn).abs() > *within)
                .collect();
            assert!(
                missed.is_empty(),
                "{at}: {missed:?} (what, now, drawn, within) of {checks:?}"
            );
            // Each row's title and line sit at their expected offsets on a 74 point
            // row, and its button at the row's middle.
            let facts = now_facts(&rt);
            for part in [Part::Computer, Part::Skipped] {
                for (i, line) in part.shown(&facts).rows.iter().enumerate() {
                    let piece = rect_of(&rt, &piece_key(pane, part, i)).unwrap();
                    let title = text_rect(&rt, line.title.as_deref().unwrap(), piece);
                    let detail = text_rect(&rt, &line.detail, piece);
                    let lines = [
                        baseline(title, 14.) - piece[1],
                        baseline(detail, 12.5) - piece[1],
                    ];
                    assert!(
                        (lines[0] - 30.).abs() <= 1. && (lines[1] - 51.).abs() <= 1.,
                        "row {i}'s baselines {lines:?} for 30 and 51: {at}"
                    );
                    if line.action.is_some() {
                        let control = rect_of(&rt, &row_key(pane, part, line)).unwrap();
                        let middle = control[1] + control[3] / 2. - piece[1];
                        assert!(
                            (middle - 37.).abs() <= 1.,
                            "row {i}'s button at {middle}: {at}"
                        );
                    }
                }
            }
        }
    }
}

/// The earlier reference states keep their layout whatever the report
/// reference pictures set: updates alone, an update waiting for a restart
/// alone and an up to date computer put each row's words 13 points under
/// its top, keep their rows' heights, and put Update this computer… 16
/// points under the card.
#[test]
fn the_first_states_keep_their_layout() {
    for (name, updates) in [
        ("ready", sample_updates::ready as Facts),
        ("restart", sample_updates::restart),
        ("catalog", sample_updates::catalog),
    ] {
        let (rt, _) = on_updates((1280., 800.), updates);
        let pane = pane_id(&rt.state);
        let facts = now_facts(&rt);
        let shown = Part::Computer.shown(&facts);
        let count = shown.rows.len();
        assert_eq!(
            Part::Computer.row_least(&facts),
            Part::Computer.least(count),
            "{name}"
        );
        for (i, line) in shown.rows.iter().enumerate() {
            let piece = rect_of(&rt, &piece_key(pane, Part::Computer, i)).unwrap();
            let title = text_rect(&rt, line.title.as_deref().unwrap(), piece);
            assert!(
                (title[1] - piece[1] - 13.).abs() <= 0.01,
                "{name} row {i}'s words at {} under its top",
                title[1] - piece[1]
            );
        }
        if shown.foot.is_some() {
            let last = rect_of(&rt, &piece_key(pane, Part::Computer, count - 1)).unwrap();
            let under = rect_of(&rt, &foot(&rt)).unwrap();
            let room = under[1] - (last[1] + last[3]);
            assert!((room - 16.).abs() <= 0.01, "{name}: {room} under the card");
        }
    }
}

/// A report with long names, versions and reasons in every place a name
/// goes: an update waiting for a restart, updates with and without release
/// notes, and two skipped programs.
fn long_report(checked_at: Option<i64>) -> Updates {
    let mut report = sample_updates::mixed(checked_at);
    if let Section::Known(found) = &mut report.computer {
        found.restart = Some(Ready {
            name: "Alfonso with an unusually long name for the application itself".into(),
            version: "10.121.0-beta.20261222.build.4502".into(),
        });
        found.pending[0].name =
            "Agent Foundational Toolkit with an unusually long display name for its module".into();
        found.pending[0].from = Some("10.120.3-beta.20261215.build.4471".into());
        found.pending[0].notes = Some(
            facts::Notes::from_url(
                "https://github.com/cortexkit/example/releases/tag/long-example",
            )
            .unwrap(),
        );
        found.skipped.push(Skipped {
            name: "Context and Memory Manager with an unusually long display name for a module"
                .into(),
            reason: "Some parts will stay as they are because their versions are unknown, \
                     and the setup that installed this copy does not manage it either."
                .into(),
        });
    }
    report
}

/// Long names and reasons in every place a name goes, on reports, at every
/// reference size and on a page narrow enough to put each button under its
/// words: everything wraps inside the column, nothing overlaps, and the
/// keyboard's button scrolls into sight.
#[test]
fn long_reports_wrap_inside_the_column_at_every_size_and_when_narrow() {
    for size in [SIZES[0], SIZES[1], SIZES[2], (720., 640.)] {
        for (name, updates) in [
            ("long", long_report as Facts),
            ("partial", sample_updates::partial),
            ("together", sample_updates::together),
            ("catalog incomplete", sample_updates::catalog_incomplete),
        ] {
            let (mut rt, pressed) = on_updates(size, updates);
            let pane = pane_id(&rt.state);
            let at = format!("{name} at {size:?}");
            let [px, py, pw, ph] = rect_of(&rt, &scroll(pane, "page")).unwrap();
            if size.0 < 900. {
                assert!(pw < 500., "{at} is narrow: {pw}");
            }
            check_rows(
                &rt,
                &[Part::Computer, Part::Skipped, Part::Catalog],
                false,
                &at,
            );
            let found = blocks(&rt);
            for pair in found.windows(2) {
                let ((above, a), (below, b)) = (pair[0], pair[1]);
                assert!(b[1] >= a[1] + a[3] - 0.5, "{below} under {above}: {at}");
            }
            // No words are cut off at the side, and none overlap others.
            let texts: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.text.is_some())
                .filter(|e| e.rect[0] >= px - 0.5 && e.rect[0] < px + pw)
                .filter(|e| e.rect[1] >= py && e.rect[1] + e.rect[3] <= py + ph)
                .collect();
            for (i, text) in texts.iter().enumerate() {
                assert!(
                    text.rect[0] + text.rect[2] <= px + pw + 0.5
                        && text.visible[2] >= text.rect[2] - 0.5,
                    "{:?} whole at {:?}: {at}",
                    text.text,
                    text.rect
                );
                for other in &texts[i + 1..] {
                    let [a, b] = [text.rect, other.rect];
                    let apart = a[0] + a[2] <= b[0] + 0.5
                        || b[0] + b[2] <= a[0] + 0.5
                        || a[1] + a[3] <= b[1] + 0.5
                        || b[1] + b[3] <= a[1] + 0.5;
                    assert!(apart, "{:?} and {:?} overlap: {at}", text.text, other.text);
                }
            }
            let review = button(&rt, Part::Catalog, 0);
            tab_to(&mut rt, &review);
            settle(&mut rt, 3);
            let [_, y, _, h] = rect_of(&rt, &review).unwrap();
            assert!(
                y >= py - 0.5 && y + h <= py + ph + 0.5,
                "the keyboard's button is in sight: {at}"
            );
            assert!(pressed.borrow().is_empty(), "{at}");
        }
    }
}

// ---- A catalog check that couldn't reach every package.

/// The review of the update the incomplete scenes confirm.
fn persona_review(to: &str) -> Action {
    Action::ReviewUpdate {
        package: "@cortexkit/persona-cto".into(),
        from: "1.0.0".into(),
        to: to.into(),
    }
}

/// A catalog check that couldn't reach every package lists the update it
/// confirmed with its Review update… button, then the line saying some
/// packages couldn't be checked, with nothing to press anywhere on it.
/// Catalog never reads as up to date, the page says nothing of when it
/// last checked, and the title bar's entry shows for the confirmed update,
/// in a second window too. With nothing confirmed the line stands alone,
/// with no caption, no button and no entry.
#[test]
fn an_incomplete_catalog_check_lists_its_update_then_says_some_went_unchecked() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::catalog_incomplete);
    for words in [
        facts::CATALOG,
        facts::CATALOG_CAPTION,
        "CTO persona",
        "1.0.0 \u{2192} 1.0.1  \u{b7}  @cortexkit/persona-cto",
        facts::UNCHECKED,
    ] {
        assert!(has(&rt, words), "the page says {words:?}");
    }
    assert_eq!(
        count(&rt, facts::UP_TO_DATE),
        1,
        "only This computer is up to date"
    );
    assert!(!has(&rt, facts::CATALOG_CURRENT));
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.starts_with("Last checked"))
    }));
    assert!(page_top(&rt, "CTO persona") < page_top(&rt, facts::UNCHECKED));
    assert_eq!(
        page_buttons(&rt),
        [("Review update: CTO persona".to_owned(), "button".to_owned())]
    );
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());
    let pane = pane_id(&rt.state);
    let [x, y, w, h] = rect_of(&rt, &piece_key(pane, Part::Catalog, 1)).unwrap();
    for at in [x + 30., x + w / 2., x + w - 50.] {
        click(&mut rt, [at, y + h / 2., 0., 0.]);
        settle(&mut rt, 2);
    }
    assert!(pressed.borrow().is_empty(), "{:?}", pressed.borrow());

    rt.update(|s, _| s.open_test_window("b"));
    rt.set_window_key(Some("b"));
    rt.update(shell_open);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.windows.get(Some("b")).panes.settings.page,
        Page::Updates
    );
    assert!(
        has(&rt, "CTO persona"),
        "the second window lists the update"
    );
    assert!(has(&rt, facts::UNCHECKED), "and says some went unchecked");
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_some());
    rt.set_window_key(None);

    let (rt, _) = on_updates((1280., 800.), sample_updates::catalog_incomplete_none);
    assert!(has(&rt, facts::UNCHECKED));
    assert_eq!(count(&rt, facts::UP_TO_DATE), 1);
    assert!(!has(&rt, facts::CATALOG_CURRENT));
    assert!(!has(&rt, facts::CATALOG_CAPTION));
    assert!(page_buttons(&rt).is_empty());
    assert!(rect_of(&rt, UPDATES_TRIGGER).is_none());
}

/// Review update… on an incomplete check hands on exactly its update once,
/// by a press and by Tab then Return. Held while the check comes to
/// confirm another version, no update, or nothing at all, it hands nothing
/// on, and neither does Return held while the update goes.
#[test]
fn an_incomplete_checks_update_is_pressed_once_and_never_after_it_changes() {
    let (mut rt, pressed) = on_updates((1280., 800.), sample_updates::catalog_incomplete);
    let pane = pane_id(&rt.state);
    let review = button(&rt, Part::Catalog, 0);
    hit(&mut rt, &review);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [persona_review("1.0.1")]
    );
    tab_to(&mut rt, &refresh_key(pane));
    push(&mut rt, Key::Tab);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(review.as_str())),
        "Tab from Check again reaches Review update…"
    );
    push(&mut rt, Key::Enter);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [persona_review("1.0.1")]
    );

    let newer = Updates {
        catalog: Section::Incomplete(vec![PackageUpdate {
            to: "1.0.2".into(),
            ..sample_updates::persona()
        }]),
        ..now_facts(&rt)
    };
    held_across(&mut rt, &review, newer);
    assert!(pressed.borrow().is_empty(), "held across a new version");
    let fresh = button(&rt, Part::Catalog, 0);
    assert_ne!(fresh, review);
    for then in [
        sample_updates::catalog_incomplete_none(None),
        Updates {
            catalog: Section::Unavailable,
            ..sample_updates::catalog_incomplete(None)
        },
    ] {
        change(&mut rt, sample_updates::catalog_incomplete(None));
        let held = button(&rt, Part::Catalog, 0);
        held_across(&mut rt, &held, then.clone());
        assert!(
            pressed.borrow().is_empty(),
            "held across {:?}",
            then.catalog
        );
        assert!(rect_of(&rt, &held).is_none());
    }

    change(&mut rt, sample_updates::catalog_incomplete(None));
    let review = button(&rt, Part::Catalog, 0);
    focus(&mut rt, &review);
    push(&mut rt, Key::Enter);
    assert_eq!(
        pressed.borrow_mut().drain(..).collect::<Vec<_>>(),
        [persona_review("1.0.1")]
    );
    change(&mut rt, sample_updates::catalog_incomplete_none(None));
    rt.repeat_key(rune::KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert!(
        pressed.borrow().is_empty(),
        "a held Return as the update goes"
    );
}

/// The line an incomplete check adds is one more row on the Catalog's
/// card, as tall as each of its rows: the update above it stands, against
/// the Catalog heading, exactly where a complete check's card puts it, at
/// every reference size and on a page narrow enough to put the button
/// under the words. With nothing confirmed, the line alone takes the place
/// and height of Up to date.
#[test]
fn the_unchecked_line_adds_one_catalog_row_and_moves_nothing_above_it() {
    for size in [SIZES[0], SIZES[1], SIZES[2], (720., 640.)] {
        let at = format!("at {size:?}");
        // The card's rows, from the Catalog heading's top.
        let rows = |updates: Facts| {
            let (rt, _) = on_updates(size, updates);
            let pane = pane_id(&rt.state);
            let heading = page_top(&rt, facts::CATALOG);
            (0..Part::Catalog.shown(&now_facts(&rt)).rows.len())
                .map(|i| {
                    let [x, y, w, h] = rect_of(&rt, &piece_key(pane, Part::Catalog, i)).unwrap();
                    [x, y - heading, w, h]
                })
                .collect::<Vec<_>>()
        };
        let complete = rows(sample_updates::catalog);
        let incomplete = rows(sample_updates::catalog_incomplete);
        assert_eq!(complete.len(), 1, "{at}");
        assert_eq!(incomplete.len(), 2, "{at}");
        for (now, was) in incomplete[0].iter().zip(complete[0]) {
            assert!(
                (now - was).abs() <= 0.5,
                "{incomplete:?} from {complete:?} {at}"
            );
        }
        let [x, y, w, h] = incomplete[1];
        let [cx, cy, cw, ch] = incomplete[0];
        assert!((x - cx).abs() <= 0.5 && (w - cw).abs() <= 0.5, "{at}");
        assert!((y - (cy + ch)).abs() <= 0.5, "right under the update: {at}");
        assert!(
            (h - Part::Catalog.least(2)).abs() <= 0.5,
            "one row's height: {h} {at}"
        );

        let current = rows(sample_updates::current);
        let none = rows(sample_updates::catalog_incomplete_none);
        assert_eq!(none.len(), 1, "{at}");
        for (now, was) in none[0].iter().zip(current[0]) {
            assert!(
                (now - was).abs() <= 0.5,
                "{none:?} in place of {current:?} {at}"
            );
        }
    }
}
