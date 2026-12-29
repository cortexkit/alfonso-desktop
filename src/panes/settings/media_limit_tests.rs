//! Window tests of Voice and Media's request limits on its Settings page:
//! the Add sheet that picks a provider and takes a number from 1, what it
//! says when nothing can be picked, a pick that stops being offered, and
//! the saved limits listed by provider name, and Voice and Media's later
//! build whose caps start at 1.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{
    DraftKey, Edit, EditAction, Level, Schema, Show, decode_schema, decode_show,
};
use media_limits::words as limit_words;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::{Page, change, fields, go, sample, settings_pane};
use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::shown::Shown;
use crate::source::settings_reads::{Driver, Request};
use crate::state::FIRST;
use alfonso_core::panes::settings::words as settings_words;

const MODULE: &str = "colliculus";
const MAP: &str = media_limits::MAP;
const B: Option<&str> = Some("media-limits-b");

/// Voice and Media's schema as its build serves it.
fn schema() -> Schema {
    served(include_bytes!(
        "../../../fixtures/settings-census/colliculus.schema.json"
    ))
}

/// Voice and Media's schema from the build where a request cap is at least
/// one a minute.
fn caps_from_one() -> Schema {
    served(include_bytes!(
        "../../../fixtures/colliculus-provider-caps-ded3341/settings-schema.json"
    ))
}

fn served(bytes: &[u8]) -> Schema {
    let schema: Value = serde_json::from_slice(bytes).unwrap();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "census", "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The person's settings `here` at `generation`.
fn show(here: &Value, generation: u64) -> Show {
    decode_show(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "base_generation": generation, "project_id": null,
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

/// The catalog's names with Voice and Media declaring `engines`, each a
/// provider id and whether it runs on this computer.
fn names(engines: &[(&str, bool)]) -> ModuleNames {
    let engines: Vec<Value> = engines
        .iter()
        .map(|(provider, local)| json!({"provider": provider, "local": local}))
        .collect();
    let list = serde_json::from_value(json!({
        "op": "catalog.list", "generation": 1,
        "modules": [{"module_id": MODULE, "roles": [], "control_ops": [],
            "role_declarations": {"media-provider/v1": {"engines": engines}}}]
    }))
    .unwrap();
    ModuleNames::from_catalog(&list)
}

/// OpenAI and Google remote, and an engine on this computer.
const SERVED: &[(&str, bool)] = &[("openai", false), ("google", false), ("whisper", true)];

/// Window A on the limits' own page, its settings `here`, with Voice and
/// Media declaring `engines`, or nothing declared yet.
fn window(here: Value, engines: Option<&'static [(&'static str, bool)]>) -> Runtime<App> {
    window_with(schema(), here, engines)
}

/// [`window`], with Voice and Media serving `schema`.
fn window_with(
    schema: Schema,
    here: Value,
    engines: Option<&'static [(&'static str, bool)]>,
) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(move |s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        sample::setup(s, Page::Values(MODULE.into(), MAP.into()));
        let row = serde_json::from_value(json!({
            "module_id": MODULE, "display_name": "Voice and Media", "gated": true,
            "status": "adopted"
        }))
        .unwrap();
        let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        roster.modules.push(row);
        sample::install(s, (schema, show(&here, 3)));
        if let Some(engines) = engines {
            s.data.apply_module_names(names(engines));
        }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn pane(rt: &Runtime<App>, which: Option<&str>) -> u64 {
    settings_pane(&rt.state, which).expect("the window shows Settings")
}

/// The page's "Add a limit…".
fn opener_key(rt: &Runtime<App>) -> String {
    fields::control_key(pane(rt, FIRST), MAP)
}

fn opened(rt: &Runtime<App>) -> Option<&Opened> {
    match &*rt.state.windows.get(FIRST).dialog {
        Some(Dialog::SettingsAdd(opened)) => Some(opened),
        _ => None,
    }
}

fn sheet_of(rt: &Runtime<App>) -> &Opened {
    opened(rt).expect("a sheet is open")
}

fn provider_key(rt: &Runtime<App>) -> String {
    sheet_of(rt).provider_key()
}

fn number_key(rt: &Runtime<App>) -> String {
    sheet_of(rt).slot_key(0)
}

/// Every change the draft holds.
fn held(rt: &Runtime<App>) -> Vec<Edit> {
    rt.state
        .data
        .settings
        .drafts
        .get(&key())
        .map(|draft| draft.held().to_vec())
        .unwrap_or_default()
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.focused)
        .and_then(|e| e.key)
}

/// Puts the keyboard in the element `name`, as Tab would.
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

/// Presses Tab until the keyboard is on `name`, at most `most` times.
fn tab_to(rt: &mut Runtime<App>, name: &str, most: usize) {
    for _ in 0..most {
        if focused(rt).as_deref() == Some(name) {
            return;
        }
        key_press(rt, Key::Tab);
    }
    assert_eq!(focused(rt).as_deref(), Some(name), "Tab reaches {name}");
}

/// Types `text` into the box `name`, over what it held.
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
    key_press(rt, Key::Text(text.into()));
}

/// Whether any element's words hold `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Where the words `words` are drawn, exactly.
fn words_at(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .rev()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words) && e.visible[3] > 0.)
        .unwrap_or_else(|| panic!("{words} is drawn"))
        .rect
}

fn add_enabled(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(ADD_KEY) && !e.exiting)
        .is_some_and(|e| !e.disabled)
}

fn click_key(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

/// Opens the sheet from the page by the keyboard: the opener takes Return.
fn open_by_keyboard(rt: &mut Runtime<App>) {
    let opener = opener_key(rt);
    focus(rt, &opener);
    key_press(rt, Key::Enter);
    assert!(opened(rt).is_some(), "Return on the opener opens the sheet");
}

/// Picks the provider named `name` with the pointer.
fn pick_by_pointer(rt: &mut Runtime<App>, name: &str) {
    let menu = provider_key(rt);
    click_key(rt, &menu);
    let item = words_at(rt, name);
    click(rt, item);
    settle(rt, 3);
}

fn the_limit(id: &str, limit: u64) -> Vec<(String, EditAction)> {
    vec![(editing::join(MAP, id), EditAction::Set(json!(limit)))]
}

fn changes(rt: &Runtime<App>) -> Vec<(String, EditAction)> {
    held(rt)
        .into_iter()
        .map(|edit| (edit.path, edit.action))
        .collect()
}

#[test]
fn the_page_and_its_sheet_use_the_limits_own_words() {
    let mut rt = window(json!({}), Some(SERVED));
    assert!(shows(&rt, limit_words::LEAD));
    assert!(shows(&rt, limit_words::OPEN));
    assert!(!shows(&rt, copy::OPEN));
    open_by_keyboard(&mut rt);
    assert!(shows(&rt, limit_words::HEADING));
    assert!(shows(&rt, limit_words::PROVIDER) && shows(&rt, limit_words::RATE));
    assert!(shows(&rt, limit_words::NOTE));
    assert!(shows(&rt, limit_words::ADD));
    assert!(
        !shows(&rt, copy::NAME),
        "the provider is picked, never typed"
    );
    // The number starts at the sheet's lowest. The schema's highest is only
    // the largest whole number a computer keeps exactly, so it isn't said.
    assert!(shows(&rt, "Must be at least 1."));
    assert!(!shows(&rt, "Must be at least 0."));
    assert!(!add_enabled(&rt), "nothing picked or typed yet");
}

#[test]
fn a_limit_is_picked_and_added_by_the_keyboard_alone() {
    let mut rt = window(json!({}), Some(SERVED));
    open_by_keyboard(&mut rt);
    let menu = provider_key(&rt);
    assert_eq!(
        focused(&rt),
        Some(menu.clone()),
        "the provider takes the keyboard"
    );
    key_press(&mut rt, Key::Enter);
    // Each remote provider once, by name; the engine on this computer
    // takes no limit.
    assert!(shows(&rt, "Google") && shows(&rt, "OpenAI"));
    assert!(!shows(&rt, "Whisper") && !shows(&rt, "whisper"));
    key_press(&mut rt, Key::Down);
    key_press(&mut rt, Key::Enter);
    assert_eq!(held(&rt), Vec::new(), "picking is not an edit");
    assert_eq!(focused(&rt), Some(menu), "the keyboard is back on the menu");
    let number = number_key(&rt);
    tab_to(&mut rt, &number, 2);
    key_press(&mut rt, Key::Text("30".into()));
    assert!(add_enabled(&rt));
    tab_to(&mut rt, ADD_KEY, 4);
    key_press(&mut rt, Key::Enter);
    assert!(opened(&rt).is_none(), "Add limit closes the sheet");
    assert_eq!(changes(&rt), the_limit("openai", 30));
}

#[test]
fn a_limit_is_picked_and_added_by_the_pointer() {
    let mut rt = window(json!({}), Some(SERVED));
    let opener = opener_key(&rt);
    click_key(&mut rt, &opener);
    assert!(
        opened(&rt).is_some(),
        "a click on the opener opens the sheet"
    );
    pick_by_pointer(&mut rt, "Google");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "12");
    click_key(&mut rt, ADD_KEY);
    assert!(opened(&rt).is_none());
    assert_eq!(changes(&rt), the_limit("google", 12));
    // The new limit is listed by its provider's name, and isn't offered
    // again: opening the menu adds OpenAI's name and not Google's.
    let count = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
            .count()
    };
    assert_eq!(count(&rt, "Google"), 1, "the page lists Google's limit");
    click_key(&mut rt, &opener);
    let menu = provider_key(&rt);
    let (google, openai) = (count(&rt, "Google"), count(&rt, "OpenAI"));
    click_key(&mut rt, &menu);
    assert_eq!(count(&rt, "OpenAI"), openai + 1);
    assert_eq!(count(&rt, "Google"), google, "Google already has a limit");
}

#[test]
fn escape_and_cancel_keep_the_draft_and_give_the_keyboard_back_to_the_opener() {
    let mut rt = window(
        json!({"provider_rate_per_min": {"google": 4}}),
        Some(SERVED),
    );
    let opener = opener_key(&rt);
    let before = held(&rt);
    open_by_keyboard(&mut rt);
    pick_by_pointer(&mut rt, "OpenAI");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "9");
    key_press(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(opened(&rt).is_none());
    assert_eq!(held(&rt), before);
    assert_eq!(focused(&rt), Some(opener.clone()));

    open_by_keyboard(&mut rt);
    pick_by_pointer(&mut rt, "OpenAI");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "9");
    tab_to(&mut rt, CANCEL_KEY, 3);
    key_press(&mut rt, Key::Enter);
    crate::dialog::discard::let_go(&mut rt);
    assert!(opened(&rt).is_none());
    assert_eq!(held(&rt), before);
    assert_eq!(focused(&rt), Some(opener));
    assert_eq!(rt.state.data.settings.add_sheets.len(), 0);
}

/// Opens the sheet, types a limit and tries to add it, in a state where no
/// provider can be picked: the sheet says `said`, and adds nothing.
fn nothing_to_pick(here: Value, engines: Option<&'static [(&'static str, bool)]>, said: &str) {
    let mut rt = window(here, engines);
    let before = held(&rt);
    open_by_keyboard(&mut rt);
    assert!(shows(&rt, said), "the sheet says {said}");
    assert!(!shows(&rt, copy::CHOOSE), "there is no menu to choose from");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "5");
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    let (window, id) = (rt.state.windows.id_of(FIRST), sheet_of(&rt).opening());
    let revision = sheet_of(&rt).revision;
    rt.update(move |s, tx| press(s, window, id, Some(revision), tx));
    settle(&mut rt, 3);
    assert!(opened(&rt).is_some());
    assert_eq!(held(&rt), before, "Add limit does nothing");
}

#[test]
fn unknown_providers_say_so_and_add_nothing() {
    nothing_to_pick(json!({}), None, limit_words::UNKNOWN);
}

#[test]
fn no_remote_provider_says_so_and_adds_nothing() {
    nothing_to_pick(json!({}), Some(&[("whisper", true)]), limit_words::NONE);
}

#[test]
fn every_provider_limited_says_so_and_adds_nothing() {
    nothing_to_pick(
        json!({"provider_rate_per_min": {"openai": 1, "google": 2}}),
        Some(SERVED),
        limit_words::ALL_LIMITED,
    );
}

/// Opens the sheet with OpenAI picked and a limit typed, ready to add.
fn picked_openai(rt: &mut Runtime<App>) {
    open_by_keyboard(rt);
    pick_by_pointer(rt, "OpenAI");
    let number = number_key(rt);
    type_in(rt, &number, "7");
    assert!(add_enabled(rt));
}

fn picked(rt: &Runtime<App>) -> Option<String> {
    match &sheet_of(rt).own {
        Own::Limits { picked } => picked.clone(),
        Own::Generic | Own::Website(_) | Own::Model(_) => panic!("the limits' own sheet"),
    }
}

#[test]
fn a_pick_that_stops_being_offered_is_unpicked_and_adds_nothing() {
    // Voice and Media restarts without OpenAI, and comes back with it.
    let mut rt = window(json!({}), Some(SERVED));
    picked_openai(&mut rt);
    rt.update(|s, _| s.data.apply_module_names(names(&[("google", false)])));
    settle(&mut rt, 3);
    assert_eq!(picked(&rt), None);
    assert!(shows(&rt, copy::CHOOSE));
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(held(&rt), Vec::new());
    rt.update(|s, _| s.data.apply_module_names(names(SERVED)));
    settle(&mut rt, 3);
    assert_eq!(picked(&rt), None, "it stays unpicked when it comes back");
    key_press(&mut rt, Key::Escape);

    // The connection drops while a pointer is held on Add limit.
    picked_openai(&mut rt);
    let rect = rect_of(&rt, ADD_KEY).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers));
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(held(&rt), Vec::new(), "the held press reaches nothing");
    assert_eq!(picked(&rt), None);
    assert!(shows(&rt, limit_words::UNKNOWN));
    key_press(&mut rt, Key::Escape);

    // Another window gives OpenAI a limit.
    rt.update(|s, _| s.data.apply_module_names(names(SERVED)));
    settle(&mut rt, 3);
    rt.update(|s, _| s.open_test_window(B.unwrap()));
    rt.set_window_key(B);
    rt.update(|s, tx| {
        let pane = settings_pane(s, B).expect("B shows Settings");
        go(s, pane, Page::Values(MODULE.into(), MAP.into()), tx);
        *s.windows.get_mut(B).gate = Gate::settled(crate::gate::now(s));
    });
    rt.set_window_key(None);
    settle(&mut rt, 3);
    picked_openai(&mut rt);
    rt.update(|s, _| {
        let pressed = change(s, B, &key(), |forms| {
            forms.stage(&editing::join(MAP, "openai"), EditAction::Set(json!(50)));
            ((), true)
        });
        assert!(pressed.is_some(), "B may change the draft");
    });
    settle(&mut rt, 3);
    assert_eq!(picked(&rt), None);
    key_press(&mut rt, Key::Enter);
    assert_eq!(changes(&rt), the_limit("openai", 50), "only B's limit");
}

#[test]
fn a_press_drawn_over_a_provider_no_longer_offered_unpicks_it_and_adds_nothing() {
    let mut rt = window(json!({}), Some(SERVED));
    picked_openai(&mut rt);
    let (window, id) = (rt.state.windows.id_of(FIRST), sheet_of(&rt).opening());
    let drawn = sheet_of(&rt).revision;
    // The list changes and the press arrives before any poll could unpick:
    // the handler's own check is all that stands between them.
    rt.update(move |s, tx| {
        s.data.apply_module_names(names(&[("google", false)]));
        press(s, window, id, Some(drawn), tx);
    });
    settle(&mut rt, 3);
    assert_eq!(
        held(&rt),
        Vec::new(),
        "nothing is added for a provider gone"
    );
    assert_eq!(picked(&rt), None);
    assert!(opened(&rt).is_some());
}

#[test]
fn zero_is_refused_with_the_lowest_limit() {
    let mut rt = window(json!({}), Some(SERVED));
    open_by_keyboard(&mut rt);
    pick_by_pointer(&mut rt, "Google");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "0");
    let refused = rt.elements().iter().any(|e| {
        !e.exiting && e.role == "status" && e.text.as_deref() == Some("Must be at least 1.")
    });
    assert!(refused, "the sheet says why under the number");
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(held(&rt), Vec::new());
    type_in(&mut rt, &number, "1");
    assert!(add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    assert_eq!(changes(&rt), the_limit("google", 1));
}

#[test]
fn saved_limits_are_listed_by_provider_and_one_no_longer_served_keeps_its_controls() {
    let rt = window(
        json!({"provider_rate_per_min": {"openai": 10, "replicate": 3}}),
        Some(SERVED),
    );
    let pane = pane(&rt, FIRST);
    assert!(shows(&rt, "OpenAI") && shows(&rt, "Replicate"));
    assert!(shows(&rt, limit_words::NOT_SERVED));
    let gone = editing::join(MAP, "replicate");
    assert!(
        rect_of(&rt, &fields::control_key(pane, &gone)).is_some(),
        "its number stays"
    );
    assert!(
        rect_of(&rt, &format!("settings-remove-{pane}-{gone}")).is_some(),
        "its bin stays"
    );
    // While the providers aren't known, nothing says one has gone.
    let rt = window(
        json!({"provider_rate_per_min": {"openai": 10, "replicate": 3}}),
        None,
    );
    assert!(shows(&rt, "Replicate"));
    assert!(!shows(&rt, limit_words::NOT_SERVED));
}

/// Whether Settings asked Subconscious to plan or apply any change.
fn sent(rt: &Runtime<App>) -> bool {
    rt.state
        .settings_reads
        .calls
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|call| matches!(call, Request::LevelPlan { .. } | Request::LevelApply { .. }))
}

/// Asks for a review of the draft, as Review… does.
fn review(rt: &mut Runtime<App>) {
    rt.update(|s, _| Driver::review_level(s, FIRST, &key()));
    settle(rt, 3);
}

/// The words the element `name` holds.
fn text_at(rt: &Runtime<App>, name: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(name))
        .and_then(|e| e.text)
}

/// With the build whose caps start at 1, the sheet's lowest limit is still
/// 1, and a 0 typed on it is neither added nor saved: no press adds it, and
/// a review that follows sends nothing.
#[test]
fn served_caps_from_one_keep_zero_off_the_sheet_and_send_nothing() {
    let mut rt = window_with(caps_from_one(), json!({}), Some(SERVED));
    open_by_keyboard(&mut rt);
    assert!(shows(&rt, "Must be at least 1."));
    assert!(!shows(&rt, "Must be at least 0."));
    pick_by_pointer(&mut rt, "Google");
    let number = number_key(&rt);
    type_in(&mut rt, &number, "0");
    let refused = rt.elements().iter().any(|e| {
        !e.exiting && e.role == "status" && e.text.as_deref() == Some("Must be at least 1.")
    });
    assert!(refused, "the sheet says why under the number");
    assert!(!add_enabled(&rt));
    key_press(&mut rt, Key::Enter);
    // A press of Add limit that reaches the sheet anyway adds nothing.
    let (window, id) = (rt.state.windows.id_of(FIRST), sheet_of(&rt).opening());
    let revision = sheet_of(&rt).revision;
    rt.update(move |s, tx| press(s, window, id, Some(revision), tx));
    settle(&mut rt, 3);
    assert!(opened(&rt).is_some(), "the sheet stays open");
    assert_eq!(held(&rt), Vec::new());
    key_press(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(opened(&rt).is_none());
    review(&mut rt);
    assert_eq!(held(&rt), Vec::new());
    assert!(!sent(&rt), "nothing is planned or applied");
}

/// With the build whose caps start at 1, a 0 typed over a saved limit on
/// the page is kept as typed and marked, and Review… has nothing to send.
/// The page's row takes its bounds from the schema, so under the earlier
/// build, which allowed 0, the same typing was a change to save.
#[test]
fn served_caps_from_one_refuse_zero_typed_over_a_saved_limit() {
    let mut rt = window_with(
        caps_from_one(),
        json!({"provider_rate_per_min": {"openai": 10}}),
        Some(SERVED),
    );
    let path = editing::join(MAP, "openai");
    let control = fields::control_key(pane(&rt, FIRST), &path);
    type_in(&mut rt, &control, "0");
    let draft = &rt.state.data.settings.drafts[&key()];
    assert_eq!(draft.typed_text(&path), Some("0"));
    assert_eq!(draft.issues().len(), 1, "the 0 is a value to fix");
    assert!(
        rt.state.data.settings.draft_plan_inputs(&key()).is_none(),
        "Review has nothing to send"
    );
    review(&mut rt);
    assert!(!sent(&rt), "nothing is planned or applied");

    // Under the earlier build the same typing was a change to save.
    let mut rt = window(
        json!({"provider_rate_per_min": {"openai": 10}}),
        Some(SERVED),
    );
    let control = fields::control_key(pane(&rt, FIRST), &path);
    type_in(&mut rt, &control, "0");
    assert_eq!(changes(&rt), the_limit("openai", 0));
    assert!(rt.state.data.settings.draft_plan_inputs(&key()).is_some());
}

/// With the build whose caps start at 1, a saved limit of 1 is listed with
/// its number, isn't marked as a value to fix, and changes like any other.
#[test]
fn served_caps_from_one_show_and_edit_a_saved_limit_of_one() {
    let mut rt = window_with(
        caps_from_one(),
        json!({"provider_rate_per_min": {"openai": 1}}),
        Some(SERVED),
    );
    let path = editing::join(MAP, "openai");
    let control = fields::control_key(pane(&rt, FIRST), &path);
    assert!(shows(&rt, "OpenAI"));
    assert_eq!(text_at(&rt, &control).as_deref(), Some("1"));
    assert!(!shows(&rt, settings_words::TAG_OUT_OF_RANGE));
    type_in(&mut rt, &control, "2");
    assert_eq!(changes(&rt), the_limit("openai", 2));
    let draft = &rt.state.data.settings.drafts[&key()];
    assert!(draft.issues().is_empty());
    assert!(
        rt.state.data.settings.draft_plan_inputs(&key()).is_some(),
        "Review has the change to send"
    );
}
