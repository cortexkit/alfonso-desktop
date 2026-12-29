//! Window tests of the Add sheet: what it draws, what typing and picking do
//! (nothing to the draft), and what its one Add stages, refuses or leaves
//! alone once the setting changed under it.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{
    DraftKey, EditAction, Level, Schema, Show, decode_schema, decode_show,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::{Page, change, fields, go, sample, settings_pane};
use super::*;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::FIRST;

const MODULE: &str = "add-sheet";
const B: Option<&str> = Some("add-sheet-b");

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "add-sheet",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The person's settings `here` at `generation`.
fn show(here: &Value, generation: u64) -> Show {
    show_of(MODULE, here, generation)
}

/// The person's settings `here` of `module` at `generation`.
fn show_of(module: &str, here: &Value, generation: u64) -> Show {
    decode_show(
        &serde_json::to_vec(&json!({
            "module_id": module, "base_generation": generation, "project_id": null,
            "effective": here, "sources": {}, "stamped": true,
            "layers": [{"layer": "user", "document": here}]
        }))
        .unwrap(),
    )
    .unwrap()
}

fn key() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

/// Window A on the module's page, its settings `here` read with the
/// schema's `properties`.
fn window(properties: Value, here: Value) -> Runtime<App> {
    module_window(MODULE, schema(properties), here)
}

/// Window A on `module`'s page, its settings `here` read with `schema`.
fn module_window(module: &'static str, schema: Schema, here: Value) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(move |s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        sample::setup(s, Page::Module(module.into()));
        let row = serde_json::from_value(json!({
            "module_id": module, "display_name": "Add sheet", "gated": true,
            "status": "adopted"
        }))
        .unwrap();
        let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        roster.modules.push(row);
        sample::install(s, (schema, show_of(module, &here, 3)));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn pane(rt: &Runtime<App>, which: Option<&str>) -> u64 {
    settings_pane(&rt.state, which).expect("the window shows Settings")
}

/// Opens the sheet in window `which` for an Add at `place`, from the
/// control drawn for `control`.
fn open(rt: &mut Runtime<App>, which: Option<&'static str>, control: &str, place: Spot) -> bool {
    let control = control.to_owned();
    let opener = fields::control_key(pane(rt, which), &control);
    let mut opened = false;
    rt.set_window_key(which);
    rt.update(|s, tx| opened = super::open(s, which, &control, place.place(), opener, tx));
    rt.set_window_key(None);
    settle(rt, 3);
    opened
}

/// The sheet open in window `which`, if any.
fn opened<'a>(rt: &'a Runtime<App>, which: Option<&str>) -> Option<&'a Opened> {
    match &*rt.state.windows.get(which).dialog {
        Some(Dialog::SettingsAdd(opened)) => Some(opened),
        _ => None,
    }
}

fn value_box(rt: &Runtime<App>, at: usize) -> String {
    opened(rt, FIRST).expect("a sheet is open").slot_key(at)
}

fn draft(rt: &Runtime<App>) -> Option<editing::Draft> {
    rt.state.data.settings.drafts.get(&key()).cloned()
}

fn change_at(rt: &Runtime<App>, path: &str) -> Option<EditAction> {
    draft(rt).and_then(|draft| draft.change_at(path).cloned())
}

/// Puts the keyboard in the element `name` of window A.
fn focus(rt: &mut Runtime<App>, name: &str) {
    assert!(rect_of(rt, name).is_some(), "{name} is drawn");
    let name = name.to_owned();
    rt.update(move |_, tx| tx.focus(name, true));
    settle(rt, 2);
}

fn key_press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Types `text` into the sheet's box `name`, over what it held.
fn type_in(rt: &mut Runtime<App>, name: &str, text: &str) {
    focus(rt, name);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(rt, 1);
    if text.is_empty() {
        key_press(rt, Key::Backspace);
    } else {
        key_press(rt, Key::Text(text.into()));
    }
}

/// Whether Add can be pressed now.
fn add_enabled(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(ADD_KEY) && !e.exiting)
        .is_some_and(|e| !e.disabled)
}

/// Whether any element's words hold `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn hosts() -> Value {
    json!({"hosts": {"type": "array", "title": "Hosts",
        "description": "Where automations may go.",
        "items": {"type": "string", "maxLength": 12}}})
}

#[test]
fn a_list_sheet_adds_one_whole_item_and_typing_never_touches_the_draft() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    assert!(shows(&rt, copy::HEADING));
    assert!(shows(&rt, "Where automations may go."));
    assert!(!add_enabled(&rt), "nothing typed yet");
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "b");
    assert_eq!(draft(&rt), None, "typing is not an edit");
    assert!(add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert!(opened(&rt, FIRST).is_none(), "an Add closes its sheet");
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "b"])))
    );
    assert!(rt.state.data.settings.add_sheets.is_empty());
    assert!(rt.state.panes.settings.sheets.is_empty());
}

/// Puts `text` in the sheet's box `typing` of window `which`, as the box's
/// own edit handlers do for a keystroke, without moving the keyboard.
fn put_text(rt: &mut Runtime<App>, which: Option<&'static str>, typing: Typing, text: &str) {
    let text = text.to_owned();
    rt.update(move |s, _| {
        let window = s.windows.id_of(which);
        let id = match &*s.windows.get(which).dialog {
            Some(Dialog::SettingsAdd(opened)) => opened.opening(),
            _ => panic!("a sheet is open"),
        };
        *edit_of(s, window, id, typing).expect("the box is there") = TextEdit::new(&text);
        typed(s, window, id, typing);
    });
}

fn text_in(rt: &Runtime<App>, which: Option<&str>, typing: Typing) -> String {
    let opened = opened(rt, which).expect("a sheet is open");
    match typing {
        Typing::Name => opened.name_text().to_owned(),
        Typing::Slot(at) => match &opened.slots[at].input {
            Input::Typed { edit, .. } => edit.text.clone(),
            Input::Picked(_) => String::new(),
        },
    }
}

/// A press in window `which` that changes the draft through `update`, as a
/// drawn control's press does.
fn press_in(
    rt: &mut Runtime<App>,
    which: Option<&'static str>,
    update: impl FnOnce(&mut editing::DraftForms<'_>) + 'static,
) {
    rt.update(move |s, _| {
        let pressed = change(s, which, &key(), |forms| {
            update(forms);
            ((), true)
        });
        assert!(pressed.is_some(), "the window may change the draft");
    });
    settle(rt, 3);
}

/// Opens window B on the same page.
fn open_b(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.open_test_window(B.unwrap()));
    rt.set_window_key(B);
    rt.update(|s, tx| {
        let pane = settings_pane(s, B).expect("B shows Settings");
        go(s, pane, Page::Module(MODULE.into()), tx);
        *s.windows.get_mut(B).gate = Gate::settled(crate::gate::now(s));
    });
    rt.set_window_key(None);
    settle(rt, 3);
}

fn center(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    (x + w / 2., y + h / 2.)
}

fn click_add(rt: &mut Runtime<App>) {
    let (x, y) = center(rt, ADD_KEY);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

fn sheets_left(rt: &Runtime<App>) -> usize {
    rt.state.data.settings.add_sheets.len()
}

#[test]
fn a_switch_and_a_choice_start_unpicked_and_explicit_false_and_zero_are_kept() {
    let mut rt = window(
        json!({
            "flags": {"type": "object", "title": "Flags",
                "additionalProperties": {"type": "boolean", "title": "Enabled"}},
            "sizes": {"type": "object", "title": "Sizes",
                "additionalProperties": {"type": "integer", "minimum": 0, "maximum": 9000}}
        }),
        json!({"flags": {}, "sizes": {}}),
    );
    assert!(open(&mut rt, FIRST, "/flags", Spot::Map("/flags".into())));
    assert!(shows(&rt, copy::NAME) && shows(&rt, "Enabled"));
    assert!(
        shows(&rt, copy::CHOOSE),
        "a switch with no default is unpicked"
    );
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "beta");
    assert!(!add_enabled(&rt), "nothing picked yet");
    // The menu offers On and Off, and nothing else.
    let menu = value_box(&rt, 0);
    focus(&mut rt, &menu);
    key_press(&mut rt, Key::Enter);
    assert!(shows(&rt, "On") && shows(&rt, "Off"));
    key_press(&mut rt, Key::Down);
    key_press(&mut rt, Key::Enter);
    assert!(add_enabled(&rt));
    assert_eq!(draft(&rt), None, "picking is not an edit");
    click_add(&mut rt);
    assert_eq!(
        change_at(&rt, "/flags/beta"),
        Some(EditAction::Set(json!(false)))
    );

    assert!(open(&mut rt, FIRST, "/sizes", Spot::Map("/sizes".into())));
    assert!(shows(&rt, copy::VALUE), "an untitled value is called Value");
    assert!(shows(&rt, "Must be at least 0. Must be at most 9,000."));
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "small");
    let number = value_box(&rt, 0);
    type_in(&mut rt, &number, "abc");
    assert!(shows(&rt, "Must be a whole number."));
    assert!(!add_enabled(&rt));
    type_in(&mut rt, &number, "0");
    assert!(!shows(&rt, "Must be a whole number."));
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/sizes/small"),
        Some(EditAction::Set(json!(0)))
    );
}

#[test]
fn names_are_never_blank_or_taken_and_are_kept_exactly_as_typed() {
    let mut rt = window(
        json!({"names": {"type": "object", "title": "Names",
            "additionalProperties": {"type": "string"}}}),
        json!({"names": {"taken": "x"}}),
    );
    assert!(open(&mut rt, FIRST, "/names", Spot::Map("/names".into())));
    let name = opened(&rt, FIRST).unwrap().name_key();
    let value = value_box(&rt, 0);
    type_in(&mut rt, &value, "v");
    type_in(&mut rt, &name, "   ");
    assert!(!add_enabled(&rt), "spaces alone are no name");
    type_in(&mut rt, &name, "taken");
    assert!(shows(&rt, "taken is already here."));
    assert!(!add_enabled(&rt));
    type_in(&mut rt, &name, " a/b ");
    assert!(!shows(&rt, "is already here."));
    // A value typed and deleted is an empty text this map takes.
    type_in(&mut rt, &value, "");
    assert!(add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/names/ a~1b "),
        Some(EditAction::Set(json!("")))
    );
}

#[test]
fn an_emptied_box_is_no_new_list_item() {
    let mut rt = window(hosts(), json!({"hosts": []}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "a");
    type_in(&mut rt, &field, "");
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert!(opened(&rt, FIRST).is_some());
    assert_eq!(draft(&rt), None);
}

#[test]
fn another_invalid_entry_holds_back_add_while_it_stays() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    open_b(&mut rt);
    press_in(&mut rt, B, |forms| {
        forms.list_edit("/hosts", editing::ListEdit::Type(0, "much-too-long-a-host"));
    });
    let before = draft(&rt);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "b");
    assert!(shows(&rt, complete_add::OTHER_LIST_ENTRY));
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(draft(&rt), before, "the draft is as it was");
    assert!(opened(&rt, FIRST).is_some());
}

/// A map that needs its Account among its keys: a first key would make it
/// without one.
fn boxed() -> Value {
    json!({"m": {"type": "object", "title": "Limits", "required": ["a"],
        "properties": {"a": {"type": "string", "title": "Account"}},
        "additionalProperties": {"type": "integer"}}})
}

#[test]
fn a_refusal_found_only_on_add_is_said_above_the_footer_until_the_input_changes() {
    let mut rt = window(boxed(), json!({}));
    assert!(open(&mut rt, FIRST, "/m", Spot::Map("/m".into())));
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "b");
    let value = value_box(&rt, 0);
    type_in(&mut rt, &value, "1");
    assert!(add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    let said = complete_add::complete_member("Account");
    let status: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| e.role == "status")
        .filter_map(|e| e.text.clone())
        .collect();
    assert!(
        shows(&rt, &said),
        "the sheet says {status:?} over the draft {:?}",
        draft(&rt)
    );
    assert!(
        !shows(&rt, latch::CHANGED),
        "a refusal is never the changed words"
    );
    assert!(
        opened(&rt, FIRST).is_some(),
        "the sheet stays with its input"
    );
    assert_eq!(text_in(&rt, FIRST, Typing::Slot(0)), "1");
    assert_eq!(draft(&rt), None);
    assert!(!add_enabled(&rt));
    type_in(&mut rt, &value, "2");
    assert!(!shows(&rt, &said), "a change of the input clears it");
    assert!(add_enabled(&rt));
    // Discard closes the sheet and changes nothing.
    key_press(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(opened(&rt, FIRST).is_none());
    assert_eq!(draft(&rt), None);
    assert_eq!(sheets_left(&rt), 0);
}

#[test]
fn a_change_under_the_sheet_ends_its_add_and_reopening_starts_over() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    open_b(&mut rt);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "b");
    // B types into an item of the list and takes it back: the draft is
    // empty again, yet the sheet has seen the change.
    press_in(&mut rt, B, |forms| {
        forms.list_edit("/hosts", editing::ListEdit::Type(0, "z"));
    });
    press_in(&mut rt, B, |forms| forms.revert("/hosts"));
    assert_eq!(draft(&rt), None);
    assert!(shows(&rt, latch::CHANGED));
    assert!(!add_enabled(&rt));
    focus(&mut rt, &field);
    key_press(&mut rt, Key::Enter);
    assert_eq!(draft(&rt), None, "a changed setting takes no Add");
    assert_eq!(text_in(&rt, FIRST, Typing::Slot(0)), "b", "the input stays");
    key_press(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert_eq!(sheets_left(&rt), 0);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    assert!(!shows(&rt, latch::CHANGED));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "c");
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "c"])))
    );
}

#[test]
fn an_unrelated_edit_in_another_window_leaves_the_add_working() {
    let mut rt = window(
        json!({"hosts": hosts()["hosts"].clone(), "other": {"type": "string", "title": "Other"}}),
        json!({"hosts": ["a"], "other": "o"}),
    );
    open_b(&mut rt);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "b");
    press_in(&mut rt, B, |forms| {
        forms.stage("/other", EditAction::Set(json!("p")));
    });
    assert!(!shows(&rt, latch::CHANGED));
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "b"])))
    );
    assert_eq!(change_at(&rt, "/other"), Some(EditAction::Set(json!("p"))));
}

#[test]
fn a_keyed_sheet_ends_on_a_key_another_window_adds_and_takes_back() {
    let mut rt = window(
        json!({"names": {"type": "object", "title": "Names",
            "additionalProperties": {"type": "integer"}}}),
        json!({"names": {}}),
    );
    open_b(&mut rt);
    assert!(open(&mut rt, FIRST, "/names", Spot::Map("/names".into())));
    press_in(&mut rt, B, |forms| {
        forms.stage("/names/x", EditAction::Set(json!(1)));
    });
    press_in(&mut rt, B, |forms| forms.revert("/names/x"));
    assert!(shows(&rt, latch::CHANGED));
    assert!(!add_enabled(&rt));
}

#[test]
fn a_press_held_while_the_input_changes_is_dropped_and_a_fresh_one_adds_once() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "b");
    settle(&mut rt, 3);
    assert!(add_enabled(&rt));
    // The pointer goes down on Add, the input goes to c and back to b, and
    // the pointer comes up where it went down.
    let (x, y) = center(&rt, ADD_KEY);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    put_text(&mut rt, FIRST, Typing::Slot(0), "c");
    put_text(&mut rt, FIRST, Typing::Slot(0), "b");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(draft(&rt), None, "the release came after the input changed");
    assert!(opened(&rt, FIRST).is_some());
    assert!(
        !shows(&rt, latch::CHANGED),
        "a dropped release says nothing"
    );
    assert!(add_enabled(&rt), "the sheet's own Add still works");

    // The same while the input goes from incomplete to complete.
    put_text(&mut rt, FIRST, Typing::Slot(0), "");
    settle(&mut rt, 3);
    let (x, y) = center(&rt, ADD_KEY);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    put_text(&mut rt, FIRST, Typing::Slot(0), "b");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(draft(&rt), None);

    click_add(&mut rt);
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "b"])))
    );
    assert!(opened(&rt, FIRST).is_none());
}

#[test]
fn a_press_on_a_sheet_replaced_by_another_at_the_same_place_does_nothing() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "b");
    settle(&mut rt, 3);
    let first = opened(&rt, FIRST).unwrap().opening();
    let (x, y) = center(&rt, ADD_KEY);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    // The sheet goes and another opens at the same list, already complete.
    rt.update(crate::dialog::close_now);
    settle(&mut rt, 2);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "c");
    settle(&mut rt, 3);
    assert_ne!(opened(&rt, FIRST).unwrap().opening(), first);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(draft(&rt), None, "the old press reaches nothing");
    assert!(!shows(&rt, latch::CHANGED));
    assert!(add_enabled(&rt));
    assert_eq!(
        sheets_left(&rt),
        1,
        "the replaced sheet let go of its watch"
    );
}

#[test]
fn return_held_or_pressed_again_and_an_assistive_press_add_once() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    let field = value_box(&rt, 0);
    type_in(&mut rt, &field, "b");
    focus(&mut rt, &field);
    key_press(&mut rt, Key::Enter);
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "b"])))
    );

    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "c");
    settle(&mut rt, 3);
    assert!(rt.accessibility_action(ADD_KEY, rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert_eq!(
        change_at(&rt, "/hosts"),
        Some(EditAction::Set(json!(["a", "b", "c"])))
    );
    assert!(opened(&rt, FIRST).is_none());
}

#[test]
fn each_window_keeps_its_own_sheet_and_a_closed_one_leaves_nothing() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    open_b(&mut rt);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    assert!(open(&mut rt, B, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "from-a");
    put_text(&mut rt, B, Typing::Slot(0), "from-b");
    settle(&mut rt, 3);
    assert_eq!(text_in(&rt, FIRST, Typing::Slot(0)), "from-a");
    assert_eq!(text_in(&rt, B, Typing::Slot(0)), "from-b");
    assert_eq!(sheets_left(&rt), 2);
    // A's sheet is cancelled: B's keeps its text and its watch.
    rt.update(crate::dialog::close);
    crate::dialog::discard::let_go(&mut rt);
    assert!(opened(&rt, FIRST).is_none());
    assert_eq!(text_in(&rt, B, Typing::Slot(0)), "from-b");
    assert_eq!(sheets_left(&rt), 1);
    // A opens and cancels again, and moves to another page with one open.
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    rt.update(crate::dialog::close);
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    rt.update(|s, tx| go(s, pane_of(s, FIRST), Page::Setup, tx));
    settle(&mut rt, 4);
    assert!(opened(&rt, FIRST).is_none(), "leaving the page closes it");
    assert_eq!(text_in(&rt, B, Typing::Slot(0)), "from-b");
    assert_eq!(sheets_left(&rt), 1);
    // B's window closes with its sheet open.
    rt.update(|s, _| crate::placement::forget_window(s, B));
    settle(&mut rt, 3);
    assert_eq!(sheets_left(&rt), 0, "a closed window's sheet lets go");
    assert!(rt.state.panes.settings.sheets.is_empty());
    assert_eq!(draft(&rt), None);
}

fn pane_of(s: &App, which: Option<&str>) -> u64 {
    settings_pane(s, which).expect("the window shows Settings")
}

#[test]
fn an_entry_sheet_stages_only_its_shown_fields_and_opens_the_new_entry() {
    let mut rt = window(
        json!({"servers": {"type": "object", "title": "Servers",
        "additionalProperties": {"type": "object", "title": "Server", "properties": {
            "size": {"type": "integer", "title": "Size", "x-ck-required": true},
            "mode": {"type": "string", "title": "Mode", "enum": ["fast", "safe"],
                "default": "safe"},
            "model": {"type": "string", "title": "Model", "x-ck-kind": "model_ref",
                "default": "m1"}
        }}}}),
        json!({"servers": {}}),
    );
    assert!(open(
        &mut rt,
        FIRST,
        "/servers",
        Spot::Map("/servers".into())
    ));
    assert!(shows(&rt, "Size") && shows(&rt, "Mode"));
    assert!(
        !shows(&rt, "Model"),
        "a chooser's field waits for the entry"
    );
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "one");
    assert!(!add_enabled(&rt), "Size is required");
    let size = value_box(&rt, 0);
    type_in(&mut rt, &size, "3");
    assert!(add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(
        change_at(&rt, "/servers/one"),
        Some(EditAction::Set(json!({"size": 3, "mode": "safe"})))
    );
    let pane = pane(&rt, FIRST);
    assert!(
        rt.state
            .windows
            .get(FIRST)
            .panes
            .settings
            .open_entries
            .contains(&(key(), "/servers/one".to_owned())),
        "the new entry opens on page {pane}"
    );
}

#[test]
fn a_table_row_needs_every_column_and_is_one_edit_for_each() {
    let column = |title: &str| {
        json!({"type": "object", "title": title, "x-ck-table": "caps",
            "patternProperties": {"^.+$": {"type": "integer", "minimum": 1}}})
    };
    let mut rt = window(
        json!({"rpm": column("Requests"), "tpm": column("Tokens")}),
        json!({"rpm": {"x": 5}, "tpm": {"x": 7}}),
    );
    let columns = vec!["/rpm".to_owned(), "/tpm".to_owned()];
    assert!(open(&mut rt, FIRST, "/rpm", Spot::Table(columns)));
    assert!(shows(&rt, "Requests") && shows(&rt, "Tokens"));
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "x");
    assert!(shows(&rt, "x is already here."));
    type_in(&mut rt, &name, "y");
    let (rpm, tpm) = (value_box(&rt, 0), value_box(&rt, 1));
    type_in(&mut rt, &rpm, "2");
    assert!(!add_enabled(&rt), "every column needs its value");
    type_in(&mut rt, &tpm, "0");
    assert!(shows(&rt, "Must be at least 1."));
    assert!(!add_enabled(&rt));
    type_in(&mut rt, &tpm, "4");
    key_press(&mut rt, Key::Enter);
    assert_eq!(change_at(&rt, "/rpm/y"), Some(EditAction::Set(json!(2))));
    assert_eq!(change_at(&rt, "/tpm/y"), Some(EditAction::Set(json!(4))));
}

/// How many elements show exactly `words`.
fn times_shown(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// A number's bounds stay under its box beside an error of another kind,
/// but an error that repeats them is said once, alone.
#[test]
fn an_error_that_repeats_a_numbers_bounds_is_said_once() {
    let mut rt = window(
        json!({"sizes": {"type": "object", "title": "Sizes",
            "additionalProperties": {"type": "integer", "minimum": 1}}}),
        json!({"sizes": {}}),
    );
    assert!(open(&mut rt, FIRST, "/sizes", Spot::Map("/sizes".into())));
    let bounds = "Must be at least 1.";
    assert_eq!(times_shown(&rt, bounds), 1, "the bounds, before any input");
    let name = opened(&rt, FIRST).unwrap().name_key();
    type_in(&mut rt, &name, "small");
    let number = value_box(&rt, 0);
    type_in(&mut rt, &number, "abc");
    assert!(shows(&rt, "Must be a whole number."));
    assert_eq!(
        times_shown(&rt, bounds),
        1,
        "the bounds stay beside another error"
    );
    type_in(&mut rt, &number, "0");
    assert!(!add_enabled(&rt));
    assert_eq!(times_shown(&rt, bounds), 1, "the error alone");
    let error = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(bounds))
        .expect("the error is shown");
    assert_eq!(error.role, "status", "what is left is the error");
}

#[test]
fn the_opener_offers_the_sheet_a_separate_editor_or_nothing() {
    let schema = schema(json!({
        "hosts": hosts()["hosts"].clone(),
        "lists": {"type": "object", "additionalProperties":
            {"type": "array", "items": {"type": "string"}}},
        "folders": {"type": "array", "items":
            {"type": "string", "x-ck-kind": "path", "x-ck-path": "folder"}}
    }));
    let key = key();
    assert!(matches!(
        offer(&schema, &key, Place::List("/hosts")),
        Offer::Sheet
    ));
    assert!(matches!(
        offer(&schema, &key, Place::Map("/lists")),
        Offer::SeparateEditor
    ));
    assert!(matches!(
        offer(&schema, &key, Place::List("/folders")),
        Offer::Elsewhere
    ));
}

#[test]
fn a_newer_reading_of_the_same_values_ends_a_sheet_opened_with_no_draft() {
    let mut rt = window(hosts(), json!({"hosts": ["a"]}));
    assert!(open(&mut rt, FIRST, "/hosts", Spot::List("/hosts".into())));
    put_text(&mut rt, FIRST, Typing::Slot(0), "b");
    settle(&mut rt, 3);
    assert!(add_enabled(&rt));
    rt.update(|s, _| sample::install(s, (schema(hosts()), show(&json!({"hosts": ["a"]}), 4))));
    settle(&mut rt, 3);
    assert!(shows(&rt, latch::CHANGED));
    assert!(!add_enabled(&rt));
    rt.update(|s, tx| {
        let (window, id) = (s.windows.id_of(FIRST), opened_id(s));
        press(s, window, id, None, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(draft(&rt), None);
    assert_eq!(text_in(&rt, FIRST, Typing::Slot(0)), "b");
}

fn opened_id(s: &App) -> latch::SheetId {
    match &*s.windows.get(FIRST).dialog {
        Some(Dialog::SettingsAdd(opened)) => opened.opening(),
        _ => panic!("a sheet is open"),
    }
}

// Automations' websites: the Add sheet with words of its own.

const BASAL: &str = "basal";
const HOSTS: &str = "/flow_install/net_hosts";
const HELPER: &str = "Use the exact host name, without https:// or a path.";
const EFFECT: &str =
    "After you apply this change, automations can reach this website without asking you first.";
const INVALID_HOST: &str =
    "Enter a lowercase host name, such as api.example.com. Leave out https://, ports and paths.";

/// Basal's schema as the settings census pinned it, with `change` made to
/// its list of websites.
fn basal(change: impl FnOnce(&mut Value)) -> Schema {
    let mut raw: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-census/basal.schema.json"
    ))
    .unwrap();
    change(
        raw.pointer_mut("/properties/flow_install/properties/net_hosts")
            .unwrap(),
    );
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": BASAL, "schema_digest": "census", "schema": raw
        }))
        .unwrap(),
    )
    .unwrap()
}

/// A change made to Basal's list of websites in its pinned schema.
type ListChange = fn(&mut Value);

#[test]
fn only_automations_own_list_of_plain_text_takes_the_website_words() {
    let user = DraftKey::new(BASAL, Level::User);
    let list = Place::List(HOSTS);
    let pinned = basal(|_| {});
    assert!(website::words(&pinned, &user, list).is_some());
    // The same schema and pointer in another module, a level the list
    // can't be set at, and another place in the module.
    let demo = DraftKey::new("demo", Level::User);
    assert!(website::words(&pinned, &demo, list).is_none());
    let workspace = DraftKey::new(BASAL, Level::Workspace("w".into()));
    assert!(website::words(&pinned, &workspace, list).is_none());
    assert!(website::words(&pinned, &user, Place::List("/flow_install")).is_none());
    assert!(website::words(&pinned, &user, Place::Map(HOSTS)).is_none());
    let variants: [(&str, ListChange); 7] = [
        ("a kind of its own", |list| {
            list["items"]["x-ck-kind"] = json!("provider");
        }),
        ("choices", |list| {
            list["items"]["enum"] = json!(["a.example", "b.example"]);
        }),
        ("numbers", |list| list["items"]["type"] = json!("integer")),
        ("folders", |list| {
            list["items"]["x-ck-kind"] = json!("path");
            list["items"]["x-ck-path"] = json!("folder");
        }),
        ("models", |list| {
            list["items"]["x-ck-kind"] = json!("model_ref");
        }),
        ("objects, which are read-only", |list| {
            list["items"] = json!({"type": "object"});
        }),
        ("set only in projects", |list| {
            list["x-ck-layers"] = json!(["project"]);
        }),
    ];
    for (variant, change) in variants {
        assert!(
            website::words(&basal(change), &user, list).is_none(),
            "{variant}"
        );
    }
    // The item's other attributes don't matter.
    let reworded = basal(|list| {
        list["items"]["description"] = json!("Anything.");
        list["items"]["x-ck-required"] = json!(false);
        list["items"]["x-ck-apply"] = json!("restart");
    });
    assert!(website::words(&reworded, &user, list).is_some());
}

/// Window A on Basal's page, its saved websites `hosts`.
fn websites(hosts: Value) -> Runtime<App> {
    module_window(
        BASAL,
        basal(|_| {}),
        json!({"flow_install": {"net_hosts": hosts}}),
    )
}

fn hosts_change(rt: &Runtime<App>) -> Option<EditAction> {
    let draft = rt
        .state
        .data
        .settings
        .drafts
        .get(&DraftKey::new(BASAL, Level::User))?;
    draft.change_at(HOSTS).cloned()
}

#[test]
fn the_website_sheet_says_its_own_words_and_adds_only_a_new_host_name() {
    let mut rt = websites(json!(["ok.example"]));
    assert!(open(&mut rt, FIRST, HOSTS, Spot::List(HOSTS.into())));
    let sheet = opened(&rt, FIRST).expect("the sheet is open");
    assert_eq!(sheet.words.open, "Add a website…");
    assert_eq!(sheet.words.heading, "Add a website");
    assert_eq!(sheet.words.subtitle, None, "no title under the heading");
    assert_eq!(sheet.words.primary, "Add website");
    assert_eq!(sheet.words.example, Some("api.example.com"));
    assert_eq!(sheet.words.effect, Some(EFFECT));
    assert_eq!(sheet.slots[0].label, "Website name");
    assert_eq!(sheet.helper.as_deref(), Some(HELPER));
    for words in ["Add a website", "Website name", HELPER, EFFECT] {
        assert!(shows(&rt, words), "the sheet says {words:?}");
    }
    assert!(!shows(&rt, copy::HEADING), "never the generic heading");
    let spoken = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(ADD_KEY) && !e.exiting)
        .and_then(|e| e.label);
    assert_eq!(spoken.as_deref(), Some("Add website"));
    assert!(!add_enabled(&rt), "nothing typed yet");

    // Each is refused exactly as typed: nothing trimmed, lowered or cut.
    let field = value_box(&rt, 0);
    for typed in [
        "https://api.example.com",
        "API.example.com",
        "api.example.com.",
        " api.example.com",
        "api.example.com:443",
        "api.example.com/path",
        "*.example.com",
        "123",
        "example.0xff",
    ] {
        type_in(&mut rt, &field, typed);
        assert!(shows(&rt, INVALID_HOST), "{typed:?} is refused");
        assert!(!add_enabled(&rt), "{typed:?}");
        assert_eq!(text_in(&rt, FIRST, Typing::Slot(0)), typed, "kept as typed");
    }
    // A website already listed is said with the duplicate words.
    type_in(&mut rt, &field, "ok.example");
    assert!(shows(&rt, &rules_words::duplicate_name("ok.example")));
    assert!(!shows(&rt, INVALID_HOST));
    assert!(!add_enabled(&rt));
    type_in(&mut rt, &field, "api.example.com");
    assert!(!shows(&rt, INVALID_HOST));
    assert!(add_enabled(&rt));
    assert!(
        rt.state.data.settings.drafts.is_empty(),
        "typing is no edit"
    );
    key_press(&mut rt, Key::Enter);
    assert!(opened(&rt, FIRST).is_none(), "an Add closes its sheet");
    assert_eq!(
        hosts_change(&rt),
        Some(EditAction::Set(json!(["ok.example", "api.example.com"])))
    );
}

/// A new MCP server is set up on the page the Catalog opens too, never on the
/// generated sheet: its button says so, by the pointer and by the keyboard,
/// and nothing reaches the draft.
#[test]
fn the_servers_button_opens_the_page_that_installs_one() {
    use alfonso_core::wire::mcp_adapter::MODULE_ID;
    for by_key in [false, true] {
        let mut rt = crate::screen_tests::buttons::scene("settings-mcp-servers", (1280., 800.));
        let button = fields::control_key(pane_of(&rt.state, None), "/servers");
        let face = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&button))
            .expect("the button is drawn");
        assert_eq!(face.label.as_deref(), Some("Install MCP server\u{2026}"));
        assert!(
            rt.elements()
                .iter()
                .all(|e| e.text.as_deref() != Some("Add item\u{2026}")),
            "the generic words are gone"
        );
        if by_key {
            rt.update(move |_, tx| crate::ui::focus(tx, button.clone()));
            settle(&mut rt, 2);
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
        } else {
            let [x, y, w, h] = face.rect;
            crate::screen_tests::click(&mut rt, [x, y, w, h]);
        }
        settle(&mut rt, 4);
        let dialog = crate::dialog::add_server::opened(&rt.state, FIRST);
        assert!(dialog.is_some(), "by the keyboard: {by_key}");
        assert!(rect_of(&rt, crate::dialog::add_server::keys::STDIO).is_some());
        let key = DraftKey::new(MODULE_ID, Level::User);
        assert!(!rt.state.data.settings.drafts.contains_key(&key));
    }
}
