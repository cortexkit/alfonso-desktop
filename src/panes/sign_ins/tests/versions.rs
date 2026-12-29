//! Choosing which value of DeepSeek's key to keep, in a window, over a
//! recorded route: the dialog opened from the row, a value chosen and
//! kept, then the key removed or replaced with the set the list now shows;
//! the reset when the values change while the person chooses; and a
//! refusal that keeps the dialog and needs a fresh press.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::state::{Effect, InventoryWatch, Read, WriteBody, WriteId, WriteKind};
use alfonso_core::sign_ins::uses::{Listing, Section};
use alfonso_core::sign_ins::versions::CHANGED;
use alfonso_core::wire::computers::{Candidate, Candidates};
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::{App, click, focused, key, pane_key, rect_of, row_key, wait, window_of, words};
use crate::dialog::Dialog;
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::scenes::shared::{self, DEEPSEEK};
use crate::panes::sign_ins::versions::{CANCEL, KEEP, choice_key};
use crate::panes::sign_ins::{TITLE, detail, scenes};

const LAPTOP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[derive(Default)]
struct Recorded {
    writes: Vec<(WriteId, WriteKind, Option<Value>)>,
    reads: Vec<Read>,
    watch: Option<InventoryWatch>,
}

thread_local! {
    static RECORDED: RefCell<Recorded> = RefCell::new(Recorded::default());
}

fn record(effect: Effect) {
    RECORDED.with_borrow_mut(|recorded| match effect {
        Effect::Write { id, kind, body } => {
            let body = match body {
                WriteBody::Plain((_, _, body)) => Some(serde_json::from_slice(&body).unwrap()),
                WriteBody::Secret(_) | WriteBody::Key(_) => None,
            };
            recorded.writes.push((id, kind, body));
        }
        Effect::Read(read) => recorded.reads.push(read),
        Effect::WatchInventory(watch) => recorded.watch = Some(watch),
        Effect::WatchSession(_) => {}
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<(WriteKind, Option<Value>)> {
    RECORDED.with_borrow(|recorded| {
        recorded
            .writes
            .iter()
            .map(|(_, kind, body)| (*kind, body.clone()))
            .collect()
    })
}

fn last_write() -> WriteId {
    RECORDED.with_borrow(|recorded| recorded.writes.last().unwrap().0)
}

fn list_reads() -> usize {
    RECORDED.with_borrow(|recorded| recorded.reads.len())
}

/// A candidate value of DeepSeek's key.
fn value(id: char, version: u64, owner: &str, at: i64, in_use: bool) -> Value {
    json!({"item_id": id.to_string().repeat(32), "version": version, "owner": owner,
        "created_at_ms": at, "in_use": in_use})
}

/// The made-up rows with DeepSeek's key holding `sync` as the vault lists
/// it: either `sync_conflict` or `sync`.
fn rows(now: i64, field: &str, sync: Value) -> Vec<Value> {
    let mut rows = shared::rows(now);
    for row in &mut rows {
        if row["id"] == DEEPSEEK {
            row[field] = sync.clone();
        }
    }
    rows
}

fn conflict(now: i64, studio_version: u64) -> Vec<Value> {
    rows(
        now,
        "sync_conflict",
        json!({"candidates": [
            value('1', 1, LAPTOP, now - 300_000_000, true),
            value('2', studio_version, STUDIO, now - 100_000_000, false),
        ]}),
    )
}

/// The list read again after a change notice, answered with `rows`.
fn refresh(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let watch = RECORDED.with_borrow(|recorded| recorded.watch.unwrap());
    rt.update(move |s, tx| {
        let body = br#"{"kind":"changed","epoch":"test","seq":1,"version":"1"}"#.to_vec();
        route::apply(s, Arrival::Inventory(watch, body), tx);
    });
    answer_list(rt, rows);
}

/// The last list read the place asked for, answered with `rows`.
fn answer_list(rt: &mut Runtime<App>, rows: Vec<Value>) {
    let read = RECORDED.with_borrow(|recorded| recorded.reads.last().cloned().unwrap());
    rt.update(move |s, tx| {
        let reply = json!({ "result": { "rows": rows } });
        route::apply(
            s,
            Arrival::Read(read, Ok(serde_json::to_vec(&reply).unwrap())),
            tx,
        );
    });
}

fn answer_resolve(rt: &mut Runtime<App>, reply: Value) {
    let id = last_write();
    rt.update(move |s, tx| {
        route::apply(
            s,
            Arrival::Write(
                id,
                WriteKind::Resolve,
                Ok(serde_json::to_vec(&reply).unwrap()),
            ),
            tx,
        );
    });
}

fn window() -> Runtime<App> {
    RECORDED.with_borrow_mut(|recorded| *recorded = Recorded::default());
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let device = |fingerprint: &str, name: &str| Candidate {
            fingerprint: fingerprint.into(),
            name: name.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        };
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![device(LAPTOP, "Laptop"), device(STUDIO, "Studio")],
            automatic_shares: None,
        }));
        let rows = conflict(s.fleet_model().now, 1);
        let (vault, watch) = scenes::inventory_and_watch(rows, false, Vec::new());
        s.panes.sign_ins.vault = vault;
        record(Effect::WatchInventory(watch));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt.window_focus(true);
    rt.frame(0.);
    rt
}

fn models() -> Listing {
    Listing::new(Section::AiModels, DEEPSEEK)
}

fn versions_button() -> String {
    format!("{}-versions", row_key(1, Section::AiModels, DEEPSEEK))
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::Versions(_))
    )
}

/// Opens the dialog from DeepSeek's models listing and chooses Studio's
/// value.
fn choose_studio(rt: &mut Runtime<App>) {
    press(rt, &versions_button());
    wait(rt, "the dialog opened", dialog_open);
    assert!(words(rt, "Choose a version of DeepSeek \u{b7} work"));
    assert!(words(rt, "In use here"));
    // Nothing is chosen: Keep says so and takes no press.
    assert!(words(rt, "Keep selected version"));
    press(rt, KEEP);
    rt.frame(0.);
    assert!(writes().is_empty(), "Keep with nothing chosen sent nothing");
    press(rt, &choice_key(1));
    wait(rt, "Studio's value is chosen", |rt| {
        words(rt, "Keep version from Studio")
    });
}

fn resolve(now_candidates: &[(char, u64)], keep: char) -> Value {
    json!({"method": "sync.resolve", "params": {
        "id": format!("credential:{DEEPSEEK}"),
        "keep": keep.to_string().repeat(32),
        "candidates": now_candidates.iter().map(|(id, version)| {
            json!({"item_id": id.to_string().repeat(32), "version": version})
        }).collect::<Vec<_>>(),
    }})
}

/// Chooses Studio's value, keeps it, and the vault lists the key with that
/// value alone.
fn keep_studio(rt: &mut Runtime<App>) {
    choose_studio(rt);
    press(rt, KEEP);
    wait(rt, "Keep sent one resolve", |_| writes().len() == 1);
    assert_eq!(
        writes(),
        [(
            WriteKind::Resolve,
            Some(resolve(&[('1', 1), ('2', 1)], '2'))
        )]
    );
    let reads = list_reads();
    answer_resolve(rt, json!({"result": {"status": "resolved"}}));
    assert_eq!(list_reads(), reads + 1, "the list is read again");
    let now = rt.state.fleet_model().now;
    answer_list(
        rt,
        rows(
            now,
            "sync",
            json!({"items": [value('2', 1, STUDIO, now - 100_000_000, true)]}),
        ),
    );
    crate::dialog::discard::let_go_if_asked(rt);
    wait(rt, "the dialog closed", |rt| !dialog_open(rt));
    wait(rt, "the row no longer offers a choice", |rt| {
        rect_of(rt, &versions_button()).is_none()
    });
}

fn studio_set() -> Value {
    json!([{"item_id": "2".repeat(32), "version": 1}])
}

#[test]
fn choose_then_delete_sends_the_kept_value_as_the_removals_set() {
    let mut rt = window();
    keep_studio(&mut rt);
    press(
        &mut rt,
        &format!("{}-disclose", row_key(1, Section::AiModels, DEEPSEEK)),
    );
    press(
        &mut rt,
        &detail::action_key(1, &models(), &RowAction::Remove),
    );
    let hold = detail::hold_key(1, &models(), None);
    wait(&mut rt, "the review's hold took the keyboard", |rt| {
        focused(rt).as_deref() == Some(hold.as_str())
    });
    key(&mut rt, Key::Enter);
    for _ in 0..100 {
        if writes().len() > 1 {
            break;
        }
        rt.frame(0.05);
    }
    rt.key_up(KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.);
    assert_eq!(
        writes()[1..],
        [(
            WriteKind::Remove,
            Some(json!({"method": "operator.op", "params": {
                "op": "admin.remove", "v": 1, "id": DEEPSEEK, "items": studio_set(),
            }}))
        )]
    );
}

#[test]
fn choose_then_replace_starts_the_new_key_with_the_kept_value_as_its_set() {
    let mut rt = window();
    keep_studio(&mut rt);
    let provider = rt
        .state
        .panes
        .sign_ins
        .vault
        .rows()
        .unwrap()
        .iter()
        .find(|row| row.id == DEEPSEEK)
        .unwrap()
        .provider
        .clone();
    press(
        &mut rt,
        &format!("{}-disclose", row_key(1, Section::AiModels, DEEPSEEK)),
    );
    press(
        &mut rt,
        &detail::action_key(1, &models(), &RowAction::ReplaceKey),
    );
    wait(&mut rt, "one start was sent", |_| writes().len() == 2);
    let mut params = json!({"id": DEEPSEEK, "replace": true, "items": studio_set()});
    if let Some(provider) = provider {
        params["provider"] = json!(provider);
    }
    assert_eq!(
        writes()[1],
        (
            WriteKind::Start,
            Some(json!({"method": "login.start", "params": params}))
        )
    );
}

#[test]
fn a_keep_press_cannot_change_computers_if_the_display_names_swap() {
    let mut rt = window();
    choose_studio(&mut rt);
    let [x, y, w, h] = rect_of(&rt, KEEP).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        for device in &mut s
            .data
            .computers
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .devices
        {
            device.name = if device.fingerprint == STUDIO {
                "Laptop"
            } else {
                "Studio"
            }
            .into();
        }
    });
    wait(&mut rt, "swapped computer labels", |rt| {
        words(rt, "Keep version from Laptop") || words(rt, "Keep selected version")
    });
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(
        writes().is_empty(),
        "held Keep sent a different review: {:?}",
        writes()
    );
}

#[test]
fn values_that_change_while_the_person_chooses_reset_the_choice_and_keep_sends_nothing() {
    let mut rt = window();
    choose_studio(&mut rt);
    // Studio's value is edited in place on Studio: the same id and time, a
    // raised version.
    let now = rt.state.fleet_model().now;
    refresh(&mut rt, conflict(now, 2));
    wait(&mut rt, "the dialog says a new version arrived", |rt| {
        words(rt, CHANGED)
    });
    assert!(words(&rt, "Keep selected version"), "the choice was reset");
    press(&mut rt, KEEP);
    rt.frame(0.);
    assert!(writes().is_empty(), "nothing was sent: {:?}", writes());
    // A fresh choice keeps over the new set.
    press(&mut rt, &choice_key(1));
    wait(&mut rt, "Studio's value is chosen again", |rt| {
        words(rt, "Keep version from Studio")
    });
    press(&mut rt, KEEP);
    wait(&mut rt, "Keep sent one resolve", |_| writes().len() == 1);
    assert_eq!(writes()[0].1, Some(resolve(&[('1', 1), ('2', 2)], '2')));
}

#[test]
fn a_refused_resolve_keeps_the_dialog_says_why_and_needs_a_fresh_press() {
    let mut rt = window();
    choose_studio(&mut rt);
    press(&mut rt, KEEP);
    wait(&mut rt, "Keep sent one resolve", |_| writes().len() == 1);
    let reads = list_reads();
    answer_resolve(
        &mut rt,
        json!({"result": {"error": {"class": "permanent", "code": "not_found",
            "message": "The requested item was not found."}}}),
    );
    wait(&mut rt, "the dialog says to choose again", |rt| {
        words(rt, CHANGED)
    });
    assert!(dialog_open(&rt), "the dialog stays");
    assert_eq!(list_reads(), reads + 1, "the list is read again");
    assert!(words(&rt, "Keep selected version"));
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    press(&mut rt, KEEP);
    rt.frame(0.);
    assert_eq!(writes().len(), 1, "nothing was sent again by itself");
    // Cancel closes it and sends nothing.
    press(&mut rt, CANCEL);
    crate::dialog::discard::let_go_if_asked(&mut rt);
    wait(&mut rt, "the dialog closed", |rt| !dialog_open(rt));
    assert!(rt.state.panes.sign_ins.vault.versions().is_none());
    assert_eq!(writes().len(), 1);
}

#[test]
fn the_keyboard_reaches_every_control_of_the_dialog() {
    let mut rt = window();
    rt.update(|_, tx| crate::ui::focus(tx, versions_button()));
    wait(&mut rt, "the row's button has the keyboard", |rt| {
        focused(rt) == Some(versions_button())
    });
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return opened the dialog", dialog_open);
    rt.update(|_, tx| crate::ui::focus(tx, choice_key(0)));
    rt.frame(0.);
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(choice_key(1)));
    key(&mut rt, Key::Text(" ".into()));
    wait(&mut rt, "Space chose Studio's value", |rt| {
        words(rt, "Keep version from Studio")
    });
    // Tab goes on to Cancel and Keep.
    let mut reached = Vec::new();
    for _ in 0..4 {
        key(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    assert!(reached.iter().any(|key| key == CANCEL), "{reached:?}");
    assert!(reached.iter().any(|key| key == KEEP), "{reached:?}");
    rt.update(|_, tx| crate::ui::focus(tx, KEEP));
    rt.frame(0.);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return on Keep sent one resolve", |_| {
        writes().len() == 1
    });
    // Escape closes the dialog and gives the keyboard back to the row.
    key(&mut rt, Key::Escape);
    crate::dialog::discard::let_go_if_asked(&mut rt);
    wait(&mut rt, "Escape closed the dialog", |rt| !dialog_open(rt));
    assert_eq!(writes().len(), 1);
}

/// Gives the computers the names `studio` and `laptop` (by their
/// fingerprints), as Callosum might list them after a rename.
fn rename(rt: &mut Runtime<App>, studio: &'static str, laptop: &'static str) {
    rt.update(move |s, _| {
        for device in &mut s
            .data
            .computers
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .devices
        {
            device.name = if device.fingerprint == STUDIO {
                studio
            } else {
                laptop
            }
            .into();
        }
    });
}

#[test]
fn a_held_keep_sends_nothing_even_when_the_names_swap_back_before_it_is_let_go() {
    let mut rt = window();
    choose_studio(&mut rt);
    let [x, y, w, h] = rect_of(&rt, KEEP).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rename(&mut rt, "Laptop", "Studio");
    wait(&mut rt, "the names swapped", |rt| {
        words(rt, "Keep version from Laptop")
    });
    rename(&mut rt, "Studio", "Laptop");
    wait(&mut rt, "the names swapped back", |rt| {
        words(rt, "Keep version from Studio")
    });
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(writes().is_empty(), "a stale press sent: {:?}", writes());
}

#[test]
fn after_the_names_swap_a_fresh_keep_sends_the_review_as_it_reads_now() {
    let mut rt = window();
    choose_studio(&mut rt);
    rename(&mut rt, "Laptop", "Studio");
    wait(&mut rt, "the names swapped", |rt| {
        words(rt, "Keep version from Laptop")
    });
    // Positive control, by pointer: the value chosen is still the one made
    // on the computer now named Laptop.
    press(&mut rt, KEEP);
    wait(&mut rt, "one resolve went", |_| writes().len() == 1);
    assert_eq!(writes()[0].1, Some(resolve(&[('1', 1), ('2', 1)], '2')));
}

#[test]
fn after_a_change_the_keyboard_still_reaches_keep_and_return_sends_once() {
    let mut rt = window();
    choose_studio(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, KEEP));
    rt.frame(0.);
    rename(&mut rt, "Laptop", "Studio");
    wait(&mut rt, "the names swapped", |rt| {
        words(rt, "Keep version from Laptop")
    });
    // The Keep drawn before the change is retired, and the keyboard stays
    // in the dialog: on a value, from which Tab reaches Keep again.
    let landed = focused(&rt);
    assert!(
        landed.as_deref() == Some(KEEP)
            || (0..2).any(|at| landed.as_deref() == Some(choice_key(at).as_str())),
        "the keyboard left the dialog: {landed:?}"
    );
    for _ in 0..4 {
        if focused(&rt).as_deref() == Some(KEEP) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt).as_deref(), Some(KEEP), "Tab reaches Keep");
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Return on Keep sent one resolve", |_| {
        writes().len() == 1
    });
    key(&mut rt, Key::Enter);
    assert_eq!(writes().len(), 1, "one press, one send");
}

#[test]
fn closing_and_opening_again_while_keep_waits_sends_nothing_more_until_the_answer() {
    let mut rt = window();
    choose_studio(&mut rt);
    press(&mut rt, KEEP);
    wait(&mut rt, "Keep sent one resolve", |_| writes().len() == 1);
    press(&mut rt, CANCEL);
    crate::dialog::discard::let_go_if_asked(&mut rt);
    wait(&mut rt, "the dialog closed", |rt| !dialog_open(rt));
    press(&mut rt, &versions_button());
    wait(&mut rt, "the dialog opened again", dialog_open);
    // It waits on the first Keep: a value can't be chosen and Keep sends
    // nothing.
    press(&mut rt, &choice_key(1));
    rt.frame(0.);
    assert!(words(&rt, "Keep selected version"), "nothing was chosen");
    press(&mut rt, KEEP);
    rt.frame(0.);
    assert_eq!(writes().len(), 1, "a second resolve went: {:?}", writes());
    // The first answer reads the list again and frees this opening.
    let reads = list_reads();
    answer_resolve(
        &mut rt,
        json!({"result": {"error": {"class": "permanent", "code": "not_found",
            "message": "The requested item was not found."}}}),
    );
    assert_eq!(list_reads(), reads + 1, "the list is read again");
    assert!(dialog_open(&rt));
    assert!(!words(&rt, CHANGED), "the earlier answer said nothing here");
    let now = rt.state.fleet_model().now;
    answer_list(&mut rt, conflict(now, 1));
    // Positive control: this opening keeps, once, once the dialog drew
    // its values for choosing again.
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    press(&mut rt, &choice_key(1));
    wait(&mut rt, "Studio's value is chosen", |rt| {
        words(rt, "Keep version from Studio")
    });
    // A second click on Keep within a double click's time is no press, so
    // the person's next Keep comes a second after the one refused above.
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    press(&mut rt, KEEP);
    wait(&mut rt, "this opening's Keep went", |_| writes().len() == 2);
    assert_eq!(writes()[1].1, Some(resolve(&[('1', 1), ('2', 1)], '2')));
}

/// How wide `words` are set at `size` and `weight`.
fn measured(words: &str, size: f32, weight: f32) -> f32 {
    rune::text::measure(words, &[], rune::TextStyle::new(size, weight), None).0
}

/// The drawn element keyed `key`: its box and the part of it in sight.
fn drawn_box(rt: &Runtime<App>, key: &str) -> Option<([f32; 4], [f32; 4])> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .map(|e| (e.rect, e.visible))
}

/// DeepSeek's two-version rows in the drawn list, under AI models and under
/// Search, at each of the three reference window sizes: the
/// name and its facts stay whole on one line each, and the count, Choose
/// version… and the searches share the same line as the name.
#[test]
fn a_two_version_row_keeps_its_name_facts_count_button_and_usage_whole_at_every_width() {
    let name = measured("DeepSeek", 14., crate::ui::SEMIBOLD);
    let facts = "API key \u{b7} work \u{b7} added 27 Jun";
    let facts_wide = measured(facts, 12.5, crate::ui::REGULAR);
    let searches = "17 searches this month";
    let searches_wide = measured(searches, 12.5, crate::ui::REGULAR);
    let one_line = 12.5 * crate::ui::scale::LINE_HEIGHT + 0.5;
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = super::scene("key-versions-list", size);
        for at in [models(), Listing::new(Section::Search, DEEPSEEK)] {
            let key = row_key(1, at.section, DEEPSEEK);
            let viewport = crate::panes::sign_ins::viewport_key(1);
            let target = key.clone();
            rt.update(move |_, tx| tx.scroll_into_view_in(viewport, target));
            wait(&mut rt, "the row is in sight", |rt| {
                super::in_sight(rt, &format!("{key}-versions"))
            });
            if at.section == Section::Search {
                wait(&mut rt, "the searches are drawn", |rt| words(rt, searches));
            }
            let (card, _) = drawn_box(&rt, &key).expect("the row");
            let whole = |part: &str, wide: f32| {
                let (rect, sight) =
                    drawn_box(&rt, part).unwrap_or_else(|| panic!("{part} at {size:?}"));
                assert!(
                    rect[2] + 0.5 >= wide,
                    "{part} is cut at {size:?}: {rect:?} < {wide}"
                );
                assert!(
                    rect[0] >= card[0] && rect[0] + rect[2] <= card[0] + card[2] + 0.5,
                    "{part} leaves its row at {size:?}: {rect:?} in {card:?}"
                );
                assert!(sight[2] + 0.5 >= rect[2], "{part} is clipped at {size:?}");
                rect
            };
            let title = whole(&format!("{key}-name"), name);
            let muted = whole(&format!("{key}-muted"), facts_wide);
            assert!(
                muted[3] <= one_line,
                "the facts wrap at {size:?}: {muted:?}"
            );
            let button = whole(&format!("{key}-versions"), 0.);
            assert!(
                button[0] + button[2] <= size.0,
                "Choose version… is cut by the window"
            );
            assert!(words(&rt, "2 versions"), "the count at {size:?}");
            let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
            for part in [muted, button] {
                assert!(
                    (middle(title) - middle(part)).abs() <= 1.,
                    "{size:?}: {title:?} and {part:?}"
                );
            }
            assert!(
                card[3] <= crate::panes::sign_ins::list::ROW + 0.5,
                "{size:?}: {card:?}"
            );
            if at.section == Section::Search {
                let usage = whole(&format!("{key}-searches"), searches_wide);
                assert!(
                    (middle(title) - middle(usage)).abs() <= 1.,
                    "{size:?}: {title:?} and {usage:?}"
                );
                assert!(button[0] + button[2] <= usage[0]);
            }
        }
        // An ordinary row under Search keeps its one line.
        let brave = row_key(1, Section::Search, "apikey:brave");
        assert!(drawn_box(&rt, &format!("{brave}-two-lines")).is_none());
        let (rect, _) = drawn_box(&rt, &brave).expect("Brave Search's row");
        assert!(
            rect[3] <= crate::panes::sign_ins::list::ROW + 0.5,
            "{rect:?}"
        );
    }
}

#[test]
fn both_search_boxes_span_their_lists_and_secrets_has_one_hint() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        for (scene, prefix) in [
            ("key-versions-list", "sign-ins"),
            ("secret-versions-list", "secrets"),
        ] {
            // Only the sign-ins tab puts focus on the inventory at mount.
            // On both tabs the list and the search box must be laid out.
            let mut rt = super::mount_scene(scene, size);
            let box_key = format!("{prefix}-search-box");
            let list_key = format!("{prefix}-1-inventory");
            wait(&mut rt, "list and search box", |rt| {
                rect_of(rt, &box_key).is_some() && rect_of(rt, &list_key).is_some()
            });
            let field = rect_of(&rt, &box_key).unwrap();
            let list = rect_of(&rt, &list_key).unwrap();
            assert!(
                field[2] > 230.
                    && (field[0] - list[0]).abs() <= 1.
                    && (field[2] - list[2]).abs() <= 1.,
                "{scene} at {size:?}: {field:?} vs {list:?}"
            );
            if prefix == "secrets" {
                assert!(words(
                    &rt,
                    "Fonsos can use these secrets without seeing their values."
                ));
                assert!(!rt.elements().iter().any(|e| {
                    e.text
                        .as_deref()
                        .is_some_and(|t| t.contains("If a name has more than one version"))
                }));
            }
        }
    }
}
